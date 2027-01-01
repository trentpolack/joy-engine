// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Normal: a tangent-space normal map from a height, encoded n*0.5 + 0.5. Slopes are Sobel (smoother than plain
// differences) one output texel either side, and `heightNormal` from the shading library gives the same normals the
// preview lights.

struct Params {
  relief: f32,

  // 1 keeps green pointing up the image (OpenGL); -1 flips it (DirectX).
  greenSign: f32,
  pad0: f32,
  pad1: f32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var heights: texture_2d<f32>;
@group(0) @binding(3) var destination: texture_storage_2d<rgba32float, write>;

fn heightAt(uv: vec2f) -> f32 {
  return sampleWrapped(heights, uv).r;
}

/**
 * Sobel slope of the height, in height per tile width along x (right) and
 * y (down).
 */
fn heightSlope(uv: vec2f, texel: vec2f) -> vec2f {
  let topLeft = heightAt(uv + vec2f(-texel.x, -texel.y));
  let top = heightAt(uv + vec2f(0.0, -texel.y));
  let topRight = heightAt(uv + vec2f(texel.x, -texel.y));
  let left = heightAt(uv + vec2f(-texel.x, 0.0));
  let right = heightAt(uv + vec2f(texel.x, 0.0));
  let bottomLeft = heightAt(uv + vec2f(-texel.x, texel.y));
  let bottom = heightAt(uv + vec2f(0.0, texel.y));
  let bottomRight = heightAt(uv + vec2f(texel.x, texel.y));
  let dx = (topRight + 2.0*right + bottomRight) - (topLeft + 2.0*left + bottomLeft);
  let dy = (bottomLeft + 2.0*bottom + bottomRight) - (topLeft + 2.0*top + topRight);
  return vec2f(dx, dy)*0.125/texel;
}

@compute @workgroup_size(8, 8)
fn normalMap(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(destination);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);
  let n = heightNormal(heightSlope(uv, 1.0/vec2f(size)), params.relief);
  textureStore(destination, id.xy, vec4f(n.x*0.5 + 0.5, n.y*params.greenSign*0.5 + 0.5, n.z*0.5 + 0.5, 1.0));
}
