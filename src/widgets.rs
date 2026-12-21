//! The pieces the screens are made of, with the look of SharkCut's own
//! (`Boton.qml`, `BotonIcono.qml`, `Pestana.qml`, `Deslizador.qml`,
//! `CampoNumero.qml`).
//!
//! `button`, `text_button`, `more_button`, `tab` and `switch` are the ones of
//! SharkTools, so every Shark app in Rust draws them alike. The rest are what
//! a drawing application needs besides: panels, icon buttons, sliders and
//! number fields.

use std::ops::RangeInclusive;

use eframe::egui::{
    self, pos2, vec2, Align, Color32, CornerRadius, CursorIcon, Layout, Margin, Pos2, Rect, Response, Sense, Stroke, StrokeKind,
    Ui, Vec2, Widget,
};

use sharkpaint::trfmt;
use crate::icons::icon;
use crate::theme;

// --- Shared with the other Shark apps ------------------------------------------

#[derive(Clone, Copy, PartialEq)]
pub enum ButtonKind {
    /// The main action: raised, with the accent on border and text.
    Primary,
    /// Any other action: transparent with a quiet border.
    Plain,
}

/// A button with the style of the theme.
pub fn button(ui: &mut Ui, text: &str, kind: ButtonKind, enabled: bool) -> Response {
    let accent = match kind {
        ButtonKind::Primary => Some(theme::ACENTO),
        ButtonKind::Plain => None,
    };
    let color = accent.unwrap_or(theme::TEXTO);
    let font = if accent.is_some() { theme::bold(theme::TAM_TEXTO) } else { theme::body(theme::TAM_TEXTO) };
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, color);
    let size = vec2((galley.size().x + 28.0).max(72.0), 30.0);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    if ui.is_rect_visible(rect) {
        let fade = if enabled { 1.0 } else { 0.4 };
        let fill = if enabled && response.is_pointer_button_down_on() {
            theme::BORDE
        } else if (enabled && response.hovered()) || accent.is_some() {
            theme::PANEL_ELEVADO
        } else {
            Color32::TRANSPARENT
        };
        let border = accent.unwrap_or(theme::BORDE).gamma_multiply(fade);
        ui.painter().rect(rect, theme::RADIO, fill.gamma_multiply(fade), Stroke::new(1.0, border), StrokeKind::Inside);
        let origin = rect.center() - galley.size() / 2.0;
        ui.painter().galley_with_override_text_color(origin, galley, color.gamma_multiply(fade));
    }
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// A quiet action written as text, underlined under the pointer.
pub fn text_button(ui: &mut Ui, text: &str, color: Color32) -> Response {
    let galley = ui.painter().layout_no_wrap(text.to_string(), theme::body(theme::TAM_TEXTO), color);
    let (rect, response) = ui.allocate_exact_size(galley.size() + vec2(4.0, 8.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let origin = rect.center() - galley.size() / 2.0;
        let (width, height) = (galley.size().x, galley.size().y);
        ui.painter().galley(origin, galley, color);
        if response.hovered() {
            let y = origin.y + height + 0.5;
            ui.painter().line_segment([pos2(origin.x, y), pos2(origin.x + width, y)], Stroke::new(1.0, color));
        }
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A square button with three dots, for the menu of less common actions.
pub fn more_button(ui: &mut Ui) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(30.0, 28.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let fill = if response.hovered() { theme::PANEL_ELEVADO } else { Color32::TRANSPARENT };
        ui.painter().rect(rect, theme::RADIO, fill, Stroke::new(1.0, theme::BORDE), StrokeKind::Inside);
        for offset in [-5.0, 0.0, 5.0] {
            ui.painter().circle_filled(rect.center() + vec2(offset, 0.0), 1.5, theme::TEXTO_SECUNDARIO);
        }
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A tab: the one in view is raised, outlined in the accent and set in bold.
pub fn tab(ui: &mut Ui, text: &str, selected: bool) -> Response {
    let (font, color) = if selected {
        (theme::bold(theme::TAM_TEXTO), theme::TEXTO)
    } else {
        (theme::body(theme::TAM_TEXTO), theme::TEXTO_SECUNDARIO)
    };
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, color);
    let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x + 24.0, 28.0), Sense::click());
    if ui.is_rect_visible(rect) {
        if selected {
            ui.painter().rect(rect, theme::RADIO, theme::PANEL_ELEVADO, Stroke::new(1.0, theme::ACENTO), StrokeKind::Inside);
        } else if response.hovered() {
            ui.painter().rect_filled(rect, theme::RADIO, theme::PANEL_ELEVADO);
        }
        ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// An on/off switch.
pub fn switch(ui: &mut Ui, on: &mut bool, enabled: bool) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, mut response) = ui.allocate_exact_size(vec2(38.0, 20.0), sense);
    if enabled && response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, *on, ""));
    if ui.is_rect_visible(rect) {
        let how_on = ui.ctx().animate_bool_responsive(response.id, *on);
        let fade = if enabled { 1.0 } else { 0.4 };
        let (track, border) = if *on { (theme::ACENTO.gamma_multiply(0.3), theme::ACENTO) } else { (theme::FONDO, theme::BORDE) };
        let radius = CornerRadius::from(rect.height() / 2.0);
        ui.painter().rect(rect, radius, track.gamma_multiply(fade), Stroke::new(1.0, border.gamma_multiply(fade)), StrokeKind::Inside);
        let x = egui::lerp((rect.left() + 10.0)..=(rect.right() - 10.0), how_on);
        let knob = if *on { theme::ACENTO } else { theme::TEXTO_SECUNDARIO };
        ui.painter().circle_filled(pos2(x, rect.center().y), 6.0, knob.gamma_multiply(fade));
    }
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

