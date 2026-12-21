//! Desktop interface: menus, tool and brush panels, and the canvas viewport.

use eframe::egui::{
    self, Color32, ColorImage, CursorIcon, Event, Key, Mesh, PointerButton, Pos2, Rect, Sense,
    Shape, Stroke, TextureFilter, TextureHandle, TextureOptions, TouchPhase, Vec2,
};

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use sharkpaint::engine::{
    brush_preview, write_png, BlendMode, BrushPreset, BrushSettings, BrushTip, Document, IRect,
    FillSource, LayerTransform, Reference, SelectMode, Shape as Figure, StrokePoint, Symmetry, TextFont, TextSpec, BUILTIN_FONT,
    PROJECT_EXTENSION,
    font_names, read_psd, render_text,
};

use crate::brushes::{own_category, Brush, BrushLibrary};
use crate::icons::icon;
use sharkpaint::i18n::tr;
use sharkpaint::net::Http;
use sharkpaint::trfmt;
use sharkpaint::update::{self, Release, Server};
use crate::theme;
use crate::widgets::{self, ButtonKind, Deslizador};
use crate::settings::{self, LanguageChoice, Settings};
use crate::view::{View, MAX_ZOOM, MIN_ZOOM};

const DEFAULT_SIZE: [usize; 2] = [3000, 2000];
const MAX_BRUSH_SIZE: f32 = 500.0;
/// How many half-size copies of the canvas are kept for zoomed-out display.
const REDUCED_LEVELS: usize = 3;

/// An RGBA image at half the size, each pixel the average of the four (or, at
/// an odd edge, fewer) it replaces.
fn halved(rgba: &[u8], width: usize, height: usize) -> (Vec<u8>, usize, usize) {
    let (w, h) = (width.div_ceil(2), height.div_ceil(2));
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let (y0, y1) = (y * 2, (y * 2 + 1).min(height - 1));
        for x in 0..w {
            let (x0, x1) = (x * 2, (x * 2 + 1).min(width - 1));
            for c in 0..4 {
                let at = |px: usize, py: usize| rgba[(py * width + px) * 4 + c] as u32;
                out.push(((at(x0, y0) + at(x1, y0) + at(x0, y1) + at(x1, y1) + 2) / 4) as u8);
            }
        }
    }
    (out, w, h)
}
/// Seconds between automatic recovery saves.
const AUTOSAVE_SECONDS: f64 = 120.0;
/// Letters that move, rotate and flip the canvas, so tools cannot take them.
const RESERVED_KEYS: [Key; 3] = [Key::M, Key::R, Key::F];
/// Reference images are shrunk to this side at most; they are for looking at.
const MAX_REFERENCE_SIDE: u32 = 2048;
/// Slot for a layer preview in the layer list, in points.
const THUMB_SIZE: (usize, usize) = (56, 38);
const ROW_HEIGHT: f32 = 46.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    Pincel,
    Borrador,
    Difuminar,
    Relleno,
    Cuentagotas,
    Mover,
    Transformar,
    Seleccion,
    Forma,
    Texto,
}

impl Tool {
    /// (tool, id, name in Spanish and in English, shortcut letter) in tool bar
    /// order. The id is what the shortcuts are saved under, so it never changes.
    const ALL: [(Tool, &'static str, (&'static str, &'static str), &'static str); 10] = [
        (Tool::Pincel, "pincel", ("Pincel", "Brush"), "B"),
        (Tool::Borrador, "borrador", ("Borrador", "Eraser"), "E"),
        (Tool::Difuminar, "difuminar", ("Difuminar", "Smudge"), "D"),
        (Tool::Relleno, "relleno", ("Relleno", "Fill"), "G"),
        (Tool::Cuentagotas, "cuentagotas", ("Cuentagotas", "Eyedropper"), "I"),
        (Tool::Mover, "mover", ("Mover capa", "Move layer"), "V"),
        (Tool::Transformar, "transformar", ("Transformar", "Transform"), "T"),
        (Tool::Seleccion, "seleccion", ("Selección", "Selection"), "S"),
        (Tool::Forma, "forma", ("Formas", "Shapes"), "U"),
        (Tool::Texto, "texto", ("Texto", "Text"), "A"),
    ];

    fn name(self) -> &'static str {
        Tool::ALL.iter().find(|t| t.0 == self).map_or("", |t| tr(t.2 .0, t.2 .1))
    }

    /// The icon of the tool: the family's where it has one, its own otherwise.
    fn icon(self) -> &'static str {
        match self {
            Tool::Relleno => "cubo",
            Tool::Cuentagotas => "gotero",
            Tool::Seleccion => "marco",
            _ => Tool::ALL.iter().find(|t| t.0 == self).map_or("pincel", |t| t.1),
        }
    }

    fn default_key(self) -> Key {
        let letter = Tool::ALL.iter().find(|t| t.0 == self).map_or("B", |t| t.3);
        Key::from_name(letter).unwrap_or(Key::B)
    }

    /// The tool paints with a round tip whose size the cursor shows.
    fn has_tip(self) -> bool {
        matches!(self, Tool::Pincel | Tool::Borrador | Tool::Difuminar)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SelectShape {
    Rectangulo,
    Elipse,
    Libre,
    /// A click selects the area of similar colour.
    Varita,
}

impl SelectShape {
    /// Each way of selecting, with its name in Spanish and in English.
    const ALL: [(SelectShape, (&'static str, &'static str)); 4] = [
        (SelectShape::Rectangulo, ("Rectángulo", "Rectangle")),
        (SelectShape::Elipse, ("Elipse", "Ellipse")),
        (SelectShape::Libre, ("Forma libre", "Freehand")),
        (SelectShape::Varita, ("Varita mágica", "Magic wand")),
    ];

    /// The outline of a selection dragged from `from` to `to`, in canvas
    /// coordinates. `trail` is the path of a freehand drag; `regular` makes
    /// rectangles square and ellipses round.
    fn outline(self, from: Pos2, to: Pos2, trail: &[Pos2], regular: bool) -> Vec<(f32, f32)> {
        let mut to = to;
        if regular && matches!(self, SelectShape::Rectangulo | SelectShape::Elipse) {
            let side = (to.x - from.x).abs().max((to.y - from.y).abs());
            to = Pos2::new(from.x + side * (to.x - from.x).signum(), from.y + side * (to.y - from.y).signum());
        }
        let rect = Rect::from_two_pos(from, to);
        match self {
            SelectShape::Rectangulo => {
                vec![(rect.min.x, rect.min.y), (rect.max.x, rect.min.y), (rect.max.x, rect.max.y), (rect.min.x, rect.max.y)]
            }
            SelectShape::Elipse => (0..96)
                .map(|i| {
                    let a = i as f32 / 96.0 * std::f32::consts::TAU;
                    (rect.center().x + rect.width() * 0.5 * a.cos(), rect.center().y + rect.height() * 0.5 * a.sin())
                })
                .collect(),
            SelectShape::Libre | SelectShape::Varita => trail.iter().map(|p| (p.x, p.y)).collect(),
        }
    }
}

/// The two ends of a shape dragged from `from` to `to`. `regular` makes
/// the box square (a round ellipse, an even star) and snaps lines and arrows
/// to steps of 45°.
fn shape_ends(shape: Figure, from: Pos2, to: Pos2, regular: bool) -> (Pos2, Pos2) {
    if !regular {
        return (from, to);
    }
    let delta = to - from;
    match shape {
        _ if shape.is_directed() => {
            let step = std::f32::consts::FRAC_PI_4;
            let angle = (delta.y.atan2(delta.x) / step).round() * step;
            (from, from + Vec2::new(angle.cos(), angle.sin()) * delta.length())
        }
        _ => {
            let side = delta.x.abs().max(delta.y.abs());
            (from, from + Vec2::new(side * delta.x.signum(), side * delta.y.signum()))
        }
    }
}

/// Width of the panel on the right, with its margins.
const SIDE_WIDTH: f32 = 308.0;

/// Size of a button of the layers tool bar.
const LAYER_BUTTON: Vec2 = Vec2::new(30.0, 28.0);

/// Size of a button of the tool bar.
const TOOL_BUTTON: Vec2 = Vec2::new(34.0, 30.0);

/// Where the code lives, for the links of «Acerca de».
const REPOSITORY: &str = "https://github.com/KyoSharkCode/SharkPaint";
/// The download page.
const WEB: &str = "https://kyosharkcode.github.io/SharkPaint/";

/// Size of an icon button set among text buttons, inside a window.
const SMALL_BUTTON: Vec2 = Vec2::new(28.0, 26.0);

/// One thing picked in the layer list.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pick {
    /// A layer, by its id.
    Layer(u64),
    /// A group, by its id.
    Group(u64),
}

/// What was asked for from the menu of a row of the layer list.
#[derive(Clone, Copy)]
enum RowMenu {
    Group,
    Ungroup,
    Duplicate,
    Merge,
    Delete,
}

/// The menu of a row of the layer list: for one layer, for one group
/// (`heading`), or for the `many` things picked together. `can_merge`: there
/// is a layer under this one to combine it with.
fn row_menu(ui: &mut egui::Ui, heading: bool, many: usize, can_delete: bool, can_merge: bool) -> Option<RowMenu> {
    let mut chosen = None;
    let mut entry = |ui: &mut egui::Ui, enabled: bool, text: String, action: RowMenu| {
        if ui.add_enabled(enabled, egui::Button::new(text)).clicked() {
            chosen = Some(action);
            ui.close();
        }
    };
    if many > 1 {
        entry(ui, true, trfmt!("Agrupar lo seleccionado ({many}) en una carpeta", "Group the selection ({many}) into a folder"), RowMenu::Group);
        entry(ui, true, trfmt!("Duplicar lo seleccionado ({many})", "Duplicate the selection ({many})"), RowMenu::Duplicate);
        entry(ui, true, trfmt!("Combinar lo seleccionado ({many}) en una capa", "Merge the selection ({many}) into one layer"), RowMenu::Merge);
        ui.separator();
        entry(ui, can_delete, trfmt!("Eliminar lo seleccionado ({many})", "Delete the selection ({many})"), RowMenu::Delete);
    } else if heading {
        entry(ui, true, tr("Meter en una carpeta nueva", "Put into a new folder").into(), RowMenu::Group);
        entry(ui, true, tr("Desagrupar", "Ungroup").into(), RowMenu::Ungroup);
        entry(ui, true, tr("Duplicar el grupo", "Duplicate group").into(), RowMenu::Duplicate);
        entry(ui, true, tr("Combinar el grupo en una capa", "Merge the group into one layer").into(), RowMenu::Merge);
        ui.separator();
        entry(ui, can_delete, tr("Eliminar el grupo y su contenido", "Delete the group and its contents").into(), RowMenu::Delete);
    } else {
        entry(ui, true, tr("Agrupar en una carpeta", "Group into a folder").into(), RowMenu::Group);
        entry(ui, true, tr("Duplicar capa", "Duplicate layer").into(), RowMenu::Duplicate);
        entry(ui, can_merge, tr("Combinar con la capa inferior", "Merge with the layer below").into(), RowMenu::Merge);
        ui.separator();
        entry(ui, can_delete, tr("Eliminar capa", "Delete layer").into(), RowMenu::Delete);
    }
    chosen
}

/// What is being dragged in the layer list.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Dragged {
    /// A layer, by its id.
    Layer(u64),
    /// A whole group, by its id.
    Group(u64),
}

/// A row of the layer list: a layer, by its place in the stack, or the
/// heading of a group.
#[derive(Clone, Copy)]
enum ListRow {
    Layer(usize),
    Heading(u64),
}

/// Where something dragged in the layer list would land.
struct ListDrop {
    /// Gap in the stack: just under the layer now at this index.
    gap: usize,
    /// Group it would join; zero for none.
    group: u64,
    /// Where to draw the line that shows it.
    line_y: f32,
}

/// Works out where a drag over the layer list would drop. `rows` are the
/// rows on screen, top first; `list_left` is the list's left edge.
fn list_drop(dragged: Dragged, pointer: Pos2, rows: &[(Rect, ListRow)], doc: &Document, list_left: f32) -> Option<ListDrop> {
    let layers = doc.layers();
    // The row under the pointer, or the nearest end of the list.
    let (first, last) = (rows.first()?, rows.last()?);
    let &(rect, row) = rows
        .iter()
        .find(|(rect, _)| (rect.top() - 1.0..=rect.bottom() + 1.0).contains(&pointer.y))
        .unwrap_or(if pointer.y < first.0.top() { first } else { last });
    let upper = pointer.y < rect.center().y;
    let parent = |group: u64| doc.group(group).map_or(0, |g| g.parent);
    let target = match row {
        ListRow::Heading(id) => {
            let (_, top) = doc.group_range(id)?;
            if upper && matches!(dragged, Dragged::Group(_)) {
                // A group over the top half of a heading goes beside that group, above it.
                ListDrop { gap: top + 1, group: parent(id), line_y: rect.top() }
            } else {
                // Anything else dropped on a heading goes into the group, at its top.
                ListDrop { gap: top + 1, group: id, line_y: rect.bottom() }
            }
        }
        ListRow::Layer(i) if upper => ListDrop { gap: i + 1, group: layers[i].group, line_y: rect.top() },
        ListRow::Layer(i) => {
            // Under the last layer of one or more groups, the drop can stay in
            // them or come out: the further left the pointer, the further out.
            let depth = ((pointer.x - (list_left + 28.0)) / 12.0).floor().max(0.0) as usize;
            let mut group = layers[i].group;
            while group != 0 && doc.group_depth(group) > depth && doc.group_range(group).is_some_and(|(lowest, _)| lowest == i) {
                group = parent(group);
            }
            ListDrop { gap: i, group, line_y: rect.bottom() }
        }
    };
    if let Dragged::Group(id) = dragged {
        // A group cannot be dropped inside itself.
        let over = match row {
            ListRow::Heading(other) => other,
            ListRow::Layer(i) => layers[i].group,
        };
        if doc.group_within(over, id) || doc.group_within(target.group, id) {
            return None;
        }
    }
    Some(target)
}

/// Text rendered for placing on the canvas.
struct TextPreview {
    /// Content, size, typeface and colour it was drawn from.
    key: (String, u32, String, [u8; 3]),
    width: usize,
    height: usize,
    rgba: Vec<u8>,
    texture: TextureHandle,
}

/// A typeface on offer: its name, and where its font file is (the bundled
/// one has none) and which face of that file it is.
#[derive(Clone)]
struct FontEntry {
    name: String,
    path: Option<PathBuf>,
    index: u32,
}

/// The typefaces installed on this computer, by their real names, sorted.
/// Reads every font file, so it is run away from the window's thread.
fn installed_fonts() -> Vec<FontEntry> {
    let mut folders: Vec<PathBuf> = Vec::new();
    let var = |name: &str| std::env::var_os(name).map(PathBuf::from);
    if cfg!(windows) {
        folders.extend(var("WINDIR").map(|dir| dir.join("Fonts")));
        folders.extend(var("LOCALAPPDATA").map(|dir| dir.join("Microsoft").join("Windows").join("Fonts")));
    } else {
        folders.extend(["/usr/share/fonts", "/usr/local/share/fonts", "/Library/Fonts", "/System/Library/Fonts"].map(PathBuf::from));
        folders.extend(var("HOME").map(|dir| dir.join(".fonts")));
        folders.extend(var("HOME").map(|dir| dir.join(".local/share/fonts")));
        folders.extend(var("HOME").map(|dir| dir.join("Library/Fonts")));
    }
    let mut found: Vec<FontEntry> = Vec::new();
    // Folders nest a few levels deep on some systems.
    let mut pending: Vec<(PathBuf, u32)> = folders.into_iter().map(|dir| (dir, 0)).collect();
    while let Some((dir, depth)) = pending.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                if depth < 4 {
                    pending.push((path, depth + 1));
                }
                continue;
            }
            let is_font = path.extension().is_some_and(|e| ["ttf", "otf", "ttc"].iter().any(|kind| e.eq_ignore_ascii_case(kind)));
            // Very large files are skipped: reading them all would take too long.
            let small = entry.metadata().is_ok_and(|meta| meta.len() <= 64 << 20);
            if !is_font || !small {
                continue;
            }
            let Ok(data) = std::fs::read(&path) else { continue };
            let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            for (index, name) in font_names(&data).into_iter().enumerate() {
                // A face that does not say its name goes by its file's.
                let name = if name.is_empty() { format!("{stem} {}", index + 1) } else { name };
                found.push(FontEntry { name, path: Some(path.clone()), index: index as u32 });
            }
        }
    }
    found.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    found.dedup_by(|a, b| a.name == b.name);
    found
}

/// A selection or a shape being dragged out.
struct SelectDrag {
    from: Pos2,
    to: Pos2,
    /// Path of the pointer, for freehand selections.
    trail: Vec<Pos2>,
    /// Screen position of the press, to tell a click from a drag.
    pressed_at: Pos2,
    moved: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum TransformDrag {
    Move,
    Rotate,
    /// Dragging the corner with these signs (-1 or 1 on each axis).
    Scale(f32, f32),
}

/// The on-canvas box of the transform tool.
struct TransformBox {
    /// Bounding box of the layer's contents before the transform, in canvas pixels.
    bounds: Rect,
    transform: LayerTransform,
    /// What is being dragged, where the drag began and the transform at that moment.
    drag: Option<(TransformDrag, Pos2, LayerTransform)>,
    /// The layers being transformed, by id; see `App::reach`.
    reach: Vec<u64>,
}

impl TransformBox {
    fn rotate(v: Vec2, angle: f32) -> Vec2 {
        let (s, c) = angle.sin_cos();
        Vec2::new(v.x * c - v.y * s, v.x * s + v.y * c)
    }

    fn center_of(&self, t: &LayerTransform) -> Pos2 {
        self.bounds.center() + Vec2::new(t.offset.0, t.offset.1)
    }

    /// Canvas position of the corner with the given signs.
    fn corner_of(&self, t: &LayerTransform, sx: f32, sy: f32) -> Pos2 {
        let half = self.bounds.size() * 0.5;
        self.center_of(t) + Self::rotate(Vec2::new(sx * half.x * t.scale.0, sy * half.y * t.scale.1), t.rotation)
    }

    fn corners(&self) -> [Pos2; 4] {
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| self.corner_of(&self.transform, x, y))
    }

    fn contains(&self, canvas: Pos2) -> bool {
        let t = &self.transform;
        let local = Self::rotate(canvas - self.center_of(t), -t.rotation);
        let half = self.bounds.size() * 0.5;
        local.x.abs() <= half.x * t.scale.0 && local.y.abs() <= half.y * t.scale.1
    }

    /// Updates the transform for a drag that has reached `canvas`.
    fn drag_to(&mut self, canvas: Pos2, free: bool) {
        let Some((kind, from, start)) = self.drag else { return };
        let half = self.bounds.size() * 0.5;
        let mut t = start;
        match kind {
            TransformDrag::Move => {
                let d = canvas - from;
                t.offset = (start.offset.0 + d.x, start.offset.1 + d.y);
            }
            TransformDrag::Rotate => {
                let center = self.center_of(&start);
                let turned = (canvas - center).angle() - (from - center).angle();
                t.rotation = start.rotation + turned;
                if free {
                    // Shift snaps to steps of 15°.
                    let step = 15f32.to_radians();
                    t.rotation = (t.rotation / step).round() * step;
                }
            }
            TransformDrag::Scale(sx, sy) => {
                // The opposite corner stays where it is.
                let anchor = self.corner_of(&start, -sx, -sy);
                let reach = Self::rotate(canvas - anchor, -start.rotation);
                let mut scale_x = (reach.x * sx / (2.0 * half.x)).max(0.01);
                let mut scale_y = (reach.y * sy / (2.0 * half.y)).max(0.01);
                if !free {
                    // Keep the proportions unless Shift is held.
                    let ratio = (scale_x / start.scale.0).max(scale_y / start.scale.1);
                    scale_x = start.scale.0 * ratio;
                    scale_y = start.scale.1 * ratio;
                }
                t.scale = (scale_x, scale_y);
                let center = anchor + Self::rotate(Vec2::new(sx * half.x * scale_x, sy * half.y * scale_y), start.rotation);
                let moved = center - self.bounds.center();
                t.offset = (moved.x, moved.y);
            }
        }
        self.transform = t;
    }
}

/// Menu and keyboard commands, applied once per frame after the UI is built.
#[derive(Clone, Copy, PartialEq)]
enum Command {
    NewDialog,
    Open,
    InsertImage,
    PasteImage,
    Copy(bool),
    Save,
    SaveAs,
    ExportPng,
    ExportPsd,
    Undo,
    Redo,
    ClearLayer,
    LayerAdd,
    LayerDuplicate,
    LayerDelete,
    LayerMove(bool),
    LayerMerge,
    LayerGroup,
    RasterizeText,
    MaskAdd,
    MaskRemove,
    MaskApply,
    MaskInvert,
    MaskToggle,
    CanvasSize(bool),
    CropToSelection,
    FlipCanvas(bool),
    FlipViewVertical,
    Fit,
    ActualSize,
    Zoom(f32),
    Rotate(f32),
    ResetRotation,
    Flip,
    ToggleBrushWindow,
    ToggleReferences,
    ToggleNavigator,
    ToggleSymmetry,
    Preferences,
    Fullscreen,
    FinishTransform(bool),
    SelectAll,
    Deselect,
    InvertSelection,
    DeleteSelected,
    FlipContents(bool),
    /// Hides the background, leaving the picture transparent, or shows it again.
    TogglePaper,
    Quit,
}

/// An action that discards the current drawing, held until unsaved changes
/// are saved or explicitly dropped.
#[derive(Clone, Copy, PartialEq)]
enum Discarding {
    New,
    Open,
    Quit,
    /// Close to let the installer of a new version take over.
    Update,
}

/// What is known about new versions of SharkPaint.
#[derive(Clone, Debug, Default, PartialEq)]
enum Lookup {
    /// Nobody has asked.
    #[default]
    Idle,
    Looking,
    UpToDate,
    Found(Release),
    Failed(String),
}

/// The download of a new version, once the user asks for it.
#[derive(Clone, Debug, Default, PartialEq)]
enum SelfUpdate {
    #[default]
    Idle,
    /// Bytes received and total.
    Downloading(u64, u64),
    /// The installer, downloaded and checked: it runs when the user says so.
    Ready(PathBuf),
    Failed(String),
}

struct NewCanvasDialog {
    width: usize,
    height: usize,
}

/// The window for changing the canvas size.
struct CanvasDialog {
    /// Rescale the picture to the new size, rather than keep it as it is and
    /// add or cut room around it.
    scale: bool,
    width: usize,
    height: usize,
    /// Keep the canvas's proportions while rescaling.
    keep_ratio: bool,
    /// Where the picture stays put when room is added or cut: 0, 1 or 2
    /// across (left, middle, right) and down (top, middle, bottom).
    anchor: (u8, u8),
}

pub struct SharkPaintApp {
    doc: Document,
    view: View,
    texture: Option<TextureHandle>,
    /// The canvas at 1/2, 1/4 and 1/8 size, each pixel the average of the ones
    /// it stands for, shown when zoomed out so strokes stay smooth.
    reduced: Vec<TextureHandle>,
    texture_options: TextureOptions,
    /// Layer previews by layer id, with the layer version they were made from.
    thumbnails: HashMap<u64, (u64, TextureHandle)>,
    /// Screen area of the canvas viewport on the last frame.
    viewport: Rect,
    tool: Tool,
    brush: BrushSettings,
    eraser: BrushSettings,
    smudge: BrushSettings,
    /// How different a pixel may be and still be filled (0..=1).
    fill_tolerance: f32,
    /// The fill looks at the whole picture rather than only the active layer.
    /// Which layers the fill goes by.
    fill_source: FillSource,
    /// Canvas position where a layer move began.
    move_origin: Option<Pos2>,
    /// The eyedropper is being dragged.
    picking: bool,
    /// The transform tool's box, while a transform is open.
    xform: Option<TransformBox>,
    /// Layer (id, version) and selection found empty, so the transform tool
    /// does not rescan them.
    xform_empty: Option<(Vec<(u64, u64)>, u64)>,
    select_shape: SelectShape,
    select_drag: Option<SelectDrag>,
    /// The shape tool: which shape, filled or outlined, how thick and how strong.
    shape_kind: Figure,
    shape_filled: bool,
    shape_width: f32,
    shape_opacity: f32,
    /// The text tool: what to write, how tall, and in which typeface.
    text_content: String,
    text_size: f32,
    /// Typefaces on offer: the bundled one first, then those installed.
    text_fonts: Vec<FontEntry>,
    /// The search for installed typefaces, while it runs; `text_fonts_asked`
    /// tells whether it was ever started.
    text_font_scan: Option<std::thread::JoinHandle<Vec<FontEntry>>>,
    text_fonts_asked: bool,
    /// Name of the typeface chosen.
    text_font_name: String,
    /// The typeface in hand, under the name it was asked for.
    text_font: Option<(String, TextFont)>,
    /// A new text is being started even though the active layer is text.
    text_new: bool,
    /// What the text layer being rewritten said when the panel last matched it.
    text_applied: Option<TextSpec>,
    /// From the text's corner to where the pointer took hold of it.
    text_grab: Vec2,
    /// What the last change to the text layer was (words, typeface, size,
    /// colour or place), to tell where one undo step ends.
    text_change: Option<u8>,
    /// Where on the canvas the text's top-left corner goes, once chosen.
    text_anchor: Option<Pos2>,
    /// The pointer is moving the text about.
    text_dragging: bool,
    /// The text as drawn, with what it was drawn from.
    text_preview: Option<TextPreview>,
    /// How a new selection combines with the current one.
    select_mode: SelectMode,
    /// How far a colour may be from the one clicked for the magic wand to take it.
    select_tolerance: f32,
    /// The magic wand stops at the edges of the area clicked.
    select_contiguous: bool,
    /// The magic wand looks at the whole picture rather than the active layer.
    select_source: FillSource,
    /// What Copy or Cut last took: where it was on the canvas and its pixels.
    clip: Option<(IRect, Vec<u8>)>,
    /// The brushes on offer and the tip shapes they use.
    library: BrushLibrary,
    /// Library brush the current settings came from, while they still match.
    brush_index: Option<usize>,
    /// Library brush the current settings started from, even after tweaking.
    brush_source: Option<usize>,
    /// The library as last written to disk.
    saved_brushes: String,
    /// Sample stroke for the brush on screen, with the settings it was drawn from.
    preview: Option<(BrushSettings, TextureHandle)>,
    /// Sample strokes for the library list, by position in the library, each
    /// with the settings it was drawn from.
    brush_thumbs: HashMap<usize, (BrushSettings, TextureHandle)>,
    /// The less common brush settings are on show.
    brush_advanced: bool,
    /// Text the library list is narrowed by.
    brush_search: String,
    /// Group the library list shows; empty for all of them.
    brush_category: String,
    color: [u8; 3],
    /// Pressure of the pen currently touching the tablet, if any.
    pen_pressure: Option<f32>,
    /// Pressure used for the most recent stroke sample (status bar readout).
    last_pressure: f32,
    /// Canvas position of a press whose first dab waits for a pressure reading.
    pending_start: Option<Pos2>,
    /// Latest pen pressure reported since the current press began.
    contact_pressure: Option<f32>,
    /// The pen or first finger is currently touching the tablet.
    touch_active: bool,
    /// Every pen or finger contact currently down.
    touches: HashSet<u64>,
    /// The contact that started first; only it drives painting and pressure.
    primary_touch: Option<u64>,
    /// Two fingers are moving, zooming or rotating the canvas.
    gesture_active: bool,
    /// When the current press began, to tell a second finger from a resting palm.
    press_time: f64,
    /// The layer property widgets are mid-edit (slider drag or typing), so
    /// further changes join the same undo step.
    prop_edit_active: bool,
    /// The current press came from a pen or finger rather than the mouse.
    press_is_touch: bool,
    pen_seen: bool,
    fit_pending: bool,
    new_dialog: Option<NewCanvasDialog>,
    canvas_dialog: Option<CanvasDialog>,
    status: String,
    /// Project file the document was opened from or last saved to.
    path: Option<PathBuf>,
    /// Document revision at the last save or load.
    saved_revision: u64,
    /// Action waiting on the "unsaved changes" prompt.
    confirm: Option<Discarding>,
    /// The window may close even with unsaved changes (the user chose to).
    allow_close: bool,
    window_title: String,
    /// The fix for moving between monitors of different scale has been tried.
    window_hooked: bool,
    /// The floating brush settings window is showing.
    brush_window_open: bool,
    /// The reference panel is showing.
    refs_open: bool,
    /// The group chosen in the layer list, when a group rather than a layer is.
    active_group: Option<u64>,
    /// The layer or group being dragged in the layer list.
    layer_drag: Option<Dragged>,
    /// Layers and groups picked together in the layer list, by id. Empty
    /// unless more than one thing is picked; the one in hand is among them.
    picked_layers: Vec<u64>,
    picked_groups: Vec<u64>,
    /// The brush and the eraser work on the active layer's mask, not on its pixels.
    mask_editing: bool,
    /// The side panel shows the navigator (a small view of the whole canvas)
    /// in place of the colour picker.
    nav_open: bool,
    /// The colour panel is folded away, leaving its tabs.
    fold_color: bool,
    /// The settings of the layer in hand are folded away.
    fold_properties: bool,
    /// Heights of the side panel measured last frame: of the colour card
    /// without its picker, and of the layers card down to its list.
    side_heights: (f32, f32),
    /// Where the layer list started last frame, on screen.
    list_top: f32,
    /// Which reference is on screen.
    ref_index: usize,
    /// Pan (points) and extra zoom of the reference on screen.
    ref_view: (Vec2, f32),
    /// Texture of the reference on screen, with the pixels it was made from.
    ref_texture: Option<(usize, TextureHandle)>,
    /// Where the reference panel was last drawn, to route dropped files.
    refs_rect: Option<Rect>,
    /// The pointer is over the reference panel, so pasted images go there.
    pointer_on_references: bool,
    /// Colours the user saved, and the ones used lately (most recent first).
    palette: Vec<[u8; 3]>,
    recent: Vec<[u8; 3]>,
    /// Shortcut key of each tool, in `Tool::ALL` order.
    tool_keys: Vec<Key>,
    /// The language chosen in the preferences.
    language: LanguageChoice,
    /// The settings as last written to disk.
    saved_settings: Settings,
    prefs_open: bool,
    about_open: bool,
    /// Ask for the latest version every time SharkPaint opens (a preference).
    check_updates: bool,
    /// What the last look for a new version found.
    news: Arc<Mutex<Lookup>>,
    self_update: Arc<Mutex<SelfUpdate>>,
    /// This copy was installed with the installer, so it can update itself; a
    /// portable copy sends the user to the web instead.
    installed: bool,
    update_open: bool,
    /// The update window stayed open through the download: install as soon as
    /// it is ready, without another click.
    update_waiting: bool,
    /// Strokes are mirrored across the canvas's vertical centre line.
    symmetry: bool,
    /// Which lines mirror the strokes: upright (left to right) and level (top
    /// to bottom).
    symmetry_vertical: bool,
    symmetry_horizontal: bool,
    /// Where the lines cross on the canvas; the middle of it until moved.
    symmetry_center: Option<Pos2>,
    /// The pointer is moving the symmetry lines.
    symmetry_dragging: bool,
    /// Frames for which a plain cursor has been left under the hidden one.
    cursor_parked: u8,
    /// The next press on the canvas places the symmetry lines, whatever tool is in hand.
    symmetry_placing: bool,
    /// When and at which document revision the recovery file was last written.
    autosave_time: f64,
    autosave_revision: u64,
    autosave_thread: Option<std::thread::JoinHandle<()>>,
    /// Minutes between automatic saves of the project to its own file; zero for none.
    autosave_minutes: u32,
    /// When the project was last saved or opened, to time the next automatic save.
    last_save: std::time::Instant,
    /// An automatic save of the project under way, with the revision it holds.
    project_save: Option<(std::thread::JoinHandle<std::io::Result<()>>, u64)>,
    /// A recovery file from an earlier session, waiting for the user's answer.
    recovery_prompt: Option<PathBuf>,
}

