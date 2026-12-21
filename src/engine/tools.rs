//! Tools other than the brush: flood fill, smudge and moving a layer.

use std::collections::HashMap;
use std::sync::Arc;

use super::brush::BrushSettings;
use super::document::Document;
use super::layer::{IRect, Layer, Px, Tile, ONE, TILE};
use super::selection::{SelectMode, Selection};
use super::stroke::StrokePoint;

/// Which layers a fill or a colour selection goes by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillSource {
    /// The layer being worked on.
    Layer,
    /// The layers marked as references (the line art, say).
    Reference,
    /// Every visible layer.
    All,
}

/// Remembers the original contents of every tile an edit touches.
#[derive(Default)]
pub(super) struct TileEdit {
    saved: HashMap<usize, Option<Arc<Tile>>>,
}

impl TileEdit {
    pub(super) fn tile_mut<'a>(&mut self, layer: &'a mut Layer, idx: usize) -> &'a mut Tile {
        self.saved.entry(idx).or_insert_with(|| layer.tiles[idx].clone());
        Arc::make_mut(layer.tiles[idx].get_or_insert_with(|| Arc::new(Tile::empty())))
    }

    pub(super) fn into_saved(self) -> Vec<(usize, Option<Arc<Tile>>)> {
        self.saved.into_iter().collect()
    }

    /// Puts every touched tile back.
    fn revert(self, layer: &mut Layer) {
        for (idx, orig) in self.saved {
            layer.tiles[idx] = orig;
        }
    }
}

// --- Flood fill -------------------------------------------------------------

impl Document {
    /// What fills and colour selections look at: 8-bit premultiplied RGBA per
    /// pixel, of the active layer alone, of the reference layers or of the
    /// whole picture. With no layer marked as a reference, asking for them
    /// gives the whole picture.
    fn fill_reference(&self, source: FillSource) -> Vec<[u8; 4]> {
        let (w, h) = (self.width, self.height);
        let flat = |rgba: Vec<u8>| rgba.chunks_exact(4).map(|p| [p[0], p[1], p[2], p[3]]).collect();
        match source {
            FillSource::Reference if self.has_reference_layers() => return flat(self.render_reference_rgba8(self.bounds())),
            FillSource::Reference | FillSource::All => return flat(self.render_rgba8(self.bounds())),
            FillSource::Layer => {}
        }
        let layer = &self.layers[self.active_layer];
        let mut pixels = vec![[0u8; 4]; w * h];
        for ty in 0..layer.tiles_y {
            for tx in 0..layer.tiles_x {
                let Some(tile) = &layer.tiles[layer.tile_index(tx, ty)] else { continue };
                for py in 0..TILE.min(h - ty * TILE) {
                    let row = (ty * TILE + py) * w + tx * TILE;
                    for px in 0..TILE.min(w - tx * TILE) {
                        pixels[row + px] = tile.0[py * TILE + px].map(|c| (c >> 7).min(255) as u8);
                    }
                }
            }
        }
        pixels
    }

    /// Selects the pixels whose colour is close to the one at (x, y): the
    /// area joined to that point, or every such pixel on the canvas. The
    /// result combines with the current selection as `mode` says. Returns
    /// whether the point was on the canvas.
    pub fn select_similar(&mut self, x: i32, y: i32, tolerance: f32, all_layers: bool, contiguous: bool, mode: SelectMode) -> bool {
        let source = if all_layers { FillSource::All } else { FillSource::Layer };
        self.select_similar_from(x, y, tolerance, source, contiguous, mode)
    }

    /// As [`Document::select_similar`], saying which layers to go by.
    pub fn select_similar_from(
        &mut self,
        x: i32,
        y: i32,
        tolerance: f32,
        source: FillSource,
        contiguous: bool,
        mode: SelectMode,
    ) -> bool {
        self.end_stroke();
        let (w, h) = (self.width, self.height);
        if x < 0 || y < 0 || x as usize >= w || y as usize >= h {
            return false;
        }
        let reference = self.fill_reference(source);
        let seed = reference[y as usize * w + x as usize];
        let limit = (tolerance.clamp(0.0, 1.0) * 255.0).round() as i32;
        let matches = |p: [u8; 4]| (0..4).all(|c| (p[c] as i32 - seed[c] as i32).abs() <= limit);
        let mut mask = vec![0u8; w * h];
        if contiguous {
            let mut stack = vec![(x as usize, y as usize)];
            mask[y as usize * w + x as usize] = 255;
            while let Some((cx, cy)) = stack.pop() {
                let mut visit = |nx: usize, ny: usize| {
                    let i = ny * w + nx;
                    if mask[i] == 0 && matches(reference[i]) {
                        mask[i] = 255;
                        stack.push((nx, ny));
                    }
                };
                if cx > 0 {
                    visit(cx - 1, cy);
                }
                if cx + 1 < w {
                    visit(cx + 1, cy);
                }
                if cy > 0 {
                    visit(cx, cy - 1);
                }
                if cy + 1 < h {
                    visit(cx, cy + 1);
                }
            }
        } else {
            for (cell, pixel) in mask.iter_mut().zip(&reference) {
                if matches(*pixel) {
                    *cell = 255;
                }
            }
        }
        let next = Selection::combined(self.selection.as_deref(), w, h, &mask, mode);
        self.set_selection(next.map(Arc::new));
        true
    }

    /// Fills the area around (`x`, `y`) on the active layer with `color`.
    ///
    /// The area is every connected pixel within `tolerance` (0..=1) of the one
    /// clicked, judged on the active layer alone or, with `all_layers`, on the
    /// whole picture. The fill also reaches one pixel under the area's border, so
    /// no light fringe is left along anti-aliased line art. Returns whether
    /// anything was filled.
    pub fn flood_fill(&mut self, x: i32, y: i32, color: [u8; 3], tolerance: f32, all_layers: bool) -> bool {
        let source = if all_layers { FillSource::All } else { FillSource::Layer };
        self.flood_fill_from(x, y, color, tolerance, source)
    }

