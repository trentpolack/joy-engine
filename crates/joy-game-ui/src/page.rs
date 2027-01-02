// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! A game's page: the document, the values and actions its markup names, and the input it takes.

use std::cell::RefCell;
use std::collections::{
    BTreeMap,
    HashMap,
};
use std::fmt::Display;
use std::path::{
    Path,
    PathBuf,
};
use std::rc::Rc;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::{
    Arc,
    Mutex,
    MutexGuard,
    PoisonError,
};

use joy_core::math::{
    Rect,
    Vec2,
};
use joy_ui::fonts;
use ruin::bind::{
    Bindings,
    Data,
    Model,
    Used,
    Var,
};
use ruin::document::{
    Button,
    EventCursor,
    EventKind,
    FocusFrom,
    Gesture,
    Input,
    KeyEvent,
    MediaResolution as Resolution,
    Modifiers as PageModifiers,
    NodeId,
    Pointer,
    TextRange,
    User,
    WHEEL_LINE,
};
use ruin::im::{
    self,
    Ui as PageUi,
};
use ruin::text::FaceInfo;
use ruin::winit::{
    WindowInput,
    code_name,
    key_name,
    mouse_button,
};
use ruin::{
    Document,
    PageFiles,
    Viewport as PageViewport,
};
use winit::event::{
    ElementState,
    Ime,
    MouseScrollDelta,
    TouchPhase,
    WindowEvent,
};
use winit::window::Window;

use crate::field_editor::{
    FieldEditors,
    SharedFieldEditor,
};
use crate::surface::{
    SharedSurface,
    SurfaceEvent,
    Surfaces,
};
use crate::value::PageValue;

/// Whose mouse, keyboard, and touches a page hears. Pages have one player for now.
const PLAYER: User = User::FIRST;

/// The attribute holding a link's address.
const LINK_ADDRESS: &str = "href";

/// The attribute holding an element's classes.
const CLASSES: &str = "class";

/// The key that pastes with Ctrl or Command.
const PASTE_KEY: &str = "v";

/// Why a page could not be opened.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum GamePageError {
    /// The page itself could not be read. Files it links that cannot be read are logged instead, and the page shows
    /// without them.
    #[error("The page {path} could not be read: {reason}")]
    Unreadable {
        /// The page's path, as given to [`GamePage::open`].
        path: String,
        /// What the reader reported.
        reason: String,
    },
}

/// Something the player did that the page's markup names: `data-on-activated="buy('shield', 2)"` is the action `buy`
/// with two arguments.
#[derive(Clone, Debug, PartialEq)]
pub struct PageAction {
    /// The name the markup calls.
    pub name: String,
    /// The values the markup passes, in order.
    pub arguments: Vec<PageValue>,
}

/// An HTML and CSS page a game draws over its scene.
///
/// The game owns the page and returns it from its app's `game_page` hook; the shell then feeds it input, draws it, and
/// keeps its clock. Layout is in CSS pixels, which are the engine's logical pixels, with the origin at the top left of
/// the window; display density only changes how sharply the page is drawn. Transitions and animations run on the shell's
/// clock, in seconds.
///
/// Pages can use the engine's bundled fonts by family name: `Archivo` (weights 400, 500, 600, and 700),
/// `Archivo Black`, and `JetBrains Mono`. `Inter` is the default.
///
/// Elements take the pointer, so a press on a panel never fires a weapon behind it. Give HUD readouts
/// `pointer-events: none` to let the pointer through to gameplay.
pub struct GamePage {
    path: String,
    document: Document,
    bindings: PageBindings,
    window_input: WindowInput,
    /// What the window last showed for this page. Apart from `window_input`, so that it can start over when the window was
    /// another page's meanwhile.
    window_output: WindowInput,
    /// Where the pointer last was, in logical pixels.
    pointer: Vec2,
    /// Published values by name, kept outside the bindings so that a reloaded page starts from them.
    values: BTreeMap<String, PageValue>,
    /// Where action and link collection got to in the document's events.
    events: EventCursor,
    /// Addresses of activated links the shell has not followed yet.
    links: Vec<String>,
    /// Values the player changed through fields since the game last asked.
    edits: Vec<(String, PageValue)>,
    /// What keeps each region built from code ([`GamePage::build`]), by its element's id.
    regions: HashMap<String, im::Context>,
    /// What extends fields the app builds ([`GamePage::set_field_editors`]).
    field_editors: FieldEditors,
    /// Elements that read input themselves ([`GamePage::set_surfaces`]).
    surfaces: Surfaces,
    clipboard: PageClipboard,
    /// Keys nothing used since the frame began, and those that came before it, which the frame reads.
    arriving_keys: Vec<UnusedKey>,
    unused_keys: Vec<UnusedKey>,
    /// Files dropped on the window, by the same halves.
    arriving_files: Vec<PathBuf>,
    dropped_files: Vec<PathBuf>,
    /// The modifier keys held, for field editors and surfaces.
    modifiers: PageModifiers,
    /// An input method is composing text, so keys are its own.
    composing: bool,
    /// Hears what the author pastes: browsers hand it over in an event of their own.
    #[cfg(target_arch = "wasm32")]
    pasted: joy_ui::PasteListener,
}

