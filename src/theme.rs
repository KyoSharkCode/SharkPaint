//! The look of the interface: «Marea Profunda», the theme SharkCut uses.
//!
//! A drawing is looked at for hours, so the base is neutral charcoal greys
//! with the faintest blue tint, and the brand shows only in accents:
//! selection, focus and details. Around the canvas it is nearly black and
//! neutral, so as not to colour how the picture is seen. The colours, sizes
//! and the shape of each control follow SharkCut's `Theme.qml` and its
//! components, so both applications look like one family.

use std::ops::RangeInclusive;
use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontFamily, FontId, Margin, Pos2, Rect, Response, Sense, Stroke, StrokeKind, TextStyle, Ui,
    Vec2, Widget,
};

use crate::icons::icon;

// Surfaces, from the deepest to the most raised.
pub const FONDO: Color32 = Color32::from_rgb(0x14, 0x16, 0x1C);
pub const PANEL: Color32 = Color32::from_rgb(0x1B, 0x1E, 0x26);
pub const PANEL_ELEVADO: Color32 = Color32::from_rgb(0x23, 0x27, 0x33);
pub const BORDE: Color32 = Color32::from_rgb(0x2C, 0x31, 0x40);
/// Around the canvas: nearly black and neutral.
pub const VISOR_FONDO: Color32 = Color32::from_rgb(0x0B, 0x0C, 0x10);

// Text: never pure white, which tires the eyes.
pub const TEXTO: Color32 = Color32::from_rgb(0xE6, 0xE8, 0xEE);
pub const TEXTO_SECUNDARIO: Color32 = Color32::from_rgb(0x9A, 0xA3, 0xB5);
pub const TEXTO_DESACTIVADO: Color32 = Color32::from_rgb(0x5F, 0x67, 0x78);

// Accents taken from the brand, with the saturation held back.
/// Focus and selection.
pub const ACENTO: Color32 = Color32::from_rgb(0x4F, 0xC3, 0xD1);
/// The pure brand glow: guides drawn over the canvas, a control being pressed.
pub const BIOLUZ: Color32 = Color32::from_rgb(0x6F, 0xE3, 0xF0);

// States.
pub const AVISO: Color32 = Color32::from_rgb(0xE0, 0xB4, 0x40);
pub const ERROR: Color32 = Color32::from_rgb(0xD0, 0x46, 0x5F);

/// What is selected: the raised panel with a wash of the accent.
pub const SELECCION: Color32 = Color32::from_rgb(0x2B, 0x47, 0x54);

/// Corner radius of panels, buttons and windows.
pub const RADIO: u8 = 6;
/// Space around and between panels.
pub const MARGEN: i8 = 8;
pub const TEXTO_NORMAL: f32 = 13.0;
pub const TEXTO_PEQUENO: f32 = 11.0;

/// Name of the font family used for emphasis: titles, the tab in view.
const NEGRITA: &str = "negrita";

/// A font in bold, at the given size.
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(NEGRITA.into()))
}

/// The files of the interface font, regular and bold, where the system
/// keeps them: the font SharkCut shows on the same machine. Nothing is
/// bundled; without them the built-in font is used.
fn system_fonts() -> [Vec<std::path::PathBuf>; 2] {
    let mut regular = Vec::new();
    let mut strong = Vec::new();
    if cfg!(windows) {
        let windows = std::env::var_os("WINDIR").or_else(|| std::env::var_os("SystemRoot")).unwrap_or_else(|| "C:\\Windows".into());
        let fonts = std::path::Path::new(&windows).join("Fonts");
        regular.push(fonts.join("segoeui.ttf"));
        strong.push(fonts.join("segoeuib.ttf"));
    } else {
        for (folder, plain, heavy) in [
            ("/usr/share/fonts/opentype/inter", "Inter-Regular.otf", "Inter-Bold.otf"),
            ("/usr/share/fonts/truetype/inter", "Inter-Regular.ttf", "Inter-Bold.ttf"),
            ("/usr/share/fonts/truetype/noto", "NotoSans-Regular.ttf", "NotoSans-Bold.ttf"),
            ("/usr/share/fonts/noto", "NotoSans-Regular.ttf", "NotoSans-Bold.ttf"),
            ("/usr/share/fonts/truetype/dejavu", "DejaVuSans.ttf", "DejaVuSans-Bold.ttf"),
            ("/System/Library/Fonts/Supplemental", "Arial.ttf", "Arial Bold.ttf"),
        ] {
            regular.push(std::path::Path::new(folder).join(plain));
            strong.push(std::path::Path::new(folder).join(heavy));
        }
    }
    [regular, strong]
}

