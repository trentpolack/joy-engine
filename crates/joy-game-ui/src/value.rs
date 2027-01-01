// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Values that cross between a game and its page's markup.

use ruin::bind::Data;

/// A value a page's markup reads by name, or an argument its markup gives an action.
#[derive(Clone, Debug, PartialEq)]
pub enum PageValue {
    /// A condition, as `data-if` and `data-class-…` read.
    Flag(bool),
    /// A number. Whole numbers show without a decimal point.
    Number(f64),
    /// Text, always shown literally: markup inside it is not interpreted.
    Text(String),
}

impl PageValue {
    /// The form Ruin's bindings hold.
    pub(crate) fn into_data(self) -> Data {
        match self {
            Self::Flag(value) => Data::Bool(value),
            Self::Number(value) => Data::Num(value),
            Self::Text(value) => Data::Str(value),
        }
    }

    /// An action's argument; `None` for lists and records, which pages have no way to hand back yet.
    pub(crate) fn from_data(data: &Data) -> Option<Self> {
        match data {
            Data::Bool(value) => Some(Self::Flag(*value)),
            Data::Num(value) => Some(Self::Number(*value)),
            Data::Str(value) => Some(Self::Text(value.clone())),
            Data::Null | Data::List(_) | Data::Map(_) => None,
        }
    }
}

impl From<bool> for PageValue {
    fn from(value: bool) -> Self {
        Self::Flag(value)
    }
}

impl From<f64> for PageValue {
    fn from(value: f64) -> Self {
        Self::Number(value)
    }
}

impl From<f32> for PageValue {
    fn from(value: f32) -> Self {
        Self::Number(f64::from(value))
    }
}

impl From<u32> for PageValue {
    fn from(value: u32) -> Self {
        Self::Number(f64::from(value))
    }
}

impl From<i32> for PageValue {
    fn from(value: i32) -> Self {
        Self::Number(f64::from(value))
    }
}

impl From<&str> for PageValue {
    fn from(value: &str) -> Self {
        Self::Text(value.to_owned())
    }
}

impl From<String> for PageValue {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}