/// A key that went down and that nothing on the page used, for an application's own shortcuts.
#[derive(Clone, Debug, PartialEq)]
pub struct UnusedKey {
    /// What browsers call the key: `"Enter"`, `"s"`, or `" "`.
    pub key: String,
    /// The key's place on a US keyboard, such as `"KeyS"`; empty when it is not known.
    pub code: String,
    /// The modifier keys held with it.
    pub modifiers: PageModifiers,
}

/// What ties one loaded document's markup to the page's named values and actions. Rebuilt whenever the page reloads.
struct PageBindings {
    bindings: Bindings,
    model: Model,
    variables: BTreeMap<String, Var<Data>>,
    /// Filled by the markup's handlers while events are taken, and drained by the game.
    actions: Rc<RefCell<Vec<PageAction>>>,
    /// Expressions in the markup that could not be bound.
    problems: Vec<String>,
}

impl GamePage {
    /// Open the page at `path` with everything it links.
    ///
    /// `read` returns a file's contents from its path; files are found beside the page, so `assets/ui/hud.html` linking
    /// `hud.css` asks for `assets/ui/hud.css`. Pass a game's asset table for embedded text with native hot reload:
    ///
    /// ```ignore
    /// let page = GamePage::open("assets/ui/hud.html", |path| assets.read(path))?;
    /// ```
    ///
    /// Problems in the markup or styles never fail: they are logged with their file and line, and the rest of the page
    /// works. [`problems`](Self::problems) lists them for tests.
    pub fn open<Contents: Into<Vec<u8>>, Reason: Display>(
        path: &str,
        read: impl FnMut(&str) -> Result<Contents, Reason>,
    ) -> Result<Self, GamePageError> {
        let clipboard = PageClipboard::system();
        let mut document = load(path, read, &clipboard)?;
        let bindings = PageBindings::bind(&mut document, &BTreeMap::new());
        let page = Self {
            path: path.to_owned(),
            document,
            bindings,
            window_input: WindowInput::new(1.0),
            window_output: WindowInput::new(1.0),
            pointer: Vec2::splat(-1.0),
            values: BTreeMap::new(),
            events: EventCursor::default(),
            links: Vec::new(),
            edits: Vec::new(),
            regions: HashMap::new(),
            field_editors: FieldEditors::default(),
            surfaces: Surfaces::default(),
            clipboard,
            arriving_keys: Vec::new(),
            unused_keys: Vec::new(),
            arriving_files: Vec::new(),
            dropped_files: Vec::new(),
            modifiers: PageModifiers::NONE,
            composing: false,
            #[cfg(target_arch = "wasm32")]
            pasted: joy_ui::PasteListener::new(),
        };
        page.log_problems();
        Ok(page)
    }

    /// Open the page again after an edit, keeping its published values and what the player was doing (focus, scrolling,
    /// and typed text). On an error the page stays as it was.
    pub fn reload<Contents: Into<Vec<u8>>, Reason: Display>(
        &mut self,
        read: impl FnMut(&str) -> Result<Contents, Reason>,
    ) -> Result<(), GamePageError> {
        let mut document = load(&self.path, read, &self.clipboard)?;
        let bindings = PageBindings::bind(&mut document, &self.values);
        document.keep_state_from(&self.document);

        // Actions the player already took still count.
        bindings.actions.borrow_mut().append(&mut self.bindings.actions.borrow_mut());
        self.document = document;
        self.bindings = bindings;
        self.events = EventCursor::default();
        // Regions are built again, in the new document, by the next `build`.
        self.regions.clear();
        self.field_editors.set(Vec::new());
        self.surfaces.set(Vec::new());
        self.log_problems();
        Ok(())
    }

    /// Publish `value` as `name` for the page's markup to read: `{{name}}` in text, or `data-if`, `data-class-…`, and
    /// `data-style-…` expressions. Setting an equal value costs a comparison, so publish every frame.
    ///
    /// Markup shows nothing for a name until it is first set, and a name still missing when the page is drawn is logged,
    /// so give values that come later an initial one.
    pub fn set(&mut self, name: &str, value: impl Into<PageValue>) {
        let value = value.into();
        if self.values.get(name) == Some(&value) {
            return;
        }
        self.bindings.set(name, value.clone());
        self.values.insert(name.to_owned(), value);
    }

    /// The value last published as `name`.
    pub fn value(&self, name: &str) -> Option<&PageValue> {
        self.values.get(name)
    }

