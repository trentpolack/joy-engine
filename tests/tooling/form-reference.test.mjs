// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// The FORM guide's keyword list and built-in table must match the engine's language catalog, which also drives the
// evaluator's built-in names, completion, and hover text. A stale guide documents functions the evaluator refuses.

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { generatedGuide, readCatalog, renderSections, updateGuide } from '../../scripts/form-reference.mjs';

test('the FORM reference lists every keyword and built-in function of the language catalog', () => {
  const { current, expected } = generatedGuide();
  assert.equal(current, expected, 'docs/rust-form.md is stale; run node scripts/form-reference.mjs --write');
});

test('Windows checkouts produce the same FORM catalog and preserve reference line endings', () => {
  const source = readFileSync(new URL('../../crates/joy-form/src/language_information.rs', import.meta.url), 'utf8');
  const guide = readFileSync(new URL('../../docs/rust-form.md', import.meta.url), 'utf8');
  const lfSource = source.replaceAll('\r\n', '\n');
  const lfGuide = guide.replaceAll('\r\n', '\n');
  const catalog = readCatalog(lfSource);
  const windowsCatalog = readCatalog(lfSource.replaceAll('\n', '\r\n'));
  assert.deepEqual(windowsCatalog, catalog);

  const sections = renderSections(windowsCatalog);
  const windowsGuide = lfGuide.replaceAll('\n', '\r\n');
  assert.equal(updateGuide(windowsGuide, sections), windowsGuide);

  // Stale sections must also regenerate without introducing mixed line endings.
  const staleGuide = windowsGuide.replace('<!-- form-keywords:start -->', '<!-- form-keywords:start -->\r\nobsolete');
  assert.equal(updateGuide(staleGuide, sections), windowsGuide);
});
