// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Action and axis input for one player on native and browser targets.
//!
//! Games describe named actions bound to keys, mouse buttons, gamepad buttons, or virtual (on-screen) buttons, and
//! axes built from a positive and a negative action plus an optional analog stick. The shell feeds device events in and
//! polls gamepads; the game reads one snapshot per frame. Keys use DOM `KeyboardEvent.code` names (`"KeyW"`,
//! `"ArrowUp"`, `"Space"`) and gamepads use the W3C standard mapping on every target.
//!
//! Actions aggregate by maximum value and count as held above [`PRESS_THRESHOLD`]; a press and release completed
//! between two frames still reports `pressed`. Every action and axis belongs to one or more contexts (by default
//! [`GAMEPLAY_CONTEXT`]); only actions in an active context respond. Focus loss, hidden windows, and UI text entry
//! suspend every device, and gamepads must return to neutral after any release before they count again.
//!
//! An action can repeat while held ([`InputAction::repeat`]), for menus and grid movement: [`ActionState::repeats`]
//! counts how many times it fires each frame (one on the press, then one per interval past the delay), so games react
//! to `repeats` instead of keeping their own timers. Repeat timing resets wherever holds release.

use std::collections::{
    HashMap,
    HashSet,
};

use joy_core::math::Vec2;

mod action_repeat;
mod gamepads;
#[cfg(target_arch = "wasm32")]
mod web_gamepad;

// Polled by the application shell once per frame; an engine contract rather than game-facing API.
#[doc(hidden)]
pub use gamepads::GamepadPoller;

use action_repeat::RepeatTimer;

/// The default input context.
pub const GAMEPLAY_CONTEXT: &str = "gameplay";

/// Action values above this read as held.
pub const PRESS_THRESHOLD: f32 = 0.15;

/// Default analog dead zone, rescaled so values leave it at zero.
pub const DEFAULT_DEAD_ZONE: f32 = 0.15;

/// Seconds a repeating action must be held before it starts repeating (menu and text-cursor feel).
pub const DEFAULT_REPEAT_DELAY_SECONDS: f64 = 0.5;

/// Seconds between repeats once a held action is repeating.
pub const DEFAULT_REPEAT_INTERVAL_SECONDS: f64 = 1.0 / 30.0;

/// Logical pixels one notch of a mouse wheel scrolls where the platform counts notches, as desktop browsers report it.
pub const WHEEL_NOTCH_PIXELS: f32 = 100.0;

/// Rescaled stick deflection (past [`DEFAULT_DEAD_ZONE`]) a [`InputBinding::StickDirection`] needs to hold.
pub const STICK_DIRECTION_THRESHOLD: f32 = 0.5;

