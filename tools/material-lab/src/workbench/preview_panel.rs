// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The preview pane: the material on a shape, or one channel laid flat and tiled, with its controls. The engine's renderer
//! draws the shape behind the page (see [`MaterialPreview`]); the flat view and the channel strip are the page's own
//! pictures. Drag orbits, Shift-drag turns the lighting, the wheel zooms, a double click resets, and a click in the
//! channel strip lays that channel flat.

use crate::preview::environments::PreviewEnvironment;
use crate::preview::material::{
    BakedMapPixels,
    MipChain,
};
use crate::preview::scene::{
    MaterialPreview,
    PreviewRegion,
    PreviewSettings,
};
use crate::preview::shapes::PreviewShape;
use crate::workbench::evaluation::{
    MapChannel,
    PreviewResult,
};
use crate::workbench::title_menu;
use joy_engine::development::page::{
    self,
    Action,
    PageFields,
    PagePicture,
    PageUi,
};
use joy_engine::development::{
    ViewportActions,
    ViewportGesture,
    ViewportInput,
    ViewportShortcut,
};
use joy_engine::math::Vec2;
use joy_engine::runtime::RenderTarget;
use serde::{
    Deserialize,
    Serialize,
};

/// Tiles across one UV unit the toolbar offers.
const TILINGS: [f32; 4] = [1.0, 2.0, 3.0, 4.0];

/// How much wheel movement (in page pixels) zooms.
const ZOOM_PER_PIXEL: f32 = 0.0015;

/// Largest wheel movement one frame takes.
const ZOOM_LIMIT: f32 = 200.0;

/// Arrow keys orbit by this much pointer movement, in logical pixels.
const ARROW_ORBIT: f32 = 12.0;

/// How many tiles the flat view can fit in its height.
const FLAT_ZOOM: std::ops::RangeInclusive<f32> = 0.05..=8.0;

/// What the preview shows through.
pub const PREVIEW_VIEWPORT: &str = "preview-viewport";

/// What starts the names of the channel strip's buttons, before the channel's title.
const CHANNEL_PREFIX: &str = "channel";

/// 3D on a shape, or one channel laid flat.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PreviewMode {
    #[default]
    Shaded,
    Flat,
}

/// What the preview remembers between sessions.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredPreview {
    pub shape: String,
    pub environment: String,
    pub tiling: f32,
    pub displacement: bool,
}

/// Where the flat view looks: the texture coordinate at its center, and how many tiles fit its height.
#[derive(Clone, Copy, Debug, PartialEq)]
struct FlatView {
    center: Vec2,
    tiles_per_height: f32,
}

const HOME_FLAT_VIEW: FlatView = FlatView {
    center: Vec2::new(0.5, 0.5),
    tiles_per_height: 1.15,
};

/// How a map's texels read as an image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FlatLook {
    Color,
    Red,
    Green,
    Blue,
    Alpha,
    /// Color with its transparency over a checkerboard.
    ColorOverChecker,
}

/// The flat view's image: its map's mip level, shown one way.
struct FlatImage {
    key: (u64, MapChannel, u32),
    look: FlatLook,
    picture: PagePicture,
}

/// The preview and its controls.
pub struct PreviewPanel {
    preview: MaterialPreview,
    mode: PreviewMode,
    flat_view: FlatView,
    /// The channel the flat view shows.
    channel: MapChannel,
    channel_images: Vec<(MapChannel, PagePicture)>,
    maps: Option<BakedMapPixels>,
    height_display: Option<MipChain>,
    field_display: Option<MipChain>,
    /// Bumped for every result shown, so the flat image knows to change.
    generation: u64,
    flat: Option<FlatImage>,
    viewport: ViewportInput,
    /// Where the page has the 3D preview; nothing while the pane is hidden or the view is flat.
    region: Option<PreviewRegion>,
    /// Whether a bake for the preview is on its way.
    pub busy: bool,
}

impl Default for PreviewPanel {
    fn default() -> Self {
        PreviewPanel {
            preview: MaterialPreview::default(),
            mode: PreviewMode::Shaded,
            flat_view: HOME_FLAT_VIEW,
            channel: MapChannel::BaseColor,
            channel_images: Vec::new(),
            maps: None,
            height_display: None,
            field_display: None,
            generation: 0,
            flat: None,
            viewport: ViewportInput::default(),
            region: None,
            busy: false,
        }
    }
}