    /// What the player asked for since the last call, oldest first. Read it in the app's `input` phase, before the
    /// frame's fixed updates.
    pub fn take_actions(&mut self) -> Vec<PageAction> {
        std::mem::take(&mut *self.bindings.actions.borrow_mut())
    }

    /// The values the player changed since the last call through fields tied to a name (`data-value="volume"` on a text
    /// field, slider, or select; `data-checked="muted"` on a checkbox), oldest first. [`value`](Self::value) already
    /// returns the new value. Read edits before publishing the same names again, or publishing undoes them.
    pub fn take_edits(&mut self) -> Vec<(String, PageValue)> {
        std::mem::take(&mut self.edits)
    }

    /// Build the contents of the element with `id` from code: panels whose rows, fields, and controls follow the game's
    /// own data more closely than markup can, such as an editor's inspector.
    ///
    /// Call it every frame with the whole of what the region shows. Widgets keep their elements, focus, and scrolling
    /// between calls and only changes touch the page, so a region that builds the same content again costs little. Each
    /// call reports the input since the last. Everything built is an element the page's style sheets can style, by its
    /// own classes ([`PageUi::class`]) or the widgets' `ru-` ones.
    ///
    /// Returns what `build` does, or `None` when the page has no such element.
    pub fn build<Output>(&mut self, id: &str, build: impl FnOnce(&mut PageUi<'_>) -> Output) -> Option<Output> {
        if !self.regions.contains_key(id) {
            let root = self.document.element_by_id(id)?;
            let region = im::Context::mount(&mut self.document, root).ok()?;
            self.regions.insert(id.to_owned(), region);
        }
        let region = self.regions.get_mut(id)?;
        let output = region.frame(&mut self.document, build);
        for problem in region.problems() {
            log::warn!("{}: {problem}", self.path);
        }
        Some(output)
    }

    /// Extend fields built from code, each by its `input` or `textarea` element, until the next call. A field editor hears
    /// keys before its field does and every change to the field's text right after it. Call it after each
    /// [`build`](Self::build) with every field the page then has.
    pub fn set_field_editors(&mut self, editors: Vec<(NodeId, SharedFieldEditor)>) {
        self.field_editors.set(editors);
    }

    /// Let elements built from code read the pointer and keyboard themselves, each by its element, until the next call.
    /// Call it after each [`build`](Self::build) with every surface the page then has. Give such an element a `tabindex`,
    /// so that it can hold the page's focus, and `touch-action: none`, so that a finger on it does not scroll the page.
    pub fn set_surfaces(&mut self, surfaces: Vec<(NodeId, SharedSurface)>) {
        self.surfaces.set(surfaces);
    }

    /// Put `text` on the clipboard, for a surface's own copy command. Browsers allow it only soon after the key press or
    /// click that asked for it.
    pub fn copy_text(&mut self, text: &str) {
        self.clipboard.write(text);
    }

    /// Color stretches of the page's text that style sheets know as `::highlight(name)`, replacing the last ones. It costs
    /// no layout, so it suits code, whose words would otherwise each need an element.
    pub fn highlight(&mut self, name: &str, ranges: &[TextRange]) {
        self.document.set_highlight(name, ranges);
    }

    /// Markup and style problems found in the page, each with its file, line, and column: unknown properties, names no
    /// expression can parse, and linked files that could not be read. Empty for a healthy page.
    pub fn problems(&self) -> Vec<String> {
        let authored = self.document.diagnostics();
        let authored = authored.chunks(1).map(|problem| self.document.render_diagnostics(problem).trim().to_owned());
        authored.chain(self.bindings.problems.iter().cloned()).collect()
    }

    /// The text the element with `id` shows, or `None` without one. For tests and tools.
    pub fn text(&self, id: &str) -> Option<String> {
        let node = self.document.element_by_id(id)?;
        Some(self.document.text_content(node))
    }

    /// The center of the element with `id` in logical pixels, transforms included, where a test can press it; `None`
    /// when the page has no such element or nothing is laid out for it (`display: none`). Positions follow the last
    /// drawn frame.
    pub fn element_center(&self, id: &str) -> Option<Vec2> {
        self.element_rect(id).map(|rect| rect.center())
    }

    /// Where the element with `id` was last drawn, transforms included, so a game can draw into a space its page leaves:
    /// a viewport or a map. `None` when the page has no such element or nothing is laid out for it.
    pub fn element_rect(&self, id: &str) -> Option<Rect> {
        let bounds = self.document.drawn_rect(self.document.element_by_id(id)?)?;
        Some(Rect::from_min_size(Vec2::new(bounds.x, bounds.y), Vec2::new(bounds.w, bounds.h)))
    }

    /// The keys since the last frame that nothing on the page used, oldest first. Remove the ones acted on, so nothing else
    /// acts on them too; the rest are forgotten when the next frame begins.
    pub fn unused_keys(&mut self) -> &mut Vec<UnusedKey> {
        &mut self.unused_keys
    }

    /// The files dropped on the window since the last frame. Surfaces under the pointer hear of them too.
    pub fn take_dropped_files(&mut self) -> Vec<PathBuf> {
        std::mem::take(&mut self.dropped_files)
    }

    /// Whether the page takes the pointer at `point` (logical pixels), so what is under it should not.
    pub fn covers(&self, point: Vec2) -> bool {
        self.document.covers(point.x, point.y)
    }

    /// Scroll what holds the element with `id` until it shows. Does nothing for a missing element.
    pub fn reveal(&mut self, id: &str) {
        if let Some(node) = self.document.element_by_id(id) {
            self.document.scroll_into_view(node);
        }
    }

    /// Give the element with `id` the keyboard focus. Does nothing for a missing element or one that takes no focus.
    pub fn focus(&mut self, id: &str) {
        if let Some(node) = self.document.element_by_id(id) {
            self.document.focus(PLAYER, Some(node), FocusFrom::Script);
        }
    }

    /// Take the keyboard focus from whatever has it, which ends text entry.
    pub fn blur(&mut self) {
        self.document.focus(PLAYER, None, FocusFrom::Script);
    }

    /// Whether the element with the keyboard focus, or one around it, has `class`.
    pub fn focus_is_within(&self, class: &str) -> bool {
        let mut at = self.document.focused(PLAYER);
        while let Some(node) = at {
            let classes = self.document.attr(node, CLASSES).unwrap_or_default();
            if classes.split_whitespace().any(|name| name == class) {
                return true;
            }
            at = self.document.tree().get(node).and_then(|node| node.parent());
        }
        false
    }

    /// The id of the element with the keyboard focus, or `None` without one. For tests and tools.
    pub fn focused(&self) -> Option<String> {
        let node = self.document.focused(PLAYER)?;
        self.document.attr(node, "id").map(str::to_owned)
    }
}

/// The shell's side of a page: input, the frame clock, and layout.
#[doc(hidden)]
impl GamePage {
    /// Offer a window event to the page; returns whether the page took it, so gameplay should not.
    pub fn on_window_event(&mut self, window: &Window, event: &WindowEvent) -> bool {
        let taken = self.take_window_event(window, event);
        match event {
            WindowEvent::KeyboardInput {
                event,
                ..
            } if (event.state == ElementState::Pressed) && !taken => {
                let (key, code) = (key_name(&event.logical_key), code_name(event.physical_key));
                self.note_unused_key(&key, &code, self.modifiers);
            }
            WindowEvent::DroppedFile(path) => self.arriving_files.push(path.clone()),
            _ => {}
        }
        taken
    }

