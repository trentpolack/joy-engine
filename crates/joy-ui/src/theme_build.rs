// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Build-only UI asset compiler. Values enter Rust and the style sheets through validated JSON, never hand-maintained
//! copies.

use serde_json::{
    Map,
    Value,
};

/// The bundled typefaces' CSS family names (`src/fonts.rs`). Theme selections must resolve before shipping.
const BUNDLED_FAMILIES: [&str; 3] = ["Archivo", "Archivo Black", "JetBrains Mono"];

/// Generate the theme's constants from the asset documents, reporting invalid data with its file and field path.
/// `palettes` are the additional palettes as `(file name, document)`, each with `name`, `dark`, and an `editor` object holding
/// exactly the default theme's editor keys.
pub fn generate(theme: &str, layout: &str, palettes: &[(&str, &str)]) -> Result<String, String> {
    let theme: Value = serde_json::from_str(theme).map_err(|error| format!("theme-default.json: {error}"))?;
    let layout: Value = serde_json::from_str(layout).map_err(|error| format!("layout.json: {error}"))?;
    let theme = object(&theme, "theme-default.json", &["editor", "fonts"])?;
    let layout = object(&layout, "layout.json", &["type", "space", "control_height"])?;
    let mut source =
        String::from("// Generated from assets/ui/theme-default.json and layout.json; edit those assets.\n");
    editor_palettes(&mut source, theme, palettes)?;
    style_tokens(&mut source, &theme["fonts"], layout)?;
    Ok(source)
}

/// `STYLE_TOKENS`: the fonts and measures as custom properties.
fn style_tokens(source: &mut String, fonts: &Value, layout: &Map<String, Value>) -> Result<(), String> {
    let mut declarations = Vec::new();
    for (key, fallback) in [("ui", "sans-serif"), ("display", "sans-serif"), ("code", "monospace")] {
        let fonts = object(fonts, "theme-default.json.fonts", &["ui", "display", "code"])?;
        let family = fonts[key].as_str().filter(|family| BUNDLED_FAMILIES.contains(family)).ok_or_else(|| {
            format!("theme-default.json.fonts.{key}: expected a bundled font family ({})", BUNDLED_FAMILIES.join(", "))
        })?;
        declarations.push(format!("--joy-type-{key}: \"{family}\", {fallback};"));
    }
    for (group, prefix) in [("type", "--joy-type-"), ("space", "--joy-space-")] {
        let path = format!("layout.json.{group}");
        for (key, value) in object(&layout[group], &path, &[])? {
            identifier(key, &path)?;
            declarations.push(format!("{prefix}{key}: {}px;", pixels(value, &format!("{path}.{key}"))?));
        }
    }
    declarations
        .push(format!("--joy-control: {}px;", pixels(&layout["control_height"], "layout.json.control_height")?));
    let sheet = format!(":root {{ {} }}\n", declarations.join(" "));
    source.push_str(&format!(
        "/// The shared typefaces, text sizes, spacing, and control height as a style sheet of custom properties, in \
         logical pixels.\npub const STYLE_TOKENS: &str = {sheet:?};\n"
    ));
    Ok(())
}

fn pixels(value: &Value, path: &str) -> Result<f64, String> {
    value
        .as_f64()
        .filter(|value| value.is_finite() && *value >= 0.0)
        .ok_or_else(|| format!("{path}: expected a finite number of at least 0"))
}

fn object<'a>(value: &'a Value, path: &str, fields: &[&str]) -> Result<&'a Map<String, Value>, String> {
    let object = value
        .as_object()
        .filter(|object| !object.is_empty())
        .ok_or_else(|| format!("{path}: expected a nonempty object"))?;
    if !fields.is_empty() {
        for field in fields {
            if !object.contains_key(*field) {
                return Err(format!("{path}.{field}: missing required field"));
            }
        }
        for key in object.keys() {
            if !fields.contains(&key.as_str()) {
                return Err(format!("{path}.{key}: unknown field"));
            }
        }
    }
    Ok(object)
}

/// Require `key` to make a Rust and CSS name.
fn identifier(key: &str, path: &str) -> Result<(), String> {
    let valid = key.starts_with(|character: char| character.is_ascii_lowercase())
        && key
            .bytes()
            .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit() || character == b'_');
    if valid {
        Ok(())
    } else {
        Err(format!("{path}.{key}: expected a name containing lowercase letters, digits, and underscores"))
    }
}

