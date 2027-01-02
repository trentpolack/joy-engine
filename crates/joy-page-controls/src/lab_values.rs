// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! UI-free value rules behind the page's value controls: exact number text, numeric draft validation, keyboard and scrub steps,
//! and linear/sRGB color conversion.
//!
//! Authored values are `f64` and are never rounded for display: number text is the shortest text that reads back as
//! the same value (JavaScript `String(number)`), so an exact field shows every authored digit. Colors are authored as
//! linear RGBA; the sRGB conversions here only feed swatches and pickers, and only an explicit picker choice writes
//! converted values back.

use joy_core::color::{
    linear_to_srgb,
    srgb_to_linear,
};
use joy_core::math::deterministic;

/// Multiplier for Shift + arrow (fine) steps; integer fields step by one instead.
pub const FINE_STEP_FACTOR: f64 = 0.1;

/// Multiplier for Alt + arrow (coarse) steps.
pub const COARSE_STEP_FACTOR: f64 = 10.0;

/// Pointer travel, in logical points, that scrubs a number by one (scaled) step.
pub const SCRUB_POINTS_PER_STEP: f32 = 2.0;

/// The message for drafts that are not numbers at all.
pub const NOT_A_NUMBER_MESSAGE: &str = "Enter a finite number.";

/// The message shown when an action needs every numeric draft repaired first.
pub const REPAIR_DRAFTS_MESSAGE: &str = "Correct the highlighted numeric field before continuing.";

/// Bounds and rules a numeric draft must satisfy before it replaces an accepted value.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NumericRules {
    /// Smallest accepted value, inclusive.
    pub minimum: Option<f64>,
    /// Largest accepted value, inclusive.
    pub maximum: Option<f64>,
    /// Whether only whole numbers are accepted.
    pub integer: bool,
}

impl NumericRules {
    /// Rules with inclusive bounds.
    pub fn bounded(minimum: f64, maximum: f64) -> Self {
        Self {
            minimum: Some(minimum),
            maximum: Some(maximum),
            integer: false,
        }
    }

    /// Clamp `value` into the bounds (non-finite bounds are ignored).
    pub fn clamp(&self, value: f64) -> f64 {
        let mut value = value;
        if let Some(maximum) = self.maximum.filter(|bound| bound.is_finite()) {
            value = value.min(maximum);
        }
        if let Some(minimum) = self.minimum.filter(|bound| bound.is_finite()) {
            value = value.max(minimum);
        }
        value
    }

    /// Whether the bounds describe a usable slider range (both finite, maximum above minimum).
    pub fn slider_range(&self) -> Option<std::ops::RangeInclusive<f64>> {
        match (self.minimum, self.maximum) {
            (Some(minimum), Some(maximum)) if minimum.is_finite() && maximum.is_finite() && maximum > minimum => {
                Some(minimum..=maximum)
            }
            _ => None,
        }
    }
}

/// The range a slider covers, which may be narrower than what its exact field accepts, and how its travel is divided.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliderScale {
    /// The value at the slider's start.
    pub low: f64,
    /// The value at its end.
    pub high: f64,
    /// Snap to multiples of this from `low`; ignored when logarithmic.
    pub step: Option<f64>,
    /// Divide the travel by ratio instead of evenly. `low` must be above zero.
    pub logarithmic: bool,
}

impl SliderScale {
    /// Where `value` sits along the slider, 0…1.
    pub fn fraction(&self, value: f64) -> f64 {
        let fraction = if self.logarithmic {
            deterministic::ln(value / self.low) / deterministic::ln(self.high / self.low)
        } else {
            (value - self.low) / (self.high - self.low)
        };
        if fraction.is_finite() { fraction.clamp(0.0, 1.0) } else { 0.0 }
    }

    /// The value at `fraction` along the slider: on a step, or else to four significant digits, so fields stay readable.
    pub fn value(&self, fraction: f64) -> f64 {
        if self.logarithmic {
            return four_digits(self.low * deterministic::powf(self.high / self.low, fraction));
        }
        let value = self.low + (fraction * (self.high - self.low));
        match self.step {
            Some(step) => snapped_slider_value(value, self.low, self.high, Some(step)),
            None => four_digits(value),
        }
    }
}

fn four_digits(value: f64) -> f64 {
    format!("{value:.3e}").parse().unwrap_or(value)
}