impl PreviewPanel {
    pub fn mode(&self) -> PreviewMode {
        self.mode
    }

    pub fn channel(&self) -> MapChannel {
        self.channel
    }

    /// Why the 3D preview can't draw, if it can't.
    pub fn error(&self) -> Option<&str> {
        self.preview.error()
    }

    pub fn settings(&self) -> PreviewSettings {
        self.preview.settings()
    }

    pub fn set_settings(&mut self, settings: PreviewSettings) {
        self.preview.set_settings(settings);
    }

    /// What to remember between sessions.
    pub fn stored(&self) -> StoredPreview {
        let settings = self.settings();
        StoredPreview {
            shape: settings.shape.id().to_owned(),
            environment: settings.environment.id().to_owned(),
            tiling: settings.tiling,
            displacement: settings.displacement,
        }
    }

    /// Take back what [`stored`](Self::stored) remembered, skipping what this version doesn't know.
    pub fn restore(&mut self, stored: &StoredPreview) {
        let mut settings = self.settings();
        settings.shape = PreviewShape::from_id(&stored.shape).unwrap_or(settings.shape);
        settings.environment = PreviewEnvironment::from_id(&stored.environment).unwrap_or(settings.environment);
        if TILINGS.contains(&stored.tiling) {
            settings.tiling = stored.tiling;
        }
        settings.displacement = stored.displacement;
        self.set_settings(settings);
    }

    /// Show a new bake (or field) and its channel images.
    pub fn show(&mut self, result: PreviewResult) {
        self.preview.set_material(result.maps.as_ref());
        self.maps = result.maps;
        self.height_display = result.height_display;
        self.field_display = result.field_display;
        let images = result.channels.into_iter();
        self.channel_images = images
            .filter_map(|(channel, size, pixels)| Some((channel, PagePicture::from_rgba([size; 2], pixels)?)))
            .collect();
        self.generation += 1;
        self.busy = false;
    }

    /// Forget where the preview was, before a page is built that may leave the pane out.
    pub fn hide(&mut self) {
        self.region = None;
    }

    /// Draw the scene under the pane, in the render phase.
    pub fn render(&mut self, target: &mut RenderTarget<'_>) {
        self.preview.render(target, self.region);
    }

    /// The heading's tools: 3D, 2D, follow selection, and reset. Returns whether follow selection was toggled.
    pub fn build_tools(&mut self, ui: &mut PageUi<'_>, follow_selection: bool) -> bool {
        for (mode, name, label, help) in [
            (PreviewMode::Shaded, "preview-3d", "3D", "The material on a shape, lit as FORM EDITOR lights its preview"),
            (PreviewMode::Flat, "preview-2d", "2D", "The selected channel, laid flat and tiled"),
        ] {
            ui.class("material-mode");
            if Action::new(name, label).pressed(self.mode == mode).tip(help).clicked(ui) {
                self.mode = mode;
            }
        }
        let follow = Action::new("follow-selection", "Follow selection")
            .pressed(follow_selection)
            .tip("Show the selected node (otherwise the output); P pins a node")
            .clicked(ui);
        if Action::new("preview-reset", "Reset").tip("Reset the view (or double-click it)").clicked(ui) {
            self.reset_view();
        }
        follow
    }

    /// Shape, lighting, tiling, and displacement.
    pub fn build_toolbar(&mut self, ui: &mut PageUi<'_>) {
        let mut settings = self.settings();
        ui.class("bar material-toolbar").id("preview-toolbar").element("div", |ui| {
            title_menu(ui, "preview-shape", &mut settings.shape, &PreviewShape::ALL, |shape| shape.title().to_owned());
            title_menu(ui, "preview-lighting", &mut settings.environment, &PreviewEnvironment::ALL, |environment| {
                environment.title().to_owned()
            });
            title_menu(ui, "preview-tiling", &mut settings.tiling, &TILINGS, |tiling| format!("{tiling}×"));
            let displace = ui.class("material-displace").id("displace").element("div", |ui| {
                page::checkbox(ui, "preview-displace", "Displace", &mut settings.displacement);
            });
            ui.tooltip(
                &displace.0,
                "Push the surface out by its height. The engine doesn't displace, so this is off by default.",
            );
        });
        if settings != self.settings() {
            self.set_settings(settings);
        }
    }

