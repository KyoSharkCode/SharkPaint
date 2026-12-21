//! The document: layers, the stroke in progress, and undo history.

use crate::i18n::tr;
use crate::trfmt;
use std::sync::Arc;

use super::brush::BrushSettings;
use super::groups::Isolated;
use super::layer::{blend_over, BlendMode, IRect, Layer, LayerGroup, LayerProps, TextSpec, Tile, ONE, TILE};
use super::selection::{SelectMode, Selection};
use super::stroke::{ActiveStroke, StrokePoint, Symmetry};
use super::tools::{MoveSession, SmudgeStroke, TransformSession};

const MAX_UNDO_STEPS: usize = 200;
const EMPTY: IRect = IRect { x0: 0, y0: 0, x1: 0, y1: 0 };

/// One undoable step. Applying an entry swaps its contents with the document's,
/// which turns it into the entry that reverses itself.
enum HistoryEntry {
    /// Pixels of one layer, or of its mask: tile indices and the contents to
    /// swap them with.
    Tiles { layer: usize, mask: bool, tiles: Vec<(usize, Option<Arc<Tile>>)> },
    /// The whole layer stack (add, delete, reorder, merge). Tiles are shared,
    /// so the snapshot only costs the per-layer tile tables.
    Layers { layers: Vec<Layer>, groups: Vec<LayerGroup>, active: usize },
    /// The groups' names, visibility and opacity.
    Groups(Vec<LayerGroup>),
    /// One layer's name, visibility, opacity, blend mode or alpha lock.
    Props { layer: usize, props: LayerProps },
    /// The paper's colour and whether it shows.
    Paper { colour: [u8; 3], visible: bool },
    /// The selection as it was.
    Selection(Option<Arc<Selection>>),
    /// The whole picture, before the canvas changed size or was turned over.
    Canvas {
        width: usize,
        height: usize,
        layers: Vec<Layer>,
        groups: Vec<LayerGroup>,
        active: usize,
        selection: Option<Arc<Selection>>,
    },
}

/// How many groups that blend as one can be open inside each other; deeper
/// ones blend their layers one by one.
const MAX_ISOLATED: usize = 8;

/// A placeholder for a slot that holds no group.
const NO_GROUP: Isolated = Isolated { id: 0, opacity: 0, blend: BlendMode::Normal };

/// A layer's tile with the tile of its mask, if the mask hides anything there.
#[derive(Clone, Copy)]
struct Source<'a> {
    tile: &'a Tile,
    mask: Option<&'a Tile>,
}

impl Source<'_> {
    /// `opacity` (0..=32768) with what the mask hides at pixel `i` taken off.
    fn shown(&self, opacity: u32, i: usize) -> u32 {
        match self.mask {
            Some(mask) => (opacity * (ONE - (mask.0[i][3] as u32).min(ONE))) >> 15,
            None => opacity,
        }
    }
}

/// A reference image kept alongside the drawing: shown in its own panel,
/// never part of the picture or of exports.
#[derive(Clone)]
pub struct Reference {
    pub name: String,
    pub width: usize,
    pub height: usize,
    /// 8-bit RGBA, not premultiplied, row-major.
    pub rgba: Arc<Vec<u8>>,
}

/// Everything a project file holds, detached from the live document so it
/// can be written on another thread. Layers share their pixels with the
/// document, so taking one is cheap.
pub struct ProjectSnapshot {
    pub width: usize,
    pub height: usize,
    pub paper: [u8; 3],
    /// Whether the paper shows; see [`Document::paper_visible`].
    pub paper_visible: bool,
    pub layers: Vec<Layer>,
    /// Layer groups; each layer names its group by `id`.
    pub groups: Vec<LayerGroup>,
    pub active_layer: usize,
    pub references: Vec<Reference>,
}

pub struct Document {
    pub width: usize,
    pub height: usize,
    /// Bottom layer first.
    pub(super) layers: Vec<Layer>,
    /// Layer groups, in no particular order; layers refer to them by id.
    pub(super) groups: Vec<LayerGroup>,
    pub(super) active_layer: usize,
    /// The text layer being rewritten, by id: its changes so far are one undo
    /// step, until anything else is done.
    pub(super) text_session: Option<u64>,
    /// Brush and eraser strokes go to the active layer's mask, if it has one,
    /// rather than to its pixels: the eraser hides and the brush shows again.
    pub edit_mask: bool,
    /// The stroke in progress is on a mask.
    stroke_on_mask: bool,
    /// Opaque paper colour shown under the layers (sRGB).
    pub paper: [u8; 3],
    /// Whether the paper shows. Hidden, the picture is transparent wherever
    /// nothing is drawn, on the canvas and in what is exported.
    pub paper_visible: bool,
    /// Lines across which brush and eraser strokes are mirrored.
    pub symmetry: Symmetry,
    /// Screen pixels per canvas pixel in the view being drawn in. Stroke
    /// smoothing is measured on screen, so it feels the same at any zoom.
    pub view_scale: f32,
    stroke: Option<ActiveStroke>,
    pub(super) smudge: Option<SmudgeStroke>,
    pub(super) moving: Option<MoveSession>,
    pub(super) transforming: Option<TransformSession>,
    undo: Vec<HistoryEntry>,
    redo: Vec<HistoryEntry>,
    dirty: IRect,
    /// Changes every time the document changes; lets the UI detect unsaved work.
    revision: u64,
    /// Counter behind default layer names.
    next_layer_number: usize,
    /// Source of layer ids and versions; never repeats.
    next_stamp: u64,
    references: Vec<Reference>,
    pub(super) selection: Option<Arc<Selection>>,
    /// Changes whenever the selection does.
    pub(super) selection_stamp: u64,
}