    fn take_window_event(&mut self, window: &Window, event: &WindowEvent) -> bool {
        // Pointer positions are encoded with winit's own ratio, which can differ from the drawing scale in browsers.
        let scale = window.scale_factor();
        self.window_input.scale = scale as f32;
        if self.offer_to_field_editor(event) || self.offer_to_surface(event) {
            return true;
        }
        let scrolling = predominant_scroll(event);
        let taken = self.window_input.input(&mut self.document, scrolling.as_ref().unwrap_or(event)).taken;
        if !matches!(event, WindowEvent::CursorMoved { .. }) {
            self.field_editors.edited(&mut self.document);
        }
        if let WindowEvent::CursorMoved {
            position,
            ..
        } = event
        {
            let position = position.to_logical::<f32>(scale);
            self.pointer = Vec2::new(position.x, position.y);
        }
        let taken = self.tell_surfaces(event, taken) || taken;
        match event {
            // A panel keeps scrolling that happens over it, also when it has nothing to scroll.
            WindowEvent::MouseWheel {
                ..
            } => taken || self.covers(self.pointer),
            _ => taken,
        }
    }

    /// Give a key press to the field editor of the field being typed in; returns whether it kept it.
    fn offer_to_field_editor(&mut self, event: &WindowEvent) -> bool {
        match event {
            WindowEvent::ModifiersChanged(held) => {
                let held = held.state();
                self.modifiers = PageModifiers::NONE
                    .with_shift(held.shift_key())
                    .with_ctrl(held.control_key())
                    .with_alt(held.alt_key())
                    .with_meta(held.super_key());
                false
            }
            WindowEvent::Ime(ime) => {
                self.composing = matches!(ime, Ime::Preedit(text, _) if !text.is_empty());
                false
            }
            WindowEvent::Focused(false) => {
                self.composing = false;
                false
            }
            WindowEvent::KeyboardInput {
                event,
                ..
            } if (event.state == ElementState::Pressed) && !self.composing => {
                let (key, code) = (key_name(&event.logical_key), code_name(event.physical_key));
                let mut press = KeyEvent::down(&key, &code);
                press.mods = self.modifiers;
                press.repeat = event.repeat;
                self.field_editors.key(&mut self.document, &press)
            }
            _ => false,
        }
    }