    /// As [`Document::flood_fill`], saying which layers bound the area: with
    /// [`FillSource::Reference`] the fill goes by the reference layers alone,
    /// whatever is on the layer being filled or on any other.
    pub fn flood_fill_from(&mut self, x: i32, y: i32, color: [u8; 3], tolerance: f32, source: FillSource) -> bool {
        self.end_stroke();
        if self.active_is_text() {
            return false;
        }
        let (w, h) = (self.width, self.height);
        if x < 0 || y < 0 || x as usize >= w || y as usize >= h {
            return false;
        }
        let li = self.active_layer;
        if !self.layers[li].props.visible {
            return false;
        }

        let reference = self.fill_reference(source);
        let seed = reference[y as usize * w + x as usize];
        let limit = (tolerance.clamp(0.0, 1.0) * 255.0).round() as i32;
        let selection = self.selection.clone();
        let selected = |i: usize| selection.as_ref().is_none_or(|s| s.mask[i] >= 128);
        if !selected(y as usize * w + x as usize) {
            return false;
        }
        let matches = |p: [u8; 4]| (0..4).all(|c| (p[c] as i32 - seed[c] as i32).abs() <= limit);

        // 0 = untouched, 1 = border (fill goes underneath), 2 = inside the area.
        let mut mask = vec![0u8; w * h];
        let mut stack = vec![(x as usize, y as usize)];
        mask[y as usize * w + x as usize] = 2;
        let (mut x0, mut y0, mut x1, mut y1) = (x as usize, y as usize, x as usize, y as usize);
        while let Some((cx, cy)) = stack.pop() {
            let mut visit = |nx: usize, ny: usize| {
                let i = ny * w + nx;
                if mask[i] == 2 || !selected(i) {
                    return;
                }
                if matches(reference[i]) {
                    mask[i] = 2;
                    stack.push((nx, ny));
                } else {
                    mask[i] = 1;
                }
                x0 = x0.min(nx);
                x1 = x1.max(nx);
                y0 = y0.min(ny);
                y1 = y1.max(ny);
            };
            if cx > 0 {
                visit(cx - 1, cy);
            }
            if cx + 1 < w {
                visit(cx + 1, cy);
            }
            if cy > 0 {
                visit(cx, cy - 1);
            }
            if cy + 1 < h {
                visit(cx, cy + 1);
            }
        }

        let paint = color.map(|v| (v as u32 * ONE + 127) / 255);
        let layer = &mut self.layers[li];
        let lock = layer.props.alpha_lock;
        let mut edit = TileEdit::default();
        for ty in y0 / TILE..=y1 / TILE {
            for tx in x0 / TILE..=x1 / TILE {
                let (ox, oy) = (tx * TILE, ty * TILE);
                let rows = oy.max(y0)..(oy + TILE).min(y1 + 1);
                let cols = ox.max(x0)..(ox + TILE).min(x1 + 1);
                if !rows.clone().any(|py| cols.clone().any(|px| mask[py * w + px] != 0)) {
                    continue;
                }
                let idx = layer.tile_index(tx, ty);
                if lock && layer.tiles[idx].is_none() {
                    continue; // nothing to recolour
                }
                let tile = edit.tile_mut(layer, idx);
                for py in rows.clone() {
                    for px in cols.clone() {
                        let kind = mask[py * w + px];
                        if kind == 0 {
                            continue;
                        }
                        let d = &mut tile.0[(py - oy) * TILE + (px - ox)];
                        let own = d[3] as u32;
                        if lock {
                            // Recolour what is there, keeping its transparency.
                            if kind == 2 {
                                for c in 0..3 {
                                    d[c] = ((paint[c] * own + ONE / 2) >> 15) as u16;
                                }
                            }
                        } else if kind == 2 {
                            *d = [paint[0] as u16, paint[1] as u16, paint[2] as u16, ONE as u16];
                        } else {
                            // Border: paint behind the existing pixel.
                            let gap = ONE - own;
                            for c in 0..3 {
                                d[c] = (d[c] as u32 + ((paint[c] * gap + ONE / 2) >> 15)) as u16;
                            }
                            d[3] = ONE as u16;
                        }
                    }
                }
            }
        }
        let saved = edit.into_saved();
        let changed = !saved.is_empty();
        self.commit_tiles(li, saved);
        self.mark_dirty(IRect::new(x0 as i32, y0 as i32, x1 as i32 + 1, y1 as i32 + 1));
        changed
    }
}

// --- Smudge -----------------------------------------------------------------

pub(super) struct SmudgeStroke {
    layer: usize,
    brush: BrushSettings,
    last: StrokePoint,
    edit: TileEdit,
    selection: Option<Arc<Selection>>,
}

impl Document {
    /// Starts dragging paint around on the active layer. The brush's size and
    /// hardness shape the tip; its flow is the smudge strength.
    pub fn begin_smudge(&mut self, brush: &BrushSettings, p: StrokePoint) {
        self.end_stroke();
        if self.active_is_text() {
            return;
        }
        self.smudge = Some(SmudgeStroke {
            layer: self.active_layer,
            brush: brush.clone(),
            last: p,
            edit: TileEdit::default(),
            selection: self.selection.clone(),
        });
    }

    pub(super) fn smudge_to(&mut self, p: StrokePoint) {
        let Some(mut smudge) = self.smudge.take() else { return };
        let layer = &mut self.layers[smudge.layer];
        let mut dirty = IRect::new(0, 0, 0, 0);
        loop {
            let (dx, dy) = (p.x - smudge.last.x, p.y - smudge.last.y);
            let dist = (dx * dx + dy * dy).sqrt();
            let radius = (smudge.brush.diameter_at(p.pressure) * 0.5).max(1.0);
            // Short steps keep the smear continuous.
            let step = (radius * 0.2).clamp(1.0, 6.0);
            if dist < step {
                break;
            }
            let (sx, sy) = (dx / dist * step, dy / dist * step);
            let t = step / dist;
            let to = StrokePoint::new(
                smudge.last.x + sx,
                smudge.last.y + sy,
                smudge.last.pressure + (p.pressure - smudge.last.pressure) * t,
            );
            let selection = smudge.selection.as_deref();
            dirty = dirty.union(&smudge_step(layer, &mut smudge.edit, &smudge.brush, selection, to, sx, sy));
            smudge.last = to;
        }
        self.smudge = Some(smudge);
        self.mark_dirty(dirty);
    }

