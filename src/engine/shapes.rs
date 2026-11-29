//! Lines, rectangles, ellipses, stars, hearts, arrows and crosses drawn onto
//! the active layer.

use super::document::Document;
use super::layer::{blend_over, BlendMode, IRect, ONE, TILE};
use super::tools::TileEdit;

/// A shape stretched between two corners of a drag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// From the first point to the second.
    Line,
    /// The box with the two points as opposite corners.
    Rectangle,
    /// The ellipse that fits that box.
    Ellipse,
    /// A five-pointed star, upright, fitted to that box.
    Star,
    /// A heart, upright, fitted to that box.
    Heart,
    /// An arrow from the first point to the second, as thick as a line.
    Arrow,
    /// An arrow with a head at each end.
    DoubleArrow,
    /// An X fitted to that box.
    Cross,
}

/// Fits a figure drawn in any units to the box with corners `a` and `b`,
/// keeping it upright whichever way the box was dragged.
fn fitted(points: Vec<(f32, f32)>, a: (f32, f32), b: (f32, f32)) -> Vec<(f32, f32)> {
    let (mut min, mut max) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
    for p in &points {
        min = (min.0.min(p.0), min.1.min(p.1));
        max = (max.0.max(p.0), max.1.max(p.1));
    }
    let (x0, y0) = (a.0.min(b.0), a.1.min(b.1));
    let scale = ((b.0 - a.0).abs() / (max.0 - min.0), (b.1 - a.1).abs() / (max.1 - min.1));
    points.into_iter().map(|p| (x0 + (p.0 - min.0) * scale.0, y0 + (p.1 - min.1) * scale.1)).collect()
}

/// How far (x, y) is from the edge of a closed polygon: negative inside.
fn polygon_distance(points: &[(f32, f32)], x: f32, y: f32) -> f32 {
    let mut nearest = f32::MAX;
    let mut inside = false;
    for (i, &a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let length = dx * dx + dy * dy;
        let t = if length > 0.0 { (((x - a.0) * dx + (y - a.1) * dy) / length).clamp(0.0, 1.0) } else { 0.0 };
        let (px, py) = (a.0 + dx * t - x, a.1 + dy * t - y);
        nearest = nearest.min(px * px + py * py);
        if (a.1 > y) != (b.1 > y) && x < a.0 + dx * (y - a.1) / dy {
            inside = !inside;
        }
    }
    if inside { -nearest.sqrt() } else { nearest.sqrt() }
}

impl Shape {
    pub const ALL: [Shape; 8] = [
        Shape::Line,
        Shape::Rectangle,
        Shape::Ellipse,
        Shape::Star,
        Shape::Heart,
        Shape::Arrow,
        Shape::DoubleArrow,
        Shape::Cross,
    ];

    /// Whether the shape can be drawn either filled or as an outline. Lines
    /// are always a stroke and arrows always solid.
    pub fn can_fill(self) -> bool {
        !matches!(self, Shape::Line | Shape::Arrow | Shape::DoubleArrow)
    }

    /// Whether the shape runs from one point to the other, in any direction,
    /// rather than filling the box between them.
    pub fn is_directed(self) -> bool {
        matches!(self, Shape::Line | Shape::Arrow | Shape::DoubleArrow)
    }

    /// The corners of the shapes made of straight edges, in order around the
    /// shape: stars, hearts, arrows and crosses. `width` is the thickness of
    /// an arrow's shaft. `None` for lines, rectangles and ellipses, and for an
    /// arrow with no length.
    pub fn outline(self, a: (f32, f32), b: (f32, f32), width: f32) -> Option<Vec<(f32, f32)>> {
        use std::f32::consts::{PI, TAU};
        match self {
            Shape::Line | Shape::Rectangle | Shape::Ellipse => None,
            Shape::Star => {
                // Points of a regular star: the inner corners sit where the
                // lines between the tips cross.
                let star = (0..10).map(|i| {
                    let angle = PI * (i as f32 / 5.0 - 0.5);
                    let radius = if i % 2 == 0 { 1.0 } else { 0.381_966 };
                    (radius * angle.cos(), radius * angle.sin())
                });
                Some(fitted(star.collect(), a, b))
            }
            Shape::Heart => {
                let heart = (0..96).map(|i| {
                    let t = i as f32 / 96.0 * TAU;
                    let up = 13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos();
                    (16.0 * t.sin().powi(3), -up)
                });
                Some(fitted(heart.collect(), a, b))
            }
            Shape::Cross => {
                // A plus sign with arms `arm` wide, turned an eighth of a turn.
                let arm = 0.28;
                let plus = [
                    (-arm, -1.0), (arm, -1.0), (arm, -arm), (1.0, -arm), (1.0, arm), (arm, arm),
                    (arm, 1.0), (-arm, 1.0), (-arm, arm), (-1.0, arm), (-1.0, -arm), (-arm, -arm),
                ];
                Some(fitted(plus.iter().map(|&(x, y)| (x - y, x + y)).collect(), a, b))
            }
            Shape::Arrow | Shape::DoubleArrow => {
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let length = (dx * dx + dy * dy).sqrt();
                if length < 0.01 {
                    return None;
                }
                let double = self == Shape::DoubleArrow;
                let width = width.max(1.0);
                let (ux, uy) = (dx / length, dy / length);
                // The head grows with the shaft, and never takes over a short arrow.
                let head = (width * 4.0 + 6.0).min(length * if double { 0.4 } else { 0.6 });
                let (shaft, barb) = (width * 0.5, (head * 0.5).max(width * 0.8));
                let at = |along: f32, across: f32| (a.0 + ux * along - uy * across, a.1 + uy * along + ux * across);
                let neck = length - head;
                let mut points = vec![at(neck, shaft), at(neck, barb), at(length, 0.0), at(neck, -barb), at(neck, -shaft)];
                if double {
                    points.extend([at(head, -shaft), at(head, -barb), at(0.0, 0.0), at(head, barb), at(head, shaft)]);
                } else {
                    points.extend([at(0.0, -shaft), at(0.0, shaft)]);
                }
                Some(points)
            }
        }
    }