    /// The preview, with what it shows (`caption`) and how to move it written over it.
    pub fn build_stage(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields, caption: &str) {
        ui.class("material-stage").id("preview-stage").element("div", |ui| {
            let actions = self.viewport.build(ui, fields, PREVIEW_VIEWPORT);
            self.take_actions(ui, fields, &actions);
            page::label(ui, "material-note material-note--caption", "preview-caption", caption);
            let hint = match self.mode {
                PreviewMode::Shaded => "Drag to orbit · Shift-drag lighting · Scroll to zoom",
                PreviewMode::Flat => "Drag to pan · Scroll to zoom",
            };
            page::label(ui, "material-note material-note--hint", "preview-hint", hint);
            if let Some(error) = self.preview.error().filter(|_| self.mode == PreviewMode::Shaded) {
                page::label(ui, "material-note material-note--error", "preview-error", error);
            }
            if self.busy {
                page::element(ui, "i", "joy-busy material-stage-busy", "preview-busy", |_| {});
            }
        });
    }

    /// A button per channel under its small image; a click lays the channel flat.
    pub fn build_channels(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields) {
        ui.class("bar material-channels").id("preview-channels").element("div", |ui| {
            for channel in MapChannel::ALL {
                let title = channel.title();
                let active = (self.mode == PreviewMode::Flat) && (channel == self.channel);
                let classes = if active { "material-channel selected" } else { "material-channel" };
                let name = format!("{CHANNEL_PREFIX}:{title}");
                let image = self.channel_images.iter().find(|(candidate, _)| *candidate == channel);
                let address = image.and_then(|(_, picture)| fields.picture(ui, picture));
                let image = address.map(|address| format!("background-image: url(\"{address}\")"));
                let (button, ()) = page::element(ui, "button", classes, &name, |ui| {
                    ui.style(&image.unwrap_or_default());
                    ui.class("material-channel-image").id("image").element("i", |_| {});
                    ui.text(title);
                });
                ui.tooltip(&button, &format!("Show {title} in 2D"));
                if button.clicked() {
                    self.channel = channel;
                    self.mode = PreviewMode::Flat;
                }
            }
        });
    }

    /// Move the view as the author's gestures ask, and show it: the renderer's through the viewport, or the flat one in
    /// it.
    fn take_actions(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields, actions: &ViewportActions) {
        if actions.double_clicked || actions.shortcuts.contains(&ViewportShortcut::Reset) {
            self.reset_view();
        }
        let Some(rect) = actions.rect else { return };
        let size = Vec2::new(rect.width(), rect.height());
        match self.mode {
            PreviewMode::Shaded => {
                self.region = Some(PreviewRegion {
                    min: Vec2::new(rect.min.x, rect.min.y),
                    size,
                });
                self.steer(actions);
            }
            PreviewMode::Flat => {
                self.steer_flat(actions, size);
                self.build_flat(ui, fields, size);
            }
        }
    }

    fn reset_view(&mut self) {
        self.preview.reset_view();
        self.flat_view = HOME_FLAT_VIEW;
    }

    /// Move the 3D camera and light.
    fn steer(&mut self, actions: &ViewportActions) {
        match actions.drag {
            Some((ViewportGesture::Orbit, delta)) => self.preview.orbit(Vec2::new(delta.x, delta.y)),
            Some((ViewportGesture::Pan, delta)) => self.preview.turn_light(delta.x),
            None => {}
        }
        if actions.zoom != 0.0 {
            self.preview.zoom(1.0 / zoom_factor(actions.zoom));
        }
        for shortcut in &actions.shortcuts {
            match shortcut {
                ViewportShortcut::Left => self.preview.orbit(Vec2::new(ARROW_ORBIT, 0.0)),
                ViewportShortcut::Right => self.preview.orbit(Vec2::new(-ARROW_ORBIT, 0.0)),
                ViewportShortcut::Up => self.preview.orbit(Vec2::new(0.0, ARROW_ORBIT)),
                ViewportShortcut::Down => self.preview.orbit(Vec2::new(0.0, -ARROW_ORBIT)),
                ViewportShortcut::Frame | ViewportShortcut::Reset => {}
            }
        }
    }

    /// Pan and zoom the flat view, which is `size` logical pixels big.
    fn steer_flat(&mut self, actions: &ViewportActions, size: Vec2) {
        let view = &mut self.flat_view;
        if let Some((_, delta)) = actions.drag {
            view.center -= Vec2::new(delta.x, delta.y) * (view.tiles_per_height / size.y.max(1.0));
        }
        if actions.zoom != 0.0 {
            let tiles = view.tiles_per_height * zoom_factor(actions.zoom);
            view.tiles_per_height = tiles.clamp(*FLAT_ZOOM.start(), *FLAT_ZOOM.end());
        }
    }