    pub(super) fn end_smudge(&mut self) {
        if let Some(smudge) = self.smudge.take() {
            self.commit_tiles(smudge.layer, smudge.edit.into_saved());
        }
    }

    pub(super) fn cancel_smudge(&mut self) {
        if let Some(smudge) = self.smudge.take() {
            smudge.edit.revert(&mut self.layers[smudge.layer]);
            self.mark_dirty(self.bounds());
        }
    }
}

/// Pulls the pixels around `at` one step along (`sx`, `sy`): each pixel under
/// the tip moves towards the colour that was one step behind it.
fn smudge_step(
    layer: &mut Layer,
    edit: &mut TileEdit,
    brush: &BrushSettings,
    selection: Option<&Selection>,
    at: StrokePoint,
    sx: f32,
    sy: f32,
) -> IRect {
    let radius = (brush.diameter_at(at.pressure) * 0.5).max(1.0);
    let strength = brush.flow_at(at.pressure).clamp(0.0, 1.0);
    let falloff = (radius * (1.0 - brush.hardness.clamp(0.0, 1.0))).max(1.0);
    let outer = radius + 0.5;
    let rect = IRect::new(
        (at.x - outer).floor() as i32,
        (at.y - outer).floor() as i32,
        (at.x + outer).ceil() as i32 + 1,
        (at.y + outer).ceil() as i32 + 1,
    )
    .intersect(&layer.bounds());
    if rect.is_empty() || strength <= 0.0 {
        return IRect::new(0, 0, 0, 0);
    }
    // Snapshot of the area plus a margin for sampling one step back.
    let margin = sx.abs().max(sy.abs()).ceil() as i32 + 2;
    let src = IRect::new(rect.x0 - margin, rect.y0 - margin, rect.x1 + margin, rect.y1 + margin);
    let sw = src.width();
    let mut buffer = vec![[0u16; 4]; sw * src.height()];
    for y in src.y0..src.y1 {
        for x in src.x0..src.x1 {
            buffer[(y - src.y0) as usize * sw + (x - src.x0) as usize] = layer.pixel(x, y);
        }
    }
    let at_buffer = |x: i32, y: i32| buffer[(y - src.y0) as usize * sw + (x - src.x0) as usize];
    let sample = |fx: f32, fy: f32| -> [f32; 4] {
        let (x0, y0) = (fx.floor(), fy.floor());
        let (tx, ty) = (fx - x0, fy - y0);
        let (x0, y0) = (x0 as i32, y0 as i32);
        let (a, b, c, d) = (at_buffer(x0, y0), at_buffer(x0 + 1, y0), at_buffer(x0, y0 + 1), at_buffer(x0 + 1, y0 + 1));
        std::array::from_fn(|i| {
            let top = a[i] as f32 + (b[i] as f32 - a[i] as f32) * tx;
            let bottom = c[i] as f32 + (d[i] as f32 - c[i] as f32) * tx;
            top + (bottom - top) * ty
        })
    };

    let lock = layer.props.alpha_lock;
    for y in rect.y0..rect.y1 {
        for x in rect.x0..rect.x1 {
            let (fx, fy) = (x as f32 + 0.5 - at.x, y as f32 + 0.5 - at.y);
            let d = (fx * fx + fy * fy).sqrt();
            if d >= outer {
                continue;
            }
            let mut weight = ((outer - d) / falloff).min(1.0);
            weight = weight * weight * (3.0 - 2.0 * weight) * strength;
            if let Some(selection) = selection {
                weight *= selection.coverage(x, y) as f32 / 255.0;
            }
            let here = at_buffer(x, y);
            let behind = sample(x as f32 - sx, y as f32 - sy);
            if here == [0; 4] && behind[3] < 0.5 {
                continue; // transparent stays transparent; do not allocate tiles
            }
            let mut out: Px = std::array::from_fn(|i| {
                (here[i] as f32 + (behind[i] - here[i] as f32) * weight).round().clamp(0.0, ONE as f32) as u16
            });
            if lock {
                out[3] = here[3];
            }
            for c in 0..3 {
                out[c] = out[c].min(out[3]);
            }
            if out != here {
                let (ux, uy) = (x as usize, y as usize);
                let idx = layer.tile_index(ux / TILE, uy / TILE);
                edit.tile_mut(layer, idx).0[(uy % TILE) * TILE + ux % TILE] = out;
            }
        }
    }
    rect
}

// --- Moving a layer ---------------------------------------------------------

pub(super) struct MoveSession {
    /// The layers on the move, each as it was when the move began.
    parts: Vec<MovePart>,
    offset: (i32, i32),
}

struct MovePart {
    layer: usize,
    original: Vec<Option<Arc<Tile>>>,
    /// The layer's mask as it was, which moves along with the layer.
    original_mask: Option<Vec<Option<Arc<Tile>>>>,
}

impl Document {
    /// The places in the stack of the layers with these ids, bottom first.
    fn places_of(&self, layers: &[u64]) -> Vec<usize> {
        (0..self.layers.len()).filter(|&i| layers.contains(&self.layers[i].id)).collect()
    }

    /// Starts moving the active layer's contents.
    pub fn begin_layer_move(&mut self) {
        let id = self.active().id;
        self.begin_move_of(&[id]);
    }

    /// Starts moving the contents of the layers with these ids, all as one:
    /// the layers of a group, say.
    pub fn begin_move_of(&mut self, layers: &[u64]) {
        self.end_stroke();
        let parts: Vec<MovePart> = self
            .places_of(layers)
            .into_iter()
            .map(|place| {
                let layer = &self.layers[place];
                MovePart {
                    layer: place,
                    original: layer.tiles.clone(),
                    original_mask: layer.mask.as_ref().map(|mask| mask.tiles.clone()),
                }
            })
            .collect();
        if !parts.is_empty() {
            self.moving = Some(MoveSession { parts, offset: (0, 0) });
        }
    }