    /// Offer what a surface keeps from the rest of the page: the wheel over it, and keys while it has the focus. Returns
    /// whether it did.
    fn offer_to_surface(&mut self, event: &WindowEvent) -> bool {
        match event {
            WindowEvent::MouseWheel {
                delta,
                ..
            } => {
                let delta = match delta {
                    MouseScrollDelta::LineDelta(x, y) => Vec2::new(-x, -y) * WHEEL_LINE,
                    MouseScrollDelta::PixelDelta(moved) => {
                        Vec2::new(-moved.x as f32, -moved.y as f32) / self.window_input.scale
                    }
                };
                self.surfaces.wheel(&mut self.document, self.pointer, delta, self.modifiers)
            }
            WindowEvent::KeyboardInput {
                event,
                ..
            } if (event.state == ElementState::Pressed) && !self.composing => {
                let (key, code) = (key_name(&event.logical_key), code_name(event.physical_key));
                let mut press = KeyEvent::down(&key, &code);
                press.mods = self.modifiers;
                press.repeat = event.repeat;
                let focused = self.surfaces.focused(&self.document);
                self.surface_key(focused, &press)
            }
            _ => false,
        }
    }

    /// Tell surfaces of input that the page heard too. Returns whether one of them has it, of what the page left (not
    /// `page_took`).
    fn tell_surfaces(&mut self, event: &WindowEvent, page_took: bool) -> bool {
        let (document, pointer) = (&mut self.document, self.pointer);
        match event {
            WindowEvent::CursorMoved {
                ..
            } => return self.surfaces.pointer_move(document, pointer),
            WindowEvent::MouseInput {
                state,
                button,
                ..
            } => {
                let Some(button) = mouse_button(*button) else {
                    return false;
                };
                return match state {
                    ElementState::Pressed => self.surfaces.press(document, pointer, button, self.modifiers),
                    ElementState::Released => self.surfaces.release(document, pointer, button, self.modifiers),
                };
            }
            WindowEvent::Touch(touch) => {
                let scale = self.window_input.scale;
                let at = Vec2::new(touch.location.x as f32, touch.location.y as f32) / scale;
                match touch.phase {
                    TouchPhase::Started => self.surfaces.touch_start(document, touch.id, at),
                    TouchPhase::Moved => self.surfaces.touch_move(document, touch.id, at),
                    TouchPhase::Ended => self.surfaces.touch_end(document, touch.id, at),
                    TouchPhase::Cancelled => self.surfaces.cancel(document),
                }
            }
            WindowEvent::KeyboardInput {
                event,
                ..
            } => {
                let (key, code) = (key_name(&event.logical_key), code_name(event.physical_key));
                if event.state == ElementState::Released {
                    self.surfaces.key_up(document, &KeyEvent::up(&key, &code));
                } else if !page_took && !self.composing {
                    let mut press = KeyEvent::down(&key, &code);
                    press.mods = self.modifiers;
                    press.repeat = event.repeat;
                    let hovered = self.surfaces.hovered(document, pointer);
                    return self.surface_key(hovered, &press);
                }
            }
            WindowEvent::DroppedFile(path) => self.surfaces.file_drop(document, path),
            WindowEvent::Focused(false) => self.surfaces.cancel(document),
            _ => {}
        }
        false
    }

    /// Offer a key going down to `surface`, unless a field is being typed in; returns whether it used it.
    fn surface_key(&mut self, surface: Option<NodeId>, key: &KeyEvent<'_>) -> bool {
        let Some(surface) = surface.filter(|_| self.document.editing(PLAYER).is_none()) else {
            return false;
        };
        if key.mods.shortcut() && !key.mods.shift && key.key.eq_ignore_ascii_case(PASTE_KEY) {
            let text = self.clipboard.read().unwrap_or_default();
            return self.surfaces.offer(&mut self.document, surface, &SurfaceEvent::Paste(&text));
        }
        self.surfaces.offer(&mut self.document, surface, &SurfaceEvent::Key(key))
    }

    fn note_unused_key(&mut self, key: &str, code: &str, modifiers: PageModifiers) {
        self.arriving_keys.push(UnusedKey {
            key: key.to_owned(),
            code: code.to_owned(),
            modifiers,
        });
    }

    /// Hold `modifiers` for the input that follows. Key presses bring their own.
    pub fn set_modifiers(&mut self, modifiers: PageModifiers) {
        self.modifiers = modifiers;
    }

    /// Keep what is copied within this page, so that tests leave the author's clipboard alone.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn isolate_clipboard(&mut self) {
        self.clipboard.isolate();
    }

    /// Move the mouse to `position` (logical pixels); returns whether the page took it.
    pub fn pointer_move(&mut self, position: Vec2) -> bool {
        self.pointer = position;
        let taken = self.document.input(PLAYER, Input::PointerMove(Pointer::mouse(position.x, position.y))).taken;
        self.surfaces.pointer_move(&mut self.document, position) || taken
    }