/// The first of these files that is there and is a font that can be read.
fn first_font(paths: &[std::path::PathBuf]) -> Option<Vec<u8>> {
    paths.iter().find_map(|path| {
        let data = std::fs::read(path).ok()?;
        ab_glyph::FontRef::try_from_slice(&data).ok()?;
        Some(data)
    })
}

fn fonts() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    let [regular, strong] = system_fonts();
    let built_in = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut plain = built_in.clone();
    if let Some(data) = first_font(&regular) {
        fonts.font_data.insert("interfaz".into(), Arc::new(egui::FontData::from_owned(data)));
        plain.insert(0, "interfaz".into());
    }
    // Bold falls back on the regular font, so the family is always there.
    let mut heavy = plain.clone();
    if let Some(data) = first_font(&strong) {
        fonts.font_data.insert("interfaz-negrita".into(), Arc::new(egui::FontData::from_owned(data)));
        heavy.insert(0, "interfaz-negrita".into());
    }
    fonts.families.insert(FontFamily::Proportional, plain);
    fonts.families.insert(FontFamily::Name(NEGRITA.into()), heavy);
    fonts
}

/// Gives the whole interface the theme: fonts, sizes, spacing and colours.
pub fn apply(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(restyle);
}

fn restyle(style: &mut egui::Style) {
    style.text_styles = [
        (TextStyle::Small, FontId::proportional(TEXTO_PEQUENO)),
        (TextStyle::Body, FontId::proportional(TEXTO_NORMAL)),
        (TextStyle::Button, FontId::proportional(TEXTO_NORMAL)),
        (TextStyle::Monospace, FontId::monospace(12.0)),
        // Window titles; the name of the application is set larger by hand.
        (TextStyle::Heading, bold(14.0)),
    ]
    .into();

    let spacing = &mut style.spacing;
    spacing.item_spacing = Vec2::new(8.0, 6.0);
    spacing.button_padding = Vec2::new(10.0, 5.0);
    spacing.interact_size = Vec2::new(36.0, 26.0);
    spacing.window_margin = Margin::same(10);
    spacing.menu_margin = Margin::same(4);
    spacing.slider_rail_height = 4.0;
    spacing.scroll = egui::style::ScrollStyle {
        bar_width: 8.0,
        bar_inner_margin: 2.0,
        bar_outer_margin: 0.0,
        handle_min_length: 24.0,
        foreground_color: true,
        dormant_handle_opacity: 0.3,
        active_handle_opacity: 0.5,
        interact_handle_opacity: 0.8,
        ..egui::style::ScrollStyle::solid()
    };

    let visuals = &mut style.visuals;
    let radius = CornerRadius::same(RADIO);
    let line = |color| Stroke::new(1.0, color);
    visuals.widgets.noninteractive = egui::style::WidgetVisuals {
        bg_fill: PANEL,
        weak_bg_fill: PANEL,
        bg_stroke: line(BORDE),
        corner_radius: radius,
        fg_stroke: line(TEXTO),
        expansion: 0.0,
    };
    // A button at rest is an outline; under the pointer it lifts; pressed, it sinks.
    visuals.widgets.inactive = egui::style::WidgetVisuals {
        bg_fill: PANEL_ELEVADO,
        weak_bg_fill: Color32::TRANSPARENT,
        bg_stroke: line(BORDE),
        corner_radius: radius,
        fg_stroke: line(TEXTO),
        expansion: 0.0,
    };
    visuals.widgets.hovered = egui::style::WidgetVisuals {
        bg_fill: BORDE,
        weak_bg_fill: PANEL_ELEVADO,
        bg_stroke: line(BORDE),
        corner_radius: radius,
        fg_stroke: line(TEXTO),
        expansion: 0.0,
    };
    visuals.widgets.active = egui::style::WidgetVisuals {
        bg_fill: BORDE,
        weak_bg_fill: BORDE,
        bg_stroke: line(ACENTO),
        corner_radius: radius,
        fg_stroke: line(TEXTO),
        expansion: 0.0,
    };
    visuals.widgets.open = egui::style::WidgetVisuals {
        bg_fill: PANEL_ELEVADO,
        weak_bg_fill: PANEL_ELEVADO,
        bg_stroke: line(ACENTO),
        corner_radius: radius,
        fg_stroke: line(TEXTO),
        expansion: 0.0,
    };
    visuals.selection.bg_fill = SELECCION;
    visuals.selection.stroke = line(ACENTO);
    visuals.weak_text_color = Some(TEXTO_SECUNDARIO);
    visuals.hyperlink_color = ACENTO;
    visuals.warn_fg_color = AVISO;
    visuals.error_fg_color = ERROR;
    visuals.faint_bg_color = PANEL_ELEVADO;
    visuals.extreme_bg_color = FONDO;
    visuals.text_edit_bg_color = Some(FONDO);
    visuals.code_bg_color = FONDO;
    // Menus, lists that drop down and hints stand on the raised surface;
    // windows are given the panel surface where they are made.
    visuals.window_fill = PANEL_ELEVADO;
    visuals.window_stroke = line(BORDE);
    visuals.window_corner_radius = radius;
    visuals.menu_corner_radius = CornerRadius::same(4);
    visuals.panel_fill = FONDO;
    visuals.window_shadow = egui::Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(110) };
    visuals.popup_shadow = egui::Shadow { offset: [0, 3], blur: 10, spread: 0, color: Color32::from_black_alpha(90) };
    visuals.slider_trailing_fill = true;
    visuals.collapsing_header_frame = false;
    visuals.disabled_alpha = 0.4;
}