/// The `Palette` record, the Joy palette (the default theme's `editor` colors) and every additional palette as constants
/// in `palettes`, and `colors`: one function per color returning the active palette's value.
fn editor_palettes(source: &mut String, theme: &Map<String, Value>, extra: &[(&str, &str)]) -> Result<(), String> {
    let default = &theme["editor"];
    let keys: Vec<String> = object(default, "theme-default.json.editor", &[])?.keys().cloned().collect();
    let fields: Vec<&str> = keys.iter().map(String::as_str).collect();
    source.push_str(
        "/// A color palette: every editor, lab, syntax, and development overlay color. Select one with \
         [`set_palette`].\n#[derive(Clone, Copy, Debug, PartialEq)]\npub struct Palette {\n    /// Display name.\n    \
         pub name: &'static str,\n    /// Whether its surfaces are dark.\n    pub dark: bool,\n",
    );
    for key in &keys {
        identifier(key, "theme-default.json.editor")?;
        source.push_str(&format!("    /// `editor.{key}`.\n    pub {key}: Color,\n"));
    }
    source.push_str(&format!(
        "}}\nimpl Palette {{\n    /// Every color with its name in `theme-default.json`'s `editor` section.\n    \
         pub fn named_colors(&self) -> [(&'static str, Color); {}] {{\n        [{}]\n    }}\n}}\n",
        keys.len(),
        keys.iter().map(|key| format!("({key:?}, self.{key})")).collect::<Vec<_>>().join(", ")
    ));
    source.push_str("/// The bundled palettes.\npub mod palettes {\n    use super::{Color, Palette};\n");
    let mut names = Vec::new();
    let mut constant = |source: &mut String, name: &str, dark: bool, colors: &Map<String, Value>, path: &str| {
        let identifier = name.to_ascii_uppercase().replace(' ', "_");
        source.push_str(&format!(
            "    /// The {name} palette.\n    pub const {identifier}: Palette = Palette {{\n        name: {name:?},\n        dark: {dark},\n"
        ));
        for key in &keys {
            let color = hex_color(&colors[key], &format!("{path}.{key}"))?;
            source.push_str(&format!("        {key}: {color},\n"));
        }
        source.push_str("    };\n");
        names.push(identifier);
        Ok::<(), String>(())
    };
    constant(source, "Joy", true, object(default, "theme-default.json.editor", &[])?, "theme-default.json.editor")?;
    for (file, text) in extra {
        let mut document: Value = serde_json::from_str(text).map_err(|error| format!("{file}: {error}"))?;
        // Typography is shared by every palette. Never silently discard a palette-specific override.
        if let Some(fonts) = document.as_object_mut().and_then(|palette| palette.remove("fonts"))
            && fonts != theme["fonts"]
        {
            return Err(format!("{file}.fonts: expected the shared fonts from theme-default.json"));
        }
        let document = object(&document, file, &["name", "dark", "editor"])?;
        let name = document["name"]
            .as_str()
            .filter(|name| !name.trim().is_empty())
            .ok_or_else(|| format!("{file}.name: expected text"))?;
        let dark = document["dark"].as_bool().ok_or_else(|| format!("{file}.dark: expected a boolean"))?;
        let path = format!("{file}.editor");
        constant(source, name, dark, object(&document["editor"], &path, &fields)?, &path)?;
    }
    source.push_str(&format!(
        "    /// Every palette, the default first.\n    pub const ALL: [Palette; {}] = [{}];\n}}\n",
        names.len(),
        names.join(", ")
    ));
    source.push_str(
        "/// The active palette's editor, lab, syntax, and development overlay colors.\npub mod colors {\n    \
         use super::Color;\n",
    );
    for key in &keys {
        source.push_str(&format!(
            "    /// The active palette's `editor.{key}`.\n    pub fn {key}() -> Color {{\n        \
             super::active_palette().{key}\n    }}\n"
        ));
    }
    source.push_str("}\n");
    Ok(())
}

/// A `Color::from_rgb_hex` expression for a `#RRGGBB` string.
fn hex_color(value: &Value, path: &str) -> Result<String, String> {
    let hex = value
        .as_str()
        .and_then(|value| value.strip_prefix('#'))
        .filter(|hex| hex.len() == 6 && hex.bytes().all(|digit| digit.is_ascii_hexdigit()))
        .ok_or_else(|| format!("{path}: expected an RGB color in #RRGGBB form"))?;
    Ok(format!("Color::from_rgb_hex(0x{hex})"))
}

#[cfg(test)]
#[path = "theme_build.test.rs"]
mod tests;