    /// Triangles that together cover a closed polygon with no crossing
    /// edges, each as three places in `points`. Hollows and notches are
    /// respected, so it serves to show the stars and arrows filled.
    pub fn triangles(points: &[(f32, f32)]) -> Vec<[usize; 3]> {
        let turn = |a: (f32, f32), b: (f32, f32), c: (f32, f32)| (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
        let area: f32 = (0..points.len()).map(|i| {
            let (p, q) = (points[i], points[(i + 1) % points.len()]);
            p.0 * q.1 - q.0 * p.1
        }).sum();
        // Work the same way round whichever way the corners were listed.
        let mut left: Vec<usize> = if area >= 0.0 { (0..points.len()).collect() } else { (0..points.len()).rev().collect() };
        let mut triangles = Vec::new();
        while left.len() > 3 {
            let count = left.len();
            // Cut off a corner that bulges out and has no other corner inside it.
            let ear = (0..count).find(|&i| {
                let (p, q, r) = (left[(i + count - 1) % count], left[i], left[(i + 1) % count]);
                let (a, b, c) = (points[p], points[q], points[r]);
                turn(a, b, c) >= 0.0
                    && !left.iter().any(|&other| {
                        let o = points[other];
                        other != p && other != q && other != r && turn(a, b, o) > 0.0 && turn(b, c, o) > 0.0 && turn(c, a, o) > 0.0
                    })
            });
            let Some(i) = ear else { break };
            triangles.push([left[(i + count - 1) % count], left[i], left[(i + 1) % count]]);
            left.remove(i);
        }
        if left.len() == 3 {
            triangles.push([left[0], left[1], left[2]]);
        }
        triangles
    }

    /// How far (x, y) is from the shape's edge, in pixels: negative inside,
    /// positive outside. `width` is the thickness of a line or of an outline;
    /// a filled shape has none.
    fn distance(self, x: f32, y: f32, a: (f32, f32), b: (f32, f32), width: f32, filled: bool) -> f32 {
        let (cx, cy) = ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5);
        let (hx, hy) = ((b.0 - a.0).abs() * 0.5, (b.1 - a.1).abs() * 0.5);
        let half = width * 0.5;
        let edge = match self {
            Shape::Line => {
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let length = dx * dx + dy * dy;
                let t = if length > 0.0 { (((x - a.0) * dx + (y - a.1) * dy) / length).clamp(0.0, 1.0) } else { 0.0 };
                let (px, py) = (a.0 + dx * t - x, a.1 + dy * t - y);
                return (px * px + py * py).sqrt() - half;
            }
            Shape::Rectangle => {
                let (qx, qy) = ((x - cx).abs() - hx, (y - cy).abs() - hy);
                let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
                outside + qx.max(qy).min(0.0)
            }
            Shape::Ellipse => {
                if hx <= 0.0 || hy <= 0.0 {
                    return f32::MAX;
                }
                // First-order distance: exact on the edge, close near it.
                let (ux, uy) = ((x - cx) / hx, (y - cy) / hy);
                let k = (ux * ux + uy * uy).sqrt();
                let slope = (ux * ux / (hx * hx) + uy * uy / (hy * hy)).sqrt();
                if slope > 0.0 { k * (k - 1.0) / slope } else { -hx.min(hy) }
            }
            // The rest are measured from their outline instead.
            Shape::Star | Shape::Heart | Shape::Arrow | Shape::DoubleArrow | Shape::Cross => return f32::MAX,
        };
        if filled { edge } else { edge.abs() - half }
    }
}

