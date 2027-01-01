// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The preview pane: the material on a shape, or one channel laid flat and tiled, with its controls. The controls and
//! labels are on the page, which leaves slots for the pictures: the engine's renderer draws the shape (see
//! [`MaterialPreview`]), and egui the flat view and the channel strip's images. Drag orbits, Shift-drag turns the
//! lighting, the wheel zooms, a double click resets, and a click in the channel strip lays that channel flat.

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
    PageUi,
};
use joy_engine::development::{
    ViewportActions,
    ViewportGesture,
    ViewportShortcut,
    viewport_input,
};
use joy_engine::egui::{
    self,
    Color32,
    Rect,
    TextureHandle,
    Ui,
    pos2,
    vec2,
};
use joy_engine::math::Vec2;
use joy_engine::runtime::RenderTarget;
use joy_engine::runtime::theme::{
    colors,
    layout,
};
use serde::{
    Deserialize,
    Serialize,
};

/// The checkerboard behind translucent colors: the side of a cell, and its two grays.
const CHECKER_CELL: f32 = 8.0;
const CHECKER_LIGHT: Color32 = Color32::from_rgb(0x6f, 0x7c, 0x8f);
const CHECKER_DARK: Color32 = Color32::from_rgb(0x26, 0x37, 0x4d);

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

/// The flat view's own colors. The preview is dark in every theme.
const FLAT_BACKGROUND: Color32 = Color32::from_rgb(0x10, 0x17, 0x22);
const OUTSIDE_TILING: Color32 = Color32::from_rgba_premultiplied(15, 20, 28, 191);

/// The page's slot for the preview.
pub const PREVIEW_SLOT: &str = "preview-slot";

/// What starts the names of the channel strip's buttons, before the channel's title.
const CHANNEL_PREFIX: &str = "channel";

/// A whole texture, in texture coordinates.
const WHOLE_TEXTURE: Rect = Rect {
    min: pos2(0.0, 0.0),
    max: pos2(1.0, 1.0),
};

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
    center: egui::Vec2,
    tiles_per_height: f32,
}

const HOME_FLAT_VIEW: FlatView = FlatView {
    center: vec2(0.5, 0.5),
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
    texture: TextureHandle,
}

/// The preview and its controls.
pub struct PreviewPanel {
    preview: MaterialPreview,
    mode: PreviewMode,
    flat_view: FlatView,
    /// The channel the flat view shows.
    channel: MapChannel,
    channel_images: Vec<(MapChannel, TextureHandle)>,
    maps: Option<BakedMapPixels>,
    height_display: Option<MipChain>,
    field_display: Option<MipChain>,
    /// Bumped for every result shown, so the flat image knows to change.
    generation: u64,
    flat: Option<FlatImage>,
    /// Where the last UI pass left room for the 3D preview.
    region: Option<PreviewRegion>,
    /// Where the page has the preview, the channel strip, and each channel's image; nothing while the pane is hidden.
    stage: Option<Rect>,
    strip: Option<Rect>,
    thumbnails: Vec<(MapChannel, Rect)>,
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
            region: None,
            stage: None,
            strip: None,
            thumbnails: Vec::new(),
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
    pub fn show(&mut self, context: &egui::Context, result: PreviewResult) {
        self.preview.set_material(result.maps.as_ref());
        self.maps = result.maps;
        self.height_display = result.height_display;
        self.field_display = result.field_display;
        self.channel_images = result
            .channels
            .into_iter()
            .map(|(channel, size, pixels)| {
                let name = format!("material-lab channel {}", channel.title());
                (channel, load_image(context, name, size, &pixels))
            })
            .collect();
        self.generation += 1;
        self.busy = false;
    }