    /// Press the primary button at `position` (logical pixels); returns whether the page took it.
    pub fn pointer_press(&mut self, position: Vec2) -> bool {
        self.button_press(position, Button::Primary)
    }

    /// Release the primary button at `position` (logical pixels); returns whether the page took it.
    pub fn pointer_release(&mut self, position: Vec2) -> bool {
        self.button_release(position, Button::Primary)
    }

    /// Press `button` at `position` (logical pixels); returns whether the page took it.
    pub fn button_press(&mut self, position: Vec2, button: Button) -> bool {
        self.pointer = position;
        let pointer = Pointer::mouse(position.x, position.y);
        let press = Input::PointerDown {
            pointer,
            button,
        };
        let taken = self.document.input(PLAYER, press).taken;
        self.surfaces.press(&mut self.document, position, button, self.modifiers) || taken
    }

    /// Release `button` at `position` (logical pixels); returns whether the page took it.
    pub fn button_release(&mut self, position: Vec2, button: Button) -> bool {
        self.pointer = position;
        let pointer = Pointer::mouse(position.x, position.y);
        let release = Input::PointerUp {
            pointer,
            button,
        };
        let taken = self.document.input(PLAYER, release).taken;
        self.surfaces.release(&mut self.document, position, button, self.modifiers) || taken
    }

    /// Turn the wheel over the pointer by `delta` logical pixels, positive scrolling down and right; returns whether the
    /// page took it. A panel keeps scrolling that happens over it, also when it has nothing to scroll.
    pub fn wheel(&mut self, delta: Vec2) -> bool {
        if self.surfaces.wheel(&mut self.document, self.pointer, delta, self.modifiers) {
            return true;
        }
        let input = Input::Wheel {
            dx: delta.x,
            dy: delta.y,
        };
        self.document.input(PLAYER, input).taken || self.covers(self.pointer)
    }

    /// Pinch over the pointer, spreading the fingers by `scale` (above 1 zooms in); returns whether the page took it.
    pub fn pinch(&mut self, scale: f32) -> bool {
        let gesture = Gesture::at(self.pointer.x, self.pointer.y).with_scale(scale);
        self.document.input(PLAYER, Input::Gesture(gesture)).taken
    }

    /// Type `text` into the focused field; returns whether the page took it.
    pub fn type_text(&mut self, text: &str) -> bool {
        let taken = self.document.input(PLAYER, Input::Text(text)).taken;
        self.field_editors.edited(&mut self.document);
        taken
    }

    /// Put `text` over the selection of the field being typed in, as pasting does, or else give it to the surface with
    /// the keyboard; returns whether either took it.
    pub fn paste(&mut self, text: &str) -> bool {
        if self.document.editing(PLAYER).is_none() {
            let surface = self.surfaces.with_keyboard(&self.document, self.pointer);
            return surface
                .is_some_and(|surface| self.surfaces.offer(&mut self.document, surface, &SurfaceEvent::Paste(text)));
        }
        self.document.insert_text(PLAYER, text);
        self.field_editors.edited(&mut self.document);
        true
    }

    /// Drop the file at `path` on the window.
    pub fn drop_file(&mut self, path: &Path) {
        self.arriving_files.push(path.to_path_buf());
        self.surfaces.file_drop(&mut self.document, path);
    }

    /// Press and release the key a browser calls `key` (`"Enter"`, `"Tab"`, `"a"`) with `modifiers` held; returns
    /// whether the page took it.
    pub fn press_key(&mut self, key: &str, modifiers: PageModifiers) -> bool {
        let taken = self.key(key, "", true, modifiers);
        self.key(key, "", false, modifiers);
        taken
    }

    /// Move `key`, at the place `code` of a US keyboard (empty when unknown), down or up with `modifiers` held; returns
    /// whether the page took it.
    pub fn key(&mut self, key: &str, code: &str, down: bool, modifiers: PageModifiers) -> bool {
        self.modifiers = modifiers;
        let taken = self.take_key(key, code, down, modifiers);
        if down && !taken {
            self.note_unused_key(key, code, modifiers);
        }
        taken
    }

    fn take_key(&mut self, key: &str, code: &str, down: bool, modifiers: PageModifiers) -> bool {
        let mut event = if down { KeyEvent::down(key, code) } else { KeyEvent::up(key, code) };
        event.mods = modifiers;
        if self.field_editors.key(&mut self.document, &event) {
            return true;
        }
        let focused = self.surfaces.focused(&self.document);
        if down && self.surface_key(focused, &event) {
            return true;
        }
        let taken = self.document.input(PLAYER, Input::Key(event)).taken;
        self.field_editors.edited(&mut self.document);
        if !down {
            self.surfaces.key_up(&mut self.document, &event);
        } else if !taken {
            let hovered = self.surfaces.hovered(&self.document, self.pointer);
            return self.surface_key(hovered, &event);
        }
        taken
    }

