// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Shading shared by the 3D preview, the 2D lit view and node thumbnails, so all three agree with each other and with
// joy-engine.
//
// `pbrDirect` is joy-engine's (shaders/rendering/pbr/pbr.wgsl), unchanged: GGX with a height-correlated Smith term,
// Schlick Fresnel and Lambertian diffuse, roughness squared before squaring again (α = roughness²). The display
// transform is the engine's default post-processing: AgX with the Punchy look at exposure 1
// (shaders/rendering/postprocessor/modules/ agx-tone-mapping.wgsl), then the sRGB encode.

/**
 * A metallic-roughness material's response to one light. The caller applies
 * light color, attenuation and shadowing. `base` is linear.
 */
fn pbrDirect(base: vec3f, metallic: f32, roughness: f32, n: vec3f, v: vec3f, l: vec3f) -> vec3f {
  let halfDirection = v + l;
  let h = halfDirection/max(length(halfDirection), 0.000001);
  let nv = max(dot(n, v), 0.0001);
  let nl = max(dot(n, l), 0.0);
  let nh = max(dot(n, h), 0.0);
  let vh = max(dot(v, h), 0.0);
  let a2 = pow(roughness, 4.0);
  let denominator = nh*nh*(a2 - 1.0) + 1.0;
  let distribution = a2/max(PI*denominator*denominator, 0.000000000001);
  let visibility = 0.5/max(nl*sqrt(nv*nv*(1.0 - a2) + a2) + nv*sqrt(nl*nl*(1.0 - a2) + a2), 0.0001);
  let f0 = mix(vec3f(0.04), base, metallic);
  let fresnel = f0 + (vec3f(1.0) - f0)*pow(1.0 - vh, 5.0);
  let diffuse = (vec3f(1.0) - fresnel)*(1.0 - metallic)*base/PI;
  return (diffuse + distribution*visibility*fresnel)*nl;
}

/**
 * The engine's environment Fresnel: Schlick with a roughness-limited
 * grazing term, used with a split-sum BRDF lookup.
 */
fn environmentFresnel(f0: vec3f, roughness: f32, nv: f32) -> vec3f {
  return f0 + (max(vec3f(1.0 - roughness), f0) - f0)*pow(1.0 - nv, 5.0);
}

/**
 * An analytic fit of the split-sum BRDF table (Karis, "Mobile"), for places
 * without a lookup texture (thumbnails). Returns (scale, bias).
 */
fn brdfApproximation(roughness: f32, nv: f32) -> vec2f {
  let c0 = vec4f(-1.0, -0.0275, -0.572, 0.022);
  let c1 = vec4f(1.0, 0.0425, 1.04, -0.04);
  let r = roughness*c0 + c1;
  let a004 = min(r.x*r.x, exp2(-9.28*nv))*r.x + r.y;
  return vec2f(-1.04, 1.04)*a004 + r.zw;
}

fn agxContrast(value: vec3f) -> vec3f {
  let valueSquared = value*value;
  let valueFourth = valueSquared*valueSquared;
  return 15.5*valueFourth*valueSquared - 40.14*valueFourth*value + 31.96*valueFourth - 6.868*valueSquared*value + 0.4298*valueSquared + 0.1191*value - 0.00232;
}

fn agxPunchy(color: vec3f) -> vec3f {
  let luma = dot(color, vec3f(0.2126, 0.7152, 0.0722));
  let contrastColor = pow(max(color, vec3f(0.0)), vec3f(1.35));
  return mix(vec3f(luma), contrastColor, 1.4);
}

/**
 * Linear HDR radiance to display-encoded sRGB: the engine's AgX Punchy.
 * The engine returns `pow(value, 2.2)` to a linear destination and lets the
 * swap chain encode; this writes to a plain 8-bit destination, so it returns the
 * encoded value directly.
 */
fn displayEncode(color: vec3f, exposure: f32) -> vec3f {
  let inset = mat3x3f(
    0.842479, 0.042328, 0.042375,
    0.078433, 0.878468, 0.078434,
    0.079224, 0.079166, 0.879142
  );
  let outset = mat3x3f(
    1.196879, -0.052896, -0.052972,
    -0.098020, 1.151904, -0.098043,
    -0.099029, -0.098961, 1.151073
  );
  var value = inset*max(color*exposure, vec3f(0.0));
  value = clamp((log2(max(value, vec3f(0.000001))) + 12.47393)/16.5, vec3f(0.0), vec3f(1.0));
  value = agxContrast(value);
  value = agxPunchy(value);
  value = max(outset*value, vec3f(0.0));
  return clamp(value, vec3f(0.0), vec3f(1.0));
}

/**
 * A tangent-space normal from height slopes. `slope` is the height change
 * per unit of texture space along x (right) and y (down); `relief` is how
 * much of the texture's width the full 0…1 height range spans.
 *
 * Green points up the image (the OpenGL convention), which is what
 * joy-engine's derivative tangent frame expects: its bitangent is
 * cross(normal, tangent), which points towards decreasing v, the top of
 * the image.
 */
fn heightNormal(slope: vec2f, relief: f32) -> vec3f {
  return normalize(vec3f(-slope.x*relief, slope.y*relief, 1.0));
}