    /// Places the layers `dx`, `dy` pixels from where the move began. Pixels
    /// pushed off the canvas come back if they are dragged back before the
    /// move ends.
    pub fn move_layer_to(&mut self, dx: i32, dy: i32) {
        let Some(session) = &mut self.moving else { return };
        if session.offset == (dx, dy) {
            return;
        }
        session.offset = (dx, dy);
        for part in &session.parts {
            let layer = &mut self.layers[part.layer];
            layer.tiles = shifted(layer, &part.original, dx, dy);
            if let (Some(mask), Some(original)) = (layer.mask.as_deref_mut(), &part.original_mask) {
                mask.tiles = shifted(mask, original, dx, dy);
            }
        }
        self.mark_dirty(self.bounds());
    }

    pub(super) fn end_layer_move(&mut self) {
        let Some(session) = self.moving.take() else { return };
        if session.offset == (0, 0) {
            return;
        }
        let whole = session.parts.len() > 1
            || session.parts.iter().any(|part| self.layers[part.layer].text.is_some() || part.original_mask.is_some());
        if !whole {
            let Some(part) = session.parts.into_iter().next() else { return };
            let now = &self.layers[part.layer].tiles;
            let saved: Vec<_> = part
                .original
                .into_iter()
                .enumerate()
                .filter(|(i, orig)| orig.is_some() || now[*i].is_some())
                .collect();
            self.commit_tiles(part.layer, saved);
            return;
        }
        // Several layers go as one step; text remembers where it is, and a
        // mask moves with its layer. So the move is recorded with the layers
        // as a whole rather than as changed pixels: they go back to how they
        // were, the stack is noted down, and then they take their new place.
        let mut moved = Vec::new();
        for part in session.parts {
            let layer = &mut self.layers[part.layer];
            let tiles = std::mem::replace(&mut layer.tiles, part.original);
            let mask = match (layer.mask.as_deref_mut(), part.original_mask) {
                (Some(mask), Some(original)) => Some(std::mem::replace(&mut mask.tiles, original)),
                _ => None,
            };
            moved.push((part.layer, tiles, mask));
        }
        self.checkpoint_layers();
        for (place, tiles, mask_tiles) in moved {
            let version = self.next_version();
            let layer = &mut self.layers[place];
            layer.tiles = tiles;
            if let (Some(mask), Some(tiles)) = (layer.mask.as_deref_mut(), mask_tiles) {
                mask.tiles = tiles;
            }
            layer.version = version;
            if let Some(text) = &mut layer.text {
                text.x += session.offset.0;
                text.y += session.offset.1;
            }
        }
        self.mark_dirty(self.bounds());
    }

    pub(super) fn cancel_layer_move(&mut self) {
        if let Some(session) = self.moving.take() {
            for part in session.parts {
                let layer = &mut self.layers[part.layer];
                layer.tiles = part.original;
                if let (Some(mask), Some(original)) = (layer.mask.as_deref_mut(), part.original_mask) {
                    mask.tiles = original;
                }
            }
            self.mark_dirty(self.bounds());
        }
    }
}

/// The tile table of `layer` with `original` contents moved by (`dx`, `dy`).
fn shifted(layer: &Layer, original: &[Option<Arc<Tile>>], dx: i32, dy: i32) -> Vec<Option<Arc<Tile>>> {
    let t = TILE as i32;
    let mut out: Vec<Option<Arc<Tile>>> = vec![None; original.len()];
    if dx % t == 0 && dy % t == 0 {
        // Whole-tile moves just rearrange the table.
        let (sx, sy) = (dx / t, dy / t);
        for ty in 0..layer.tiles_y as i32 {
            for tx in 0..layer.tiles_x as i32 {
                let (nx, ny) = (tx + sx, ty + sy);
                if nx >= 0 && ny >= 0 && (nx as usize) < layer.tiles_x && (ny as usize) < layer.tiles_y {
                    out[layer.tile_index(nx as usize, ny as usize)] =
                        original[layer.tile_index(tx as usize, ty as usize)].clone();
                }
            }
        }
        trim_edges(layer, &mut out);
        return out;
    }
    let bounds = layer.bounds();
    for ty in 0..layer.tiles_y {
        for tx in 0..layer.tiles_x {
            let Some(src) = &original[layer.tile_index(tx, ty)] else { continue };
            let (ox, oy) = ((tx * TILE) as i32, (ty * TILE) as i32);
            // Where this tile's pixels land, clipped to the canvas.
            let dest = IRect::new(ox + dx, oy + dy, ox + dx + t, oy + dy + t).intersect(&bounds);
            if dest.is_empty() {
                continue;
            }
            for dty in dest.y0 / t..=(dest.y1 - 1) / t {
                for dtx in dest.x0 / t..=(dest.x1 - 1) / t {
                    let part = dest.intersect(&IRect::new(dtx * t, dty * t, (dtx + 1) * t, (dty + 1) * t));
                    let idx = layer.tile_index(dtx as usize, dty as usize);
                    let tile = Arc::make_mut(out[idx].get_or_insert_with(|| Arc::new(Tile::empty())));
                    let width = part.width();
                    for y in part.y0..part.y1 {
                        let from = ((y - dy - oy) * t + (part.x0 - dx - ox)) as usize;
                        let to = ((y - dty * t) * t + (part.x0 - dtx * t)) as usize;
                        tile.0[to..to + width].copy_from_slice(&src.0[from..from + width]);
                    }
                }
            }
        }
    }
    out
}

/// Clears pixels that whole-tile moves carried past the right or bottom edge of
/// the canvas (tiles on those edges extend beyond it).
fn trim_edges(layer: &Layer, tiles: &mut [Option<Arc<Tile>>]) {
    let (w, h) = (layer.width, layer.height);
    for ty in 0..layer.tiles_y {
        for tx in 0..layer.tiles_x {
            let (ox, oy) = (tx * TILE, ty * TILE);
            if ox + TILE <= w && oy + TILE <= h {
                continue;
            }
            let Some(tile) = &mut tiles[ty * layer.tiles_x + tx] else { continue };
            let tile = Arc::make_mut(tile);
            for py in 0..TILE {
                for px in 0..TILE {
                    if ox + px >= w || oy + py >= h {
                        tile.0[py * TILE + px] = [0; 4];
                    }
                }
            }
        }
    }
}

// --- Inserting images -------------------------------------------------------