    /// The pointer went somewhere the page cannot see, such as onto a development panel over it.
    pub fn pointer_leave(&mut self) {
        self.document.input(PLAYER, Input::PointerLeave(Pointer::mouse(0.0, 0.0)));
    }

    /// Whether the player is typing into one of the page's fields, so keys are not gameplay's.
    pub fn is_typing(&self) -> bool {
        self.document.input_hints(PLAYER).is_some()
    }

    /// Start a frame at `time_seconds` on the shell's clock: collect the actions and links of the input since the last
    /// frame. Safe to call again for a frame that was never drawn.
    pub fn begin_frame(&mut self, time_seconds: f64) {
        self.document.set_time(time_seconds);
        self.unused_keys = std::mem::take(&mut self.arriving_keys);
        self.dropped_files = std::mem::take(&mut self.arriving_files);
        #[cfg(target_arch = "wasm32")]
        {
            for text in self.pasted.take() {
                self.paste(&text);
            }
            let surface = self.surfaces.with_keyboard(&self.document, self.pointer).is_some();
            self.pasted.set_typing(self.is_typing() || surface);
        }
        let events = self.events.read(&self.document).to_vec();
        if events.is_empty() {
            return;
        }
        self.bindings.bindings.take_events(&self.document, &events);
        self.edits.extend(self.bindings.collect_edits(&mut self.values));
        for event in events.iter().filter(|event| matches!(event.kind, EventKind::Activated)) {
            self.links.extend(self.document.attr(event.node, LINK_ADDRESS).map(str::to_owned));
        }
    }

    /// Addresses of the links (`<a href="…">`) activated since the last call, for the shell to follow.
    pub fn take_links(&mut self) -> Vec<String> {
        std::mem::take(&mut self.links)
    }

    /// Bring the document up to date with its published values; returns it ready to lay out and draw.
    pub(crate) fn prepare(&mut self) -> &mut Document {
        for problem in self.bindings.flush(&mut self.document) {
            log::warn!("{problem}");
        }
        &mut self.document
    }

    /// Tell the page how many physical pixels a logical one is drawn with, for `resolution` media queries and pictures
    /// made to fit.
    pub(crate) fn set_density(&mut self, density: f32) {
        if let Some(resolution) = Resolution::dppx(density) {
            self.document.set_media_resolution(resolution);
        }
    }

    /// Lay the page out for a `size` (logical pixels) window without drawing it.
    pub fn layout(&mut self, size: Vec2) {
        self.prepare().update(page_viewport(size));
    }

    /// Give `window` the cursor and input method the page wants, when they changed. Only one page of a window can have
    /// these at a time: pass `regained` when another page or layer had them since the last call.
    pub fn show_cursor(&mut self, window: &Window, regained: bool) {
        if regained {
            self.window_output = WindowInput::new(window.scale_factor());
            window.set_ime_allowed(false);
        }
        self.window_output.scale = window.scale_factor() as f32;
        self.window_output.show(&self.document, window);
    }

    fn log_problems(&self) {
        for problem in self.problems() {
            log::warn!("{problem}");
        }
    }
}

impl PageBindings {
    /// Bind `document`'s markup, starting from already published `values`. Every action the markup names is accepted;
    /// the game decides which ones mean something.
    fn bind(document: &mut Document, values: &BTreeMap<String, PageValue>) -> Self {
        let bindings = Bindings::new();
        let model = Model::new(&bindings);
        // Games publish values as they have them, which can be after the page opens.
        model.set_accepts_late_names(true);

        let actions: Rc<RefCell<Vec<PageAction>>> = Rc::default();
        let root = document.tree().root();
        for used in model.uses(document, root) {
            if !matches!(used.what, Used::Handler(_)) {
                continue;
            }
            let (name, queue) = (used.name.clone(), Rc::clone(&actions));
            model.handler_with(&used.name, None, move |arguments| {
                queue.borrow_mut().push(PageAction {
                    name: name.clone(),
                    arguments: arguments.iter().filter_map(PageValue::from_data).collect(),
                });
                Ok(())
            });
        }

        let mut bound = Self {
            bindings,
            model,
            variables: BTreeMap::new(),
            actions,
            problems: Vec::new(),
        };
        for (name, value) in values {
            bound.set(name, value.clone());
        }
        let result = bound.model.bind(&mut bound.bindings, document, root);
        bound.problems = result.errors.iter().map(ToString::to_string).collect();
        if values.is_empty() {
            // Nothing can be published before the page opens, so every name is missing here. Names still missing when
            // the page is drawn are reported then.
            bound.model.take_problems();
        }
        bound
    }

