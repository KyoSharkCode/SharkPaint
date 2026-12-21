//! Interface icons.
//!
//! Stroke icons on a 24 × 24 grid, written as SVG path data in the same style as
//! SharkCut's icon set (1.7 px round strokes), so both applications look alike.
//! Each icon is rasterised from SVG at the size it is shown and tinted to the
//! theme's text colour.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use eframe::egui::{self, Color32, Image, ImageSource, Vec2};

/// Icon name and its path data.
pub const TRAZOS: &[(&str, &str)] = &[
    // The same drawings as in SharkCut (`Trazos.qml`), under the same names, so an icon
    // looks alike in every Shark app.
    ("mas", "M12 5v14M5 12h14"),
    ("quitar", "M4 7h16M10 11v6M14 11v6M6 7l1 13h10l1-13M9 7V4h6v3"),
    ("ojo", "M2 12c2-4 5.5-7 10-7s8 3 10 7c-2 4-5.5 7-10 7s-8-3-10-7zM15 12a3 3 0 1 1-6 0a3 3 0 1 1 6 0"),
    ("ojoCerrado", "M2 12c2-4 5.5-7 10-7s8 3 10 7c-2 4-5.5 7-10 7s-8-3-10-7zM15 12a3 3 0 1 1-6 0a3 3 0 1 1 6 0M4 4l16 16"),
    ("candado", "M7 11h10a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2v-6a2 2 0 0 1 2-2zM8 11V7a4 4 0 0 1 8 0v4"),
    ("candadoAbierto", "M7 11h10a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2v-6a2 2 0 0 1 2-2zM8 11V7a4 4 0 0 1 7.8-1.2"),
    ("deshacer", "M9 14L4 9l5-5M4 9h11a5 5 0 0 1 0 10h-3"),
    ("rehacer", "M15 14l5-5-5-5M20 9H9a5 5 0 0 0 0 10h3"),
    ("carpeta", "M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"),
    ("carpetaNueva", "M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2zM12 10v6M9 13h6"),
    ("ajustes", "M9.3 5.5 L10.3 5.2 L10.5 2.8 L13.5 2.8 L13.7 5.2 L14.7 5.5 L15.6 6 L17.5 4.5 L19.5 6.5 L18 8.4 L18.5 9.3 L18.8 10.3 L21.2 10.5 L21.2 13.5 L18.8 13.7 L18.5 14.7 L18 15.6 L19.5 17.5 L17.5 19.5 L15.6 18 L14.7 18.5 L13.7 18.8 L13.5 21.2 L10.5 21.2 L10.3 18.8 L9.3 18.5 L8.4 18 L6.5 19.5 L4.5 17.5 L6 15.6 L5.5 14.7 L5.2 13.7 L2.8 13.5 L2.8 10.5 L5.2 10.3 L5.5 9.3 L6 8.4 L4.5 6.5 L6.5 4.5 L8.4 6zM15 12a3 3 0 1 1-6 0a3 3 0 1 1 6 0"),
    ("gotero", "M16 3.5a2.1 2.1 0 0 1 3 3L17 8.5l-3-3zM13 6.5l4 4M14.5 8L6 16.5V19h2.5L17 10.5"),
    ("anterior", "M15 6l-6 6 6 6"),
    ("siguiente", "M9 6l6 6-6 6"),
    ("acercar", "M18 11a7 7 0 1 1-14 0a7 7 0 1 1 14 0M20 20l-3.5-3.5M8 11h6M11 8v6"),
    ("alejar", "M18 11a7 7 0 1 1-14 0a7 7 0 1 1 14 0M20 20l-3.5-3.5M8 11h6"),
    // SharkPaint's own, drawn on the same grid and in the same style.
    ("pincel", "M20.6 3.4a2 2 0 0 0-2.9 0l-8.2 8.3 2.8 2.8 8.3-8.2a2 2 0 0 0 0-2.9zM9.5 11.7c-2.3-.2-4 1.4-4.2 3.5-.2 1.6-1 2.6-2.3 3.3 3.6 1.2 8 .3 9.3-4"),
    ("borrador", "M9 20l-5.3-5.3a1.6 1.6 0 0 1 0-2.3l8.7-8.7a1.6 1.6 0 0 1 2.3 0l5.6 5.6a1.6 1.6 0 0 1 0 2.3L12 20zM7.5 8.6l8 8M12 20h9"),
    ("difuminar", "M12 3.5c-3.3 4.2-5.5 7.2-5.5 10.3a5.5 5.5 0 0 0 11 0c0-3.1-2.2-6.1-5.5-10.3zM9.5 14.5a2.6 2.6 0 0 0 2.2 2.6"),
    ("cubo", "M10.5 3.5l8.5 8.5-6.6 6.6a2 2 0 0 1-2.8 0l-5-5a2 2 0 0 1 0-2.8zM8 6l-2.5-2.5M4.2 12.5h14.3M20 15.5c-1 1.6-1.6 2.5-1.6 3.3a1.6 1.6 0 0 0 3.2 0c0-.8-.6-1.7-1.6-3.3z"),
    ("mover", "M12 3v18M3 12h18M9 6l3-3 3 3M9 18l3 3 3-3M6 9l-3 3 3 3M18 9l3 3-3 3"),
    ("transformar", "M6.5 6.5h11v11h-11zM4 4h5v5H4zM15 4h5v5h-5zM4 15h5v5H4zM15 15h5v5h-5z"),
    ("marco", "M4 4h3M10.5 4h3M17 4h3M4 20h3M10.5 20h3M17 20h3M4 7.5v2.5M4 14v2.5M20 7.5v2.5M20 14v2.5"),
    ("forma", "M3 13h9v8H3zM21 8.5a5.5 5.5 0 1 1-11 0a5.5 5.5 0 1 1 11 0"),
    ("texto", "M5 7V5h14v2M12 5v14M9 19h6"),
    ("imagen", "M4 5h16v14H4zM4 16l4.5-4.5 3.5 3.5 3-3 5 5M9.5 9a1 1 0 1 1-2 0a1 1 0 1 1 2 0"),
    ("voltearH", "M12 3v18M9 7l-5 5 5 5zM15 7l5 5-5 5z"),
    ("voltearV", "M3 12h18M7 9l5-5 5 5zM7 15l5 5 5-5z"),
    ("mascara", "M4 5h16v14H4zM16 12a4 4 0 1 1-8 0a4 4 0 1 1 8 0"),
    ("referencia", "M6 3v18M6 4.5h11l-2.5 3.75L17 12H6"),
    ("duplicar", "M9 9h11v11H9zM15 9V4H4v11h5"),
    ("subir", "M12 19V5M6 11l6-6 6 6"),
    ("bajar", "M12 5v14M6 13l6 6 6-6"),
    ("fusionar", "M4 4h16M12 7v9M8 12l4 4 4-4M4 20h16"),
];