/// Common key codes, spelled as DOM `KeyboardEvent.code` names.
pub mod key {
    /// The escape key.
    pub const ESCAPE: &str = "Escape";
    /// The enter key.
    pub const ENTER: &str = "Enter";
    /// The tab key.
    pub const TAB: &str = "Tab";
    /// The space bar.
    pub const SPACE: &str = "Space";
    /// The backspace key.
    pub const BACKSPACE: &str = "Backspace";
    /// The delete key.
    pub const DELETE: &str = "Delete";
    /// The up arrow.
    pub const ARROW_UP: &str = "ArrowUp";
    /// The down arrow.
    pub const ARROW_DOWN: &str = "ArrowDown";
    /// The left arrow.
    pub const ARROW_LEFT: &str = "ArrowLeft";
    /// The right arrow.
    pub const ARROW_RIGHT: &str = "ArrowRight";
    /// The home key.
    pub const HOME: &str = "Home";
    /// The end key.
    pub const END: &str = "End";
    /// The page up key.
    pub const PAGE_UP: &str = "PageUp";
    /// The page down key.
    pub const PAGE_DOWN: &str = "PageDown";
    /// The left shift key.
    pub const SHIFT_LEFT: &str = "ShiftLeft";
    /// The right shift key.
    pub const SHIFT_RIGHT: &str = "ShiftRight";
    /// The left control key.
    pub const CONTROL_LEFT: &str = "ControlLeft";
    /// The right control key.
    pub const CONTROL_RIGHT: &str = "ControlRight";
    /// The backquote key, which toggles the development console.
    pub const BACKQUOTE: &str = "Backquote";
    /// The A key.
    pub const KEY_A: &str = "KeyA";
    /// The B key.
    pub const KEY_B: &str = "KeyB";
    /// The C key.
    pub const KEY_C: &str = "KeyC";
    /// The D key.
    pub const KEY_D: &str = "KeyD";
    /// The E key.
    pub const KEY_E: &str = "KeyE";
    /// The F key.
    pub const KEY_F: &str = "KeyF";
    /// The G key.
    pub const KEY_G: &str = "KeyG";
    /// The H key.
    pub const KEY_H: &str = "KeyH";
    /// The I key.
    pub const KEY_I: &str = "KeyI";
    /// The J key.
    pub const KEY_J: &str = "KeyJ";
    /// The K key.
    pub const KEY_K: &str = "KeyK";
    /// The L key.
    pub const KEY_L: &str = "KeyL";
    /// The M key.
    pub const KEY_M: &str = "KeyM";
    /// The N key.
    pub const KEY_N: &str = "KeyN";
    /// The O key.
    pub const KEY_O: &str = "KeyO";
    /// The P key.
    pub const KEY_P: &str = "KeyP";
    /// The Q key.
    pub const KEY_Q: &str = "KeyQ";
    /// The R key.
    pub const KEY_R: &str = "KeyR";
    /// The S key.
    pub const KEY_S: &str = "KeyS";
    /// The T key.
    pub const KEY_T: &str = "KeyT";
    /// The U key.
    pub const KEY_U: &str = "KeyU";
    /// The V key.
    pub const KEY_V: &str = "KeyV";
    /// The W key.
    pub const KEY_W: &str = "KeyW";
    /// The X key.
    pub const KEY_X: &str = "KeyX";
    /// The Y key.
    pub const KEY_Y: &str = "KeyY";
    /// The Z key.
    pub const KEY_Z: &str = "KeyZ";
    /// The 1 key on the main row.
    pub const DIGIT1: &str = "Digit1";
    /// The 2 key on the main row.
    pub const DIGIT2: &str = "Digit2";
    /// The 3 key on the main row.
    pub const DIGIT3: &str = "Digit3";
    /// The 4 key on the main row.
    pub const DIGIT4: &str = "Digit4";
    /// The 5 key on the main row.
    pub const DIGIT5: &str = "Digit5";
    /// The 6 key on the main row.
    pub const DIGIT6: &str = "Digit6";
    /// The 7 key on the main row.
    pub const DIGIT7: &str = "Digit7";
    /// The 8 key on the main row.
    pub const DIGIT8: &str = "Digit8";
    /// The 9 key on the main row.
    pub const DIGIT9: &str = "Digit9";
    /// The 0 key on the main row.
    pub const DIGIT0: &str = "Digit0";
}

/// W3C standard gamepad mapping indices, shared by browsers and the native gamepad backend.
pub mod gamepad {
    /// Bottom face button (A on Xbox layouts, Cross on PlayStation).
    pub const BUTTON_SOUTH: u16 = 0;
    /// Right face button (B, Circle).
    pub const BUTTON_EAST: u16 = 1;
    /// Left face button (X, Square).
    pub const BUTTON_WEST: u16 = 2;
    /// Top face button (Y, Triangle).
    pub const BUTTON_NORTH: u16 = 3;
    /// Left shoulder bumper.
    pub const BUTTON_LEFT_BUMPER: u16 = 4;
    /// Right shoulder bumper.
    pub const BUTTON_RIGHT_BUMPER: u16 = 5;
    /// Left analog trigger.
    pub const BUTTON_LEFT_TRIGGER: u16 = 6;
    /// Right analog trigger.
    pub const BUTTON_RIGHT_TRIGGER: u16 = 7;
    /// Back, view, or select.
    pub const BUTTON_SELECT: u16 = 8;
    /// Start, menu, or options.
    pub const BUTTON_START: u16 = 9;
    /// Left stick click.
    pub const BUTTON_LEFT_STICK: u16 = 10;
    /// Right stick click.
    pub const BUTTON_RIGHT_STICK: u16 = 11;
    /// Directional pad up.
    pub const BUTTON_DPAD_UP: u16 = 12;
    /// Directional pad down.
    pub const BUTTON_DPAD_DOWN: u16 = 13;
    /// Directional pad left.
    pub const BUTTON_DPAD_LEFT: u16 = 14;
    /// Directional pad right.
    pub const BUTTON_DPAD_RIGHT: u16 = 15;
    /// Home or guide.
    pub const BUTTON_HOME: u16 = 16;
    /// Number of standard buttons.
    pub const BUTTON_COUNT: usize = 17;

    /// Left stick horizontal; right is positive.
    pub const AXIS_LEFT_X: usize = 0;
    /// Left stick vertical; down is positive.
    pub const AXIS_LEFT_Y: usize = 1;
    /// Right stick horizontal; right is positive.
    pub const AXIS_RIGHT_X: usize = 2;
    /// Right stick vertical; down is positive.
    pub const AXIS_RIGHT_Y: usize = 3;
    /// Number of standard axes.
    pub const AXIS_COUNT: usize = 4;
}