    /// The flat view: the channel repeated without end; what is past the tiling is dimmed, and tile edges are outlined
    /// when there is more than one.
    fn build_flat(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields, size: Vec2) {
        let tiles = self.settings().tiling;
        let view = self.flat_view;
        // One tile covers this many logical pixels, and the first one's corner is here.
        let tile = size.y.max(1.0) / view.tiles_per_height;
        let corner = (size * 0.5) - (view.center * tile);

        let pixels_per_tile = tile * ui.document().media_resolution().value();
        let image = self.flat_image(pixels_per_tile.max(1.0) as u32).map(|image| (image.look, image.picture.clone()));
        let classes = match &image {
            Some((FlatLook::ColorOverChecker, _)) => "material-flat checkered",
            _ => "material-flat",
        };
        ui.class(classes).id("flat").element("div", |ui| {
            let place =
                format!("background-size: {tile}px {tile}px; background-position: {}px {}px", corner.x, corner.y);
            if let Some(address) = image.and_then(|(_, picture)| fields.picture(ui, &picture).map(str::to_owned)) {
                let style = format!("background-image: url(\"{address}\"); {place}");
                ui.class("material-flat-image").id("image").style(&style).element("i", |_| {});
            }
            let side = tiles * tile;
            let style = format!("left: {}px; top: {}px; width: {side}px; height: {side}px", corner.x, corner.y);
            ui.class("material-flat-tiling").id("tiling").style(&style).element("i", |_| {});
            if tiles > 1.0 {
                ui.class("material-flat-edges").id("edges").style(&place).element("i", |_| {});
            }
        });
    }

    /// The flat view's picture, shown the channel's way: the mip level that is no bigger than a tile on screen.
    fn flat_image(&mut self, pixels_per_tile: u32) -> Option<&FlatImage> {
        let (chain, look) = self.flat_source()?;
        let (size, pixels) = chain.level_at_most(pixels_per_tile);
        let key = (self.generation, self.channel, size);
        if self.flat.as_ref().is_none_or(|flat| flat.key != key) {
            let texels = pixels.as_chunks::<4>().0.iter();
            let rgba: Vec<u8> = texels.flat_map(|texel| shown_texel(*texel, look)).collect();
            self.flat = PagePicture::from_rgba([size; 2], rgba).map(|picture| FlatImage {
                key,
                look,
                picture,
            });
        }
        self.flat.as_ref()
    }

    /// The map and look the flat view shows.
    fn flat_source(&self) -> Option<(&MipChain, FlatLook)> {
        if let Some(field) = &self.field_display {
            return Some((field, FlatLook::ColorOverChecker));
        }
        let maps = self.maps.as_ref()?;
        Some(match self.channel {
            MapChannel::BaseColor => (&maps.base_color, FlatLook::ColorOverChecker),
            MapChannel::Normal => (&maps.normal, FlatLook::Color),
            MapChannel::Height => (self.height_display.as_ref()?, FlatLook::Red),
            MapChannel::Roughness => (&maps.orm, FlatLook::Green),
            MapChannel::Metallic => (&maps.orm, FlatLook::Blue),
            MapChannel::Occlusion => (&maps.orm, FlatLook::Red),
            MapChannel::Emissive => (&maps.emissive, FlatLook::Color),
            MapChannel::Opacity => (&maps.base_color, FlatLook::Alpha),
        })
    }
}

/// How much a wheel movement (positive toward the author) widens the view.
fn zoom_factor(wheel: f32) -> f32 {
    (wheel.clamp(-ZOOM_LIMIT, ZOOM_LIMIT) * ZOOM_PER_PIXEL).exp()
}

/// A texel as an opaque (or checkered) pixel of one channel.
fn shown_texel([red, green, blue, alpha]: [u8; 4], look: FlatLook) -> [u8; 4] {
    match look {
        FlatLook::Color => [red, green, blue, u8::MAX],
        FlatLook::Red => [red, red, red, u8::MAX],
        FlatLook::Green => [green, green, green, u8::MAX],
        FlatLook::Blue => [blue, blue, blue, u8::MAX],
        FlatLook::Alpha => [alpha, alpha, alpha, u8::MAX],
        FlatLook::ColorOverChecker => [red, green, blue, alpha],
    }
}