    /// Forget where the preview was, before a page is built that may leave the pane out.
    pub fn hide(&mut self) {
        self.stage = None;
        self.strip = None;
        self.thumbnails.clear();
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

    /// The preview's slot, with what it shows (`caption`) and how to move it written over it.
    pub fn build_stage(&mut self, ui: &mut PageUi<'_>, caption: &str) {
        ui.class("material-stage").id("preview-stage").element("div", |ui| {
            self.stage = page::slot(ui, PREVIEW_SLOT);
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
    pub fn build_channels(&mut self, ui: &mut PageUi<'_>) {
        let (strip, ()) = ui.class("bar material-channels").id("preview-channels").element("div", |ui| {
            for channel in MapChannel::ALL {
                let title = channel.title();
                let active = (self.mode == PreviewMode::Flat) && (channel == self.channel);
                let classes = if active { "material-channel selected" } else { "material-channel" };
                let name = format!("{CHANNEL_PREFIX}:{title}");
                let (button, image) = page::element(ui, "button", classes, &name, |ui| {
                    let (image, ()) = ui.class("material-channel-image").id("image").element("i", |_| {});
                    ui.text(title);
                    page::drawn_rect(ui, image.node())
                });
                ui.tooltip(&button, &format!("Show {title} in 2D"));
                self.thumbnails.extend(image.map(|rect| (channel, rect)));
                if button.clicked() {
                    self.channel = channel;
                    self.mode = PreviewMode::Flat;
                }
            }
        });
        self.strip = page::drawn_rect(ui, strip.node());
    }

    /// Draw what the page left room for, and read pointer and keyboard input over the preview.
    pub fn draw(&mut self, ui: &mut Ui) {
        self.region = None;
        if let Some(strip) = self.strip {
            self.draw_channels(ui, strip);
        }
        let Some(rect) = self.stage.filter(Rect::is_positive) else { return };
        let actions = viewport_input(ui, rect, ui.id().with("preview-view"));
        actions.response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, true, "Preview"));
        if actions.response.double_clicked() || actions.shortcuts.contains(&ViewportShortcut::Reset) {
            self.reset_view();
        }
        match self.mode {
            PreviewMode::Shaded => {
                self.region = Some(PreviewRegion {
                    min: Vec2::new(rect.min.x, rect.min.y),
                    size: Vec2::new(rect.width(), rect.height()),
                });
                self.steer(&actions);
            }
            PreviewMode::Flat => self.flat(ui, rect, &actions),
        }
    }

    /// The channel strip's images, under the page's buttons.
    fn draw_channels(&self, ui: &Ui, strip: Rect) {
        ui.painter().rect_filled(strip, 0.0, colors::panel());
        for (channel, rect) in &self.thumbnails {
            ui.painter().rect_filled(*rect, 0.0, colors::field());
            if let Some((_, texture)) = self.channel_images.iter().find(|(candidate, _)| candidate == channel) {
                ui.painter().image(texture.id(), *rect, WHOLE_TEXTURE, Color32::WHITE);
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

    /// The flat view: the channel tiled, with pan and zoom; what is past the tiling is dimmed, and tile edges are
    /// outlined when there is more than one.
    fn flat(&mut self, ui: &Ui, rect: Rect, actions: &ViewportActions) {
        let view = &mut self.flat_view;
        if let Some((_, delta)) = actions.drag {
            view.center -= delta * (view.tiles_per_height / rect.height().max(1.0));
        }
        if actions.zoom != 0.0 {
            let tiles = view.tiles_per_height * zoom_factor(actions.zoom);
            view.tiles_per_height = tiles.clamp(*FLAT_ZOOM.start(), *FLAT_ZOOM.end());
        }
        let view = *view;

        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, FLAT_BACKGROUND);
        // One tile covers this many points.
        let scale = rect.height().max(1.0) / view.tiles_per_height;
        let to_screen = |uv: egui::Vec2| rect.center() + ((uv - view.center) * scale);
        let half = rect.size() / (scale * 2.0);
        let visible = Rect::from_min_max((view.center - half).to_pos2(), (view.center + half).to_pos2());
        let columns = (visible.min.x.floor() as i32)..(visible.max.x.ceil() as i32);
        let rows = (visible.min.y.floor() as i32)..(visible.max.y.ceil() as i32);

        let pixels_per_tile = (scale * ui.ctx().pixels_per_point()).max(1.0) as u32;
        if let Some(image) = self.flat_image(ui.ctx(), pixels_per_tile) {
            if image.look == FlatLook::ColorOverChecker {
                paint_checkerboard(ui, rect);
            }
            for row in rows.clone() {
                for column in columns.clone() {
                    let corner = vec2(column as f32, row as f32);
                    let tile = Rect::from_min_max(to_screen(corner), to_screen(corner + vec2(1.0, 1.0)));
                    painter.image(image.texture.id(), tile, WHOLE_TEXTURE, Color32::WHITE);
                }
            }
        }

        let tiles = self.settings().tiling;
        let inside = Rect::from_min_max(to_screen(vec2(0.0, 0.0)), to_screen(vec2(tiles, tiles)));
        for outside in [
            Rect::from_min_max(rect.min, pos2(rect.max.x, inside.min.y)),
            Rect::from_min_max(pos2(rect.min.x, inside.max.y), rect.max),
            Rect::from_min_max(pos2(rect.min.x, inside.min.y), pos2(inside.min.x, inside.max.y)),
            Rect::from_min_max(pos2(inside.max.x, inside.min.y), pos2(rect.max.x, inside.max.y)),
        ] {
            let outside = outside.intersect(rect);
            if outside.is_positive() {
                painter.rect_filled(outside, 0.0, OUTSIDE_TILING);
            }
        }
        if tiles > 1.0 {
            let stroke = egui::Stroke::new(layout::BORDER_THIN, colors::accent().gamma_multiply(0.6));
            for column in columns.start..=columns.end {
                painter.vline(to_screen(vec2(column as f32, 0.0)).x, rect.y_range(), stroke);
            }
            for row in rows.start..=rows.end {
                painter.hline(rect.x_range(), to_screen(vec2(0.0, row as f32)).y, stroke);
            }
        }
    }

    /// The flat view's texture: the mip level that is no bigger than a tile on screen (egui samples without mips), shown
    /// the channel's way.
    fn flat_image(&mut self, context: &egui::Context, pixels_per_tile: u32) -> Option<&FlatImage> {
        let (chain, look) = self.flat_source()?;
        let (size, pixels) = chain.level_at_most(pixels_per_tile);
        let key = (self.generation, self.channel, size);
        if self.flat.as_ref().is_none_or(|flat| flat.key != key) {
            let texels = pixels.as_chunks::<4>().0.iter();
            let rgba: Vec<u8> = texels.flat_map(|texel| shown_texel(*texel, look)).collect();
            self.flat = Some(FlatImage {
                key,
                look,
                texture: load_image(context, "material-lab flat preview".to_owned(), size, &rgba),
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

/// A square RGBA8 image as a smoothly sampled texture.
fn load_image(context: &egui::Context, name: String, size: u32, pixels: &[u8]) -> TextureHandle {
    let image = egui::ColorImage::from_rgba_unmultiplied([size as usize, size as usize], pixels);
    context.load_texture(name, image, egui::TextureOptions::LINEAR)
}

/// The checkerboard behind translucent colors.
fn paint_checkerboard(ui: &Ui, rect: Rect) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, CHECKER_DARK);
    let columns = (rect.width() / CHECKER_CELL).ceil() as usize;
    let rows = (rect.height() / CHECKER_CELL).ceil() as usize;
    for row in 0..rows {
        for column in 0..columns {
            if (row + column) % 2 == 0 {
                let min = pos2(rect.left() + (column as f32 * CHECKER_CELL), rect.top() + (row as f32 * CHECKER_CELL));
                painter.rect_filled(Rect::from_min_size(min, vec2(CHECKER_CELL, CHECKER_CELL)), 0.0, CHECKER_LIGHT);
            }
        }
    }
}