/// One way to trigger an action.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum InputBinding {
    /// A keyboard key by DOM code name.
    Key(String),
    /// A mouse button: 0 primary, 1 middle, 2 secondary. Touches hold the primary button.
    MouseButton(u16),
    /// A gamepad button in the standard mapping, from any connected pad; see [`gamepad`].
    GamepadButton(u16),
    /// A named on-screen button driven by the game's UI.
    Virtual(String),
    /// A standard-mapping analog stick pushed one of four ways, from any connected pad: held when the stick's dominant
    /// axis points `direction` past [`STICK_DIRECTION_THRESHOLD`], so a stick navigates menus and grids like a d-pad
    /// (diagonals resolve to their stronger axis).
    StickDirection {
        /// Which stick.
        stick: GamepadStick,
        /// Which of its four directions.
        direction: StickDirection,
    },
}

/// A standard-mapping analog stick.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GamepadStick {
    /// Axes [`gamepad::AXIS_LEFT_X`] and [`gamepad::AXIS_LEFT_Y`].
    Left,
    /// Axes [`gamepad::AXIS_RIGHT_X`] and [`gamepad::AXIS_RIGHT_Y`].
    Right,
}

/// One of a stick's four directions; up is negative Y in the standard mapping.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StickDirection {
    /// Negative X.
    Left,
    /// Positive X.
    Right,
    /// Negative Y.
    Up,
    /// Positive Y.
    Down,
}

impl InputBinding {
    /// A key binding.
    pub fn key(code: &str) -> Self {
        Self::Key(code.to_owned())
    }

    /// A mouse-button binding.
    pub fn mouse_button(button: u16) -> Self {
        Self::MouseButton(button)
    }

    /// A gamepad-button binding.
    pub fn gamepad_button(button: u16) -> Self {
        Self::GamepadButton(button)
    }

    /// A virtual-button binding.
    pub fn virtual_button(name: &str) -> Self {
        Self::Virtual(name.to_owned())
    }

    /// A four-way stick-direction binding.
    pub fn stick_direction(stick: GamepadStick, direction: StickDirection) -> Self {
        Self::StickDirection {
            stick,
            direction,
        }
    }
}

/// How a held action repeats: it fires on the press, waits `delay_seconds`, then fires every `interval_seconds`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ActionRepeat {
    /// Seconds held before the first repeat; non-finite or negative values use [`DEFAULT_REPEAT_DELAY_SECONDS`].
    pub delay_seconds: f64,
    /// Seconds between repeats; at least a millisecond.
    pub interval_seconds: f64,
}

/// An action's bindings, the contexts it responds in, and how it repeats while held.
#[derive(Clone, Debug, PartialEq)]
pub struct InputAction {
    /// Ways to trigger the action; the strongest wins.
    pub bindings: Vec<InputBinding>,
    /// Contexts the action responds in.
    pub contexts: Vec<String>,
    /// Auto-repeat while held; `None` leaves [`ActionState::repeats`] at zero.
    pub repeat: Option<ActionRepeat>,
}

impl InputAction {
    /// An action with these bindings in the gameplay context, without repeat.
    pub fn new(bindings: impl IntoIterator<Item = InputBinding>) -> Self {
        Self {
            bindings: bindings.into_iter().collect(),
            contexts: vec![GAMEPLAY_CONTEXT.to_owned()],
            repeat: None,
        }
    }

    /// Replace the contexts the action responds in.
    pub fn contexts<'a>(mut self, contexts: impl IntoIterator<Item = &'a str>) -> Self {
        self.contexts = contexts.into_iter().map(str::to_owned).collect();
        self
    }

    /// Repeat while held: fire on the press, then every `interval_seconds` once held for `delay_seconds`
    /// ([`DEFAULT_REPEAT_DELAY_SECONDS`] and [`DEFAULT_REPEAT_INTERVAL_SECONDS`] suit menus and grid movement).
    pub fn repeat(mut self, delay_seconds: f64, interval_seconds: f64) -> Self {
        self.repeat = Some(ActionRepeat {
            delay_seconds,
            interval_seconds,
        });
        self
    }
}

/// An axis from two actions and an optional analog stick axis.
///
/// The digital value is the positive action's value minus the negative one's; a gamepad stick replaces it when its
/// rescaled magnitude is stronger. The result is clamped to `[-1, 1]`.
#[derive(Clone, Debug, PartialEq)]
pub struct InputAxis {
    /// Action whose value pushes the axis toward +1.
    pub positive: Option<String>,
    /// Action whose value pushes the axis toward -1.
    pub negative: Option<String>,
    /// Standard-mapping gamepad axis read from every connected pad; see [`gamepad`].
    pub gamepad_axis: Option<usize>,
    /// Analog magnitudes at or below this read as zero; the rest rescale to `[0, 1]`. Clamped to `[0, 0.99]`.
    pub dead_zone: f32,
    /// Contexts the axis responds in.
    pub contexts: Vec<String>,
}

