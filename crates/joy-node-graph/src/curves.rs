// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Color ramps and remap curves, sampled and baked into lookup tables for shaders. The arithmetic follows the retired
//! TypeScript version step for step (down to V8's `Math.hypot`), so tables come out bit for bit as they did.

use crate::params::{
    CurvePoint,
    ParamColor,
    RampStop,
};

/// The ramp's color at `t` (0…1), interpolated linearly between stops and held flat past the first and last stop.
///
/// `stops` must be sorted by position, as [`crate::coerce_param`] returns them.
///
/// # Panics
/// When `stops` is empty; coerced ramps always have two or more.
pub fn sample_ramp(stops: &[RampStop], t: f64) -> ParamColor {
    let first = stops[0];
    let last = stops[stops.len() - 1];
    if t <= first.position {
        return first.color;
    }
    if t >= last.position {
        return last.color;
    }
    for pair in stops.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if t > b.position {
            continue;
        }
        let span = b.position - a.position;
        let blend = if span <= 0.0 { 1.0 } else { (t - a.position) / span };
        return [0, 1, 2].map(|i| a.color[i] + (b.color[i] - a.color[i]) * blend);
    }
    last.color
}

/// A ramp baked into `count` RGBA entries (alpha 1) for upload to the GPU; entry `i` samples `t = i / (count - 1)`.
pub fn bake_ramp(stops: &[RampStop], count: usize) -> Vec<f32> {
    let mut table = Vec::with_capacity(count * 4);
    for i in 0..count {
        let color = sample_ramp(stops, i as f64 / (count as f64 - 1.0));
        table.extend([color[0] as f32, color[1] as f32, color[2] as f32, 1.0]);
    }
    table
}

/// A remap curve's value at `x`, with monotone cubic (Fritsch–Carlson) interpolation, so the curve never overshoots
/// between points: a monotone set of points always gives a monotone remap, which terrain curves rely on to avoid
/// inventing new ridges. `x` is clamped to the first and last point.
///
/// `points` must be sorted by x, as [`crate::coerce_param`] returns them.
///
/// # Panics
/// When `points` is empty; coerced curves always have two or more.
pub fn sample_curve(points: &[CurvePoint], x: f64) -> f64 {
    sample_with_tangents(points, &curve_tangents(points), x)
}

/// A curve baked into a `count`-entry lookup table over x = 0…1.
pub fn bake_curve(points: &[CurvePoint], count: usize) -> Vec<f32> {
    // The tangents depend on the points only; work them out once.
    let tangents = curve_tangents(points);
    (0..count).map(|i| sample_with_tangents(points, &tangents, i as f64 / (count as f64 - 1.0)) as f32).collect()
}

fn sample_with_tangents(points: &[CurvePoint], tangents: &[f64], x: f64) -> f64 {
    let count = points.len();
    if x <= points[0].x {
        return points[0].y;
    }
    if x >= points[count - 1].x {
        return points[count - 1].y;
    }

    let mut segment = 0;
    while segment < count - 2 && x > points[segment + 1].x {
        segment += 1;
    }
    let a = points[segment];
    let b = points[segment + 1];
    let width = b.x - a.x;
    if width <= 0.0 {
        return b.y;
    }

    // Cubic Hermite basis on the segment.
    let t = (x - a.x) / width;
    let t2 = t * t;
    let t3 = t2 * t;
    let h00 = (2.0 * t3) - (3.0 * t2) + 1.0;
    let h10 = t3 - (2.0 * t2) + t;
    let h01 = (-2.0 * t3) + (3.0 * t2);
    let h11 = t3 - t2;
    (h00 * a.y) + (h10 * width * tangents[segment]) + (h01 * b.y) + (h11 * width * tangents[segment + 1])
}

/// Fritsch–Carlson tangents: secant averages, zeroed at local extrema and limited so each segment stays monotone.
fn curve_tangents(points: &[CurvePoint]) -> Vec<f64> {
    let count = points.len();
    let secants: Vec<f64> = points
        .windows(2)
        .map(|pair| {
            let width = pair[1].x - pair[0].x;
            if width <= 0.0 { 0.0 } else { (pair[1].y - pair[0].y) / width }
        })
        .collect();

    let mut tangents = vec![0.0; count];
    if let (Some(first), Some(last)) = (secants.first(), secants.last()) {
        tangents[0] = *first;
        tangents[count - 1] = *last;
    }
    for i in 1..count.saturating_sub(1) {
        tangents[i] = if secants[i - 1] * secants[i] <= 0.0 { 0.0 } else { (secants[i - 1] + secants[i]) / 2.0 };
    }

    for i in 0..count.saturating_sub(1) {
        if secants[i] == 0.0 {
            tangents[i] = 0.0;
            tangents[i + 1] = 0.0;
            continue;
        }
        let alpha = tangents[i] / secants[i];
        let beta = tangents[i + 1] / secants[i];
        let length = js_hypot(alpha, beta);
        if length > 3.0 {
            let scale = 3.0 / length;
            tangents[i] = scale * alpha * secants[i];
            tangents[i + 1] = scale * beta * secants[i];
        }
    }
    tangents
}

/// V8's `Math.hypot(a, b)`: normalized by the larger value with Kahan summation. Can differ from the C library's
/// `hypot` in the last bit, which would move the tangent limit above.
fn js_hypot(a: f64, b: f64) -> f64 {
    if a.is_infinite() || b.is_infinite() {
        return f64::INFINITY;
    }
    if a.is_nan() || b.is_nan() {
        return f64::NAN;
    }
    let values = [a.abs(), b.abs()];
    let max = values[0].max(values[1]);
    if max == 0.0 {
        return 0.0;
    }
    let mut sum = 0.0;
    let mut compensation = 0.0;
    for value in values {
        let n = value / max;
        let summand = n * n - compensation;
        let preliminary = sum + summand;
        compensation = (preliminary - sum) - summand;
        sum = preliminary;
    }
    sum.sqrt() * max
}

#[cfg(test)]
#[path = "curves.test.rs"]
mod tests;
