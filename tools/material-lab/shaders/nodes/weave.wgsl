// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Weave: `count` warp threads (running down) crossing `count` weft threads (running across). At each crossing one
// passes over the other; a thread undulates along its length between over (high) and under (low), and the visible
// surface is whichever thread is on top. Lengths are in thread spacings. `count` is a multiple of the weave's repeat,
// so it tiles.

struct Params {
  weave: u32,
  count: i32,

  // Thread width as a share of the spacing.
  width: f32,
  fuzz: f32,
  variation: f32,
  seed: u32,
  pad0: u32,
  pad1: u32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var height: texture_storage_2d<r32float, write>;
@group(0) @binding(3) var threadIds: texture_storage_2d<r32float, write>;

const WEAVE_PLAIN = 0u;
const WEAVE_TWILL = 1u;
const WEAVE_BASKET = 2u;

const WARP_SALT = 0x3c6ef372u;
const WEFT_SALT = 0xa54ff53au;

// A thread that dips under its neighbor still shows at this share of the top.
const UNDER_HEIGHT = 0.45;

// Twisted plies: stripes across a thread, and turns per thread spacing.
const PLY_STRIPES = 1.5;
const PLY_TURNS = 2.0;

/**
 * Whether the warp thread `column` passes over the weft thread `row`.
 */
fn warpOnTop(column: i32, row: i32) -> bool {
  let crossing = wrapCell(vec2i(column, row), vec2i(params.count));
  switch(params.weave) {
    case WEAVE_TWILL: {
      // Over two, under two, stepping one along each row: diagonal ribs.
      return (crossing.x + crossing.y) % 4 < 2;
    }
    case WEAVE_BASKET: {
      // Plain weave with threads in pairs.
      return (crossing.x/2 + crossing.y/2) % 2 == 0;
    }
    default: {
      return (crossing.x + crossing.y) % 2 == 0;
    }
  }
}

/**
 * One thread's surface at a point `across` from its center and `along` its
 * length, both in spacings; `thread` is its index and `isWarp` its
 * direction. Returns (height, height without fuzz, distance from the
 * center line in half-widths).
 */
fn threadHeight(thread: i32, across: f32, along: f32, isWarp: bool, salt: u32) -> vec3f {
  let wrapped = wrapCell(vec2i(thread, 0), vec2i(params.count)).x;
  let traits = randomCell4(vec2i(wrapped, 0), params.seed ^ salt);

  // Interpolate between crossings, whose centers sit at half spacings.
  let t = along - 0.5;
  let crossing = i32(floor(t));
  let blend = smoothstep(0.0, 1.0, t - floor(t));
  let overHere = select(warpOnTop(crossing, thread), warpOnTop(thread, crossing), isWarp);
  let overNext = select(warpOnTop(crossing + 1, thread), warpOnTop(thread, crossing + 1), isWarp);
  let rise = mix(select(-1.0, 1.0, overHere == isWarp), select(-1.0, 1.0, overNext == isWarp), blend);

  // Uneven threads: each wanders sideways and varies in thickness and loft.
  let wanderHere = randomCell(vec2i(wrapped, wrapCell(vec2i(crossing, 0), vec2i(params.count)).x), params.seed ^ salt ^ 0x9e3779b9u);
  let wanderNext = randomCell(vec2i(wrapped, wrapCell(vec2i(crossing + 1, 0), vec2i(params.count)).x), params.seed ^ salt ^ 0x9e3779b9u);
  let wander = (mix(wanderHere, wanderNext, blend) - 0.5)*0.2*params.variation;
  let halfWidth = 0.5*params.width*(1.0 - 0.35*params.variation*traits.x);
  let offset = (across - wander)/halfWidth;
  if(abs(offset) >= 1.0) {
    return vec3f(0.0, 0.0, abs(offset));
  }

  // Round yarn, lifted over crossings and pressed down under them.
  let section = sqrt(1.0 - offset*offset);
  let loft = mix(UNDER_HEIGHT, 1.0, 0.5 + 0.5*rise)*(1.0 - 0.25*params.variation*traits.y);

  // Fuzz: twisted plies plus a little loose fiber.
  let ply = abs(sin(PI*(offset*PLY_STRIPES + along*PLY_TURNS + traits.z*4.0)));
  let fiber = fibreNoise(f32(thread) + 0.5 + across, along, salt);
  let detail = params.fuzz*(0.22*(ply - 0.6) + 0.12*fiber);
  return vec3f(max(section*(loft + detail), 0.0), section*loft, abs(offset));
}

// Fine fiber noise, stretched along the thread. Positions are across the whole cloth (0…count), so whole-number
// frequencies keep it seamless.
fn fibreNoise(across: f32, along: f32, salt: u32) -> f32 {
  let p = vec2f(across*16.0, along*2.0);
  return perlin(p, vec2i(params.count*16, params.count*2), params.seed ^ salt);
}

fn strongest(a: vec3f, b: vec3f) -> vec3f {
  return vec3f(max(a.xy, b.xy), min(a.z, b.z));
}

@compute @workgroup_size(8, 8)
fn weave(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(height);
  if(any(id.xy >= size)) {
    return;
  }
  let p = texelUv(id.xy, size)*f32(params.count);
  let cell = vec2i(floor(p));

  // Threads can wander past their own spacing, so check the neighbors too.
  var warp = vec3f(0.0, 0.0, 1e9);
  var weft = vec3f(0.0, 0.0, 1e9);
  for(var k = -1; k <= 1; k++) {
    let column = cell.x + k;
    warp = strongest(warp, threadHeight(column, p.x - (f32(column) + 0.5), p.y, true, WARP_SALT));
    let row = cell.y + k;
    weft = strongest(weft, threadHeight(row, p.y - (f32(row) + 0.5), p.x, false, WEFT_SALT));
  }

  // Warp is 1, weft 0, judged on the threads' bodies (fuzz would fray the border); in the gaps, whichever thread is
  // nearer.
  let lead = warp.y - weft.y + 0.02*(weft.z - warp.z);
  let thread = smoothstep(-0.01, 0.01, lead);
  textureStore(height, id.xy, vec4f(clamp(max(warp.x, weft.x), 0.0, 1.0), 0.0, 0.0, 0.0));
  textureStore(threadIds, id.xy, vec4f(thread, 0.0, 0.0, 0.0));
}