impl Default for InputAxis {
    fn default() -> Self {
        Self {
            positive: None,
            negative: None,
            gamepad_axis: None,
            dead_zone: DEFAULT_DEAD_ZONE,
            contexts: vec![GAMEPLAY_CONTEXT.to_owned()],
        }
    }
}

impl InputAxis {
    /// An axis from a positive and a negative action in the gameplay context.
    pub fn new(positive: &str, negative: &str) -> Self {
        Self {
            positive: Some(positive.to_owned()),
            negative: Some(negative.to_owned()),
            ..Self::default()
        }
    }

    /// Also read a standard-mapping gamepad axis.
    pub fn gamepad_axis(mut self, axis: usize) -> Self {
        self.gamepad_axis = Some(axis);
        self
    }

    /// Replace the analog dead zone.
    pub fn dead_zone(mut self, dead_zone: f32) -> Self {
        self.dead_zone = dead_zone;
        self
    }

    /// Replace the contexts the axis responds in.
    pub fn contexts<'a>(mut self, contexts: impl IntoIterator<Item = &'a str>) -> Self {
        self.contexts = contexts.into_iter().map(str::to_owned).collect();
        self
    }
}

/// Named actions and axes; the manager copies it at construction.
#[derive(Clone, Debug, Default)]
pub struct InputMap {
    actions: Vec<(String, InputAction)>,
    axes: Vec<(String, InputAxis)>,
}

impl InputMap {
    /// An empty map.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add (or replace) an action in the gameplay context.
    pub fn action(self, name: &str, bindings: impl IntoIterator<Item = InputBinding>) -> Self {
        self.action_in(name, bindings, [GAMEPLAY_CONTEXT])
    }

    /// Add (or replace) an action that responds in the given contexts.
    pub fn action_in<'a>(
        self,
        name: &str,
        bindings: impl IntoIterator<Item = InputBinding>,
        contexts: impl IntoIterator<Item = &'a str>,
    ) -> Self {
        self.action_with(name, InputAction::new(bindings).contexts(contexts))
    }

    /// Add (or replace) an action with full options, such as repeat while held.
    pub fn action_with(mut self, name: &str, action: InputAction) -> Self {
        self.actions.retain(|(existing, _)| existing != name);
        self.actions.push((name.to_owned(), action));
        self
    }

    /// Add (or replace) a gameplay axis from a positive and a negative action.
    pub fn axis(self, name: &str, positive: &str, negative: &str) -> Self {
        self.axis_with(name, InputAxis::new(positive, negative))
    }

    /// Add (or replace) an axis with full options, such as a gamepad stick.
    pub fn axis_with(mut self, name: &str, axis: InputAxis) -> Self {
        self.axes.retain(|(existing, _)| existing != name);
        self.axes.push((name.to_owned(), axis));
        self
    }
}

/// Per-frame state of one action.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ActionState {
    /// Held this frame.
    pub down: bool,
    /// Became held since the previous frame (including taps released before the frame).
    pub pressed: bool,
    /// Stopped being held since the previous frame.
    pub released: bool,
    /// Strongest binding value in `[0, 1]`.
    pub value: f32,
    /// Times a repeating action fires this frame: one on the press, then one per elapsed interval once held past its
    /// delay. Always zero for actions without [`InputAction::repeat`].
    pub repeats: u32,
}

/// Pointer position in logical viewport pixels (top-left origin).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PointerState {
    /// Last known position.
    pub position: Vec2,
    /// Whether the pointer is over the viewport.
    pub active: bool,
}

/// One gamepad's state in the W3C standard mapping; see [`gamepad`] for indices.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GamepadState {
    /// Whether the pad is connected; disconnected pads contribute nothing.
    pub connected: bool,
    /// Stick axes in `[-1, 1]`.
    pub axes: Vec<f32>,
    /// Button values in `[0, 1]`; triggers are analog.
    pub buttons: Vec<f32>,
}

/// The modifier keys held with a key press or a turn of the wheel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyModifiers {
    /// Shift.
    pub shift: bool,
    /// Ctrl. Browsers report a trackpad's pinch as scrolling with it held.
    pub ctrl: bool,
    /// Alt, or ⌥ on Apple keyboards.
    pub alt: bool,
    /// The Windows key, or ⌘ on Apple keyboards.
    pub meta: bool,
}

impl KeyModifiers {
    /// Whether none is held.
    pub fn is_empty(self) -> bool {
        self == Self::default()
    }

    /// Whether Ctrl or ⌘ is held, which makes a key a command.
    pub fn command(self) -> bool {
        self.ctrl || self.meta
    }
}