/// A window with the panel surface and outline.
pub fn window<'a>(title: impl Into<egui::WidgetText>) -> egui::Window<'a> {
    egui::Window::new(title).frame(
        egui::Frame::new()
            .fill(PANEL)
            .stroke(Stroke::new(1.0, BORDE))
            .corner_radius(RADIO)
            .inner_margin(Margin::same(10))
            .shadow(egui::Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(110) }),
    )
}

/// The frame of a panel: a card that stands out from the background.
pub fn card() -> egui::Frame {
    egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0, BORDE)).corner_radius(RADIO).inner_margin(Margin::same(MARGEN))
}

/// The frame of the strips along the edges of the window, which only hold cards.
pub fn gutter(margin: Margin) -> egui::Frame {
    egui::Frame::new().fill(FONDO).inner_margin(margin)
}

/// The title of a panel.
pub fn title(ui: &mut Ui, text: &str) -> Response {
    ui.label(egui::RichText::new(text).font(bold(TEXTO_NORMAL)).color(TEXTO))
}

/// A quiet label above a control or a group of them: small capitals.
pub fn caption(ui: &mut Ui, text: &str) -> Response {
    let text = egui::RichText::new(text.to_uppercase()).size(TEXTO_PEQUENO).color(TEXTO_SECUNDARIO).extra_letter_spacing(1.0);
    ui.label(text)
}

/// A tab above a panel: the one in view is set in bold over an accent line.
pub fn tab(ui: &mut Ui, text: &str, active: bool) -> Response {
    let font = if active { bold(TEXTO_NORMAL) } else { FontId::proportional(TEXTO_NORMAL) };
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, TEXTO);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(galley.size().x + 12.0, 26.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let color = if active || response.hovered() { TEXTO } else { TEXTO_SECUNDARIO };
        let at = Pos2::new(rect.center().x - galley.size().x * 0.5, rect.center().y - galley.size().y * 0.5 - 1.0);
        ui.painter().galley_with_override_text_color(at, galley, color);
        if active {
            let line = Rect::from_min_max(Pos2::new(rect.left() + 2.0, rect.bottom() - 2.0), Pos2::new(rect.right() - 2.0, rect.bottom()));
            ui.painter().rect_filled(line, 1.0, ACENTO);
        }
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The arrow that folds a panel away or brings it back; a click flips `open`.
pub fn fold_arrow(ui: &mut Ui, open: &mut bool, what: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
    if response.clicked() {
        *open = !*open;
    }
    if ui.is_rect_visible(rect) {
        if response.hovered() {
            ui.painter().rect_filled(rect, 4, PANEL_ELEVADO);
        }
        let color = if response.hovered() { TEXTO } else { TEXTO_SECUNDARIO };
        let (c, r) = (rect.center(), 4.0);
        // Pointing down while open, to the right while folded.
        let points = if *open {
            vec![c + Vec2::new(-r, -r * 0.5), c + Vec2::new(r, -r * 0.5), c + Vec2::new(0.0, r * 0.7)]
        } else {
            vec![c + Vec2::new(-r * 0.5, -r), c + Vec2::new(-r * 0.5, r), c + Vec2::new(r * 0.7, 0.0)]
        };
        ui.painter().add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
    }
    let tip = if *open { format!("Plegar {what}") } else { format!("Mostrar {what}") };
    response.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A button with an icon. `active`: the tool in hand or a mode switched on,
/// shown with the accent on its outline and its icon.
pub fn icon_button(ui: &mut Ui, name: &str, size: Vec2, active: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let enabled = ui.is_enabled();
        let fill = if !enabled {
            Color32::TRANSPARENT
        } else if response.is_pointer_button_down_on() {
            BORDE
        } else if active || response.hovered() {
            PANEL_ELEVADO
        } else {
            Color32::TRANSPARENT
        };
        let outline = if active { ACENTO } else { BORDE };
        ui.painter().rect(rect, RADIO, fill, Stroke::new(1.0, outline), StrokeKind::Inside);
        let ink = if active { ACENTO } else { TEXTO };
        let side = (size.min_elem() - 12.0).clamp(14.0, 18.0);
        icon(name, side, ink).paint_at(ui, Rect::from_center_size(rect.center(), Vec2::splat(side)));
    }
    response
}

/// A number that is dragged or typed: a sunken field with the value in the accent.
pub fn number(ui: &mut Ui, value: egui::DragValue<'_>) -> Response {
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        for state in [&mut widgets.inactive, &mut widgets.hovered, &mut widgets.active] {
            state.weak_bg_fill = FONDO;
            state.fg_stroke.color = ACENTO;
            state.corner_radius = CornerRadius::same(4);
        }
        widgets.inactive.bg_stroke = Stroke::NONE;
        ui.add(value)
    })
    .inner
}