impl Document {
    /// Adds a layer above the active one holding an image, with its top-left
    /// corner at (`x`, `y`) on the canvas; parts outside the canvas are dropped.
    /// `rgba` is 8-bit, not premultiplied, row-major, `width * height * 4` bytes.
    pub fn add_image_layer(&mut self, name: &str, width: usize, height: usize, rgba: &[u8], x: i32, y: i32) {
        assert_eq!(rgba.len(), width * height * 4, "image buffer does not match its size");
        self.add_layer();
        let li = self.active_layer;
        let layer = &mut self.layers[li];
        layer.props.name = name.to_owned();
        put_image(layer, width, height, rgba, x, y);
        self.mark_dirty(self.bounds());
    }
}

/// Writes an image into a layer with its top-left corner at (`x`, `y`);
/// parts outside the canvas are dropped. `rgba` is 8-bit, not premultiplied.
pub(super) fn put_image(layer: &mut Layer, width: usize, height: usize, rgba: &[u8], x: i32, y: i32) {
    let area = IRect::new(x, y, x + width as i32, y + height as i32).intersect(&layer.bounds());
    for cy in area.y0..area.y1 {
        for cx in area.x0..area.x1 {
            let i = ((cy - y) as usize * width + (cx - x) as usize) * 4;
            let alpha = rgba[i + 3] as u32;
            if alpha == 0 {
                continue;
            }
            let a15 = (alpha * ONE + 127) / 255;
            let px: Px = [
                (((rgba[i] as u32 * ONE + 127) / 255 * a15 + ONE / 2) >> 15) as u16,
                (((rgba[i + 1] as u32 * ONE + 127) / 255 * a15 + ONE / 2) >> 15) as u16,
                (((rgba[i + 2] as u32 * ONE + 127) / 255 * a15 + ONE / 2) >> 15) as u16,
                a15 as u16,
            ];
            let (ux, uy) = (cx as usize, cy as usize);
            let idx = layer.tile_index(ux / TILE, uy / TILE);
            let tile = Arc::make_mut(layer.tiles[idx].get_or_insert_with(|| Arc::new(Tile::empty())));
            tile.0[(uy % TILE) * TILE + ux % TILE] = px;
        }
    }
}

// --- Scaling and rotating a layer -------------------------------------------

/// Placement of a layer's contents relative to where they were: scaled and
/// rotated about the centre of their bounding box, then shifted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayerTransform {
    pub scale: (f32, f32),
    /// Clockwise, in radians.
    pub rotation: f32,
    pub offset: (f32, f32),
}

impl LayerTransform {
    pub const IDENTITY: LayerTransform = LayerTransform { scale: (1.0, 1.0), rotation: 0.0, offset: (0.0, 0.0) };
}

pub(super) struct TransformSession {
    /// The layers being transformed, which all go through the same change.
    parts: Vec<TransformPart>,
    selected: bool,
    /// The box around everything that moves, on every layer.
    bounds: IRect,
    current: LayerTransform,
}

struct TransformPart {
    layer: usize,
    original: Vec<Option<Arc<Tile>>>,
    /// The pixels being transformed: the whole layer, or its selected part.
    floating: Vec<Option<Arc<Tile>>>,
    /// What stays behind when only a selection is transformed.
    base: Vec<Option<Arc<Tile>>>,
}

impl Document {
    /// The transform in progress is still open.
    pub fn is_transforming(&self) -> bool {
        self.transforming.is_some()
    }

    /// The first of the layers with these ids, from the bottom, that cannot
    /// be reshaped or mirrored: text cannot, and a mask would be left behind.
    pub fn fixed_among(&self, layers: &[u64]) -> Option<&Layer> {
        self.layers.iter().find(|layer| layers.contains(&layer.id) && (layer.text.is_some() || layer.mask.is_some()))
    }

    /// Starts transforming the active layer, or only its selected part when
    /// there is a selection. Returns the bounding box of the pixels that will
    /// move, or `None` (and starts nothing) if there are none.
    pub fn begin_transform(&mut self) -> Option<IRect> {
        let id = self.active().id;
        self.begin_transform_of(&[id])
    }

    /// Starts transforming the layers with these ids as one (the layers of a
    /// group, say), or only their selected part when there is a selection.
    /// Returns the bounding box of the pixels that will move, on all of them
    /// together, or `None` (and starts nothing) if there are none or if one of
    /// the layers cannot be reshaped; see [`Document::fixed_among`].
    pub fn begin_transform_of(&mut self, layers: &[u64]) -> Option<IRect> {
        self.end_stroke();
        if self.fixed_among(layers).is_some() {
            return None;
        }
        let mut parts = Vec::new();
        let mut bounds: Option<IRect> = None;
        for place in self.places_of(layers) {
            let layer = &self.layers[place];
            let (floating, base) = match &self.selection {
                Some(selection) => split_by_selection(layer, selection),
                None => (layer.tiles.clone(), vec![None; layer.tiles.len()]),
            };
            // A layer with nothing to move stays out of it.
            let Some(own) = content_bounds(layer, &floating) else { continue };
            bounds = Some(bounds.map_or(own, |all| all.union(&own)));
            parts.push(TransformPart { layer: place, original: layer.tiles.clone(), floating, base });
        }
        let bounds = bounds?;
        self.transforming = Some(TransformSession {
            parts,
            selected: self.selection.is_some(),
            bounds,
            current: LayerTransform::IDENTITY,
        });
        Some(bounds)
    }

    /// Redraws the layers from their original contents with `transform` applied.
    pub fn set_transform(&mut self, transform: LayerTransform) {
        let Some(session) = &mut self.transforming else { return };
        if session.current == transform {
            return;
        }
        session.current = transform;
        for part in &session.parts {
            let layer = &mut self.layers[part.layer];
            layer.tiles = if transform == LayerTransform::IDENTITY {
                part.original.clone()
            } else {
                let moved = transformed(layer, &part.floating, session.bounds, transform);
                if session.selected {
                    stacked(&part.base, moved)
                } else {
                    moved
                }
            };
        }
        self.mark_dirty(self.bounds());
    }