/// A key going down, as interface layers hear it before gameplay does.
#[derive(Clone, Copy, Debug, Default)]
pub struct KeyPress<'a> {
    /// DOM `KeyboardEvent.code` name.
    pub code: &'a str,
    /// It repeats because it is held.
    pub repeat: bool,
    /// The modifier keys held with it.
    pub modifiers: KeyModifiers,
}

/// An input operation named something the map does not define.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum InputError {
    /// The action does not exist.
    #[error("Unknown input action \"{0}\".")]
    UnknownAction(String),
}

/// Owns device state and per-frame action edges for one player.
pub struct InputManager {
    // Configuration, copied at construction.
    actions: Vec<(String, InputAction)>,
    axes: Vec<(String, InputAxis)>,
    contexts: HashSet<String>,

    // Raw device state between frames.
    keys: HashSet<String>,
    modifiers: KeyModifiers,
    mouse_buttons: HashSet<u16>,
    virtual_buttons: HashMap<String, f32>,
    pointer: PointerState,
    touches: indexmap::IndexMap<u64, Vec2>,

    // Relative pointer motion accumulated between updates, the latest frame's total, and the platform pointer lock.
    motion_live: Vec2,
    motion: Vec2,
    // Wheel and trackpad scrolling, accumulated and read the same way.
    scroll_live: Vec2,
    scroll: Vec2,
    pointer_locked: bool,
    polled_gamepads: Vec<GamepadState>,
    gamepads: Vec<GamepadState>,
    block_gamepads: bool,
    touched: bool,

    // Suspension sources.
    typing: bool,
    blurred: bool,
    hidden: bool,

    // Live states between frames (edges accumulate) and the snapshot produced by the latest update.
    live: HashMap<String, ActionState>,
    states: HashMap<String, ActionState>,
    axis_values: HashMap<String, f32>,

    // Repeat timing for each action that declares a repeat; reset wherever holds release.
    repeat_timers: HashMap<String, RepeatTimer>,
}

impl InputManager {
    /// Create a manager for `map` with every action released and the gameplay context active.
    pub fn new(map: InputMap) -> Self {
        let live: HashMap<String, ActionState> =
            map.actions.iter().map(|(name, _)| (name.clone(), ActionState::default())).collect();
        let axis_values = map.axes.iter().map(|(name, _)| (name.clone(), 0.0)).collect();
        let repeat_timers = map
            .actions
            .iter()
            .filter_map(|(name, action)| {
                let repeat = action.repeat?;
                let timer =
                    RepeatTimer::new(repeat.delay_seconds, repeat.interval_seconds, DEFAULT_REPEAT_DELAY_SECONDS);
                Some((name.clone(), timer))
            })
            .collect();
        Self {
            actions: map.actions,
            axes: map.axes,
            contexts: HashSet::from([GAMEPLAY_CONTEXT.to_owned()]),
            keys: HashSet::new(),
            modifiers: KeyModifiers::default(),
            mouse_buttons: HashSet::new(),
            virtual_buttons: HashMap::new(),
            pointer: PointerState::default(),
            touches: indexmap::IndexMap::new(),
            motion_live: Vec2::ZERO,
            motion: Vec2::ZERO,
            scroll_live: Vec2::ZERO,
            scroll: Vec2::ZERO,
            pointer_locked: false,
            polled_gamepads: Vec::new(),
            gamepads: Vec::new(),
            block_gamepads: false,
            touched: false,
            typing: false,
            blurred: false,
            hidden: false,
            states: live.clone(),
            live,
            axis_values,
            repeat_timers,
        }
    }

    /// Whether focus, visibility, or UI text entry keeps every device from contributing.
    pub fn suspended(&self) -> bool {
        self.typing || self.blurred || self.hidden
    }

    /// Record a key transition by DOM code name. Presses are ignored while suspended; releases always apply.
    pub fn handle_key(&mut self, code: &str, pressed: bool) {
        if pressed {
            if self.suspended() {
                return;
            }
            self.keys.insert(code.to_owned());
        } else {
            self.keys.remove(code);
        }
        self.refresh();
    }

    /// Record the modifier keys now held. Unlike a binding, they count whichever side's key is down, and while a browser
    /// reports them for a gesture without any key.
    pub fn handle_modifiers(&mut self, modifiers: KeyModifiers) {
        self.modifiers = modifiers;
    }

    /// The modifier keys held, for what they change about a click or [`scroll`](Self::scroll).
    pub fn modifiers(&self) -> KeyModifiers {
        self.modifiers
    }

