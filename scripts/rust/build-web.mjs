#!/usr/bin/env node
// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Build a Rust game, tool, or example for browsers: compile to WebAssembly, generate JavaScript bindings with the
// wasm-bindgen CLI pinned by the workspace lockfile, and write a static page that hosts the canvas behind a loading
// screen (`web-template.html` with `web-status.css` inlined, plus its fonts in `fonts/`). The output folder is
// self-contained and can be served by any static host (the site, GitHub Pages, `npx serve`).
//
//   node scripts/rust/build-web.mjs --example form-viewer [--release]
//   node joy-engine/scripts/rust/build-web.mjs --manifest-path Cargo.toml --package my-game --release
//
// Options:
//   --package <crate>        Crate to build (default: joy-engine, the engine crate).
//   --example <name>         Build an example; otherwise --bin <name>, otherwise the crate's cdylib library.
//   --bin <name>             Build a binary target.
//   --manifest-path <file>   Workspace Cargo.toml (default: the engine workspace).
//   --out <dir>              Output folder (default: <target>/web/<artifact>).
//   --release                Optimize for size with the `web-release` profile.
//   --dev                    Use the fast `dev` profile even when --release is given (development servers pass it so a
//                            workspace's build script keeps its title and canvas but builds quickly).
//   --no-default-features    Leave out the crate's default features in --release builds. Games make the engine's
//                            development tools a default feature, so production pages ship without them while --dev
//                            builds (and builds without --release) keep them.
//
// Games that cook FORM meshes do so in their Cargo build scripts (`joy-cook`); every browser build cooks, so this
// wrapper needs no extra step.
//   --title <text>           Page title (default: the artifact name).
//   --canvas <id>            Canvas element ID the game looks up (default: joy-canvas).
//
// Requires the wasm32-unknown-unknown target (`rustup target add wasm32-unknown-unknown`) and the wasm-bindgen CLI at
// the lockfile's version; set JOY_WASM_BINDGEN to its path when it is not on PATH.