    pub(super) fn end_transform(&mut self) {
        let Some(mut session) = self.transforming.take() else { return };
        if session.current == LayerTransform::IDENTITY {
            return;
        }
        if session.parts.len() == 1 {
            let Some(part) = session.parts.pop() else { return };
            let now = &self.layers[part.layer].tiles;
            let saved: Vec<_> = part
                .original
                .into_iter()
                .enumerate()
                .filter(|(i, orig)| orig.is_some() || now[*i].is_some())
                .collect();
            self.commit_tiles(part.layer, saved);
        } else {
            // Several layers are one step: they go back to how they were, the
            // stack is noted down, and then they take their new shape.
            let mut reshaped = Vec::new();
            for part in session.parts {
                let tiles = std::mem::replace(&mut self.layers[part.layer].tiles, part.original);
                reshaped.push((part.layer, tiles));
            }
            self.checkpoint_layers();
            for (place, tiles) in reshaped {
                let version = self.next_version();
                let layer = &mut self.layers[place];
                layer.tiles = tiles;
                layer.version = version;
            }
            self.mark_dirty(self.bounds());
        }
        if session.selected {
            // The outline no longer matches what was moved.
            self.selection = None;
            self.selection_stamp += 1;
        }
    }

    pub(super) fn cancel_transform(&mut self) {
        if let Some(session) = self.transforming.take() {
            for part in session.parts {
                self.layers[part.layer].tiles = part.original;
            }
            self.mark_dirty(self.bounds());
        }
    }
}

/// Splits a layer's tiles into the selected part and the rest.
fn split_by_selection(layer: &Layer, selection: &Selection) -> (Vec<Option<Arc<Tile>>>, Vec<Option<Arc<Tile>>>) {
    let mut floating: Vec<Option<Arc<Tile>>> = vec![None; layer.tiles.len()];
    let mut base = layer.tiles.clone();
    let b = selection.bounds;
    for ty in b.y0 as usize / TILE..=(b.y1 as usize - 1) / TILE {
        for tx in b.x0 as usize / TILE..=(b.x1 as usize - 1) / TILE {
            let idx = layer.tile_index(tx, ty);
            let Some(source) = &layer.tiles[idx] else { continue };
            let (mut taken, mut left) = (Tile::empty(), Tile::empty());
            let mut any = false;
            for py in 0..TILE {
                for px in 0..TILE {
                    let i = py * TILE + px;
                    let m = selection.coverage((tx * TILE + px) as i32, (ty * TILE + py) as i32) as u32;
                    let p = source.0[i];
                    let part: Px = std::array::from_fn(|c| ((p[c] as u32 * m + 127) / 255) as u16);
                    left.0[i] = std::array::from_fn(|c| p[c] - part[c]);
                    taken.0[i] = part;
                    any |= part[3] != 0;
                }
            }
            if any {
                floating[idx] = Some(Arc::new(taken));
                base[idx] = Some(Arc::new(left));
            }
        }
    }
    (floating, base)
}

/// `top` composited over `base`, tile by tile.
fn stacked(base: &[Option<Arc<Tile>>], top: Vec<Option<Arc<Tile>>>) -> Vec<Option<Arc<Tile>>> {
    base.iter()
        .zip(top)
        .map(|(below, above)| match (below, above) {
            (None, above) => above,
            (below, None) => below.clone(),
            (Some(below), Some(mut above)) => {
                let tile = Arc::make_mut(&mut above);
                for (a, b) in tile.0.iter_mut().zip(below.0.iter()) {
                    let keep = ONE - a[3] as u32;
                    for c in 0..4 {
                        a[c] = (a[c] as u32 + ((b[c] as u32 * keep + ONE / 2) >> 15)).min(ONE) as u16;
                    }
                }
                Some(above)
            }
        })
        .collect()
}

/// Smallest rectangle containing every non-transparent pixel of `tiles`.
fn content_bounds(layer: &Layer, tiles: &[Option<Arc<Tile>>]) -> Option<IRect> {
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0usize, 0usize);
    for ty in 0..layer.tiles_y {
        for tx in 0..layer.tiles_x {
            let Some(tile) = &tiles[layer.tile_index(tx, ty)] else { continue };
            for py in 0..TILE {
                for px in 0..TILE {
                    if tile.0[py * TILE + px][3] != 0 {
                        let (x, y) = (tx * TILE + px, ty * TILE + py);
                        x0 = x0.min(x);
                        x1 = x1.max(x);
                        y0 = y0.min(y);
                        y1 = y1.max(y);
                    }
                }
            }
        }
    }
    (x0 != usize::MAX).then(|| IRect::new(x0 as i32, y0 as i32, x1 as i32 + 1, y1 as i32 + 1))
}