    /// Record a mouse button transition. Presses are ignored while suspended; releases always apply.
    pub fn handle_mouse_button(&mut self, button: u16, pressed: bool) {
        if pressed {
            if self.suspended() {
                return;
            }
            self.mouse_buttons.insert(button);
        } else {
            self.mouse_buttons.remove(&button);
        }
        self.refresh();
    }

    /// Record the pointer position in logical pixels.
    pub fn handle_pointer_move(&mut self, position: Vec2) {
        self.pointer = PointerState {
            position,
            active: true,
        };
    }

    /// Record relative pointer motion in logical pixels: raw mouse movement, which keeps arriving at the screen edge
    /// while the pointer is locked, for mouse look. Accumulates until the next [`update`](Self::update); ignored while
    /// suspended.
    pub fn handle_pointer_motion(&mut self, delta: Vec2) {
        if self.suspended() || !delta.is_finite() {
            return;
        }
        self.motion_live += delta;
    }

    /// Relative pointer motion during the latest frame, in logical pixels (+X right, +Y down); zero while suspended.
    pub fn pointer_motion(&self) -> Vec2 {
        self.motion
    }

    /// Record wheel or trackpad scrolling in logical pixels (+X right, +Y down, as browsers report it). Ignored while
    /// suspended and when not finite. The shell passes on only scrolling that no page or panel took.
    pub fn handle_scroll(&mut self, delta: Vec2) {
        if self.suspended() || !delta.is_finite() {
            return;
        }
        self.scroll_live += delta;
    }

    /// Scrolling over the game during the latest frame, in logical pixels (+X right, +Y down); zero while suspended.
    /// One notch of a mouse wheel is about [`WHEEL_NOTCH_PIXELS`].
    pub fn scroll(&self) -> Vec2 {
        self.scroll
    }

    /// Record whether the platform currently holds the pointer lock; the shell reports it every frame.
    pub fn set_pointer_locked(&mut self, locked: bool) {
        self.pointer_locked = locked;
    }

    /// Whether the pointer is locked to the viewport (hidden, reporting only relative motion). Browsers can release the
    /// lock on their own (Escape), so games requesting it should watch for it ending.
    pub fn pointer_locked(&self) -> bool {
        self.pointer_locked
    }

    /// Record the pointer leaving the viewport.
    pub fn handle_pointer_leave(&mut self) {
        self.pointer.active = false;
    }

    /// Record a touch point in logical pixels, or its end with `None`. Touch ids are unique while the touch lasts.
    ///
    /// Touches move the pointer and hold the primary mouse button, as browser pointer events do; new touches are ignored
    /// while suspended.
    pub fn handle_touch(&mut self, id: u64, position: Option<Vec2>) {
        match position {
            Some(position) => {
                if self.suspended() && !self.touches.contains_key(&id) {
                    return;
                }
                self.touches.insert(id, position);
                self.handle_pointer_move(position);
            }
            None => {
                self.touches.shift_remove(&id);
            }
        }
        self.refresh();
    }