impl SharkPaintApp {
    pub fn new(cc: &eframe::CreationContext<'_>, open_path: Option<PathBuf>) -> Self {
        theme::install(&cc.egui_ctx);
        egui_extras::install_image_loaders(&cc.egui_ctx);
        // Ctrl +/- must zoom the canvas, not scale the whole interface.
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        // The eraser follows the pen: press harder for a wider stroke.
        let eraser = BrushSettings {
            opacity: 1.0,
            smoothing: 0.0,
            pressure_size: true,
            min_size: 0.15,
            ..BrushPreset::Marcador.settings()
        };
        let mut app = SharkPaintApp {
            doc: Document::new(DEFAULT_SIZE[0], DEFAULT_SIZE[1]),
            view: View::default(),
            texture: None,
            reduced: Vec::new(),
            texture_options: TextureOptions::default(),
            thumbnails: HashMap::new(),
            viewport: Rect::ZERO,
            tool: Tool::Pincel,
            brush: BrushPreset::Tinta.settings(),
            eraser,
            smudge: BrushSettings {
                flow: 0.7,
                hardness: 0.3,
                spacing: 0.1,
                smoothing: 0.0,
                pressure_flow: true,
                ..BrushSettings::round(60.0)
            },
            fill_tolerance: 0.15,
            fill_source: FillSource::Reference,
            move_origin: None,
            picking: false,
            xform: None,
            xform_empty: None,
            select_shape: SelectShape::Rectangulo,
            select_drag: None,
            shape_kind: Figure::Rectangle,
            shape_filled: false,
            shape_width: 6.0,
            shape_opacity: 1.0,
            text_content: String::new(),
            text_size: 96.0,
            text_fonts: vec![FontEntry { name: BUILTIN_FONT.to_owned(), path: None, index: 0 }],
            text_font_scan: None,
            text_fonts_asked: false,
            text_font_name: BUILTIN_FONT.to_owned(),
            text_font: None,
            text_new: false,
            text_applied: None,
            text_grab: Vec2::ZERO,
            text_change: None,
            text_anchor: None,
            text_dragging: false,
            text_preview: None,
            select_mode: SelectMode::Replace,
            select_tolerance: 0.15,
            select_contiguous: true,
            select_source: FillSource::Reference,
            clip: None,
            library: BrushLibrary { brushes: Vec::new(), tips: Vec::new(), papers: Vec::new() },
            brush_index: Some(1),
            brush_source: None,
            saved_brushes: String::new(),
            preview: None,
            brush_thumbs: HashMap::new(),
            brush_advanced: false,
            brush_search: String::new(),
            brush_category: String::new(),
            color: [24, 24, 32],
            pen_pressure: None,
            last_pressure: 1.0,
            pending_start: None,
            contact_pressure: None,
            touch_active: false,
            touches: HashSet::new(),
            primary_touch: None,
            gesture_active: false,
            press_time: 0.0,
            prop_edit_active: false,
            press_is_touch: false,
            pen_seen: false,
            fit_pending: true,
            new_dialog: None,
            canvas_dialog: None,
            status: String::new(),
            path: None,
            saved_revision: 0,
            confirm: None,
            allow_close: false,
            window_title: String::new(),
            window_hooked: false,
            brush_window_open: true,
            refs_open: false,
            active_group: None,
            layer_drag: None,
            picked_layers: Vec::new(),
            picked_groups: Vec::new(),
            mask_editing: false,
            nav_open: false,
            fold_color: false,
            fold_properties: false,
            side_heights: (200.0, 300.0),
            list_top: 0.0,
            ref_index: 0,
            ref_view: (Vec2::ZERO, 1.0),
            ref_texture: None,
            refs_rect: None,
            pointer_on_references: false,
            language: LanguageChoice::Auto,
            palette: Vec::new(),
            recent: Vec::new(),
            tool_keys: Tool::ALL.iter().map(|t| t.0.default_key()).collect(),
            saved_settings: Settings::default(),
            prefs_open: false,
            about_open: false,
            check_updates: true,
            news: Arc::default(),
            self_update: Arc::default(),
            installed: false,
            update_open: false,
            update_waiting: false,
            symmetry: false,
            symmetry_vertical: true,
            symmetry_horizontal: false,
            symmetry_center: None,
            symmetry_dragging: false,
            cursor_parked: 0,
            symmetry_placing: false,
            autosave_time: 0.0,
            autosave_revision: 0,
            autosave_thread: None,
            autosave_minutes: settings::DEFAULT_AUTOSAVE_MINUTES,
            last_save: std::time::Instant::now(),
            project_save: None,
            recovery_prompt: None,
        };
        app.library = BrushLibrary::load();
        app.saved_brushes = app.library.to_text();
        app.brush_index = app.library.brushes.iter().position(|b| b.settings == app.brush);
        app.brush_source = app.brush_index;
        let stored = Settings::load();
        app.language = stored.language;
        app.autosave_minutes = stored.autosave_minutes;
        app.fold_color = stored.fold_color;
        app.fold_properties = stored.fold_properties;
        app.check_updates = stored.check_updates;
        // The installer of the last update is not needed any more.
        if let Some(folder) = settings::update_folder() {
            let _ = std::fs::remove_dir_all(folder);
        }
        app.installed = std::env::current_exe().is_ok_and(|exe| update::installed_copy(&exe));
        if app.check_updates {
            app.look_for_updates(&cc.egui_ctx, false);
        }
        app.palette = stored.palette.clone();
        app.recent = stored.recent.clone();
        for (tool, key) in &stored.tool_keys {
            let slot = Tool::ALL.iter().position(|t| t.1 == tool);
            if let (Some(slot), Some(key)) = (slot, Key::from_name(key)) {
                if !RESERVED_KEYS.contains(&key) {
                    app.tool_keys[slot] = key;
                }
            }
        }
        app.saved_settings = app.current_settings();
        // A drawing saved automatically by a session that did not close cleanly.
        if open_path.is_none() {
            app.recovery_prompt = settings::recovery_path().filter(|path| path.exists());
        }
        // A project opens as such; any other file is taken as an image to draw over.
        if let Some(path) = open_path {
            if path.extension().is_some_and(|e| e.eq_ignore_ascii_case(PROJECT_EXTENSION) || e.eq_ignore_ascii_case("psd")) {
                app.load_project(path);
            } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("abr")) {
                app.import_abr(&path);
            } else {
                app.insert_image_file(&path);
                app.saved_revision = app.doc.revision();
            }
        }
        app
    }

    fn current_settings(&self) -> Settings {
        Settings {
            language: self.language,
            autosave_minutes: self.autosave_minutes,
            fold_color: self.fold_color,
            fold_properties: self.fold_properties,
            check_updates: self.check_updates,
            palette: self.palette.clone(),
            recent: self.recent.clone(),
            tool_keys: Tool::ALL
                .iter()
                .zip(&self.tool_keys)
                .map(|(tool, key)| (tool.1.to_owned(), key.name().to_owned()))
                .collect(),
        }
    }

    /// Writes the preferences when they have changed.
    fn store_settings(&mut self) {
        let current = self.current_settings();
        if current != self.saved_settings {
            current.save();
            self.saved_settings = current;
        }
        let brushes = self.library.to_text();
        if brushes != self.saved_brushes {
            self.library.save();
            self.saved_brushes = brushes;
        }
    }

    /// Remembers a colour that was just painted with.
    fn note_color(&mut self) {
        if self.recent.first() != Some(&self.color) {
            self.recent.retain(|c| *c != self.color);
            self.recent.insert(0, self.color);
            self.recent.truncate(14);
        }
    }

    /// Saves the drawing to the recovery file now and then, on another thread,
    /// so work survives a crash or a power cut.
    fn autosave(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let busy = self.autosave_thread.as_ref().is_some_and(|t| !t.is_finished());
        if !self.modified() || self.doc.revision() == self.autosave_revision || busy || self.doc.is_stroking() {
            return;
        }
        if now - self.autosave_time < AUTOSAVE_SECONDS {
            ctx.request_repaint_after(std::time::Duration::from_secs(30));
            return;
        }
        let Some(path) = settings::recovery_path() else { return };
        let snapshot = self.doc.snapshot();
        self.autosave_time = now;
        self.autosave_revision = self.doc.revision();
        self.autosave_thread = Some(std::thread::spawn(move || {
            let _ = snapshot.save(&path);
        }));
    }

    /// Saves the project to its own file every so often, on another thread,
    /// when it has a file and the user has not switched this off.
    fn autosave_project(&mut self, ctx: &egui::Context) {
        if let Some((thread, _)) = &self.project_save {
            if thread.is_finished() {
                self.finish_project_save();
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(300));
            }
            return;
        }
        let Some(path) = self.path.clone().filter(|_| self.autosave_minutes > 0) else { return };
        if !self.modified() || self.doc.is_stroking() {
            return;
        }
        let every = std::time::Duration::from_secs(self.autosave_minutes as u64 * 60);
        let waited = self.last_save.elapsed();
        if waited < every {
            ctx.request_repaint_after((every - waited).min(std::time::Duration::from_secs(30)));
            return;
        }
        let snapshot = self.doc.snapshot();
        let revision = self.doc.revision();
        self.last_save = std::time::Instant::now();
        self.project_save = Some((std::thread::spawn(move || snapshot.save(&path)), revision));
    }

    /// Waits for an automatic save under way and takes note of how it went.
    fn finish_project_save(&mut self) {
        let Some((thread, revision)) = self.project_save.take() else { return };
        match thread.join() {
            Ok(Ok(())) => {
                self.saved_revision = revision;
                if self.doc.revision() == revision {
                    self.drop_recovery();
                }
                self.status = tr("Proyecto guardado automáticamente.", "Project saved automatically.").into();
            }
            Ok(Err(e)) => self.status = trfmt!("No se pudo guardar automáticamente: {e}", "Could not save automatically: {e}"),
            Err(_) => self.status = tr("No se pudo guardar automáticamente.", "Could not save automatically.").into(),
        }
    }

    /// Removes the recovery file: the drawing is safely saved or was let go.
    fn drop_recovery(&mut self) {
        if let Some(thread) = self.autosave_thread.take() {
            let _ = thread.join();
        }
        if let Some(path) = settings::recovery_path() {
            let _ = std::fs::remove_file(path);
        }
        self.autosave_revision = self.doc.revision();
    }

    fn recovery_window(&mut self, ctx: &egui::Context) {
        let Some(path) = self.recovery_prompt.clone() else { return };
        let mut choice = None;
        // It has to be answered: dismissing it would leave the copy to be overwritten.
        widgets::dialog(ctx, tr("Recuperar dibujo", "Recover drawing"), |ui| {
                ui.label(tr("SharkPaint no se cerró bien la última vez y guardó una copia del dibujo.", "SharkPaint did not close properly last time and kept a copy of the drawing."));
                ui.label(tr("¿Quieres recuperarla?", "Do you want to recover it?"));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if widgets::button(ui, tr("Recuperar", "Recover"), ButtonKind::Primary, true).clicked() {
                        choice = Some(true);
                    }
                    if widgets::button(ui, tr("Descartar", "Discard"), ButtonKind::Plain, true).clicked() {
                        choice = Some(false);
                    }
                });
        });
        match choice {
            Some(true) => {
                match Document::load(&path) {
                    Ok(doc) => {
                        self.replace_document(doc, None);
                        // Recovered work has never been saved by the user.
                        self.saved_revision = u64::MAX;
                        self.autosave_revision = self.doc.revision();
                        self.status = tr("Dibujo recuperado. Guárdalo para conservarlo.", "Drawing recovered. Save it to keep it.").into();
                    }
                    Err(e) => self.status = trfmt!("No se pudo recuperar el dibujo: {e}", "Could not recover the drawing: {e}"),
                }
                self.recovery_prompt = None;
            }
            Some(false) => {
                self.recovery_prompt = None;
                self.drop_recovery();
            }
            None => {}
        }
    }

    /// Changes the language of the interface, at once.
    fn set_language(&mut self, choice: LanguageChoice) {
        // The brushes a new installation has are named in the language of the
        // interface while nobody has changed the library.
        let untouched = self.library.brushes == self.library.default_brushes();
        self.language = choice;
        sharkpaint::i18n::set_language(choice.language());
        if untouched {
            self.library.brushes = self.library.default_brushes();
            self.saved_brushes = self.library.to_text();
        }
    }

    /// Preferences: the language, automatic saving, updates and the shortcut key of each tool.
    fn preferences_window(&mut self, ctx: &egui::Context) {
        let mut close = false;
        let (_, dismissed) = widgets::dialog(ctx, tr("Preferencias", "Preferences"), |ui| {
                widgets::title(ui, tr("Idioma", "Language"));
                let mut choice = self.language;
                ui.horizontal(|ui| {
                    for (option, name) in [
                        (LanguageChoice::Auto, tr("Automático", "Automatic")),
                        (LanguageChoice::Spanish, "Español"),
                        (LanguageChoice::English, "English"),
                    ] {
                        if widgets::tab(ui, name, choice == option).clicked() {
                            choice = option;
                        }
                    }
                });
                ui.label(tr(
                    "Automático: el idioma de Windows. Los nombres que ya tienen tus capas y tus pinceles no cambian.",
                    "Automatic: the language of Windows. The names your layers and brushes already have do not change.",
                ));
                if choice != self.language {
                    self.set_language(choice);
                }
                ui.add_space(8.0);
                widgets::title(ui, tr("Autoguardado", "Autosave"));
                ui.horizontal(|ui| {
                    ui.label(tr("Guardar el proyecto", "Save the project"));
                    let shown = match self.autosave_minutes {
                        0 => tr("nunca (solo a mano)", "never (only by hand)").to_owned(),
                        1 => tr("cada minuto", "every minute").to_owned(),
                        n => trfmt!("cada {n} minutos", "every {n} minutes"),
                    };
                    egui::ComboBox::from_id_salt("autoguardado").selected_text(shown).show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.autosave_minutes, 0, tr("nunca (solo a mano)", "never (only by hand)"));
                        ui.selectable_value(&mut self.autosave_minutes, 1, tr("cada minuto", "every minute"));
                        for minutes in [2, 5, 10, 15, 30] {
                            ui.selectable_value(&mut self.autosave_minutes, minutes, trfmt!("cada {minutes} minutos", "every {minutes} minutes"));
                        }
                    });
                });
                ui.label(tr("Se guarda en el propio archivo del proyecto, si ya lo tiene y hay cambios.", "It is saved to the project's own file, if it has one and there are changes."));
                ui.label(tr("Un dibujo que aún no has guardado sigue protegido por la copia de recuperación.", "A drawing you have not saved yet is still protected by the recovery copy."));
                ui.add_space(8.0);
                widgets::title(ui, tr("Actualizaciones", "Updates"));
                widgets::switch_row(ui, &mut self.check_updates, tr("Buscar versiones nuevas al abrir SharkPaint", "Look for new versions when SharkPaint opens"));
                ui.label(tr(
                    "Pregunta a GitHub cuál es la última versión y te avisa. No descarga nada sin tu clic.",
                    "It asks GitHub which the latest version is and tells you. It downloads nothing without your click.",
                ));
                ui.add_space(8.0);
                widgets::title(ui, tr("Atajos de las herramientas", "Tool shortcuts"));
                ui.label(tr("Si eliges una tecla que ya usa otra herramienta, se intercambian.", "If you choose a key another tool already uses, they swap."));
                ui.add_space(4.0);
                let mut change = None;
                egui::Grid::new("atajos_herramientas").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
                    for (slot, (tool, ..)) in Tool::ALL.iter().enumerate() {
                        ui.label(tool.name());
                        egui::ComboBox::from_id_salt(("tecla", slot))
                            .selected_text(self.tool_keys[slot].name())
                            .width(60.0)
                            .show_ui(ui, |ui| {
                                for letter in 'A'..='Z' {
                                    let Some(key) = Key::from_name(&letter.to_string()) else { continue };
                                    if RESERVED_KEYS.contains(&key) {
                                        continue;
                                    }
                                    if ui.selectable_label(self.tool_keys[slot] == key, key.name()).clicked() {
                                        change = Some((slot, key));
                                    }
                                }
                            });
                        ui.end_row();
                    }
                });
                if let Some((slot, key)) = change {
                    if let Some(other) = self.tool_keys.iter().position(|k| *k == key) {
                        self.tool_keys[other] = self.tool_keys[slot];
                    }
                    self.tool_keys[slot] = key;
                }
                ui.add_space(4.0);
                ui.label(tr("M, R y F quedan reservadas para mover, rotar y voltear el lienzo.", "M, R and F are reserved for moving, rotating and flipping the canvas."));
                ui.horizontal(|ui| {
                    close = widgets::button(ui, tr("Cerrar", "Close"), ButtonKind::Primary, true).clicked();
                    if widgets::button(ui, tr("Restablecer atajos", "Reset shortcuts"), ButtonKind::Plain, true).clicked() {
                        self.tool_keys = Tool::ALL.iter().map(|t| t.0.default_key()).collect();
                    }
                });
        });
        self.prefs_open = !(close || dismissed);
    }

    /// «Acerca de»: what the app is, who makes it and where its code lives. The
    /// same screen every Shark app has.
    fn about_window(&mut self, ctx: &egui::Context) {
        let mut close = false;
        let (_, dismissed) = widgets::dialog(ctx, tr("Acerca de", "About"), |ui| {
            ui.set_width(460.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("SharkPaint").font(theme::bold(22.0)).color(theme::TEXTO));
                let version = concat!(env!("CARGO_PKG_VERSION"), " · © 2026 KyoSumiVT");
                ui.label(egui::RichText::new(version).size(theme::TAM_TEXTO_PEQUENO).color(theme::TEXTO_SECUNDARIO));
            });
            ui.add(
                egui::Label::new(tr(
                    "Software libre bajo la licencia GPL 3.0. El nombre, el logotipo y el icono son una marca de \
                     KyoSumiVT y no entran en la GPL. No recoge datos: tus dibujos se quedan en tu equipo. Solo se \
                     conecta a internet para buscar versiones nuevas de SharkPaint.",
                    "Free software under the GPL 3.0 licence. The name, the logo and the icon are a trademark of \
                     KyoSumiVT and are not covered by the GPL. It collects no data: your drawings stay on your \
                     computer. It only connects to the internet to look for new versions of SharkPaint.",
                ))
                .wrap(),
            );
            ui.add_space(4.0);
            let who = tr("¿Quién es KyoSumi?", "Who is KyoSumi?");
            ui.label(egui::RichText::new(who).font(theme::bold(theme::TAM_TEXTO)).color(theme::TEXTO));
            ui.add(
                egui::Label::new(tr(
                    "Soy Kyo Sumi, VTuber (KyoSumiVT en Twitch, Kick, YouTube y TikTok) y creadora de SharkTools, \
                     una suite de apps pensadas para hacerle la vida más fácil a quien crea contenido. No soy \
                     desarrolladora: las ideo, las diseño y las pruebo, y están hechas con inteligencia artificial, \
                     con la ayuda de Zoe (Claude, de Anthropic). Puedes bajar cada app por separado o la suite \
                     completa. ¡Gracias por estar aquí!",
                    "I am Kyo Sumi, a VTuber (KyoSumiVT on Twitch, Kick, YouTube and TikTok) and the creator of \
                     SharkTools, a suite of apps made to make life easier for people who create content. I am not \
                     a developer: I come up with them, design them and test them, and they are made with \
                     artificial intelligence, with the help of Zoe (Claude, by Anthropic). You can get each app \
                     on its own or the whole suite. Thank you for being here!",
                ))
                .wrap(),
            );
            // The links open in the browser.
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                for (text, url) in [
                    (tr("Código en GitHub", "Code on GitHub"), REPOSITORY.to_owned()),
                    (tr("Reportar un error o proponer una idea", "Report a bug or suggest an idea"), format!("{REPOSITORY}/issues")),
                    (tr("Licencias", "Licences"), format!("{REPOSITORY}/blob/main/licenses/LEEME.md")),
                ] {
                    if widgets::text_button(ui, text, theme::ACENTO).clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                    }
                }
            });
            ui.add_space(4.0);
            close = widgets::button(ui, tr("Cerrar", "Close"), ButtonKind::Primary, true).clicked();
        });
        self.about_open = !(close || dismissed);
    }

    fn modified(&self) -> bool {
        self.doc.revision() != self.saved_revision
    }

    fn replace_document(&mut self, doc: Document, path: Option<PathBuf>) {
        self.finish_project_save();
        self.last_save = std::time::Instant::now();
        self.saved_revision = doc.revision();
        self.doc = doc;
        self.path = path;
        self.texture = None;
        self.view = View::default();
        self.fit_pending = true;
        self.pending_start = None;
        // Layer ids start over in every document, so old previews must go.
        self.thumbnails.clear();
        self.reduced.clear();
        self.ref_texture = None;
        self.xform = None;
        self.xform_empty = None;
        self.ref_index = 0;
        self.ref_view = (Vec2::ZERO, 1.0);
        self.refs_open = !self.doc.references().is_empty();
        self.symmetry_center = None;
    }

    fn load_project(&mut self, path: PathBuf) {
        // A .psd document opens as a new, unsaved drawing: saving it
        // makes a project file and leaves the original alone.
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("psd")) {
            match std::fs::read(&path).and_then(|data| read_psd(&data)) {
                Ok(doc) => {
                    self.status = trfmt!("Abierto desde un documento .psd: {}. Al guardar se creará un proyecto de SharkPaint.", "Opened from a .psd document: {}. Saving will create a SharkPaint project.", path.display());
                    self.replace_document(doc, None);
                }
                Err(e) => self.status = trfmt!("No se pudo abrir {}: {e}", "Could not open {}: {e}", path.display()),
            }
            return;
        }
        match Document::load(&path) {
            Ok(doc) => {
                self.status = trfmt!("Abierto: {}", "Opened: {}", path.display());
                self.replace_document(doc, Some(path));
            }
            Err(e) => self.status = trfmt!("No se pudo abrir {}: {e}", "Could not open {}: {e}", path.display()),
        }
    }

    /// Saves to the current project file, asking for one if there is none.
    /// Returns whether the document is now saved.
    fn save_project(&mut self, ask_path: bool) -> bool {
        self.doc.end_stroke();
        // Two saves must not write the same file at once.
        self.finish_project_save();
        let path = match (&self.path, ask_path) {
            (Some(path), false) => path.clone(),
            _ => {
                let name = self
                    .path
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| trfmt!("dibujo.{PROJECT_EXTENSION}", "drawing.{PROJECT_EXTENSION}"));
                let Some(mut path) = rfd::FileDialog::new()
                    .set_title(tr("Guardar proyecto", "Save project"))
                    .add_filter(tr("Proyecto de SharkPaint", "SharkPaint project"), &[PROJECT_EXTENSION])
                    .set_file_name(name)
                    .save_file()
                else {
                    return false;
                };
                if path.extension().is_none() {
                    path.set_extension(PROJECT_EXTENSION);
                }
                path
            }
        };
        match self.doc.save(&path) {
            Ok(()) => {
                self.status = trfmt!("Guardado: {}", "Saved: {}", path.display());
                self.saved_revision = self.doc.revision();
                self.last_save = std::time::Instant::now();
                self.path = Some(path);
                self.drop_recovery();
                true
            }
            Err(e) => {
                self.status = trfmt!("No se pudo guardar: {e}", "Could not save: {e}");
                false
            }
        }
    }

    /// Runs an action that discards the drawing, asking first if it has unsaved changes.
    fn discarding(&mut self, action: Discarding, ctx: &egui::Context) {
        if self.modified() {
            self.confirm = Some(action);
        } else {
            self.discard_and(action, ctx);
        }
    }

    fn discard_and(&mut self, action: Discarding, ctx: &egui::Context) {
        match action {
            Discarding::New => {
                self.new_dialog = Some(NewCanvasDialog { width: self.doc.width, height: self.doc.height });
            }
            Discarding::Open => {
                let picked = rfd::FileDialog::new()
                    .set_title(tr("Abrir", "Open"))
                    .add_filter(tr("Proyectos y documentos .psd", "Projects and .psd documents"), &[PROJECT_EXTENSION, "psd"])
                    .add_filter(tr("Proyecto de SharkPaint", "SharkPaint project"), &[PROJECT_EXTENSION])
                    .add_filter(tr("Documento .psd", ".psd document"), &["psd"])
                    .pick_file();
                if let Some(path) = picked {
                    self.load_project(path);
                }
            }
            Discarding::Quit => {
                self.allow_close = true;
                self.drop_recovery();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Discarding::Update => self.install_update(ctx),
        }
    }

    /// Asks GitHub for the latest version, in the background. When nobody asked
    /// (`manual` is false: the look at opening), a failure is kept quiet.
    fn look_for_updates(&mut self, ctx: &egui::Context, manual: bool) {
        if let Ok(mut news) = self.news.lock() {
            if matches!(*news, Lookup::Looking | Lookup::Found(_)) {
                return;
            }
            *news = Lookup::Looking;
        }
        let (shared, wake) = (self.news.clone(), ctx.clone());
        std::thread::spawn(move || {
            let found = match update::new_version(&Http::new(), &Server::from_env()) {
                Ok(Some(release)) => Lookup::Found(release),
                Ok(None) => Lookup::UpToDate,
                Err(_) if !manual => Lookup::Idle,
                Err(error) => Lookup::Failed(error),
            };
            if let Ok(mut news) = shared.lock() {
                *news = found;
            }
            wake.request_repaint();
        });
    }

    /// Downloads and checks the installer of `release` in the background.
    fn start_self_update(&mut self, ctx: &egui::Context, release: Release) {
        let report = |state: SelfUpdate| {
            if let Ok(mut shared) = self.self_update.lock() {
                *shared = state;
            }
        };
        let Some(folder) = settings::update_folder() else {
            report(SelfUpdate::Failed(tr("No hay carpeta donde guardar la actualización.", "There is no folder to save the update in.").into()));
            return;
        };
        report(SelfUpdate::Downloading(0, 0));
        self.update_waiting = true;
        let (shared, wake) = (self.self_update.clone(), ctx.clone());
        std::thread::spawn(move || {
            let report = |state: SelfUpdate| {
                if let Ok(mut shared) = shared.lock() {
                    *shared = state;
                }
                wake.request_repaint();
            };
            let mut last = 0;
            let result = update::download_installer(&Http::new(), &Server::from_env(), &release, &folder, |received, total| {
                // About a hundred steps, so the bar moves without repainting for every piece.
                if received == total || received - last >= (total / 100).max(1) {
                    last = received;
                    report(SelfUpdate::Downloading(received, total));
                }
            });
            report(match result {
                Ok(file) => SelfUpdate::Ready(file),
                Err(error) => SelfUpdate::Failed(error),
            });
        });
    }

    /// The installer takes over: SharkPaint closes and the installer opens it
    /// again when it finishes. Only called once the drawing is saved or let go.
    fn install_update(&mut self, ctx: &egui::Context) {
        let Ok(mut state) = self.self_update.lock() else { return };
        let SelfUpdate::Ready(installer) = &*state else { return };
        match update::start_installer(installer) {
            Ok(()) => {
                drop(state);
                self.allow_close = true;
                self.drop_recovery();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Err(error) => {
                *state = SelfUpdate::Failed(error);
                drop(state);
                self.update_open = true;
            }
        }
    }

    /// A word at the end of the menu bar when a new version is out, or on its way.
    fn update_notice(&mut self, ui: &mut egui::Ui) {
        let Some(Lookup::Found(release)) = self.news.lock().ok().map(|news| news.clone()) else { return };
        let state = self.self_update.lock().map(|state| state.clone()).unwrap_or_default();
        let text = match state {
            SelfUpdate::Downloading(received, total) => {
                let percent = (received * 100).checked_div(total).unwrap_or(0);
                trfmt!("Descargando la versión {}… {percent} %", "Downloading version {}… {percent} %", release.version)
            }
            SelfUpdate::Ready(_) => trfmt!("La versión {} está lista para instalar", "Version {} is ready to install", release.version),
            _ => trfmt!("Versión {} disponible", "Version {} available", release.version),
        };
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if widgets::text_button(ui, &text, theme::ACENTO).clicked() {
                self.update_open = true;
            }
        });
    }

    /// The update window: what there is, and the way to get it.
    fn update_window(&mut self, ctx: &egui::Context) {
        let news = self.news.lock().map(|news| news.clone()).unwrap_or_default();
        let state = self.self_update.lock().map(|state| state.clone()).unwrap_or_default();
        // It stayed open through the download: go on without another click. If
        // the drawing has changes, the usual question comes first.
        if self.update_waiting && matches!(state, SelfUpdate::Ready(_)) && self.confirm.is_none() {
            self.update_waiting = false;
            self.update_open = false;
            self.discarding(Discarding::Update, ctx);
            return;
        }
        let current = env!("CARGO_PKG_VERSION");
        let (mut close, mut look, mut download, mut install) = (false, false, None, false);
        let (_, dismissed) = widgets::dialog(ctx, tr("Actualizaciones", "Updates"), |ui| {
            ui.set_width(440.0);
            let note = |ui: &mut egui::Ui, text: &str, color: Color32| {
                ui.add(egui::Label::new(egui::RichText::new(text).color(color)).wrap());
            };
            match &news {
                Lookup::Idle => {
                    note(ui, &trfmt!("Tienes la versión {current}.", "You have version {current}."), theme::TEXTO);
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        look = widgets::button(ui, tr("Buscar ahora", "Look now"), ButtonKind::Primary, true).clicked();
                        close = widgets::button(ui, tr("Cerrar", "Close"), ButtonKind::Plain, true).clicked();
                    });
                }
                Lookup::Looking => {
                    note(ui, tr("Buscando…", "Looking…"), theme::TEXTO);
                    ui.add_space(4.0);
                    widgets::progress(ui, 260.0, None, theme::ACENTO);
                    ui.add_space(6.0);
                    close = widgets::button(ui, tr("Cerrar", "Close"), ButtonKind::Plain, true).clicked();
                }
                Lookup::UpToDate => {
                    note(ui, &trfmt!("SharkPaint está al día: tienes la versión {current}.", "SharkPaint is up to date: you have version {current}."), theme::TEXTO);
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        close = widgets::button(ui, tr("Cerrar", "Close"), ButtonKind::Primary, true).clicked();
                        look = widgets::button(ui, tr("Buscar de nuevo", "Look again"), ButtonKind::Plain, true).clicked();
                    });
                }
                Lookup::Failed(error) => {
                    note(ui, error, theme::ERROR);
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        look = widgets::button(ui, tr("Reintentar", "Try again"), ButtonKind::Primary, true).clicked();
                        close = widgets::button(ui, tr("Cerrar", "Close"), ButtonKind::Plain, true).clicked();
                    });
                }
                Lookup::Found(release) => {
                    widgets::title(ui, &trfmt!("SharkPaint {} ya está disponible", "SharkPaint {} is out", release.version));
                    note(ui, &trfmt!("Tienes la versión {current}.", "You have version {current}."), theme::TEXTO_SECUNDARIO);
                    ui.add_space(4.0);
                    let web = |ui: &mut egui::Ui, kind: ButtonKind| {
                        if widgets::button(ui, tr("Ir a la descarga", "Go to the download"), kind, true).clicked() {
                            ui.ctx().open_url(egui::OpenUrl::new_tab(WEB));
                        }
                    };
                    let whats_new = |ui: &mut egui::Ui| {
                        if widgets::button(ui, tr("Novedades", "What's new"), ButtonKind::Plain, true).clicked() {
                            ui.ctx().open_url(egui::OpenUrl::new_tab(format!("{REPOSITORY}/releases/latest")));
                        }
                    };
                    match &state {
                        _ if !self.installed => {
                            note(
                                ui,
                                tr(
                                    "Esta copia de SharkPaint es portable: descarga la versión nueva desde su página. Tus ajustes y tus pinceles se mantienen.",
                                    "This copy of SharkPaint is portable: get the new version from its page. Your settings and your brushes stay.",
                                ),
                                theme::TEXTO,
                            );
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                web(ui, ButtonKind::Primary);
                                whats_new(ui);
                                close = widgets::button(ui, tr("Ahora no", "Not now"), ButtonKind::Plain, true).clicked();
                            });
                        }
                        SelfUpdate::Idle => {
                            note(
                                ui,
                                tr(
                                    "Se descarga, se instala y SharkPaint vuelve a abrirse. Tus ajustes y tus pinceles se quedan, y antes de cerrar te pregunta si quieres guardar el dibujo.",
                                    "It downloads, installs and SharkPaint opens again. Your settings and your brushes stay, and before closing it asks whether to save the drawing.",
                                ),
                                theme::TEXTO,
                            );
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                if widgets::button(ui, tr("Actualizar", "Update"), ButtonKind::Primary, true).clicked() {
                                    download = Some(release.clone());
                                }
                                whats_new(ui);
                                close = widgets::button(ui, tr("Ahora no", "Not now"), ButtonKind::Plain, true).clicked();
                            });
                        }
                        SelfUpdate::Downloading(received, total) => {
                            let percent = (received * 100).checked_div(*total).unwrap_or(0);
                            note(ui, &trfmt!("Descargando la actualización… {percent} %", "Downloading the update… {percent} %"), theme::TEXTO);
                            ui.add_space(4.0);
                            widgets::progress(ui, 260.0, (*total > 0).then(|| *received as f32 / *total as f32), theme::ACENTO);
                            ui.add_space(4.0);
                            note(
                                ui,
                                tr(
                                    "Si quieres seguir dibujando mientras tanto, cierra esta ventana: el aviso de arriba te dirá cuándo está lista.",
                                    "To go on drawing meanwhile, close this window: the notice at the top will tell you when it is ready.",
                                ),
                                theme::TEXTO_SECUNDARIO,
                            );
                            ui.add_space(6.0);
                            close = widgets::button(ui, tr("Seguir dibujando", "Go on drawing"), ButtonKind::Plain, true).clicked();
                        }
                        SelfUpdate::Ready(_) => {
                            note(
                                ui,
                                tr(
                                    "La actualización está lista. SharkPaint se cierra para instalarla y vuelve a abrirse; antes te pregunta si quieres guardar el dibujo.",
                                    "The update is ready. SharkPaint closes to install it and opens again; first it asks whether to save the drawing.",
                                ),
                                theme::TEXTO,
                            );
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                install = widgets::button(ui, tr("Instalar y reiniciar", "Install and restart"), ButtonKind::Primary, true).clicked();
                                close = widgets::button(ui, tr("Más tarde", "Later"), ButtonKind::Plain, true).clicked();
                            });
                        }
                        SelfUpdate::Failed(error) => {
                            note(ui, error, theme::ERROR);
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                if widgets::button(ui, tr("Reintentar", "Try again"), ButtonKind::Primary, true).clicked() {
                                    download = Some(release.clone());
                                }
                                web(ui, ButtonKind::Plain);
                                close = widgets::button(ui, tr("Cerrar", "Close"), ButtonKind::Plain, true).clicked();
                            });
                        }
                    }
                }
            }
        });
        if look {
            self.look_for_updates(ctx, true);
        }
        if let Some(release) = download {
            self.start_self_update(ctx, release);
        }
        if close || dismissed {
            self.update_open = false;
            // Closed on purpose: the download goes on, but nothing installs by itself.
            self.update_waiting = false;
        }
        if install {
            self.update_open = false;
            self.discarding(Discarding::Update, ctx);
        }
    }

    fn confirm_window(&mut self, ctx: &egui::Context) {
        let Some(action) = self.confirm else { return };
        let mut choice = None;
        let (_, dismissed) = widgets::dialog(ctx, tr("Cambios sin guardar", "Unsaved changes"), |ui| {
                ui.label(tr("El dibujo tiene cambios sin guardar. ¿Quieres guardarlos antes de continuar?", "The drawing has unsaved changes. Do you want to save them before going on?"));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if widgets::button(ui, tr("Guardar", "Save"), ButtonKind::Primary, true).clicked() {
                        choice = Some(0);
                    }
                    if widgets::button(ui, tr("No guardar", "Don't save"), ButtonKind::Plain, true).clicked() {
                        choice = Some(1);
                    }
                    if widgets::button(ui, tr("Cancelar", "Cancel"), ButtonKind::Plain, true).clicked() {
                        choice = Some(2);
                    }
                });
        });
        if dismissed && choice.is_none() {
            choice = Some(2);
        }
        match choice {
            Some(0) => {
                self.confirm = None;
                if self.save_project(false) {
                    self.discard_and(action, ctx);
                }
            }
            Some(1) => {
                self.confirm = None;
                self.discard_and(action, ctx);
            }
            Some(2) => self.confirm = None,
            _ => {}
        }
    }

    fn update_window_title(&mut self, ctx: &egui::Context) {
        let name = self
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| tr("Sin título", "Untitled").to_owned());
        let mark = if self.modified() { "*" } else { "" };
        let title = format!("{name}{mark} — SharkPaint");
        if title != self.window_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.window_title = title;
        }
    }

    fn doc_size(&self) -> Vec2 {
        Vec2::new(self.doc.width as f32, self.doc.height as f32)
    }

    /// The layer or group in hand in the layer list.
    fn in_hand(&self) -> Pick {
        match self.active_group {
            Some(id) => Pick::Group(id),
            None => Pick::Layer(self.doc.active().id),
        }
    }

    /// How many things are picked together in the layer list; one when only
    /// the layer or group in hand is.
    fn picked_count(&self) -> usize {
        (self.picked_layers.len() + self.picked_groups.len()).max(1)
    }

    /// A group, or several rows picked together, is what is chosen in the
    /// layer list, rather than a single layer.
    fn several(&self) -> bool {
        self.active_group.is_some() || self.picked_count() > 1
    }

    /// The layers that moving, transforming and flipping act on, by id: the
    /// layer in hand, or every layer of the group in hand and of whatever is
    /// picked together, at any depth.
    fn reach(&self) -> Vec<u64> {
        let (layers, groups) = self.picks();
        let within = |layer: &sharkpaint::engine::Layer| {
            layers.contains(&layer.id) || self.doc.group_chain(layer.group).iter().any(|id| groups.contains(id))
        };
        self.doc.layers().iter().filter(|layer| within(layer)).map(|layer| layer.id).collect()
    }

    /// What `reach` covers, in words, for the texts that name it.
    fn reach_name(&self) -> &'static str {
        if self.picked_count() > 1 {
            tr("las capas elegidas", "the chosen layers")
        } else if self.active_group.is_some() {
            tr("el grupo", "the group")
        } else {
            tr("la capa", "the layer")
        }
    }

    /// Why these layers cannot be transformed or flipped, if they cannot:
    /// one of them is text, or has a mask.
    fn fixed_notice(&self, reach: &[u64]) -> Option<String> {
        let layer = self.doc.fixed_among(reach)?;
        let name = &layer.props.name;
        Some(if layer.text.is_some() {
            trfmt!(
                "«{name}» es una capa de texto: conviértela en imagen (menú Capa) para transformarla o voltearla.",
                "“{name}” is a text layer: convert it to an image (Layer menu) to transform or flip it."
            )
        } else {
            trfmt!(
                "«{name}» tiene una máscara: aplícala o elimínala (menú Capa → Máscara) para transformarla o voltearla.",
                "“{name}” has a mask: apply it or delete it (Layer → Mask menu) to transform or flip it."
            )
        })
    }

    fn is_picked(&self, pick: Pick) -> bool {
        match pick {
            Pick::Layer(id) => self.picked_layers.contains(&id),
            Pick::Group(id) => self.picked_groups.contains(&id),
        }
    }

    /// Everything chosen in the layer list, as layer ids and group ids: the
    /// things picked together, or else just the one in hand.
    fn picks(&self) -> (Vec<u64>, Vec<u64>) {
        if self.picked_count() > 1 {
            return (self.picked_layers.clone(), self.picked_groups.clone());
        }
        match self.in_hand() {
            Pick::Layer(id) => (vec![id], Vec::new()),
            Pick::Group(id) => (Vec::new(), vec![id]),
        }
    }

    fn clear_picks(&mut self) {
        self.picked_layers.clear();
        self.picked_groups.clear();
    }

    /// Takes a layer or group in hand: its settings are the ones shown.
    fn take_in_hand(&mut self, pick: Pick) {
        match pick {
            Pick::Group(id) => self.active_group = Some(id),
            Pick::Layer(id) => {
                if let Some(index) = self.doc.layers().iter().position(|layer| layer.id == id) {
                    self.doc.set_active_layer(index);
                    self.active_group = None;
                    self.mask_editing = false;
                }
            }
        }
    }

    /// Adds a row of the layer list to what is picked, or lets go of it
    /// (Ctrl + click).
    fn toggle_pick(&mut self, pick: Pick) {
        let in_hand = self.in_hand();
        if self.picked_count() < 2 {
            // Start from what was in hand.
            (self.picked_layers, self.picked_groups) = self.picks();
        }
        let (list, id) = match pick {
            Pick::Layer(id) => (&mut self.picked_layers, id),
            Pick::Group(id) => (&mut self.picked_groups, id),
        };
        let added = match list.iter().position(|picked| *picked == id) {
            Some(at) => {
                list.remove(at);
                false
            }
            None => {
                list.push(id);
                true
            }
        };
        if added {
            self.take_in_hand(pick);
        } else if pick == in_hand {
            // The one in hand was let go: another of those picked takes over.
            let other = self.picked_layers.last().map(|id| Pick::Layer(*id)).or(self.picked_groups.last().map(|id| Pick::Group(*id)));
            if let Some(other) = other {
                self.take_in_hand(other);
            }
        }
        if self.picked_count() < 2 {
            self.clear_picks();
        }
    }

    /// Puts what is chosen in the layer list in a new group: everything
    /// picked together, or the group or layer in hand.
    fn group_picked(&mut self) {
        let made = if self.picked_count() > 1 {
            let (layers, groups) = self.picks();
            self.doc.group_together(&layers, &groups)
        } else {
            // With a group in hand, the new group goes around it.
            match self.active_group.filter(|id| self.doc.group(*id).is_some()) {
                Some(id) => self.doc.group_group(id),
                None => self.doc.group_active_layer(),
            }
        };
        if let Some(id) = made {
            self.clear_picks();
            self.active_group = Some(id);
        }
    }

    /// Copies what is chosen in the layer list: the layer or the whole group
    /// in hand, or everything picked together. The copies are what is chosen
    /// afterwards.
    fn duplicate_picked(&mut self) {
        let in_hand = self.in_hand();
        let (layers, groups) = self.picks();
        let Some((layers, groups)) = self.doc.duplicate_together(&layers, &groups) else { return };
        self.clear_picks();
        // The copy of what was in hand is in hand now.
        match in_hand {
            Pick::Group(id) => self.active_group = groups.iter().find(|(from, _)| *from == id).map(|(_, copy)| *copy),
            Pick::Layer(_) => self.active_group = None,
        }
        if layers.len() + groups.len() > 1 {
            self.picked_layers = layers.iter().map(|(_, copy)| *copy).collect();
            self.picked_groups = groups.iter().map(|(_, copy)| *copy).collect();
            if !self.is_picked(self.in_hand()) {
                // What was in hand travelled inside a group: take any of the copies.
                let any = self.picked_groups.first().map(|id| Pick::Group(*id)).or(self.picked_layers.first().map(|id| Pick::Layer(*id)));
                if let Some(pick) = any {
                    self.take_in_hand(pick);
                }
            }
        }
    }

    /// Makes one layer of what is chosen in the layer list: everything picked
    /// together or the group in hand; with a single layer, of it and the
    /// layer beneath.
    fn merge_picked(&mut self) {
        if self.picked_count() < 2 && self.active_group.is_none() {
            self.doc.merge_down();
            return;
        }
        let (layers, groups) = self.picks();
        if self.doc.merge_together(&layers, &groups).is_some() {
            self.clear_picks();
            self.active_group = None;
            self.mask_editing = false;
        } else {
            self.status = tr("No hay nada que combinar: elige al menos dos capas o un grupo.", "There is nothing to merge: choose at least two layers or a group.").into();
        }
    }

    /// Deletes what is chosen in the layer list: everything picked together,
    /// or the active layer.
    fn delete_picked(&mut self) {
        if self.picked_count() > 1 {
            let (layers, groups) = self.picks();
            if self.doc.delete_together(&layers, &groups) {
                self.clear_picks();
                self.active_group = None;
            } else {
                self.status = tr("No se puede eliminar todo: tiene que quedar al menos una capa.", "Not everything can be deleted: at least one layer has to stay.").into();
            }
        } else {
            self.doc.delete_layer();
        }
    }

    fn active_brush(&mut self) -> &mut BrushSettings {
        match self.tool {
            Tool::Borrador => &mut self.eraser,
            Tool::Difuminar => &mut self.smudge,
            _ => &mut self.brush,
        }
    }

    fn keyboard_commands(&mut self, ctx: &egui::Context, commands: &mut Vec<Command>) {
        if ctx.text_edit_focused() {
            return;
        }
        ctx.input_mut(|i| {
            let cmd = egui::Modifiers::COMMAND;
            let none = egui::Modifiers::NONE;
            let mut hit = |mods, key| i.consume_key(mods, key);
            if hit(cmd | egui::Modifiers::SHIFT, Key::Z) || hit(cmd, Key::Y) {
                commands.push(Command::Redo);
            }
            if hit(cmd, Key::Z) {
                commands.push(Command::Undo);
            }
            if hit(cmd | egui::Modifiers::SHIFT, Key::S) {
                commands.push(Command::SaveAs);
            }
            if hit(cmd, Key::S) {
                commands.push(Command::Save);
            }
            if hit(cmd, Key::O) {
                commands.push(Command::Open);
            }
            if hit(cmd, Key::E) {
                commands.push(Command::ExportPng);
            }
            if hit(cmd | egui::Modifiers::SHIFT, Key::N) {
                commands.push(Command::LayerAdd);
            }
            if hit(cmd, Key::N) {
                commands.push(Command::NewDialog);
            }
            if hit(cmd, Key::J) {
                commands.push(Command::LayerDuplicate);
            }
            if hit(cmd, Key::A) {
                commands.push(Command::SelectAll);
            }
            if hit(cmd, Key::D) {
                commands.push(Command::Deselect);
            }
            if hit(cmd | egui::Modifiers::SHIFT, Key::I) {
                commands.push(Command::InvertSelection);
            }
            if hit(none, Key::Delete) {
                commands.push(Command::DeleteSelected);
            }
            if hit(cmd, Key::Num0) {
                commands.push(Command::Fit);
            }
            if hit(cmd, Key::Num1) {
                commands.push(Command::ActualSize);
            }
            if hit(cmd, Key::Plus) || hit(cmd, Key::Equals) {
                commands.push(Command::Zoom(1.25));
            }
            if hit(cmd, Key::Minus) {
                commands.push(Command::Zoom(0.8));
            }
            if hit(none, Key::Num4) {
                commands.push(Command::Rotate(-15.0));
            }
            if hit(none, Key::Num6) {
                commands.push(Command::Rotate(15.0));
            }
            if hit(none, Key::Num5) {
                commands.push(Command::ResetRotation);
            }
            if hit(none, Key::F) {
                commands.push(Command::Flip);
            }
            if self.tool == Tool::Transformar && self.xform.is_some() {
                if hit(none, Key::Enter) {
                    commands.push(Command::FinishTransform(true));
                }
                if hit(none, Key::Escape) {
                    commands.push(Command::FinishTransform(false));
                }
            }
            if hit(none, Key::F11) {
                commands.push(Command::Fullscreen);
            }
            if hit(none, Key::F5) {
                commands.push(Command::ToggleBrushWindow);
            }
            if hit(none, Key::F6) {
                commands.push(Command::ToggleReferences);
            }
            if hit(none, Key::F7) {
                commands.push(Command::ToggleNavigator);
            }
            for (slot, (tool, ..)) in Tool::ALL.iter().enumerate() {
                if hit(none, self.tool_keys[slot]) {
                    self.tool = *tool;
                }
            }
            let brush = match self.tool {
                Tool::Borrador => &mut self.eraser,
                Tool::Difuminar => &mut self.smudge,
                _ => &mut self.brush,
            };
            if hit(none, Key::OpenBracket) {
                brush.size = (brush.size / 1.15).max(1.0);
            }
            if hit(none, Key::CloseBracket) {
                brush.size = (brush.size * 1.15 + 0.5).min(MAX_BRUSH_SIZE);
            }
        });
    }

    fn menu_bar(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        egui::MenuBar::new().ui(ui, |ui| {
            // The mark and the name, as at the head of every Shark application.
            let logo = egui::Image::from_bytes("bytes://marca/sharkpaint.svg", include_bytes!("../assets/icons/sharkpaint.svg").as_slice());
            ui.add(logo.fit_to_exact_size(Vec2::splat(22.0)));
            ui.label(egui::RichText::new("SharkPaint").font(theme::bold(15.0)).color(theme::TEXTO));
            ui.add_space(6.0);
            ui.menu_button(tr("Archivo", "File"), |ui| {
                if ui.add(egui::Button::new(tr("Nuevo lienzo…", "New canvas…")).shortcut_text("Ctrl+N")).clicked() {
                    commands.push(Command::NewDialog);
                }
                if ui.add(egui::Button::new(tr("Abrir…", "Open…")).shortcut_text("Ctrl+O")).clicked() {
                    commands.push(Command::Open);
                }
                ui.separator();
                if ui.add(egui::Button::new(tr("Guardar", "Save")).shortcut_text("Ctrl+S")).clicked() {
                    commands.push(Command::Save);
                }
                if ui.add(egui::Button::new(tr("Guardar como…", "Save as…")).shortcut_text(tr("Ctrl+Mayús+S", "Ctrl+Shift+S"))).clicked() {
                    commands.push(Command::SaveAs);
                }
                if ui.button(tr("Insertar imagen…", "Insert image…")).clicked() {
                    commands.push(Command::InsertImage);
                }
                if ui.add(egui::Button::new(tr("Exportar PNG…", "Export PNG…")).shortcut_text("Ctrl+E")).clicked() {
                    commands.push(Command::ExportPng);
                }
                if ui.button(tr("Exportar PSD…", "Export PSD…")).on_hover_text(tr("Documento .psd, con capas y grupos", ".psd document, with layers and groups")).clicked() {
                    commands.push(Command::ExportPsd);
                }
                ui.separator();
                if ui.button(tr("Salir", "Quit")).clicked() {
                    commands.push(Command::Quit);
                }
            });
            ui.menu_button(tr("Editar", "Edit"), |ui| {
                let undo = egui::Button::new(tr("Deshacer", "Undo")).shortcut_text("Ctrl+Z");
                if ui.add_enabled(self.doc.can_undo(), undo).clicked() {
                    commands.push(Command::Undo);
                }
                let redo = egui::Button::new(tr("Rehacer", "Redo")).shortcut_text(tr("Ctrl+Mayús+Z", "Ctrl+Shift+Z"));
                if ui.add_enabled(self.doc.can_redo(), redo).clicked() {
                    commands.push(Command::Redo);
                }
                ui.separator();
                if ui.button(tr("Preferencias…", "Preferences…")).clicked() {
                    commands.push(Command::Preferences);
                }
                ui.separator();
                if ui.add(egui::Button::new(tr("Cortar", "Cut")).shortcut_text("Ctrl+X")).clicked() {
                    commands.push(Command::Copy(true));
                }
                if ui.add(egui::Button::new(tr("Copiar", "Copy")).shortcut_text("Ctrl+C")).clicked() {
                    commands.push(Command::Copy(false));
                }
                if ui.add(egui::Button::new(tr("Pegar", "Paste")).shortcut_text("Ctrl+V")).clicked() {
                    commands.push(Command::PasteImage);
                }
            });
            ui.menu_button(tr("Lienzo", "Canvas"), |ui| {
                if ui.button(tr("Tamaño del lienzo…", "Canvas size…")).on_hover_text(tr("Añade o quita espacio alrededor del dibujo", "Adds or removes space around the drawing")).clicked() {
                    commands.push(Command::CanvasSize(false));
                }
                if ui.button(tr("Redimensionar imagen…", "Resize image…")).on_hover_text(tr("Agranda o reduce el dibujo entero", "Enlarges or shrinks the whole drawing")).clicked() {
                    commands.push(Command::CanvasSize(true));
                }
                let crop = egui::Button::new(tr("Recortar a la selección", "Crop to the selection"));
                if ui.add_enabled(self.doc.selection().is_some(), crop).clicked() {
                    commands.push(Command::CropToSelection);
                }
                ui.separator();
                if ui.button(tr("Voltear lienzo horizontalmente", "Flip canvas horizontally")).on_hover_text(tr("Todas las capas a la vez", "All layers at once")).clicked() {
                    commands.push(Command::FlipCanvas(true));
                }
                if ui.button(tr("Voltear lienzo verticalmente", "Flip canvas vertically")).on_hover_text(tr("Todas las capas a la vez", "All layers at once")).clicked() {
                    commands.push(Command::FlipCanvas(false));
                }
            });
            ui.menu_button(tr("Capa", "Layer"), |ui| {
                let many = self.doc.layers().len() > 1;
                let active = self.doc.active_layer();
                if ui.add(egui::Button::new(tr("Nueva capa", "New layer")).shortcut_text(tr("Ctrl+Mayús+N", "Ctrl+Shift+N"))).clicked() {
                    commands.push(Command::LayerAdd);
                }
                // These two act on everything picked in the layer list, or on the group in hand.
                let picked = self.picked_count() > 1;
                let group = self.active_group.is_some();
                let label = if picked { tr("Duplicar lo seleccionado", "Duplicate the selection") } else if group { tr("Duplicar el grupo", "Duplicate group") } else { tr("Duplicar capa", "Duplicate layer") };
                if ui.add(egui::Button::new(label).shortcut_text("Ctrl+J")).clicked() {
                    commands.push(Command::LayerDuplicate);
                }
                let label = if picked {
                    tr("Combinar lo seleccionado en una capa", "Merge the selection into one layer")
                } else if group {
                    tr("Combinar el grupo en una capa", "Merge the group into one layer")
                } else {
                    tr("Combinar con la capa inferior", "Merge with the layer below")
                };
                if ui.add_enabled(picked || group || active > 0, egui::Button::new(label)).clicked() {
                    commands.push(Command::LayerMerge);
                }
                let rasterize = egui::Button::new(tr("Convertir texto en imagen", "Convert text to image"));
                if ui
                    .add_enabled(self.doc.active_is_text(), rasterize)
                    .on_hover_text(tr("La capa de texto pasa a ser una capa normal", "The text layer becomes a normal layer"))
                    .clicked()
                {
                    commands.push(Command::RasterizeText);
                }
                ui.menu_button(tr("Máscara", "Mask"), |ui| {
                    let mask = self.doc.active().mask.as_ref().map(|mask| mask.props.visible);
                    let add = if self.doc.selection().is_some() { tr("Añadir desde la selección", "Add from the selection") } else { tr("Añadir", "Add") };
                    if ui.add_enabled(mask.is_none(), egui::Button::new(add)).clicked() {
                        commands.push(Command::MaskAdd);
                    }
                    let toggle = if mask == Some(false) { tr("Activar", "Enable") } else { tr("Desactivar", "Disable") };
                    if ui.add_enabled(mask.is_some(), egui::Button::new(toggle)).clicked() {
                        commands.push(Command::MaskToggle);
                    }
                    if ui.add_enabled(mask.is_some(), egui::Button::new(tr("Invertir", "Invert"))).clicked() {
                        commands.push(Command::MaskInvert);
                    }
                    if ui
                        .add_enabled(mask.is_some(), egui::Button::new(tr("Aplicar", "Apply")))
                        .on_hover_text(tr("Borra de la capa lo que la máscara oculta y quita la máscara", "Erases from the layer what the mask hides and removes the mask"))
                        .clicked()
                    {
                        commands.push(Command::MaskApply);
                    }
                    if ui
                        .add_enabled(mask.is_some(), egui::Button::new(tr("Eliminar", "Delete")))
                        .on_hover_text(tr("Quita la máscara; la capa vuelve a verse entera", "Removes the mask; the whole layer shows again"))
                        .clicked()
                    {
                        commands.push(Command::MaskRemove);
                    }
                });
                ui.separator();
                if ui.add_enabled(active + 1 < self.doc.layers().len(), egui::Button::new(tr("Subir", "Move up"))).clicked() {
                    commands.push(Command::LayerMove(true));
                }
                if ui.add_enabled(active > 0, egui::Button::new(tr("Bajar", "Move down"))).clicked() {
                    commands.push(Command::LayerMove(false));
                }
                ui.separator();
                if ui.button(tr("Voltear horizontalmente", "Flip horizontally")).clicked() {
                    commands.push(Command::FlipContents(true));
                }
                if ui.button(tr("Voltear verticalmente", "Flip vertically")).clicked() {
                    commands.push(Command::FlipContents(false));
                }
                ui.separator();
                let paper = if self.doc.paper_visible { tr("Ocultar el fondo (transparente)", "Hide the background (transparent)") } else { tr("Mostrar el fondo", "Show the background") };
                if ui
                    .button(paper)
                    .on_hover_text(tr("Sin fondo, el dibujo es transparente donde no hay nada pintado, también al exportarlo en PNG", "Without a background, the drawing is transparent where nothing is painted, in what you export as PNG too"))
                    .clicked()
                {
                    commands.push(Command::TogglePaper);
                }
                ui.separator();
                if ui.button(tr("Limpiar capa", "Clear layer")).clicked() {
                    commands.push(Command::ClearLayer);
                }
                if ui.add_enabled(many, egui::Button::new(tr("Eliminar capa", "Delete layer"))).clicked() {
                    commands.push(Command::LayerDelete);
                }
            });
            ui.menu_button(tr("Selección", "Selection"), |ui| {
                let selected = self.doc.selection().is_some();
                if ui.add(egui::Button::new(tr("Seleccionar todo", "Select all")).shortcut_text("Ctrl+A")).clicked() {
                    commands.push(Command::SelectAll);
                }
                if ui.add_enabled(selected, egui::Button::new(tr("Deseleccionar", "Deselect")).shortcut_text("Ctrl+D")).clicked() {
                    commands.push(Command::Deselect);
                }
                if ui.add(egui::Button::new(tr("Invertir selección", "Invert selection")).shortcut_text(tr("Ctrl+Mayús+I", "Ctrl+Shift+I"))).clicked() {
                    commands.push(Command::InvertSelection);
                }
                ui.separator();
                if ui.add_enabled(selected, egui::Button::new(tr("Borrar lo seleccionado", "Erase the selection")).shortcut_text(tr("Supr", "Del"))).clicked() {
                    commands.push(Command::DeleteSelected);
                }
                ui.separator();
                let what = if selected { tr("la selección", "the selection") } else { self.reach_name() };
                if ui.button(trfmt!("Voltear {what} horizontalmente", "Flip {what} horizontally")).clicked() {
                    commands.push(Command::FlipContents(true));
                }
                if ui.button(trfmt!("Voltear {what} verticalmente", "Flip {what} vertically")).clicked() {
                    commands.push(Command::FlipContents(false));
                }
            });
            ui.menu_button(tr("Ver", "View"), |ui| {
                let item = |ui: &mut egui::Ui, text: &str, key: &str| {
                    ui.add(egui::Button::new(text).shortcut_text(key)).clicked()
                };
                if item(ui, tr("Ajustar a la ventana", "Fit to window"), "Ctrl+0") {
                    commands.push(Command::Fit);
                }
                if item(ui, tr("Tamaño real (100 %)", "Actual size (100 %)"), "Ctrl+1") {
                    commands.push(Command::ActualSize);
                }
                if item(ui, tr("Acercar", "Zoom in"), "Ctrl++") {
                    commands.push(Command::Zoom(1.25));
                }
                if item(ui, tr("Alejar", "Zoom out"), "Ctrl+-") {
                    commands.push(Command::Zoom(0.8));
                }
                ui.separator();
                if item(ui, tr("Rotar a la izquierda", "Rotate left"), "4") {
                    commands.push(Command::Rotate(-15.0));
                }
                if item(ui, tr("Rotar a la derecha", "Rotate right"), "6") {
                    commands.push(Command::Rotate(15.0));
                }
                if item(ui, tr("Restablecer rotación", "Reset rotation"), "5") {
                    commands.push(Command::ResetRotation);
                }
                if item(ui, tr("Voltear horizontalmente", "Flip horizontally"), "F") {
                    commands.push(Command::Flip);
                }
                if ui.button(tr("Voltear verticalmente", "Flip vertically")).on_hover_text(tr("Solo la vista; el dibujo no cambia", "Only the view; the drawing does not change")).clicked() {
                    commands.push(Command::FlipViewVertical);
                }
                ui.separator();
                if item(ui, tr("Ajustes del pincel", "Brush settings"), "F5") {
                    commands.push(Command::ToggleBrushWindow);
                }
                if item(ui, tr("Referencias", "References"), "F6") {
                    commands.push(Command::ToggleReferences);
                }
                if item(ui, tr("Navegador", "Navigator"), "F7") {
                    commands.push(Command::ToggleNavigator);
                }
                if item(ui, tr("Pantalla completa", "Full screen"), "F11") {
                    commands.push(Command::Fullscreen);
                }
            });
            ui.menu_button(tr("Simetría", "Symmetry"), |ui| {
                if ui
                    .add(egui::Button::new(tr("Activa", "On")).selected(self.symmetry))
                    .on_hover_text(tr("Los trazos del pincel y del borrador se repiten en espejo", "Brush and eraser strokes are mirrored"))
                    .clicked()
                {
                    commands.push(Command::ToggleSymmetry);
                }
                ui.separator();
                let both = (self.symmetry_vertical, self.symmetry_horizontal);
                for (axes, name, tip) in [
                    ((true, false), tr("Eje vertical", "Vertical axis"), tr("Espejo de izquierda a derecha", "Mirror from left to right")),
                    ((false, true), tr("Eje horizontal", "Horizontal axis"), tr("Espejo de arriba abajo", "Mirror from top to bottom")),
                    ((true, true), tr("Los dos ejes", "Both axes"), tr("Cuatro copias de cada trazo", "Four copies of each stroke")),
                ] {
                    if ui.add(egui::Button::new(name).selected(self.symmetry && both == axes)).on_hover_text(tip).clicked() {
                        (self.symmetry_vertical, self.symmetry_horizontal) = axes;
                        self.symmetry = true;
                    }
                }
                ui.separator();
                if ui
                    .button(tr("Colocar ejes", "Place axes"))
                    .on_hover_text(tr("Después, haz clic o arrastra sobre el lienzo para ponerlos donde quieras", "Then click or drag on the canvas to put them where you want"))
                    .clicked()
                {
                    self.symmetry = true;
                    self.symmetry_placing = true;
                    self.status = tr("Simetría: haz clic o arrastra sobre el lienzo para colocar los ejes.", "Symmetry: click or drag on the canvas to place the axes.").into();
                }
                if ui.button(tr("Centrar en el lienzo", "Centre on the canvas")).clicked() {
                    self.symmetry_center = None;
                    self.symmetry_placing = false;
                }
            });
            ui.menu_button(tr("Ayuda", "Help"), |ui| {
                if ui.button(tr("Acerca de SharkPaint…", "About SharkPaint…")).clicked() {
                    ui.close();
                    self.about_open = true;
                }
                if ui.button(tr("Buscar actualizaciones…", "Look for updates…")).clicked() {
                    ui.close();
                    self.update_open = true;
                    self.look_for_updates(ui.ctx(), true);
                }
                ui.separator();
                ui.label(tr("Atajos del lienzo", "Canvas shortcuts"));
                ui.separator();
                egui::Grid::new("atajos").num_columns(2).show(ui, |ui| {
                    for (keys, what) in [
                        (tr("Herramientas", "Tools"), tr("Ver y cambiar en Editar → Preferencias", "See and change them in Edit → Preferences")),
                        (tr("Intro / Esc", "Enter / Esc"), tr("Aplicar / cancelar la transformación", "Apply / cancel the transformation")),
                        ("Ctrl+A / Ctrl+D", tr("Seleccionar todo / Deseleccionar", "Select all / Deselect")),
                        (tr("Supr", "Del"), tr("Borrar lo seleccionado", "Erase the selection")),
                        ("[ / ]", tr("Tamaño del pincel", "Brush size")),
                        ("F5", tr("Mostrar u ocultar los ajustes del pincel", "Show or hide the brush settings")),
                        ("F6", tr("Mostrar u ocultar las referencias", "Show or hide the references")),
                        (tr("Alt + clic", "Alt + click"), tr("Tomar color del lienzo", "Pick a colour from the canvas")),
                        (tr("M + arrastrar", "M + drag"), tr("Mover el lienzo", "Move the canvas")),
                        (tr("Espacio + arrastrar", "Space + drag"), tr("Mover el lienzo", "Move the canvas")),
                        (tr("Botón central", "Middle button"), tr("Mover el lienzo", "Move the canvas")),
                        (tr("Rueda del ratón", "Mouse wheel"), "Zoom"),
                        (tr("R + arrastrar", "R + drag"), tr("Rotar el lienzo", "Rotate the canvas")),
                        ("F", tr("Voltear horizontalmente", "Flip horizontally")),
                        (tr("Dos dedos", "Two fingers"), tr("Mover, rotar y hacer zoom", "Move, rotate and zoom")),
                    ] {
                        ui.label(keys);
                        ui.label(what);
                        ui.end_row();
                    }
                });
            });
            self.update_notice(ui);
        });
    }

    /// The narrow tool bar: one icon per tool. Clicking the tool that is already
    /// selected shows or hides its settings window.
    /// The panel on the right: colour (or the navigator) above, layers below.
    /// It fits the height there is: the colour picker gives way first, and
    /// on a very low screen the whole panel scrolls, so nothing is out of reach.
    fn side_panel(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        /// The least the layer list is given: two rows and a half.
        const LIST: f32 = ROW_HEIGHT * 2.5;
        /// The colour picker at its smallest and largest.
        const PICKER: (f32, f32) = (88.0, 230.0);
        let gap = theme::MARGEN as f32;
        let room = ui.available_height();
        let (color_rest, layers_fixed) = self.side_heights;
        let picking = !self.fold_color && !self.nav_open;
        // What is left for the picker once everything else has its place.
        let spare = room - color_rest - gap - layers_fixed - LIST;
        let widest = (ui.available_width() - 2.0 * gap - 8.0).max(PICKER.0);
        let side = spare.clamp(PICKER.0, PICKER.1).min(widest);
        let cramped = if picking { spare < PICKER.0 } else { spare < 0.0 };

        let mut contents = |ui: &mut egui::Ui| {
            ui.spacing_mut().item_spacing.y = gap;
            let color = widgets::card().show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    // A tab brings its panel back if it was folded away.
                    if widgets::tab(ui, tr("Color", "Colour"), !self.nav_open && !self.fold_color).clicked() {
                        self.nav_open = false;
                        self.fold_color = false;
                    }
                    let navigator = widgets::tab(ui, tr("Navegador", "Navigator"), self.nav_open && !self.fold_color);
                    if navigator.on_hover_text(tr("Vista del lienzo completo (F7)", "View of the whole canvas (F7)")).clicked() {
                        self.nav_open = true;
                        self.fold_color = false;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let mut open = !self.fold_color;
                        widgets::fold_arrow(ui, &mut open, tr("este panel", "this panel"));
                        self.fold_color = !open;
                    });
                });
                match (self.fold_color, self.nav_open) {
                    (true, _) => {}
                    (false, true) => self.navigator_panel(ui, commands),
                    (false, false) => self.color_panel(ui, side),
                }
            });
            let layers = widgets::card().show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.set_width(ui.available_width());
                if !cramped {
                    ui.set_min_height(ui.available_height());
                }
                self.layers_panel(ui, commands, cramped.then_some(LIST));
            });
            // Measured for the next frame: what each card needs besides its
            // picker and its list.
            let color_rest = color.response.rect.height() - if picking { side } else { 0.0 };
            let layers_fixed = self.list_top - layers.response.rect.top() + gap;
            if (color_rest - self.side_heights.0).abs() > 0.5 || (layers_fixed - self.side_heights.1).abs() > 0.5 {
                self.side_heights = (color_rest, layers_fixed);
                ui.ctx().request_repaint();
            }
        };
        if cramped {
            let width = ui.available_width();
            egui::ScrollArea::vertical().id_salt("panel_lateral").max_width(width).auto_shrink([false, false]).show(ui, contents);
        } else {
            contents(ui);
        }
    }

    fn tool_bar(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        ui.spacing_mut().item_spacing.y = 4.0;
        for (slot, (tool, ..)) in Tool::ALL.into_iter().enumerate() {
            let label = tool.name();
            let tip = trfmt!("{label} ({})\nClic de nuevo: ajustes", "{label} ({})\nClick again: settings", self.tool_keys[slot].name());
            if widgets::icon_button(ui, tool.icon(), TOOL_BUTTON, self.tool == tool).on_hover_text(tip).clicked() {
                if self.tool == tool {
                    commands.push(Command::ToggleBrushWindow);
                } else {
                    self.tool = tool;
                }
            }
        }
        ui.separator();
        if widgets::icon_button(ui, "ajustes", TOOL_BUTTON, self.brush_window_open).on_hover_text(tr("Ajustes del pincel (F5)", "Brush settings (F5)")).clicked() {
            commands.push(Command::ToggleBrushWindow);
        }
        if widgets::icon_button(ui, "imagen", TOOL_BUTTON, self.refs_open).on_hover_text(tr("Referencias (F6)", "References (F6)")).clicked() {
            commands.push(Command::ToggleReferences);
        }
        ui.separator();
        for (name, enabled, tip, command) in [
            ("deshacer", self.doc.can_undo(), tr("Deshacer (Ctrl+Z)", "Undo (Ctrl+Z)"), Command::Undo),
            ("rehacer", self.doc.can_redo(), tr("Rehacer (Ctrl+Mayús+Z)", "Redo (Ctrl+Shift+Z)"), Command::Redo),
        ] {
            let button = ui.add_enabled_ui(enabled, |ui| widgets::icon_button(ui, name, TOOL_BUTTON, false)).inner;
            if button.on_hover_text(tip).on_disabled_hover_text(tip).clicked() {
                commands.push(command);
            }
        }
    }

    /// Adds an image to the reference panel, shrunk if it is very large.
    fn add_reference(&mut self, name: &str, width: usize, height: usize, rgba: Vec<u8>) {
        if width == 0 || height == 0 || rgba.len() != width * height * 4 {
            self.status = tr("La imagen no se pudo leer.", "The image could not be read.").into();
            return;
        }
        let (mut width, mut height, mut rgba) = (width as u32, height as u32, rgba);
        let largest = width.max(height);
        if largest > MAX_REFERENCE_SIDE {
            let scale = MAX_REFERENCE_SIDE as f64 / largest as f64;
            let (w, h) = (((width as f64 * scale) as u32).max(1), ((height as f64 * scale) as u32).max(1));
            let Some(source) = image::RgbaImage::from_raw(width, height, rgba) else { return };
            rgba = image::imageops::resize(&source, w, h, image::imageops::FilterType::Triangle).into_raw();
            (width, height) = (w, h);
        }
        self.doc.add_reference(Reference {
            name: name.to_owned(),
            width: width as usize,
            height: height as usize,
            rgba: std::sync::Arc::new(rgba),
        });
        self.ref_index = self.doc.references().len() - 1;
        self.ref_view = (Vec2::ZERO, 1.0);
        self.refs_open = true;
    }

    fn add_reference_file(&mut self, path: &std::path::Path) {
        match image::open(path) {
            Ok(decoded) => {
                let rgba = decoded.into_rgba8();
                let name = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| tr("Referencia", "Reference").into());
                let (w, h) = (rgba.width() as usize, rgba.height() as usize);
                self.add_reference(&name, w, h, rgba.into_raw());
            }
            Err(e) => self.status = trfmt!("No se pudo abrir {}: {e}", "Could not open {}: {e}", path.display()),
        }
    }

    /// The reference panel: images to look at while drawing. They live beside
    /// the picture, with their own zoom, and are never exported.
    /// A small view of the whole canvas, in the side panel. The outline marks
    /// what the main view shows; a click or a drag moves the main view there.
    fn navigator_panel(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        let (viewport, doc_size) = (self.viewport, self.doc_size());
        let side = ui.available_width().clamp(120.0, 260.0);
        let scale = (side / doc_size.x).min(side * 0.8 / doc_size.y);
        let (rect, response) = ui.allocate_exact_size(doc_size * scale, Sense::click_and_drag());
        let flip = self.view.flip;
        // Canvas pixel <-> point in the picture, mirrored like the main view.
        let to_nav = |c: Pos2| {
            let x = if flip { doc_size.x - c.x } else { c.x };
            rect.min + Vec2::new(x, c.y) * scale
        };
        let to_canvas = |p: Pos2| {
            let v = (p - rect.min) / scale;
            Pos2::new(if flip { doc_size.x - v.x } else { v.x }, v.y)
        };
        ui.painter().rect_filled(rect, 0.0, theme::LIENZO_VACIO);
        // The smallest copy of the canvas is plenty at this size.
        let level = self.reduced.len();
        if let Some(texture) = self.reduced.last().or(self.texture.as_ref()) {
            let reach = if level == 0 {
                Vec2::splat(1.0)
            } else {
                Vec2::new(
                    (doc_size.x / (texture.size()[0] << level) as f32).min(1.0),
                    (doc_size.y / (texture.size()[1] << level) as f32).min(1.0),
                )
            };
            let (left, right) = if flip { (reach.x, 0.0) } else { (0.0, reach.x) };
            let uv = Rect::from_min_max(Pos2::new(left, 0.0), Pos2::new(right, reach.y));
            ui.painter().image(texture.id(), rect, uv, theme::SIN_TINTE);
        }
        // What the main view shows, as an outline; it turns with the view.
        let outline: Vec<Pos2> =
            [viewport.left_top(), viewport.right_top(), viewport.right_bottom(), viewport.left_bottom()]
                .into_iter()
                .map(|corner| to_nav(self.view.to_canvas(corner, viewport, doc_size)))
                .collect();
        let painter = ui.painter().with_clip_rect(rect);
        painter.add(egui::Shape::closed_line(outline.clone(), Stroke::new(3.0, theme::contraste_oscuro(140))));
        painter.add(egui::Shape::closed_line(outline, Stroke::new(1.5, theme::BIOLUZ)));
        ui.painter().rect_stroke(rect, 0.0, Stroke::new(1.0, theme::BORDE), egui::StrokeKind::Outside);

        // Press or drag: bring that spot to the middle of the main view.
        if let Some(pos) = response.interact_pointer_pos().filter(|_| response.is_pointer_button_down_on()) {
            let target = to_canvas(rect.clamp(pos));
            self.view.pan += viewport.center() - self.view.to_screen(target, viewport, doc_size);
        }
        if response.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                self.view.zoom_about(viewport.center(), (scroll * 0.004).exp(), viewport, doc_size);
            }
        }

        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().slider_width = side - 150.0;
            let mut zoom = self.view.zoom;
            let slider = Deslizador::new(&mut zoom, MIN_ZOOM..=MAX_ZOOM)
                .logarithmic(true)
                .custom_formatter(|v, _| format!("{:.0} %", v * 100.0))
                .custom_parser(|text| text.trim().trim_end_matches('%').trim().parse::<f64>().ok().map(|v| v / 100.0));
            if ui.add(slider).on_hover_text("Zoom").changed() {
                self.view.zoom_about(viewport.center(), zoom / self.view.zoom, viewport, doc_size);
            }
            if ui.small_button(tr("Ajustar", "Fit")).on_hover_text(tr("Ver el lienzo completo", "See the whole canvas")).clicked() {
                commands.push(Command::Fit);
            }
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().slider_width = side - 150.0;
            // Shown from -180° to 180°, so a small turn either way reads as small.
            let mut degrees = self.view.rotation.to_degrees();
            if degrees > 180.0 {
                degrees -= 360.0;
            }
            let before = degrees;
            let slider = Deslizador::new(&mut degrees, -180.0..=180.0).fixed_decimals(0).suffix("°");
            if ui.add(slider).on_hover_text(tr("Rotación", "Rotation")).changed() {
                self.view.rotate_about(viewport.center(), (degrees - before).to_radians(), viewport, doc_size);
            }
            if ui.small_button(tr("Recto", "Straight")).on_hover_text(tr("Quitar la rotación", "Remove the rotation")).clicked() {
                commands.push(Command::ResetRotation);
            }
        });
    }

    fn references_window(&mut self, ctx: &egui::Context) {
        let mut open = self.refs_open;
        let mut add_files = false;
        let mut paste = false;
        let mut remove = false;
        let shown = widgets::window(tr("Referencias", "References"))
            .open(&mut open)
            .default_size([340.0, 380.0])
            .min_size([220.0, 200.0])
            .default_pos(self.viewport.right_top() + Vec2::new(-360.0, 12.0))
            .show(ctx, |ui| {
                let count = self.doc.references().len();
                self.ref_index = self.ref_index.min(count.saturating_sub(1));
                ui.horizontal(|ui| {
                    add_files = ui.button(tr("Añadir…", "Add…")).clicked();
                    paste = ui.button(tr("Pegar", "Paste")).on_hover_text(tr("Añade la imagen del portapapeles", "Adds the image on the clipboard")).clicked();
                    remove = ui.add_enabled(count > 0, egui::Button::new(tr("Quitar", "Remove"))).clicked();
                    if count > 1 {
                        ui.separator();
                        if widgets::icon_button(ui, "anterior", SMALL_BUTTON, false).on_hover_text(tr("Imagen anterior", "Previous image")).clicked() {
                            self.ref_index = (self.ref_index + count - 1) % count;
                            self.ref_view = (Vec2::ZERO, 1.0);
                        }
                        ui.label(format!("{} / {count}", self.ref_index + 1));
                        if widgets::icon_button(ui, "siguiente", SMALL_BUTTON, false).on_hover_text(tr("Imagen siguiente", "Next image")).clicked() {
                            self.ref_index = (self.ref_index + 1) % count;
                            self.ref_view = (Vec2::ZERO, 1.0);
                        }
                    }
                });
                let Some(reference) = self.doc.references().get(self.ref_index).cloned() else {
                    ui.add_space(8.0);
                    ui.label(tr("Añade imágenes de consulta: se quedan aquí, fuera del lienzo y de las capas.", "Add images to look at: they stay here, outside the canvas and the layers."));
                    ui.label(tr("Se guardan con el proyecto y nunca se incluyen al exportar.", "They are saved with the project and never included when exporting."));
                    ui.label(tr("También puedes soltar un archivo sobre esta ventana.", "You can also drop a file on this window."));
                    ui.allocate_space(ui.available_size());
                    return;
                };
                // One texture, remade when another image comes on screen.
                let key = std::sync::Arc::as_ptr(&reference.rgba) as usize;
                if self.ref_texture.as_ref().is_none_or(|(k, _)| *k != key) {
                    let image = ColorImage::from_rgba_unmultiplied([reference.width, reference.height], &reference.rgba);
                    self.ref_texture = Some((key, ui.ctx().load_texture("referencia", image, TextureOptions::LINEAR)));
                }
                // Zoom within reach of a pen, which has no wheel.
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let zoom_by = |factor: f32, view: &mut (Vec2, f32)| {
                        let old = view.1;
                        view.1 = (old * factor).clamp(0.2, 40.0);
                        // What is in the middle of the window stays there.
                        view.0 *= view.1 / old;
                    };
                    if widgets::icon_button(ui, "alejar", SMALL_BUTTON, false).on_hover_text(tr("Alejar", "Zoom out")).clicked() {
                        zoom_by(1.0 / 1.25, &mut self.ref_view);
                    }
                    if widgets::icon_button(ui, "acercar", SMALL_BUTTON, false).on_hover_text(tr("Acercar", "Zoom in")).clicked() {
                        zoom_by(1.25, &mut self.ref_view);
                    }
                    if ui.button(tr("Ajustar", "Fit")).on_hover_text(tr("Ver la imagen entera (también con doble clic)", "See the whole image (also with a double click)")).clicked() {
                        self.ref_view = (Vec2::ZERO, 1.0);
                    }
                    ui.weak(format!("{:.0} %", self.ref_view.1 * 100.0));
                });
                let (response, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
                let area = response.rect;
                painter.rect_filled(area, 2.0, theme::VISOR_FONDO);
                let size = Vec2::new(reference.width as f32, reference.height as f32);
                let fit = (area.width() / size.x).min(area.height() / size.y);
                if response.dragged() {
                    self.ref_view.0 += response.drag_delta();
                }
                if response.double_clicked() {
                    self.ref_view = (Vec2::ZERO, 1.0);
                }
                let hover = response.hover_pos();
                if let Some(pos) = hover {
                    let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                    if scroll != 0.0 {
                        // Zoom around the pointer.
                        let old = fit * self.ref_view.1;
                        self.ref_view.1 = (self.ref_view.1 * (scroll * 0.0025).exp()).clamp(0.2, 40.0);
                        let center = area.center() + self.ref_view.0;
                        self.ref_view.0 += (pos - center) * (1.0 - fit * self.ref_view.1 / old);
                    }
                    ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
                }
                let scale = fit * self.ref_view.1;
                let shown = Rect::from_center_size(area.center() + self.ref_view.0, size * scale);
                if let Some((_, texture)) = &self.ref_texture {
                    let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                    painter.with_clip_rect(area).image(texture.id(), shown, uv, theme::SIN_TINTE);
                }
                // A click takes the colour under the pointer.
                if let Some(pos) = hover.filter(|_| response.clicked() && !response.double_clicked()) {
                    let at = (pos - shown.min) / scale;
                    let (x, y) = (at.x.floor() as i64, at.y.floor() as i64);
                    if x >= 0 && y >= 0 && (x as usize) < reference.width && (y as usize) < reference.height {
                        let i = (y as usize * reference.width + x as usize) * 4;
                        self.color = [reference.rgba[i], reference.rgba[i + 1], reference.rgba[i + 2]];
                    }
                }
            });
        self.refs_rect = shown.map(|window| window.response.rect);
        self.refs_open = open;
        if add_files {
            let picked = rfd::FileDialog::new()
                .set_title(tr("Añadir referencias", "Add references"))
                .add_filter(tr("Imágenes", "Images"), &["png", "jpg", "jpeg", "webp", "bmp", "gif"])
                .pick_files();
            for path in picked.unwrap_or_default() {
                self.add_reference_file(&path);
            }
        }
        if paste {
            match arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get_image()) {
                Ok(image) => self.add_reference(tr("Referencia pegada", "Pasted reference"), image.width, image.height, image.bytes.into_owned()),
                Err(_) => self.status = tr("No hay ninguna imagen en el portapapeles.", "There is no image on the clipboard.").into(),
            }
        }
        if remove {
            self.doc.remove_reference(self.ref_index);
            self.ref_view = (Vec2::ZERO, 1.0);
        }
    }

    /// Floating, movable window with the settings of the current tool.
    fn brush_window(&mut self, ctx: &egui::Context) {
        let mut open = self.brush_window_open;
        widgets::window(self.tool.name())
            .id(egui::Id::unique("ajustes_herramienta"))
            .open(&mut open)
            .collapsible(true)
            .resizable(false)
            .default_pos(self.viewport.left_top() + Vec2::new(12.0, 12.0))
            .default_width(250.0)
            .show(ctx, |ui| {
                // On a low screen the settings scroll instead of running off it.
                let limit = (self.viewport.height() - 76.0).max(200.0);
                let settings = egui::ScrollArea::vertical().id_salt("ajustes_herramienta").max_height(limit).min_scrolled_height(limit);
                settings.show(ui, |ui| self.brush_panel(ui));
            });
        self.brush_window_open = open;
    }

    /// The colour picker and the saved colours. `side` is how tall (and
    /// wide) the picker may be: less on a low screen, to leave room for the layers.
    fn color_panel(&mut self, ui: &mut egui::Ui, side: f32) {
        let mut color = Color32::from_rgb(self.color[0], self.color[1], self.color[2]);
        ui.scope(|ui| {
            // The picker takes its size from the slider width.
            ui.spacing_mut().slider_width = side;
            if egui::color_picker::color_picker_color32(ui, &mut color, egui::color_picker::Alpha::Opaque) {
                self.color = [color.r(), color.g(), color.b()];
            }
        });

        // Saved colours, then the ones used lately.
        let swatch = |ui: &mut egui::Ui, color: [u8; 3], tip: &str| {
            let (rect, response) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
            ui.painter().rect_filled(rect, 3.0, Color32::from_rgb(color[0], color[1], color[2]));
            let edge = if response.hovered() { theme::TEXTO } else { theme::BORDE };
            ui.painter().rect_stroke(rect, 3.0, Stroke::new(1.0, edge), egui::StrokeKind::Inside);
            response.on_hover_text(format!("#{:02X}{:02X}{:02X}\n{tip}", color[0], color[1], color[2]))
        };
        ui.add_space(2.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(3.0);
            ui.label(tr("Paleta", "Palette"));
            let mut remove = None;
            for (i, color) in self.palette.clone().into_iter().enumerate() {
                let response = swatch(ui, color, tr("Clic: usar · Clic derecho: quitar", "Click: use · Right click: remove"));
                if response.clicked() {
                    self.color = color;
                }
                if response.secondary_clicked() {
                    remove = Some(i);
                }
            }
            if let Some(i) = remove {
                self.palette.remove(i);
            }
            if widgets::icon_button(ui, "mas", Vec2::splat(20.0), false).on_hover_text(tr("Guardar el color actual en la paleta", "Save the current colour to the palette")).clicked()
                && !self.palette.contains(&self.color)
            {
                self.palette.push(self.color);
            }
        });
        if !self.recent.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(3.0);
                ui.label(tr("Recientes", "Recent"));
                for color in self.recent.clone() {
                    if swatch(ui, color, tr("Clic: usar", "Click: use")).clicked() {
                        self.color = color;
                    }
                }
            });
        }
    }

    fn transform_panel(&mut self, ui: &mut egui::Ui) {
        let several = self.several();
        if self.xform.is_none() {
            let notice = match self.fixed_notice(&self.reach()) {
                Some(notice) => notice,
                None if several => tr("Lo que has elegido está vacío u oculto: no hay nada que transformar.", "What you have chosen is empty or hidden: there is nothing to transform.").to_owned(),
                None => tr("La capa activa está vacía u oculta: no hay nada que transformar.", "The active layer is empty or hidden: there is nothing to transform.").to_owned(),
            };
            ui.label(notice);
            return;
        }
        if several {
            ui.label(tr("Se transforman a la vez todas las capas del grupo o las que tengas elegidas.", "All the layers of the group, or the ones you have chosen, are transformed together."));
            ui.add_space(4.0);
        }
        let Some(xform) = &mut self.xform else { return };
        let mut t = xform.transform;
        let (mut width, mut height) = (t.scale.0 * 100.0, t.scale.1 * 100.0);
        let mut degrees = t.rotation.to_degrees();
        egui::Grid::new("transformar").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
            ui.label(tr("Ancho", "Width"));
            widgets::number(ui, egui::DragValue::new(&mut width).range(1.0..=2000.0).speed(0.5).fixed_decimals(0).suffix(" %"));
            ui.end_row();
            ui.label(tr("Alto", "Height"));
            widgets::number(ui, egui::DragValue::new(&mut height).range(1.0..=2000.0).speed(0.5).fixed_decimals(0).suffix(" %"));
            ui.end_row();
            ui.label(tr("Rotación", "Rotation"));
            widgets::number(ui, egui::DragValue::new(&mut degrees).speed(0.5).fixed_decimals(1).suffix("°"));
            ui.end_row();
        });
        t.scale = (width / 100.0, height / 100.0);
        t.rotation = degrees.to_radians();
        let mut apply = false;
        let mut cancel = false;
        ui.horizontal(|ui| {
            apply = widgets::button(ui, tr("Aplicar", "Apply"), ButtonKind::Primary, true).on_hover_text(tr("Intro", "Enter")).clicked();
            cancel = widgets::button(ui, tr("Cancelar", "Cancel"), ButtonKind::Plain, true).on_hover_text("Esc").clicked();
            if ui.button(tr("Restablecer", "Reset")).clicked() {
                t = LayerTransform::IDENTITY;
            }
        });
        ui.add_space(4.0);
        ui.label(tr("Esquinas: cambiar tamaño (Mayús: sin mantener proporción).", "Corners: resize (Shift: without keeping the proportions)."));
        ui.label(tr("Dentro de la caja: mover. Fuera: rotar (Mayús: de 15° en 15°).", "Inside the box: move. Outside: rotate (Shift: in steps of 15°)."));
        if t != xform.transform {
            xform.transform = t;
            self.doc.set_transform(t);
        }
        if apply {
            self.finish_transform(true);
        } else if cancel {
            self.finish_transform(false);
        }
    }

    /// Applies or discards the open transform.
    fn finish_transform(&mut self, apply: bool) {
        if self.xform.take().is_some() {
            if apply {
                self.doc.end_stroke();
            } else {
                self.doc.cancel_stroke();
            }
        }
    }

    /// Opens a transform on the active layer (or on all the layers of the
    /// group in hand, or of what is picked together) while the transform tool
    /// is selected, and applies it when the tool is put away.
    fn sync_transform(&mut self) {
        if self.tool != Tool::Transformar {
            self.finish_transform(true);
            return;
        }
        if self.xform.is_some() && !self.doc.is_transforming() {
            self.xform = None; // something else (undo, saving…) closed it
        }
        let reach = self.reach();
        if self.xform.as_ref().is_some_and(|xform| xform.reach != reach) {
            // Something else was chosen in the layer list: what was done stays.
            self.finish_transform(true);
        }
        // A single layer has to be on show; of several, one that is will do.
        let layers = self.doc.layers();
        let shown = if self.several() {
            layers.iter().any(|layer| reach.contains(&layer.id) && self.doc.layer_display(layer).0)
        } else {
            self.doc.active().props.visible
        };
        if self.xform.is_none() && shown {
            let versions = layers.iter().filter(|layer| reach.contains(&layer.id)).map(|layer| (layer.id, layer.version)).collect();
            let key = (versions, self.doc.selection_stamp());
            if self.xform_empty.as_ref() == Some(&key) {
                return;
            }
            match self.doc.begin_transform_of(&reach) {
                Some(b) => {
                    let bounds = Rect::from_min_max(
                        Pos2::new(b.x0 as f32, b.y0 as f32),
                        Pos2::new(b.x1 as f32, b.y1 as f32),
                    );
                    self.xform = Some(TransformBox { bounds, transform: LayerTransform::IDENTITY, drag: None, reach });
                }
                None => self.xform_empty = Some(key),
            }
        }
    }

    /// The library of brushes: pick one, save the current settings as a new
    /// one, update, rename or delete.
    /// The brushes on offer: a search box, a group picker and a list where
    /// each brush shows a sample stroke.
    fn brush_library(&mut self, ui: &mut egui::Ui) {
        let width = ui.available_width();
        ui.add(egui::TextEdit::singleline(&mut self.brush_search).hint_text(tr("Buscar pincel", "Search brushes")).desired_width(width));
        let mut categories: Vec<String> = Vec::new();
        for brush in &self.library.brushes {
            if !categories.contains(&brush.category) {
                categories.push(brush.category.clone());
            }
        }
        if !self.brush_category.is_empty() && !categories.contains(&self.brush_category) {
            self.brush_category.clear();
        }
        ui.horizontal(|ui| {
            let shown = if self.brush_category.is_empty() { tr("Todos los pinceles", "All brushes") } else { self.brush_category.as_str() };
            egui::ComboBox::from_id_salt("categoria_pinceles").selected_text(shown).width(width - 44.0).show_ui(ui, |ui| {
                ui.selectable_value(&mut self.brush_category, String::new(), tr("Todos los pinceles", "All brushes"));
                for category in &categories {
                    ui.selectable_value(&mut self.brush_category, category.clone(), category);
                }
            });
            let more = widgets::more_button(ui)
                .on_hover_text(tr("Importar pinceles .abr (también arrastrando el archivo a la ventana)\no volver a los pinceles iniciales", "Import .abr brushes (also by dragging the file onto the window)\nor go back to the initial brushes"));
            egui::Popup::menu(&more).show(|ui| {
                if ui.button(tr("Importar pinceles .abr…", "Import .abr brushes…")).clicked() {
                    ui.close();
                    if let Some(path) = rfd::FileDialog::new()
                        .set_title(tr("Importar pinceles .abr", "Import .abr brushes"))
                        .add_filter(tr("Pinceles .abr", ".abr brushes"), &["abr"])
                        .pick_file()
                    {
                        self.import_abr(&path);
                    }
                }
                if ui.button(tr("Restaurar los pinceles iniciales", "Restore the initial brushes")).clicked() {
                    ui.close();
                    self.library.brushes = self.library.default_brushes();
                    self.brush_index = self.library.brushes.iter().position(|b| b.settings == self.brush);
                    self.brush_source = self.brush_index;
                }
            });
        });

        let search = self.brush_search.trim().to_lowercase();
        let listed: Vec<usize> = (0..self.library.brushes.len())
            .filter(|&i| {
                let brush = &self.library.brushes[i];
                (self.brush_category.is_empty() || brush.category == self.brush_category)
                    && (search.is_empty() || brush.name.to_lowercase().contains(&search))
            })
            .collect();
        // Samples are drawn a few per frame so a long list never stalls the window.
        let mut budget = 3;
        const ROW: f32 = 50.0;
        const SAMPLE: [usize; 2] = [232, 28];
        let source = self.brush_source;
        // Tall enough for a handful of brushes; shorter when there are fewer,
        // or when the window would run off the bottom of a low screen.
        let room = (ui.ctx().content_rect().bottom() - 44.0 - ui.cursor().top()) / ROW;
        let height = ROW * (listed.len() as f32).clamp(1.0, 5.5).min(room.max(1.5));
        ui.spacing_mut().item_spacing.y = 4.0;
        egui::ScrollArea::vertical().id_salt("biblioteca").max_height(height).min_scrolled_height(height).auto_shrink([false, false]).show_rows(
            ui,
            ROW,
            listed.len(),
            |ui, rows| {
                for &i in &listed[rows] {
                    let settings = &self.library.brushes[i].settings;
                    if budget > 0 && self.brush_thumbs.get(&i).is_none_or(|(drawn, _)| drawn != settings) {
                        budget -= 1;
                        let rgba = brush_preview(settings, SAMPLE[0] * 2, SAMPLE[1] * 2, [230, 232, 238], [20, 22, 28]);
                        let image = ColorImage::from_rgba_unmultiplied([SAMPLE[0] * 2, SAMPLE[1] * 2], &rgba);
                        let texture = ui.ctx().load_texture(format!("pincel_{i}"), image, TextureOptions::LINEAR);
                        self.brush_thumbs.insert(i, (settings.clone(), texture));
                    }
                    let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW - 4.0), Sense::click());
                    let chosen = source == Some(i);
                    let fill = if chosen {
                        ui.visuals().selection.bg_fill
                    } else if response.hovered() {
                        ui.visuals().widgets.hovered.weak_bg_fill
                    } else {
                        ui.visuals().faint_bg_color
                    };
                    ui.painter().rect_filled(rect, 4.0, fill);
                    let sample = Rect::from_min_size(rect.min + Vec2::new(4.0, 4.0), Vec2::new(rect.width() - 8.0, SAMPLE[1] as f32));
                    match self.brush_thumbs.get(&i).filter(|(drawn, _)| drawn == settings) {
                        Some((_, texture)) => {
                            let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                            ui.painter().image(texture.id(), sample, uv, theme::SIN_TINTE);
                        }
                        None => ui.ctx().request_repaint(),
                    }
                    let brush = &self.library.brushes[i];
                    let text = if chosen { ui.visuals().strong_text_color() } else { ui.visuals().text_color() };
                    let line = rect.bottom() - 8.0;
                    let font = egui::FontId::proportional(11.5);
                    let size = ui.painter().text(
                        Pos2::new(rect.left() + 6.0, line),
                        egui::Align2::LEFT_CENTER,
                        format!("{:.0}", brush.settings.size),
                        font.clone(),
                        if chosen { text } else { ui.visuals().weak_text_color() },
                    );
                    ui.painter().text(
                        Pos2::new(size.right().max(rect.left() + 30.0) + 6.0, line),
                        egui::Align2::LEFT_CENTER,
                        &brush.name,
                        font,
                        text,
                    );
                    if response.on_hover_text(format!("{} · {}", brush.name, brush.category)).clicked() {
                        self.brush = brush.settings.clone();
                        self.brush_index = Some(i);
                        self.brush_source = Some(i);
                    }
                }
            },
        );
        if listed.is_empty() {
            ui.weak(tr("Ningún pincel coincide.", "No brush matches."));
        }
    }

    /// Name and group of the brush in use, and saving it to the library.
    fn brush_storage(&mut self, ui: &mut egui::Ui) {
        if let Some(i) = self.brush_source.filter(|&i| i < self.library.brushes.len()) {
            egui::Grid::new("pincel_guardado").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                ui.label(tr("Nombre", "Name"));
                ui.add(egui::TextEdit::singleline(&mut self.library.brushes[i].name).desired_width(150.0));
                ui.end_row();
                ui.label(tr("Grupo", "Group"));
                ui.add(egui::TextEdit::singleline(&mut self.library.brushes[i].category).desired_width(150.0))
                    .on_hover_text(tr("Los pinceles con el mismo grupo se listan juntos", "Brushes with the same group are listed together"));
                ui.end_row();
            });
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if ui.small_button(tr("Guardar nuevo", "Save as new")).on_hover_text(tr("Añade los ajustes actuales como un pincel nuevo", "Adds the current settings as a new brush")).clicked() {
                let name = trfmt!("Pincel {}", "Brush {}", self.library.brushes.len() + 1);
                self.library.brushes.push(Brush { name, category: own_category().to_owned(), settings: self.brush.clone() });
                self.brush_index = Some(self.library.brushes.len() - 1);
                self.brush_source = self.brush_index;
            }
            let stored = self.brush_index.filter(|&i| i < self.library.brushes.len());
            // The settings on screen have drifted from the brush they came from.
            let source = self.brush_source.filter(|&i| i < self.library.brushes.len());
            let update = egui::Button::new(tr("Actualizar", "Update")).small();
            if ui.add_enabled(source.is_some() && stored.is_none(), update)
                .on_hover_text(tr("Guarda los cambios en el pincel elegido", "Saves the changes to the chosen brush"))
                .clicked()
            {
                if let Some(i) = source {
                    self.library.brushes[i].settings = self.brush.clone();
                    self.brush_index = Some(i);
                }
            }
            let delete = egui::Button::new(tr("Eliminar", "Delete")).small();
            if ui.add_enabled(source.is_some() && self.library.brushes.len() > 1, delete).clicked() {
                if let Some(i) = source {
                    self.library.brushes.remove(i);
                    self.brush_index = None;
                    self.brush_source = None;
                }
            }
        });
    }

    /// A sample stroke of the brush on screen.
    fn brush_sample(&mut self, ui: &mut egui::Ui) {
        const SIZE: [usize; 2] = [248, 64];
        let brush = self.active_brush().clone();
        if self.preview.as_ref().is_none_or(|(drawn, _)| *drawn != brush) {
            let rgba = brush_preview(&brush, SIZE[0] * 2, SIZE[1] * 2, [230, 232, 238], [20, 22, 28]);
            let image = ColorImage::from_rgba_unmultiplied([SIZE[0] * 2, SIZE[1] * 2], &rgba);
            let texture = ui.ctx().load_texture("muestra_pincel", image, TextureOptions::LINEAR);
            self.preview = Some((brush, texture));
        }
        if let Some((_, texture)) = &self.preview {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(SIZE[0] as f32, SIZE[1] as f32), Sense::hover());
            let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
            ui.painter().image(texture.id(), rect, uv, theme::SIN_TINTE);
            ui.painter().rect_stroke(rect, 3.0, Stroke::new(1.0, theme::BORDE), egui::StrokeKind::Inside);
        }
    }

    /// The shape of the tip and how each dab varies.
    fn tip_settings(&mut self, ui: &mut egui::Ui) {
        let percent = |v: f64, _: std::ops::RangeInclusive<usize>| format!("{:.0} %", v * 100.0);
        let tips = self.library.tips.clone();
        let mut import = false;
        let b = self.active_brush();
        egui::Grid::new("punta").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
            ui.label(tr("Forma", "Shape"));
            ui.horizontal(|ui| {
                let current = match &b.tip {
                    BrushTip::Round => tr("Redonda", "Round").to_owned(),
                    BrushTip::Image(tip) => tip.display_name().to_owned(),
                };
                egui::ComboBox::from_id_salt("forma_punta").selected_text(current).width(120.0).show_ui(ui, |ui| {
                    if ui.selectable_label(b.tip == BrushTip::Round, tr("Redonda", "Round")).clicked() {
                        b.tip = BrushTip::Round;
                    }
                    for tip in &tips {
                        let this = BrushTip::Image(tip.clone());
                        if ui.selectable_label(b.tip == this, tip.display_name()).clicked() {
                            b.tip = this;
                        }
                    }
                });
                import = ui.small_button(tr("Importar…", "Import…")).on_hover_text(
                    tr("Usa una imagen como punta: lo oscuro pinta.\nSi la imagen tiene transparencia, pinta lo opaco.", "Uses an image as the tip: what is dark paints.\nIf the image has transparency, what is opaque paints."),
                ).clicked();
            });
            ui.end_row();
        });
        ui.add(Deslizador::new(&mut b.angle, -180.0..=180.0).label(tr("Ángulo", "Angle")).fixed_decimals(0).suffix("°"));
        ui.add(Deslizador::new(&mut b.roundness, 0.05..=1.0).label(tr("Redondez", "Roundness")).custom_formatter(percent));
        ui.add(Deslizador::new(&mut b.angle_jitter, 0.0..=1.0).label(tr("Giro al azar", "Random rotation")).custom_formatter(percent));
        ui.add(Deslizador::new(&mut b.scatter, 0.0..=3.0).label(tr("Dispersión", "Scatter")).custom_formatter(percent));
        ui.add(Deslizador::new(&mut b.size_jitter, 0.0..=1.0).label(tr("Tamaño al azar", "Random size")).custom_formatter(percent));
        widgets::switch_row(ui, &mut b.follow_direction, tr("Girar con la dirección del trazo", "Turn with the direction of the stroke"));
        if import {
            let picked = rfd::FileDialog::new()
                .set_title(tr("Importar punta", "Import tip"))
                .add_filter(tr("Imágenes", "Images"), &["png", "jpg", "jpeg", "webp", "bmp", "gif"])
                .pick_file();
            if let Some(path) = picked {
                match self.library.import_tip(&path) {
                    Ok(tip) => {
                        self.status = trfmt!("Punta «{}» importada.", "Tip “{}” imported.", tip.name);
                        self.active_brush().tip = BrushTip::Image(tip);
                    }
                    Err(e) => self.status = trfmt!("No se pudo importar la punta: {e}", "Could not import the tip: {e}"),
                }
            }
        }
    }

    /// The paper under the brush and how much of its grain shows.
    fn paper_settings(&mut self, ui: &mut egui::Ui) {
        let percent = |v: f64, _: std::ops::RangeInclusive<usize>| format!("{:.0} %", v * 100.0);
        let papers = self.library.papers.clone();
        let b = self.active_brush();
        egui::Grid::new("papel").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
            ui.label(tr("Papel", "Paper"));
            let current = b.paper.as_ref().map_or(tr("Ninguno", "None").to_owned(), |p| p.display_name().to_owned());
            egui::ComboBox::from_id_salt("papel_pincel").selected_text(current).width(150.0).show_ui(ui, |ui| {
                if ui.selectable_label(b.paper.is_none(), tr("Ninguno", "None")).clicked() {
                    b.paper = None;
                }
                for paper in &papers {
                    if ui.selectable_label(b.paper.as_ref() == Some(paper), paper.display_name()).clicked() {
                        b.paper = Some(paper.clone());
                    }
                }
            });
            ui.end_row();
        });
        let has_paper = b.paper.is_some();
        ui.add_enabled(has_paper, Deslizador::new(&mut b.grain, 0.0..=1.0).label(tr("Intensidad", "Strength")).custom_formatter(percent));
        ui.add_enabled(
            has_paper,
            Deslizador::new(&mut b.grain_scale, 0.25..=6.0).label(tr("Tamaño del grano", "Grain size")).logarithmic(true).custom_formatter(percent),
        );
        ui.label(tr("Con poca presión el trazo solo toca los relieves del papel; con más, lo cubre.", "With light pressure the stroke only touches the raised parts of the paper; with more, it covers it."));
    }

    /// Loads the chosen typeface if it is not the one in hand. One that is not
    /// installed, or cannot be read, is stood in for by the bundled typeface.
    fn text_font(&mut self) -> &TextFont {
        let name = self.text_font_name.clone();
        if self.text_font.as_ref().is_none_or(|(loaded, _)| *loaded != name) {
            let entry = self.text_fonts.iter().find(|font| font.name == name).cloned();
            let font = entry
                .and_then(|entry| TextFont::from_bytes(entry.name, std::fs::read(entry.path?).ok()?, entry.index))
                .unwrap_or_else(TextFont::builtin);
            self.text_font = Some((name, font));
        }
        &self.text_font.as_ref().expect("just loaded").1
    }

    /// Starts looking for the installed typefaces the first time they are
    /// wanted, and takes the list in once it is ready.
    fn poll_fonts(&mut self, ctx: &egui::Context) {
        if !self.text_fonts_asked {
            self.text_fonts_asked = true;
            self.text_font_scan = std::thread::Builder::new().name("fuentes".into()).spawn(installed_fonts).ok();
        }
        if self.text_font_scan.as_ref().is_some_and(|scan| scan.is_finished()) {
            if let Some(Ok(found)) = self.text_font_scan.take().map(|scan| scan.join()) {
                self.text_fonts.extend(found);
                // A typeface stood in for until now may have turned up.
                self.text_font = None;
                self.text_preview = None;
            }
        } else if self.text_font_scan.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }

    /// The text layer the text tool is rewriting, if it is.
    fn editing_text(&self) -> Option<usize> {
        (self.tool == Tool::Texto && !self.text_new && self.doc.active_is_text()).then(|| self.doc.active_layer())
    }

    /// Redraws the text in the panel when what it shows has changed.
    fn sync_text_preview(&mut self, ctx: &egui::Context) {
        let key = (self.text_content.clone(), self.text_size.to_bits(), self.text_font_name.clone(), self.color);
        if self.text_preview.as_ref().is_some_and(|preview| preview.key == key) {
            return;
        }
        let (size, color, content) = (self.text_size, self.color, self.text_content.clone());
        self.text_preview = render_text(self.text_font(), &content, size, color).map(|(width, height, rgba)| {
            let image = ColorImage::from_rgba_unmultiplied([width, height], &rgba);
            let texture = ctx.load_texture("texto", image, TextureOptions::LINEAR);
            TextPreview { key: key.clone(), width, height, rgba, texture }
        });
        if self.text_preview.is_none() && !self.text_content.trim().is_empty() && self.text_anchor.is_some() {
            self.status = tr("El texto es demasiado grande para dibujarlo; reduce el tamaño.", "The text is too large to draw; make it smaller.").into();
        }
    }

    /// Keeps the text tool and the canvas in step: with a text layer active,
    /// the panel shows that layer's text and every change to it is written
    /// back; otherwise the panel holds a new text waiting to be placed.
    fn sync_text(&mut self, ctx: &egui::Context) {
        self.poll_fonts(ctx);
        let Some(index) = self.editing_text() else {
            if self.text_applied.take().is_some() {
                // The layer being rewritten is no longer the one in hand.
                self.text_anchor = None;
            }
            self.sync_text_preview(ctx);
            return;
        };
        let Some(spec) = self.doc.layers()[index].text.clone() else { return };
        if self.text_applied.as_ref() != Some(&spec) {
            // A different layer, or this one changed behind the panel's back
            // (undo, a move): the panel takes what the layer says.
            self.text_content = spec.content.clone();
            self.text_size = spec.size;
            self.text_font_name = spec.font.clone();
            self.color = spec.color;
            self.text_anchor = Some(Pos2::new(spec.x as f32, spec.y as f32));
            self.text_applied = Some(spec.clone());
        }
        self.sync_text_preview(ctx);
        let anchor = self.text_anchor.unwrap_or(Pos2::new(spec.x as f32, spec.y as f32));
        let wanted = TextSpec {
            content: self.text_content.clone(),
            font: self.text_font_name.clone(),
            size: self.text_size,
            color: self.color,
            x: anchor.x.round() as i32,
            y: anchor.y.round() as i32,
        };
        if wanted != spec {
            // Typing is one undo step, a change of typeface another, a move
            // another: a different kind of change starts a new step.
            let kind = if wanted.content != spec.content {
                0
            } else if wanted.font != spec.font {
                1
            } else if wanted.size != spec.size {
                2
            } else if wanted.color != spec.color {
                3
            } else {
                4
            };
            if self.text_change != Some(kind) {
                self.doc.end_text_edit();
                self.text_change = Some(kind);
            }
            let (width, height, rgba) = match &self.text_preview {
                Some(preview) => (preview.width, preview.height, preview.rgba.as_slice()),
                None => (0, 0, &[][..]),
            };
            self.doc.update_text_layer(index, wanted.clone(), width, height, rgba);
            self.text_applied = Some(wanted);
        }
    }

    /// Puts the new text on the canvas as a text layer of its own.
    fn place_text(&mut self, ctx: &egui::Context) {
        self.sync_text_preview(ctx);
        let (Some(anchor), Some(preview)) = (self.text_anchor, &self.text_preview) else { return };
        let spec = TextSpec {
            content: self.text_content.clone(),
            font: self.text_font_name.clone(),
            size: self.text_size,
            color: self.color,
            x: anchor.x.round() as i32,
            y: anchor.y.round() as i32,
        };
        self.doc.add_text_layer(spec.clone(), preview.width, preview.height, &preview.rgba);
        self.note_color();
        // The new layer is the active one, so the panel goes on to rewrite it.
        self.text_new = false;
        self.text_applied = Some(spec);
        self.active_group = None;
        self.status = tr("Texto colocado en una capa de texto: puedes seguir cambiándolo con esta herramienta.", "Text placed on a text layer: you can keep changing it with this tool.").into();
    }

    /// What to write, in which typeface and how tall.
    fn text_panel(&mut self, ui: &mut egui::Ui) {
        ui.set_width(248.0);
        let editing = self.editing_text();
        ui.horizontal(|ui| {
            if editing.is_some() {
                widgets::title(ui, tr("Editando la capa de texto", "Editing the text layer"));
                if ui.small_button(tr("Nuevo texto", "New text")).on_hover_text(tr("Deja esta capa como está y empieza otro texto", "Leaves this layer as it is and starts another text")).clicked() {
                    self.text_new = true;
                    self.text_content.clear();
                    self.text_anchor = None;
                }
            } else {
                widgets::title(ui, tr("Texto nuevo", "New text"));
                if self.doc.active_is_text() && ui.small_button(tr("Editar la capa", "Edit the layer")).on_hover_text(tr("Vuelve al texto de la capa activa", "Goes back to the text of the active layer")).clicked() {
                    self.text_new = false;
                }
            }
        });
        ui.add(
            egui::TextEdit::multiline(&mut self.text_content)
                .hint_text(tr("Escribe aquí el texto", "Write the text here"))
                .desired_rows(3)
                .desired_width(f32::INFINITY),
        );
        let installed = self.text_fonts.iter().any(|font| font.name == self.text_font_name);
        egui::Grid::new("texto").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
            ui.label(tr("Fuente", "Font"));
            egui::ComboBox::from_id_salt("fuente_texto")
                .selected_text(self.text_font_name.as_str())
                .width(170.0)
                .height(320.0)
                .show_ui(ui, |ui| {
                    for font in &self.text_fonts {
                        ui.selectable_value(&mut self.text_font_name, font.name.clone(), font.name.as_str());
                    }
                });
            ui.end_row();
        });
        ui.add(Deslizador::new(&mut self.text_size, 8.0..=1000.0).label(tr("Tamaño", "Size")).logarithmic(true).fixed_decimals(0).suffix(" px"));
        if self.text_font_scan.is_some() {
            ui.weak(tr("Buscando las fuentes instaladas…", "Looking for the installed fonts…"));
        } else if !installed {
            ui.weak(tr("Esa fuente no está instalada en este equipo: al cambiar el texto se dibujará con la fuente incluida.", "That font is not installed on this computer: when the text changes it will be drawn with the bundled font."));
        }
        if let Some(index) = editing {
            ui.horizontal(|ui| {
                if ui
                    .button(tr("Convertir en imagen", "Convert to image"))
                    .on_hover_text(tr("La capa deja de ser texto: se podrá pintar sobre ella y transformarla,\npero ya no reescribirla", "The layer stops being text: it can be painted on and transformed,\nbut no longer rewritten"))
                    .clicked()
                {
                    self.doc.rasterize_text(index);
                    self.text_anchor = None;
                    self.status = tr("La capa de texto es ahora una imagen.", "The text layer is now an image.").into();
                }
            });
            ui.label(tr("Cambia el texto, la fuente, el tamaño o el color y la capa se actualiza. Arrastra sobre el lienzo para moverla.", "Change the text, the font, the size or the colour and the layer updates. Drag on the canvas to move it."));
        } else {
            let ready = self.text_anchor.is_some() && !self.text_content.trim().is_empty();
            ui.horizontal(|ui| {
                if widgets::button(ui, tr("Colocar texto", "Place text"), ButtonKind::Primary, ready).on_hover_text(tr("Ctrl+Intro", "Ctrl+Enter")).clicked() {
                    self.place_text(ui.ctx());
                }
                if ui.add_enabled(self.text_anchor.is_some(), egui::Button::new(tr("Cancelar", "Cancel"))).on_hover_text("Esc").clicked() {
                    self.text_anchor = None;
                }
            });
            ui.label(if self.text_anchor.is_some() {
                tr("Arrastra sobre el lienzo para moverlo. Se escribe con el color elegido.", "Drag on the canvas to move it. It is written in the chosen colour.")
            } else {
                tr("Haz clic en el lienzo donde quieras el texto.", "Click on the canvas where you want the text.")
            });
            ui.label(tr("Queda en una capa de texto, que podrás reescribir cuando quieras.", "It stays on a text layer, which you can rewrite whenever you want."));
            // Shortcuts work while typing too.
            let (place, cancel) = ui.input(|i| (i.modifiers.command && i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
            if place && ready {
                self.place_text(ui.ctx());
            } else if cancel {
                self.text_anchor = None;
            }
        }
    }

    /// How much the brush mixes with the paint already on the canvas.
    fn mix_settings(&mut self, ui: &mut egui::Ui) {
        let percent = |v: f64, _: std::ops::RangeInclusive<usize>| format!("{:.0} %", v * 100.0);
        let b = self.active_brush();
        ui.add(Deslizador::new(&mut b.mix, 0.0..=1.0).label(tr("Mezcla", "Mixing")).custom_formatter(percent))
            .on_hover_text(tr("0 %: pinta solo con su color.\n100 %: no añade color, solo mueve el que ya hay.", "0 %: paints with its own colour only.\n100 %: adds no colour, it only moves what is already there."));
        ui.add_enabled(b.mix > 0.0, Deslizador::new(&mut b.drag, 0.0..=1.0).label(tr("Arrastre", "Drag")).custom_formatter(percent))
            .on_hover_text(tr("Cuánto tiempo conserva el pincel el color que recoge", "How long the brush keeps the colour it picks up"));
        if b.mix > 0.0 {
            ui.label(tr("Al mezclar, el pincel pinta directamente: la opacidad no se aplica; usa el flujo.", "When mixing, the brush paints directly: opacity does not apply; use the flow."));
        } else {
            ui.label(tr("Sube la mezcla para que el pincel recoja el color del lienzo y lo arrastre.", "Raise the mixing so the brush picks up the colour of the canvas and drags it."));
        }
    }

    fn brush_panel(&mut self, ui: &mut egui::Ui) {
        let percent = |v: f64, _: std::ops::RangeInclusive<usize>| format!("{:.0} %", v * 100.0);
        match self.tool {
            Tool::Pincel | Tool::Borrador | Tool::Difuminar => {}
            Tool::Relleno => {
                ui.set_width(248.0);
                ui.add(Deslizador::new(&mut self.fill_tolerance, 0.0..=1.0).label(tr("Tolerancia", "Tolerance")).custom_formatter(percent));
                self.fill_source = self.source_picker(ui, self.fill_source);
                ui.label(tr("Rellena la capa activa con el color elegido.", "Fills the active layer with the chosen colour."));
                return;
            }
            Tool::Cuentagotas => {
                ui.label(tr("Haz clic o arrastra sobre el lienzo para tomar un color.", "Click or drag on the canvas to pick a colour."));
                ui.label(tr("Con cualquier otra herramienta: Alt + clic.", "With any other tool: Alt + click."));
                return;
            }
            Tool::Mover => {
                if self.several() {
                    ui.label(tr("Arrastra sobre el lienzo para mover a la vez todas las capas del grupo o las que tengas elegidas.", "Drag on the canvas to move all the layers of the group, or the ones you have chosen, together."));
                } else {
                    ui.label(tr("Arrastra sobre el lienzo para mover el contenido de la capa activa.", "Drag on the canvas to move the contents of the active layer."));
                }
                return;
            }
            Tool::Transformar => {
                self.transform_panel(ui);
                return;
            }
            Tool::Forma => {
                ui.set_width(248.0);
                ui.horizontal_wrapped(|ui| {
                    for shape in Figure::ALL {
                        let name = match shape {
                            Figure::Line => tr("Línea", "Line"),
                            Figure::Rectangle => tr("Rectángulo", "Rectangle"),
                            Figure::Ellipse => tr("Elipse", "Ellipse"),
                            Figure::Star => tr("Estrella", "Star"),
                            Figure::Heart => tr("Corazón", "Heart"),
                            Figure::Arrow => tr("Flecha", "Arrow"),
                            Figure::DoubleArrow => tr("Flecha doble", "Double arrow"),
                            Figure::Cross => "X",
                        };
                        ui.selectable_value(&mut self.shape_kind, shape, name);
                    }
                });
                ui.add_space(4.0);
                ui.add_enabled_ui(self.shape_kind.can_fill(), |ui| {
                    widgets::switch_row(ui, &mut self.shape_filled, tr("Rellena", "Filled")).on_hover_text(tr("Desmarcado, dibuja solo el contorno", "Switched off, it draws only the outline"));
                });
                // Lines, outlines and the shaft of an arrow have a thickness.
                let has_width = !self.shape_kind.can_fill() || !self.shape_filled;
                ui.add_enabled(
                    has_width,
                    Deslizador::new(&mut self.shape_width, 1.0..=200.0).label(tr("Grosor", "Thickness")).logarithmic(true).fixed_decimals(0).suffix(" px"),
                );
                ui.add(Deslizador::new(&mut self.shape_opacity, 0.01..=1.0).label(tr("Opacidad", "Opacity")).custom_formatter(percent));
                ui.label(tr("Arrastra sobre el lienzo para dibujar con el color elegido.", "Drag on the canvas to draw with the chosen colour."));
                ui.label(tr("Mayús: proporciones iguales; líneas y flechas a 45°.", "Shift: equal proportions; lines and arrows at 45°."));
                return;
            }
            Tool::Texto => {
                self.text_panel(ui);
                return;
            }
            Tool::Seleccion => {
                ui.horizontal_wrapped(|ui| {
                    for (shape, name) in SelectShape::ALL {
                        ui.selectable_value(&mut self.select_shape, shape, tr(name.0, name.1));
                    }
                });
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for (mode, name, tip) in [
                        (SelectMode::Replace, tr("Nueva", "New"), tr("Sustituye la selección", "Replaces the selection")),
                        (SelectMode::Add, tr("Añadir", "Add"), tr("Suma a la selección", "Adds to the selection")),
                        (SelectMode::Subtract, tr("Quitar", "Subtract"), tr("Resta de la selección", "Subtracts from the selection")),
                        (SelectMode::Intersect, tr("Intersecar", "Intersect"), tr("Deja solo lo que coincide con la selección", "Keeps only what overlaps the selection")),
                    ] {
                        ui.selectable_value(&mut self.select_mode, mode, name).on_hover_text(tip);
                    }
                });
                ui.add_space(4.0);
                if self.select_shape == SelectShape::Varita {
                    ui.add(Deslizador::new(&mut self.select_tolerance, 0.0..=1.0).label(tr("Tolerancia", "Tolerance")).custom_formatter(percent));
                    widgets::switch_row(ui, &mut self.select_contiguous, tr("Solo la zona tocada", "Only the touched area"))
                        .on_hover_text(tr("Desmarcado, toma ese color en todo el lienzo", "Switched off, it takes that colour over the whole canvas"));
                    self.select_source = self.source_picker(ui, self.select_source);
                    ui.label(tr("Haz clic sobre un color para seleccionar su zona.", "Click on a colour to select its area."));
                } else {
                    ui.label(tr("Arrastra sobre el lienzo para seleccionar. Mayús: cuadrado o círculo.", "Drag on the canvas to select. Shift: square or circle."));
                    if self.select_mode == SelectMode::Replace {
                        ui.label(tr("Un clic sin arrastrar quita la selección.", "A click without dragging removes the selection."));
                    }
                }
                ui.horizontal(|ui| {
                    if ui.small_button(tr("Invertir", "Invert")).on_hover_text(tr("Ctrl+Mayús+I", "Ctrl+Shift+I")).clicked() {
                        self.doc.invert_selection();
                    }
                    if ui.small_button(tr("Deseleccionar", "Deselect")).on_hover_text("Ctrl+D").clicked() {
                        self.doc.deselect();
                    }
                });
                ui.label(tr("Pintar, borrar, rellenar, transformar y voltear afectan solo a lo seleccionado.", "Painting, erasing, filling, transforming and flipping affect only what is selected."));
                return;
            }
        }

        let smudging = self.tool == Tool::Difuminar;
        ui.set_width(248.0);
        if !smudging {
            self.brush_sample(ui);
        }
        // What is in hand, and the switch for the settings used less often.
        ui.horizontal(|ui| {
            let source = self.brush_source.filter(|&i| i < self.library.brushes.len());
            let title = match (self.tool, source) {
                (Tool::Pincel, Some(i)) => {
                    let changed = self.brush_index.is_none();
                    format!("{}{}", self.library.brushes[i].name, if changed { tr(" (modificado)", " (modified)") } else { "" })
                }
                (Tool::Pincel, None) => tr("Pincel sin guardar", "Unsaved brush").to_owned(),
                _ => self.tool.name().to_owned(),
            };
            ui.add(egui::Label::new(egui::RichText::new(title).font(theme::bold(theme::TAM_TEXTO))).truncate());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let more = widgets::icon_button(ui, "ajustes", SMALL_BUTTON, self.brush_advanced)
                    .on_hover_text(tr("Más ajustes: punta, papel, mezcla, presión y guardado", "More settings: tip, paper, mixing, pressure and saving"));
                if more.clicked() {
                    self.brush_advanced = !self.brush_advanced;
                }
            });
        });

        // How the stroke combines with what is already on the layer.
        if self.tool == Tool::Pincel {
            let width = ui.available_width();
            let mixing = self.brush.mix > 0.0;
            ui.add_enabled_ui(!mixing, |ui| {
                egui::ComboBox::from_id_salt("fusion_pincel")
                    .selected_text(if mixing { "Normal" } else { self.brush.blend.name() })
                    .width(width)
                    .show_ui(ui, |ui| {
                        for mode in BlendMode::ALL {
                            ui.selectable_value(&mut self.brush.blend, mode, mode.name());
                        }
                    })
                    .response
                    .on_hover_text(tr("Modo de fusión del pincel: cómo se combina el trazo\ncon lo que ya hay en la capa", "Blend mode of the brush: how the stroke combines\nwith what is already on the layer"))
                    .on_disabled_hover_text(tr("Los pinceles que mezclan color pintan siempre en modo normal", "Brushes that mix colour always paint in normal mode"));
            });
        }

        // The four settings reached for all the time, each on its own line.
        {
            ui.spacing_mut().slider_width = 176.0;
            // Each label sits close above its slider.
            ui.spacing_mut().item_spacing.y = 2.0;
            let b = self.active_brush();
            ui.add(Deslizador::new(&mut b.size, 1.0..=MAX_BRUSH_SIZE).label(tr("Tamaño", "Size")).logarithmic(true).fixed_decimals(0).suffix(" px"));
            let rows: Vec<(&str, &mut f32, f32, &str)> = if smudging {
                vec![(tr("Intensidad", "Strength"), &mut b.flow, 0.01, ""), (tr("Dureza", "Hardness"), &mut b.hardness, 0.0, "")]
            } else {
                vec![
                    (tr("Opacidad", "Opacity"), &mut b.opacity, 0.01, ""),
                    (tr("Flujo", "Flow"), &mut b.flow, 0.01, ""),
                    (tr("Dureza", "Hardness"), &mut b.hardness, 0.0, ""),
                    (
                        tr("Suavizado", "Smoothing"),
                        &mut b.smoothing,
                        0.0,
                        tr("Estabiliza el pulso: la línea sigue al lápiz con un poco de retraso\ny sale más limpia. Al levantar el lápiz, llega hasta donde lo dejaste.", "Steadies your hand: the line follows the pen with a little delay\nand comes out cleaner. When you lift the pen, it reaches where you left it."),
                    ),
                ]
            };
            for (label, value, min, hint) in rows {
                let slider = ui.add(Deslizador::new(value, min..=1.0).label(label).custom_formatter(percent));
                if !hint.is_empty() {
                    slider.on_hover_text(hint);
                }
            }
            ui.spacing_mut().item_spacing.y = 6.0;
        }

        if self.brush_advanced {
            ui.add_space(4.0);
            ui.separator();
            ui.spacing_mut().slider_width = 100.0;
            if !smudging {
                let b = self.active_brush();
                ui.add(Deslizador::new(&mut b.spacing, 0.01..=2.0).label(tr("Espaciado", "Spacing")).custom_formatter(percent));
                widgets::switch_row(ui, &mut self.symmetry, tr("Simetría", "Symmetry"))
                    .on_hover_text(tr("Repite cada trazo en espejo. Los ejes se eligen y se colocan desde el menú Simetría.", "Mirrors each stroke. The axes are chosen and placed from the Symmetry menu."));
            }
            egui::CollapsingHeader::new(tr("Presión del lápiz", "Pen pressure")).default_open(true).show(ui, |ui| {
                let b = self.active_brush();
                widgets::switch_row(ui, &mut b.pressure_size, tr("Controla el tamaño", "Controls the size"));
                ui.add_enabled_ui(b.pressure_size, |ui| {
                    ui.add(Deslizador::new(&mut b.min_size, 0.0..=1.0).label(tr("Tamaño mínimo", "Minimum size")).custom_formatter(percent));
                });
                widgets::switch_row(ui, &mut b.pressure_flow, if smudging { tr("Controla la intensidad", "Controls the strength") } else { tr("Controla el flujo", "Controls the flow") });
            });
            if !smudging {
                egui::CollapsingHeader::new(tr("Punta", "Tip")).default_open(false).show(ui, |ui| self.tip_settings(ui));
                egui::CollapsingHeader::new(tr("Textura de papel", "Paper texture")).default_open(false).show(ui, |ui| self.paper_settings(ui));
                egui::CollapsingHeader::new(tr("Mezcla de color", "Colour mixing")).default_open(false).show(ui, |ui| self.mix_settings(ui));
            }
            if self.tool == Tool::Pincel {
                egui::CollapsingHeader::new(tr("Guardar en la biblioteca", "Save to the library")).default_open(false).show(ui, |ui| self.brush_storage(ui));
            }
        }
        if self.tool == Tool::Pincel {
            ui.add_space(4.0);
            ui.separator();
            self.brush_library(ui);
        }
        if self.tool == Tool::Pincel {
            // Remember which brush these settings started from, and whether
            // they still match it.
            if let Some(i) = self.brush_index {
                self.brush_source = Some(i);
            }
            let source = self.brush_source.filter(|&i| i < self.library.brushes.len());
            self.brush_index = source.filter(|&i| self.library.brushes[i].settings == self.brush);
        }
    }

    /// Keeps one preview texture per layer, redrawn when the layer's pixels change.
    fn sync_thumbnails(&mut self, ctx: &egui::Context) {
        let paper = self.doc.paper;
        for layer in self.doc.layers() {
            if self.thumbnails.get(&layer.id).is_some_and(|(version, _)| *version == layer.version) {
                continue;
            }
            let (w, h, rgba) = layer.thumbnail(THUMB_SIZE.0 * 2, THUMB_SIZE.1 * 2, paper);
            let image = ColorImage::from_rgba_unmultiplied([w, h], &rgba);
            let texture = ctx.load_texture(format!("capa-{}", layer.id), image, TextureOptions::LINEAR);
            self.thumbnails.insert(layer.id, (layer.version, texture));
        }
        let alive: HashSet<u64> = self.doc.layers().iter().map(|l| l.id).collect();
        self.thumbnails.retain(|id, _| alive.contains(id));
    }

    /// `list_height`: how tall the list of layers is; `None` gives it all
    /// the height left in the panel.
    fn layers_panel(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>, list_height: Option<f32>) {
        self.sync_thumbnails(ui.ctx());
        widgets::title(ui, tr("Capas", "Layers"));
        let count = self.doc.layers().len();
        let active = self.doc.active_layer();
        let text = ui.visuals().strong_text_color();
        let faint = ui.visuals().weak_text_color();
        // The chosen group, if it still exists.
        self.active_group = self.active_group.filter(|&id| self.doc.group(id).is_some());
        let chosen_group = self.active_group;
        // What is picked together must still be there, with the one in hand among it.
        self.picked_layers.retain(|id| self.doc.layers().iter().any(|layer| layer.id == *id));
        self.picked_groups.retain(|id| self.doc.group(*id).is_some());
        if self.picked_count() < 2 || !self.is_picked(self.in_hand()) {
            self.clear_picks();
        }
        let many = self.picked_count() > 1;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let tool = |ui: &mut egui::Ui, name: &str, enabled: bool, tip: &str| {
                let button = ui.add_enabled_ui(enabled, |ui| widgets::icon_button(ui, name, LAYER_BUTTON, false)).inner;
                button.on_hover_text(tip).on_disabled_hover_text(tip).clicked()
            };
            if tool(ui, "mas", true, tr("Nueva capa (Ctrl+Mayús+N)", "New layer (Ctrl+Shift+N)")) {
                commands.push(Command::LayerAdd);
            }
            let tip = if many {
                tr("Duplicar todo lo seleccionado (Ctrl+J)", "Duplicate everything selected (Ctrl+J)")
            } else if chosen_group.is_some() {
                tr("Duplicar el grupo con todo lo que contiene (Ctrl+J)", "Duplicate the group with everything in it (Ctrl+J)")
            } else {
                tr("Duplicar capa (Ctrl+J)", "Duplicate layer (Ctrl+J)")
            };
            if tool(ui, "duplicar", true, tip) {
                commands.push(Command::LayerDuplicate);
            }
            let tip = if many {
                tr("Agrupar: mete todo lo seleccionado en un grupo nuevo, en el mismo orden", "Group: puts everything selected into a new group, in the same order")
            } else if chosen_group.is_some() {
                tr("Agrupar: mete este grupo dentro de un grupo nuevo", "Group: puts this group inside a new group")
            } else {
                tr("Agrupar: pone la capa en un grupo nuevo\n(Ctrl + clic o Mayús + clic en la lista para elegir varias capas)", "Group: puts the layer in a new group\n(Ctrl + click or Shift + click in the list to choose several layers)")
            };
            if tool(ui, "carpetaNueva", true, tip) {
                commands.push(Command::LayerGroup);
            }
            match chosen_group {
                // A group is chosen: the arrows move all of it.
                Some(id) => {
                    if tool(ui, "subir", true, tr("Subir el grupo (en el borde del grupo que lo contiene, sale de él)", "Move the group up (at the edge of the group it is in, it leaves it)")) {
                        self.doc.move_group(id, true);
                    }
                    if tool(ui, "bajar", true, tr("Bajar el grupo (en el borde del grupo que lo contiene, sale de él)", "Move the group down (at the edge of the group it is in, it leaves it)")) {
                        self.doc.move_group(id, false);
                    }
                    let tip = if many { tr("Combinar todo lo seleccionado en una sola capa", "Merge everything selected into a single layer") } else { tr("Combinar el grupo en una sola capa", "Merge the group into a single layer") };
                    if tool(ui, "fusionar", true, tip) {
                        commands.push(Command::LayerMerge);
                    }
                    if tool(ui, "quitar", true, tr("Desagrupar: las capas y los grupos de dentro se quedan", "Ungroup: the layers and groups inside stay")) {
                        self.doc.ungroup(id);
                        self.active_group = None;
                    }
                }
                None => {
                    let grouped = self.doc.active().group != 0;
                    let tip = if grouped { tr("Subir capa (en el borde del grupo, sale de él)", "Move layer up (at the edge of the group, it leaves it)") } else { tr("Subir capa", "Move layer up") };
                    if tool(ui, "subir", active + 1 < count || grouped, tip) {
                        commands.push(Command::LayerMove(true));
                    }
                    let tip = if grouped { tr("Bajar capa (en el borde del grupo, sale de él)", "Move layer down (at the edge of the group, it leaves it)") } else { tr("Bajar capa", "Move layer down") };
                    if tool(ui, "bajar", active > 0 || grouped, tip) {
                        commands.push(Command::LayerMove(false));
                    }
                    let tip = if many { tr("Combinar todo lo seleccionado en una sola capa", "Merge everything selected into a single layer") } else { tr("Combinar con la capa inferior", "Merge with the layer below") };
                    if tool(ui, "fusionar", many || active > 0, tip) {
                        commands.push(Command::LayerMerge);
                    }
                    if tool(ui, "quitar", count > 1, if many { tr("Eliminar todo lo seleccionado", "Delete everything selected") } else { tr("Eliminar capa", "Delete layer") }) {
                        commands.push(Command::LayerDelete);
                    }
                }
            }
        });

        // Flipping, close at hand: the selection if there is one, else the layer.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let what = if self.doc.selection().is_some() { tr("la selección", "the selection") } else { self.reach_name() };
            for (name, horizontal, way) in [("voltearH", true, tr("horizontalmente", "horizontally")), ("voltearV", false, tr("verticalmente", "vertically"))] {
                if widgets::icon_button(ui, name, LAYER_BUTTON, false).on_hover_text(trfmt!("Voltear {what} {way}", "Flip {what} {way}")).clicked() {
                    commands.push(Command::FlipContents(horizontal));
                }
            }
            ui.weak(tr("Voltear", "Flip"));
            ui.add_space(8.0);
            let has_mask = self.doc.active().mask.is_some();
            let tip = if has_mask {
                tr("Máscara de capa: trabajar en la máscara o en la capa", "Layer mask: work on the mask or on the layer")
            } else if self.doc.selection().is_some() {
                tr("Añadir máscara desde la selección: oculta lo de fuera sin borrarlo", "Add a mask from the selection: hides what is outside without erasing it")
            } else {
                tr("Añadir máscara: oculta partes de la capa sin borrarlas", "Add a mask: hides parts of the layer without erasing them")
            };
            let button = ui
                .add_enabled_ui(chosen_group.is_none(), |ui| widgets::icon_button(ui, "mascara", LAYER_BUTTON, self.mask_editing))
                .inner;
            if button.on_hover_text(tip).clicked() {
                if has_mask {
                    self.mask_editing = !self.mask_editing;
                } else {
                    commands.push(Command::MaskAdd);
                }
            }
            ui.weak(tr("Máscara", "Mask"));
        });

        // Properties of the chosen group, or of the active layer; they fold
        // away to leave the room to the list.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let mut open = !self.fold_properties;
            widgets::fold_arrow(ui, &mut open, tr("los ajustes de la capa", "the layer settings"));
            let label = widgets::caption(ui, if chosen_group.is_some() { tr("Ajustes del grupo", "Group settings") } else { tr("Ajustes de la capa", "Layer settings") });
            if label.interact(Sense::click()).clicked() {
                open = !open;
            }
            self.fold_properties = !open;
        });
        let percent = |v: f64, _: std::ops::RangeInclusive<usize>| format!("{:.0} %", v * 100.0);
        if self.fold_properties {
            // Folded away: the list takes the room.
        } else if let Some(before) = chosen_group.and_then(|id| self.doc.group(id).cloned()) {
            let mut group = before.clone();
            let mut continuous = false;
            egui::Grid::new("grupo_activo").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                ui.label(tr("Grupo", "Group"));
                let name = ui.add(egui::TextEdit::singleline(&mut group.name).desired_width(150.0));
                continuous |= name.has_focus();
                ui.end_row();
                ui.label(tr("Modo", "Mode"));
                egui::ComboBox::from_id_salt("modo_fusion_grupo").selected_text(group.blend.name()).show_ui(ui, |ui| {
                    for mode in BlendMode::ALL {
                        ui.selectable_value(&mut group.blend, mode, mode.name());
                    }
                });
                ui.end_row();
            });
            let slider = ui.add(Deslizador::new(&mut group.opacity, 0.0..=1.0).label(tr("Opacidad", "Opacity")).custom_formatter(percent));
            continuous |= slider.dragged();
            ui.label(if group.blend == BlendMode::Normal {
                tr("En modo normal, cada capa del grupo se mezcla por su cuenta con lo de abajo.", "In normal mode, each layer of the group blends on its own with what is below.")
            } else {
                tr("Las capas del grupo se combinan entre sí y el resultado se mezcla con lo de abajo.", "The layers of the group are combined with each other and the result blends with what is below.")
            });
            if group != before {
                self.doc.set_group(group, self.prop_edit_active);
                self.prop_edit_active = continuous;
            } else if !continuous {
                self.prop_edit_active = false;
            }
        } else {
            self.active_layer_props(ui, active);
        }
        self.layer_list(ui, active, text, faint, list_height);
    }

    /// Name, blend mode, opacity and switches of the active layer.
    fn active_layer_props(&mut self, ui: &mut egui::Ui, active: usize) {
        let before = self.doc.active().props.clone();
        let mut props = before.clone();
        let mut continuous = false;
        let percent = |v: f64, _: std::ops::RangeInclusive<usize>| format!("{:.0} %", v * 100.0);
        egui::Grid::new("capa_activa").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
            ui.label(tr("Nombre", "Name"));
            let name = ui.add(egui::TextEdit::singleline(&mut props.name).desired_width(150.0));
            continuous |= name.has_focus();
            ui.end_row();
            ui.label(tr("Modo", "Mode"));
            egui::ComboBox::from_id_salt("modo_fusion")
                .selected_text(props.blend.name())
                .show_ui(ui, |ui| {
                    for mode in BlendMode::ALL {
                        ui.selectable_value(&mut props.blend, mode, mode.name());
                    }
                });
            ui.end_row();
        });
        let slider = ui.add(Deslizador::new(&mut props.opacity, 0.0..=1.0).label(tr("Opacidad", "Opacity")).custom_formatter(percent));
        continuous |= slider.dragged();
        widgets::switch_row(ui, &mut props.alpha_lock, tr("Bloquear transparencia", "Lock transparency"))
            .on_hover_text(tr("Pinta solo sobre lo que ya está dibujado en la capa", "Paints only over what is already drawn on the layer"));
        widgets::switch_row(ui, &mut props.reference, tr("Capa de referencia", "Reference layer"))
            .on_hover_text(tr("El relleno y la varita mágica pueden guiarse solo por las capas de referencia.\nMarca aquí tu lineart y pinta en otra capa.", "The fill and the magic wand can go by the reference layers only.\nMark your line art here and paint on another layer."));
        ui.add_enabled_ui(active > 0, |ui| {
            widgets::switch_row(ui, &mut props.clip, tr("Recortar a la capa inferior", "Clip to the layer below"))
                .on_hover_text(tr("La capa solo se ve donde la capa de debajo tiene dibujo.\nÚtil para sombras y luces sin salirse del color base.", "The layer only shows where the layer below has something drawn.\nUseful for shadows and lights that stay inside the base colour."));
        });
        if props != before {
            self.doc.set_layer_props(active, props, self.prop_edit_active);
            self.prop_edit_active = continuous;
        } else if !continuous {
            self.prop_edit_active = false;
        }
        // The layer's mask, when it has one.
        if let Some(enabled) = self.doc.active().mask.as_ref().map(|mask| mask.props.visible) {
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label(tr("Máscara:", "Mask:"));
                ui.selectable_value(&mut self.mask_editing, false, tr("Capa", "Layer")).on_hover_text(tr("El pincel y el borrador pintan la capa", "The brush and the eraser paint the layer"));
                ui.selectable_value(&mut self.mask_editing, true, tr("Máscara", "Mask"))
                    .on_hover_text(tr("El borrador oculta y el pincel vuelve a mostrar, sin borrar nada", "The eraser hides and the brush shows again, without erasing anything"));
            });
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let mut on = enabled;
                if widgets::switch_row(ui, &mut on, tr("Activa", "On")).on_hover_text(tr("Desmarcada, la capa se ve entera sin perder la máscara", "Switched off, the whole layer shows without losing the mask")).changed() {
                    self.doc.set_mask_enabled(on);
                }
                if ui.small_button(tr("Invertir", "Invert")).clicked() {
                    self.doc.invert_mask();
                }
                if ui.small_button(tr("Aplicar", "Apply")).on_hover_text(tr("Borra de la capa lo oculto y quita la máscara", "Erases what is hidden from the layer and removes the mask")).clicked() {
                    self.doc.apply_mask();
                }
                if ui.small_button(tr("Eliminar", "Delete")).on_hover_text(tr("Quita la máscara; la capa vuelve a verse entera", "Removes the mask; the whole layer shows again")).clicked() {
                    self.doc.remove_mask();
                }
            });
        }
    }

    /// Hides the background, which leaves the picture transparent, or shows it again.
    fn toggle_paper(&mut self) {
        self.doc.set_paper(self.doc.paper, !self.doc.paper_visible);
        self.status = if self.doc.paper_visible {
            tr("Fondo visible.", "Background on show.").into()
        } else {
            tr("Fondo oculto: el dibujo es transparente donde no hay nada pintado, y así se exporta en PNG.", "Background hidden: the drawing is transparent where nothing is painted, and that is how it is exported as PNG.").into()
        };
    }

    /// The stack, top layer first: visibility, preview, name. A group shows as
    /// a heading above its layers, which are set in from the edge.
    fn layer_list(&mut self, ui: &mut egui::Ui, active: usize, text: Color32, faint: Color32, height: Option<f32>) {
        let chosen_group = self.active_group;
        ui.add_space(4.0);
        self.list_top = ui.cursor().top();
        let mut select = None;
        let mut select_mask = None;
        let mut toggle = None;
        let mut select_group = None;
        let mut toggle_group = None;
        let mut fold_group = None;
        // A right click on a row, and what was asked for from its menu.
        let mut pointed = None;
        let mut menu = None;
        // The background: its eye, and the colour asked for from its menu.
        let mut toggle_paper = false;
        let mut paper_colour = None;
        let modifiers = ui.input(|i| i.modifiers);
        let picked = self.picked_count();
        let can_delete = {
            let (layers, groups) = self.picks();
            let goes = |layer: &sharkpaint::engine::Layer| {
                layers.contains(&layer.id) || self.doc.group_chain(layer.group).iter().any(|id| groups.contains(id))
            };
            !self.doc.layers().iter().all(goes)
        };
        // Dragging a row to another place in the list.
        let dragging = self.layer_drag;
        // Dragging one of several picked rows takes them all.
        let drags_all = picked > 1
            && match dragging {
                Some(Dragged::Layer(id)) => self.is_picked(Pick::Layer(id)),
                Some(Dragged::Group(id)) => self.is_picked(Pick::Group(id)),
                None => false,
            };
        let mut started = None;
        let mut drop: Option<ListDrop> = None;
        let list = egui::ScrollArea::vertical().id_salt("lista_capas").auto_shrink([false, false]);
        // With a set height the list keeps to it, inside a panel that scrolls.
        let list = match height {
            Some(height) => list.max_height(height).min_scrolled_height(height),
            None => list,
        };
        list.show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let layers = self.doc.layers();
            let mut rows: Vec<(Rect, ListRow)> = Vec::new();
            // Each layer's groups, the outermost first.
            let chain_of = |layer: &sharkpaint::engine::Layer| {
                let mut chain = self.doc.group_chain(layer.group);
                chain.reverse();
                chain
            };
            for (i, layer) in layers.iter().enumerate().rev() {
                let chain = chain_of(layer);
                let above = layers.get(i + 1).map(chain_of).unwrap_or_default();
                let shared = chain.iter().zip(&above).take_while(|(a, b)| a == b).count();
                let folded = |id: &u64| self.doc.group(*id).is_some_and(|g| g.collapsed);
                let hidden = |id: &u64| self.doc.group(*id).is_some_and(|g| !g.visible);
                // A heading goes above the topmost layer of each group that
                // starts here, unless a group around it is folded.
                for (depth, id) in chain.iter().enumerate().skip(shared) {
                    if chain[..depth].iter().any(folded) {
                        break;
                    }
                    let Some(group) = self.doc.group(*id) else { continue };
                    let ink = if group.visible && !chain[..depth].iter().any(hidden) { text } else { faint };
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        ui.add_space(12.0 * depth as f32);
                        let (eye, tip) = if group.visible { ("ojo", tr("Ocultar grupo", "Hide group")) } else { ("ojoCerrado", tr("Mostrar grupo", "Show group")) };
                        let button = egui::Button::image(icon(eye, 16.0, ink)).frame(false).min_size(Vec2::new(26.0, 26.0));
                        if ui.add(button).on_hover_text(tip).clicked() {
                            toggle_group = Some(group.id);
                        }
                        let (row, response) =
                            ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::click_and_drag());
                        rows.push((row, ListRow::Heading(group.id)));
                        if response.drag_started() {
                            started = Some(Dragged::Group(group.id));
                        }
                        let painter = ui.painter().with_clip_rect(row);
                        let selected = chosen_group == Some(group.id);
                        let also = self.picked_groups.contains(&group.id);
                        if selected {
                            painter.rect_filled(row, 4.0, ui.visuals().selection.bg_fill);
                        } else if also {
                            painter.rect_filled(row, 4.0, ui.visuals().selection.bg_fill.gamma_multiply(0.5));
                        } else if response.hovered() {
                            painter.rect_filled(row, 4.0, ui.visuals().widgets.hovered.weak_bg_fill);
                        }
                        let ink = if selected { ui.visuals().selection.stroke.color } else { ink };
                        // The arrow folds the group; the rest of the row chooses it.
                        let arrow = Rect::from_min_size(row.min, Vec2::new(20.0, row.height()));
                        widgets::paint_fold(&painter, arrow.center(), !group.collapsed, ink);
                        let folder = Rect::from_center_size(Pos2::new(row.left() + 30.0, row.center().y), Vec2::splat(16.0));
                        icon("carpeta", 16.0, ink).paint_at(ui, folder);
                        let members = self.doc.group_range(group.id).map_or(0, |(first, last)| last - first + 1);
                        let mut label = group.name.clone();
                        if group.collapsed {
                            label.push_str(&format!(" ({members})"));
                        }
                        if group.blend != BlendMode::Normal {
                            label.push_str(&format!(" · {}", group.blend.name()));
                        }
                        if group.opacity < 1.0 {
                            label.push_str(&format!(" · {:.0} %", group.opacity * 100.0));
                        }
                        painter.text(
                            Pos2::new(row.left() + 44.0, row.center().y),
                            egui::Align2::LEFT_CENTER,
                            label,
                            egui::FontId::proportional(13.0),
                            ink,
                        );
                        if response.clicked() {
                            let on_arrow = response.interact_pointer_pos().is_some_and(|pos| arrow.contains(pos));
                            if on_arrow {
                                fold_group = Some((group.id, !group.collapsed));
                            } else {
                                select_group = Some(group.id);
                            }
                        }
                        if response.secondary_clicked() {
                            pointed = Some(Pick::Group(group.id));
                        }
                        let many = if also { picked } else { 1 };
                        // A group can go as long as some layer is left outside it.
                        let deletable = if many > 1 { can_delete } else { members < layers.len() };
                        response.context_menu(|ui| menu = row_menu(ui, true, many, deletable, true).or(menu));
                    });
                }
                if chain.iter().any(folded) {
                    continue;
                }
                let props = &layer.props;
                let shown = props.visible && !chain.iter().any(hidden);
                let ink = if shown { text } else { faint };
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    // Set in once for every group the layer is in.
                    ui.add_space(12.0 * chain.len() as f32);
                    let (eye, tip) = if props.visible {
                        ("ojo", tr("Ocultar capa", "Hide layer"))
                    } else {
                        ("ojoCerrado", tr("Mostrar capa", "Show layer"))
                    };
                    let button = egui::Button::image(icon(eye, 16.0, ink))
                        .frame(false)
                        .min_size(Vec2::new(26.0, ROW_HEIGHT));
                    if ui.add(button).on_hover_text(tip).clicked() {
                        toggle = Some(i);
                    }

                    let size = Vec2::new(ui.available_width(), ROW_HEIGHT);
                    let (row, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
                    rows.push((row, ListRow::Layer(i)));
                    if response.drag_started() {
                        started = Some(Dragged::Layer(layer.id));
                    }
                    let painter = ui.painter().with_clip_rect(row);
                    let selected = i == active && chosen_group.is_none();
                    let also = self.picked_layers.contains(&layer.id);
                    if selected {
                        painter.rect_filled(row, 4.0, ui.visuals().selection.bg_fill);
                    } else if also {
                        painter.rect_filled(row, 4.0, ui.visuals().selection.bg_fill.gamma_multiply(0.5));
                    } else if response.hovered() {
                        painter.rect_filled(row, 4.0, ui.visuals().widgets.hovered.weak_bg_fill);
                    }

                    // Preview, fitted inside a fixed slot so every row lines up.
                    // A clipped layer is indented, with a bar tying it to its base.
                    let indent = if props.clip && i > 0 { 12.0 } else { 0.0 };
                    if indent > 0.0 {
                        let x = row.left() + 6.0;
                        painter.line_segment(
                            [Pos2::new(x, row.top() + 4.0), Pos2::new(x, row.bottom() + 2.0)],
                            Stroke::new(2.0, ui.visuals().selection.bg_fill.gamma_multiply(1.6)),
                        );
                    }
                    let slot = Rect::from_min_size(
                        row.min + Vec2::new(4.0 + indent, (ROW_HEIGHT - THUMB_SIZE.1 as f32) * 0.5),
                        Vec2::new(THUMB_SIZE.0 as f32, THUMB_SIZE.1 as f32),
                    );
                    if let Some((_, texture)) = self.thumbnails.get(&layer.id) {
                        let [w, h] = texture.size();
                        let fit = (slot.width() / w as f32).min(slot.height() / h as f32);
                        let thumb = Rect::from_center_size(slot.center(), Vec2::new(w as f32, h as f32) * fit);
                        let tint = if props.visible { theme::SIN_TINTE } else { theme::contraste_claro(90) };
                        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                        painter.image(texture.id(), thumb, uv, tint);
                        let border = if selected { theme::ACENTO } else { theme::BORDE };
                        painter.rect_stroke(thumb, 1.0, Stroke::new(1.0, border), egui::StrokeKind::Outside);
                    }

                    // A layer with a mask shows it as a chip beside the preview;
                    // a click on the chip chooses the mask to work on.
                    let chip = layer.mask.as_ref().map(|mask| {
                        let chip = Rect::from_min_size(slot.right_top() + Vec2::new(5.0, 0.0), Vec2::new(26.0, slot.height()));
                        let working = selected && self.mask_editing;
                        painter.rect_filled(chip, 3.0, if mask.props.visible { theme::TEXTO } else { theme::TEXTO_DESACTIVADO });
                        icon("mascara", 16.0, theme::FONDO).paint_at(ui, Rect::from_center_size(chip.center(), Vec2::splat(16.0)));
                        if !mask.props.visible {
                            // Struck through while it is switched off.
                            painter.line_segment([chip.left_bottom(), chip.right_top()], Stroke::new(2.0, theme::ERROR));
                        }
                        let border = if working { theme::BIOLUZ } else { theme::TEXTO_DESACTIVADO };
                        painter.rect_stroke(chip, 3.0, Stroke::new(if working { 2.0 } else { 1.0 }, border), egui::StrokeKind::Outside);
                        chip
                    });
                    let ink = if selected { ui.visuals().selection.stroke.color } else { ink };
                    let left = chip.map_or(slot.right(), |chip| chip.right()) + 8.0;
                    let detail = (props.blend != BlendMode::Normal || props.opacity < 1.0)
                        .then(|| format!("{} · {:.0} %", props.blend.name(), props.opacity * 100.0));
                    let name_y = if detail.is_some() { row.center().y - 8.0 } else { row.center().y };
                    painter.text(
                        Pos2::new(left, name_y),
                        egui::Align2::LEFT_CENTER,
                        &props.name,
                        egui::FontId::proportional(13.0),
                        ink,
                    );
                    if let Some(detail) = detail {
                        painter.text(
                            Pos2::new(left, row.center().y + 9.0),
                            egui::Align2::LEFT_CENTER,
                            detail,
                            egui::FontId::proportional(11.0),
                            ink.gamma_multiply(0.7),
                        );
                    }
                    if props.alpha_lock {
                        let at = Rect::from_center_size(
                            Pos2::new(row.right() - 14.0, row.center().y),
                            Vec2::splat(14.0),
                        );
                        icon("candado", 14.0, ink).paint_at(ui, at);
                    }
                    if props.reference {
                        let taken = props.alpha_lock as u8 + layer.text.is_some() as u8;
                        let at = Rect::from_center_size(
                            Pos2::new(row.right() - 14.0 - 18.0 * taken as f32, row.center().y),
                            Vec2::splat(14.0),
                        );
                        icon("referencia", 14.0, ink).paint_at(ui, at);
                    }
                    if layer.text.is_some() {
                        // A text layer wears the text tool's mark.
                        let x = row.right() - if props.alpha_lock { 32.0 } else { 14.0 };
                        let at = Rect::from_center_size(Pos2::new(x, row.center().y), Vec2::splat(14.0));
                        icon("texto", 14.0, ink).paint_at(ui, at);
                    }
                    if response.clicked() {
                        select = Some(i);
                        let on_chip = chip.zip(response.interact_pointer_pos()).is_some_and(|(chip, pos)| chip.expand(2.0).contains(pos));
                        select_mask = Some(on_chip);
                    }
                    if response.secondary_clicked() {
                        pointed = Some(Pick::Layer(layer.id));
                    }
                    let many = if also { picked } else { 1 };
                    let deletable = if many > 1 { can_delete } else { layers.len() > 1 };
                    response.context_menu(|ui| menu = row_menu(ui, false, many, deletable, i > 0).or(menu));
                    // What is being dragged is marked, with its whole group.
                    let carried = match dragging {
                        _ if drags_all => also || chain.iter().any(|id| self.picked_groups.contains(id)),
                        Some(Dragged::Layer(id)) => id == layer.id,
                        Some(Dragged::Group(id)) => chain.contains(&id),
                        None => false,
                    };
                    if carried {
                        painter.rect_filled(row, 4.0, theme::contraste_oscuro(110));
                    }
                });
            }
            // Under everything, the background: it can be hidden, which leaves
            // the picture transparent, or given another colour; it is not a
            // layer to paint on.
            let (paper, shown) = (self.doc.paper, self.doc.paper_visible);
            let ink = if shown { text } else { faint };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let (eye, tip) = if shown {
                    ("ojo", tr("Ocultar el fondo: el dibujo queda transparente, también al exportarlo", "Hide the background: the drawing becomes transparent, in what you export too"))
                } else {
                    ("ojoCerrado", tr("Mostrar el fondo", "Show the background"))
                };
                let button = egui::Button::image(icon(eye, 16.0, ink)).frame(false).min_size(Vec2::new(26.0, ROW_HEIGHT));
                if ui.add(button).on_hover_text(tip).clicked() {
                    toggle_paper = true;
                }
                let (row, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_HEIGHT), Sense::click());
                let painter = ui.painter().with_clip_rect(row);
                if response.hovered() {
                    painter.rect_filled(row, 4.0, ui.visuals().widgets.hovered.weak_bg_fill);
                }
                let slot = Rect::from_min_size(
                    row.min + Vec2::new(4.0, (ROW_HEIGHT - THUMB_SIZE.1 as f32) * 0.5),
                    Vec2::new(THUMB_SIZE.0 as f32, THUMB_SIZE.1 as f32),
                );
                let size = Vec2::new(self.doc.width as f32, self.doc.height as f32);
                let thumb = Rect::from_center_size(slot.center(), size * (slot.width() / size.x).min(slot.height() / size.y));
                if shown {
                    painter.rect_filled(thumb, 0.0, Color32::from_rgb(paper[0], paper[1], paper[2]));
                } else {
                    widgets::paint_chequer(&painter.with_clip_rect(thumb), thumb, 6.0);
                }
                painter.rect_stroke(thumb, 1.0, Stroke::new(1.0, theme::BORDE), egui::StrokeKind::Outside);
                let left = slot.right() + 8.0;
                let name_y = if shown { row.center().y } else { row.center().y - 8.0 };
                painter.text(Pos2::new(left, name_y), egui::Align2::LEFT_CENTER, tr("Fondo", "Background"), egui::FontId::proportional(13.0), ink);
                if !shown {
                    painter.text(
                        Pos2::new(left, row.center().y + 9.0),
                        egui::Align2::LEFT_CENTER,
                        tr("Transparente", "Transparent"),
                        egui::FontId::proportional(11.0),
                        ink.gamma_multiply(0.7),
                    );
                }
                let response = response.on_hover_text(tr(
                    "El fondo del dibujo. Con el ojo cerrado, el dibujo queda transparente y se exporta sin fondo.\nClic derecho: cambiar su color.",
                    "The background of the drawing. With the eye closed, the drawing is transparent and is exported without a background.\nRight click: change its colour.",
                ));
                response.context_menu(|ui| {
                    let toggle = if shown { tr("Ocultar el fondo (transparente)", "Hide the background (transparent)") } else { tr("Mostrar el fondo", "Show the background") };
                    if ui.button(toggle).clicked() {
                        toggle_paper = true;
                        ui.close();
                    }
                    ui.separator();
                    if ui.add_enabled(paper != self.color, egui::Button::new(tr("Usar el color actual como fondo", "Use the current colour as the background"))).clicked() {
                        paper_colour = Some(self.color);
                        ui.close();
                    }
                    if ui.add_enabled(paper != [255; 3], egui::Button::new(tr("Fondo blanco", "White background"))).clicked() {
                        paper_colour = Some([255; 3]);
                        ui.close();
                    }
                });
            });
            // A line shows where the dragged row would land.
            if let Some(dragged) = dragging {
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                let list = ui.clip_rect();
                let pointer = ui.input(|i| i.pointer.interact_pos()).filter(|pos| list.x_range().contains(pos.x));
                drop = pointer.and_then(|pos| list_drop(dragged, pos, &rows, &self.doc, list.left()));
                if let Some(target) = &drop {
                    let from = list.left() + 28.0 + 12.0 * self.doc.group_depth(target.group) as f32;
                    ui.painter().line_segment(
                        [Pos2::new(from, target.line_y), Pos2::new(list.right() - 2.0, target.line_y)],
                        Stroke::new(2.0, theme::BIOLUZ),
                    );
                }
            }
        });
        if started.is_some() {
            self.layer_drag = started;
        }
        if let Some(dragged) = self.layer_drag {
            let (released, down) = ui.input(|i| (i.pointer.any_released(), i.pointer.any_down()));
            if released || !down {
                self.layer_drag = None;
                match (dragged, drop) {
                    (_, Some(target)) if drags_all => {
                        let (layers, groups) = self.picks();
                        self.doc.place_together(&layers, &groups, target.gap, target.group);
                    }
                    (Dragged::Layer(id), Some(target)) => {
                        if let Some(from) = self.doc.layers().iter().position(|l| l.id == id) {
                            self.doc.place_layer(from, target.gap, target.group);
                        }
                    }
                    (Dragged::Group(id), Some(target)) => {
                        self.doc.place_group(id, target.gap, target.group);
                    }
                    _ => {}
                }
            }
        }
        if let Some(i) = toggle {
            let mut props = self.doc.layers()[i].props.clone();
            props.visible = !props.visible;
            self.doc.set_layer_props(i, props, false);
        }
        if toggle_paper {
            self.toggle_paper();
        }
        if let Some(colour) = paper_colour {
            // A new colour is there to be seen: the background comes back on show.
            self.doc.set_paper(colour, true);
        }
        if let Some(i) = select {
            let id = self.doc.layers()[i].id;
            if modifiers.shift && self.active_group.is_none() && i != active {
                // Everything from the layer in hand to this one.
                let (low, high) = (i.min(active), i.max(active));
                self.picked_layers = self.doc.layers()[low..=high].iter().map(|layer| layer.id).collect();
                self.picked_groups.clear();
            } else if modifiers.command {
                self.toggle_pick(Pick::Layer(id));
            } else {
                self.clear_picks();
                self.doc.set_active_layer(i);
                self.active_group = None;
                // A click on the row works on the layer; on its chip, on the mask.
                self.mask_editing = select_mask == Some(true);
            }
        }
        if let Some(id) = select_group {
            if modifiers.command {
                self.toggle_pick(Pick::Group(id));
            } else {
                self.clear_picks();
                self.active_group = Some(id);
            }
        }
        // A right click on a row that is not among those picked chooses it alone.
        if let Some(pick) = pointed.filter(|pick| !self.is_picked(*pick)) {
            self.clear_picks();
            self.take_in_hand(pick);
        }
        match menu {
            Some(RowMenu::Group) => self.group_picked(),
            Some(RowMenu::Delete) => match self.active_group.filter(|_| self.picked_count() < 2) {
                Some(id) => {
                    if self.doc.delete_together(&[], &[id]) {
                        self.active_group = None;
                    }
                }
                None => self.delete_picked(),
            },
            Some(RowMenu::Ungroup) => {
                if let Some(id) = self.active_group.take() {
                    self.doc.ungroup(id);
                }
            }
            Some(RowMenu::Duplicate) => self.duplicate_picked(),
            Some(RowMenu::Merge) => self.merge_picked(),
            None => {}
        }
        if let Some((id, collapsed)) = fold_group {
            self.doc.set_group_collapsed(id, collapsed);
        }
        if let Some(mut group) = toggle_group.and_then(|id| self.doc.group(id).cloned()) {
            group.visible = !group.visible;
            self.doc.set_group(group, false);
        }
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            // Quiet and small: it is read at a glance, not worked with.
            ui.style_mut().override_text_style = Some(egui::TextStyle::Small);
            ui.visuals_mut().override_text_color = Some(theme::TEXTO_SECUNDARIO);
            ui.label(format!("{} × {} px", self.doc.width, self.doc.height));
            ui.separator();
            ui.label(trfmt!("Zoom {:.0} %", "Zoom {:.0} %", self.view.zoom * 100.0));
            ui.separator();
            ui.label(trfmt!("Rotación {:.0}°", "Rotation {:.0}°", self.view.rotation.to_degrees()));
            ui.separator();
            if self.pen_seen {
                ui.label(trfmt!("Presión {:.0} %", "Pressure {:.0} %", self.last_pressure * 100.0));
            } else {
                ui.label(tr("Lápiz: sin detectar (usando ratón)", "Pen: not detected (using the mouse)"));
            }
            if self.doc.is_editing_mask() {
                ui.separator();
                ui.colored_label(theme::BIOLUZ, tr("Máscara: el borrador oculta, el pincel muestra", "Mask: the eraser hides, the brush shows"));
            }
            if !self.status.is_empty() {
                ui.separator();
                ui.label(&self.status);
            }
        });
    }

    /// Uploads the parts of the document that changed since the last frame.
    fn sync_texture(&mut self, ctx: &egui::Context) {
        let options = TextureOptions {
            magnification: if self.view.zoom >= 3.0 { TextureFilter::Nearest } else { TextureFilter::Linear },
            minification: TextureFilter::Linear,
            ..Default::default()
        };
        let size = [self.doc.width, self.doc.height];
        let stale = self.texture.as_ref().is_none_or(|t| t.size() != size) || self.reduced.len() != REDUCED_LEVELS;
        let dirty = if stale {
            self.doc.take_dirty();
            Some(self.doc.bounds())
        } else {
            self.doc.take_dirty()
        };
        if let Some(dirty) = dirty {
            // Whole blocks of the coarsest level, so every level can be rebuilt
            // from the pixels fetched here.
            let block = 1 << REDUCED_LEVELS;
            let area = IRect::new(
                dirty.x0 / block * block,
                dirty.y0 / block * block,
                ((dirty.x1 + block - 1) / block * block).min(size[0] as i32),
                ((dirty.y1 + block - 1) / block * block).min(size[1] as i32),
            );
            let mut pixels = self.doc.render_view_rgba8(area, theme::CUADROS);
            let (mut w, mut h) = (area.width(), area.height());
            let (mut x, mut y) = (area.x0 as usize, area.y0 as usize);
            let image = ColorImage::from_rgba_unmultiplied([w, h], &pixels);
            match (&mut self.texture, stale) {
                (Some(texture), false) => texture.set_partial([x, y], image, options),
                _ => self.texture = Some(ctx.load_texture("lienzo", image, options)),
            }
            if stale {
                self.reduced.clear();
            }
            for level in 0..REDUCED_LEVELS {
                (pixels, w, h) = halved(&pixels, w, h);
                (x, y) = (x / 2, y / 2);
                let image = ColorImage::from_rgba_unmultiplied([w, h], &pixels);
                match self.reduced.get_mut(level) {
                    Some(texture) => texture.set_partial([x, y], image, TextureOptions::LINEAR),
                    None => self.reduced.push(ctx.load_texture(
                        format!("lienzo_reducido_{level}"),
                        image,
                        TextureOptions::LINEAR,
                    )),
                }
            }
        } else if let Some(texture) = &mut self.texture {
            if self.texture_options != options {
                // Filtering changes with zoom; re-upload a single pixel to apply it.
                let image = ColorImage::from_rgba_unmultiplied(
                    [1, 1],
                    &self.doc.render_view_rgba8(IRect::new(0, 0, 1, 1), theme::CUADROS),
                );
                texture.set_partial([0, 0], image, options);
            }
        }
        self.texture_options = options;
    }

    fn begin_stroke(&mut self, at: Pos2, pressure: f32) {
        if self.tool == Tool::Pincel {
            self.note_color();
        }
        let brush = self.active_brush().clone();
        self.doc.view_scale = self.view.zoom;
        let point = StrokePoint::new(at.x, at.y, pressure);
        match self.tool {
            Tool::Difuminar => self.doc.begin_smudge(&brush, point),
            tool => self.doc.begin_stroke(&brush, self.color, tool == Tool::Borrador, point),
        }
    }

    /// Puts an image on a new layer, centred, shrunk to fit if it is larger
    /// than the canvas. `rgba` is 8-bit and not premultiplied.
    fn insert_image(&mut self, name: &str, width: usize, height: usize, rgba: Vec<u8>) {
        if width == 0 || height == 0 || rgba.len() != width * height * 4 {
            self.status = tr("La imagen no se pudo leer.", "The image could not be read.").into();
            return;
        }
        let fit = (self.doc.width as f64 / width as f64).min(self.doc.height as f64 / height as f64);
        let (mut width, mut height, mut rgba) = (width, height, rgba);
        let mut note = String::new();
        if fit < 1.0 {
            let (w, h) = (
                ((width as f64 * fit).round() as u32).max(1),
                ((height as f64 * fit).round() as u32).max(1),
            );
            let Some(source) = image::RgbaImage::from_raw(width as u32, height as u32, rgba) else { return };
            let scaled = image::imageops::resize(&source, w, h, image::imageops::FilterType::Lanczos3);
            (width, height, rgba) = (w as usize, h as usize, scaled.into_raw());
            note = trfmt!(" (reducida al {:.0} % para caber en el lienzo)", " (shrunk to {:.0} % to fit the canvas)", fit * 100.0);
        }
        let x = (self.doc.width as i32 - width as i32) / 2;
        let y = (self.doc.height as i32 - height as i32) / 2;
        self.doc.add_image_layer(name, width, height, &rgba, x, y);
        // The move tool is what comes next: placing the image.
        self.tool = Tool::Mover;
        self.status = trfmt!("Imagen insertada en una capa nueva{note}. Arrástrala para colocarla.", "Image inserted on a new layer{note}. Drag it into place.");
    }

    fn insert_image_file(&mut self, path: &std::path::Path) {
        match image::open(path) {
            Ok(decoded) => {
                let rgba = decoded.into_rgba8();
                let name = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| tr("Imagen", "Image").into());
                let (w, h) = (rgba.width() as usize, rgba.height() as usize);
                self.insert_image(&name, w, h, rgba.into_raw());
            }
            Err(e) => self.status = trfmt!("No se pudo abrir {}: {e}", "Could not open {}: {e}", path.display()),
        }
    }

    fn pick_image_file(&mut self) {
        let picked = rfd::FileDialog::new()
            .set_title(tr("Insertar imagen", "Insert image"))
            .add_filter(tr("Imágenes", "Images"), &["png", "jpg", "jpeg", "webp", "bmp", "gif"])
            .pick_file();
        if let Some(path) = picked {
            self.insert_image_file(&path);
        }
    }

    /// Copies the selected part of the active layer (all of it without a
    /// selection) to the clipboard; `cut` also removes it from the layer.
    fn copy(&mut self, cut: bool) {
        self.doc.end_stroke();
        let Some((rect, rgba)) = self.doc.copy_pixels() else {
            self.status = tr("No hay nada que copiar en la capa activa.", "There is nothing to copy on the active layer.").into();
            return;
        };
        // Also offer it to other applications; failing that is not a problem.
        if let Ok(mut clipboard) = arboard::Clipboard::new() {
            let _ = clipboard.set_image(arboard::ImageData {
                width: rect.width(),
                height: rect.height(),
                bytes: std::borrow::Cow::Borrowed(&rgba),
            });
        }
        self.clip = Some((rect, rgba));
        if cut {
            if self.doc.selection().is_some() {
                self.doc.clear_selection_contents();
            } else {
                self.doc.clear_active_layer();
            }
        }
        self.status = if cut { tr("Cortado.", "Cut.") } else { tr("Copiado.", "Copied.") }.into();
    }

    /// Pastes an image that arrived from the clipboard. What SharkPaint itself
    /// copied goes back exactly where it was; anything else is centred.
    fn paste_image(&mut self, width: usize, height: usize, rgba: Vec<u8>) {
        if self.pointer_on_references {
            self.add_reference(tr("Referencia pegada", "Pasted reference"), width, height, rgba);
            return;
        }
        match &self.clip {
            Some((rect, own)) if (rect.width(), rect.height()) == (width, height) => {
                let (rect, own) = (*rect, own.clone());
                self.doc.add_image_layer(tr("Capa pegada", "Pasted layer"), width, height, &own, rect.x0, rect.y0);
                self.tool = Tool::Mover;
                self.status = tr("Pegado en una capa nueva. Arrástrala para colocarla.", "Pasted on a new layer. Drag it into place.").into();
            }
            _ => self.insert_image(tr("Imagen pegada", "Pasted image"), width, height, rgba),
        }
    }

    /// Pastes whatever image is on the clipboard: the system's, or failing
    /// that the last thing copied here.
    fn paste_clipboard_image(&mut self) {
        let image = arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get_image());
        match (image, &self.clip) {
            (Ok(image), _) => self.paste_image(image.width, image.height, image.bytes.into_owned()),
            (Err(_), Some((rect, own))) => {
                let (w, h, own) = (rect.width(), rect.height(), own.clone());
                self.paste_image(w, h, own);
            }
            (Err(_), None) => self.status = tr("No hay ninguna imagen en el portapapeles.", "There is no image on the clipboard.").into(),
        }
    }

    /// Adds the brushes of an .abr brush file to the library and picks the first.
    fn import_abr(&mut self, path: &std::path::Path) {
        let before = self.library.brushes.len();
        match self.library.import_abr(path) {
            Ok(count) => {
                self.status = trfmt!("{count} pinceles importados de «{}».", "{count} brushes imported from “{}”.", path.file_name().unwrap_or_default().to_string_lossy());
                // New brushes are at the end; re-imported ones keep their place.
                if let Some(brush) = self.library.brushes.get(before) {
                    self.brush = brush.settings.clone();
                    self.brush_index = Some(before);
                    self.brush_source = Some(before);
                    self.tool = Tool::Pincel;
                    // Show the group that has just arrived.
                    self.brush_category = brush.category.clone();
                    self.brush_search.clear();
                }
                self.library.save();
            }
            Err(e) => self.status = trfmt!("No se pudieron importar los pinceles: {e}", "Could not import the brushes: {e}"),
        }
    }

    /// Clipboard shortcuts and files dropped on the window.
    fn incoming_images(&mut self, ctx: &egui::Context) {
        let (events, dropped) = ctx.input(|i| (i.events.clone(), i.raw.dropped_files.clone()));
        let typing = ctx.text_edit_focused();
        let pointer = ctx.input(|i| i.pointer.latest_pos());
        self.pointer_on_references = self.refs_rect.zip(pointer).is_some_and(|(rect, pos)| rect.contains(pos));
        for event in events {
            match event {
                Event::Copy if !typing => self.copy(false),
                Event::Cut if !typing => self.copy(true),
                Event::PasteImage(image) => {
                    let rgba: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
                    self.paste_image(image.size[0], image.size[1], rgba);
                }
                // The clipboard also had text, which wins; look for an image anyway
                // unless the text is headed for a text field.
                Event::Paste(_) if !typing => self.paste_clipboard_image(),
                _ => {}
            }
        }
        for file in dropped {
            let path = file.path().to_path_buf();
            if path.as_os_str().is_empty() {
                continue;
            }
            let on_references = self.pointer_on_references;
            if path.extension().is_some_and(|e| e.eq_ignore_ascii_case(PROJECT_EXTENSION) || e.eq_ignore_ascii_case("psd")) {
                self.status = tr("Para abrir un proyecto o un documento .psd usa Archivo → Abrir.", "To open a project or a .psd document use File → Open.").into();
            } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("abr")) {
                self.import_abr(&path);
            } else if on_references {
                // Dropped on the reference panel: it is for looking at, not drawing on.
                self.add_reference_file(&path);
            } else {
                self.insert_image_file(&path);
            }
        }
    }

    fn pick_color(&mut self, canvas: Pos2) {
        let (x, y) = (canvas.x.floor() as i32, canvas.y.floor() as i32);
        let rect = IRect::new(x, y, x + 1, y + 1);
        if rect.intersect(&self.doc.bounds()) == rect {
            let px = self.doc.render_rgba8(rect);
            self.color = [px[0], px[1], px[2]];
        }
    }

    fn canvas(&mut self, ui: &mut egui::Ui) {
        let (response, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        let viewport = response.rect;
        self.viewport = viewport;
        let doc_size = self.doc_size();
        if self.fit_pending && viewport.width() > 1.0 {
            self.view.fit(viewport, doc_size);
            self.fit_pending = false;
        }

        let ctx = ui.ctx().clone();
        let (space, move_key, rotate_key, alt, events, hover, now) = ctx.input(|i| {
            (
                i.key_down(Key::Space),
                i.key_down(Key::M),
                i.key_down(Key::R),
                i.modifiers.alt,
                i.events.clone(),
                i.pointer.hover_pos(),
                i.time,
            )
        });
        let typing = ctx.text_edit_focused();
        let navigating = !typing && (space || move_key || rotate_key);
        let rotating = rotate_key && !space && !move_key;
        // The pointer is over the canvas itself, not a menu or window on top of it.
        // `contains_pointer` is false while the pointer is on the resize edge of
        // a floating window, which reaches slightly past the window itself.
        let canvas_has_pointer = response.contains_pointer();
        let over_canvas = |pos: Pos2| {
            canvas_has_pointer
                && viewport.contains(pos)
                && ctx.layer_id_at(pos).is_none_or(|l| l == response.layer_id)
        };

        // --- Navigation -----------------------------------------------------
        let primary_drag = navigating && !self.gesture_active && response.dragged_by(PointerButton::Primary);
        if response.dragged_by(PointerButton::Middle) || (primary_drag && !rotating) {
            self.view.pan += response.drag_delta();
        } else if primary_drag {
            if let Some(pos) = hover {
                let center = self.view.center(viewport);
                let now = pos - center;
                let before = now - response.drag_delta();
                if now.length() > 2.0 && before.length() > 2.0 {
                    self.view.rotation = (self.view.rotation + now.angle() - before.angle())
                        .rem_euclid(std::f32::consts::TAU);
                }
            }
        }
        let fingers = ctx.multi_touch();
        if let Some(pos) = hover.filter(|p| over_canvas(*p)) {
            // With two fingers down the pinch is applied by the gesture below.
            let (scroll, pinch) = ctx.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            let factor = (scroll * 0.0025).exp() * if fingers.is_some() { 1.0 } else { pinch };
            if factor != 1.0 {
                self.view.zoom_about(pos, factor, viewport, doc_size);
            }
        }

        self.doc.symmetry = self.symmetry_lines();
        // The mask can only be worked on while the active layer has one.
        self.mask_editing &= self.doc.active().mask.is_some();
        self.doc.edit_mask = self.mask_editing;
        self.sync_transform();
        let free = ctx.input(|i| i.modifiers.shift);
        let mut transform_changed = false;

        // --- Painting -------------------------------------------------------
        // Every input sample of the frame is replayed in order so fast strokes
        // keep all their points, each with the pressure that arrived with it.
        let view = self.view;
        let to_canvas = |pos: Pos2| view.to_canvas(pos, viewport, doc_size);
        for event in &events {
            match event {
                Event::Touch { id, phase, force, .. } => {
                    let id = id.0;
                    match phase {
                        TouchPhase::Start => {
                            if self.touches.is_empty() {
                                self.primary_touch = Some(id);
                                self.touch_active = true;
                                self.pen_pressure = None;
                            } else if !self.gesture_active {
                                // A second contact right after the first is a two-finger
                                // gesture: drop whatever the first one started to draw.
                                // Later than that it is a palm resting while the pen draws.
                                let drawing = self.pending_start.is_some() || self.doc.is_stroking();
                                if !drawing || now - self.press_time < 0.25 {
                                    self.gesture_active = true;
                                    self.pending_start = None;
                                    self.move_origin = None;
                                    self.picking = false;
                                    self.select_drag = None;
                                    self.doc.cancel_stroke();
                                }
                            }
                            self.touches.insert(id);
                        }
                        TouchPhase::Move => {}
                        TouchPhase::End | TouchPhase::Cancel => {
                            self.touches.remove(&id);
                            if self.primary_touch == Some(id) {
                                self.primary_touch = None;
                                self.touch_active = false;
                                self.pen_pressure = None;
                            }
                            if self.touches.is_empty() {
                                self.gesture_active = false;
                            }
                        }
                    }
                    if self.primary_touch == Some(id) {
                        match force {
                            Some(f) => {
                                let f = f.clamp(0.0, 1.0);
                                self.pen_pressure = Some(f);
                                self.contact_pressure = Some(f);
                                self.pen_seen = true;
                            }
                            // Windows reports zero pressure as "no reading". Once the
                            // pen has reported pressure in this contact, that means 0.
                            None if self.pen_pressure.is_some() => self.pen_pressure = Some(0.0),
                            None => {}
                        }
                    }
                }
                Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, .. } => {
                    if navigating || self.gesture_active || !over_canvas(*pos) {
                        continue;
                    }
                    let c = to_canvas(*pos);
                    if self.symmetry_placing && !alt {
                        // Press to put the lines there; keep holding to move them.
                        self.symmetry = true;
                        self.symmetry_center = Some(c.round());
                        self.symmetry_dragging = true;
                        continue;
                    }
                    if self.tool == Tool::Texto && !alt {
                        // A new text goes where the press is; one being rewritten
                        // is taken hold of and moved. Keep holding to move either.
                        match (self.editing_text(), self.text_anchor) {
                            (Some(_), Some(anchor)) => {
                                self.text_grab = c - anchor;
                                // Each drag is a move of its own.
                                self.text_change = None;
                            }
                            _ => {
                                self.text_grab = Vec2::ZERO;
                                self.text_anchor = Some(c.round());
                            }
                        }
                        self.text_dragging = true;
                        continue;
                    }
                    let paints = matches!(
                        self.tool,
                        Tool::Pincel | Tool::Borrador | Tool::Difuminar | Tool::Relleno | Tool::Forma | Tool::Transformar
                    );
                    if !alt && self.doc.is_editing_mask() && paints && !matches!(self.tool, Tool::Pincel | Tool::Borrador) {
                        self.status =
                            tr("Está elegida la máscara: en ella solo trabajan el borrador (oculta) y el pincel (muestra). Elige la capa para usar otra herramienta.", "The mask is chosen: only the eraser (hides) and the brush (shows) work on it. Choose the layer to use another tool.")
                                .into();
                        continue;
                    }
                    // With a group or several layers chosen, moving and
                    // transforming are about all of them, not the active layer.
                    let several = self.several() && matches!(self.tool, Tool::Mover | Tool::Transformar);
                    if !alt && several && self.tool == Tool::Transformar {
                        if let Some(notice) = self.fixed_notice(&self.reach()) {
                            self.status = notice;
                            continue;
                        }
                    }
                    if !alt && !several && self.tool == Tool::Transformar && self.doc.active().mask.is_some() {
                        self.status =
                            tr("La capa tiene una máscara: aplícala o elimínala (menú Capa → Máscara) antes de transformarla.", "The layer has a mask: apply it or delete it (Layer → Mask menu) before transforming it.").into();
                        continue;
                    }
                    if paints && !alt && !several && self.doc.active_is_text() && !self.doc.is_editing_mask() {
                        self.status =
                            tr("Es una capa de texto: cámbiala con la herramienta Texto, o conviértela en imagen (menú Capa) para pintar en ella.", "It is a text layer: change it with the Text tool, or convert it to an image (Layer menu) to paint on it.")
                                .into();
                        continue;
                    }
                    if self.tool == Tool::Seleccion && !alt && self.select_shape == SelectShape::Varita {
                        let (x, y) = (c.x.floor() as i32, c.y.floor() as i32);
                        self.doc.select_similar_from(
                            x,
                            y,
                            self.select_tolerance,
                            self.select_source,
                            self.select_contiguous,
                            self.select_mode,
                        );
                        continue;
                    }
                    if matches!(self.tool, Tool::Seleccion | Tool::Forma) && !alt {
                        self.select_drag = Some(SelectDrag { from: c, to: c, trail: vec![c], pressed_at: *pos, moved: false });
                        continue;
                    }
                    if alt || self.tool == Tool::Cuentagotas {
                        self.pick_color(c);
                        self.picking = self.tool == Tool::Cuentagotas;
                        continue;
                    }
                    if !self.doc.active().props.visible && !several {
                        self.status = tr("La capa activa está oculta: muéstrala para pintar en ella.", "The active layer is hidden: show it to paint on it.").into();
                        continue;
                    }
                    match self.tool {
                        Tool::Relleno => {
                            let (x, y) = (c.x.floor() as i32, c.y.floor() as i32);
                            self.note_color();
                            self.doc.flood_fill_from(x, y, self.color, self.fill_tolerance, self.fill_source);
                            continue;
                        }
                        Tool::Mover => {
                            let reach = self.reach();
                            self.doc.begin_move_of(&reach);
                            self.move_origin = Some(c);
                            continue;
                        }
                        Tool::Transformar => {
                            if let Some(xform) = &mut self.xform {
                                // A corner scales, inside the box moves, outside rotates.
                                let near = |sx: f32, sy: f32| {
                                    let corner = xform.corner_of(&xform.transform, sx, sy);
                                    (view.to_screen(corner, viewport, doc_size) - *pos).length() < 12.0
                                };
                                let corner = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                                    .into_iter()
                                    .find(|&(sx, sy)| near(sx, sy));
                                let kind = match corner {
                                    Some((sx, sy)) => TransformDrag::Scale(sx, sy),
                                    None if xform.contains(c) => TransformDrag::Move,
                                    None => TransformDrag::Rotate,
                                };
                                xform.drag = Some((kind, c, xform.transform));
                            }
                            continue;
                        }
                        _ => {}
                    }
                    // The first dab waits for a real pressure reading: a pen touching
                    // down reports no pressure at first, and assuming full pressure
                    // there stamped a full-size dot at the start of every stroke.
                    self.doc.end_stroke();
                    self.pending_start = Some(c);
                    self.press_is_touch = self.touch_active;
                    self.press_time = now;
                    self.contact_pressure = self.pen_pressure;
                }
                Event::PointerMoved(pos) if self.xform.as_ref().is_some_and(|x| x.drag.is_some()) => {
                    if let Some(xform) = &mut self.xform {
                        xform.drag_to(to_canvas(*pos), free);
                        transform_changed = true;
                    }
                }
                Event::PointerMoved(_) if self.tool == Tool::Transformar => {}
                Event::PointerMoved(pos) if self.text_dragging => {
                    self.text_anchor = Some((to_canvas(*pos) - self.text_grab).round());
                }
                Event::PointerMoved(pos) if self.symmetry_dragging => self.symmetry_center = Some(to_canvas(*pos).round()),
                Event::PointerMoved(pos) if self.select_drag.is_some() => {
                    if let Some(drag) = &mut self.select_drag {
                        drag.to = to_canvas(*pos);
                        drag.trail.push(drag.to);
                        drag.moved |= (*pos - drag.pressed_at).length() > 3.0;
                    }
                }
                Event::PointerMoved(pos) if self.picking => self.pick_color(to_canvas(*pos)),
                Event::PointerMoved(pos) if self.move_origin.is_some() => {
                    let delta = to_canvas(*pos) - self.move_origin.unwrap_or_default();
                    self.doc.move_layer_to(delta.x.round() as i32, delta.y.round() as i32);
                }
                Event::PointerMoved(pos) if self.pending_start.is_some() || self.doc.is_stroking() => {
                    let c = to_canvas(*pos);
                    let pressure = match (self.press_is_touch, self.pen_pressure) {
                        (_, Some(p)) => p,
                        (false, None) => 1.0, // mouse
                        (true, None) => {
                            // Pen is down but has not reported pressure yet: no ink.
                            if self.pending_start.is_some() {
                                self.pending_start = Some(c);
                            }
                            continue;
                        }
                    };
                    self.last_pressure = pressure;
                    if let Some(start) = self.pending_start.take() {
                        self.begin_stroke(start, pressure);
                    }
                    self.doc.stroke_to(StrokePoint::new(c.x, c.y, pressure));
                }
                Event::PointerButton { button: PointerButton::Primary, pressed: false, .. }
                | Event::PointerGone => {
                    if self.text_dragging || self.symmetry_dragging {
                        self.text_dragging = false;
                        // The lines are placed: back to whatever tool is in hand.
                        if self.symmetry_dragging {
                            self.symmetry_placing = false;
                        }
                        self.symmetry_dragging = false;
                        continue;
                    }
                    if self.tool == Tool::Transformar {
                        // The transform stays open between drags; only the drag ends.
                        if let Some(xform) = &mut self.xform {
                            xform.drag = None;
                        }
                        continue;
                    }
                    if let Some(drag) = self.select_drag.take() {
                        if self.tool == Tool::Forma {
                            if drag.moved {
                                let (from, to) = shape_ends(self.shape_kind, drag.from, drag.to, free);
                                self.doc.draw_shape(
                                    self.shape_kind,
                                    (from.x, from.y),
                                    (to.x, to.y),
                                    self.color,
                                    self.shape_width,
                                    self.shape_filled,
                                    self.shape_opacity,
                                );
                                self.note_color();
                            }
                            continue;
                        }
                        if drag.moved {
                            let outline = self.select_shape.outline(drag.from, drag.to, &drag.trail, free);
                            self.doc.select_polygon_with(&outline, self.select_mode);
                        } else if self.select_mode == SelectMode::Replace {
                            self.doc.deselect();
                        }
                        continue;
                    }
                    self.picking = false;
                    self.move_origin = None;
                    // A tap without movement still leaves one dab.
                    if let Some(start) = self.pending_start.take() {
                        let fallback = if self.press_is_touch { 0.0 } else { 1.0 };
                        let pressure = self.contact_pressure.unwrap_or(fallback);
                        self.last_pressure = pressure;
                        self.begin_stroke(start, pressure);
                    }
                    self.doc.end_stroke();
                }
                _ => {}
            }
        }

        if transform_changed {
            if let Some(xform) = &self.xform {
                self.doc.set_transform(xform.transform);
            }
        }

        // Two fingers move, zoom and rotate the canvas around the point between them.
        if let Some(touch) = fingers.filter(|_| self.gesture_active) {
            self.view.pan += touch.translation_delta;
            self.view.zoom_about(touch.center_pos, touch.zoom_delta, viewport, doc_size);
            self.view.rotate_about(touch.center_pos, touch.rotation_delta, viewport, doc_size);
        }

        // --- Drawing --------------------------------------------------------
        self.sync_texture(&ctx);
        painter.rect_filled(viewport, 0.0, theme::VISOR_FONDO);
        let corners = [
            Pos2::ZERO,
            Pos2::new(doc_size.x, 0.0),
            doc_size.to_pos2(),
            Pos2::new(0.0, doc_size.y),
        ]
        .map(|c| self.view.to_screen(c, viewport, doc_size));
        // Zoomed out, each screen pixel covers several canvas pixels: draw the
        // reduced copy whose pixels are closest to screen size.
        let on_screen = self.view.zoom * ctx.pixels_per_point();
        let level = match on_screen {
            s if s >= 0.75 => 0,
            s if s >= 0.375 => 1,
            s if s >= 0.19 => 2,
            _ => 3,
        };
        let shown = match level {
            0 => self.texture.as_ref(),
            n => self.reduced.get(n - 1).or(self.texture.as_ref()),
        };
        if let Some(texture) = shown {
            // A reduced copy may be a pixel larger than the canvas it stands for.
            let reach = Vec2::new(
                doc_size.x / (texture.size()[0] << level) as f32,
                doc_size.y / (texture.size()[1] << level) as f32,
            );
            let (reach_x, reach_y) = if std::ptr::eq(texture, self.texture.as_ref().unwrap_or(texture)) {
                (1.0, 1.0)
            } else {
                (reach.x.min(1.0), reach.y.min(1.0))
            };
            let mut mesh = Mesh::with_texture(texture.id());
            for (corner, uv) in
                corners.iter().zip([(0.0, 0.0), (reach_x, 0.0), (reach_x, reach_y), (0.0, reach_y)])
            {
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: *corner,
                    uv: Pos2::new(uv.0, uv.1),
                    color: theme::SIN_TINTE,
                });
            }
            mesh.indices.extend([0, 1, 2, 0, 2, 3]);
            painter.add(Shape::mesh(mesh));
        }
        painter.add(Shape::closed_line(corners.to_vec(), Stroke::new(1.0, theme::VISOR_FONDO)));

        // The symmetry lines, as guides, with a handle where they meet while
        // the symmetry tool is in hand.
        let lines = self.symmetry_lines();
        let guide = Stroke::new(1.0, theme::BIOLUZ);
        let screen = |x: f32, y: f32| self.view.to_screen(Pos2::new(x, y), viewport, doc_size);
        // Dark under light, so the line shows on any colour.
        let draw_guide = |from: Pos2, to: Pos2| {
            painter.line_segment([from, to], Stroke::new(1.0, theme::contraste_oscuro(110)));
            painter.extend(Shape::dashed_line(&[from, to], guide, 8.0, 6.0));
        };
        if let Some(x) = lines.vertical {
            draw_guide(screen(x, 0.0), screen(x, doc_size.y));
        }
        if let Some(y) = lines.horizontal {
            draw_guide(screen(0.0, y), screen(doc_size.x, y));
        }
        if self.symmetry && self.symmetry_placing {
            let center = self.symmetry_point();
            let at = screen(center.x, center.y);
            painter.circle_filled(at, 5.0, theme::BIOLUZ);
            painter.circle_stroke(at, 5.0, Stroke::new(1.0, theme::CONTRASTE_OSCURO));
        }

        // The selection, and the one being dragged out, as a dashed outline.
        let dashed = |outline: &[(f32, f32)]| {
            let mut points: Vec<Pos2> =
                outline.iter().map(|&(x, y)| self.view.to_screen(Pos2::new(x, y), viewport, doc_size)).collect();
            if let Some(first) = points.first().copied() {
                points.push(first);
            }
            painter.add(Shape::line(points.clone(), Stroke::new(1.0, theme::CONTRASTE_CLARO)));
            painter.extend(Shape::dashed_line(&points, Stroke::new(1.0, theme::CONTRASTE_OSCURO), 5.0, 5.0));
        };
        if let Some(drag) = self.select_drag.as_ref().filter(|d| d.moved && self.tool == Tool::Forma) {
            // The shape being dragged out, as it will be drawn.
            let (from, to) = shape_ends(self.shape_kind, drag.from, drag.to, free);
            let screen = |p: Pos2| self.view.to_screen(p, viewport, doc_size);
            let ink = Color32::from_rgb(self.color[0], self.color[1], self.color[2]).gamma_multiply(self.shape_opacity);
            let stroke = Stroke::new((self.shape_width * self.view.zoom).max(1.0), ink);
            let rect = Rect::from_two_pos(from, to);
            let corners = self.shape_kind.outline((from.x, from.y), (to.x, to.y), self.shape_width);
            let points: Vec<Pos2> = match self.shape_kind {
                Figure::Line => vec![screen(from), screen(to)],
                Figure::Rectangle => [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()].map(screen).to_vec(),
                Figure::Ellipse => (0..72)
                    .map(|i| {
                        let a = i as f32 / 72.0 * std::f32::consts::TAU;
                        screen(rect.center() + Vec2::new(rect.width() * 0.5 * a.cos(), rect.height() * 0.5 * a.sin()))
                    })
                    .collect(),
                _ => corners.iter().flatten().map(|&(x, y)| screen(Pos2::new(x, y))).collect(),
            };
            match self.shape_kind {
                Figure::Line => {
                    painter.line_segment([points[0], points[1]], stroke);
                }
                _ if points.len() < 3 => {}
                // Stars, hearts, arrows and crosses have notches: they are
                // filled triangle by triangle.
                _ if corners.is_some() && (self.shape_filled || !self.shape_kind.can_fill()) => {
                    let mut mesh = Mesh::default();
                    for point in &points {
                        mesh.colored_vertex(*point, ink);
                    }
                    for [a, b, c] in Figure::triangles(corners.as_deref().unwrap_or_default()) {
                        mesh.add_triangle(a as u32, b as u32, c as u32);
                    }
                    painter.add(Shape::mesh(mesh));
                }
                _ if self.shape_filled => {
                    painter.add(Shape::convex_polygon(points, ink, Stroke::NONE));
                }
                _ => {
                    painter.add(Shape::closed_line(points, stroke));
                }
            }
        } else if let Some(drag) = self.select_drag.as_ref().filter(|d| d.moved) {
            dashed(&self.select_shape.outline(drag.from, drag.to, &drag.trail, free));
        }
        if let Some(selection) = self.doc.selection() {
            // The border as runs along pixel edges; only those in view are drawn.
            let visible = painter.clip_rect().expand(2.0);
            let mut drawn = 0;
            for [a, b] in &selection.edges {
                let a = self.view.to_screen(Pos2::new(a.0, a.1), viewport, doc_size);
                let b = self.view.to_screen(Pos2::new(b.0, b.1), viewport, doc_size);
                if !visible.intersects(Rect::from_two_pos(a, b)) {
                    continue;
                }
                drawn += 1;
                painter.line_segment([a, b], Stroke::new(1.0, theme::CONTRASTE_CLARO));
                // Dashes cost more; an intricate border goes without once it is long.
                if drawn < 6000 {
                    painter.extend(Shape::dashed_line(&[a, b], Stroke::new(1.0, theme::CONTRASTE_OSCURO), 5.0, 5.0));
                }
            }
        }

        // Text: a new one waiting to be placed is shown where it will go; one
        // being rewritten is already on its layer and only gets a frame.
        if self.tool != Tool::Texto {
            self.text_applied = None;
        }
        if self.tool == Tool::Texto {
            self.sync_text(&ctx);
            let rewriting = self.editing_text().is_some();
            if let (Some(anchor), Some(preview)) = (self.text_anchor, &self.text_preview) {
                let size = Vec2::new(preview.width as f32, preview.height as f32);
                let corners = [Vec2::ZERO, Vec2::new(size.x, 0.0), size, Vec2::new(0.0, size.y)]
                    .map(|offset| self.view.to_screen(anchor + offset, viewport, doc_size));
                if !rewriting {
                    let mut mesh = Mesh::with_texture(preview.texture.id());
                    for (corner, uv) in corners.iter().zip([(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]) {
                        mesh.vertices.push(egui::epaint::Vertex { pos: *corner, uv: Pos2::new(uv.0, uv.1), color: theme::SIN_TINTE });
                    }
                    mesh.indices.extend([0, 1, 2, 0, 2, 3]);
                    painter.add(Shape::mesh(mesh));
                }
                let mut outline = corners.to_vec();
                outline.push(corners[0]);
                painter.extend(Shape::dashed_line(&outline, Stroke::new(1.0, theme::BIOLUZ), 5.0, 5.0));
            } else if let Some(anchor) = self.text_anchor {
                // Nothing written yet: a mark where the text will start.
                let at = self.view.to_screen(anchor, viewport, doc_size);
                let height = (self.text_size * self.view.zoom).max(8.0);
                painter.line_segment([at, at + Vec2::new(0.0, height)], Stroke::new(1.5, theme::BIOLUZ));
            }
        }

        // The transform box: outline and corner handles.
        if let Some(xform) = &self.xform {
            let points: Vec<Pos2> = xform.corners().iter().map(|c| self.view.to_screen(*c, viewport, doc_size)).collect();
            painter.add(Shape::closed_line(points.clone(), Stroke::new(3.0, theme::contraste_oscuro(140))));
            painter.add(Shape::closed_line(points.clone(), Stroke::new(1.0, theme::CONTRASTE_CLARO)));
            for p in points {
                let handle = Rect::from_center_size(p, Vec2::splat(9.0));
                painter.rect_filled(handle, 1.0, theme::CONTRASTE_CLARO);
                painter.rect_stroke(handle, 1.0, Stroke::new(1.0, theme::CONTRASTE_OSCURO), egui::StrokeKind::Outside);
            }
        }

        // With smoothing, the line trails the pen: a thread joins the two.
        if let (Some((x, y)), Some(pos)) = (self.doc.stroke_pen(), hover) {
            let pen = self.view.to_screen(Pos2::new(x, y), viewport, doc_size);
            if pen.distance(pos) > 6.0 {
                painter.line_segment([pen, pos], Stroke::new(2.0, theme::contraste_oscuro(70)));
                painter.line_segment([pen, pos], Stroke::new(1.0, theme::contraste_claro(170)));
            }
        }

        // Each tool has its own cursor over the canvas.
        let Some(pos) = hover.filter(|p| over_canvas(*p)) else {
            self.cursor_parked = 0;
            return;
        };
        let pressed = ctx.input(|i| i.pointer.primary_down());
        // The system shape, and the icon of the tool shown beside the pointer.
        let (shape, badge) = if navigating {
            (if rotating { CursorIcon::Alias } else if pressed { CursorIcon::Grabbing } else { CursorIcon::Grab }, None)
        } else if alt {
            // Alt takes a colour whatever tool is in hand.
            (CursorIcon::Crosshair, Some(Tool::Cuentagotas.icon()))
        } else if self.symmetry_placing {
            (CursorIcon::Crosshair, None)
        } else {
            match self.tool {
                Tool::Pincel => (CursorIcon::Crosshair, None),
                Tool::Borrador | Tool::Difuminar | Tool::Relleno | Tool::Cuentagotas | Tool::Seleccion | Tool::Forma => {
                    (CursorIcon::Crosshair, Some(self.tool.icon()))
                }
                Tool::Mover => (CursorIcon::Move, None),
                Tool::Transformar => (CursorIcon::Default, None),
                Tool::Texto => (CursorIcon::Text, None),
            }
        };
        // Painting tools show the size of their tip in place of the system cursor.
        let tip = self.tool.has_tip() && !navigating && !alt && !self.symmetry_placing;
        let radius = if tip { self.active_brush().size * 0.5 * self.view.zoom } else { 0.0 };
        if radius >= 4.0 {
            painter.circle_stroke(pos, radius, Stroke::new(2.0, theme::contraste_oscuro(160)));
            painter.circle_stroke(pos, radius, Stroke::new(1.0, theme::CONTRASTE_CLARO));
            // A pen does not always let the system cursor be hidden, and what
            // stays on screen is the last shape it had. So a plain cross is
            // left there first, never the cursor of the tool used before.
            if self.cursor_parked < 2 {
                self.cursor_parked += 1;
                ctx.set_cursor_icon(CursorIcon::Crosshair);
                ctx.request_repaint();
            } else {
                ctx.set_cursor_icon(CursorIcon::None);
            }
        } else {
            self.cursor_parked = 0;
            ctx.set_cursor_icon(shape);
        }
        // The tool's icon rides beside the pointer, out of the way while drawing.
        if let Some(name) = badge.filter(|_| !(tip && pressed)) {
            let at = Rect::from_min_size(pos + Vec2::new(11.0, 11.0), Vec2::splat(16.0));
            for offset in [Vec2::new(1.0, 0.0), Vec2::new(-1.0, 0.0), Vec2::new(0.0, 1.0), Vec2::new(0.0, -1.0)] {
                icon(name, 16.0, theme::contraste_oscuro(200)).paint_at(ui, at.translate(offset));
            }
            icon(name, 16.0, theme::CONTRASTE_CLARO).paint_at(ui, at);
        }
    }

    /// Where the symmetry lines cross, kept on the canvas.
    fn symmetry_point(&self) -> Pos2 {
        let size = self.doc_size();
        let center = self.symmetry_center.unwrap_or((size * 0.5).to_pos2());
        Pos2::new(center.x.clamp(0.0, size.x), center.y.clamp(0.0, size.y))
    }

    /// The lines strokes are mirrored across right now.
    fn symmetry_lines(&self) -> Symmetry {
        if !self.symmetry {
            return Symmetry::OFF;
        }
        let center = self.symmetry_point();
        Symmetry {
            vertical: self.symmetry_vertical.then_some(center.x),
            horizontal: self.symmetry_horizontal.then_some(center.y),
        }
    }

    /// The choice of which layers a fill or the magic wand goes by.
    fn source_picker(&self, ui: &mut egui::Ui, current: FillSource) -> FillSource {
        let mut chosen = current;
        ui.label(tr("Guiarse por:", "Go by:"));
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut chosen, FillSource::Layer, tr("Capa actual", "Current layer")).on_hover_text(tr("Solo cuenta lo que hay en la capa en la que trabajas", "Only what is on the layer you are working on counts"));
            ui.selectable_value(&mut chosen, FillSource::Reference, tr("Capas de referencia", "Reference layers"))
                .on_hover_text(tr("Solo cuentan las capas marcadas como referencia (por ejemplo, el lineart),\nsin importar el color que haya en las demás", "Only the layers marked as reference count (the line art, for example),\nwhatever colour there is on the others"));
            ui.selectable_value(&mut chosen, FillSource::All, tr("Todas las capas", "All layers")).on_hover_text(tr("Cuentan las líneas y el color de cualquier capa visible", "The lines and colour of any visible layer count"));
        });
        if chosen == FillSource::Reference && !self.doc.has_reference_layers() {
            ui.weak(tr("Aún no hay ninguna capa de referencia: márcala en el panel de capas. Mientras tanto se guía por todas.", "There is no reference layer yet: mark one in the layers panel. Meanwhile it goes by all of them."));
        }
        chosen
    }

    /// What every change of canvas size leaves to do: show all of it again.
    fn after_canvas_change(&mut self, status: &str) {
        self.symmetry_center = None;
        self.fit_pending = true;
        self.xform = None;
        self.xform_empty = None;
        self.text_anchor = None;
        self.status = trfmt!("{status} Ahora mide {} × {} px.", "{status} It now measures {} × {} px.", self.doc.width, self.doc.height);
    }

    /// The window for the canvas size: with or without rescaling the picture.
    fn canvas_size_window(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.canvas_dialog else { return };
        let max_side = ctx.input(|i| i.max_texture_side).max(256);
        let (old_w, old_h) = (self.doc.width, self.doc.height);
        let mut apply = false;
        let mut cancel = false;
        let title = if dialog.scale { tr("Redimensionar imagen", "Resize image") } else { tr("Tamaño del lienzo", "Canvas size") };
        let (_, dismissed) = widgets::dialog(ctx, title, |ui| {
                ui.label(trfmt!("Tamaño actual: {old_w} × {old_h} px", "Current size: {old_w} × {old_h} px"));
                let before = (dialog.width, dialog.height);
                egui::Grid::new("lienzo").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                    ui.label(tr("Ancho", "Width"));
                    widgets::number(ui, egui::DragValue::new(&mut dialog.width).range(1..=max_side).suffix(" px"));
                    ui.end_row();
                    ui.label(tr("Alto", "Height"));
                    widgets::number(ui, egui::DragValue::new(&mut dialog.height).range(1..=max_side).suffix(" px"));
                    ui.end_row();
                });
                if dialog.scale {
                    widgets::switch_row(ui, &mut dialog.keep_ratio, tr("Mantener proporción", "Keep proportions"));
                    if dialog.keep_ratio {
                        // The side that was not touched follows the one that was.
                        let ratio = old_w as f32 / old_h as f32;
                        if dialog.width != before.0 {
                            dialog.height = ((dialog.width as f32 / ratio).round() as usize).clamp(1, max_side);
                        } else if dialog.height != before.1 {
                            dialog.width = ((dialog.height as f32 * ratio).round() as usize).clamp(1, max_side);
                        }
                    }
                    ui.horizontal(|ui| {
                        for (name, factor) in [("50 %", 0.5), ("200 %", 2.0)] {
                            if ui.small_button(name).clicked() {
                                dialog.width = ((old_w as f32 * factor).round() as usize).clamp(1, max_side);
                                dialog.height = ((old_h as f32 * factor).round() as usize).clamp(1, max_side);
                            }
                        }
                    });
                    ui.label(tr("El dibujo entero se agranda o se reduce.", "The whole drawing is enlarged or shrunk."));
                } else {
                    ui.label(tr("El dibujo se queda en:", "The drawing stays at:"));
                    egui::Grid::new("ancla").spacing([2.0, 2.0]).show(ui, |ui| {
                        for row in 0..3u8 {
                            for column in 0..3u8 {
                                let chosen = dialog.anchor == (column, row);
                                let mark = if chosen { "●" } else { "·" };
                                if ui.add(egui::Button::new(mark).selected(chosen).min_size(Vec2::splat(24.0))).clicked() {
                                    dialog.anchor = (column, row);
                                }
                            }
                            ui.end_row();
                        }
                    });
                    ui.label(tr("El dibujo conserva su tamaño; se añade o se quita espacio.", "The drawing keeps its size; space is added or removed."));
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    apply = widgets::button(ui, tr("Aplicar", "Apply"), ButtonKind::Primary, true).clicked();
                    cancel = widgets::button(ui, tr("Cancelar", "Cancel"), ButtonKind::Plain, true).clicked();
                });
        });
        cancel |= dismissed;
        if apply {
            let (scale, width, height, anchor) = (dialog.scale, dialog.width, dialog.height, dialog.anchor);
            let changed = if scale {
                self.doc.scale_image(width, height)
            } else {
                // Shift so the chosen edge or the middle stays where it was.
                let shift = |new: usize, old: usize, place: u8| (new as i32 - old as i32) * place as i32 / 2;
                self.doc.resize_canvas(width, height, shift(width, old_w, anchor.0), shift(height, old_h, anchor.1))
            };
            if changed {
                self.after_canvas_change(if scale { tr("Imagen redimensionada.", "Image resized.") } else { tr("Tamaño del lienzo cambiado.", "Canvas size changed.") });
            }
        }
        if apply || cancel {
            self.canvas_dialog = None;
        }
    }

    fn new_canvas_window(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.new_dialog else { return };
        let max_side = ctx.input(|i| i.max_texture_side).max(256);
        let mut create = false;
        let mut cancel = false;
        let (_, dismissed) = widgets::dialog(ctx, tr("Nuevo lienzo", "New canvas"), |ui| {
                egui::Grid::new("nuevo").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                    ui.label(tr("Ancho", "Width"));
                    widgets::number(ui, egui::DragValue::new(&mut dialog.width).range(16..=max_side).suffix(" px"));
                    ui.end_row();
                    ui.label(tr("Alto", "Height"));
                    widgets::number(ui, egui::DragValue::new(&mut dialog.height).range(16..=max_side).suffix(" px"));
                    ui.end_row();
                });
                ui.horizontal_wrapped(|ui| {
                    for (name, w, h) in [
                        (tr("Cuadrado 2048", "Square 2048"), 2048, 2048),
                        ("Full HD", 1920, 1080),
                        ("4K", 3840, 2160),
                        (tr("A4 300 ppp", "A4 300 dpi"), 2480, 3508),
                    ] {
                        if ui.small_button(name).clicked() {
                            dialog.width = w.min(max_side);
                            dialog.height = h.min(max_side);
                        }
                    }
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    create = widgets::button(ui, tr("Crear", "Create"), ButtonKind::Primary, true).clicked();
                    cancel = widgets::button(ui, tr("Cancelar", "Cancel"), ButtonKind::Plain, true).clicked();
                });
        });
        cancel |= dismissed;
        if create {
            let doc = Document::new(dialog.width, dialog.height);
            self.replace_document(doc, None);
            self.status.clear();
        }
        if create || cancel {
            self.new_dialog = None;
        }
    }

    fn export_png(&mut self) {
        self.doc.end_stroke();
        let Some(mut path) = rfd::FileDialog::new()
            .set_title(tr("Exportar PNG", "Export PNG"))
            .add_filter(tr("Imagen PNG", "PNG image"), &["png"])
            .set_file_name(tr("dibujo.png", "drawing.png"))
            .save_file()
        else {
            return;
        };
        if path.extension().is_none() {
            path.set_extension("png");
        }
        // With the background hidden, the picture keeps its transparency.
        let rgba = self.doc.render_picture_rgba8(self.doc.bounds());
        self.status = match write_png(&path, self.doc.width as u32, self.doc.height as u32, &rgba) {
            Ok(()) if !self.doc.paper_visible => trfmt!("Exportado sin fondo (transparente): {}", "Exported without a background (transparent): {}", path.display()),
            Ok(()) => trfmt!("Exportado: {}", "Exported: {}", path.display()),
            Err(e) => trfmt!("No se pudo exportar: {e}", "Could not export: {e}"),
        };
    }

    /// Writes the drawing as a .psd document, layers and groups included.
    fn export_psd(&mut self) {
        self.doc.end_stroke();
        let name = self
            .path
            .as_ref()
            .and_then(|p| p.file_stem())
            .map_or(tr("dibujo", "drawing").to_owned(), |n| n.to_string_lossy().into_owned());
        let Some(mut path) = rfd::FileDialog::new()
            .set_title(tr("Exportar como documento .psd", "Export as a .psd document"))
            .add_filter(tr("Documento .psd", ".psd document"), &["psd"])
            .set_file_name(format!("{name}.psd"))
            .save_file()
        else {
            return;
        };
        if path.extension().is_none() {
            path.set_extension("psd");
        }
        let written = std::fs::File::create(&path).and_then(|file| {
            let mut file = std::io::BufWriter::new(file);
            self.doc.write_psd(&mut file)?;
            std::io::Write::flush(&mut file)
        });
        self.status = match written {
            Ok(()) => trfmt!("Exportado: {}", "Exported: {}", path.display()),
            Err(e) => trfmt!("No se pudo exportar: {e}", "Could not export: {e}"),
        };
    }

    fn run(&mut self, command: Command, ctx: &egui::Context) {
        let viewport = self.viewport;
        let doc_size = self.doc_size();
        match command {
            Command::NewDialog => self.discarding(Discarding::New, ctx),
            Command::Open => self.discarding(Discarding::Open, ctx),
            Command::InsertImage => self.pick_image_file(),
            Command::PasteImage => self.paste_clipboard_image(),
            Command::Copy(cut) => self.copy(cut),
            Command::Save => {
                self.save_project(false);
            }
            Command::SaveAs => {
                self.save_project(true);
            }
            Command::ExportPng => self.export_png(),
            Command::ExportPsd => self.export_psd(),
            Command::Undo => {
                self.doc.undo();
            }
            Command::Redo => {
                self.doc.redo();
            }
            Command::ClearLayer => self.doc.clear_active_layer(),
            Command::LayerAdd => self.doc.add_layer(),
            Command::LayerDuplicate => self.duplicate_picked(),
            Command::LayerDelete => self.delete_picked(),
            Command::LayerMove(up) => {
                self.doc.move_layer(up);
            }
            Command::LayerMerge => self.merge_picked(),
            Command::LayerGroup => self.group_picked(),
            Command::Fit => self.fit_pending = true,
            Command::ActualSize => {
                self.view.zoom = 1.0;
                self.view.pan = Vec2::ZERO;
            }
            Command::Zoom(factor) => self.view.zoom_about(viewport.center(), factor, viewport, doc_size),
            Command::Rotate(degrees) => {
                self.view.rotate_about(viewport.center(), degrees.to_radians(), viewport, doc_size)
            }
            Command::ResetRotation => {
                self.view.rotate_about(viewport.center(), -self.view.rotation, viewport, doc_size)
            }
            Command::Flip => self.view.flip = !self.view.flip,
            Command::FlipViewVertical => {
                // Top to bottom is left to right plus half a turn.
                self.view.flip = !self.view.flip;
                self.view.rotate_about(viewport.center(), std::f32::consts::PI, viewport, doc_size);
            }
            Command::CanvasSize(scale) => {
                self.canvas_dialog = Some(CanvasDialog {
                    scale,
                    width: self.doc.width,
                    height: self.doc.height,
                    keep_ratio: true,
                    anchor: (1, 1),
                });
            }
            Command::CropToSelection => {
                if self.doc.crop_to_selection() {
                    self.after_canvas_change(tr("Lienzo recortado a la selección.", "Canvas cropped to the selection."));
                } else {
                    self.status = tr("Selecciona primero la zona que quieres conservar.", "First select the area you want to keep.").into();
                }
            }
            Command::FlipCanvas(horizontal) => {
                self.doc.flip_canvas(horizontal);
                self.status = tr("Lienzo volteado.", "Canvas flipped.").into();
            }
            Command::ToggleBrushWindow => self.brush_window_open = !self.brush_window_open,
            Command::ToggleReferences => self.refs_open = !self.refs_open,
            Command::ToggleNavigator => {
                // Out of a folded panel, the navigator is what comes into view.
                self.nav_open = !self.nav_open || self.fold_color;
                self.fold_color = false;
            }
            Command::ToggleSymmetry => self.symmetry = !self.symmetry,
            Command::Preferences => self.prefs_open = true,
            Command::FinishTransform(apply) => self.finish_transform(apply),
            Command::SelectAll => self.doc.select_all(),
            Command::Deselect => self.doc.deselect(),
            Command::InvertSelection => self.doc.invert_selection(),
            Command::DeleteSelected => self.doc.clear_selection_contents(),
            Command::TogglePaper => self.toggle_paper(),
            Command::FlipContents(horizontal) => {
                if self.several() {
                    // A group, or several layers: all of them turn over as one.
                    let reach = self.reach();
                    match self.fixed_notice(&reach) {
                        Some(notice) => self.status = notice,
                        None => {
                            self.doc.flip_of(&reach, horizontal);
                        }
                    }
                } else if self.doc.active_is_text() {
                    self.status = tr("Es una capa de texto: conviértela en imagen (menú Capa) para voltearla.", "It is a text layer: convert it to an image (Layer menu) to flip it.").into();
                } else if self.doc.active().mask.is_some() {
                    self.status = tr("La capa tiene una máscara: aplícala o elimínala (menú Capa → Máscara) antes de voltearla.", "The layer has a mask: apply it or delete it (Layer → Mask menu) before flipping it.").into();
                } else {
                    self.doc.flip(horizontal);
                }
            }
            Command::MaskAdd => {
                let selected = self.doc.selection().is_some();
                if self.doc.add_mask() {
                    self.mask_editing = true;
                    self.active_group = None;
                    self.status = if selected {
                        tr("Máscara creada desde la selección: lo de fuera queda oculto. El borrador oculta más y el pincel vuelve a mostrar.", "Mask made from the selection: what is outside is hidden. The eraser hides more and the brush shows again.").into()
                    } else {
                        tr("Máscara añadida. Con ella elegida, el borrador oculta y el pincel vuelve a mostrar, sin borrar nada.", "Mask added. With it chosen, the eraser hides and the brush shows again, without erasing anything.").into()
                    };
                }
            }
            Command::MaskRemove => {
                if self.doc.remove_mask() {
                    self.status = tr("Máscara eliminada: la capa se ve entera otra vez.", "Mask deleted: the whole layer shows again.").into();
                }
            }
            Command::MaskApply => {
                if self.doc.apply_mask() {
                    self.status = tr("Máscara aplicada: lo que ocultaba se ha borrado de la capa.", "Mask applied: what it hid has been erased from the layer.").into();
                }
            }
            Command::MaskInvert => {
                self.doc.invert_mask();
            }
            Command::MaskToggle => {
                let enabled = self.doc.active().mask.as_ref().is_some_and(|mask| mask.props.visible);
                self.doc.set_mask_enabled(!enabled);
            }
            Command::RasterizeText => {
                if self.doc.rasterize_text(self.doc.active_layer()) {
                    self.text_anchor = None;
                    self.status = tr("La capa de texto es ahora una imagen.", "The text layer is now an image.").into();
                }
            }
            Command::Fullscreen => {
                let on = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!on));
            }
            Command::Quit => self.discarding(Discarding::Quit, ctx),
        }
    }
}