/// The main action of a dialog: outlined and lettered in the accent.
pub fn accent_button<'a>(text: &str) -> egui::Button<'a> {
    egui::Button::new(egui::RichText::new(text).color(ACENTO)).fill(PANEL_ELEVADO).stroke(Stroke::new(1.0, ACENTO))
}

/// A box to tick, with its label: filled with the accent when it is on.
pub fn checkbox(ui: &mut Ui, checked: &mut bool, text: &str) -> Response {
    const BOX: f32 = 16.0;
    let galley = ui.painter().layout_no_wrap(text.to_owned(), FontId::proportional(TEXTO_NORMAL), TEXTO);
    let size = Vec2::new(BOX + 8.0 + galley.size().x, galley.size().y.max(20.0));
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    if response.clicked() {
        *checked = !*checked;
        response.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let square = Rect::from_min_size(Pos2::new(rect.left(), rect.center().y - BOX * 0.5), Vec2::splat(BOX));
        let (fill, outline) = match (*checked, response.hovered()) {
            (true, _) => (ACENTO, ACENTO),
            (false, true) => (FONDO, TEXTO_SECUNDARIO),
            (false, false) => (FONDO, TEXTO_DESACTIVADO),
        };
        ui.painter().rect(square, 4, fill, Stroke::new(1.0, outline), StrokeKind::Inside);
        if *checked {
            let at = |x: f32, y: f32| square.min + Vec2::new(x, y);
            ui.painter().line(vec![at(4.0, 8.5), at(7.0, 11.5), at(12.0, 5.0)], Stroke::new(2.0, FONDO));
        }
        let at = Pos2::new(square.right() + 8.0, rect.center().y - galley.size().y * 0.5);
        ui.painter().galley(at, galley, TEXTO);
    }
    response
}

type Formatter<'a> = Box<dyn 'a + Fn(f64, RangeInclusive<usize>) -> String>;
type Parser<'a> = Box<dyn 'a + Fn(&str) -> Option<f64>>;

/// A slider with its value beside it: a thin rail filled with the accent up
/// to a round handle. The value can be dragged or typed too.
pub struct Deslizador<'a> {
    get_set: Box<dyn 'a + FnMut(Option<f64>) -> f64>,
    range: RangeInclusive<f64>,
    logarithmic: bool,
    decimals: Option<usize>,
    suffix: String,
    formatter: Option<Formatter<'a>>,
    parser: Option<Parser<'a>>,
}

impl<'a> Deslizador<'a> {
    pub fn new<Num: egui::emath::Numeric>(value: &'a mut Num, range: RangeInclusive<Num>) -> Self {
        Deslizador {
            get_set: Box::new(move |set: Option<f64>| {
                if let Some(set) = set {
                    *value = Num::from_f64(set);
                }
                value.to_f64()
            }),
            range: range.start().to_f64()..=range.end().to_f64(),
            logarithmic: false,
            decimals: None,
            suffix: String::new(),
            formatter: None,
            parser: None,
        }
    }