    /// Write a value, naming it for the markup the first time.
    fn set(&mut self, name: &str, value: PageValue) {
        let data = value.into_data();
        if let Some(variable) = self.variables.get(name) {
            variable.set(data);
            return;
        }
        let variable = self.bindings.var(data);
        self.model.data(name, &variable);
        self.variables.insert(name.to_owned(), variable);
    }

    /// Bring `values` up to date with what the player's fields changed, and return the changes.
    fn collect_edits(&self, values: &mut BTreeMap<String, PageValue>) -> Vec<(String, PageValue)> {
        let mut edits = Vec::new();
        for (name, variable) in &self.variables {
            // Fields hold single values; lists and records only ever go to the page.
            let Some(published) = values.get_mut(name).filter(|value| value.is_single()) else {
                continue;
            };
            if let Some(shown) = PageValue::from_data(&variable.peek())
                && shown != *published
            {
                *published = shown.clone();
                edits.push((name.clone(), shown));
            }
        }
        edits
    }

    /// Run the markup whose values changed; returns what went wrong, such as names without a value.
    fn flush(&mut self, document: &mut Document) -> Vec<String> {
        self.bindings.flush(document);
        self.model.take_problems().iter().map(ToString::to_string).collect()
    }
}

/// The clipboard a page's fields and surfaces share: the system's, or one of the page's own where there is none.
///
/// Browsers only let a page write theirs; what is pasted there arrives through [`joy_ui::PasteListener`].
#[derive(Clone, Default)]
struct PageClipboard(#[cfg(not(target_arch = "wasm32"))] Arc<Mutex<ClipboardStore>>);

#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
struct ClipboardStore {
    system: Option<arboard::Clipboard>,
    /// What was copied last, while there is no system clipboard to ask.
    own: Option<String>,
}

#[cfg(not(target_arch = "wasm32"))]
impl PageClipboard {
    fn system() -> Self {
        Self(Arc::new(Mutex::new(ClipboardStore {
            system: arboard::Clipboard::new().ok(),
            own: None,
        })))
    }

    fn store(&self) -> MutexGuard<'_, ClipboardStore> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn isolate(&self) {
        self.store().system = None;
    }

    fn read(&self) -> Option<String> {
        let mut store = self.store();
        match &mut store.system {
            Some(system) => system.get_text().ok(),
            None => store.own.clone(),
        }
    }

    fn write(&self, text: &str) {
        let mut store = self.store();
        match &mut store.system {
            Some(system) => {
                if let Err(error) = system.set_text(text) {
                    log::warn!("Copying failed: {error}");
                }
            }
            None => store.own = Some(text.to_owned()),
        }
    }
}

#[cfg(target_arch = "wasm32")]
impl PageClipboard {
    fn system() -> Self {
        Self::default()
    }

    fn read(&self) -> Option<String> {
        None
    }

    fn write(&self, text: &str) {
        joy_ui::write_clipboard(text);
    }
}

impl ruin::document::Clipboard for PageClipboard {
    fn get_text(&mut self) -> Option<String> {
        self.read()
    }

    fn set_text(&mut self, text: &str) {
        self.write(text);
    }
}

/// Ruin's viewport for a window of `size` logical pixels.
pub(crate) fn page_viewport(size: Vec2) -> PageViewport {
    PageViewport {
        width: size.x,
        height: size.y,
        auto_height: false,
    }
}

/// Read a page and what it links, with the engine's fonts and the page's `clipboard` available to it.
fn load<Contents: Into<Vec<u8>>, Reason: Display>(
    path: &str,
    mut read: impl FnMut(&str) -> Result<Contents, Reason>,
    clipboard: &PageClipboard,
) -> Result<Document, GamePageError> {
    let (mut document, _) =
        PageFiles::open(path, |file| read(file).map(Into::into).map_err(|reason| reason.to_string())).map_err(
            |reason| GamePageError::Unreadable {
                path: path.to_owned(),
                reason,
            },
        )?;
    for face in fonts::FACES {
        let info = FaceInfo {
            weight: face.weight,
            ..FaceInfo::default()
        };
        document.add_font(face.family, face.data.to_vec(), info);
    }
    document.set_clipboard(Some(Box::new(clipboard.clone())));
    Ok(document)
}

/// A trackpad's scrolling along its larger axis only, as code editors scroll, so that a vertical swipe never drifts
/// sideways. Nothing for every other event, which goes to the page as it is.
fn predominant_scroll(event: &WindowEvent) -> Option<WindowEvent> {
    let mut event = event.clone();
    let WindowEvent::MouseWheel {
        delta: MouseScrollDelta::PixelDelta(moved),
        ..
    } = &mut event
    else {
        return None;
    };
    if moved.x.abs() > moved.y.abs() {
        moved.y = 0.0;
    } else {
        moved.x = 0.0;
    }
    Some(event)
}

#[cfg(test)]
#[path = "page.test.rs"]
mod tests;