import {spawnSync} from 'node:child_process';
import {copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, statSync, writeFileSync} from 'node:fs';
import {basename, dirname, relative, resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {parseArgs} from 'node:util';

import {prepareLuaBrowserRuntime} from './lua-web-build.mjs';
import {luaWasmEnvironment} from './lua-wasm-toolchain.mjs';

const scriptRoot = dirname(fileURLToPath(import.meta.url));
const engineRoot = resolve(scriptRoot, '../..');
const WASM_TARGET = 'wasm32-unknown-unknown';
// Licenses of third-party code and fonts compiled into the engine, relative to the engine root.
const THIRD_PARTY_LICENSES = [
  'crates/joy-physics/src/sdf/LICENSE-sdf-dcd-demo',
  'crates/joy-ui/fonts/Archivo-OFL.txt',
  'crates/joy-ui/fonts/ArchivoBlack-OFL.txt',
  'crates/joy-ui/fonts/JetBrainsMono-OFL.txt'
];
// Engine features whose code only some games link, by the crate that brings them in.
const GAME_SCRIPT_CRATE = 'joy-game-script';
const GAME_UI_CRATE = 'joy-game-ui';
// Notices for Ruin and everything it brings along, shipped with the games that draw pages.
const GAME_UI_NOTICES = 'crates/joy-game-ui/THIRD-PARTY-NOTICES.txt';
// Where a package keeps the typefaces its pages bundle, each with its license in a text file beside it.
const PAGE_FONTS = 'assets/ui/fonts';
// Fonts the page's loading screen uses, copied into `fonts/` beside it; the engine already embeds and licenses them.
const STATUS_FONTS = [
  'crates/joy-ui/fonts/ArchivoBlack-Regular.ttf',
  'crates/joy-ui/fonts/Archivo-Bold.ttf'
];
// Separates a page title's name from its subtitle ("MY GAME · The First Level").
const TITLE_SEPARATOR = ' \u00b7 ';
// The loading screen's kicker above every title; a subtitle that repeats it ("JOYFX EDITOR · Joy Engine") is dropped.
const LOADING_KICKER = 'Joy Engine';

const {values: options} = parseArgs({
  options: {
    package: {type: 'string', default: 'joy-engine'},
    example: {type: 'string'},
    bin: {type: 'string'},
    'manifest-path': {type: 'string', default: resolve(engineRoot, 'Cargo.toml')},
    out: {type: 'string'},
    release: {type: 'boolean', default: false},
    dev: {type: 'boolean', default: false},
    'no-default-features': {type: 'boolean', default: false},
    title: {type: 'string'},
    canvas: {type: 'string', default: 'joy-canvas'}
  }
});

if(options.example && options.bin) {
  fail('Choose either --example or --bin, not both.');
}
if(!/^[A-Za-z0-9_-]+$/.test(options.canvas)) {
  fail('--canvas must be a plain element ID.');
}

const manifestPath = resolve(options['manifest-path']);
const workspaceRoot = dirname(manifestPath);
const bindgen = findBindgen(requiredBindgenVersion(resolve(workspaceRoot, 'Cargo.lock')));
const metadata = cargoMetadata();
const selectedPackage = metadata.packages.find(entry => entry.name === options.package);
const featureArguments = exampleFeatureArguments();
const linkedCrates = listLinkedCrates();
// Games without scripting do not need a WASI toolchain.
const cargoEnvironment = linkedCrates.has(GAME_SCRIPT_CRATE) ? luaWasmEnvironment() : process.env;

const profile = options.release && !options.dev ? 'web-release' : 'dev';
const cargoArguments = ['rustc', '--manifest-path', manifestPath, '--target', WASM_TARGET, '--package', options.package, '--profile', profile];
// Production pages drop default features (a game's development tools); development builds keep them.
const dropDefaultFeatures = options['no-default-features'] && profile === 'web-release';
if(dropDefaultFeatures) {
  cargoArguments.push('--no-default-features');
}
if(options.example) {
  cargoArguments.push('--example', options.example, ...featureArguments);
} else if(options.bin) {
  cargoArguments.push('--bin', options.bin);
} else {
  cargoArguments.push('--lib');
}
// Exporting the constructor entry keeps wasm-ld from running C constructors before every exported call.
// The browser adapter invokes it once before the automatic wasm-bindgen start. Non-script builds need no adapter.
cargoArguments.push('--', '-Clink-arg=--export-if-defined=__wasm_call_ctors');
if(profile === 'web-release') {
  // Cargo's strip=symbols removes target_features before wasm-bindgen can discover reference types for standard
  // Wasm exception wrappers. Keep feature metadata through binding generation; remove final debug names below.
  cargoArguments.push('-Cstrip=debuginfo');
}
run('cargo', cargoArguments, cargoEnvironment);

const targetDirectory = metadata.target_directory;
const profileDirectory = resolve(targetDirectory, WASM_TARGET, profile === 'dev' ? 'debug' : profile);
const artifact = options.example ?? options.bin ?? options.package;
const wasmFile = options.example
  ? resolve(profileDirectory, 'examples', `${artifact}.wasm`)
  : resolve(profileDirectory, `${options.bin ?? options.package.replaceAll('-', '_')}.wasm`);
if(!existsSync(wasmFile)) {
  fail(`Expected ${relative(process.cwd(), wasmFile)}; library builds need crate-type = ["cdylib", "rlib"].`);
}

const outputDirectory = resolve(options.out ?? resolve(targetDirectory, 'web', artifact));
mkdirSync(outputDirectory, {recursive: true});
const moduleName = artifact.replaceAll('-', '_');
const bindgenArguments = ['--target', 'web', '--no-typescript', '--out-dir', outputDirectory, '--out-name', moduleName, wasmFile];
if(profile === 'web-release') {
  bindgenArguments.push('--remove-name-section');
}
run(bindgen.path, bindgenArguments);

const luaNotices = prepareLuaBrowserRuntime(outputDirectory, moduleName);

writeFileSync(resolve(outputDirectory, 'index.html'), pageHtml(options.title ?? artifact, moduleName, outputDirectory));
copyStatusFonts(outputDirectory);
copyFileSync(resolve(engineRoot, 'LICENSE'), resolve(outputDirectory, 'LICENSE'));
writeFileSync(resolve(outputDirectory, 'THIRD-PARTY-NOTICES.txt'), thirdPartyNotices() + luaNotices);
const featureNote = dropDefaultFeatures ? ', without default features' : '';
console.log(`Web build ready: ${relative(process.cwd(), outputDirectory) || '.'} (${basename(wasmFile)}, ${profile}${featureNote}).`);

/**
 * The page hosting the canvas: the template with its loading screen styles inlined, the title split into the loading
 * screen's heading and subtitle, and the module's uncompressed size for download progress.
 */
function pageHtml(title, moduleName, directory) {
  const template = readFileSync(resolve(scriptRoot, 'web-template.html'), 'utf8');
  const [heading, ...subtitleParts] = title.split(TITLE_SEPARATOR);
  const subtitle = subtitleParts.join(TITLE_SEPARATOR);
  const wasmName = `${moduleName}_bg.wasm`;
  const values = {
    title: escapeHtml(title),
    kicker: LOADING_KICKER,
    heading: escapeHtml(heading),
    subtitle: subtitle.toLowerCase() === LOADING_KICKER.toLowerCase() ? '' : escapeHtml(subtitle),
    canvas: options.canvas,
    module: `./${moduleName}.js`,
    wasm: `./${wasmName}`,
    wasm_bytes: String(statSync(resolve(directory, wasmName)).size),
    status_styles: readFileSync(resolve(scriptRoot, 'web-status.css'), 'utf8').trimEnd()
  };

  // One pass, so inlined styles are never scanned for placeholders.
  return template.replace(/\{\{(\w+)\}\}/g, (placeholder, name) => {
    if(!(name in values)) {
      fail(`web-template.html uses an unknown placeholder ${placeholder}.`);
    }
    return values[name];
  });
}

/** Copy the loading screen's fonts beside the page, where its stylesheet's relative URLs find them. */
function copyStatusFonts(directory) {
  const fontDirectory = resolve(directory, 'fonts');
  mkdirSync(fontDirectory, {recursive: true});
  for(const font of STATUS_FONTS) {
    copyFileSync(resolve(engineRoot, font), resolve(fontDirectory, basename(font)));
  }
}

/**
 * Licenses for the SDF collision reference implementation and embedded fonts, and for the page renderer in games that
 * link it, separated by a rule.
 */
function thirdPartyNotices() {
  const paths = linkedCrates.has(GAME_UI_CRATE) ? [...THIRD_PARTY_LICENSES, GAME_UI_NOTICES] : THIRD_PARTY_LICENSES;
  const licenses = [...paths.map(path => resolve(engineRoot, path)), ...pageFontLicenses()];
  const notices = licenses.map(path => readFileSync(path, 'utf8').trimEnd());
  return `${notices.join('\n\n----------------------------------------\n\n')}\n`;
}

/** Read the wasm-bindgen version the lockfile resolved; the CLI must match it exactly. */
function requiredBindgenVersion(lockfile) {
  if(!existsSync(lockfile)) {
    fail(`Missing ${lockfile}; run cargo once to create it.`);
  }
  const match = readFileSync(lockfile, 'utf8').match(/\[\[package\]\]\s*name = "wasm-bindgen"\s*version = "([^"]+)"/);
  if(!match) {
    fail(`${lockfile} does not depend on wasm-bindgen; is the crate a browser target?`);
  }
  return match[1];
}

