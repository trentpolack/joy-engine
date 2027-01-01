// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The scripts new script nodes start with: short, commented, and a taste of what the language does. Tests compile
//! both.

/// Pixel Script: tint the input where tileable fBm noise is high.
pub const DEFAULT_PIXEL_SCRIPT: &str = "# Runs once for every pixel, FORM-style.
# Tints input A with verdigris wherever tileable cloud noise is high.
param scale = 6 meta(min=1, max=32, step=1)
param amount = 0.8 meta(min=0, max=1, step=0.01)
param tint = rgba(0.35, 0.72, 0.62, 1)

wrangle pixels in a as p {
  # fbm is about -1…1 and seamless across the tile.
  let clouds = fbm(p.uv, scale, 5)*0.5 + 0.5
  let mask = smoothstep(0.5, 0.8, clouds)*amount
  p.color = mix(p.color, tint, mask)
  p.value = mask   # the Gray output
}
";

/// Material Script: puddles that fill the low ground below a water level, darkening the base color and making the
/// surface glossy.
pub const DEFAULT_MATERIAL_SCRIPT: &str = "# Wrangles a whole material, one pixel at a time.
# Puddles: water fills the low ground below a level.
param level = 0.45 meta(min=0, max=1, step=0.01)
param darken = 0.5 meta(min=0, max=1, step=0.01)
param water = rgba(0.35, 0.4, 0.45, 1)

wrangle pixels in material as p {
  # A wobbly shoreline from a little tileable noise.
  let shore = level + fbm(p.uv, 8, 3)*0.04
  let wet = 1 - smoothstep(shore - 0.06, shore, p.height)
  if wet > 0 {
    p.baseColor = mix(p.baseColor, p.baseColor*water, wet*darken)
    p.roughness = mix(p.roughness, 0.04, wet)
    p.height = mix(p.height, max(p.height, shore), wet)   # flat water
  }
}
";