impl Document {
    /// Draws a shape on the active layer as one undoable step, with smooth
    /// edges. It keeps to the selection and to a locked layer's transparency.
    /// `width` is the thickness of a line, an outline or an arrow's shaft;
    /// `filled` fills the shape instead of outlining it, where the shape
    /// gives the choice. Returns whether anything was drawn.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_shape(
        &mut self,
        shape: Shape,
        from: (f32, f32),
        to: (f32, f32),
        color: [u8; 3],
        width: f32,
        filled: bool,
        opacity: f32,
    ) -> bool {
        self.end_stroke();
        if self.active_is_text() {
            return false;
        }
        let li = self.active_layer;
        let filled = if shape.can_fill() { filled } else { shape != Shape::Line };
        let width = width.max(1.0);
        let outline = shape.outline(from, to, width);
        if outline.is_none() && !matches!(shape, Shape::Line | Shape::Rectangle | Shape::Ellipse) {
            return false; // an arrow with no length
        }
        // The box the shape fits in: an arrow's head sticks out of its two ends.
        let (mut low, mut high) = ((from.0.min(to.0), from.1.min(to.1)), (from.0.max(to.0), from.1.max(to.1)));
        for p in outline.iter().flatten() {
            low = (low.0.min(p.0), low.1.min(p.1));
            high = (high.0.max(p.0), high.1.max(p.1));
        }
        let reach = if filled { 1.0 } else { width * 0.5 + 1.0 };
        let rect = IRect::new(
            (low.0 - reach).floor() as i32,
            (low.1 - reach).floor() as i32,
            (high.0 + reach).ceil() as i32 + 1,
            (high.1 + reach).ceil() as i32 + 1,
        )
        .intersect(&self.bounds());
        let distance = |x: f32, y: f32| match &outline {
            Some(points) => {
                let edge = polygon_distance(points, x, y);
                if filled { edge } else { edge.abs() - width * 0.5 }
            }
            None => shape.distance(x, y, from, to, width, filled),
        };
        // Further than this from the edge, a whole tile is inside or outside.
        let clear = TILE as f32 * 0.75;
        if rect.is_empty() {
            return false;
        }
        let opacity = (opacity.clamp(0.0, 1.0) * ONE as f32).round();
        let paint = color.map(|v| ((v as u32 * ONE + 127) / 255) as u16);
        let selection = self.selection.clone();
        let layer = &mut self.layers[li];
        let lock = layer.props.alpha_lock;
        let mut edit = TileEdit::default();
        for ty in rect.y0 as usize / TILE..=(rect.y1 as usize - 1) / TILE {
            for tx in rect.x0 as usize / TILE..=(rect.x1 as usize - 1) / TILE {
                let idx = layer.tile_index(tx, ty);
                if lock && layer.tiles[idx].is_none() {
                    continue; // nothing to recolour
                }
                let (ox, oy) = ((tx * TILE) as i32, (ty * TILE) as i32);
                // Shapes with many edges are measured once for the tiles
                // that lie well clear of the edge.
                let middle = match &outline {
                    Some(_) => distance(ox as f32 + TILE as f32 * 0.5, oy as f32 + TILE as f32 * 0.5),
                    None => 0.0,
                };
                if middle > clear {
                    continue;
                }
                // How much each pixel of the tile takes; most tiles of a big
                // outline take nothing and are left as they were.
                let mut amounts = [0u32; TILE * TILE];
                let mut any = false;
                for y in rect.y0.max(oy)..rect.y1.min(oy + TILE as i32) {
                    for x in rect.x0.max(ox)..rect.x1.min(ox + TILE as i32) {
                        let distance = if middle < -clear { -1.0 } else { distance(x as f32 + 0.5, y as f32 + 0.5) };
                        let mut amount = (0.5 - distance).clamp(0.0, 1.0) * opacity;
                        if let Some(selection) = &selection {
                            amount *= selection.coverage(x, y) as f32 / 255.0;
                        }
                        amounts[(y - oy) as usize * TILE + (x - ox) as usize] = amount as u32;
                        any |= amount as u32 != 0;
                    }
                }
                if !any {
                    continue;
                }
                let tile = edit.tile_mut(layer, idx);
                for (d, amount) in tile.0.iter_mut().zip(amounts) {
                    let own = d[3];
                    if amount == 0 || (lock && own == 0) {
                        continue;
                    }
                    let mut px = d.map(u32::from);
                    blend_over(&mut px, [paint[0], paint[1], paint[2], ONE as u16], amount, BlendMode::Normal);
                    if lock {
                        // Colour changes; the transparency stays as it was.
                        for c in 0..3 {
                            px[c] = (px[c] * own as u32 / px[3].max(1)).min(own as u32);
                        }
                        px[3] = own as u32;
                    }
                    *d = px.map(|c| c as u16);
                }
            }
        }
        let saved = edit.into_saved();
        let changed = !saved.is_empty();
        self.commit_tiles(li, saved);
        self.mark_dirty(rect);
        changed
    }
}