/// Format a number as JavaScript's `String(number)` does: the shortest text that parses back to the same value, in
/// positional notation for exponents from -7 to 20 and in exponent notation (`1e+21`, `5e-7`) beyond. Negative zero
/// formats as `0`.
pub fn format_number(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if value.is_infinite() {
        return if value > 0.0 { "Infinity".to_owned() } else { "-Infinity".to_owned() };
    }
    if value == 0.0 {
        return "0".to_owned();
    }
    // `{:e}` prints the shortest round-trip digits as `d.ddde<exponent>`.
    let scientific = format!("{:e}", value.abs());
    let (mantissa, exponent) = scientific.split_once('e').expect("Rust always prints an exponent with {:e}");
    let exponent: i32 = exponent.parse().expect("Rust prints a decimal exponent");
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let digit_count = digits.len() as i32;
    // The decimal point sits after `point` digits (ECMAScript Number::toString's n).
    let point = exponent + 1;
    let mut text = String::new();
    if value < 0.0 {
        text.push('-');
    }
    if digit_count <= point && point <= 21 {
        text.push_str(&digits);
        text.extend(std::iter::repeat_n('0', (point - digit_count) as usize));
    } else if 0 < point && point <= 21 {
        text.push_str(&digits[..point as usize]);
        text.push('.');
        text.push_str(&digits[point as usize..]);
    } else if -6 < point && point <= 0 {
        text.push_str("0.");
        text.extend(std::iter::repeat_n('0', (-point) as usize));
        text.push_str(&digits);
    } else {
        text.push_str(&digits[..1]);
        if digit_count > 1 {
            text.push('.');
            text.push_str(&digits[1..]);
        }
        text.push('e');
        text.push(if exponent < 0 { '-' } else { '+' });
        text.push_str(&exponent.abs().to_string());
    }
    text
}

/// Read a numeric draft: surrounding whitespace is ignored and the text must be one decimal number (`12`, `-0.5`,
/// `.25`, `1e-3`). Returns `None` for anything else, including infinities and `NaN`.
pub fn parse_number(text: &str) -> Option<f64> {
    let trimmed = text.trim();
    let plain = trimmed.strip_prefix(['-', '+']).unwrap_or(trimmed);
    // Rust also reads `inf`, `infinity`, and `nan`; HTML number fields do not.
    if plain.is_empty() || !plain.starts_with(|character: char| character.is_ascii_digit() || character == '.') {
        return None;
    }
    trimmed.parse::<f64>().ok().filter(|value| value.is_finite())
}

/// Validate a numeric draft against `rules`, returning the accepted value or the message to show beside the field.
pub fn validate_draft(text: &str, rules: &NumericRules) -> Result<f64, String> {
    let value = parse_number(text).ok_or_else(|| NOT_A_NUMBER_MESSAGE.to_owned())?;
    if rules.integer && value.fract() != 0.0 {
        return Err("Enter a whole number.".to_owned());
    }
    if let Some(minimum) = rules.minimum
        && value < minimum
    {
        return Err(format!("Value must be greater than or equal to {}.", format_number(minimum)));
    }
    if let Some(maximum) = rules.maximum
        && value > maximum
    {
        return Err(format!("Value must be less than or equal to {}.", format_number(maximum)));
    }
    Ok(value)
}

/// Keyboard modifiers that scale a numeric step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StepScale {
    /// The authored step.
    #[default]
    Normal,
    /// Shift: a tenth of the step (one for integer fields).
    Fine,
    /// Alt: ten steps.
    Coarse,
}

impl StepScale {
    /// The scale for a key press's modifiers; Shift wins over Alt.
    pub fn from_modifiers(modifiers: egui::Modifiers) -> Self {
        Self::from_keys(modifiers.shift, modifiers.alt)
    }

    /// The scale while Shift or Alt is held; Shift wins.
    pub fn from_keys(shift: bool, alt: bool) -> Self {
        match (shift, alt) {
            (true, _) => Self::Fine,
            (false, true) => Self::Coarse,
            (false, false) => Self::Normal,
        }
    }

    /// The step multiplier for a field.
    pub fn factor(self, integer: bool) -> f64 {
        match self {
            Self::Normal => 1.0,
            Self::Fine if integer => 1.0,
            Self::Fine => FINE_STEP_FACTOR,
            Self::Coarse => COARSE_STEP_FACTOR,
        }
    }
}

