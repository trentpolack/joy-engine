// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The preview pane: the material on a shape, or one channel laid flat and tiled, with its controls. The shape is drawn
//! by the engine's renderer under the pane (see [`MaterialPreview`]); the pane leaves that rectangle open and draws only
//! over it. The flat view is egui's own. Drag orbits, Shift-drag turns the lighting, the wheel zooms, a double click
//! resets, and a click in the channel strip lays that channel flat.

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
use joy_engine::development::{
    ViewportActions,
    ViewportGesture,
    ViewportShortcut,
    components,
    paint_checkerboard,
    viewport_input,
};
use joy_engine::egui::{
    self,
    Color32,
    FontId,
    Rect,
    Sense,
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

/// Shade behind text over the preview, so it reads over bright maps, and the flat view's own colors. The preview is
/// dark in every theme, so what is drawn over it is too.
const LABEL_SHADE: Color32 = Color32::from_rgba_premultiplied(8, 12, 17, 184);
const LABEL_TEXT: Color32 = Color32::from_rgb(0xb7, 0xc2, 0xd0);
const FLAT_BACKGROUND: Color32 = Color32::from_rgb(0x10, 0x17, 0x22);
const OUTSIDE_TILING: Color32 = Color32::from_rgba_premultiplied(15, 20, 28, 191);

/// The channel strip's gap between images and the room its names take, in points.
const CHANNEL_GAP: f32 = 6.0;
const CHANNEL_LABEL_HEIGHT: f32 = 16.0;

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

    /// Forget where the preview was: the pane isn't drawn this frame.
    pub fn hide(&mut self) {
        self.region = None;
    }

    /// Draw the scene under the pane, in the render phase.
    pub fn render(&mut self, target: &mut RenderTarget<'_>) {
        self.preview.render(target, self.region);
    }

    /// The heading's tools, right to left: reset, follow selection, 2D, and 3D. Returns whether follow selection was
    /// toggled.
    pub fn heading_tools(&mut self, ui: &mut Ui, follow_selection: bool) -> bool {
        ui.spacing_mut().item_spacing.x = layout::SPACE_XS;
        if ui.add(components::button("Reset")).on_hover_text("Reset the view (or double-click it)").clicked() {
            self.reset_view();
        }
        let follow = components::toggle_button(ui, follow_selection, "Follow selection")
            .on_hover_text("Show the selected node (otherwise the output); P pins a node")
            .clicked();
        for (mode, label, help) in [
            (PreviewMode::Flat, "2D", "The selected channel, laid flat and tiled"),
            (PreviewMode::Shaded, "3D", "The material on a shape, lit as FORM EDITOR lights its preview"),
        ] {
            if components::toggle_button(ui, self.mode == mode, label).on_hover_text(help).clicked() {
                self.mode = mode;
            }
        }
        follow
    }

    /// Shape, lighting, tiling, and displacement.
    pub fn toolbar(&mut self, ui: &mut Ui) {
        let mut settings = self.settings();
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("preview-shape").selected_text(settings.shape.title()).show_ui(ui, |ui| {
                for shape in PreviewShape::ALL {
                    ui.selectable_value(&mut settings.shape, shape, shape.title());
                }
            });
            let lighting = egui::ComboBox::from_id_salt("preview-lighting").selected_text(settings.environment.title());
            lighting.show_ui(ui, |ui| {
                for environment in PreviewEnvironment::ALL {
                    ui.selectable_value(&mut settings.environment, environment, environment.title());
                }
            });
            let tiling = egui::ComboBox::from_id_salt("preview-tiling").selected_text(format!("{}×", settings.tiling));
            tiling.width(52.0).show_ui(ui, |ui| {
                for tiling in TILINGS {
                    ui.selectable_value(&mut settings.tiling, tiling, format!("{tiling}×"));
                }
            });
            components::checkbox(ui, &mut settings.displacement, "Displace").on_hover_text(
                "Push the surface out by its height. The engine doesn't displace, so this is off by default.",
            );
        });
        if settings != self.settings() {
            self.set_settings(settings);
        }
    }

    /// The preview filling `rect`, its caption, and pointer and keyboard input.
    pub fn view(&mut self, ui: &mut Ui, rect: Rect, caption: &str) {
        let actions = viewport_input(ui, rect, ui.id().with("preview-view"));
        actions.response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, true, "Preview"));
        if actions.response.double_clicked() || actions.shortcuts.contains(&ViewportShortcut::Reset) {
            self.reset_view();
        }
        let hint = match self.mode {
            PreviewMode::Shaded => {
                self.region = Some(PreviewRegion {
                    min: Vec2::new(rect.min.x, rect.min.y),
                    size: Vec2::new(rect.width(), rect.height()),
                });
                self.steer(&actions);
                "DRAG TO ORBIT · SHIFT-DRAG LIGHTING · SCROLL TO ZOOM"
            }
            PreviewMode::Flat => {
                self.region = None;
                self.flat(ui, rect, &actions);
                "DRAG TO PAN · SCROLL TO ZOOM"
            }
        };
        let painter = ui.painter_at(rect);
        let corner = rect.left_top() + vec2(10.0, 10.0);
        preview_label(&painter, corner, egui::Align2::LEFT_TOP, &caption.to_uppercase(), LABEL_TEXT);
        let corner = rect.right_bottom() - vec2(10.0, 8.0);
        preview_label(&painter, corner, egui::Align2::RIGHT_BOTTOM, hint, LABEL_TEXT);
        if let Some(error) = self.preview.error().filter(|_| self.mode == PreviewMode::Shaded) {
            preview_label(&painter, rect.center(), egui::Align2::CENTER_CENTER, error, colors::danger());
        }
        if self.busy {
            let spinner = Rect::from_min_size(rect.right_top() + vec2(-24.0, 8.0), vec2(14.0, 14.0));
            ui.put(spinner, egui::Spinner::new().size(12.0).color(colors::accent()));
        }
    }

    /// The channel strip's height in a pane `width` points wide.
    pub fn channel_strip_height(width: f32) -> f32 {
        channel_width(width) + CHANNEL_LABEL_HEIGHT
    }

    /// One small image per channel; a click lays the channel flat.
    pub fn channel_strip(&mut self, ui: &mut Ui) {
        let width = channel_width(ui.available_width());
        let mut chosen = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = CHANNEL_GAP;
            for channel in MapChannel::ALL {
                let size = vec2(width, width + CHANNEL_LABEL_HEIGHT);
                let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                let response = response.on_hover_text(format!("Show {} in 2D", channel.title()));
                response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, channel.title()));
                let active = (self.mode == PreviewMode::Flat) && (channel == self.channel);
                let image = Rect::from_min_size(rect.min, vec2(width, width));
                let painter = ui.painter();
                painter.rect_filled(image, 0.0, colors::field());
                if let Some((_, texture)) = self.channel_images.iter().find(|(candidate, _)| *candidate == channel) {
                    painter.image(texture.id(), image, WHOLE_TEXTURE, Color32::WHITE);
                }
                let stroke = if active || response.hovered() || response.has_focus() {
                    egui::Stroke::new(layout::BORDER_FOCUS, colors::accent())
                } else {
                    egui::Stroke::new(layout::BORDER_THIN, colors::border())
                };
                painter.rect_stroke(image, 0.0, stroke, egui::StrokeKind::Inside);
                painter.text(
                    pos2(image.center().x, image.bottom() + (CHANNEL_LABEL_HEIGHT * 0.5)),
                    egui::Align2::CENTER_CENTER,
                    channel.title().to_uppercase(),
                    FontId::proportional(layout::TYPE_XS),
                    if active { colors::accent() } else { colors::muted() },
                );
                if response.clicked() {
                    chosen = Some(channel);
                }
            }
        });
        if let Some(channel) = chosen {
            self.channel = channel;
            self.mode = PreviewMode::Flat;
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

/// The edge of one channel image in a strip `width` points wide.
fn channel_width(width: f32) -> f32 {
    let count = MapChannel::ALL.len() as f32;
    ((width - (CHANNEL_GAP * (count - 1.0))) / count).clamp(24.0, 64.0)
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

/// Small text over the preview, on a shade of its own.
fn preview_label(painter: &egui::Painter, position: egui::Pos2, align: egui::Align2, text: &str, color: Color32) {
    let galley = painter.layout_no_wrap(text.to_owned(), FontId::monospace(layout::TYPE_XS), color);
    let rect = align.anchor_size(position, galley.size());
    painter.rect_filled(rect.expand2(vec2(5.0, 3.0)), 0.0, LABEL_SHADE);
    painter.galley(rect.min, galley, color);
}
