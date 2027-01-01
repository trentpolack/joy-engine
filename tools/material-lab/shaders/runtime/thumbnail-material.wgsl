// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// A material drawn as a lit ball in one slot of the thumbnail atlas: the tile wraps twice around and once top to
// bottom, with normals from its height, the engine's GGX for a key light and a soft sky for ambient and reflections,
// then the engine's display transform. Small and cheap, but it reads as the material rather than as six maps.

struct Params {
  size: u32,
  originX: u32,
  originY: u32,
  pad0: u32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var albedo: texture_2d<f32>;
@group(0) @binding(3) var surface: texture_2d<f32>;
@group(0) @binding(4) var emissive: texture_2d<f32>;
@group(0) @binding(5) var atlas: texture_storage_2d<rgba8unorm, write>;

const BALL_RADIUS = 0.86;
const BALL_RELIEF = 0.03;
const BACKGROUND = vec3f(0.106, 0.161, 0.239);
const KEY_DIRECTION = vec3f(-0.45, 0.62, 0.64);
const KEY_COLOR = vec3f(2.6, 2.5, 2.35);
const SAMPLES = 2;

@compute @workgroup_size(8, 8)
fn thumbnailMaterial(@builtin(global_invocation_id) id: vec3u) {
  if(any(id.xy >= vec2u(params.size))) {
    return;
  }

  // 2 × 2 supersampling smooths the ball's silhouette.
  var color = vec3f(0.0);
  for(var sy = 0; sy < SAMPLES; sy++) {
    for(var sx = 0; sx < SAMPLES; sx++) {
      let offset = (vec2f(f32(sx), f32(sy)) + 0.5)/f32(SAMPLES);
      color += shadeBall((vec2f(id.xy) + offset)/f32(params.size));
    }
  }
  color /= f32(SAMPLES*SAMPLES);
  textureStore(atlas, id.xy + vec2u(params.originX, params.originY), vec4f(color, 1.0));
}

fn shadeBall(pixel: vec2f) -> vec3f {
  let p = vec2f(pixel.x*2.0 - 1.0, 1.0 - pixel.y*2.0);
  let d2 = dot(p, p);
  if(d2 >= BALL_RADIUS*BALL_RADIUS) {
    return BACKGROUND*(1.0 - 0.25*length(p));
  }

  // Sphere point, normal and the tile's coordinates on it.
  let n = vec3f(p, sqrt(BALL_RADIUS*BALL_RADIUS - d2))/BALL_RADIUS;
  let uv = vec2f((atan2(n.x, n.z)/TAU + 0.5)*2.0, acos(clamp(n.y, -1.0, 1.0))/PI);
  let tangent = normalize(vec3f(n.z, 0.0, -n.x) + vec3f(1e-5, 0.0, 0.0));
  let bitangent = normalize(cross(n, tangent));

  // Normal from height: central differences one texel apart.
  let texel = 1.0/vec2f(textureDimensions(surface));
  let hx = sampleWrapped(surface, uv + vec2f(texel.x, 0.0)).r - sampleWrapped(surface, uv - vec2f(texel.x, 0.0)).r;
  let hy = sampleWrapped(surface, uv + vec2f(0.0, texel.y)).r - sampleWrapped(surface, uv - vec2f(0.0, texel.y)).r;
  let slope = vec2f(hx, hy)/(2.0*texel);
  let local = heightNormal(slope, BALL_RELIEF);
  let normal = normalize(tangent*local.x + bitangent*local.y + n*local.z);

  let base = srgbToLinear(sampleWrapped(albedo, uv).rgb);
  let channels = sampleWrapped(surface, uv);
  let roughness = clamp(channels.g, 0.045, 1.0);
  let metallic = clamp(channels.b, 0.0, 1.0);
  let occlusion = clamp(channels.a, 0.0, 1.0);
  let emission = srgbToLinear(sampleWrapped(emissive, uv).rgb);

  let v = vec3f(0.0, 0.0, 1.0);
  var radiance = pbrDirect(base, metallic, roughness, normal, v, normalize(KEY_DIRECTION))*KEY_COLOR;

  // Sky: bright overhead, dim below; reflections blur towards the irradiance.
  let nv = max(dot(normal, v), 0.0001);
  let f0 = mix(vec3f(0.04), base, metallic);
  let fresnel = environmentFresnel(f0, roughness, nv);
  let irradiance = sky(normal.y)*0.85;
  let reflected = reflect(-v, normal);
  let specularLight = mix(sky(reflected.y), irradiance, roughness*roughness);
  let brdf = brdfApproximation(roughness, nv);
  let diffuse = (vec3f(1.0) - fresnel)*(1.0 - metallic)*base*irradiance;
  radiance += (diffuse + specularLight*(f0*brdf.x + vec3f(brdf.y)))*occlusion;
  radiance += emission;
  return displayEncode(radiance, 1.0);
}

fn sky(y: f32) -> vec3f {
  let up = vec3f(0.85, 0.92, 1.05);
  let horizon = vec3f(0.55, 0.55, 0.58);
  let ground = vec3f(0.12, 0.11, 0.1);
  return select(mix(horizon, ground, clamp(-y*2.5, 0.0, 1.0)), mix(horizon, up, clamp(y, 0.0, 1.0)), y >= 0.0);
}