impl Document {
    pub fn new(width: usize, height: usize) -> Self {
        let (width, height) = (width.max(1), height.max(1));
        Document::from_layers(width, height, vec![Layer::new(width, height, tr("Capa 1", "Layer 1"))], 0)
    }

    /// Builds a document from an existing stack (bottom layer first).
    pub fn from_layers(width: usize, height: usize, layers: Vec<Layer>, active: usize) -> Self {
        assert!(!layers.is_empty() && active < layers.len());
        let mut layers = layers;
        for (i, layer) in layers.iter_mut().enumerate() {
            layer.id = i as u64 + 1;
            layer.version = layer.id;
        }
        Document {
            next_stamp: layers.len() as u64 + 1,
            width,
            height,
            next_layer_number: layers.len() + 1,
            layers,
            groups: Vec::new(),
            active_layer: active,
            text_session: None,
            edit_mask: false,
            stroke_on_mask: false,
            paper: [255, 255, 255],
            paper_visible: true,
            symmetry: Symmetry::OFF,
            view_scale: 1.0,
            stroke: None,
            smudge: None,
            moving: None,
            transforming: None,
            undo: Vec::new(),
            redo: Vec::new(),
            dirty: IRect::new(0, 0, width as i32, height as i32),
            revision: 0,
            references: Vec::new(),
            selection: None,
            selection_stamp: 0,
        }
    }

    pub fn bounds(&self) -> IRect {
        IRect::new(0, 0, self.width as i32, self.height as i32)
    }