/// One arrow-key step from `value`: `direction` is +1 or -1, the step falls back to 0.1 when not positive, the result
/// is clamped to the rules and rounded to 12 significant digits (`Number(value.toPrecision(12))`) so repeated fine
/// steps do not accumulate binary noise. Fine values need not be multiples of the step.
pub fn stepped_value(value: f64, step: f64, scale: StepScale, direction: f64, rules: &NumericRules) -> f64 {
    let step = if step > 0.0 { step } else { 0.1 };
    let next = rules.clamp(value + (direction * step * scale.factor(rules.integer)));
    let next = round_significant(next, 12);
    if rules.integer { next.round() } else { next }
}

/// The value after scrubbing `points` logical points horizontally from `start`: one scaled step per
/// [`SCRUB_POINTS_PER_STEP`], clamped and rounded like [`stepped_value`].
pub fn scrubbed_value(start: f64, points: f32, step: f64, scale: StepScale, rules: &NumericRules) -> f64 {
    let steps = (points / SCRUB_POINTS_PER_STEP).trunc() as f64;
    if steps == 0.0 {
        return start;
    }
    stepped_value(start, step * steps.abs(), scale, steps.signum(), rules)
}

/// Snap a slider edit to steps anchored at its minimum, keeping both endpoints reachable. Generated values use the
/// decimal precision of the minimum and step, so binary arithmetic noise does not become authored digits.
pub(crate) fn snapped_slider_value(value: f64, minimum: f64, maximum: f64, step: Option<f64>) -> f64 {
    if value <= minimum {
        return minimum;
    }
    if value >= maximum {
        return maximum;
    }
    let Some(step) = step.filter(|step| step.is_finite() && *step > 0.0) else {
        return value;
    };
    let snapped = minimum + (((value - minimum) / step).round() * step);
    if !snapped.is_finite() || !minimum.is_finite() {
        return snapped.clamp(minimum, maximum);
    }

    // Keep explicitly fine steps and offset bounds intact; a fixed significant-digit limit could erase either.
    let precision = decimal_places(minimum).max(decimal_places(step));
    let rounded = format!("{snapped:.precision$}").parse::<f64>().unwrap_or(snapped);
    rounded.clamp(minimum, maximum)
}

/// Fractional digits needed by a finite value's shortest decimal representation, including small exponents.
fn decimal_places(value: f64) -> usize {
    let scientific = format!("{value:e}");
    let (mantissa, exponent) = scientific.split_once('e').expect("Rust always prints an exponent with {:e}");
    let exponent: i32 = exponent.parse().expect("Rust prints a decimal exponent");
    let fraction = mantissa.split_once('.').map_or(0, |(_, fraction)| fraction.len()) as i32;
    (fraction - exponent).max(0) as usize
}

/// Round to `digits` significant decimal digits, as JavaScript's `Number(value.toPrecision(digits))`.
pub fn round_significant(value: f64, digits: usize) -> f64 {
    if !value.is_finite() || value == 0.0 || digits == 0 {
        return value;
    }
    format!("{value:.precision$e}", precision = digits - 1).parse().unwrap_or(value)
}

// ---------------------------------------------------------------------------------------------------------------------
// Colors
// ---------------------------------------------------------------------------------------------------------------------

/// Encode a linear channel for display: clamped to 0–1, then the sRGB transfer function.
pub fn linear_to_display(value: f64) -> f64 {
    linear_to_srgb(value.clamp(0.0, 1.0))
}

/// Decode a display (sRGB) channel in 0–1 to linear.
pub fn display_to_linear(value: f64) -> f64 {
    srgb_to_linear(value)
}

/// The display color of linear RGBA `values` (missing alpha is opaque) for swatches; never written back.
pub fn display_color(values: &[f64]) -> egui::Color32 {
    let channel = |index: usize| (linear_to_display(values.get(index).copied().unwrap_or(0.0)) * 255.0).round() as u8;
    let alpha = (values.get(3).copied().unwrap_or(1.0).clamp(0.0, 1.0) * 255.0).round() as u8;
    egui::Color32::from_rgba_unmultiplied(channel(0), channel(1), channel(2), alpha)
}