    /// Positions of every active touch, oldest first, for hit-testing on-screen controls. Unlike UI widgets, which
    /// follow one pointer, this reports every finger, so a player can steer and accelerate at once.
    pub fn touches(&self) -> impl Iterator<Item = Vec2> + '_ {
        self.touches.values().copied()
    }

    /// Every active touch with its id, oldest first. Ids stay the same while a finger is down, so on-screen sticks and
    /// look pads can follow the finger that started on them after it leaves their bounds.
    pub fn touch_points(&self) -> impl Iterator<Item = (u64, Vec2)> + '_ {
        self.touches.iter().map(|(id, position)| (*id, *position))
    }

    /// Record that the screen was touched, whatever took the touch; the shell calls this for every one.
    pub fn handle_touch_contact(&mut self) {
        self.touched = true;
    }

    /// Whether anyone has touched the screen yet, including touches a page or panel took, for switching an interface to
    /// its touch layout.
    pub fn was_touched(&self) -> bool {
        self.touched
    }

    /// Hold or release a virtual button; `value` is clamped to `[0, 1]` (non-finite values release) and zero releases
    /// it. Ignored while suspended.
    pub fn set_virtual(&mut self, name: &str, value: f32) {
        if self.suspended() {
            return;
        }
        let value = if value.is_finite() { value.clamp(0.0, 1.0) } else { 0.0 };
        if value > 0.0 {
            self.virtual_buttons.insert(name.to_owned(), value);
        } else {
            self.virtual_buttons.remove(name);
        }
        self.refresh();
    }

    /// Supply the latest gamepad poll; the shell calls this before every [`update`](Self::update). All connected pads
    /// contribute.
    pub fn set_gamepads(&mut self, gamepads: &[GamepadState]) {
        self.polled_gamepads.clear();
        self.polled_gamepads.extend_from_slice(gamepads);
    }

    /// Replace the active contexts and release every hold; an empty list disables all actions.
    pub fn set_contexts<'a>(&mut self, contexts: impl IntoIterator<Item = &'a str>) {
        self.contexts = contexts.into_iter().map(str::to_owned).collect();
        self.clear();
    }

    /// Whether a context is active.
    pub fn context_active(&self, context: &str) -> bool {
        self.contexts.contains(context)
    }

    /// Replace one action's bindings and release every hold.
    pub fn rebind(&mut self, name: &str, bindings: impl IntoIterator<Item = InputBinding>) -> Result<(), InputError> {
        let Some((_, action)) = self.actions.iter_mut().find(|(existing, _)| existing == name) else {
            return Err(InputError::UnknownAction(name.to_owned()));
        };
        action.bindings = bindings.into_iter().collect();
        self.clear();
        Ok(())
    }

    /// Record window focus; losing it releases every hold and suspends input until focus returns.
    pub fn set_focused(&mut self, focused: bool) {
        self.blurred = !focused;
        if !focused {
            // Keys let go while another window has the keyboard never report it.
            self.modifiers = KeyModifiers::default();
            self.clear();
        }
    }

    /// Whether the window has the keyboard focus.
    pub fn focused(&self) -> bool {
        !self.blurred
    }

    /// Record window or page visibility; any change releases every hold, and hidden windows suspend input.
    pub fn set_visible(&mut self, visible: bool) {
        self.hidden = !visible;
        self.clear();
    }

    /// Record whether UI text entry has keyboard focus; starting to type releases every hold and suspends input.
    pub fn set_typing(&mut self, typing: bool) {
        let started = typing && !self.typing;
        self.typing = typing;
        if started {
            self.clear();
        }
    }

    /// Release every held control, for focus loss, pause, or possession changes. Gamepads must pass through neutral
    /// before they count again.
    pub fn clear(&mut self) {
        self.keys.clear();
        self.mouse_buttons.clear();
        self.virtual_buttons.clear();
        self.touches.clear();
        self.motion_live = Vec2::ZERO;
        self.scroll_live = Vec2::ZERO;
        self.gamepads.clear();
        self.block_gamepads = true;
        for timer in self.repeat_timers.values_mut() {
            timer.reset();
        }
        self.refresh();
    }

    /// Advance one frame of `elapsed_seconds` (the frame's real time, which repeat timing counts): poll gamepads,
    /// snapshot action states, repeats, and axes, and consume edges. Call once per frame before reading.
    pub fn update(&mut self, elapsed_seconds: f64) {
        let pads = std::mem::take(&mut self.polled_gamepads);
        if self.block_gamepads && !pads.iter().any(gamepad_active) {
            self.block_gamepads = false;
        }
        self.gamepads = if self.suspended() || self.block_gamepads { Vec::new() } else { pads.clone() };
        self.polled_gamepads = pads;
        self.refresh();
        let motion = std::mem::take(&mut self.motion_live);
        self.motion = if self.suspended() { Vec2::ZERO } else { motion };
        let scroll = std::mem::take(&mut self.scroll_live);
        self.scroll = if self.suspended() { Vec2::ZERO } else { scroll };

        self.states.clone_from(&self.live);
        for state in self.live.values_mut() {
            state.pressed = false;
            state.released = false;
        }
        for (name, timer) in &mut self.repeat_timers {
            if let Some(state) = self.states.get_mut(name) {
                state.repeats = timer.update(state.down, state.pressed, elapsed_seconds);
            }
        }

        for (name, axis) in &self.axes {
            let read = |action: &Option<String>| {
                action.as_ref().and_then(|name| self.states.get(name)).map_or(0.0, |state| state.value)
            };
            let value = if self.suspended() || !self.enabled(&axis.contexts) {
                0.0
            } else {
                let mut value = read(&axis.positive) - read(&axis.negative);
                let dead_zone = axis.dead_zone.clamp(0.0, 0.99);
                for pad in self.gamepads.iter().filter(|pad| pad.connected) {
                    let raw = axis.gamepad_axis.and_then(|index| pad.axes.get(index)).copied().unwrap_or(0.0);
                    let analog = raw.signum() * ((raw.abs() - dead_zone) / (1.0 - dead_zone)).max(0.0);
                    if analog.abs() > value.abs() {
                        value = analog;
                    }
                }
                value.clamp(-1.0, 1.0)
            };
            self.axis_values.insert(name.clone(), value);
        }
    }

    /// State of an action after the latest update; unknown names read as released.
    pub fn action(&self, name: &str) -> ActionState {
        self.states.get(name).copied().unwrap_or_default()
    }

    /// Whether an action was pressed this frame.
    pub fn pressed(&self, name: &str) -> bool {
        self.action(name).pressed
    }

    /// Axis value in `[-1, 1]` after the latest update; unknown names read as zero.
    pub fn axis(&self, name: &str) -> f32 {
        self.axis_values.get(name).copied().unwrap_or(0.0)
    }

    /// Latest pointer state.
    pub fn pointer(&self) -> PointerState {
        self.pointer
    }

    /// Whether an action in an active context binds this key, so the shell can keep the browser from scrolling or
    /// tabbing on it.
    pub fn binds_key(&self, code: &str) -> bool {
        self.actions.iter().any(|(_, action)| {
            self.enabled(&action.contexts)
                && action.bindings.iter().any(|binding| matches!(binding, InputBinding::Key(bound) if bound == code))
        })
    }

    /// Whether any of `contexts` is active.
    fn enabled(&self, contexts: &[String]) -> bool {
        contexts.iter().any(|context| self.contexts.contains(context))
    }

    /// Current value of one binding.
    fn binding_value(&self, binding: &InputBinding) -> f32 {
        let held = |held: bool| f32::from(u8::from(held));
        match binding {
            InputBinding::Key(code) => held(self.keys.contains(code)),
            InputBinding::MouseButton(button) => {
                held(self.mouse_buttons.contains(button) || (*button == 0 && !self.touches.is_empty()))
            }
            InputBinding::Virtual(name) => self.virtual_buttons.get(name).copied().unwrap_or(0.0),
            InputBinding::GamepadButton(button) => self
                .gamepads
                .iter()
                .filter(|pad| pad.connected)
                .filter_map(|pad| pad.buttons.get(usize::from(*button)).copied())
                .fold(0.0, f32::max),
            InputBinding::StickDirection {
                stick,
                direction,
            } => {
                held(self.gamepads.iter().filter(|pad| pad.connected).any(|pad| stick_points(pad, *stick, *direction)))
            }
        }
    }

    /// Recompute every live action state from device state, recording edges until the next update consumes them.
    fn refresh(&mut self) {
        let suspended = self.suspended();
        let values: Vec<f32> = self
            .actions
            .iter()
            .map(|(_, action)| {
                if suspended || !self.enabled(&action.contexts) {
                    return 0.0;
                }
                action.bindings.iter().map(|binding| self.binding_value(binding)).fold(0.0, f32::max)
            })
            .collect();
        for ((name, _), value) in self.actions.iter().zip(values) {
            let state = self.live.entry(name.clone()).or_default();
            let down = value > PRESS_THRESHOLD;
            if down && !state.down {
                state.pressed = true;
            } else if !down && state.down {
                state.released = true;
            }
            state.down = down;
            state.value = value;
        }
    }
}

