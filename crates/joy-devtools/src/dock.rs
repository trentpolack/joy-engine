// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The development dock: a row of launchers at the bottom-right corner whose panels open above it, one at a time.
//!
//! Tools that are present this frame take slots from the right in a fixed order: post-processing, config, then stats.
//! Opening one panel closes the others. Tools may claim keys (for example a pause shortcut) so the shell keeps them
//! from gameplay.

/// Distance from the viewport's bottom edge in logical pixels; the style sheet keeps the same distance at the side.
const EDGE: f32 = 12.0;
/// Launcher height in logical pixels, as the style sheet draws it.
const LAUNCHER_HEIGHT: f32 = 36.0;
/// Gap between the launchers and an open panel in logical pixels.
const GAP: f32 = 8.0;

/// A development tool with a launcher in the dock, in slot order from the right.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DockTool {
    /// The post-processing editor.
    PostProcessing,
    /// A game's configuration panel.
    Config,
    /// Runtime statistics.
    Stats,
}

impl DockTool {
    pub(crate) const ALL: [DockTool; 3] = [DockTool::PostProcessing, DockTool::Config, DockTool::Stats];

    /// The tool's region of the development page, which also names its elements.
    pub(crate) fn region(self) -> &'static str {
        match self {
            Self::PostProcessing => "post-processing",
            Self::Config => "config",
            Self::Stats => "stats",
        }
    }
}

/// What a tool's launcher shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Launcher {
    /// Its name.
    pub label: String,
    /// A short readout after the name, left out on narrow screens.
    pub detail: String,
    /// It holds unsaved changes.
    pub unsaved: bool,
}

/// Which tools are present and open, the room they take, and the keys they claimed.
#[derive(Debug, Default)]
pub(crate) struct Dock {
    frame: u64,
    open: Option<DockTool>,
    /// Each tool's launcher and the frame it last asked for it.
    launchers: Vec<(DockTool, Launcher, u64)>,
    bottom_inset: f32,
    /// Keys by DOM code name, and the frame a tool last claimed them.
    claimed: Vec<(String, u64)>,
    /// Claimed keys that went down since the last frame.
    pressed: Vec<String>,
}

impl Dock {
    /// Start a frame. Launchers and claims that no tool renewed in the last one expire.
    pub fn begin_frame(&mut self) {
        let previous = self.frame;
        self.frame += 1;
        self.launchers.retain(|(.., seen)| *seen >= previous);
        self.claimed.retain(|(_, seen)| *seen >= previous);
        if let Some(open) = self.open.filter(|open| previous > 0 && !self.is_present(*open)) {
            self.close(open);
        }
    }

    /// End a frame, in which tools have read the keys they claimed.
    pub fn end_frame(&mut self) {
        self.pressed.clear();
    }

    /// Show `tool`'s launcher this frame.
    pub fn launch(&mut self, tool: DockTool, launcher: Launcher) {
        self.launchers.retain(|(present, ..)| *present != tool);
        self.launchers.push((tool, launcher, self.frame));
    }

    /// The launchers asked for this frame, from the right.
    pub fn launchers(&self) -> impl Iterator<Item = (DockTool, &Launcher)> {
        DockTool::ALL.into_iter().filter_map(|tool| {
            let (_, launcher, _) =
                self.launchers.iter().find(|(present, _, seen)| *present == tool && *seen == self.frame)?;
            Some((tool, launcher))
        })
    }

    fn is_present(&self, tool: DockTool) -> bool {
        self.launchers.iter().any(|(present, ..)| *present == tool)
    }

    /// The tool whose panel is open, if any.
    pub fn open(&self) -> Option<DockTool> {
        self.open
    }

    /// Open `tool`'s panel, closing any other, or close it when it is open.
    pub fn toggle(&mut self, tool: DockTool) {
        self.open = if self.open == Some(tool) { None } else { Some(tool) };
    }

    /// Close `tool`'s panel if it is the one that is open.
    pub fn close(&mut self, tool: DockTool) {
        if self.open == Some(tool) {
            self.open = None;
        }
    }

    /// Keep the dock above a bar `height` logical pixels tall at the bottom of the screen.
    pub fn set_bottom_inset(&mut self, height: f32) {
        self.bottom_inset = height.max(0.0);
    }

    /// The launchers' distance from the bottom edge in logical pixels.
    pub fn launcher_bottom(&self) -> f32 {
        self.bottom_inset + EDGE
    }

    /// Height the dock occupies above the bottom edge in logical pixels; zero without launchers.
    pub fn height(&self) -> f32 {
        if self.launchers.is_empty() { 0.0 } else { self.launcher_bottom() + LAUNCHER_HEIGHT + GAP }
    }

    /// Keep the key called `code` from gameplay this frame and the next; returns whether it went down since the last
    /// frame.
    pub fn claim_key(&mut self, code: &str) -> bool {
        self.claimed.retain(|(claimed, _)| claimed != code);
        self.claimed.push((code.to_owned(), self.frame));
        self.pressed.iter().any(|pressed| pressed == code)
    }

    /// Whether a tool claimed `code`. Remembers a fresh press (`fresh`) for it.
    pub fn press_claimed(&mut self, code: &str, fresh: bool) -> bool {
        let claimed = self.claimed.iter().any(|(claimed, _)| claimed == code);
        if claimed && fresh {
            self.pressed.push(code.to_owned());
        }
        claimed
    }
}

#[cfg(test)]
#[path = "dock.test.rs"]
mod tests;