/// The tile table of `layer` with `original` contents scaled, rotated and
/// shifted. Each destination pixel samples the original with bilinear
/// filtering; tiles are computed on several threads.
fn transformed(layer: &Layer, original: &[Option<Arc<Tile>>], bounds: IRect, t: LayerTransform) -> Vec<Option<Arc<Tile>>> {
    let (sx, sy) = (t.scale.0.abs().max(1e-4), t.scale.1.abs().max(1e-4));
    let (sin, cos) = t.rotation.sin_cos();
    let centre = ((bounds.x0 + bounds.x1) as f32 * 0.5, (bounds.y0 + bounds.y1) as f32 * 0.5);
    let moved = (centre.0 + t.offset.0, centre.1 + t.offset.1);
    let half = (bounds.width() as f32 * 0.5, bounds.height() as f32 * 0.5);

    // Where the box ends up, to know which tiles can receive pixels.
    let (mut dx0, mut dy0, mut dx1, mut dy1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for (cx, cy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        let (lx, ly) = (cx * half.0 * sx, cy * half.1 * sy);
        let (x, y) = (moved.0 + lx * cos - ly * sin, moved.1 + lx * sin + ly * cos);
        dx0 = dx0.min(x);
        dx1 = dx1.max(x);
        dy0 = dy0.min(y);
        dy1 = dy1.max(y);
    }
    let dest = IRect::new(dx0.floor() as i32 - 1, dy0.floor() as i32 - 1, dx1.ceil() as i32 + 1, dy1.ceil() as i32 + 1)
        .intersect(&layer.bounds());
    let mut out: Vec<Option<Arc<Tile>>> = vec![None; original.len()];
    if dest.is_empty() {
        return out;
    }

    let (width, height, tiles_x) = (layer.width as i32, layer.height as i32, layer.tiles_x);
    let fetch = |x: i32, y: i32| -> Px {
        if x < 0 || y < 0 || x >= width || y >= height {
            return [0; 4];
        }
        let (x, y) = (x as usize, y as usize);
        match &original[(y / TILE) * tiles_x + x / TILE] {
            Some(tile) => tile.0[(y % TILE) * TILE + x % TILE],
            None => [0; 4],
        }
    };
    let render_tile = |tx: usize, ty: usize| -> Option<Tile> {
        let mut tile = Tile::empty();
        let mut any = false;
        let (ox, oy) = ((tx * TILE) as i32, (ty * TILE) as i32);
        for py in (dest.y0.max(oy) - oy)..(dest.y1.min(oy + TILE as i32) - oy) {
            for px in (dest.x0.max(ox) - ox)..(dest.x1.min(ox + TILE as i32) - ox) {
                // Destination pixel centre, back through the transform.
                let (rx, ry) = ((ox + px) as f32 + 0.5 - moved.0, (oy + py) as f32 + 0.5 - moved.1);
                let (lx, ly) = ((rx * cos + ry * sin) / sx, (-rx * sin + ry * cos) / sy);
                if lx.abs() > half.0 + 1.0 || ly.abs() > half.1 + 1.0 {
                    continue;
                }
                let (fx, fy) = (centre.0 + lx - 0.5, centre.1 + ly - 0.5);
                let (x0, y0) = (fx.floor(), fy.floor());
                let (wx, wy) = (fx - x0, fy - y0);
                let (x0, y0) = (x0 as i32, y0 as i32);
                let (a, b, c, d) = (fetch(x0, y0), fetch(x0 + 1, y0), fetch(x0, y0 + 1), fetch(x0 + 1, y0 + 1));
                if a[3] | b[3] | c[3] | d[3] == 0 {
                    continue;
                }
                let px_out: Px = std::array::from_fn(|i| {
                    let top = a[i] as f32 + (b[i] as f32 - a[i] as f32) * wx;
                    let bottom = c[i] as f32 + (d[i] as f32 - c[i] as f32) * wx;
                    (top + (bottom - top) * wy).round().clamp(0.0, ONE as f32) as u16
                });
                if px_out[3] != 0 {
                    tile.0[py as usize * TILE + px as usize] = px_out;
                    any = true;
                }
            }
        }
        any.then_some(tile)
    };

    let targets: Vec<(usize, usize)> = (dest.y0 as usize / TILE..=(dest.y1 as usize - 1) / TILE)
        .flat_map(|ty| (dest.x0 as usize / TILE..=(dest.x1 as usize - 1) / TILE).map(move |tx| (tx, ty)))
        .collect();
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
    let chunk = targets.len().div_ceil(workers).max(1);
    let rendered: Vec<Vec<(usize, Tile)>> = std::thread::scope(|scope| {
        let handles: Vec<_> = targets
            .chunks(chunk)
            .map(|part| {
                let render_tile = &render_tile;
                scope.spawn(move || {
                    part.iter()
                        .filter_map(|&(tx, ty)| render_tile(tx, ty).map(|tile| (ty * tiles_x + tx, tile)))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().expect("transform worker panicked")).collect()
    });
    for (idx, tile) in rendered.into_iter().flatten() {
        out[idx] = Some(Arc::new(tile));
    }
    out
}

// --- Flipping and clearing --------------------------------------------------

/// Reads a rectangle of a layer into a row-major buffer.
fn read_region(layer: &Layer, rect: IRect) -> Vec<Px> {
    let mut buffer = Vec::with_capacity(rect.width() * rect.height());
    for y in rect.y0..rect.y1 {
        for x in rect.x0..rect.x1 {
            buffer.push(layer.pixel(x, y));
        }
    }
    buffer
}

/// Writes a buffer back over a rectangle of a layer, without creating tiles
/// for areas that are and stay empty.
fn write_region(layer: &mut Layer, edit: &mut TileEdit, rect: IRect, buffer: &[Px]) {
    let w = rect.width();
    let t = TILE as i32;
    for ty in rect.y0 / t..=(rect.y1 - 1) / t {
        for tx in rect.x0 / t..=(rect.x1 - 1) / t {
            let part = rect.intersect(&IRect::new(tx * t, ty * t, (tx + 1) * t, (ty + 1) * t));
            let idx = layer.tile_index(tx as usize, ty as usize);
            let at = |x: i32, y: i32| buffer[(y - rect.y0) as usize * w + (x - rect.x0) as usize];
            let blank = (part.y0..part.y1).all(|y| (part.x0..part.x1).all(|x| at(x, y) == [0; 4]));
            if blank && layer.tiles[idx].is_none() {
                continue;
            }
            let tile = edit.tile_mut(layer, idx);
            for y in part.y0..part.y1 {
                for x in part.x0..part.x1 {
                    tile.0[(y - ty * t) as usize * TILE + (x - tx * t) as usize] = at(x, y);
                }
            }
        }
    }
}

/// Mirrors what a layer has in `rect`, or only its selected part, which then
/// lands over what the mirrored place keeps for being outside the selection.
fn mirror(layer: &mut Layer, rect: IRect, selection: Option<&Selection>, horizontal: bool) -> TileEdit {
    let (w, h) = (rect.width(), rect.height());
    let source = read_region(layer, rect);
    let mirror = |x: usize, y: usize| if horizontal { (w - 1 - x, y) } else { (x, h - 1 - y) };
    let mut out = vec![[0u16; 4]; source.len()];
    for y in 0..h {
        for x in 0..w {
            let (mx, my) = mirror(x, y);
            out[y * w + x] = match selection {
                None => source[my * w + mx],
                Some(sel) => {
                    // The selected part of the mirrored pixel, over what this
                    // pixel keeps for being outside the selection.
                    let share = |px: Px, m: u32| -> Px { std::array::from_fn(|c| ((px[c] as u32 * m + 127) / 255) as u16) };
                    let m_here = sel.coverage(rect.x0 + x as i32, rect.y0 + y as i32) as u32;
                    let m_there = sel.coverage(rect.x0 + mx as i32, rect.y0 + my as i32) as u32;
                    let here = source[y * w + x];
                    let taken = share(here, m_here);
                    let stays: Px = std::array::from_fn(|c| here[c] - taken[c]);
                    let arrives = share(source[my * w + mx], m_there);
                    let keep = ONE - arrives[3] as u32;
                    std::array::from_fn(|c| {
                        (arrives[c] as u32 + ((stays[c] as u32 * keep + ONE / 2) >> 15)).min(ONE) as u16
                    })
                }
            };
        }
    }
    let mut edit = TileEdit::default();
    write_region(layer, &mut edit, rect, &out);
    edit
}

impl Document {
    /// Mirrors the active layer about the centre of the canvas, or, with a
    /// selection, mirrors the selected part (and the selection) within the
    /// selection's bounding box.
    pub fn flip(&mut self, horizontal: bool) {
        let id = self.active().id;
        self.flip_of(&[id], horizontal);
    }

    /// Mirrors the layers with these ids as one (the layers of a group, say):
    /// about the centre of the canvas or, with a selection, their selected
    /// part within the selection's bounding box. One undoable step. Does
    /// nothing, and says so, if one of the layers cannot be mirrored; see
    /// [`Document::fixed_among`].
    pub fn flip_of(&mut self, layers: &[u64], horizontal: bool) -> bool {
        self.end_stroke();
        let places = self.places_of(layers);
        if places.is_empty() || self.fixed_among(layers).is_some() {
            return false;
        }
        let selection = self.selection.clone();
        let rect = selection.as_ref().map_or(self.bounds(), |s| s.bounds);
        if let [place] = places[..] {
            let edit = mirror(&mut self.layers[place], rect, selection.as_deref(), horizontal);
            self.commit_tiles(place, edit.into_saved());
        } else {
            self.checkpoint_layers();
            for place in places {
                let version = self.next_version();
                let layer = &mut self.layers[place];
                mirror(layer, rect, selection.as_deref(), horizontal);
                layer.version = version;
            }
        }
        if let Some(sel) = selection {
            self.selection = Some(Arc::new(sel.mirrored(horizontal)));
            self.selection_stamp += 1;
        }
        self.mark_dirty(rect);
        true
    }

    /// Erases the selected part of the active layer. Does nothing without a
    /// selection.
    pub fn clear_selection_contents(&mut self) {
        self.end_stroke();
        if self.active_is_text() {
            return;
        }
        let Some(selection) = self.selection.clone() else { return };
        let li = self.active_layer;
        let rect = selection.bounds;
        let layer = &mut self.layers[li];
        let mut buffer = read_region(layer, rect);
        let w = rect.width();
        for (i, px) in buffer.iter_mut().enumerate() {
            let keep = 255 - selection.coverage(rect.x0 + (i % w) as i32, rect.y0 + (i / w) as i32) as u32;
            *px = px.map(|c| ((c as u32 * keep + 127) / 255) as u16);
        }
        let mut edit = TileEdit::default();
        write_region(layer, &mut edit, rect, &buffer);
        self.commit_tiles(li, edit.into_saved());
        self.mark_dirty(rect);
    }
}

// --- Copying ----------------------------------------------------------------

impl Document {
    /// The selected part of the active layer (or all of it without a
    /// selection) as an image: where it sits on the canvas and its 8-bit,
    /// non-premultiplied RGBA pixels. `None` if there is nothing there.
    pub fn copy_pixels(&self) -> Option<(IRect, Vec<u8>)> {
        let layer = &self.layers[self.active_layer];
        let rect = match &self.selection {
            Some(selection) => selection.bounds,
            None => content_bounds(layer, &layer.tiles)?,
        };
        let mut out = Vec::with_capacity(rect.width() * rect.height() * 4);
        let mut any = false;
        for y in rect.y0..rect.y1 {
            for x in rect.x0..rect.x1 {
                let px = layer.pixel(x, y);
                let share = self.selection.as_ref().map_or(255, |s| s.coverage(x, y) as u32);
                let alpha = px[3] as u32 * share / 255;
                if alpha == 0 {
                    out.extend_from_slice(&[0, 0, 0, 0]);
                    continue;
                }
                any = true;
                for c in 0..3 {
                    // Undo the premultiplication by the pixel's own alpha.
                    out.push(((px[c] as u32 * 255 + px[3] as u32 / 2) / px[3] as u32).min(255) as u8);
                }
                out.push(((alpha * 255 + ONE / 2) >> 15) as u8);
            }
        }
        any.then_some((rect, out))
    }
}

// --- Brush preview ----------------------------------------------------------

/// A sample stroke drawn with `brush`, as opaque 8-bit RGBA: a wave whose
/// pressure rises and falls, the way a quick pen stroke does. Large brushes
/// are shown smaller so they fit.
pub fn brush_preview(brush: &BrushSettings, width: usize, height: usize, ink: [u8; 3], paper: [u8; 3]) -> Vec<u8> {
    let mut doc = Document::new(width, height);
    doc.paper = paper;
    let limit = height as f32 * 0.45;
    let sample = BrushSettings { size: brush.size.min(limit), smoothing: 0.0, ..brush.clone() };
    let (w, h) = (width as f32, height as f32);
    let margin = limit * 0.5 + 6.0;
    let point = |t: f32| {
        StrokePoint::new(
            margin + t * (w - 2.0 * margin),
            h * 0.5 + (t * std::f32::consts::TAU).sin() * (h * 0.5 - margin).max(0.0) * 0.8,
            (t * std::f32::consts::PI).sin().powf(0.6),
        )
    };
    if brush.mix > 0.0 {
        // A mixing brush shows what it does by crossing bands of colour.
        let band = BrushSettings { hardness: 1.0, spacing: 0.1, ..BrushSettings::round(w / 5.0) };
        for (i, color) in [[214, 72, 96], [240, 190, 70], [70, 150, 220]].into_iter().enumerate() {
            let x = w * (0.28 + 0.22 * i as f32);
            doc.begin_stroke(&band, color, false, StrokePoint::new(x, -w, 1.0));
            doc.stroke_to(StrokePoint::new(x, h + w, 1.0));
            doc.end_stroke();
        }
    }
    doc.begin_stroke(&sample, ink, false, point(0.0));
    for step in 1..=160 {
        doc.stroke_to(point(step as f32 / 160.0));
    }
    doc.end_stroke();
    doc.render_rgba8(doc.bounds())
}