impl eframe::App for SharkPaintApp {
    fn on_exit(&mut self) {
        self.store_settings();
        // Closing normally leaves nothing to recover.
        if !self.modified() || self.allow_close {
            self.drop_recovery();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        if !self.window_hooked {
            self.window_hooked = true;
            crate::dpi_fix::install(frame);
        }
        let ctx = ui.ctx().clone();
        let mut commands = Vec::new();
        self.keyboard_commands(&ctx, &mut commands);
        self.incoming_images(&ctx);

        // The window is a dark ground on which every panel stands as a card.
        let edge = theme::MARGEN;
        egui::Panel::top("menu")
            .frame(widgets::gutter(egui::Margin { left: edge, right: edge, top: 6, bottom: 6 }))
            .show_separator_line(false)
            .show(ui, |ui| self.menu_bar(ui, &mut commands));
        egui::Panel::bottom("estado")
            .frame(widgets::gutter(egui::Margin { left: edge + 2, right: edge + 2, top: 5, bottom: 5 }))
            .show_separator_line(false)
            .show(ui, |ui| self.status_bar(ui));
        // Left: a slim bar of tool icons. Right: colour and layers.
        egui::Panel::left("herramientas")
            .frame(widgets::gutter(egui::Margin { left: edge, right: edge, top: 0, bottom: 0 }))
            .show_separator_line(false)
            .resizable(false)
            .exact_size(TOOL_BUTTON.x + 12.0 + 2.0 * edge as f32)
            .show(ui, |ui| {
                widgets::card().inner_margin(egui::Margin::same(6)).show(ui, |ui| self.tool_bar(ui, &mut commands));
            });
        egui::Panel::right("ajustes")
            .frame(widgets::gutter(egui::Margin { left: edge, right: edge, top: 0, bottom: 0 }))
            .show_separator_line(false)
            .resizable(false)
            // A set width, never one taken from what is inside: a panel as
            // wide as its contents were last frame grows without end as soon
            // as anything in it comes out a fraction of a pixel too wide.
            .exact_size(SIDE_WIDTH)
            .show(ui, |ui| self.side_panel(ui, &mut commands));
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| self.canvas(ui));

        // Closing the window with unsaved changes asks first.
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close && self.modified() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.confirm = Some(Discarding::Quit);
        }
        if self.brush_window_open {
            self.brush_window(&ctx);
        }
        if self.refs_open {
            self.references_window(&ctx);
        } else {
            self.refs_rect = None;
        }
        if self.prefs_open {
            self.preferences_window(&ctx);
        }
        if self.about_open {
            self.about_window(&ctx);
        }
        if self.update_open {
            self.update_window(&ctx);
        }
        self.recovery_window(&ctx);
        self.autosave(&ctx);
        self.autosave_project(&ctx);
        if !ctx.input(|i| i.pointer.any_down()) {
            self.store_settings();
        }
        self.new_canvas_window(&ctx);
        self.canvas_size_window(&ctx);
        self.confirm_window(&ctx);
        self.update_window_title(&ctx);
        for command in commands {
            self.run(command, &ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_has_its_icon() {
        for (tool, ..) in Tool::ALL {
            assert!(crate::icons::exists(tool.icon()), "falta el icono de {}", tool.name());
        }
    }
}