/// The `#rrggbb` sRGB hex of linear `values`, as a hex color field shows it.
pub fn color_hex(values: &[f64]) -> String {
    let channel = |index: usize| (linear_to_display(values.get(index).copied().unwrap_or(0.0)) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", channel(0), channel(1), channel(2))
}

/// Replace RGB with an explicit display-space choice: each channel is decoded to linear and clamped to the owner's
/// existing per-channel bounds; alpha and any further channels are preserved exactly. Opening or refreshing a picker
/// must never call this, so HDR channels and exact drafts survive until the author picks a color.
pub fn picked_color(display: [f64; 3], previous: &[f64], minimums: &[f64], maximums: &[f64]) -> Vec<f64> {
    let mut next = previous.to_vec();
    next.resize(next.len().max(3), 0.0);
    for (channel, value) in display.iter().enumerate() {
        let linear = display_to_linear(value.clamp(0.0, 1.0));
        let minimum = minimums.get(channel).copied().unwrap_or(f64::NEG_INFINITY);
        let maximum = maximums.get(channel).copied().unwrap_or(f64::INFINITY);
        next[channel] = linear.min(maximum).max(minimum);
    }
    next
}

/// [`picked_color`] from `#rrggbb` text, quantized to 8 bits per channel like a hex color field. Fails for anything but six hexadecimal digits after `#`.
pub fn picked_color_hex(hex: &str, previous: &[f64], minimums: &[f64], maximums: &[f64]) -> Result<Vec<f64>, String> {
    let digits = hex.trim().strip_prefix('#').unwrap_or(hex.trim());
    if digits.len() != 6 || !digits.chars().all(|character| character.is_ascii_hexdigit()) {
        return Err(format!("\"{hex}\" is not a #rrggbb color."));
    }
    let channel = |index: usize| {
        let byte = u8::from_str_radix(&digits[(index * 2)..((index * 2) + 2)], 16).expect("validated hex digits");
        f64::from(byte) / 255.0
    };
    Ok(picked_color([channel(0), channel(1), channel(2)], previous, minimums, maximums))
}

// ---------------------------------------------------------------------------------------------------------------------
// Edits
// ---------------------------------------------------------------------------------------------------------------------

/// Where a control's interaction stands with respect to property history.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum EditPhase {
    /// No edit this frame.
    #[default]
    Idle,
    /// A continuous gesture (slider drag, number scrub, picker drag) moved the value and is still in progress; do not
    /// record history yet.
    Continuing,
    /// A gesture ended or a discrete edit happened; record history now
    /// ([`PropertyHistory::commit`](crate::PropertyHistory::commit)).
    Committed,
}

/// An extra acceptance rule for a field, returning a message for unacceptable values (for example a minimum that would
/// exceed its maximum).
pub type ValueCheck<'a> = Box<dyn Fn(f64) -> Result<(), String> + 'a>;

/// A numeric draft that is not an acceptable value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RejectedDraft {
    /// The text as typed.
    pub text: String,
    /// Why it was rejected.
    pub message: String,
    /// Whether the author confirmed it (Enter or leaving the field); unconfirmed drafts are still being typed.
    pub confirmed: bool,
}

/// Whether `value` differs from its default (an absent default is never modified).
pub fn is_modified(value: f64, default: Option<f64>) -> bool {
    default.is_some_and(|default| value.to_bits() != default.to_bits() && value != default)
}

/// The next seed after `seed` within the inclusive whole-number range, never equal to `seed` when the range allows. It is
/// a scramble of the current seed rather than gameplay randomness, so repeated rerolls walk a varied, repeatable sequence.
pub fn rerolled_seed(seed: f64, minimum: f64, maximum: f64) -> f64 {
    let low = minimum.ceil();
    let high = maximum.floor();
    if !(low.is_finite() && high.is_finite()) || high <= low {
        return low;
    }

    // SplitMix64 scramble of the current seed: well distributed, cheap, and reproducible.
    let mut state = (seed.max(0.0) as u64).wrapping_add(0x9E37_79B9_7F4A_7C15);
    state = (state ^ (state >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    state = (state ^ (state >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    state ^= state >> 31;

    let span = (high - low) as u64 + 1;
    let mut next = low + (state % span) as f64;
    if next == seed {
        next = if next < high { next + 1.0 } else { low };
    }
    next
}

#[cfg(test)]
#[path = "lab_values.test.rs"]
mod tests;