/// The icon as a standalone SVG document with white strokes.
pub fn svg(path: &str) -> String {
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"24\" height=\"24\" viewBox=\"0 0 24 24\" \
         fill=\"none\" stroke=\"#ffffff\" stroke-width=\"1.7\" stroke-linecap=\"round\" \
         stroke-linejoin=\"round\"><path d=\"{path}\"/></svg>"
    )
}

fn sources() -> &'static HashMap<&'static str, (String, Arc<[u8]>)> {
    static SOURCES: OnceLock<HashMap<&'static str, (String, Arc<[u8]>)>> = OnceLock::new();
    SOURCES.get_or_init(|| {
        TRAZOS
            .iter()
            .map(|(name, path)| {
                let uri = format!("bytes://icono/{name}.svg");
                (*name, (uri, Arc::from(svg(path).into_bytes())))
            })
            .collect()
    })
}

/// An icon image `size` points square in the given colour.
pub fn icon(name: &str, size: f32, color: Color32) -> Image<'static> {
    // A name that is not in the table is a mistake in the code. It stops a
    // development build; in a published one the button is left blank rather
    // than closing the app with a drawing open.
    debug_assert!(sources().contains_key(name), "icono desconocido: {name}");
    static BLANK: OnceLock<(String, Arc<[u8]>)> = OnceLock::new();
    let (uri, bytes) = sources()
        .get(name)
        .unwrap_or_else(|| BLANK.get_or_init(|| ("bytes://icono/vacio.svg".to_owned(), Arc::from(svg("").into_bytes()))));
    Image::new(ImageSource::Bytes { uri: uri.clone().into(), bytes: egui::load::Bytes::Shared(bytes.clone()) })
        .fit_to_exact_size(Vec2::splat(size))
        .tint(color)
}

/// Whether the table has an icon under this name.
#[cfg(test)]
pub fn exists(name: &str) -> bool {
    sources().contains_key(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every icon the interface asks for by a name written in the call is in
    /// the table. The calls are read from the source itself.
    #[test]
    fn every_icon_asked_for_by_name_exists() {
        let mut asked = 0;
        for source in [include_str!("app.rs"), include_str!("widgets.rs")] {
            for call in ["icon(\"", "icon_button(ui, \"", "tool(ui, \""] {
                for rest in source.split(call).skip(1) {
                    let name = rest.split('"').next().unwrap_or_default();
                    assert!(exists(name), "icono desconocido: {name}");
                    asked += 1;
                }
            }
        }
        assert!(asked >= 15, "solo se han encontrado {asked} iconos pedidos por nombre");
    }
}