    /// Spreads the low end of the range out: for sizes, where the difference
    /// between 2 and 4 matters as much as between 200 and 400.
    pub fn logarithmic(mut self, logarithmic: bool) -> Self {
        self.logarithmic = logarithmic;
        self
    }

    pub fn fixed_decimals(mut self, decimals: usize) -> Self {
        self.decimals = Some(decimals);
        self
    }

    pub fn suffix(mut self, suffix: impl ToString) -> Self {
        self.suffix = suffix.to_string();
        self
    }

    pub fn custom_formatter(mut self, formatter: impl 'a + Fn(f64, RangeInclusive<usize>) -> String) -> Self {
        self.formatter = Some(Box::new(formatter));
        self
    }

    pub fn custom_parser(mut self, parser: impl 'a + Fn(&str) -> Option<f64>) -> Self {
        self.parser = Some(Box::new(parser));
        self
    }

    /// Whether the rail runs on a logarithmic scale: only a range above zero can.
    fn curved(&self) -> bool {
        self.logarithmic && *self.range.start() > 0.0 && self.range.end() > self.range.start()
    }

    /// Where along the rail (0..=1) a value sits.
    fn place(&self, value: f64) -> f64 {
        let (low, high) = (*self.range.start(), *self.range.end());
        if high <= low {
            return 0.0;
        }
        let value = value.clamp(low, high);
        if self.curved() { (value / low).ln() / (high / low).ln() } else { (value - low) / (high - low) }
    }

    /// The value at a place along the rail (0..=1).
    fn value_at(&self, place: f64) -> f64 {
        let (low, high) = (*self.range.start(), *self.range.end());
        let place = place.clamp(0.0, 1.0);
        if self.curved() { low * (high / low).powf(place) } else { low + (high - low) * place }
    }
}

impl Widget for Deslizador<'_> {
    fn ui(mut self, ui: &mut Ui) -> Response {
        const HANDLE: f32 = 7.0;
        ui.horizontal(|ui| {
            let width = ui.spacing().slider_width.max(40.0);
            let (rect, mut response) = ui.allocate_exact_size(Vec2::new(width, 20.0), Sense::click_and_drag());
            let (left, right) = (rect.left() + HANDLE, rect.right() - HANDLE);
            let mut value = (self.get_set)(None);
            if let Some(pointer) = response.interact_pointer_pos().filter(|_| response.is_pointer_button_down_on()) {
                let wanted = self.value_at(((pointer.x - left) / (right - left)) as f64);
                // To the step the value is shown at, so the number does not flicker.
                let wanted = match self.decimals {
                    Some(decimals) => {
                        let unit = 10f64.powi(decimals as i32);
                        (wanted * unit).round() / unit
                    }
                    None => wanted,
                };
                if wanted != value {
                    value = (self.get_set)(Some(wanted));
                    response.mark_changed();
                }
            }
            if ui.is_rect_visible(rect) {
                let x = left + (right - left) * self.place(value) as f32;
                let rail = Rect::from_min_max(Pos2::new(rect.left(), rect.center().y - 2.0), Pos2::new(rect.right(), rect.center().y + 2.0));
                ui.painter().rect_filled(rail, 2.0, PANEL_ELEVADO);
                ui.painter().rect_filled(Rect::from_min_max(rail.min, Pos2::new(x, rail.max.y)), 2.0, ACENTO);
                let handle = if response.is_pointer_button_down_on() { BIOLUZ } else { TEXTO };
                ui.painter().circle(Pos2::new(x, rect.center().y), HANDLE, handle, Stroke::new(1.0, FONDO));
            }

            // The value beside the rail, to drag finely or to type.
            let (low, high) = (*self.range.start(), *self.range.end());
            let speed = if self.curved() { (value.abs() * 0.01).max(0.01) } else { (high - low) / 300.0 };
            let before = value;
            let mut field = egui::DragValue::new(&mut value).range(low..=high).speed(speed).suffix(self.suffix.clone());
            if let Some(decimals) = self.decimals {
                field = field.fixed_decimals(decimals);
            }
            if let Some(formatter) = self.formatter.take() {
                field = field.custom_formatter(formatter);
            }
            if let Some(parser) = self.parser.take() {
                field = field.custom_parser(parser);
            }
            let field = number(ui, field);
            if value != before {
                (self.get_set)(Some(value));
                response.mark_changed();
            }
            response.union(field)
        })
        .inner
    }
}