// --- SharkPaint's own ----------------------------------------------------------

/// A switch with what it turns on written beside it. A click on the words
/// flips it too. It follows whether `ui` is enabled.
pub fn switch_row(ui: &mut Ui, on: &mut bool, text: &str) -> Response {
    let enabled = ui.is_enabled();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let mut response = switch(ui, on, enabled);
        let color = if enabled { theme::TEXTO } else { theme::TEXTO_DESACTIVADO };
        let label = ui.add(egui::Label::new(egui::RichText::new(text).color(color)).selectable(false).sense(Sense::click()));
        if enabled && label.clicked() {
            *on = !*on;
            response.mark_changed();
        }
        response.union(label)
    })
    .inner
}

/// A floating window (the settings of a tool, the references) with the panel
/// surface and outline.
pub fn window<'a>(title: impl Into<egui::WidgetText>) -> egui::Window<'a> {
    egui::Window::new(title).frame(
        egui::Frame::new().fill(theme::PANEL).stroke(Stroke::new(1.0, theme::BORDE)).corner_radius(theme::RADIO).inner_margin(Margin::same(10)),
    )
}

/// A dialog in the middle of the window, over a veil: its title, then
/// `content`. Returns what `content` returned and whether it was dismissed
/// with Esc or a click outside.
pub fn dialog<R>(ctx: &egui::Context, title: &str, content: impl FnOnce(&mut Ui) -> R) -> (R, bool) {
    let frame = egui::Frame::new()
        .fill(theme::PANEL)
        .stroke(Stroke::new(1.0, theme::BORDE))
        .corner_radius(theme::RADIO)
        .inner_margin(Margin::same(22));
    let modal = egui::Modal::new(egui::Id::unique(("dialogo", title))).backdrop_color(theme::VELO).frame(frame).show(ctx, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.label(egui::RichText::new(title).font(theme::bold(16.0)).color(theme::TEXTO));
        ui.add_space(4.0);
        // On a short screen (a pen display at 150 %) a long dialog scrolls instead
        // of leaving its buttons out of reach.
        let room = (ui.ctx().content_rect().height() - 120.0).max(160.0);
        egui::ScrollArea::vertical().max_height(room).min_scrolled_height(room).auto_shrink([true, true]).show(ui, content).inner
    });
    let dismissed = modal.should_close();
    (modal.inner, dismissed)
}

