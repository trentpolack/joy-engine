// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! A game's page: the document, the values and actions its markup names, and the input it takes.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt::Display;
use std::rc::Rc;

use joy_core::math::Vec2;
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
    Input,
    Pointer,
    User,
};
use ruin::text::FaceInfo;
use ruin::winit::WindowInput;
use ruin::{
    Document,
    PageFiles,
    Viewport as PageViewport,
};
use winit::event::WindowEvent;
use winit::window::Window;

use crate::value::PageValue;

/// Whose mouse, keyboard, and touches a page hears. Pages have one player for now.
const PLAYER: User = User::FIRST;

/// The attribute holding a link's address.
const LINK_ADDRESS: &str = "href";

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
    /// Published values by name, kept outside the bindings so that a reloaded page starts from them.
    values: BTreeMap<String, PageValue>,
    /// Where action and link collection got to in the document's events.
    events: EventCursor,
    /// Addresses of activated links the shell has not followed yet.
    links: Vec<String>,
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
        let mut document = load(path, read)?;
        let bindings = PageBindings::bind(&mut document, &BTreeMap::new());
        let page = Self {
            path: path.to_owned(),
            document,
            bindings,
            window_input: WindowInput::new(1.0),
            values: BTreeMap::new(),
            events: EventCursor::default(),
            links: Vec::new(),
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
        let mut document = load(&self.path, read)?;
        let bindings = PageBindings::bind(&mut document, &self.values);
        document.keep_state_from(&self.document);

        // Actions the player already took still count.
        bindings.actions.borrow_mut().append(&mut self.bindings.actions.borrow_mut());
        self.document = document;
        self.bindings = bindings;
        self.events = EventCursor::default();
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
        let bounds = self.document.drawn_rect(self.document.element_by_id(id)?)?;
        Some(Vec2::new(bounds.x + (bounds.w * 0.5), bounds.y + (bounds.h * 0.5)))
    }
}

/// The shell's side of a page: input, the frame clock, and layout.
#[doc(hidden)]
impl GamePage {
    /// Offer a window event to the page; returns whether the page took it, so gameplay should not.
    pub fn on_window_event(&mut self, window: &Window, event: &WindowEvent) -> bool {
        // Pointer positions are encoded with winit's own ratio, which can differ from the drawing scale in browsers.
        self.window_input.scale = window.scale_factor() as f32;
        self.window_input.input(&mut self.document, event).taken
    }

    /// Move the mouse to `position` (logical pixels); returns whether the page took it.
    pub fn pointer_move(&mut self, position: Vec2) -> bool {
        self.document.input(PLAYER, Input::PointerMove(Pointer::mouse(position.x, position.y))).taken
    }

    /// Press the primary button at `position` (logical pixels); returns whether the page took it.
    pub fn pointer_press(&mut self, position: Vec2) -> bool {
        let pointer = Pointer::mouse(position.x, position.y);
        let button = Button::Primary;
        self.document
            .input(
                PLAYER,
                Input::PointerDown {
                    pointer,
                    button,
                },
            )
            .taken
    }

    /// Release the primary button at `position` (logical pixels); returns whether the page took it.
    pub fn pointer_release(&mut self, position: Vec2) -> bool {
        let pointer = Pointer::mouse(position.x, position.y);
        let button = Button::Primary;
        self.document
            .input(
                PLAYER,
                Input::PointerUp {
                    pointer,
                    button,
                },
            )
            .taken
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
        let events = self.events.read(&self.document).to_vec();
        if events.is_empty() {
            return;
        }
        self.bindings.bindings.take_events(&self.document, &events);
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

    /// Lay the page out for a `size` (logical pixels) window without drawing it.
    pub fn layout(&mut self, size: Vec2) {
        self.prepare().update(page_viewport(size));
    }

    /// Give `window` the cursor and input method the page wants, when they changed.
    pub fn show_cursor(&mut self, window: &Window) {
        self.window_input.show(&self.document, window);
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

    /// Run the markup whose values changed; returns what went wrong, such as names without a value.
    fn flush(&mut self, document: &mut Document) -> Vec<String> {
        self.bindings.flush(document);
        self.model.take_problems().iter().map(ToString::to_string).collect()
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

/// Read a page and what it links, with the engine's fonts available to it.
fn load<Contents: Into<Vec<u8>>, Reason: Display>(
    path: &str,
    mut read: impl FnMut(&str) -> Result<Contents, Reason>,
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
    Ok(document)
}

#[cfg(test)]
#[path = "page.test.rs"]
mod tests;
