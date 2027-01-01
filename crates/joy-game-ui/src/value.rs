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
    /// Values in order, which `data-for="item in items"` repeats an element over.
    List(Vec<PageValue>),
    /// Named fields, which markup reads as `item.name`.
    Record(Vec<(String, PageValue)>),
}

impl PageValue {
    /// A record of `fields`, such as one row of a list:
    ///
    /// ```
    /// # use joy_game_ui::PageValue;
    /// let row = PageValue::record([("name", "Lamp".into()), ("price", 12.into())]);
    /// ```
    pub fn record<Name: Into<String>>(fields: impl IntoIterator<Item = (Name, PageValue)>) -> Self {
        Self::Record(fields.into_iter().map(|(name, value)| (name.into(), value)).collect())
    }

    /// A list made from `items`.
    pub fn list<Item: Into<PageValue>>(items: impl IntoIterator<Item = Item>) -> Self {
        Self::List(items.into_iter().map(Into::into).collect())
    }

    /// Whether this is [`Flag(true)`](Self::Flag).
    pub fn is_on(&self) -> bool {
        matches!(self, Self::Flag(true))
    }

    /// The number, or `None` for another kind of value.
    pub fn number(&self) -> Option<f64> {
        if let Self::Number(value) = self { Some(*value) } else { None }
    }

    /// The text, or `None` for another kind of value.
    pub fn text(&self) -> Option<&str> {
        if let Self::Text(value) = self { Some(value) } else { None }
    }

    /// Whether this is one value rather than a list or a record.
    pub(crate) fn is_single(&self) -> bool {
        !matches!(self, Self::List(_) | Self::Record(_))
    }

    /// The form Ruin's bindings hold.
    pub(crate) fn into_data(self) -> Data {
        match self {
            Self::Flag(value) => Data::Bool(value),
            Self::Number(value) => Data::Num(value),
            Self::Text(value) => Data::Str(value),
            Self::List(values) => Data::List(values.into_iter().map(Self::into_data).collect()),
            Self::Record(fields) => Data::map(fields.into_iter().map(|(name, value)| (name, value.into_data()))),
        }
    }

    /// A value the page hands back, as an action's argument or a field's contents; `None` for an empty one.
    pub(crate) fn from_data(data: &Data) -> Option<Self> {
        match data {
            Data::Bool(value) => Some(Self::Flag(*value)),
            Data::Num(value) => Some(Self::Number(*value)),
            Data::Str(value) => Some(Self::Text(value.clone())),
            Data::List(values) => Some(Self::List(values.iter().filter_map(Self::from_data).collect())),
            Data::Map(fields) => Some(Self::Record(
                fields.iter().filter_map(|(name, value)| Some((name.clone(), Self::from_data(value)?))).collect(),
            )),
            Data::Null => None,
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

impl From<usize> for PageValue {
    fn from(value: usize) -> Self {
        Self::Number(value as f64)
    }
}

impl From<Vec<PageValue>> for PageValue {
    fn from(values: Vec<PageValue>) -> Self {
        Self::List(values)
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