/// The frame of a panel: a card that stands out from the background.
pub fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(theme::PANEL)
        .stroke(Stroke::new(1.0, theme::BORDE))
        .corner_radius(theme::RADIO)
        .inner_margin(Margin::same(theme::MARGEN))
}

/// The frame of the strips along the edges of the window, which only hold cards.
pub fn gutter(margin: Margin) -> egui::Frame {
    egui::Frame::new().fill(theme::FONDO).inner_margin(margin)
}

/// The title of a panel or of a part of a dialog.
/// Squares in the two colours that stand for «nothing behind», filling `rect`.
pub fn paint_chequer(painter: &egui::Painter, rect: Rect, side: f32) {
    let [light, dark] = theme::CUADROS.map(|c| Color32::from_rgb(c[0], c[1], c[2]));
    painter.rect_filled(rect, 0.0, light);
    let (columns, rows) = ((rect.width() / side).ceil() as usize, (rect.height() / side).ceil() as usize);
    for row in 0..rows {
        for column in (row % 2..columns).step_by(2) {
            let square = Rect::from_min_size(rect.min + Vec2::new(column as f32 * side, row as f32 * side), Vec2::splat(side));
            painter.rect_filled(square.intersect(rect), 0.0, dark);
        }
    }
}

/// A progress bar; without a `fraction` it draws a band moving from side to side.
pub fn progress(ui: &mut Ui, width: f32, fraction: Option<f32>, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 6.0), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    ui.painter().rect(rect, 3.0, theme::FONDO, Stroke::new(1.0, theme::BORDE), StrokeKind::Outside);
    let bar = match fraction {
        Some(fraction) => {
            let width = (rect.width() * fraction.clamp(0.0, 1.0)).max(rect.height());
            Rect::from_min_size(rect.min, vec2(width, rect.height()))
        }
        None => {
            let time = ui.input(|input| input.time) as f32;
            let band = rect.width() * 0.3;
            let phase = (time * 0.9).rem_euclid(2.0);
            let offset = (rect.width() - band) * if phase < 1.0 { phase } else { 2.0 - phase };
            ui.ctx().request_repaint();
            Rect::from_min_size(rect.min + vec2(offset, 0.0), vec2(band, rect.height()))
        }
    };
    ui.painter().rect_filled(bar, 3.0, color);
}

pub fn title(ui: &mut Ui, text: &str) -> Response {
    ui.label(egui::RichText::new(text).font(theme::bold(theme::TAM_TEXTO)).color(theme::TEXTO))
}

/// The label of a control or of a group of them: small capitals.
pub fn caption(ui: &mut Ui, text: &str) -> Response {
    let text = egui::RichText::new(text.to_uppercase())
        .size(theme::TAM_TEXTO_PEQUENO)
        .color(theme::TEXTO_SECUNDARIO)
        .extra_letter_spacing(1.0);
    ui.add(egui::Label::new(text).selectable(false))
}

/// The arrow that folds a panel away or brings it back; a click flips `open`.
pub fn fold_arrow(ui: &mut Ui, open: &mut bool, what: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
    if response.clicked() {
        *open = !*open;
    }
    if ui.is_rect_visible(rect) {
        if response.hovered() {
            ui.painter().rect_filled(rect, 4, theme::PANEL_ELEVADO);
        }
        let color = if response.hovered() { theme::TEXTO } else { theme::TEXTO_SECUNDARIO };
        paint_fold(ui.painter(), rect.center(), *open, color);
    }
    let tip = if *open { trfmt!("Plegar {what}", "Hide {what}") } else { trfmt!("Mostrar {what}", "Show {what}") };
    response.on_hover_text(tip).on_hover_cursor(CursorIcon::PointingHand)
}

