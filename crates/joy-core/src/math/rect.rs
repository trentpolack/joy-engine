// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Axis-aligned rectangles on a screen or page: +X is right, +Y is down, and the units are the caller's (logical pixels
//! for interfaces).

use super::Vec2;

/// A rectangle from its top left corner to its bottom right one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    /// The top left corner.
    pub min: Vec2,
    /// The bottom right corner.
    pub max: Vec2,
}

impl Rect {
    /// An empty rectangle at the origin.
    pub const ZERO: Self = Self::from_min_max(Vec2::ZERO, Vec2::ZERO);

    /// A rectangle that contains nothing, and adds nothing to a [`union`](Self::union).
    pub const NOTHING: Self = Self::from_min_max(Vec2::INFINITY, Vec2::NEG_INFINITY);

    /// The rectangle between two opposite corners, already in order.
    pub const fn from_min_max(min: Vec2, max: Vec2) -> Self {
        Self {
            min,
            max,
        }
    }

    /// The rectangle of `size` whose top left corner is `min`.
    pub fn from_min_size(min: Vec2, size: Vec2) -> Self {
        Self::from_min_max(min, min + size)
    }

    /// The rectangle between two opposite corners in any order, such as the ends of a drag.
    pub fn from_corners(first: Vec2, second: Vec2) -> Self {
        Self::from_min_max(first.min(second), first.max(second))
    }

    /// Width and height; negative for [`NOTHING`](Self::NOTHING).
    pub fn size(&self) -> Vec2 {
        self.max - self.min
    }

    /// The width.
    pub fn width(&self) -> f32 {
        self.max.x - self.min.x
    }

    /// The height.
    pub fn height(&self) -> f32 {
        self.max.y - self.min.y
    }

    /// The middle.
    pub fn center(&self) -> Vec2 {
        (self.min + self.max) * 0.5
    }

    /// Whether it has an area.
    pub fn is_positive(&self) -> bool {
        (self.min.x < self.max.x) && (self.min.y < self.max.y)
    }

    /// Whether `point` lies inside or on an edge.
    pub fn contains(&self, point: Vec2) -> bool {
        point.cmpge(self.min).all() && point.cmple(self.max).all()
    }

    /// Whether the two share any area or edge.
    pub fn intersects(&self, other: Self) -> bool {
        self.min.cmple(other.max).all() && other.min.cmple(self.max).all()
    }

    /// The smallest rectangle around both.
    pub fn union(self, other: Self) -> Self {
        Self::from_min_max(self.min.min(other.min), self.max.max(other.max))
    }

    /// This rectangle with every edge moved out by `margin`.
    pub fn expand(self, margin: f32) -> Self {
        Self::from_min_max(self.min - Vec2::splat(margin), self.max + Vec2::splat(margin))
    }
}

#[cfg(test)]
#[path = "rect.test.rs"]
mod tests;