    /// A counter that changes whenever the document changes.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn stamp(&mut self) -> u64 {
        self.next_stamp += 1;
        self.next_stamp
    }

    // --- Layers ---------------------------------------------------------------

    /// The layer stack, bottom layer first.
    pub fn layers(&self) -> &[Layer] {
        &self.layers
    }

    pub fn active_layer(&self) -> usize {
        self.active_layer
    }

    pub fn active(&self) -> &Layer {
        &self.layers[self.active_layer]
    }

    pub fn set_active_layer(&mut self, index: usize) {
        if index < self.layers.len() && index != self.active_layer {
            self.end_stroke();
            self.active_layer = index;
        }
    }

    /// Adds an empty layer above the active one and selects it.
    pub fn add_layer(&mut self) {
        self.checkpoint_layers();
        let name = trfmt!("Capa {}", "Layer {}", self.next_layer_number);
        self.next_layer_number += 1;
        let mut layer = Layer::new(self.width, self.height, name);
        layer.id = self.stamp();
        layer.version = layer.id;
        // A layer added inside a group joins it.
        layer.group = self.active().group;
        self.active_layer += 1;
        self.layers.insert(self.active_layer, layer);
    }

    /// Copies the active layer above itself and selects the copy.
    pub fn duplicate_layer(&mut self) {
        self.checkpoint_layers();
        let mut copy = self.active().clone();
        copy.props.name = trfmt!("{} copia", "{} copy", copy.props.name);
        copy.id = self.stamp();
        self.active_layer += 1;
        self.layers.insert(self.active_layer, copy);
        self.mark_dirty(self.bounds());
    }

    /// Removes the active layer. The last remaining layer cannot be removed.
    pub fn delete_layer(&mut self) -> bool {
        if self.layers.len() < 2 {
            return false;
        }
        self.checkpoint_layers();
        self.layers.remove(self.active_layer);
        self.active_layer = self.active_layer.saturating_sub(1);
        self.prune_groups();
        self.mark_dirty(self.bounds());
        true
    }

    // --- Layer masks -----------------------------------------------------------

    /// Brush strokes are going to the active layer's mask right now.
    pub fn is_editing_mask(&self) -> bool {
        self.edit_mask && self.active().mask.is_some()
    }

    /// Gives the active layer a mask. With a selection, only what is selected
    /// stays on show; without one, everything does, ready to be hidden with
    /// the eraser. Returns `false` if the layer already has a mask.
    pub fn add_mask(&mut self) -> bool {
        if self.active().mask.is_some() {
            return false;
        }
        self.checkpoint_layers();
        let version = self.stamp();
        let selection = self.selection.clone();
        let layer = &mut self.layers[self.active_layer];
        let mut mask = Layer::new(layer.width, layer.height, "máscara");
        if let Some(selection) = selection {
            // One tile stands for every stretch that is hidden outright.
            let hidden = Arc::new(Tile(vec![[0, 0, 0, ONE as u16]; TILE * TILE].into_boxed_slice().try_into().unwrap()));
            for ty in 0..mask.tiles_y {
                for tx in 0..mask.tiles_x {
                    let (ox, oy) = ((tx * TILE) as i32, (ty * TILE) as i32);
                    let area = IRect::new(ox, oy, ox + TILE as i32, oy + TILE as i32);
                    let index = mask.tile_index(tx, ty);
                    if area.intersect(&selection.bounds).is_empty() {
                        mask.tiles[index] = Some(hidden.clone());
                        continue;
                    }
                    let mut tile = Tile::empty();
                    let mut any = false;
                    for y in 0..TILE as i32 {
                        for x in 0..TILE as i32 {
                            let shown = selection.coverage(ox + x, oy + y) as u32;
                            let amount = (255 - shown) * ONE / 255;
                            tile.0[y as usize * TILE + x as usize][3] = amount as u16;
                            any |= amount != 0;
                        }
                    }
                    if any {
                        mask.tiles[index] = Some(Arc::new(tile));
                    }
                }
            }
        }
        layer.mask = Some(Box::new(mask));
        layer.version = version;
        self.mark_dirty(self.bounds());
        true
    }

    /// Takes the active layer's mask away; everything it hid shows again.
    pub fn remove_mask(&mut self) -> bool {
        if self.active().mask.is_none() {
            return false;
        }
        self.checkpoint_layers();
        let version = self.stamp();
        let layer = &mut self.layers[self.active_layer];
        layer.mask = None;
        layer.version = version;
        self.mark_dirty(self.bounds());
        true
    }

    /// Works the active layer's mask into its pixels: what was hidden is
    /// erased for good, and the mask goes.
    pub fn apply_mask(&mut self) -> bool {
        if self.active().mask.is_none() {
            return false;
        }
        self.checkpoint_layers();
        let version = self.stamp();
        let layer = &mut self.layers[self.active_layer];
        layer.tiles = layer.shown_tiles();
        layer.mask = None;
        layer.version = version;
        self.mark_dirty(self.bounds());
        true
    }

    /// Swaps what the active layer's mask hides and shows.
    pub fn invert_mask(&mut self) -> bool {
        if self.active().mask.is_none() {
            return false;
        }
        self.checkpoint_layers();
        let version = self.stamp();
        let layer = &mut self.layers[self.active_layer];
        layer.version = version;
        let Some(mask) = layer.mask.as_deref_mut() else { return false };
        let hidden = Arc::new(Tile(vec![[0, 0, 0, ONE as u16]; TILE * TILE].into_boxed_slice().try_into().unwrap()));
        for tile in mask.tiles.iter_mut() {
            *tile = match tile.take() {
                None => Some(hidden.clone()),
                Some(old) => {
                    let mut turned = Tile::empty();
                    let mut any = false;
                    for (new, px) in turned.0.iter_mut().zip(old.0.iter()) {
                        new[3] = (ONE - (px[3] as u32).min(ONE)) as u16;
                        any |= new[3] != 0;
                    }
                    any.then(|| Arc::new(turned))
                }
            };
        }
        self.mark_dirty(self.bounds());
        true
    }

    /// Puts the active layer's mask in or out of effect without losing it.
    pub fn set_mask_enabled(&mut self, enabled: bool) -> bool {
        if self.active().mask.as_ref().is_none_or(|mask| mask.props.visible == enabled) {
            return false;
        }
        self.checkpoint_layers();
        let version = self.stamp();
        let layer = &mut self.layers[self.active_layer];
        layer.version = version;
        if let Some(mask) = layer.mask.as_deref_mut() {
            mask.props.visible = enabled;
        }
        self.mark_dirty(self.bounds());
        true
    }

    // --- Text layers -----------------------------------------------------------

    /// The active layer is text that can still be rewritten, so it cannot be
    /// painted on.
    pub fn active_is_text(&self) -> bool {
        self.active().text.is_some()
    }

    /// Adds a text layer above the active one and selects it. `rgba` is the
    /// text as drawn: 8-bit, not premultiplied, `width * height * 4` bytes,
    /// with its top-left corner at the spec's position.
    pub fn add_text_layer(&mut self, spec: TextSpec, width: usize, height: usize, rgba: &[u8]) {
        self.add_image_layer(&spec.layer_name(), width, height, rgba, spec.x, spec.y);
        self.layers[self.active_layer].text = Some(spec);
    }

    /// Rewrites a text layer: new words, typeface, size, colour or place, with
    /// the text drawn afresh in `rgba`. Changes made one after another to the
    /// same layer are a single undo step. Returns whether `index` is a text layer.
    pub fn update_text_layer(&mut self, index: usize, spec: TextSpec, width: usize, height: usize, rgba: &[u8]) -> bool {
        let Some(old) = self.layers.get(index).and_then(|layer| layer.text.clone()) else { return false };
        assert_eq!(rgba.len(), width * height * 4, "image buffer does not match its size");
        let id = self.layers[index].id;
        if self.text_session == Some(id) {
            self.revision += 1;
        } else {
            self.checkpoint_layers();
            self.text_session = Some(id);
        }
        let version = self.stamp();
        let layer = &mut self.layers[index];
        // A name that was taken from the text follows it.
        if layer.props.name == old.layer_name() {
            layer.props.name = spec.layer_name();
        }
        layer.tiles.iter_mut().for_each(|tile| *tile = None);
        super::tools::put_image(layer, width, height, rgba, spec.x, spec.y);
        layer.text = Some(spec);
        layer.version = version;
        self.mark_dirty(self.bounds());
        true
    }

    /// Closes the run of changes to a text layer, so the next one starts a
    /// new undo step.
    pub fn end_text_edit(&mut self) {
        self.text_session = None;
    }

    /// Turns a text layer into an ordinary one: it keeps its pixels and can be
    /// painted on, but not rewritten. Returns whether `index` was a text layer.
    pub fn rasterize_text(&mut self, index: usize) -> bool {
        if self.layers.get(index).is_none_or(|layer| layer.text.is_none()) {
            return false;
        }
        self.checkpoint_layers();
        self.layers[index].text = None;
        true
    }

    // --- Layer groups ---------------------------------------------------------

    /// Replaces a group's name, visibility and opacity as one undoable step.
    /// `coalesce` folds the change into the previous step when that step was
    /// also a group edit, so dragging a slider is undone in one go.
    pub fn set_group(&mut self, group: LayerGroup, coalesce: bool) {
        let Some(index) = self.groups.iter().position(|g| g.id == group.id) else { return };
        if self.groups[index] == group {
            return;
        }
        self.end_stroke();
        let before = self.groups.clone();
        self.groups[index] = group;
        if coalesce && matches!(self.undo.last(), Some(HistoryEntry::Groups(_))) {
            self.revision += 1;
        } else {
            self.push_undo(HistoryEntry::Groups(before));
        }
        self.mark_dirty(self.bounds());
    }

    /// Flattens the active layer into the one beneath it, baking in the active
    /// layer's opacity and blend mode.
    pub fn merge_down(&mut self) -> bool {
        if self.active_layer == 0 {
            return false;
        }
        self.checkpoint_layers();
        let top = self.layers.remove(self.active_layer);
        self.active_layer -= 1;
        self.prune_groups();
        let version = self.stamp();
        let below = &mut self.layers[self.active_layer];
        below.version = version;
        // With something merged into it, text is text no longer.
        below.text = None;
        // Masks are worked into the pixels first: the merged layer has none.
        if below.mask.is_some() {
            below.tiles = below.shown_tiles();
            below.mask = None;
        }
        let (opacity, mode, clipped) = (top.props.opacity15(), top.props.blend, top.props.clip);
        let top_tiles = top.shown_tiles();
        for (idx, src) in top_tiles.iter().enumerate() {
            let Some(src) = src else { continue };
            if clipped && below.tiles[idx].is_none() {
                continue; // clipped to nothing here
            }
            let dst = Arc::make_mut(below.tiles[idx].get_or_insert_with(|| Arc::new(Tile::empty())));
            for (d, s) in dst.0.iter_mut().zip(src.0.iter()) {
                let mut px = d.map(u32::from);
                // A clipped layer only counts where the layer beneath has pixels.
                let opacity = if clipped { (opacity * d[3] as u32) >> 15 } else { opacity };
                blend_over(&mut px, *s, opacity, mode);
                *d = px.map(|c| c as u16);
            }
        }
        self.mark_dirty(self.bounds());
        true
    }

    /// Replaces a layer's properties as one undoable step. `coalesce` folds the
    /// change into the previous step when that step edited the same layer's
    /// properties, so dragging a slider is undone in one go.
    pub fn set_layer_props(&mut self, index: usize, props: LayerProps, coalesce: bool) {
        if index >= self.layers.len() || self.layers[index].props == props {
            return;
        }
        self.end_stroke();
        let same_edit = coalesce
            && matches!(self.undo.last(), Some(HistoryEntry::Props { layer, .. }) if *layer == index);
        let old = std::mem::replace(&mut self.layers[index].props, props);
        if same_edit {
            self.revision += 1;
        } else {
            self.push_undo(HistoryEntry::Props { layer: index, props: old });
        }
        self.mark_dirty(self.bounds());
    }

    /// Changes the paper's colour and whether it shows, as one undoable step.
    pub fn set_paper(&mut self, colour: [u8; 3], visible: bool) {
        if (self.paper, self.paper_visible) == (colour, visible) {
            return;
        }
        self.end_stroke();
        let previous = HistoryEntry::Paper {
            colour: std::mem::replace(&mut self.paper, colour),
            visible: std::mem::replace(&mut self.paper_visible, visible),
        };
        self.push_undo(previous);
        self.mark_dirty(self.bounds());
    }

    /// Empties the active layer as an undoable step.
    pub fn clear_active_layer(&mut self) {
        self.end_stroke();
        if self.active_is_text() {
            return;
        }
        let li = self.active_layer;
        let tiles: Vec<_> = self.layers[li]
            .tiles
            .iter_mut()
            .enumerate()
            .filter_map(|(i, t)| t.take().map(|old| (i, Some(old))))
            .collect();
        if !tiles.is_empty() {
            self.layers[li].version = self.stamp();
            self.push_undo(HistoryEntry::Tiles { layer: li, mask: false, tiles });
            self.mark_dirty(self.bounds());
        }
    }

    // --- References -----------------------------------------------------------

    pub fn references(&self) -> &[Reference] {
        &self.references
    }

    /// Adds a reference image. Not part of the undo history, but it does count
    /// as an unsaved change.
    pub fn add_reference(&mut self, reference: Reference) {
        self.references.push(reference);
        self.revision += 1;
    }

    pub fn remove_reference(&mut self, index: usize) {
        if index < self.references.len() {
            self.references.remove(index);
            self.revision += 1;
        }
    }

    /// The document's contents as they are now, for saving.
    pub fn snapshot(&self) -> ProjectSnapshot {
        ProjectSnapshot {
            width: self.width,
            height: self.height,
            paper: self.paper,
            paper_visible: self.paper_visible,
            layers: self.layers.clone(),
            groups: self.groups.clone(),
            active_layer: self.active_layer,
            references: self.references.clone(),
        }
    }

    /// Builds a document from loaded contents, with a clean history.
    pub fn from_snapshot(snapshot: ProjectSnapshot) -> Self {
        let mut doc = Document::from_layers(snapshot.width, snapshot.height, snapshot.layers, snapshot.active_layer);
        doc.adopt_groups(snapshot.groups);
        doc.paper = snapshot.paper;
        doc.paper_visible = snapshot.paper_visible;
        doc.references = snapshot.references;
        doc
    }

    // --- Selection ------------------------------------------------------------

    pub fn selection(&self) -> Option<&Selection> {
        self.selection.as_deref()
    }

    /// A counter that changes whenever the selection changes.
    pub fn selection_stamp(&self) -> u64 {
        self.selection_stamp
    }

    /// Selects the inside of a closed polygon given in canvas coordinates.
    /// A polygon that covers nothing clears the selection.
    pub fn select_polygon(&mut self, points: &[(f32, f32)]) {
        self.select_polygon_with(points, SelectMode::Replace);
    }

    /// Selects the inside of a closed polygon, combined with the selection
    /// already there as `mode` says.
    pub fn select_polygon_with(&mut self, points: &[(f32, f32)], mode: SelectMode) {
        self.end_stroke();
        let shape = Selection::from_polygon(self.width, self.height, points);
        let next = match (shape, mode) {
            (shape, SelectMode::Replace) => shape,
            // Adding or taking away nothing changes nothing.
            (None, SelectMode::Add | SelectMode::Subtract) => return,
            (None, SelectMode::Intersect) => None,
            (Some(shape), _) => Selection::combined(self.selection.as_deref(), self.width, self.height, &shape.mask, mode),
        };
        self.set_selection(next.map(Arc::new));
    }

    /// Selects what was not selected, and the other way round.
    pub fn invert_selection(&mut self) {
        self.end_stroke();
        match self.selection.clone() {
            Some(selection) => self.set_selection(selection.inverted().map(Arc::new)),
            None => self.select_all(),
        }
    }

    /// Replaces the selection, remembering the old one for undo.
    pub(super) fn set_selection(&mut self, next: Option<Arc<Selection>>) {
        if self.selection.is_none() && next.is_none() {
            return;
        }
        let previous = std::mem::replace(&mut self.selection, next);
        self.selection_stamp += 1;
        // The selection is not part of the drawing: changing it leaves the
        // document as saved as it was.
        self.undo.push(HistoryEntry::Selection(previous));
        self.redo.clear();
        if self.undo.len() > MAX_UNDO_STEPS {
            self.undo.remove(0);
        }
    }

    pub fn select_all(&mut self) {
        let (w, h) = (self.width as f32, self.height as f32);
        self.select_polygon(&[(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)]);
    }

    pub fn deselect(&mut self) {
        self.end_stroke();
        self.set_selection(None);
    }

    // --- Strokes --------------------------------------------------------------

    /// A brush stroke, smudge or layer move is in progress.
    pub fn is_stroking(&self) -> bool {
        self.stroke.is_some() || self.smudge.is_some() || self.moving.is_some() || self.transforming.is_some()
    }

    pub fn begin_stroke(&mut self, brush: &BrushSettings, color: [u8; 3], erase: bool, p: StrokePoint) {
        if self.stroke.is_some() {
            self.end_stroke();
        }
        let li = self.active_layer;
        let on_mask = self.is_editing_mask();
        if self.active_is_text() && !on_mask {
            return;
        }
        let selection = self.selection.clone();
        let (symmetry, scale) = (self.symmetry, self.view_scale);
        let layer = &mut self.layers[li];
        let (stroke, rect) = match layer.mask.as_deref_mut().filter(|_| on_mask) {
            // On the mask, erasing hides and painting brings back: the mask
            // holds what is hidden, so the two swap, and colour plays no part.
            Some(mask) => ActiveStroke::begin(li, mask, brush, [0, 0, 0], !erase, selection, symmetry, scale, p),
            None => ActiveStroke::begin(li, layer, brush, color, erase, selection, symmetry, scale, p),
        };
        self.stroke = Some(stroke);
        self.stroke_on_mask = on_mask;
        self.mark_dirty(rect);
    }

    /// Where a stroke in progress has been drawn up to. With smoothing this
    /// trails behind the last point given.
    pub fn stroke_pen(&self) -> Option<(f32, f32)> {
        self.stroke.as_ref().map(|stroke| stroke.pen())
    }

    pub fn stroke_to(&mut self, p: StrokePoint) {
        if self.smudge.is_some() {
            self.smudge_to(p);
        }
        if let Some(stroke) = &mut self.stroke {
            let layer = &mut self.layers[stroke.layer];
            let target = match layer.mask.as_deref_mut().filter(|_| self.stroke_on_mask) {
                Some(mask) => mask,
                None => layer,
            };
            let rect = stroke.line_to(target, p);
            self.mark_dirty(rect);
        }
    }

    /// Finishes whatever is in progress (stroke, smudge or layer move) as one
    /// undoable step.
    pub fn end_stroke(&mut self) {
        self.end_smudge();
        self.end_layer_move();
        self.end_transform();
        if let Some(mut stroke) = self.stroke.take() {
            let on_mask = self.stroke_on_mask && self.layers[stroke.layer].mask.is_some();
            let index = stroke.layer;
            let rect = stroke.finish(self.stroke_target(index, on_mask));
            self.mark_dirty(rect);
            let layer = stroke.layer;
            let tiles = stroke.into_saved();
            self.commit_tiles_of(layer, on_mask, tiles);
        }
    }

    /// Records changed tiles of a layer as one undoable step.
    pub(super) fn commit_tiles(&mut self, layer: usize, tiles: Vec<(usize, Option<Arc<Tile>>)>) {
        self.commit_tiles_of(layer, false, tiles);
    }

    /// Records changed tiles of a layer, or of its mask, as one undoable step.
    fn commit_tiles_of(&mut self, layer: usize, mask: bool, tiles: Vec<(usize, Option<Arc<Tile>>)>) {
        if !tiles.is_empty() {
            self.layers[layer].version = self.stamp();
            self.push_undo(HistoryEntry::Tiles { layer, mask, tiles });
        }
    }

    /// What a stroke paints on: a layer, or that layer's mask.
    fn stroke_target(&mut self, layer: usize, mask: bool) -> &mut Layer {
        let layer = &mut self.layers[layer];
        if mask && layer.mask.is_some() {
            layer.mask.as_deref_mut().expect("just checked")
        } else {
            layer
        }
    }

    /// Abandons the stroke in progress, leaving no trace and no undo step.
    pub fn cancel_stroke(&mut self) {
        self.cancel_smudge();
        self.cancel_layer_move();
        self.cancel_transform();
        if let Some(stroke) = self.stroke.take() {
            let index = stroke.layer;
            let rect = stroke.revert(self.stroke_target(index, self.stroke_on_mask));
            self.mark_dirty(rect);
        }
    }

    // --- History --------------------------------------------------------------

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        self.end_stroke();
        self.text_session = None;
        match self.undo.pop() {
            Some(mut entry) => {
                self.swap_entry(&mut entry);
                self.redo.push(entry);
                true
            }
            None => false,
        }
    }

    pub fn redo(&mut self) -> bool {
        self.end_stroke();
        self.text_session = None;
        match self.redo.pop() {
            Some(mut entry) => {
                self.swap_entry(&mut entry);
                self.undo.push(entry);
                true
            }
            None => false,
        }
    }

    // --- Rendering ------------------------------------------------------------

    /// Returns and resets the area changed since the last call.
    pub fn take_dirty(&mut self) -> Option<IRect> {
        let d = std::mem::replace(&mut self.dirty, EMPTY);
        (!d.is_empty()).then_some(d)
    }

    /// Flattens `rect` (clipped to the canvas) over the paper into opaque 8-bit
    /// RGBA, row-major, `rect.width() * rect.height() * 4` bytes. The paper
    /// counts here even while it is hidden: this is what the fill and the
    /// colour picker go by.
    pub fn render_rgba8(&self, rect: IRect) -> Vec<u8> {
        self.render_some(rect, false)
    }

    /// The picture as it is exported: `rect` as 8-bit RGBA, not premultiplied.
    /// With the paper on show it is [`Document::render_rgba8`]; with the paper
    /// hidden, whatever no layer covers stays transparent.
    pub fn render_picture_rgba8(&self, rect: IRect) -> Vec<u8> {
        if self.paper_visible {
            return self.render_rgba8(rect);
        }
        let rect = rect.intersect(&self.bounds());
        let w = rect.width();
        let mut out = vec![0u8; w * rect.height() * 4];
        if rect.is_empty() {
            return out;
        }
        self.composite(rect, |_| true, [0; 4], |x, y, colour| {
            let Some(c) = colour.filter(|c| c[3] != 0) else { return };
            let alpha = c[3].min(ONE);
            let o = ((y - rect.y0) as usize * w + (x - rect.x0) as usize) * 4;
            for ch in 0..3 {
                out[o + ch] = ((c[ch].min(alpha) * 255 + alpha / 2) / alpha) as u8;
            }
            out[o + 3] = ((alpha * 255 + ONE / 2) >> 15) as u8;
        });
        out
    }

    /// The picture as the canvas shows it: opaque 8-bit RGBA. With the paper
    /// on show it is [`Document::render_rgba8`]; with the paper hidden, the
    /// picture lies over squares of the two `chequer` colours (sRGB), the
    /// usual sign that there is nothing behind.
    pub fn render_view_rgba8(&self, rect: IRect, chequer: [[u8; 3]; 2]) -> Vec<u8> {
        if self.paper_visible {
            return self.render_rgba8(rect);
        }
        let rect = rect.intersect(&self.bounds());
        let w = rect.width();
        let mut out = vec![255u8; w * rect.height() * 4];
        if rect.is_empty() {
            return out;
        }
        // Squares that can still be told apart with the whole canvas in view.
        let side = (self.width.min(self.height) / 64).clamp(8, 64) as i32;
        let grounds = chequer.map(|colour| colour.map(|v| (v as u32 * ONE + 127) / 255));
        self.composite(rect, |_| true, [0; 4], |x, y, colour| {
            let ground = grounds[((x / side + y / side) & 1) as usize];
            let c = colour.unwrap_or([0; 4]);
            let keep = ONE - c[3].min(ONE);
            let o = ((y - rect.y0) as usize * w + (x - rect.x0) as usize) * 4;
            for ch in 0..3 {
                let v = (c[ch] + ((ground[ch] * keep + ONE / 2) >> 15)).min(ONE);
                out[o + ch] = ((v * 255 + ONE / 2) >> 15) as u8;
            }
        });
        out
    }

    /// As [`Document::render_rgba8`], but showing only the reference layers.
    pub fn render_reference_rgba8(&self, rect: IRect) -> Vec<u8> {
        self.render_some(rect, true)
    }

    /// Whether any layer is marked as a reference for fills.
    pub fn has_reference_layers(&self) -> bool {
        self.layers.iter().any(|layer| layer.props.reference)
    }

    fn render_some(&self, rect: IRect, only_reference: bool) -> Vec<u8> {
        let rect = rect.intersect(&self.bounds());
        let (w, h) = (rect.width(), rect.height());
        let mut out = vec![255u8; w * h * 4];
        if rect.is_empty() {
            return out;
        }
        let paper = self.paper.map(|v| (v as u32 * ONE + 127) / 255);
        let to8 = |v: u32| ((v.min(ONE) * 255 + ONE / 2) >> 15) as u8;
        let paper8 = [to8(paper[0]), to8(paper[1]), to8(paper[2])];
        let shows = |layer: &Layer| !only_reference || layer.props.reference;
        self.composite(rect, shows, [paper[0], paper[1], paper[2], ONE], |x, y, color| {
            let o = ((y - rect.y0) as usize * w + (x - rect.x0) as usize) * 4;
            match color {
                Some(c) => {
                    out[o] = to8(c[0]);
                    out[o + 1] = to8(c[1]);
                    out[o + 2] = to8(c[2]);
                }
                None => out[o..o + 3].copy_from_slice(&paper8),
            }
        });
        out
    }

    /// Combines the layers that `shows` lets through, over `ground`
    /// (premultiplied, 15 bits a channel), for every pixel of `rect`, which
    /// must lie inside the canvas. `put` is given each pixel's place and
    /// colour, or `None` where no layer has anything at all.
    pub(super) fn composite(
        &self,
        rect: IRect,
        shows: impl Fn(&Layer) -> bool,
        ground: [u32; 4],
        mut put: impl FnMut(i32, i32, Option<[u32; 4]>),
    ) {
        // Whether each layer shows and how strongly, groups counted in.
        let display: Vec<(bool, u32)> = self
            .layers
            .iter()
            .map(|layer| {
                let (shown, opacity) = self.layer_display(layer);
                (shown && shows(layer), opacity)
            })
            .collect();
        // The groups each layer is gathered into before reaching the picture.
        let isolated: Vec<Vec<Isolated>> = self
            .layers
            .iter()
            .map(|layer| {
                let mut groups = self.isolation(layer);
                groups.truncate(MAX_ISOLATED);
                groups
            })
            .collect();
        let (tx0, tx1) = (rect.x0 as usize / TILE, (rect.x1 as usize - 1) / TILE);
        let (ty0, ty1) = (rect.y0 as usize / TILE, (rect.y1 as usize - 1) / TILE);
        for ty in ty0..=ty1 {
            for tx in tx0..=tx1 {
                let (ox, oy) = ((tx * TILE) as i32, (ty * TILE) as i32);
                let x0 = rect.x0.max(ox);
                let x1 = rect.x1.min(ox + TILE as i32);
                let y0 = rect.y0.max(oy);
                let y1 = rect.y1.min(oy + TILE as i32);
                // Each drawable layer's tile, with the tile and opacity of the
                // layer it is clipped to, if any.
                let mut tiles: Vec<(Source, &LayerProps, u32, Option<(Source, u32)>, &[Isolated])> = Vec::new();
                let mut clip_base: Option<(Source, u32)> = None;
                for (index, layer) in self.layers.iter().enumerate() {
                    let props = &layer.props;
                    let (shown, opacity) = display[index];
                    let isolated = isolated[index].as_slice();
                    let place = layer.tile_index(tx, ty);
                    let tile = layer.tiles[place].as_deref().map(|tile| Source { tile, mask: layer.mask_tile(place) });
                    if props.clip && index > 0 {
                        if let (true, Some(tile), Some(base)) = (shown, tile, clip_base) {
                            tiles.push((tile, props, opacity, Some(base), isolated));
                        }
                    } else {
                        // A hidden or empty base hides everything clipped to it.
                        clip_base = tile.filter(|_| shown).map(|t| (t, opacity));
                        if let (true, Some(tile)) = (shown, tile) {
                            tiles.push((tile, props, opacity, None, isolated));
                        }
                    }
                }
                for y in y0..y1 {
                    let row = (y - oy) as usize * TILE;
                    for x in x0..x1 {
                        if tiles.is_empty() {
                            put(x, y, None);
                            continue;
                        }
                        let i = row + (x - ox) as usize;
                        let mut c = ground;
                        // Groups that blend as one gather their layers apart, one
                        // inside another, and go over what is beneath them when
                        // the next thing that is not theirs comes up.
                        let mut open = [(NO_GROUP, [0u32; 4]); MAX_ISOLATED];
                        let mut depth = 0;
                        for (tile, props, opacity, base, groups) in &tiles {
                            let mut opacity = tile.shown(*opacity, i);
                            if let Some((base, base_opacity)) = base {
                                let under = base.shown(*base_opacity, i);
                                opacity = (opacity * ((base.tile.0[i][3] as u32 * under) >> 15)) >> 15;
                            }
                            // Close the groups this layer is not in; open the ones it is.
                            let mut shared = 0;
                            while shared < depth && shared < groups.len() && open[shared].0.id == groups[shared].id {
                                shared += 1;
                            }
                            while depth > shared {
                                depth -= 1;
                                let (group, gathered) = open[depth];
                                let under = if depth == 0 { &mut c } else { &mut open[depth - 1].1 };
                                blend_over(under, gathered.map(|v| v as u16), group.opacity, group.blend);
                            }
                            for group in &groups[shared..] {
                                open[depth] = (*group, [0; 4]);
                                depth += 1;
                            }
                            let onto = if depth == 0 { &mut c } else { &mut open[depth - 1].1 };
                            blend_over(onto, tile.tile.0[i], opacity, props.blend);
                        }
                        while depth > 0 {
                            depth -= 1;
                            let (group, gathered) = open[depth];
                            let under = if depth == 0 { &mut c } else { &mut open[depth - 1].1 };
                            blend_over(under, gathered.map(|v| v as u16), group.opacity, group.blend);
                        }
                        put(x, y, Some(c));
                    }
                }
            }
        }
    }

    // --- Internals ------------------------------------------------------------

    /// Replaces the canvas and every layer at once, as one undoable step. The
    /// selection, which is tied to the old canvas, is dropped.
    pub(super) fn replace_canvas(&mut self, width: usize, height: usize, layers: Vec<Layer>) {
        let previous = HistoryEntry::Canvas {
            width: std::mem::replace(&mut self.width, width),
            height: std::mem::replace(&mut self.height, height),
            layers: std::mem::replace(&mut self.layers, layers),
            groups: self.groups.clone(),
            active: self.active_layer,
            selection: self.selection.take(),
        };
        self.selection_stamp += 1;
        self.push_undo(previous);
        self.dirty = self.bounds();
    }

    /// A fresh stamp for a layer rebuilt elsewhere in the engine.
    pub(super) fn next_version(&mut self) -> u64 {
        self.stamp()
    }

    /// Records the layer stack as it is now, before a structural change.
    pub(super) fn checkpoint_layers(&mut self) {
        self.end_stroke();
        self.push_undo(HistoryEntry::Layers {
            layers: self.layers.clone(),
            groups: self.groups.clone(),
            active: self.active_layer,
        });
    }

    fn push_undo(&mut self, entry: HistoryEntry) {
        self.text_session = None;
        self.revision += 1;
        self.undo.push(entry);
        self.redo.clear();
        if self.undo.len() > MAX_UNDO_STEPS {
            self.undo.remove(0);
        }
    }

    fn swap_entry(&mut self, entry: &mut HistoryEntry) {
        if let HistoryEntry::Selection(selection) = entry {
            std::mem::swap(&mut self.selection, selection);
            self.selection_stamp += 1;
            return;
        }
        self.revision += 1;
        match entry {
            HistoryEntry::Selection(_) => {}
            HistoryEntry::Tiles { layer, mask, tiles } => {
                self.next_stamp += 1;
                let layer = &mut self.layers[*layer];
                layer.version = self.next_stamp;
                let tiles_x = layer.tiles_x;
                // The step was on the mask: that is whose tiles go back.
                let layer = match (*mask, layer.mask.as_deref_mut()) {
                    (true, Some(mask)) => mask,
                    (true, None) => return,
                    (false, _) => layer,
                };
                let mut rect = EMPTY;
                for (idx, saved) in tiles.iter_mut() {
                    std::mem::swap(&mut layer.tiles[*idx], saved);
                    let (tx, ty) = ((*idx % tiles_x) as i32, (*idx / tiles_x) as i32);
                    let t = TILE as i32;
                    rect = rect.union(&IRect::new(tx * t, ty * t, (tx + 1) * t, (ty + 1) * t));
                }
                self.mark_dirty(rect);
            }
            HistoryEntry::Groups(groups) => {
                std::mem::swap(&mut self.groups, groups);
                self.mark_dirty(self.bounds());
            }
            HistoryEntry::Canvas { width, height, layers, groups, active, selection } => {
                std::mem::swap(&mut self.width, width);
                std::mem::swap(&mut self.height, height);
                std::mem::swap(&mut self.layers, layers);
                std::mem::swap(&mut self.groups, groups);
                std::mem::swap(&mut self.active_layer, active);
                std::mem::swap(&mut self.selection, selection);
                self.selection_stamp += 1;
                self.dirty = self.bounds();
            }
            HistoryEntry::Layers { layers, groups, active } => {
                std::mem::swap(&mut self.groups, groups);
                std::mem::swap(&mut self.layers, layers);
                std::mem::swap(&mut self.active_layer, active);
                self.mark_dirty(self.bounds());
            }
            HistoryEntry::Props { layer, props } => {
                std::mem::swap(&mut self.layers[*layer].props, props);
                self.mark_dirty(self.bounds());
            }
            HistoryEntry::Paper { colour, visible } => {
                std::mem::swap(&mut self.paper, colour);
                std::mem::swap(&mut self.paper_visible, visible);
                self.mark_dirty(self.bounds());
            }
        }
    }

    pub(super) fn mark_dirty(&mut self, rect: IRect) {
        self.dirty = self.dirty.union(&rect.intersect(&self.bounds()));
    }
}