/// The small triangle of something that folds: pointing down while open, to
/// the right while folded.
pub fn paint_fold(painter: &egui::Painter, c: Pos2, open: bool, color: Color32) {
    let r = 4.0;
    let points = if open {
        vec![c + vec2(-r, -r * 0.5), c + vec2(r, -r * 0.5), c + vec2(0.0, r * 0.7)]
    } else {
        vec![c + vec2(-r * 0.5, -r), c + vec2(-r * 0.5, r), c + vec2(r * 0.7, 0.0)]
    };
    painter.add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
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
            theme::BORDE
        } else if active || response.hovered() {
            theme::PANEL_ELEVADO
        } else {
            Color32::TRANSPARENT
        };
        let outline = if active { theme::ACENTO } else { theme::BORDE };
        ui.painter().rect(rect, theme::RADIO, fill, Stroke::new(1.0, outline), StrokeKind::Inside);
        let ink = if active { theme::ACENTO } else { theme::TEXTO };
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
            state.weak_bg_fill = theme::FONDO;
            state.fg_stroke.color = theme::ACENTO;
            state.corner_radius = CornerRadius::same(4);
        }
        widgets.inactive.bg_stroke = Stroke::NONE;
        ui.add(value)
    })
    .inner
}

type Formatter<'a> = Box<dyn 'a + Fn(f64, RangeInclusive<usize>) -> String>;
type Parser<'a> = Box<dyn 'a + Fn(&str) -> Option<f64>>;

/// A slider: its label in small capitals on the left and its value on the
/// right, over a thin rail filled with the accent up to a round handle. The
/// value can be dragged or typed too. Without a label it is the rail with
/// the value beside it, for a row of its own.
pub struct Deslizador<'a> {
    get_set: Box<dyn 'a + FnMut(Option<f64>) -> f64>,
    range: RangeInclusive<f64>,
    label: Option<&'a str>,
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
            label: None,
            logarithmic: false,
            decimals: None,
            suffix: String::new(),
            formatter: None,
            parser: None,
        }
    }

    /// What the slider sets, shown above its rail. It then takes the whole
    /// width there is.
    pub fn label(mut self, label: &'a str) -> Self {
        self.label = Some(label);
        self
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

    /// The rail and its handle, `width` wide.
    fn rail(&mut self, ui: &mut Ui, width: f32) -> Response {
        const HANDLE: f32 = 7.0;
        let (rect, mut response) = ui.allocate_exact_size(vec2(width.max(40.0), 18.0), Sense::click_and_drag());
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
            ui.painter().rect_filled(rail, 2.0, theme::PANEL_ELEVADO);
            ui.painter().rect_filled(Rect::from_min_max(rail.min, Pos2::new(x, rail.max.y)), 2.0, theme::ACENTO);
            let handle = if response.is_pointer_button_down_on() { theme::BIOLUZ } else { theme::TEXTO };
            ui.painter().circle(Pos2::new(x, rect.center().y), HANDLE, handle, Stroke::new(1.0, theme::FONDO));
        }
        response
    }

    /// The value as a field, to drag finely or to type.
    fn field(&mut self, ui: &mut Ui) -> Response {
        let (low, high) = (*self.range.start(), *self.range.end());
        let mut value = (self.get_set)(None);
        let before = value;
        let speed = if self.curved() { (value.abs() * 0.01).max(0.01) } else { (high - low) / 300.0 };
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
        let mut response = number(ui, field);
        if value != before {
            (self.get_set)(Some(value));
            response.mark_changed();
        }
        response
    }
}

impl Widget for Deslizador<'_> {
    fn ui(mut self, ui: &mut Ui) -> Response {
        let Some(label) = self.label else {
            // On a row of its own: the rail, then the value.
            return ui
                .horizontal(|ui| {
                    let rail = self.rail(ui, ui.spacing().slider_width);
                    let field = self.field(ui);
                    rail.union(field)
                })
                .inner;
        };
        let width = ui.available_width();
        ui.allocate_ui_with_layout(vec2(width, 40.0), Layout::top_down(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            let field = ui
                .allocate_ui_with_layout(vec2(width, 20.0), Layout::right_to_left(Align::Center), |ui| {
                    let field = self.field(ui);
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| caption(ui, label));
                    field
                })
                .inner;
            let rail = self.rail(ui, width);
            rail.union(field)
        })
        .inner
    }
}
