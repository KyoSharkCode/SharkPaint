//! The look of the interface: «Marea Profunda», the theme SharkCut uses.
//!
//! A drawing is looked at for hours, so the base is neutral charcoal greys
//! with the faintest blue tint, and the brand shows only in accents:
//! selection, focus and details. Around the canvas it is nearly black and
//! neutral, so as not to colour how the picture is seen. The colours, sizes
//! follow SharkCut's `Theme.qml`, as in every Shark app in Rust (the source
//! is the `theme.rs` of SharkTools), so they all look like one family. The
//! controls themselves are in `widgets.rs`.

use std::sync::Arc;

use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Margin, Stroke, TextStyle, Vec2};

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

/// The veil behind a dialog: black at 60 %.
pub const VELO: Color32 = Color32::from_rgba_premultiplied(0, 0, 0, 0x99);

// Marks drawn over the canvas (the cursor, the edge of a selection, handles)
// go in a light line over a dark one, so they show on any picture.
pub const CONTRASTE_CLARO: Color32 = Color32::WHITE;
pub const CONTRASTE_OSCURO: Color32 = Color32::BLACK;

/// The dark half of a mark over the canvas, see-through: 0 is clear, 255 solid.
pub fn contraste_oscuro(alpha: u8) -> Color32 {
    Color32::from_black_alpha(alpha)
}

/// The light half of a mark over the canvas, see-through: 0 is clear, 255 solid.
pub fn contraste_claro(alpha: u8) -> Color32 {
    Color32::from_white_alpha(alpha)
}

/// A picture drawn as it is, with no tint over it.
pub const SIN_TINTE: Color32 = Color32::WHITE;
/// Behind the picture in the navigator, where the canvas has no paper: a mid
/// grey, on which both light and dark strokes show.
pub const LIENZO_VACIO: Color32 = Color32::from_gray(128);

/// The two squares (sRGB) shown where the picture is transparent because its
/// background is hidden: neutral, so the colours over them read true.
pub const CUADROS: [[u8; 3]; 2] = [[0xFF; 3], [0xCC; 3]];

/// What is selected: the raised panel with a wash of the accent.
pub const SELECCION: Color32 = Color32::from_rgb(0x2B, 0x47, 0x54);

// Measures.
/// Corner radius of panels, buttons and windows.
pub const RADIO: f32 = 6.0;
/// Space around and between panels.
pub const MARGEN: i8 = 8;
pub const TAM_TEXTO: f32 = 13.0;
pub const TAM_TEXTO_PEQUENO: f32 = 11.0;
pub const TAM_TITULO: f32 = 18.0;

/// Name of the font family used for emphasis: titles, the tab in view.
const NEGRITA: &str = "negrita";

/// Running text.
pub fn body(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

/// Bold text: names, headings, labels.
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
pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(restyle);
}

fn restyle(style: &mut egui::Style) {
    style.text_styles = [
        (TextStyle::Small, body(TAM_TEXTO_PEQUENO)),
        (TextStyle::Body, body(TAM_TEXTO)),
        (TextStyle::Button, body(TAM_TEXTO)),
        (TextStyle::Monospace, FontId::monospace(12.0)),
        // The titles of windows.
        (TextStyle::Heading, bold(TAM_TITULO)),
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
    let radius = CornerRadius::from(RADIO);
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
    // No shadows: windows and menus stand apart by their border alone.
    visuals.window_shadow = egui::Shadow::NONE;
    visuals.popup_shadow = egui::Shadow::NONE;
    visuals.slider_trailing_fill = true;
    visuals.collapsing_header_frame = false;
    visuals.disabled_alpha = 0.4;
}
