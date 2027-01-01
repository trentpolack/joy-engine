// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// The surface channels to the engine's maps:
//   normal  tangent-space, OpenGL convention (green up the image), from the
//           height's slopes (Sobel), scaled by relief × strength, with an
//           optional detail normal laid on top (whiteout blend);
//   orm     occlusion, roughness, metallic, as glTF packs them: occlusion is
//           the material's own times horizon-based cavity occlusion from
//           the height.
// Relief is how much of the tile's width the 0…1 height range spans, so the same material bakes the same normals and
// occlusion at any resolution.

struct Params {
  relief: f32,
  normalStrength: f32,
  occlusion: f32,
  occlusionRadius: f32,
  hasDetailNormal: u32,
  directions: u32,
  steps: u32,
  pad0: u32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var surface: texture_2d<f32>;
@group(0) @binding(3) var detailNormal: texture_2d<f32>;
@group(0) @binding(4) var normalOut: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(5) var ormOut: texture_storage_2d<rgba8unorm, write>;

fn heightAt(p: vec2i) -> f32 {
  return loadWrapped(surface, p).r;
}

@compute @workgroup_size(8, 8)
fn bakeSurface(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(normalOut);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);
  let sourceSize = vec2f(textureDimensions(surface));
  let p = vec2i(floor(uv*sourceSize));
  let channels = sampleWrapped(surface, uv);

  // Sobel slopes, in height per unit of texture space.
  let tl = heightAt(p + vec2i(-1, -1));
  let tc = heightAt(p + vec2i(0, -1));
  let tr = heightAt(p + vec2i(1, -1));
  let ml = heightAt(p + vec2i(-1, 0));
  let mr = heightAt(p + vec2i(1, 0));
  let bl = heightAt(p + vec2i(-1, 1));
  let bc = heightAt(p + vec2i(0, 1));
  let br = heightAt(p + vec2i(1, 1));
  let dx = ((tr + 2.0*mr + br) - (tl + 2.0*ml + bl))/8.0;
  let dy = ((bl + 2.0*bc + br) - (tl + 2.0*tc + tr))/8.0;
  let slope = vec2f(dx, dy)*sourceSize;
  var normal = heightNormal(slope, params.relief*params.normalStrength);
  if(params.hasDetailNormal == 1u) {
    let detail = sampleWrapped(detailNormal, uv).xyz*2.0 - 1.0;
    normal = normalize(vec3f(normal.xy + detail.xy, normal.z*detail.z));
  }

  // Horizon-based occlusion: in each direction, the steepest rise within the radius blocks that much of the sky.
  let center = channels.r;
  var blocked = 0.0;
  let directions = max(params.directions, 1u);
  let steps = max(params.steps, 1u);
  for(var d = 0u; d < directions; d++) {
    let angle = (f32(d) + 0.5)*TAU/f32(directions);
    let direction = vec2f(cos(angle), sin(angle));
    var horizon = 0.0;
    for(var s = 1u; s <= steps; s++) {
      let distance = params.occlusionRadius*f32(s)/f32(steps);
      let rise = (sampleWrapped(surface, uv + direction*distance).r - center)*params.relief;
      horizon = max(horizon, rise/distance);
    }
    blocked += horizon/sqrt(1.0 + horizon*horizon);
  }
  let cavity = 1.0 - blocked/f32(directions);
  let occlusion = channels.a*mix(1.0, cavity, params.occlusion);

  textureStore(normalOut, id.xy, vec4f(normal*0.5 + 0.5, 1.0));
  textureStore(ormOut, id.xy, clamp(vec4f(occlusion, channels.g, channels.b, 1.0), vec4f(0.0), vec4f(1.0)));
}
