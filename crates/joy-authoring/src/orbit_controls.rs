// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! How a viewport's gestures move an orbit camera, the same in every editor: drags orbit and pan, the wheel zooms, and
//! the arrows turn.

use std::ops::RangeInclusive;

use joy_core::math::Vec2;
use joy_renderer::OrbitCamera;

use crate::viewport_input::{
    ViewportActions,
    ViewportGesture,
    ViewportShortcut,
};

/// How far an arrow key turns the camera, in radians.
const NUDGE_RADIANS: f32 = 0.1;
/// How much scrolling one logical pixel zooms, as an exponent, and the most one frame's scrolling counts for.
const ZOOM_PER_PIXEL: f32 = 0.001;
const ZOOM_LIMIT: f32 = 200.0;
/// The shortest viewport that pans at its own scale, in logical pixels; shorter ones would fling the target away.
const MINIMUM_PAN_HEIGHT: f32 = 100.0;

/// One viewport's limits and speed. It owns no camera: each call moves the one it is given.
#[derive(Clone, Debug, PartialEq)]
pub struct OrbitControls {
    /// How far a drag turns the camera, in radians per logical pixel.
    pub radians_per_pixel: f32,
    /// The lowest and highest pitch, in radians.
    pub pitch: RangeInclusive<f32>,
    /// The nearest and farthest the eye comes to its target, in world units.
    pub distance: RangeInclusive<f32>,
}

impl OrbitControls {
    /// Move `camera` as `actions` ask. Framing and resetting stay with the viewport's owner, which knows its content.
    pub fn apply(&self, camera: &mut OrbitCamera, actions: &ViewportActions) {
        let height = actions.rect.map_or(0.0, |rect| rect.height());
        match actions.drag {
            Some((ViewportGesture::Orbit, delta)) => self.orbit(camera, delta),
            Some((ViewportGesture::Pan, delta)) => self.pan(camera, delta, height),
            None => {}
        }
        self.zoom(camera, actions.zoom);
        for shortcut in &actions.shortcuts {
            self.nudge(camera, *shortcut);
        }
    }

    /// Turn `camera` by a drag of `delta` logical pixels.
    pub fn orbit(&self, camera: &mut OrbitCamera, delta: Vec2) {
        camera.yaw -= delta.x * self.radians_per_pixel;
        self.tilt(camera, delta.y * self.radians_per_pixel);
    }

    /// Move `camera` by a drag of `delta` logical pixels in a viewport `viewport_height` high; what is at the focus
    /// distance follows the pointer.
    pub fn pan(&self, camera: &mut OrbitCamera, delta: Vec2, viewport_height: f32) {
        let basis = camera.basis();
        let scale = camera.distance / viewport_height.max(MINIMUM_PAN_HEIGHT);
        camera.target += ((basis.up * delta.y) - (basis.right * delta.x)) * scale;
    }

    /// Zoom by `scrolled` logical pixels; positive moves `camera` away.
    pub fn zoom(&self, camera: &mut OrbitCamera, scrolled: f32) {
        if scrolled != 0.0 {
            let distance = camera.distance * Self::zoom_factor(scrolled);
            camera.distance = distance.clamp(*self.distance.start(), *self.distance.end());
        }
    }

    /// Turn `camera` by an arrow key's shortcut; the others do nothing.
    pub fn nudge(&self, camera: &mut OrbitCamera, shortcut: ViewportShortcut) {
        match shortcut {
            ViewportShortcut::Left => camera.yaw -= NUDGE_RADIANS,
            ViewportShortcut::Right => camera.yaw += NUDGE_RADIANS,
            ViewportShortcut::Up => self.tilt(camera, NUDGE_RADIANS),
            ViewportShortcut::Down => self.tilt(camera, -NUDGE_RADIANS),
            ViewportShortcut::Frame | ViewportShortcut::Reset => {}
        }
    }

    /// How much `scrolled` logical pixels widen a view; positive scrolls toward the author and widens it.
    pub fn zoom_factor(scrolled: f32) -> f32 {
        (scrolled.clamp(-ZOOM_LIMIT, ZOOM_LIMIT) * ZOOM_PER_PIXEL).exp()
    }

    fn tilt(&self, camera: &mut OrbitCamera, radians: f32) {
        camera.pitch = (camera.pitch + radians).clamp(*self.pitch.start(), *self.pitch.end());
    }
}