/// Whether `pad`'s stick points `direction`: its dominant axis, rescaled past the default dead zone, exceeds
/// [`STICK_DIRECTION_THRESHOLD`] that way.
fn stick_points(pad: &GamepadState, stick: GamepadStick, direction: StickDirection) -> bool {
    let (x_axis, y_axis) = match stick {
        GamepadStick::Left => (gamepad::AXIS_LEFT_X, gamepad::AXIS_LEFT_Y),
        GamepadStick::Right => (gamepad::AXIS_RIGHT_X, gamepad::AXIS_RIGHT_Y),
    };
    let rescaled = |axis: usize| {
        let raw = pad.axes.get(axis).copied().unwrap_or(0.0);
        raw.signum() * ((raw.abs() - DEFAULT_DEAD_ZONE) / (1.0 - DEFAULT_DEAD_ZONE)).max(0.0)
    };
    let (x, y) = (rescaled(x_axis), rescaled(y_axis));
    let dominant_x = x.abs() >= y.abs();
    match direction {
        StickDirection::Left => dominant_x && x < -STICK_DIRECTION_THRESHOLD,
        StickDirection::Right => dominant_x && x > STICK_DIRECTION_THRESHOLD,
        StickDirection::Up => !dominant_x && y < -STICK_DIRECTION_THRESHOLD,
        StickDirection::Down => !dominant_x && y > STICK_DIRECTION_THRESHOLD,
    }
}

/// Whether a pad has any button or stick outside neutral.
fn gamepad_active(pad: &GamepadState) -> bool {
    pad.connected
        && (pad.buttons.iter().any(|value| *value > PRESS_THRESHOLD)
            || pad.axes.iter().any(|value| value.abs() > PRESS_THRESHOLD))
}

/// DOM `KeyboardEvent.code` name for a winit key code; winit's variant names follow the same specification.
// The application shell translates winit key events with this; an engine contract rather than game-facing API.
#[doc(hidden)]
pub fn key_code_name(code: winit::keyboard::KeyCode) -> String {
    format!("{code:?}")
}

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