/** Locate the wasm-bindgen CLI and confirm its version. */
function findBindgen(version) {
  const path = process.env.JOY_WASM_BINDGEN || 'wasm-bindgen';
  const result = spawnSync(path, ['--version'], {encoding: 'utf8'});
  const found = result.status === 0 ? result.stdout.trim().split(/\s+/).pop() : null;
  if(found !== version) {
    fail([
      found ? `wasm-bindgen ${found} found, but the lockfile needs ${version}.` : 'The wasm-bindgen CLI was not found.',
      `Install it with: cargo install wasm-bindgen-cli --version ${version} --locked`,
      'Then put it on PATH or set JOY_WASM_BINDGEN to its path.'
    ].join('\n'));
  }
  return {path, version};
}

/** Cargo's description of the workspace: its packages, and its target directory with CARGO_TARGET_DIR honored. */
function cargoMetadata() {
  const result = spawnSync('cargo', ['metadata', '--format-version', '1', '--no-deps', '--manifest-path', manifestPath], {encoding: 'utf8', maxBuffer: 64*1024*1024});
  if(result.status !== 0) {
    fail(result.stderr || 'cargo metadata failed.');
  }
  return JSON.parse(result.stdout);
}

/** License texts beside the typefaces the package's pages bundle. */
function pageFontLicenses() {
  const folder = selectedPackage && resolve(dirname(selectedPackage.manifest_path), PAGE_FONTS);
  if(!folder || !existsSync(folder)) {
    return [];
  }
  return readdirSync(folder).filter(name => name.endsWith('.txt')).sort().map(name => resolve(folder, name));
}

/** The features an example's target requires, which Cargo skips the example without. */
function exampleFeatureArguments() {
  const target = selectedPackage?.targets.find(entry => entry.name === options.example && entry.kind.includes('example'));
  const features = target?.['required-features'] ?? [];
  return features.length > 0 ? ['--features', features.join(',')] : [];
}

/** Names of the crates the selected package links in a browser build, resolved without building. */
function listLinkedCrates() {
  const dependencyArguments = ['tree', '--manifest-path', manifestPath, '--package', options.package, '--target', WASM_TARGET,
    '--edges', 'normal', '--prefix', 'none', '--format', '{p}', ...featureArguments];
  const result = spawnSync('cargo', dependencyArguments, {encoding: 'utf8', maxBuffer: 64*1024*1024});
  if(result.error || result.status !== 0) {
    fail(result.error?.message ?? result.stderr ?? 'cargo tree failed.');
  }
  return new Set(result.stdout.split('\n').map(line => line.split(' ')[0]));
}

function run(command, commandArguments, environment = process.env) {
  const result = spawnSync(command, commandArguments, {stdio: 'inherit', env: environment});
  if(result.error || result.status !== 0) {
    fail(result.error ? `${command}: ${result.error.message}` : `${command} exited with status ${result.status}.`);
  }
}

function escapeHtml(text) {
  return text.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;').replaceAll('"', '&quot;');
}

function fail(message) {
  console.error(message);
  process.exit(1);
}
