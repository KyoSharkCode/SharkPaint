use sharkpaint::engine::{
    builtin_papers, builtin_tips, font_names, read_abr, read_psd, render_text, BlendMode, FillSource, BrushPreset, BrushSettings, BrushTip, Document, IRect,
    LayerTransform, Reference, SelectMode, Shape, StrokePoint, Symmetry, TextFont, TextSpec,
};

fn hard_brush(size: f32) -> BrushSettings {
    BrushSettings { hardness: 1.0, spacing: 0.1, smoothing: 0.0, ..BrushSettings::round(size) }
}

fn pixel(doc: &Document, x: i32, y: i32) -> [u8; 4] {
    let px = doc.render_rgba8(IRect::new(x, y, x + 1, y + 1));
    [px[0], px[1], px[2], px[3]]
}

fn line(doc: &mut Document, brush: &BrushSettings, color: [u8; 3], erase: bool, a: (f32, f32), b: (f32, f32)) {
    doc.begin_stroke(brush, color, erase, StrokePoint::new(a.0, a.1, 1.0));
    doc.stroke_to(StrokePoint::new(b.0, b.1, 1.0));
    doc.end_stroke();
}

#[test]
fn stroke_paints_and_leaves_the_rest_untouched() {
    let mut doc = Document::new(200, 200);
    line(&mut doc, &hard_brush(20.0), [255, 0, 0], false, (20.0, 100.0), (180.0, 100.0));
    assert_eq!(pixel(&doc, 100, 100), [255, 0, 0, 255]);
    assert_eq!(pixel(&doc, 100, 20), [255, 255, 255, 255]);
    // Continuous coverage along the whole line, no gaps between dabs.
    for x in 20..180 {
        assert_eq!(pixel(&doc, x, 100), [255, 0, 0, 255], "gap at x={x}");
    }
}

#[test]
fn undo_and_redo_restore_exact_pixels() {
    let mut doc = Document::new(200, 200);
    let blank = doc.render_rgba8(doc.bounds());
    line(&mut doc, &hard_brush(20.0), [0, 0, 255], false, (20.0, 50.0), (180.0, 50.0));
    let one = doc.render_rgba8(doc.bounds());
    line(&mut doc, &hard_brush(20.0), [0, 255, 0], false, (100.0, 10.0), (100.0, 190.0));
    let two = doc.render_rgba8(doc.bounds());
    assert_ne!(one, two);

    assert!(doc.undo());
    assert_eq!(doc.render_rgba8(doc.bounds()), one);
    assert!(doc.undo());
    assert_eq!(doc.render_rgba8(doc.bounds()), blank);
    assert!(!doc.undo());
    assert!(doc.redo());
    assert!(doc.redo());
    assert_eq!(doc.render_rgba8(doc.bounds()), two);
    assert!(!doc.redo());
}

#[test]
fn new_stroke_discards_redo_history() {
    let mut doc = Document::new(100, 100);
    line(&mut doc, &hard_brush(10.0), [0, 0, 0], false, (10.0, 10.0), (90.0, 10.0));
    doc.undo();
    line(&mut doc, &hard_brush(10.0), [0, 0, 0], false, (10.0, 50.0), (90.0, 50.0));
    assert!(!doc.can_redo());
}

#[test]
fn stroke_opacity_caps_self_overlap() {
    let mut doc = Document::new(200, 200);
    let mut brush = hard_brush(30.0);
    brush.opacity = 0.5;
    doc.begin_stroke(&brush, [0, 0, 0], false, StrokePoint::new(20.0, 100.0, 1.0));
    // Scrub back and forth over the same pixels within one stroke.
    for _ in 0..5 {
        doc.stroke_to(StrokePoint::new(180.0, 100.0, 1.0));
        doc.stroke_to(StrokePoint::new(20.0, 100.0, 1.0));
    }
    doc.end_stroke();
    let v = pixel(&doc, 100, 100)[0];
    assert!((126..=129).contains(&v), "expected ~50% grey, got {v}");

    // A second stroke does darken it further.
    line(&mut doc, &brush, [0, 0, 0], false, (20.0, 100.0), (180.0, 100.0));
    let v2 = pixel(&doc, 100, 100)[0];
    assert!((62..=66).contains(&v2), "expected ~25% grey, got {v2}");
}

#[test]
fn eraser_removes_paint_and_is_undoable() {
    let mut doc = Document::new(200, 200);
    line(&mut doc, &hard_brush(40.0), [10, 20, 30], false, (20.0, 100.0), (180.0, 100.0));
    line(&mut doc, &hard_brush(20.0), [0, 0, 0], true, (100.0, 60.0), (100.0, 140.0));
    assert_eq!(pixel(&doc, 100, 100), [255, 255, 255, 255]);
    assert_eq!(pixel(&doc, 40, 100), [10, 20, 30, 255]);
    doc.undo();
    assert_eq!(pixel(&doc, 100, 100), [10, 20, 30, 255]);
}

#[test]
fn pressure_changes_stroke_width() {
    let mut doc = Document::new(300, 200);
    let mut brush = hard_brush(40.0);
    brush.pressure_size = true;
    brush.min_size = 0.0;
    doc.begin_stroke(&brush, [0, 0, 0], false, StrokePoint::new(20.0, 100.0, 0.1));
    doc.stroke_to(StrokePoint::new(280.0, 100.0, 1.0));
    doc.end_stroke();
    let width_at = |x: i32| (0..200).filter(|&y| pixel(&doc, x, y)[0] < 128).count();
    let (thin, thick) = (width_at(40), width_at(270));
    assert!(thin < 12, "thin end too wide: {thin}");
    assert!(thick > 30, "thick end too narrow: {thick}");
}

#[test]
fn strokes_outside_the_canvas_are_safe() {
    let mut doc = Document::new(100, 100);
    let mut brush = BrushPreset::Aerografo.settings();
    brush.smoothing = 0.0; // keep the path exactly on the input points
    doc.begin_stroke(&brush, [0, 0, 0], false, StrokePoint::new(-500.0, -500.0, 1.0));
    doc.stroke_to(StrokePoint::new(50.0, 50.0, 1.0));
    doc.stroke_to(StrokePoint::new(900.0, 400.0, 1.0));
    doc.end_stroke();
    assert!(pixel(&doc, 50, 50)[0] < 255);
    // A stroke entirely off-canvas adds no undo step.
    let mut doc = Document::new(100, 100);
    line(&mut doc, &hard_brush(10.0), [0, 0, 0], false, (-300.0, -300.0), (-200.0, -200.0));
    assert!(!doc.can_undo());
}

#[test]
fn dirty_region_tracks_changes() {
    let mut doc = Document::new(500, 500);
    assert_eq!(doc.take_dirty(), Some(doc.bounds())); // new document needs a full draw
    assert_eq!(doc.take_dirty(), None);
    line(&mut doc, &hard_brush(10.0), [0, 0, 0], false, (100.0, 100.0), (150.0, 100.0));
    let d = doc.take_dirty().unwrap();
    assert!(d.x0 <= 95 && d.x1 >= 155 && d.y0 <= 95 && d.y1 >= 105);
    assert!(d.width() < 100 && d.height() < 40, "dirty rect too large: {d:?}");
}

#[test]
fn clear_layer_is_undoable() {
    let mut doc = Document::new(100, 100);
    line(&mut doc, &hard_brush(10.0), [0, 0, 0], false, (10.0, 50.0), (90.0, 50.0));
    doc.clear_active_layer();
    assert_eq!(pixel(&doc, 50, 50), [255, 255, 255, 255]);
    doc.undo();
    assert_eq!(pixel(&doc, 50, 50), [0, 0, 0, 255]);
}

#[test]
fn project_round_trips_through_the_file_format() {
    let mut doc = Document::new(300, 200);
    doc.paper = [250, 240, 230];
    line(&mut doc, &BrushPreset::Aerografo.settings(), [200, 30, 90], false, (20.0, 40.0), (280.0, 160.0));
    line(&mut doc, &hard_brush(12.0), [10, 80, 160], false, (20.0, 160.0), (280.0, 40.0));
    let mut bytes = Vec::new();
    doc.write_to(&mut bytes).unwrap();
    let loaded = Document::read_from(&mut bytes.as_slice()).unwrap();
    assert_eq!((loaded.width, loaded.height, loaded.paper), (300, 200, [250, 240, 230]));
    assert_eq!(loaded.render_rgba8(loaded.bounds()), doc.render_rgba8(doc.bounds()));
    // Full 15-bit precision survives, not just the 8-bit preview.
    for (x, y) in [(150, 100), (60, 60), (240, 140)] {
        assert_eq!(loaded.layers()[0].pixel(x, y), doc.layers()[0].pixel(x, y));
    }
    // A loaded project starts with a clean history.
    assert!(!loaded.can_undo());
}

#[test]
fn damaged_project_files_are_rejected() {
    let mut doc = Document::new(100, 100);
    line(&mut doc, &hard_brush(10.0), [0, 0, 0], false, (10.0, 50.0), (90.0, 50.0));
    let mut bytes = Vec::new();
    doc.write_to(&mut bytes).unwrap();

    assert!(Document::read_from(&mut &b"esto no es un proyecto"[..]).is_err());
    assert!(Document::read_from(&mut &bytes[..bytes.len() / 2]).is_err());
    let mut wrong_version = bytes.clone();
    wrong_version[8] = 99;
    assert!(Document::read_from(&mut wrong_version.as_slice()).is_err());
    let mut huge = bytes.clone();
    huge[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(Document::read_from(&mut huge.as_slice()).is_err());
}

#[test]
fn revision_tracks_pixel_changes() {
    let mut doc = Document::new(100, 100);
    let r0 = doc.revision();
    line(&mut doc, &hard_brush(10.0), [0, 0, 0], false, (10.0, 50.0), (90.0, 50.0));
    let r1 = doc.revision();
    assert_ne!(r0, r1);
    doc.undo();
    assert_ne!(doc.revision(), r1);
}

#[test]
fn layers_stack_in_order_and_can_be_hidden() {
    let mut doc = Document::new(100, 100);
    line(&mut doc, &hard_brush(40.0), [255, 0, 0], false, (10.0, 50.0), (90.0, 50.0));
    doc.add_layer();
    assert_eq!((doc.layers().len(), doc.active_layer()), (2, 1));
    line(&mut doc, &hard_brush(20.0), [0, 0, 255], false, (50.0, 10.0), (50.0, 90.0));
    assert_eq!(pixel(&doc, 50, 50), [0, 0, 255, 255]); // top layer covers
    assert_eq!(pixel(&doc, 20, 50), [255, 0, 0, 255]);

    let mut props = doc.active().props.clone();
    props.visible = false;
    doc.set_layer_props(1, props, false);
    assert_eq!(pixel(&doc, 50, 50), [255, 0, 0, 255]);
    doc.undo();
    assert_eq!(pixel(&doc, 50, 50), [0, 0, 255, 255]);

    // Moving the blue layer under the red one hides it where they overlap.
    assert!(doc.move_layer(false));
    assert_eq!(pixel(&doc, 50, 50), [255, 0, 0, 255]);
    assert_eq!(pixel(&doc, 50, 15), [0, 0, 255, 255]);
    assert!(!doc.move_layer(false));
}

#[test]
fn layer_opacity_and_blend_modes() {
    let mut doc = Document::new(100, 100);
    line(&mut doc, &hard_brush(60.0), [200, 100, 50], false, (10.0, 50.0), (90.0, 50.0));
    doc.add_layer();
    line(&mut doc, &hard_brush(60.0), [100, 200, 250], false, (10.0, 50.0), (90.0, 50.0));

    let set = |doc: &mut Document, opacity: f32, blend: BlendMode| {
        let mut props = doc.active().props.clone();
        props.opacity = opacity;
        props.blend = blend;
        doc.set_layer_props(1, props, false);
    };
    let near = |got: [u8; 4], want: [u8; 3]| {
        (0..3).all(|i| (got[i] as i32 - want[i] as i32).abs() <= 1)
    };
    set(&mut doc, 0.5, BlendMode::Normal);
    assert!(near(pixel(&doc, 50, 50), [150, 150, 150]), "{:?}", pixel(&doc, 50, 50));
    set(&mut doc, 1.0, BlendMode::Multiply);
    assert!(near(pixel(&doc, 50, 50), [78, 78, 49]), "{:?}", pixel(&doc, 50, 50));
    set(&mut doc, 1.0, BlendMode::Screen);
    assert!(near(pixel(&doc, 50, 50), [222, 222, 251]), "{:?}", pixel(&doc, 50, 50));
    set(&mut doc, 1.0, BlendMode::Darken);
    assert!(near(pixel(&doc, 50, 50), [100, 100, 50]));
    set(&mut doc, 1.0, BlendMode::Lighten);
    assert!(near(pixel(&doc, 50, 50), [200, 200, 250]));
    set(&mut doc, 1.0, BlendMode::Add);
    assert!(near(pixel(&doc, 50, 50), [255, 255, 255]));
    // Multiply against bare paper (white) leaves the layer's own colour.
    set(&mut doc, 1.0, BlendMode::Multiply);
    doc.set_active_layer(0);
    doc.clear_active_layer();
    assert!(near(pixel(&doc, 50, 50), [100, 200, 250]));
}

#[test]
fn merge_down_matches_the_stacked_result_and_undoes() {
    let mut doc = Document::new(120, 120);
    line(&mut doc, &hard_brush(50.0), [220, 60, 60], false, (10.0, 60.0), (110.0, 60.0));
    doc.add_layer();
    line(&mut doc, &BrushPreset::Aerografo.settings(), [40, 90, 200], false, (60.0, 10.0), (60.0, 110.0));
    let mut props = doc.active().props.clone();
    props.opacity = 0.7;
    props.blend = BlendMode::Multiply;
    doc.set_layer_props(1, props, false);
    let stacked = doc.render_rgba8(doc.bounds());

    assert!(doc.merge_down());
    assert_eq!((doc.layers().len(), doc.active_layer()), (1, 0));
    let merged = doc.render_rgba8(doc.bounds());
    let worst = stacked.iter().zip(&merged).map(|(a, b)| (*a as i32 - *b as i32).abs()).max().unwrap();
    assert!(worst <= 1, "merge changed the picture by {worst} levels");
    assert!(!doc.merge_down()); // nothing beneath the bottom layer

    doc.undo();
    assert_eq!(doc.layers().len(), 2);
    assert_eq!(doc.render_rgba8(doc.bounds()), stacked);
}

#[test]
fn layer_structure_changes_are_undoable() {
    let mut doc = Document::new(80, 80);
    line(&mut doc, &hard_brush(20.0), [0, 0, 0], false, (10.0, 40.0), (70.0, 40.0));
    let original = doc.render_rgba8(doc.bounds());
    assert!(!doc.delete_layer()); // the only layer stays

    doc.duplicate_layer();
    assert_eq!(doc.layers()[1].props.name, "Capa 1 copia");
    doc.add_layer();
    assert_eq!(doc.layers()[2].props.name, "Capa 2");
    doc.set_active_layer(0);
    assert!(doc.delete_layer());
    assert_eq!(doc.layers().len(), 2);
    assert_eq!(doc.render_rgba8(doc.bounds()), original); // the copy still shows it

    for _ in 0..3 {
        assert!(doc.undo());
    }
    assert_eq!(doc.layers().len(), 1);
    assert_eq!(doc.layers()[0].props.name, "Capa 1");
    for _ in 0..3 {
        assert!(doc.redo());
    }
    assert_eq!(doc.layers().len(), 2);
}

#[test]
fn slider_drags_coalesce_into_one_undo_step() {
    let mut doc = Document::new(50, 50);
    for (i, opacity) in [0.9, 0.7, 0.5, 0.3].into_iter().enumerate() {
        let mut props = doc.active().props.clone();
        props.opacity = opacity;
        doc.set_layer_props(0, props, i > 0);
    }
    assert_eq!(doc.active().props.opacity, 0.3);
    doc.undo();
    assert_eq!(doc.active().props.opacity, 1.0);
    assert!(!doc.can_undo());
}

#[test]
fn alpha_lock_paints_only_existing_pixels() {
    let mut doc = Document::new(100, 100);
    line(&mut doc, &hard_brush(20.0), [255, 0, 0], false, (10.0, 50.0), (90.0, 50.0));
    let mut props = doc.active().props.clone();
    props.alpha_lock = true;
    doc.set_layer_props(0, props, false);
    line(&mut doc, &hard_brush(60.0), [0, 0, 255], false, (50.0, 5.0), (50.0, 95.0));
    assert_eq!(pixel(&doc, 50, 50), [0, 0, 255, 255]); // recoloured inside the old stroke
    assert_eq!(pixel(&doc, 50, 20), [255, 255, 255, 255]); // nothing outside it
    assert_eq!(doc.layers()[0].pixel(50, 20), [0; 4]);
    // The eraser cannot change locked transparency.
    line(&mut doc, &hard_brush(60.0), [0, 0, 0], true, (50.0, 5.0), (50.0, 95.0));
    assert_eq!(pixel(&doc, 50, 50), [0, 0, 255, 255]);
}

#[test]
fn cancelled_stroke_leaves_no_trace() {
    let mut doc = Document::new(100, 100);
    line(&mut doc, &hard_brush(10.0), [0, 0, 0], false, (10.0, 20.0), (90.0, 20.0));
    let before = doc.render_rgba8(doc.bounds());
    let revision = doc.revision();
    doc.begin_stroke(&hard_brush(30.0), [255, 0, 0], false, StrokePoint::new(10.0, 60.0, 1.0));
    doc.stroke_to(StrokePoint::new(90.0, 20.0, 1.0));
    doc.cancel_stroke();
    assert_eq!(doc.render_rgba8(doc.bounds()), before);
    assert_eq!(doc.revision(), revision);
    doc.undo(); // undoes the first stroke, not a phantom step
    assert_eq!(pixel(&doc, 50, 20), [255, 255, 255, 255]);
}

#[test]
fn layers_survive_the_file_format() {
    let mut doc = Document::new(90, 70);
    line(&mut doc, &hard_brush(30.0), [200, 40, 40], false, (5.0, 35.0), (85.0, 35.0));
    doc.add_layer();
    line(&mut doc, &hard_brush(30.0), [40, 40, 200], false, (45.0, 5.0), (45.0, 65.0));
    let mut props = doc.active().props.clone();
    props.name = "Sombras ✦".into();
    props.opacity = 0.6;
    props.blend = BlendMode::Multiply;
    props.alpha_lock = true;
    doc.set_layer_props(1, props.clone(), false);
    let mut hidden = doc.layers()[0].props.clone();
    hidden.visible = false;
    doc.set_layer_props(0, hidden, false);

    let mut bytes = Vec::new();
    doc.write_to(&mut bytes).unwrap();
    let loaded = Document::read_from(&mut bytes.as_slice()).unwrap();
    assert_eq!(loaded.layers().len(), 2);
    assert_eq!(loaded.active_layer(), 1);
    assert!(!loaded.layers()[0].props.visible);
    let got = &loaded.layers()[1].props;
    assert_eq!((got.name.as_str(), got.blend, got.alpha_lock), ("Sombras ✦", BlendMode::Multiply, true));
    assert!((got.opacity - 0.6).abs() < 1e-4);
    assert_eq!(loaded.render_rgba8(loaded.bounds()), doc.render_rgba8(doc.bounds()));
}

#[test]
fn thumbnails_keep_proportions_and_thin_lines() {
    let mut doc = Document::new(3000, 2000);
    line(&mut doc, &hard_brush(3.0), [0, 0, 0], false, (100.0, 1000.0), (2900.0, 1000.0));
    let (w, h, px) = doc.layers()[0].thumbnail(56, 36, [255, 255, 255]);
    assert_eq!((w, h), (54, 36));
    assert_eq!(px.len(), w * h * 4);
    // The 3 px line is far thinner than one thumbnail pixel, yet still shows.
    let middle_row = &px[18 * w * 4..19 * w * 4];
    assert!(middle_row.chunks(4).filter(|p| p[0] < 215).count() > 40);
    assert_eq!(&px[..4], &[255, 255, 255, 255]);
    // A tall canvas is limited by height instead.
    let (w, h, _) = Document::new(500, 2000).layers()[0].thumbnail(56, 36, [0, 0, 0]);
    assert_eq!((w, h), (9, 36));
}

#[test]
fn layer_versions_track_pixel_changes_and_ids_stay_unique() {
    let mut doc = Document::new(100, 100);
    let v0 = doc.active().version;
    line(&mut doc, &hard_brush(10.0), [0, 0, 0], false, (10.0, 50.0), (90.0, 50.0));
    let v1 = doc.active().version;
    assert_ne!(v0, v1);
    doc.undo();
    assert_ne!(doc.active().version, v1);
    doc.add_layer();
    doc.duplicate_layer();
    let mut ids: Vec<u64> = doc.layers().iter().map(|l| l.id).collect();
    ids.dedup();
    assert_eq!(ids.len(), 3);
    // Changing only properties leaves the pixels' version alone.
    let v = doc.active().version;
    let mut props = doc.active().props.clone();
    props.opacity = 0.5;
    doc.set_layer_props(doc.active_layer(), props, false);
    assert_eq!(doc.active().version, v);
}

#[test]
fn flood_fill_stays_inside_closed_shapes() {
    let mut doc = Document::new(200, 200);
    // A closed square outline.
    let brush = hard_brush(6.0);
    for (a, b) in [((50.0, 50.0), (150.0, 50.0)), ((150.0, 50.0), (150.0, 150.0)),
                   ((150.0, 150.0), (50.0, 150.0)), ((50.0, 150.0), (50.0, 50.0))] {
        line(&mut doc, &brush, [0, 0, 0], false, a, b);
    }
    assert!(doc.flood_fill(100, 100, [255, 0, 0], 0.1, false));
    assert_eq!(pixel(&doc, 100, 100), [255, 0, 0, 255]);
    assert_eq!(pixel(&doc, 60, 140), [255, 0, 0, 255]);
    assert_eq!(pixel(&doc, 20, 20), [255, 255, 255, 255]); // outside untouched
    assert_eq!(pixel(&doc, 50, 100), [0, 0, 0, 255]); // the outline survives
    // No light fringe between fill and outline: scanning across the edge never
    // gets brighter than the fill or the line.
    for x in 50..100 {
        let p = pixel(&doc, x, 100);
        assert!(p[1] < 30 && p[2] < 30, "fringe at x={x}: {p:?}");
    }
    doc.undo();
    assert_eq!(pixel(&doc, 100, 100), [255, 255, 255, 255]);

    // Outside the canvas or on a hidden layer nothing happens.
    assert!(!doc.flood_fill(-5, 10, [0, 0, 255], 0.1, false));
}

#[test]
fn flood_fill_can_follow_lines_on_another_layer() {
    let mut doc = Document::new(200, 200);
    let brush = hard_brush(6.0);
    for (a, b) in [((50.0, 50.0), (150.0, 50.0)), ((150.0, 50.0), (150.0, 150.0)),
                   ((150.0, 150.0), (50.0, 150.0)), ((50.0, 150.0), (50.0, 50.0))] {
        line(&mut doc, &brush, [0, 0, 0], false, a, b);
    }
    doc.add_layer();
    doc.move_layer(false); // colour layer underneath the line art
    // Judged on its own, the empty colour layer fills completely.
    assert!(doc.flood_fill(100, 100, [0, 200, 0], 0.1, false));
    assert_eq!(doc.layers()[0].pixel(20, 20)[3], 32768);
    doc.undo();
    // Looking at all layers, the fill stops at the lines.
    assert!(doc.flood_fill(100, 100, [0, 200, 0], 0.1, true));
    assert_eq!(pixel(&doc, 100, 100), [0, 200, 0, 255]);
    assert_eq!(doc.layers()[0].pixel(20, 20), [0; 4]);
    assert_eq!(doc.layers().len(), 2);
}

#[test]
fn moving_a_layer_shifts_its_pixels_and_undoes() {
    let mut doc = Document::new(300, 300);
    line(&mut doc, &hard_brush(20.0), [255, 0, 0], false, (50.0, 50.0), (60.0, 50.0));
    let before = doc.render_rgba8(doc.bounds());
    for (dx, dy) in [(37, 81), (64, 128), (-13, 0)] {
        doc.begin_layer_move();
        doc.move_layer_to(5, 5); // intermediate drag positions do not accumulate
        doc.move_layer_to(dx, dy);
        doc.end_stroke();
        assert_eq!(pixel(&doc, 55 + dx, 50 + dy), [255, 0, 0, 255], "offset {dx},{dy}");
        assert_eq!(pixel(&doc, 55, 50), if (dx, dy) == (-13, 0) { [255, 0, 0, 255] } else { [255, 255, 255, 255] });
        assert!(doc.undo());
        assert_eq!(doc.render_rgba8(doc.bounds()), before);
    }
    // Dragging off the canvas and back loses nothing until the move ends.
    doc.begin_layer_move();
    doc.move_layer_to(-500, 0);
    assert_eq!(doc.layers()[0].tiles.iter().flatten().count(), 0);
    doc.move_layer_to(0, 0);
    doc.end_stroke();
    assert_eq!(doc.render_rgba8(doc.bounds()), before);
    // A move that ends where it began is not a step: undo reaches the stroke itself.
    doc.undo();
    assert_eq!(pixel(&doc, 55, 50), [255, 255, 255, 255]);
    assert!(!doc.can_undo());
}

#[test]
fn smudge_drags_paint_and_is_one_undo_step() {
    let mut doc = Document::new(300, 200);
    line(&mut doc, &hard_brush(40.0), [0, 0, 255], false, (60.0, 100.0), (80.0, 100.0));
    assert_eq!(pixel(&doc, 130, 100), [255, 255, 255, 255]);
    let before = doc.render_rgba8(doc.bounds());
    let mut finger = hard_brush(40.0);
    finger.hardness = 0.5;
    finger.flow = 0.9;
    doc.begin_smudge(&finger, StrokePoint::new(70.0, 100.0, 1.0));
    doc.stroke_to(StrokePoint::new(160.0, 100.0, 1.0));
    doc.end_stroke();
    let dragged = pixel(&doc, 130, 100);
    assert!(dragged[2] > dragged[0] + 40, "no blue pulled to the right: {dragged:?}");
    assert_eq!(pixel(&doc, 150, 30), [255, 255, 255, 255]); // far from the path
    assert!(doc.undo());
    assert_eq!(doc.render_rgba8(doc.bounds()), before);
    assert!(!doc.can_undo() || { doc.undo(); !doc.can_undo() });
}

#[test]
fn inserted_images_become_an_undoable_layer() {
    let mut doc = Document::new(100, 80);
    line(&mut doc, &hard_brush(10.0), [0, 0, 0], false, (10.0, 40.0), (90.0, 40.0));
    let before = doc.render_rgba8(doc.bounds());
    // A 4 × 2 image: opaque red, half-transparent green, opaque blue, fully transparent.
    let mut image = Vec::new();
    for _ in 0..2 {
        image.extend_from_slice(&[255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 255, 9, 9, 9, 0]);
    }
    doc.add_image_layer("foto.png", 4, 2, &image, 20, 10);
    assert_eq!((doc.layers().len(), doc.active_layer()), (2, 1));
    assert_eq!(doc.active().props.name, "foto.png");
    assert_eq!(pixel(&doc, 20, 10), [255, 0, 0, 255]);
    let green = pixel(&doc, 21, 11);
    assert!((126..=129).contains(&green[0]) && green[1] == 255, "{green:?}"); // 50 % over white
    assert_eq!(pixel(&doc, 22, 10), [0, 0, 255, 255]);
    assert_eq!(pixel(&doc, 23, 10), [255, 255, 255, 255]);
    assert_eq!(pixel(&doc, 50, 40), [0, 0, 0, 255]); // the drawing underneath is intact
    doc.undo();
    assert_eq!(doc.layers().len(), 1);
    assert_eq!(doc.render_rgba8(doc.bounds()), before);

    // An image hanging off the canvas is clipped rather than rejected.
    doc.add_image_layer("borde", 4, 2, &image, 98, -1);
    assert_eq!(pixel(&doc, 98, 0), [255, 0, 0, 255]);
}

/// A 40 × 20 opaque red block with its top-left corner at (30, 40).
fn doc_with_block() -> Document {
    let mut doc = Document::new(200, 200);
    let block: Vec<u8> = std::iter::repeat([255u8, 0, 0, 255]).take(40 * 20).flatten().collect();
    doc.add_image_layer("bloque", 40, 20, &block, 30, 40);
    doc
}

fn red(doc: &Document, x: i32, y: i32) -> bool {
    pixel(doc, x, y) == [255, 0, 0, 255]
}

#[test]
fn transform_scales_rotates_and_moves_a_layer() {
    let mut doc = doc_with_block();
    assert_eq!(doc.begin_transform(), Some(IRect::new(30, 40, 70, 60)));

    // Identity leaves every pixel exactly as it was.
    let before = doc.render_rgba8(doc.bounds());
    doc.set_transform(LayerTransform { scale: (1.0, 1.0), rotation: 0.0, offset: (0.0, 0.0) });
    assert_eq!(doc.render_rgba8(doc.bounds()), before);

    // Twice the size about its centre (50, 50): now 80 × 40, from (10, 30).
    doc.set_transform(LayerTransform { scale: (2.0, 2.0), rotation: 0.0, offset: (0.0, 0.0) });
    assert!(red(&doc, 12, 32) && red(&doc, 88, 68));
    assert!(!red(&doc, 8, 50) && !red(&doc, 50, 28) && !red(&doc, 92, 50));

    // A quarter turn makes the wide block tall: 20 × 40 around the same centre.
    doc.set_transform(LayerTransform { scale: (1.0, 1.0), rotation: std::f32::consts::FRAC_PI_2, offset: (0.0, 0.0) });
    assert!(red(&doc, 50, 32) && red(&doc, 50, 68) && red(&doc, 42, 50) && red(&doc, 58, 50));
    assert!(!red(&doc, 35, 50) && !red(&doc, 65, 50));

    // Each setting starts from the original, so nothing accumulates or blurs.
    doc.set_transform(LayerTransform { scale: (1.0, 1.0), rotation: 0.0, offset: (100.0, 80.0) });
    assert!(red(&doc, 131, 121) && red(&doc, 168, 138));
    assert!(!red(&doc, 50, 50));
    doc.end_stroke();
    assert!(!doc.is_transforming());

    // The whole transform is one undo step back to the starting picture.
    assert!(doc.undo());
    assert_eq!(doc.render_rgba8(doc.bounds()), before);
}

#[test]
fn transform_can_be_cancelled_and_needs_content() {
    let mut doc = doc_with_block();
    let before = doc.render_rgba8(doc.bounds());
    let revision = doc.revision();
    doc.begin_transform();
    doc.set_transform(LayerTransform { scale: (3.0, 0.5), rotation: 0.7, offset: (20.0, -10.0) });
    assert_ne!(doc.render_rgba8(doc.bounds()), before);
    doc.cancel_stroke();
    assert_eq!(doc.render_rgba8(doc.bounds()), before);
    assert_eq!(doc.revision(), revision);

    // Ending without changing anything adds no undo step.
    doc.begin_transform();
    doc.end_stroke();
    assert_eq!(doc.revision(), revision);

    // An empty layer has nothing to transform.
    doc.add_layer();
    assert_eq!(doc.begin_transform(), None);
    assert!(!doc.is_transforming());
}

#[test]
fn transform_keeps_soft_edges_when_rotated() {
    let mut doc = doc_with_block();
    doc.begin_transform();
    doc.set_transform(LayerTransform { scale: (1.5, 1.5), rotation: 0.5, offset: (40.0, 40.0) });
    doc.end_stroke();
    // Some edge pixels are partly covered rather than all-or-nothing.
    let layer = &doc.layers()[1];
    let partial = (0..200).flat_map(|y| (0..200).map(move |x| (x, y)))
        .filter(|&(x, y)| { let a = layer.pixel(x, y)[3]; a > 2000 && a < 30000 })
        .count();
    assert!(partial > 40, "expected anti-aliased edges, found {partial} partial pixels");
    // The area is close to 1.5² times the original 800 pixels.
    let area: f64 = (0..200).flat_map(|y| (0..200).map(move |x| (x, y)))
        .map(|(x, y)| layer.pixel(x, y)[3] as f64 / 32768.0).sum();
    assert!((area - 1800.0).abs() < 60.0, "area {area}");
}

fn rect_points(x0: f32, y0: f32, x1: f32, y1: f32) -> Vec<(f32, f32)> {
    vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
}

#[test]
fn selections_cover_the_inside_of_their_shape() {
    let mut doc = Document::new(200, 150);
    doc.select_polygon(&rect_points(20.0, 30.0, 80.5, 90.0));
    let sel = doc.selection().unwrap();
    assert_eq!(sel.bounds, IRect::new(20, 30, 81, 90));
    assert_eq!((sel.coverage(20, 30), sel.coverage(79, 89), sel.coverage(19, 50), sel.coverage(50, 90)), (255, 255, 0, 0));
    assert!((120..=135).contains(&sel.coverage(80, 50)), "half-covered edge: {}", sel.coverage(80, 50));

    // A circle of radius 40: area close to πr², smooth edge, outside empty.
    let circle: Vec<(f32, f32)> = (0..96)
        .map(|i| { let a = i as f32 / 96.0 * std::f32::consts::TAU; (100.0 + 40.0 * a.cos(), 75.0 + 40.0 * a.sin()) })
        .collect();
    doc.select_polygon(&circle);
    let sel = doc.selection().unwrap();
    let area: f64 = sel.mask.iter().map(|&m| m as f64 / 255.0).sum();
    assert!((area - std::f64::consts::PI * 1600.0).abs() < 30.0, "area {area}");
    assert_eq!((sel.coverage(100, 75), sel.coverage(100, 30), sel.coverage(140, 110)), (255, 0, 0));

    // A shape partly off the canvas is clipped; one fully off clears the selection.
    doc.select_polygon(&rect_points(-50.0, -50.0, 10.0, 10.0));
    assert_eq!(doc.selection().unwrap().bounds, IRect::new(0, 0, 10, 10));
    let stamp = doc.selection_stamp();
    doc.select_polygon(&rect_points(500.0, 500.0, 600.0, 600.0));
    assert!(doc.selection().is_none());
    assert_ne!(doc.selection_stamp(), stamp);
    doc.select_all();
    assert_eq!(doc.selection().unwrap().bounds, doc.bounds());
    doc.deselect();
    assert!(doc.selection().is_none());
}

#[test]
fn painting_stays_inside_the_selection() {
    let mut doc = Document::new(200, 200);
    doc.select_polygon(&rect_points(50.0, 50.0, 150.0, 150.0));
    line(&mut doc, &hard_brush(40.0), [255, 0, 0], false, (10.0, 100.0), (190.0, 100.0));
    assert_eq!(pixel(&doc, 100, 100), [255, 0, 0, 255]);
    assert_eq!(pixel(&doc, 30, 100), [255, 255, 255, 255]);
    assert_eq!(pixel(&doc, 170, 100), [255, 255, 255, 255]);
    // The eraser and the fill respect it too.
    doc.deselect();
    line(&mut doc, &hard_brush(40.0), [255, 0, 0], false, (10.0, 100.0), (190.0, 100.0));
    doc.select_polygon(&rect_points(0.0, 0.0, 100.0, 200.0));
    line(&mut doc, &hard_brush(60.0), [0, 0, 0], true, (10.0, 100.0), (190.0, 100.0));
    assert_eq!(pixel(&doc, 50, 100), [255, 255, 255, 255]);
    assert_eq!(pixel(&doc, 150, 100), [255, 0, 0, 255]);
    assert!(doc.flood_fill(50, 20, [0, 0, 255], 0.1, false));
    assert_eq!(pixel(&doc, 50, 20), [0, 0, 255, 255]);
    assert_eq!(pixel(&doc, 150, 20), [255, 255, 255, 255]);
    assert!(!doc.flood_fill(150, 20, [0, 0, 255], 0.1, false)); // clicked outside the selection
}

#[test]
fn transform_moves_only_the_selected_part() {
    let mut doc = doc_with_block(); // red block x 30..70, y 40..60
    let before = doc.render_rgba8(doc.bounds());
    doc.select_polygon(&rect_points(50.0, 0.0, 200.0, 200.0)); // its right half
    assert_eq!(doc.begin_transform(), Some(IRect::new(50, 40, 70, 60)));
    doc.set_transform(LayerTransform { scale: (1.0, 1.0), rotation: 0.0, offset: (60.0, 100.0) });
    assert!(red(&doc, 35, 50) && red(&doc, 49, 50)); // the left half stays
    assert!(!red(&doc, 55, 50) && !red(&doc, 65, 50)); // the right half left
    assert!(red(&doc, 115, 150) && red(&doc, 125, 150)); // and landed here
    doc.end_stroke();
    assert!(doc.selection().is_none()); // the outline no longer matched
    assert!(doc.undo());
    assert_eq!(doc.render_rgba8(doc.bounds()), before);

    // A selection over empty space has nothing to transform.
    doc.select_polygon(&rect_points(120.0, 120.0, 180.0, 180.0));
    assert_eq!(doc.begin_transform(), None);
}

#[test]
fn flipping_a_layer_or_a_selection() {
    let mut doc = doc_with_block(); // red block x 30..70, y 40..60 on a 200 × 200 canvas
    let before = doc.render_rgba8(doc.bounds());
    doc.flip(true);
    assert!(red(&doc, 135, 50) && red(&doc, 165, 50) && !red(&doc, 50, 50)); // now x 130..170
    doc.flip(false);
    assert!(red(&doc, 150, 150) && !red(&doc, 150, 50)); // and y 140..160
    doc.flip(false);
    doc.flip(true);
    assert_eq!(doc.render_rgba8(doc.bounds()), before); // two flips each way cancel out
    for _ in 0..4 {
        assert!(doc.undo());
    }
    assert_eq!(doc.render_rgba8(doc.bounds()), before);

    // With a selection, only its contents flip, within its bounds.
    doc.select_polygon(&rect_points(20.0, 30.0, 120.0, 70.0)); // the block sits in its left part
    doc.flip(true);
    assert!(!red(&doc, 40, 50), "the block left its old place");
    assert!(red(&doc, 75, 50) && red(&doc, 105, 50), "and is mirrored to x 70..110");
    assert_eq!(doc.selection().unwrap().bounds, IRect::new(20, 30, 120, 70));
    doc.undo();
    assert_eq!(doc.render_rgba8(doc.bounds()), before);
}

#[test]
fn deleting_clears_only_the_selection() {
    let mut doc = doc_with_block();
    let revision = doc.revision();
    doc.clear_selection_contents(); // nothing selected: nothing happens
    assert_eq!(doc.revision(), revision);
    doc.select_polygon(&rect_points(0.0, 0.0, 50.0, 200.0));
    doc.clear_selection_contents();
    assert!(!red(&doc, 40, 50) && red(&doc, 60, 50));
    doc.undo();
    assert!(red(&doc, 40, 50));
}

#[test]
fn clipped_layers_show_only_over_their_base() {
    let mut doc = Document::new(200, 200);
    line(&mut doc, &hard_brush(60.0), [255, 0, 0], false, (40.0, 100.0), (160.0, 100.0)); // base: red bar
    doc.add_layer();
    line(&mut doc, &hard_brush(40.0), [0, 0, 255], false, (100.0, 20.0), (100.0, 180.0)); // blue stripe across it
    assert_eq!(pixel(&doc, 100, 30), [0, 0, 255, 255]);

    let mut props = doc.active().props.clone();
    props.clip = true;
    doc.set_layer_props(1, props, false);
    assert_eq!(pixel(&doc, 100, 100), [0, 0, 255, 255]); // over the bar: visible
    assert_eq!(pixel(&doc, 100, 30), [255, 255, 255, 255]); // outside it: clipped away
    assert_eq!(pixel(&doc, 60, 100), [255, 0, 0, 255]);

    // Hiding the base hides what is clipped to it.
    let mut base = doc.layers()[0].props.clone();
    base.visible = false;
    doc.set_layer_props(0, base, false);
    assert_eq!(pixel(&doc, 100, 100), [255, 255, 255, 255]);
    doc.undo();

    // The flag survives saving, and merging down keeps the clipped look.
    let mut bytes = Vec::new();
    doc.write_to(&mut bytes).unwrap();
    let loaded = Document::read_from(&mut bytes.as_slice()).unwrap();
    assert!(loaded.layers()[1].props.clip && !loaded.layers()[0].props.clip);
    assert_eq!(loaded.render_rgba8(loaded.bounds()), doc.render_rgba8(doc.bounds()));
    let stacked = doc.render_rgba8(doc.bounds());
    assert!(doc.merge_down());
    assert_eq!(doc.render_rgba8(doc.bounds()), stacked);
}

#[test]
fn copying_takes_the_selected_pixels() {
    let mut doc = doc_with_block(); // red block x 30..70, y 40..60
    let (rect, rgba) = doc.copy_pixels().unwrap();
    assert_eq!(rect, IRect::new(30, 40, 70, 60));
    assert_eq!(rgba.len(), 40 * 20 * 4);
    assert!(rgba.chunks(4).all(|p| p == [255, 0, 0, 255]));

    doc.select_polygon(&rect_points(60.0, 30.0, 90.0, 70.0)); // overlaps its right end
    let (rect, rgba) = doc.copy_pixels().unwrap();
    assert_eq!(rect, IRect::new(60, 30, 90, 70));
    let at = |x: i32, y: i32| { let i = ((y - 30) * 30 + (x - 60)) as usize * 4; [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]] };
    assert_eq!(at(65, 50), [255, 0, 0, 255]);
    assert_eq!(at(80, 50), [0, 0, 0, 0]);

    // Pasting it back in place reproduces those pixels on a new layer.
    doc.add_image_layer("copia", rect.width(), rect.height(), &rgba, rect.x0, rect.y0);
    assert_eq!(doc.layers()[2].pixel(65, 50), doc.layers()[1].pixel(65, 50));
    assert_eq!(doc.layers()[2].pixel(40, 50), [0; 4]);

    doc.select_polygon(&rect_points(120.0, 120.0, 180.0, 180.0)); // nothing there
    assert!(doc.copy_pixels().is_none());
}

#[test]
fn references_are_saved_with_the_project_but_not_drawn() {
    let mut doc = Document::new(120, 90);
    line(&mut doc, &hard_brush(10.0), [0, 0, 0], false, (10.0, 45.0), (110.0, 45.0));
    let picture = doc.render_rgba8(doc.bounds());
    let mut plain = Vec::new();
    doc.write_to(&mut plain).unwrap();

    let revision = doc.revision();
    let pixels: Vec<u8> = (0..5 * 3).flat_map(|i| [i as u8 * 10, 200, 30, 255]).collect();
    doc.add_reference(Reference { name: "pose ✦".into(), width: 5, height: 3, rgba: std::sync::Arc::new(pixels.clone()) });
    doc.add_reference(Reference { name: "manos".into(), width: 1, height: 1, rgba: std::sync::Arc::new(vec![1, 2, 3, 4]) });
    assert_ne!(doc.revision(), revision); // counts as an unsaved change
    assert_eq!(doc.render_rgba8(doc.bounds()), picture); // but never shows in the picture

    let mut bytes = Vec::new();
    doc.write_to(&mut bytes).unwrap();
    let loaded = Document::read_from(&mut bytes.as_slice()).unwrap();
    assert_eq!(loaded.references().len(), 2);
    let first = &loaded.references()[0];
    assert_eq!((first.name.as_str(), first.width, first.height), ("pose ✦", 5, 3));
    assert_eq!(*first.rgba, pixels);
    assert_eq!(loaded.render_rgba8(loaded.bounds()), picture);

    // Files without references still load, and a file with references starts
    // with the same bytes as one without, so older versions can read it.
    assert!(Document::read_from(&mut plain.as_slice()).unwrap().references().is_empty());
    assert_eq!(&bytes[..plain.len()], &plain[..]);

    doc.remove_reference(0);
    assert_eq!(doc.references()[0].name, "manos");
    // A damaged trailer is rejected rather than half-read.
    assert!(Document::read_from(&mut &bytes[..bytes.len() - 3]).is_err());
}

#[test]
fn symmetry_mirrors_strokes_across_the_centre() {
    let mut doc = Document::new(200, 100);
    doc.symmetry = Symmetry { vertical: Some(100.0), horizontal: None };
    line(&mut doc, &hard_brush(10.0), [0, 0, 0], false, (20.0, 30.0), (60.0, 70.0));
    for (x, y) in [(20, 30), (40, 50), (60, 70)] {
        assert_eq!(pixel(&doc, x, y), [0, 0, 0, 255]);
        assert_eq!(pixel(&doc, 199 - x, y), [0, 0, 0, 255], "mirror of ({x}, {y})");
    }
    // The whole picture is its own mirror image, and it is one undo step.
    let rgba = doc.render_rgba8(doc.bounds());
    for y in 0..100 {
        for x in 0..100 {
            assert_eq!(rgba[(y * 200 + x) * 4], rgba[(y * 200 + 199 - x) * 4]);
        }
    }
    doc.undo();
    assert_eq!(pixel(&doc, 160, 50), [255, 255, 255, 255]);
    assert!(!doc.can_undo());
}

/// Darkness (0..=1) of the picture summed over a rectangle.
fn ink(doc: &Document, x0: i32, y0: i32, x1: i32, y1: i32) -> f64 {
    let rgba = doc.render_rgba8(IRect::new(x0, y0, x1, y1));
    rgba.chunks(4).map(|p| 1.0 - p[0] as f64 / 255.0).sum()
}

#[test]
fn flat_tips_follow_their_angle() {
    // A flat calligraphy tip: wide along its angle, thin across it.
    let flat = |angle: f32| BrushSettings { roundness: 0.2, angle, ..hard_brush(60.0) };
    let mut doc = Document::new(200, 200);
    doc.begin_stroke(&flat(0.0), [0, 0, 0], false, StrokePoint::new(100.0, 100.0, 1.0));
    doc.end_stroke();
    assert_eq!(pixel(&doc, 125, 100), [0, 0, 0, 255]); // reaches far sideways
    assert_eq!(pixel(&doc, 100, 115), [255, 255, 255, 255]); // but not up and down
    assert_eq!(pixel(&doc, 100, 103), [0, 0, 0, 255]);

    let mut doc = Document::new(200, 200);
    doc.begin_stroke(&flat(90.0), [0, 0, 0], false, StrokePoint::new(100.0, 100.0, 1.0));
    doc.end_stroke();
    assert_eq!(pixel(&doc, 100, 125), [0, 0, 0, 255]); // a quarter turn swaps them
    assert_eq!(pixel(&doc, 115, 100), [255, 255, 255, 255]);
}

#[test]
fn image_tips_stamp_their_shape() {
    let tips = builtin_tips();
    assert!(tips.len() >= 6);
    let star = tips.iter().find(|t| t.id == "estrella").unwrap().clone();
    let brush = BrushSettings { tip: BrushTip::Image(star), spacing: 1.0, ..hard_brush(120.0) };
    let mut doc = Document::new(200, 200);
    doc.begin_stroke(&brush, [0, 0, 0], false, StrokePoint::new(100.0, 100.0, 1.0));
    doc.end_stroke();
    assert_eq!(pixel(&doc, 100, 100), [0, 0, 0, 255]); // the centre is solid
    assert_eq!(pixel(&doc, 100, 52), [0, 0, 0, 255]); // the upper point
    assert_eq!(pixel(&doc, 130, 62), [255, 255, 255, 255]); // the gap between two points
    // The star covers clearly less than the disc of the same size would.
    let covered = ink(&doc, 0, 0, 200, 200);
    assert!(covered > 2500.0 && covered < 0.6 * std::f64::consts::PI * 3600.0, "covered {covered}");

    // Grainy tips leave gaps even with a continuous stroke.
    let carbon = tips.iter().find(|t| t.id == "carbon").unwrap().clone();
    let brush = BrushSettings { tip: BrushTip::Image(carbon), flow: 0.5, ..hard_brush(40.0) };
    let mut doc = Document::new(300, 100);
    line(&mut doc, &brush, [0, 0, 0], false, (30.0, 50.0), (270.0, 50.0));
    let greys = doc.render_rgba8(IRect::new(60, 40, 240, 60)).chunks(4).filter(|p| p[0] > 20 && p[0] < 235).count();
    assert!(greys > 60, "expected a grainy texture, found {greys} mid-tone pixels");
}

#[test]
fn scatter_and_jitter_vary_but_repeat_exactly() {
    let brush = BrushSettings {
        scatter: 1.5,
        size_jitter: 0.6,
        angle_jitter: 1.0,
        roundness: 0.5,
        spacing: 0.6,
        ..hard_brush(16.0)
    };
    let draw = || {
        let mut doc = Document::new(400, 200);
        line(&mut doc, &brush, [0, 0, 0], false, (40.0, 100.0), (360.0, 100.0));
        doc
    };
    let doc = draw();
    // Paint lands well away from the line itself, on both sides.
    assert!(ink(&doc, 40, 60, 360, 88) > 30.0 && ink(&doc, 40, 112, 360, 140) > 30.0);
    // The same stroke drawn again is identical, so undo and redo are exact.
    assert_eq!(doc.render_rgba8(doc.bounds()), draw().render_rgba8(IRect::new(0, 0, 400, 200)));

    // Without scatter nothing strays.
    let tidy = BrushSettings { scatter: 0.0, size_jitter: 0.0, angle_jitter: 0.0, roundness: 1.0, ..brush.clone() };
    let mut doc = Document::new(400, 200);
    line(&mut doc, &tidy, [0, 0, 0], false, (40.0, 100.0), (360.0, 100.0));
    assert_eq!(ink(&doc, 40, 60, 360, 88), 0.0);
}

#[test]
fn tips_can_follow_the_stroke_direction() {
    let brush = BrushSettings { roundness: 0.15, follow_direction: true, spacing: 2.0, ..hard_brush(40.0) };
    // Along a vertical stroke the flat tip lies along the path: tall and thin.
    let mut doc = Document::new(200, 300);
    doc.begin_stroke(&brush, [0, 0, 0], false, StrokePoint::new(100.0, 40.0, 1.0));
    doc.stroke_to(StrokePoint::new(100.0, 260.0, 1.0));
    doc.end_stroke();
    assert!(ink(&doc, 112, 100, 130, 260) < 1.0, "the tip should not stick out sideways");
    assert!(ink(&doc, 96, 100, 104, 260) > 300.0);
}

#[test]
fn shrunken_tips_are_averaged_not_speckled() {
    // A tip of alternating one-pixel stripes: sampled naively at a small size it
    // would give pure black or white at random; averaged, it gives an even grey.
    let stripes: Vec<u8> = (0..256 * 256).map(|i| if (i / 256) % 2 == 0 { 255 } else { 0 }).collect();
    let tip = sharkpaint::engine::TipImage::new("rayas", "Rayas", 256, stripes);
    for i in 0..40 {
        let (u, v) = (0.1 + i as f32 * 0.02, 0.13 + i as f32 * 0.019);
        let small = tip.sample(u, v, 16.0);
        assert!((small - 0.5).abs() < 0.08, "at ({u}, {v}) got {small}");
    }
    // At full size the stripes are still there.
    let (dark, light) = (tip.sample(0.5, 1.5 / 256.0, 1.0), tip.sample(0.5, 0.5 / 256.0, 1.0));
    assert!(light > 0.95 && dark < 0.05, "light {light}, dark {dark}");
}

#[test]
fn built_in_tips_have_clean_edges() {
    // Shapes meant to be crisp are almost entirely black or white: few
    // in-between pixels, all of them along the outline.
    for id in ["estrella", "hoja", "salpicadura", "cerdas"] {
        let tips = builtin_tips();
        let tip = tips.iter().find(|t| t.id == id).unwrap();
        let soft = tip.alpha.iter().filter(|&&a| a > 20 && a < 235).count();
        let solid = tip.alpha.iter().filter(|&&a| a >= 235).count();
        assert!(solid > 1500, "{id} is nearly empty");
        assert!((soft as f64) < 0.35 * solid as f64, "{id} is blurry: {soft} soft pixels against {solid} solid");
    }
}

fn grainy(pressure_flow: bool) -> BrushSettings {
    let paper = builtin_papers().into_iter().find(|p| p.id == "rugoso").unwrap();
    BrushSettings { paper: Some(paper), grain: 1.0, pressure_flow, ..hard_brush(40.0) }
}

/// Draws a line at a fixed pressure and returns how much of its core is covered.
fn core_coverage(brush: &BrushSettings, pressure: f32, passes: usize) -> (f64, Document) {
    let mut doc = Document::new(400, 120);
    doc.begin_stroke(brush, [0, 0, 0], false, StrokePoint::new(40.0, 60.0, pressure));
    for pass in 0..passes {
        let x = if pass % 2 == 0 { 360.0 } else { 40.0 };
        doc.stroke_to(StrokePoint::new(x, 60.0, pressure));
    }
    doc.end_stroke();
    (ink(&doc, 80, 50, 320, 70) / (240.0 * 20.0), doc)
}

#[test]
fn paper_grain_shows_under_light_pressure_and_fills_under_firm() {
    let brush = grainy(false);
    let (light, _) = core_coverage(&brush, 0.15, 1);
    let (medium, _) = core_coverage(&brush, 0.5, 1);
    let (firm, _) = core_coverage(&brush, 1.0, 1);
    assert!(light < 0.45, "light pressure should leave much paper bare: {light}");
    assert!(light + 0.15 < medium && medium + 0.1 < firm, "coverage should grow: {light} {medium} {firm}");
    assert!(firm > 0.9, "firm pressure should fill almost everything: {firm}");
    // Without a paper the same strokes are solid at any pressure.
    let plain = BrushSettings { paper: None, ..brush.clone() };
    assert!(core_coverage(&plain, 0.15, 1).0 > 0.99);
    // With the strength at zero the paper has no effect either.
    let off = BrushSettings { grain: 0.0, ..brush };
    assert!(core_coverage(&off, 0.15, 1).0 > 0.99);
}

#[test]
fn going_over_a_stroke_does_not_fill_the_grain_in() {
    let brush = grainy(false);
    let (once, _) = core_coverage(&brush, 0.3, 1);
    let (many, _) = core_coverage(&brush, 0.3, 6);
    assert!((many - once).abs() < 0.02, "one pass {once}, six passes {many}");
}

#[test]
fn paper_grain_is_fixed_to_the_canvas() {
    // Two strokes over the same place leave the same pattern, wherever they start.
    let brush = grainy(false);
    let draw = |from: f32| {
        let mut doc = Document::new(400, 120);
        doc.begin_stroke(&brush, [0, 0, 0], false, StrokePoint::new(from, 60.0, 0.3));
        doc.stroke_to(StrokePoint::new(380.0, 60.0, 0.3));
        doc.end_stroke();
        doc.render_rgba8(IRect::new(150, 50, 300, 70))
    };
    assert_eq!(draw(20.0), draw(47.0));
    // A coarser grain gives a different pattern.
    let coarse = BrushSettings { grain_scale: 3.0, ..brush.clone() };
    let mut doc = Document::new(400, 120);
    doc.begin_stroke(&coarse, [0, 0, 0], false, StrokePoint::new(20.0, 60.0, 0.3));
    doc.stroke_to(StrokePoint::new(380.0, 60.0, 0.3));
    doc.end_stroke();
    assert_ne!(doc.render_rgba8(IRect::new(150, 50, 300, 70)), draw(20.0));
}

#[test]
fn papers_tile_without_a_seam() {
    for paper in builtin_papers() {
        assert_eq!(paper.data.len(), paper.size * paper.size);
        let n = paper.size as f32;
        // The same height one whole tile away, and no jump across the edge.
        for i in 0..40 {
            let (x, y) = (i as f32 * 6.3, i as f32 * 4.1);
            assert!((paper.height(x, y) - paper.height(x + n, y - n)).abs() < 1e-4, "{} does not repeat", paper.id);
        }
        let across: f32 = (0..paper.size).map(|y| (paper.height(n - 0.5, y as f32) - paper.height(n + 0.5, y as f32)).abs()).sum::<f32>() / n;
        let inside: f32 = (0..paper.size).map(|y| (paper.height(100.5, y as f32) - paper.height(101.5, y as f32)).abs()).sum::<f32>() / n;
        assert!(across < inside * 3.0 + 0.02, "{} has a seam: {across} against {inside}", paper.id);
        // It uses the whole range, so it responds across all pressures.
        assert!(paper.data.iter().any(|&h| h < 30) && paper.data.iter().any(|&h| h > 225), "{} is flat", paper.id);
    }
}

fn blender(size: f32) -> BrushSettings {
    BrushSettings { mix: 1.0, drag: 0.9, hardness: 1.0, spacing: 0.05, smoothing: 0.0, ..BrushSettings::round(size) }
}

#[test]
fn a_blender_adds_no_colour_of_its_own() {
    let mut doc = Document::new(128, 128);
    line(&mut doc, &blender(20.0), [255, 0, 0], false, (20.0, 64.0), (108.0, 64.0));
    for x in (0..128).step_by(4) {
        assert_eq!(pixel(&doc, x, 64), [255, 255, 255, 255], "empty canvas stays empty at {x}");
    }
}

#[test]
fn a_blender_drags_colour_across_an_edge() {
    let mut doc = Document::new(200, 100);
    line(&mut doc, &hard_brush(60.0), [255, 0, 0], false, (40.0, 50.0), (60.0, 50.0));
    assert_eq!(pixel(&doc, 110, 50), [255, 255, 255, 255]);
    // The stroke's own colour is blue, but only the red it picked up may show.
    line(&mut doc, &blender(24.0), [0, 0, 255], false, (50.0, 50.0), (130.0, 50.0));
    let dragged = pixel(&doc, 110, 50);
    assert!(dragged[1] < 235, "red was pulled past the edge: {dragged:?}");
    assert!(dragged[0] == 255 && dragged[2].abs_diff(dragged[1]) <= 1, "no blue was added: {dragged:?}");
    // One stroke, one undo step.
    doc.undo();
    assert_eq!(pixel(&doc, 110, 50), [255, 255, 255, 255]);
    assert_eq!(pixel(&doc, 50, 50), [255, 0, 0, 255]);
    doc.redo();
    assert_eq!(pixel(&doc, 110, 50), dragged);
}

#[test]
fn a_mixing_brush_blends_its_colour_with_the_canvas() {
    let mut doc = Document::new(200, 100);
    line(&mut doc, &hard_brush(90.0), [255, 0, 0], false, (20.0, 50.0), (180.0, 50.0));
    let oil = BrushSettings { mix: 0.5, drag: 0.5, ..blender(24.0) };
    line(&mut doc, &oil, [0, 0, 255], false, (40.0, 50.0), (160.0, 50.0));
    let mixed = pixel(&doc, 120, 50);
    assert!(mixed[0] > 40 && mixed[2] > 40, "both colours show: {mixed:?}");
    assert_eq!(mixed[3], 255);
    // On a bare canvas the same brush lays down its own colour.
    let mut bare = Document::new(200, 100);
    line(&mut bare, &oil, [0, 0, 255], false, (40.0, 50.0), (160.0, 50.0));
    let own = pixel(&bare, 120, 50);
    assert!(own[0] < 25 && own[2] == 255, "{own:?}");
}

#[test]
fn mixing_respects_alpha_lock_and_cancel() {
    let mut doc = Document::new(200, 100);
    line(&mut doc, &hard_brush(40.0), [255, 0, 0], false, (40.0, 50.0), (60.0, 50.0));
    let before = doc.render_rgba8(doc.bounds());
    doc.begin_stroke(&blender(24.0), [0, 0, 255], false, StrokePoint::new(50.0, 50.0, 1.0));
    doc.stroke_to(StrokePoint::new(140.0, 50.0, 1.0));
    doc.cancel_stroke();
    assert_eq!(doc.render_rgba8(doc.bounds()), before, "a cancelled stroke leaves nothing behind");

    let mut props = doc.layers()[doc.active_layer()].props.clone();
    props.alpha_lock = true;
    doc.set_layer_props(doc.active_layer(), props, false);
    line(&mut doc, &blender(24.0), [0, 0, 255], false, (50.0, 50.0), (140.0, 50.0));
    assert_eq!(pixel(&doc, 120, 50), [255, 255, 255, 255], "locked transparency stays transparent");
}

/// A descriptor entry of the kind an .abr file holds for one brush.
fn abr_preset(name: &str, key: &str, diameter: f64, spacing: f64) -> Vec<u8> {
    let text = |s: &str| -> Vec<u8> {
        let units: Vec<u16> = s.encode_utf16().chain([0]).collect();
        let mut out = (units.len() as u32).to_be_bytes().to_vec();
        out.extend(units.iter().flat_map(|u| u.to_be_bytes()));
        out
    };
    let mut out = b"\0\0\0\0Nm  TEXT".to_vec();
    out.extend(text(name));
    out.extend(b"\0\0\0\0DmtrUntF#Pxl");
    out.extend(diameter.to_be_bytes());
    out.extend(b"\0\0\0\0SpcnUntF#Prc");
    out.extend(spacing.to_be_bytes());
    out.extend(b"\0\0\0\x0bsampledDataTEXT");
    out.extend(text(key));
    out
}

/// One entry of the picture block: identifier, filler, bounds and the picture.
fn abr_sample(key: &str, width: u32, height: u32, depth: u16, compressed: bool, body: &[u8]) -> Vec<u8> {
    let mut entry = vec![key.len() as u8];
    entry.extend(key.bytes());
    entry.resize(47, 0);
    for bound in [0, 0, height, width] {
        entry.extend(bound.to_be_bytes());
    }
    entry.extend(depth.to_be_bytes());
    entry.push(compressed as u8);
    entry.extend(body);
    let mut out = (entry.len() as u32).to_be_bytes().to_vec();
    out.extend(&entry);
    out.resize(4 + entry.len().div_ceil(4) * 4, 0);
    out
}

fn abr_block(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = b"8BIM".to_vec();
    out.extend(name);
    out.extend((body.len() as u32).to_be_bytes());
    out.extend(body);
    out
}

#[test]
fn abr_brush_files_are_read() {
    // A 4x2 picture, packed row by row: a run of four, then four literal bytes.
    let packed = [0u8, 2, 0, 5, 0xFD, 200, 3, 10, 20, 30, 40];
    // The same size at sixteen bits, unpacked, high byte first.
    // The low bytes carry fine detail, which looks like noise on its own.
    let low = [7u8, 201, 66, 250, 13, 180, 99, 31];
    let wide: Vec<u8> = [0u8, 64, 128, 255, 255, 128, 64, 0].iter().zip(low).flat_map(|(&v, l)| [v, l]).collect();
    let mut samples = abr_sample("uno-1111", 4, 2, 8, true, &packed);
    samples.extend(abr_sample("dos-2222", 4, 2, 16, false, &wide));
    let mut settings = abr_preset("Hojas secas", "dos-2222", 80.0, 12.0);
    settings.extend(abr_preset("Tiza", "uno-1111", 30.0, 25.0));
    let mut file = vec![0, 6, 0, 1];
    file.extend(abr_block(b"patt", &[1, 2, 3, 4]));
    file.extend(abr_block(b"samp", &samples));
    file.extend(abr_block(b"desc", &settings));

    let brushes = read_abr(&file).expect("a well-formed file");
    assert_eq!(brushes.len(), 2);
    assert_eq!((brushes[0].width, brushes[0].height), (4, 2));
    assert_eq!(brushes[0].coverage, [200, 200, 200, 200, 10, 20, 30, 40]);
    // Settings follow the identifier, not the order they are written in.
    assert_eq!(brushes[0].name.as_deref(), Some("Tiza"));
    assert_eq!(brushes[0].diameter, Some(30.0));
    assert_eq!(brushes[0].spacing, Some(0.25));
    assert_eq!(brushes[1].name.as_deref(), Some("Hojas secas"));
    assert_eq!(brushes[1].coverage, [0, 64, 128, 255, 255, 128, 64, 0]);
    assert_eq!(brushes[1].spacing, Some(0.12));

    // The old layout: a computed brush to skip, then a named sampled one.
    let mut old = vec![0, 2, 0, 2];
    old.extend([0, 1, 0, 0, 0, 3, 9, 9, 9]);
    let mut body = vec![0, 0, 0, 0, 0, 40]; // unused, spacing 40 %
    body.extend([0, 0, 0, 2, 0, b'O', 0, b'k']);
    body.push(1);
    body.extend([0; 8]);
    for bound in [0u32, 0, 2, 3] {
        body.extend(bound.to_be_bytes());
    }
    body.extend([0, 8, 0]);
    body.extend([1, 2, 3, 4, 5, 6]);
    old.extend([0, 2]);
    old.extend((body.len() as u32).to_be_bytes());
    old.extend(&body);
    let brushes = read_abr(&old).expect("an old-style file");
    assert_eq!(brushes.len(), 1, "a computed brush cut short is skipped");
    assert_eq!(brushes[0].name.as_deref(), Some("Ok"));
    assert_eq!((brushes[0].width, brushes[0].height, brushes[0].spacing), (3, 2, Some(0.4)));
    assert_eq!(brushes[0].coverage, [1, 2, 3, 4, 5, 6]);

    // A complete computed brush: spacing, diameter, roundness, angle, hardness.
    let mut old = vec![0, 1, 0, 1, 0, 1, 0, 0, 0, 14, 0, 0, 0, 0];
    for value in [25u16, 40, 100, 0, 60] {
        old.extend(value.to_be_bytes());
    }
    let brushes = read_abr(&old).expect("an old-style round brush");
    assert!(brushes[0].is_round());
    assert_eq!((brushes[0].diameter, brushes[0].hardness, brushes[0].spacing), (Some(40.0), Some(0.6), Some(0.25)));
}

#[test]
fn damaged_brush_files_are_rejected_without_panicking() {
    assert!(read_abr(b"").is_err());
    assert!(read_abr(b"not a brush file at all").is_err());
    let mut file = vec![0, 6, 0, 2];
    file.extend(abr_block(b"samp", &abr_sample("x", 4, 2, 8, false, &[1, 2, 3, 4, 5, 6, 7, 8])));
    // Version 6.2 skips further than this entry is long, and every cut is safe.
    for cut in 0..file.len() {
        let _ = read_abr(&file[..cut]);
    }
    // Absurd sizes are refused rather than allocated.
    let huge = abr_sample("x", 4_000_000, 4_000_000, 8, false, &[]);
    let mut file = vec![0, 6, 0, 1];
    file.extend(abr_block(b"samp", &huge));
    assert!(read_abr(&file).is_err());
}

/// Builders for the tree of named values an .abr file keeps brush settings in.
mod abr_tree {
    pub fn name(name: &str) -> Vec<u8> {
        let mut out = if name.len() == 4 { vec![0, 0, 0, 0] } else { (name.len() as u32).to_be_bytes().to_vec() };
        out.extend(name.bytes());
        out
    }
    pub fn text(value: &str) -> Vec<u8> {
        let units: Vec<u16> = value.encode_utf16().chain([0]).collect();
        let mut out = b"TEXT".to_vec();
        out.extend((units.len() as u32).to_be_bytes());
        out.extend(units.iter().flat_map(|u| u.to_be_bytes()));
        out
    }
    pub fn unit(unit: &str, value: f64) -> Vec<u8> {
        let mut out = b"UntF".to_vec();
        out.extend(unit.bytes());
        out.extend(value.to_be_bytes());
        out
    }
    pub fn flag(value: bool) -> Vec<u8> {
        vec![b'b', b'o', b'o', b'l', value as u8]
    }
    pub fn long(value: i32) -> Vec<u8> {
        let mut out = b"long".to_vec();
        out.extend(value.to_be_bytes());
        out
    }
    /// An object without its type tag, as the block itself starts.
    pub fn bare(class: &str, items: &[(&str, Vec<u8>)]) -> Vec<u8> {
        let mut out = vec![0, 0, 0, 1, 0, 0];
        out.extend(name(class));
        out.extend((items.len() as u32).to_be_bytes());
        for (key, value) in items {
            out.extend(name(key));
            out.extend(value);
        }
        out
    }
    pub fn object(class: &str, items: &[(&str, Vec<u8>)]) -> Vec<u8> {
        let mut out = b"Objc".to_vec();
        out.extend(bare(class, items));
        out
    }
    pub fn list(items: &[Vec<u8>]) -> Vec<u8> {
        let mut out = b"VlLs".to_vec();
        out.extend((items.len() as u32).to_be_bytes());
        out.extend(items.concat());
        out
    }
}

#[test]
fn abr_round_brushes_and_names_come_from_the_settings() {
    use abr_tree::*;
    let round = object("brushPreset", &[
        ("Nm  ", text("Line Art")),
        ("Brsh", object("computedBrush", &[
            ("Dmtr", unit("#Pxl", 123.0)),
            ("Hrdn", unit("#Prc", 100.0)),
            ("Spcn", unit("#Prc", 5.0)),
        ])),
        ("useTipDynamics", flag(false)),
    ]);
    let sampled = object("brushPreset", &[
        ("Nm  ", text("Boceto")),
        ("Brsh", object("sampledBrush", &[
            ("Dmtr", unit("#Pxl", 80.0)),
            ("Nm  ", text("Sampled Brush 519")),
            ("Spcn", unit("#Prc", 10.0)),
            ("sampledData", text("uno-1111")),
        ])),
        ("useTipDynamics", flag(true)),
        ("minimumDiameter", unit("#Prc", 20.0)),
        ("szVr", object("brVr", &[("bVTy", long(2))])),
        ("usePaintDynamics", flag(true)),
        ("opVr", object("brVr", &[("bVTy", long(2))])),
    ]);
    let mut settings = vec![0, 0, 0, 16];
    settings.extend(bare("null", &[("Brsh", list(&[round, sampled.clone(), sampled]))]));
    let mut file = vec![0, 6, 0, 1];
    file.extend(abr_block(b"samp", &abr_sample("uno-1111", 4, 2, 8, false, &[9, 9, 9, 9, 9, 9, 9, 9])));
    file.extend(abr_block(b"desc", &settings));

    let brushes = read_abr(&file).expect("a file with a settings tree");
    // In the order listed, round ones included, and a picture may be shared.
    assert_eq!(brushes.len(), 3);
    assert!(brushes[0].is_round());
    assert_eq!(brushes[0].name.as_deref(), Some("Line Art"));
    assert_eq!((brushes[0].diameter, brushes[0].hardness, brushes[0].spacing), (Some(123.0), Some(1.0), Some(0.05)));
    assert!(!brushes[0].pressure_size && !brushes[0].pressure_flow);
    for brush in &brushes[1..] {
        // The brush's own name, not the name of its picture.
        assert_eq!(brush.name.as_deref(), Some("Boceto"));
        assert_eq!((brush.width, brush.height, brush.diameter), (4, 2, Some(80.0)));
        assert!(brush.pressure_size && brush.pressure_flow);
        assert_eq!(brush.min_size, Some(0.2));
    }
}

#[test]
fn selections_add_subtract_intersect_and_invert() {
    let mut doc = Document::new(200, 200);
    let covered = |doc: &Document, x: i32, y: i32| doc.selection().map_or(0, |s| s.coverage(x, y));
    doc.select_polygon(&rect_points(20.0, 20.0, 100.0, 100.0));
    doc.select_polygon_with(&rect_points(80.0, 80.0, 160.0, 160.0), SelectMode::Add);
    assert_eq!((covered(&doc, 30, 30), covered(&doc, 150, 150), covered(&doc, 150, 30)), (255, 255, 0));
    assert_eq!(doc.selection().unwrap().bounds, IRect::new(20, 20, 160, 160));

    doc.select_polygon_with(&rect_points(0.0, 0.0, 60.0, 200.0), SelectMode::Subtract);
    assert_eq!((covered(&doc, 30, 30), covered(&doc, 70, 30), covered(&doc, 150, 150)), (0, 255, 255));

    doc.select_polygon_with(&rect_points(0.0, 0.0, 200.0, 90.0), SelectMode::Intersect);
    assert_eq!((covered(&doc, 70, 30), covered(&doc, 150, 150), covered(&doc, 150, 85)), (255, 0, 255));

    doc.invert_selection();
    assert_eq!((covered(&doc, 70, 30), covered(&doc, 150, 150), covered(&doc, 5, 5)), (0, 255, 255));
    // Taking away from nothing, or adding nothing, leaves things as they are.
    let stamp = doc.selection_stamp();
    doc.select_polygon_with(&rect_points(500.0, 500.0, 600.0, 600.0), SelectMode::Add);
    assert_eq!(doc.selection_stamp(), stamp);
    // Inverting with nothing selected selects everything.
    doc.deselect();
    doc.invert_selection();
    assert_eq!(doc.selection().unwrap().bounds, doc.bounds());
    // The border is drawn from the selected pixels themselves.
    doc.select_polygon(&rect_points(10.0, 10.0, 50.0, 30.0));
    let mut edges = doc.selection().unwrap().edges.clone();
    edges.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert_eq!(edges, [
        [(10.0, 10.0), (10.0, 30.0)],
        [(10.0, 10.0), (50.0, 10.0)],
        [(10.0, 30.0), (50.0, 30.0)],
        [(50.0, 10.0), (50.0, 30.0)],
    ]);
}

#[test]
fn selection_changes_can_be_undone_without_touching_the_drawing() {
    let mut doc = Document::new(200, 200);
    line(&mut doc, &hard_brush(20.0), [0, 0, 0], false, (40.0, 40.0), (160.0, 40.0));
    let revision = doc.revision();
    doc.select_polygon(&rect_points(20.0, 20.0, 100.0, 100.0));
    doc.select_polygon_with(&rect_points(80.0, 80.0, 160.0, 160.0), SelectMode::Add);
    assert_eq!(doc.revision(), revision, "selecting is not a change to the drawing");
    doc.undo();
    assert_eq!(doc.selection().unwrap().bounds, IRect::new(20, 20, 100, 100));
    doc.undo();
    assert!(doc.selection().is_none());
    assert_eq!(pixel(&doc, 100, 40), [0, 0, 0, 255], "the stroke is still there");
    doc.redo();
    doc.redo();
    assert_eq!(doc.selection().unwrap().bounds, IRect::new(20, 20, 160, 160));
    doc.undo();
    doc.undo();
    doc.undo();
    assert_eq!(pixel(&doc, 100, 40), [255, 255, 255, 255], "the third undo reaches the stroke");
}

#[test]
fn the_magic_wand_selects_by_colour() {
    let mut doc = Document::new(200, 100);
    // Two separate red blocks and a blue one.
    line(&mut doc, &hard_brush(30.0), [255, 0, 0], false, (30.0, 50.0), (40.0, 50.0));
    line(&mut doc, &hard_brush(30.0), [255, 0, 0], false, (160.0, 50.0), (170.0, 50.0));
    line(&mut doc, &hard_brush(30.0), [0, 0, 255], false, (95.0, 50.0), (105.0, 50.0));
    let covered = |doc: &Document, x: i32, y: i32| doc.selection().map_or(0, |s| s.coverage(x, y));

    assert!(doc.select_similar(35, 50, 0.1, true, true, SelectMode::Replace));
    assert_eq!((covered(&doc, 35, 50), covered(&doc, 165, 50), covered(&doc, 100, 50), covered(&doc, 5, 5)), (255, 0, 0, 0));
    // Not limited to the area touched: both red blocks.
    doc.select_similar(35, 50, 0.1, true, false, SelectMode::Replace);
    assert_eq!((covered(&doc, 35, 50), covered(&doc, 165, 50), covered(&doc, 100, 50)), (255, 255, 0));
    // Adding the blue one.
    doc.select_similar(100, 50, 0.1, true, true, SelectMode::Add);
    assert_eq!((covered(&doc, 35, 50), covered(&doc, 100, 50), covered(&doc, 5, 5)), (255, 255, 0));
    // The paper around them is one joined area.
    doc.select_similar(5, 5, 0.1, true, true, SelectMode::Replace);
    assert_eq!((covered(&doc, 5, 5), covered(&doc, 195, 95), covered(&doc, 35, 50)), (255, 255, 0));
    // Off the canvas nothing happens.
    let stamp = doc.selection_stamp();
    assert!(!doc.select_similar(-5, 50, 0.1, true, true, SelectMode::Replace));
    assert_eq!(doc.selection_stamp(), stamp);
}

/// Three stacked layers, bottom first: black, red and blue blocks side by side.
fn three_layers() -> Document {
    let mut doc = Document::new(192, 64);
    line(&mut doc, &hard_brush(40.0), [0, 0, 0], false, (30.0, 32.0), (34.0, 32.0));
    doc.add_layer();
    line(&mut doc, &hard_brush(40.0), [255, 0, 0], false, (94.0, 32.0), (98.0, 32.0));
    doc.add_layer();
    line(&mut doc, &hard_brush(40.0), [0, 0, 255], false, (158.0, 32.0), (162.0, 32.0));
    doc
}

#[test]
fn layer_groups_hide_and_fade_their_layers_together() {
    let mut doc = three_layers();
    let names = |doc: &Document| doc.layers().iter().map(|l| (l.props.name.clone(), l.group != 0)).collect::<Vec<_>>();
    doc.set_active_layer(1);
    let id = doc.group_active_layer().expect("a loose layer can start a group");
    // The layer above steps down into the group.
    doc.set_active_layer(2);
    assert!(doc.move_layer(false));
    assert_eq!(names(&doc), [("Capa 1".into(), false), ("Capa 2".into(), true), ("Capa 3".into(), true)]);
    assert_eq!(doc.active_layer(), 2, "joining a group does not reorder");

    let mut group = doc.group(id).unwrap().clone();
    group.visible = false;
    doc.set_group(group.clone(), false);
    assert_eq!(pixel(&doc, 96, 32), [255, 255, 255, 255], "red is hidden with its group");
    assert_eq!(pixel(&doc, 160, 32), [255, 255, 255, 255], "and so is blue");
    assert_eq!(pixel(&doc, 32, 32), [0, 0, 0, 255], "the loose layer is not");

    group.visible = true;
    group.opacity = 0.5;
    doc.set_group(group, false);
    let faded = pixel(&doc, 96, 32);
    assert!((125..=130).contains(&faded[1]) && faded[0] == 255, "half-strength red over white: {faded:?}");

    // Two undo steps: the fade, then the hiding.
    doc.undo();
    assert_eq!(pixel(&doc, 96, 32), [255, 255, 255, 255]);
    doc.undo();
    assert_eq!(pixel(&doc, 96, 32), [255, 0, 0, 255]);

    // A layer added inside a group belongs to it; stepping past its edge leaves.
    doc.add_layer();
    assert_eq!(doc.layers()[3].group, id);
    assert!(doc.move_layer(true), "at the top of the stack it can still step out");
    assert_eq!(doc.layers()[3].group, 0);
    assert_eq!(doc.active_layer(), 3);

    // Dissolving keeps the layers.
    assert!(doc.ungroup(id));
    assert!(doc.groups().is_empty());
    assert_eq!(doc.layers().len(), 4);
    doc.undo();
    assert_eq!(doc.groups().len(), 1);
    assert_eq!(doc.layers()[1].group, id);
}

#[test]
fn layer_groups_move_as_a_block_and_empty_ones_vanish() {
    let mut doc = three_layers();
    let order = |doc: &Document| doc.layers().iter().map(|l| l.props.name.clone()).collect::<Vec<_>>();
    doc.set_active_layer(0);
    let low = doc.group_active_layer().unwrap();
    doc.set_active_layer(1);
    assert!(doc.move_layer(false)); // Capa 2 joins the group under it
    assert_eq!(doc.layers()[1].group, low);

    assert!(doc.move_group(low, true));
    assert_eq!(order(&doc), ["Capa 3", "Capa 1", "Capa 2"]);
    assert_eq!(doc.active().props.name, "Capa 2", "the active layer is followed");
    assert!(!doc.move_group(low, true), "already at the top");
    assert!(doc.move_group(low, false));
    assert_eq!(order(&doc), ["Capa 1", "Capa 2", "Capa 3"]);

    // A second group; the first one steps past all of it at once.
    doc.set_active_layer(2);
    let high = doc.group_active_layer().unwrap();
    assert!(doc.move_group(low, true));
    assert_eq!(order(&doc), ["Capa 3", "Capa 1", "Capa 2"]);
    assert_eq!(doc.layers()[0].group, high);

    // A layer in the middle of a group can start a group of its own inside it.
    doc.set_active_layer(2);
    doc.add_layer(); // Capa 4 joins `low`, above Capa 2
    doc.set_active_layer(2);
    let inner = doc.group_active_layer().expect("a group inside a group");
    assert_eq!(doc.group(inner).unwrap().parent, low);
    assert_eq!(doc.group_range(low), Some((1, 3)), "the outer group still holds all three");
    assert!(doc.ungroup(inner));
    assert_eq!(doc.layers()[2].group, low, "its layer stays in the group around it");

    // Deleting a group's last layer removes the group.
    doc.set_active_layer(0);
    assert!(doc.delete_layer());
    assert!(doc.group(high).is_none());
    assert_eq!(doc.groups().len(), 1);
}

#[test]
fn layer_groups_are_saved_with_the_project() {
    let mut doc = three_layers();
    doc.set_active_layer(1);
    let id = doc.group_active_layer().unwrap();
    doc.set_active_layer(2);
    doc.move_layer(false);
    let mut group = doc.group(id).unwrap().clone();
    group.name = "Color".into();
    group.opacity = 0.25;
    group.collapsed = true;
    doc.set_group(group, false);
    let mut file = Vec::new();
    doc.write_to(&mut file).unwrap();
    let loaded = Document::read_from(&mut file.as_slice()).unwrap();
    assert_eq!(loaded.groups().len(), 1);
    let group = &loaded.groups()[0];
    assert_eq!((group.name.as_str(), group.visible, group.collapsed), ("Color", true, true));
    assert!((group.opacity - 0.25).abs() < 0.001);
    let member = |i: usize| loaded.layers()[i].group == group.id;
    assert!(!member(0) && member(1) && member(2));
    assert_eq!(loaded.render_rgba8(loaded.bounds()), doc.render_rgba8(doc.bounds()));
    // Cut anywhere inside the groups, the file is refused or read without them.
    for cut in file.len() - 30..file.len() {
        let _ = Document::read_from(&mut &file[..cut]);
    }
}

#[test]
fn a_brush_can_paint_in_a_blend_mode() {
    // Grey over which a stroke multiplies; outside the grey it paints plainly.
    let mut doc = Document::new(200, 100);
    line(&mut doc, &hard_brush(60.0), [128, 128, 128], false, (40.0, 50.0), (60.0, 50.0));
    let multiply = BrushSettings { blend: BlendMode::Multiply, ..hard_brush(20.0) };
    line(&mut doc, &multiply, [255, 0, 0], false, (50.0, 50.0), (150.0, 50.0));
    assert_eq!(pixel(&doc, 50, 50), [128, 0, 0, 255], "red times grey");
    assert_eq!(pixel(&doc, 140, 50), [255, 0, 0, 255], "nothing under it: plain red");
    assert_eq!(doc.layers()[0].pixel(140, 80)[3], 0, "the rest of the layer stays empty");
    // Going over the same spot within one stroke does not multiply twice.
    doc.undo();
    doc.begin_stroke(&multiply, [255, 0, 0], false, StrokePoint::new(40.0, 50.0, 1.0));
    doc.stroke_to(StrokePoint::new(60.0, 50.0, 1.0));
    doc.stroke_to(StrokePoint::new(40.0, 50.0, 1.0));
    doc.end_stroke();
    assert_eq!(pixel(&doc, 50, 50), [128, 0, 0, 255]);
    // Screen lightens, and locked transparency is respected.
    let mut props = doc.layers()[0].props.clone();
    props.alpha_lock = true;
    doc.set_layer_props(0, props, false);
    let screen = BrushSettings { blend: BlendMode::Screen, ..hard_brush(20.0) };
    line(&mut doc, &screen, [0, 0, 255], false, (50.0, 20.0), (50.0, 99.0));
    let lit = pixel(&doc, 50, 70);
    assert_eq!((lit[0], lit[1], lit[2]), (128, 128, 255), "grey screened with blue");
    assert_eq!(doc.layers()[0].pixel(50, 95)[3], 0, "locked transparency stays empty");
}

#[test]
fn a_layer_group_can_blend_as_one() {
    // Grey underneath; above it a group holding red, and white over part of the red.
    let mut doc = Document::new(200, 100);
    line(&mut doc, &hard_brush(90.0), [128, 128, 128], false, (40.0, 50.0), (160.0, 50.0));
    doc.add_layer();
    line(&mut doc, &hard_brush(40.0), [255, 0, 0], false, (60.0, 50.0), (140.0, 50.0));
    let id = doc.group_active_layer().unwrap();
    doc.add_layer();
    line(&mut doc, &hard_brush(20.0), [255, 255, 255], false, (120.0, 50.0), (140.0, 50.0));
    assert_eq!(doc.layers()[2].group, id);
    assert_eq!(pixel(&doc, 70, 50), [255, 0, 0, 255], "normal: the red covers the grey");

    let mut group = doc.group(id).unwrap().clone();
    group.blend = BlendMode::Multiply;
    doc.set_group(group.clone(), false);
    assert_eq!(pixel(&doc, 70, 50), [128, 0, 0, 255], "the group multiplies the grey");
    // Inside the group white still covers red; only the result is multiplied.
    assert_eq!(pixel(&doc, 130, 50), [128, 128, 128, 255], "white times grey");
    assert_eq!(pixel(&doc, 70, 12), [128, 128, 128, 255], "where the group is empty nothing changes");
    assert_eq!(pixel(&doc, 5, 5), [255, 255, 255, 255]);

    // The group's opacity fades the combined result.
    group.opacity = 0.5;
    doc.set_group(group, false);
    let half = pixel(&doc, 70, 50);
    assert_eq!(half[0], 128);
    assert!((62..=66).contains(&half[1]), "halfway between grey and its product with red: {half:?}");

    // Saved and read back, it looks the same.
    let mut file = Vec::new();
    doc.write_to(&mut file).unwrap();
    let loaded = Document::read_from(&mut file.as_slice()).unwrap();
    assert_eq!(loaded.groups()[0].blend, BlendMode::Multiply);
    assert_eq!(loaded.render_rgba8(loaded.bounds()), doc.render_rgba8(doc.bounds()));
    doc.undo();
    doc.undo();
    assert_eq!(pixel(&doc, 70, 50), [255, 0, 0, 255]);
}

#[test]
fn psd_documents_round_trip() {
    // Three layers with a group, blend modes, clipping and a hidden layer.
    let mut doc = three_layers();
    doc.paper = [240, 230, 210];
    doc.set_active_layer(1);
    let id = doc.group_active_layer().unwrap();
    doc.set_active_layer(2);
    doc.move_layer(false);
    let mut group = doc.group(id).unwrap().clone();
    group.name = "Color ñ".into();
    group.opacity = 0.6;
    group.blend = BlendMode::Multiply;
    doc.set_group(group, false);
    let mut props = doc.layers()[2].props.clone();
    props.blend = BlendMode::Screen;
    props.opacity = 0.8;
    props.clip = true;
    doc.set_layer_props(2, props, false);
    doc.add_layer();
    doc.move_layer(true); // out of the group, on top
    line(&mut doc, &BrushPreset::Aerografo.settings(), [20, 160, 90], false, (20.0, 20.0), (170.0, 50.0));
    let mut props = doc.layers()[3].props.clone();
    props.visible = false;
    props.alpha_lock = true;
    doc.set_layer_props(3, props, false);

    let mut file = Vec::new();
    doc.write_psd(&mut file).unwrap();
    let loaded = read_psd(&file).expect("our own file reads back");
    assert_eq!((loaded.width, loaded.height), (doc.width, doc.height));
    // The paper travels as a filled layer and is taken back as the paper.
    assert_eq!(loaded.paper, [240, 230, 210]);
    let names: Vec<&str> = loaded.layers().iter().map(|l| l.props.name.as_str()).collect();
    assert_eq!(names, ["Capa 1", "Capa 2", "Capa 3", "Capa 4"]);
    assert_eq!(loaded.groups().len(), 1);
    let group = &loaded.groups()[0];
    assert_eq!((group.name.as_str(), group.blend, group.visible), ("Color ñ", BlendMode::Multiply, true));
    assert!((group.opacity - 0.6).abs() < 0.003);
    let member: Vec<bool> = loaded.layers().iter().map(|l| l.group == group.id).collect();
    assert_eq!(member, [false, true, true, false]);
    let top = &loaded.layers()[2].props;
    assert_eq!((top.blend, top.clip), (BlendMode::Screen, true));
    assert!((top.opacity - 0.8).abs() < 0.003);
    let hidden = &loaded.layers()[3].props;
    assert!(!hidden.visible && hidden.alpha_lock);
    // The picture is the same to within 8-bit rounding.
    let (before, after) = (doc.render_rgba8(doc.bounds()), loaded.render_rgba8(loaded.bounds()));
    let worst = before.iter().zip(&after).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
    assert!(worst <= 2, "largest difference {worst}");

    // Damaged files are refused, never a crash.
    assert!(read_psd(b"8BPS").is_err());
    assert!(read_psd(b"not a psd document").is_err());
    for cut in (0..file.len()).step_by(97) {
        let _ = read_psd(&file[..cut]);
    }
}

#[test]
fn shapes_are_drawn_with_clean_edges() {
    let mut doc = Document::new(200, 200);
    // A filled rectangle covers exactly its box.
    assert!(doc.draw_shape(Shape::Rectangle, (20.0, 30.0), (80.0, 70.0), [255, 0, 0], 4.0, true, 1.0));
    assert_eq!(pixel(&doc, 20, 30), [255, 0, 0, 255]);
    assert_eq!(pixel(&doc, 79, 69), [255, 0, 0, 255]);
    assert_eq!(pixel(&doc, 19, 50), [255, 255, 255, 255]);
    assert_eq!(pixel(&doc, 80, 50), [255, 255, 255, 255]);
    // An outlined one is hollow, with a border of the asked thickness.
    doc.draw_shape(Shape::Rectangle, (100.0, 30.0), (180.0, 90.0), [0, 0, 255], 6.0, false, 1.0);
    assert_eq!(pixel(&doc, 100, 60), [0, 0, 255, 255], "on the border");
    assert_eq!(pixel(&doc, 140, 60), [255, 255, 255, 255], "hollow inside");
    assert_eq!(pixel(&doc, 104, 60), [255, 255, 255, 255], "three pixels in, past the border");
    assert_eq!(pixel(&doc, 96, 60), [255, 255, 255, 255], "three pixels out, past the border");
    // A filled ellipse reaches its box at the middle of each side, not the corners.
    doc.draw_shape(Shape::Ellipse, (20.0, 110.0), (120.0, 170.0), [0, 0, 0], 1.0, true, 1.0);
    assert_eq!(pixel(&doc, 70, 140), [0, 0, 0, 255]);
    assert_eq!(pixel(&doc, 22, 140), [0, 0, 0, 255]);
    assert_eq!(pixel(&doc, 70, 112), [0, 0, 0, 255]);
    assert_eq!(pixel(&doc, 23, 113), [255, 255, 255, 255], "the corner of the box is empty");
    // A line has the asked thickness and round ends.
    doc.draw_shape(Shape::Line, (140.0, 120.0), (180.0, 160.0), [0, 128, 0], 8.0, false, 1.0);
    assert_eq!(pixel(&doc, 160, 140), [0, 128, 0, 255]);
    assert_eq!(pixel(&doc, 170, 130), [255, 255, 255, 255], "well off the line");
    // Each shape is one undo step, and half opacity is half strength.
    for _ in 0..4 {
        assert!(doc.undo());
    }
    assert!(!doc.can_undo());
    doc.draw_shape(Shape::Rectangle, (20.0, 30.0), (80.0, 70.0), [0, 0, 0], 1.0, true, 0.5);
    let half = pixel(&doc, 50, 50);
    assert!((126..=129).contains(&half[0]), "{half:?}");
    // It keeps to the selection, and off the canvas nothing is drawn.
    doc.select_polygon(&rect_points(0.0, 0.0, 100.0, 200.0));
    doc.draw_shape(Shape::Line, (20.0, 150.0), (180.0, 150.0), [255, 0, 0], 10.0, false, 1.0);
    assert_eq!(pixel(&doc, 50, 150), [255, 0, 0, 255]);
    assert_eq!(pixel(&doc, 150, 150), [255, 255, 255, 255]);
    assert!(!doc.draw_shape(Shape::Ellipse, (500.0, 500.0), (600.0, 600.0), [0, 0, 0], 2.0, true, 1.0));
}

#[test]
fn text_is_drawn_in_the_bundled_font() {
    let font = TextFont::builtin();
    let (width, height, rgba) = render_text(&font, "Hola", 40.0, [200, 30, 60]).expect("text with letters");
    assert_eq!(rgba.len(), width * height * 4);
    assert!((60..140).contains(&width) && (25..50).contains(&height), "{width} x {height}");
    assert!(rgba.chunks(4).any(|px| px[3] == 255), "solid ink somewhere");
    assert!(rgba.chunks(4).all(|px| px[..3] == [200, 30, 60]), "one colour throughout");
    // The margin around it is empty.
    assert!(rgba.chunks(4).take(width).all(|px| px[3] == 0));
    // Twice the size is about twice as big; two lines are about twice as tall.
    let (big, _, _) = render_text(&font, "Hola", 80.0, [0, 0, 0]).unwrap();
    assert!((big as f32 / width as f32 - 2.0).abs() < 0.15);
    let (_, tall, _) = render_text(&font, "Hola\nHola", 40.0, [0, 0, 0]).unwrap();
    assert!(tall > height * 2 - 4 && tall < height * 3);
    // Nothing to draw.
    assert!(render_text(&font, "", 40.0, [0, 0, 0]).is_none());
    assert!(render_text(&font, "   \n ", 40.0, [0, 0, 0]).is_none());
    assert!(TextFont::from_bytes("x", b"not a font".to_vec(), 0).is_none());
    // The bundled font says what it is called.
    assert_eq!(font_names(TextFont::builtin_data()), ["Ubuntu Light"]);
    assert!(font_names(b"not a font").is_empty());
    // It goes onto the canvas as a layer of its own, in one undo step.
    let mut doc = Document::new(300, 120);
    doc.add_image_layer("Hola", width, height, &rgba, 20, 30);
    assert_eq!(doc.layers().len(), 2);
    assert_ne!(doc.render_rgba8(doc.bounds()), Document::new(300, 120).render_rgba8(IRect::new(0, 0, 300, 120)));
    doc.undo();
    assert_eq!(doc.layers().len(), 1);
}

#[test]
fn the_canvas_can_be_resized_cropped_scaled_and_flipped() {
    // A red block at the left of a 200 x 100 canvas, on two layers with a group.
    let mut doc = Document::new(200, 100);
    doc.draw_shape(Shape::Rectangle, (10.0, 20.0), (60.0, 70.0), [255, 0, 0], 1.0, true, 1.0);
    doc.add_layer();
    doc.draw_shape(Shape::Rectangle, (150.0, 80.0), (190.0, 95.0), [0, 0, 255], 1.0, true, 1.0);
    let id = doc.group_active_layer().unwrap();
    let original = doc.render_rgba8(doc.bounds());

    // More room on every side: the picture moves with the offset.
    assert!(doc.resize_canvas(300, 160, 50, 30));
    assert_eq!((doc.width, doc.height), (300, 160));
    assert_eq!(pixel(&doc, 60, 50), [255, 0, 0, 255]);
    assert_eq!(pixel(&doc, 59, 50), [255, 255, 255, 255]);
    assert_eq!(pixel(&doc, 239, 124), [0, 0, 255, 255]);
    assert_eq!(doc.layers()[1].group, id, "groups survive");
    assert!(!doc.resize_canvas(300, 160, 0, 0), "nothing to do");
    doc.undo();
    assert_eq!((doc.width, doc.height), (200, 100));
    assert_eq!(doc.render_rgba8(doc.bounds()), original);

    // Cropping to a selection keeps what is inside its box.
    doc.select_polygon(&rect_points(10.0, 20.0, 110.0, 70.0));
    assert!(doc.crop_to_selection());
    assert_eq!((doc.width, doc.height), (100, 50));
    assert!(doc.selection().is_none());
    assert_eq!(pixel(&doc, 0, 0), [255, 0, 0, 255]);
    assert_eq!(pixel(&doc, 49, 49), [255, 0, 0, 255]);
    assert_eq!(pixel(&doc, 50, 25), [255, 255, 255, 255]);
    doc.undo();
    assert_eq!(doc.selection().unwrap().bounds, IRect::new(10, 20, 110, 70), "undo brings the selection back");
    doc.deselect();
    assert!(!doc.crop_to_selection());

    // Half size: everything is half as big and in the same place.
    assert!(doc.scale_image(100, 50));
    assert_eq!((doc.width, doc.height), (100, 50));
    assert_eq!(pixel(&doc, 15, 20), [255, 0, 0, 255]);
    assert_eq!(pixel(&doc, 3, 20), [255, 255, 255, 255]);
    assert_eq!(pixel(&doc, 85, 43), [0, 0, 255, 255]);
    // Back up to full size: solid areas stay solid, edges may soften.
    assert!(doc.scale_image(200, 100));
    assert_eq!(pixel(&doc, 35, 45), [255, 0, 0, 255]);
    assert_eq!(pixel(&doc, 170, 88), [0, 0, 255, 255]);
    assert_eq!(pixel(&doc, 100, 10), [255, 255, 255, 255]);
    doc.undo();
    doc.undo();
    assert_eq!(doc.render_rgba8(doc.bounds()), original);

    // Turned over left to right, then top to bottom; twice is as before.
    doc.flip_canvas(true);
    assert_eq!(pixel(&doc, 189, 20), [255, 0, 0, 255]);
    assert_eq!(pixel(&doc, 10, 80), [0, 0, 255, 255]);
    assert_eq!(pixel(&doc, 10, 20), [255, 255, 255, 255]);
    doc.flip_canvas(false);
    assert_eq!(pixel(&doc, 189, 79), [255, 0, 0, 255]);
    doc.flip_canvas(false);
    doc.flip_canvas(true);
    assert_eq!(doc.render_rgba8(doc.bounds()), original);

    // A project saved after a resize reads back at the new size.
    doc.resize_canvas(120, 90, -5, -5);
    let mut file = Vec::new();
    doc.write_to(&mut file).unwrap();
    let loaded = Document::read_from(&mut file.as_slice()).unwrap();
    assert_eq!((loaded.width, loaded.height), (120, 90));
    assert_eq!(loaded.render_rgba8(loaded.bounds()), doc.render_rgba8(doc.bounds()));
}

#[test]
fn symmetry_lines_can_stand_anywhere_and_cross() {
    // An upright line off-centre.
    let mut doc = Document::new(200, 120);
    doc.symmetry = Symmetry { vertical: Some(60.0), horizontal: None };
    line(&mut doc, &hard_brush(8.0), [0, 0, 0], false, (20.0, 30.0), (40.0, 50.0));
    assert_eq!(pixel(&doc, 20, 30), [0, 0, 0, 255]);
    assert_eq!(pixel(&doc, 99, 30), [0, 0, 0, 255], "mirrored across x = 60");
    assert_eq!(pixel(&doc, 179, 30), [255, 255, 255, 255], "not across the centre of the canvas");
    assert_eq!(pixel(&doc, 20, 89), [255, 255, 255, 255], "and not top to bottom");

    // A level line.
    let mut doc = Document::new(200, 120);
    doc.symmetry = Symmetry { vertical: None, horizontal: Some(40.0) };
    line(&mut doc, &hard_brush(8.0), [0, 0, 0], false, (20.0, 10.0), (60.0, 20.0));
    assert_eq!(pixel(&doc, 20, 69), [0, 0, 0, 255], "mirrored across y = 40");
    assert_eq!(pixel(&doc, 60, 59), [0, 0, 0, 255]);
    assert_eq!(pixel(&doc, 179, 10), [255, 255, 255, 255]);

    // Both: four copies, one undo step.
    let mut doc = Document::new(200, 120);
    doc.symmetry = Symmetry { vertical: Some(100.0), horizontal: Some(60.0) };
    line(&mut doc, &hard_brush(8.0), [0, 0, 0], false, (30.0, 20.0), (50.0, 30.0));
    for (x, y) in [(30, 20), (169, 20), (30, 99), (169, 99)] {
        assert_eq!(pixel(&doc, x, y), [0, 0, 0, 255], "copy at ({x}, {y})");
    }
    doc.undo();
    assert!(!doc.can_undo());

    // A shaped tip is mirrored too, not just moved: a slanted flat tip leans
    // the other way on the far side of each line.
    let mut doc = Document::new(200, 200);
    doc.symmetry = Symmetry { vertical: Some(100.0), horizontal: Some(100.0) };
    let flat = BrushSettings { roundness: 0.15, angle: 45.0, ..hard_brush(40.0) };
    doc.begin_stroke(&flat, [0, 0, 0], false, StrokePoint::new(50.0, 50.0, 1.0));
    doc.end_stroke();
    let dark = |x: i32, y: i32| pixel(&doc, x, y)[0] < 128;
    // The original leans one way through (50, 50): `rise` is how far up or
    // down it has gone ten pixels to the right.
    let rise = if dark(60, 60) { 10 } else { -10 };
    assert!(dark(60, 50 + rise) && !dark(60, 50 - rise), "the tip is slanted");
    assert!(dark(140, 50 + rise) && !dark(160, 50 + rise), "left-right copy leans the other way");
    assert!(dark(60, 150 - rise) && !dark(60, 150 + rise), "top-bottom copy");
    assert!(dark(140, 150 - rise) && !dark(160, 150 - rise), "copy across both");
}

#[test]
fn layers_and_groups_can_be_dropped_anywhere_in_the_stack() {
    // Bottom to top: Capa 1, Capa 2, Capa 3, then two more.
    let mut doc = three_layers();
    doc.add_layer();
    doc.add_layer();
    let order = |doc: &Document| -> Vec<String> {
        doc.layers().iter().map(|l| format!("{}{}", &l.props.name[5..], if l.group != 0 { "g" } else { "" })).collect()
    };
    assert_eq!(order(&doc), ["1", "2", "3", "4", "5"]);
    let before = doc.render_rgba8(doc.bounds());

    // Capa 5 dropped at the bottom; Capa 1 (now second) dropped at the top.
    assert!(doc.place_layer(4, 0, 0));
    assert_eq!(order(&doc), ["5", "1", "2", "3", "4"]);
    assert_eq!(doc.active().props.name, "Capa 5", "the active layer is followed");
    assert!(doc.place_layer(1, 5, 0));
    assert_eq!(order(&doc), ["5", "2", "3", "4", "1"]);
    // Dropping a layer where it already is changes nothing.
    assert!(!doc.place_layer(2, 2, 0));
    assert!(!doc.place_layer(2, 3, 0));
    doc.undo();
    doc.undo();
    assert_eq!(order(&doc), ["1", "2", "3", "4", "5"]);
    assert_eq!(doc.render_rgba8(doc.bounds()), before);

    // A group around Capa 2; Capa 5 dropped into it, above Capa 2.
    doc.set_active_layer(1);
    let id = doc.group_active_layer().unwrap();
    assert!(doc.place_layer(4, 2, id));
    assert_eq!(order(&doc), ["1", "2g", "5g", "3", "4"]);
    // Capa 4 dropped between the two, taking the group too.
    assert!(doc.place_layer(4, 2, id));
    assert_eq!(order(&doc), ["1", "2g", "4g", "5g", "3"]);
    // Loose in the middle of the group would split it: refused.
    assert!(!doc.place_layer(4, 2, 0));
    // Into the group from far away is refused too: not next to its layers.
    assert!(!doc.place_layer(2, 0, id));
    assert_eq!(order(&doc), ["1", "2g", "4g", "5g", "3"]);
    // Out of the group in place, by dropping it at the group's edge with no group.
    assert!(doc.place_layer(3, 4, 0));
    assert_eq!(order(&doc), ["1", "2g", "4g", "5", "3"]);
    // A group that does not exist is refused.
    assert!(!doc.place_layer(0, 5, 999_999));

    // The whole group dropped at the top, then at the bottom.
    assert!(doc.place_group(id, 5, 0));
    assert_eq!(order(&doc), ["1", "5", "3", "2g", "4g"]);
    assert!(doc.place_group(id, 0, 0));
    assert_eq!(order(&doc), ["2g", "4g", "1", "5", "3"]);
    assert!(!doc.place_group(id, 1, 0), "inside itself is no move");
    assert!(!doc.place_group(id, 2, 0), "just above itself is no move");
    // A second group; the first may not land inside it.
    doc.set_active_layer(3);
    let other = doc.group_active_layer().unwrap();
    assert!(doc.place_layer(4, 4, other));
    assert_eq!(order(&doc), ["2g", "4g", "1", "5g", "3g"]);
    assert!(!doc.place_group(id, 4, 0));
    assert!(doc.place_group(id, 5, 0));
    assert_eq!(order(&doc), ["1", "5g", "3g", "2g", "4g"]);
    // Dropping a group's last layer elsewhere removes the group.
    assert!(doc.place_layer(1, 0, 0));
    assert!(doc.place_layer(2, 0, 0));
    assert!(doc.group(other).is_none());
    assert_eq!(doc.groups().len(), 1);
}

/// A text layer the way the application makes one: drawn in the bundled font.
fn written(content: &str, size: f32, x: i32, y: i32) -> (TextSpec, usize, usize, Vec<u8>) {
    let spec = TextSpec { content: content.into(), font: "Ubuntu Light".into(), size, color: [0, 0, 0], x, y };
    let (w, h, rgba) = render_text(&TextFont::builtin(), content, size, spec.color).unwrap_or((0, 0, Vec::new()));
    (spec, w, h, rgba)
}

#[test]
fn text_layers_stay_text_until_turned_into_pictures() {
    let mut doc = Document::new(400, 200);
    let ink = |doc: &Document| doc.render_rgba8(doc.bounds()).chunks(4).filter(|px| px[0] < 128).count();
    let (spec, w, h, rgba) = written("Hola", 40.0, 20, 30);
    doc.add_text_layer(spec.clone(), w, h, &rgba);
    assert_eq!(doc.layers().len(), 2);
    assert!(doc.active_is_text());
    assert_eq!(doc.active().props.name, "Hola");
    assert_eq!(doc.active().text.as_ref(), Some(&spec));
    let small = ink(&doc);
    assert!(small > 100);

    // It cannot be painted on, filled, erased, cleared or turned over.
    let before = doc.render_rgba8(doc.bounds());
    line(&mut doc, &hard_brush(30.0), [255, 0, 0], false, (10.0, 10.0), (390.0, 190.0));
    line(&mut doc, &hard_brush(30.0), [0, 0, 0], true, (10.0, 50.0), (390.0, 50.0));
    assert!(!doc.flood_fill(300, 150, [0, 0, 255], 0.1, true));
    assert!(!doc.draw_shape(Shape::Rectangle, (10.0, 10.0), (90.0, 90.0), [0, 255, 0], 2.0, true, 1.0));
    doc.clear_active_layer();
    doc.flip(true);
    assert!(doc.begin_transform().is_none());
    assert_eq!(doc.render_rgba8(doc.bounds()), before);
    assert_eq!(doc.layers().len(), 2);

    // Rewriting it, bigger and elsewhere: several changes, one undo step.
    for (content, size) in [("Hola K", 40.0), ("Hola Ky", 60.0), ("Hola Kyo", 80.0)] {
        let (spec, w, h, rgba) = written(content, size, 60, 90);
        assert!(doc.update_text_layer(1, spec, w, h, &rgba));
    }
    assert_eq!(doc.active().props.name, "Hola Kyo", "a name taken from the text follows it");
    assert!(ink(&doc) > small * 3);
    assert_eq!(pixel(&doc, 25, 35)[3], 255);
    assert_eq!(doc.layers()[1].pixel(40, 50)[3], 0, "nothing is left where it used to be");
    doc.undo();
    assert_eq!(doc.render_rgba8(doc.bounds()), before);
    assert_eq!(doc.active().text.as_ref(), Some(&spec));
    doc.redo();
    assert_eq!(doc.active().text.as_ref().unwrap().content, "Hola Kyo");
    // Closing the run of changes makes the next one a step of its own.
    doc.end_text_edit();
    let (bigger, w, h, rgba) = written("Hola Kyo", 90.0, 60, 90);
    doc.update_text_layer(1, bigger, w, h, &rgba);
    doc.undo();
    assert_eq!(doc.active().text.as_ref().unwrap().size, 80.0);

    // Moved as a layer, it remembers where it went; undo brings both back.
    doc.begin_layer_move();
    doc.move_layer_to(15, -20);
    doc.end_stroke();
    let moved = doc.active().text.clone().unwrap();
    assert_eq!((moved.x, moved.y), (75, 70));
    doc.undo();
    assert_eq!((doc.active().text.as_ref().unwrap().x, doc.active().text.as_ref().unwrap().y), (60, 90));
    doc.redo();

    // Saved and read back, it is still text.
    let mut file = Vec::new();
    doc.write_to(&mut file).unwrap();
    let loaded = Document::read_from(&mut file.as_slice()).unwrap();
    assert_eq!(loaded.layers()[1].text.as_ref(), Some(&moved));
    assert!(loaded.layers()[0].text.is_none());
    assert_eq!(loaded.render_rgba8(loaded.bounds()), doc.render_rgba8(doc.bounds()));
    for cut in file.len() - 40..file.len() {
        let _ = Document::read_from(&mut &file[..cut]);
    }
    // More room around the canvas moves it along; turning the canvas over
    // makes it a picture.
    doc.resize_canvas(500, 300, 50, 40);
    assert_eq!(doc.active().text.as_ref().unwrap().x, 125);
    doc.flip_canvas(true);
    assert!(!doc.active_is_text());
    doc.undo();
    assert!(doc.active_is_text());

    // Turned into a picture it can be painted on, and that can be undone.
    assert!(doc.rasterize_text(1));
    assert!(!doc.active_is_text());
    assert!(!doc.rasterize_text(1));
    let before = ink(&doc);
    line(&mut doc, &hard_brush(10.0), [0, 0, 0], false, (10.0, 10.0), (200.0, 10.0));
    assert!(ink(&doc) > before);
    doc.undo();
    doc.undo();
    assert!(doc.active_is_text());

    // Merging onto text makes a picture of it.
    doc.add_layer();
    line(&mut doc, &hard_brush(10.0), [0, 0, 0], false, (10.0, 10.0), (200.0, 10.0));
    assert!(doc.merge_down());
    assert!(!doc.active_is_text());
}

#[test]
fn a_layer_mask_hides_without_erasing() {
    // A red block; under it, on another layer, a blue one.
    let mut doc = Document::new(200, 100);
    doc.draw_shape(Shape::Rectangle, (0.0, 0.0), (200.0, 100.0), [0, 0, 255], 1.0, true, 1.0);
    doc.add_layer();
    doc.draw_shape(Shape::Rectangle, (20.0, 20.0), (180.0, 80.0), [255, 0, 0], 1.0, true, 1.0);
    let whole = doc.render_rgba8(doc.bounds());
    let red = [255, 0, 0, 255];
    let blue = [0, 0, 255, 255];

    // A fresh mask hides nothing; without it, strokes go to the pixels.
    assert!(doc.add_mask());
    assert!(!doc.add_mask(), "one mask per layer");
    assert_eq!(doc.render_rgba8(doc.bounds()), whole);
    assert!(!doc.is_editing_mask());
    doc.edit_mask = true;
    assert!(doc.is_editing_mask());

    // On the mask the eraser hides: the layer beneath shows through.
    line(&mut doc, &hard_brush(20.0), [0, 0, 0], true, (60.0, 50.0), (140.0, 50.0));
    assert_eq!(pixel(&doc, 100, 50), blue);
    assert_eq!(pixel(&doc, 100, 25), red);
    assert_eq!(doc.layers()[1].pixel(100, 50), doc.layers()[1].pixel(100, 25), "the pixels themselves are untouched");
    // And the brush brings it back, whatever its colour.
    line(&mut doc, &hard_brush(10.0), [0, 255, 0], false, (90.0, 50.0), (110.0, 50.0));
    assert_eq!(pixel(&doc, 100, 50), red);
    assert_eq!(pixel(&doc, 70, 50), blue);
    // Each stroke is an undo step of its own.
    doc.undo();
    assert_eq!(pixel(&doc, 100, 50), blue);
    doc.undo();
    assert_eq!(doc.render_rgba8(doc.bounds()), whole);
    doc.redo();
    assert_eq!(pixel(&doc, 100, 50), blue);

    // Switched off, everything shows; switched on again, it hides again.
    assert!(doc.set_mask_enabled(false));
    assert_eq!(doc.render_rgba8(doc.bounds()), whole);
    assert!(doc.set_mask_enabled(true));
    assert_eq!(pixel(&doc, 100, 50), blue);
    // Turned inside out, only what was hidden shows.
    assert!(doc.invert_mask());
    assert_eq!(pixel(&doc, 100, 50), red);
    assert_eq!(pixel(&doc, 100, 25), blue);
    assert!(doc.invert_mask());
    assert_eq!(pixel(&doc, 100, 50), blue);
    assert_eq!(pixel(&doc, 100, 25), red);

    // With the mask not chosen, strokes paint the layer; the mask still hides.
    doc.edit_mask = false;
    line(&mut doc, &hard_brush(10.0), [0, 255, 0], false, (30.0, 30.0), (170.0, 70.0));
    assert_eq!(pixel(&doc, 30, 30), [0, 255, 0, 255]);
    assert_eq!(pixel(&doc, 100, 50), blue, "painted, but hidden");
    doc.undo();

    // It moves with its layer, as one undo step.
    doc.begin_layer_move();
    doc.move_layer_to(0, 20);
    doc.end_stroke();
    assert_eq!(pixel(&doc, 100, 70), blue, "the hidden band went down with the layer");
    assert_eq!(pixel(&doc, 100, 50), red);
    doc.undo();
    assert_eq!(pixel(&doc, 100, 50), blue);
    assert_eq!(pixel(&doc, 100, 70), red);
    // A masked layer is not reshaped or turned over, which would leave the mask behind.
    assert!(doc.begin_transform().is_none());
    let before = doc.render_rgba8(doc.bounds());
    doc.flip(true);
    assert_eq!(doc.render_rgba8(doc.bounds()), before);

    // Saved and read back, the mask is still a mask.
    let mut file = Vec::new();
    doc.write_to(&mut file).unwrap();
    let loaded = Document::read_from(&mut file.as_slice()).unwrap();
    assert!(loaded.layers()[1].mask.is_some() && loaded.layers()[0].mask.is_none());
    assert_eq!(loaded.render_rgba8(loaded.bounds()), before);
    for cut in file.len() - 60..file.len() {
        let _ = Document::read_from(&mut &file[..cut]);
    }
    // A .psd file carries the layer as it shows.
    let mut psd = Vec::new();
    doc.write_psd(&mut psd).unwrap();
    let from_psd = read_psd(&psd).unwrap();
    assert_eq!(from_psd.render_rgba8(from_psd.bounds()), before);
    // The canvas resized and turned over takes the mask along.
    doc.resize_canvas(240, 120, 20, 10);
    assert_eq!(pixel(&doc, 120, 60), blue);
    assert_eq!(pixel(&doc, 120, 35), red);
    doc.flip_canvas(false);
    assert_eq!(pixel(&doc, 120, 59), blue);
    doc.undo();
    doc.undo();

    // Applied, the hidden part is erased for good and the mask goes.
    assert!(doc.apply_mask());
    assert!(doc.active().mask.is_none());
    assert_eq!(doc.render_rgba8(doc.bounds()), before);
    assert_eq!(doc.layers()[1].pixel(100, 50)[3], 0);
    assert!(!doc.apply_mask() && !doc.invert_mask() && !doc.remove_mask());
    doc.undo();
    // Removed, everything shows again.
    assert!(doc.remove_mask());
    assert_eq!(doc.render_rgba8(doc.bounds()), whole);
    doc.undo();
    // Merged down, the mask is worked in.
    assert!(doc.merge_down());
    assert_eq!(doc.layers().len(), 1);
    assert_eq!(doc.render_rgba8(doc.bounds()), before);
}

#[test]
fn a_mask_can_start_from_the_selection() {
    let mut doc = Document::new(300, 200);
    doc.draw_shape(Shape::Rectangle, (0.0, 0.0), (300.0, 200.0), [255, 0, 0], 1.0, true, 1.0);
    let circle: Vec<(f32, f32)> = (0..64)
        .map(|i| {
            let a = i as f32 / 64.0 * std::f32::consts::TAU;
            (150.0 + 60.0 * a.cos(), 100.0 + 60.0 * a.sin())
        })
        .collect();
    doc.select_polygon(&circle);
    assert!(doc.add_mask());
    doc.deselect();
    assert_eq!(pixel(&doc, 150, 100), [255, 0, 0, 255], "inside the selection shows");
    assert_eq!(pixel(&doc, 20, 20), [255, 255, 255, 255], "outside is hidden");
    assert_eq!(pixel(&doc, 280, 190), [255, 255, 255, 255]);
    // Somewhere along the rim a pixel is partly shown: the edge is smooth.
    let rim: Vec<u8> = (190..215).map(|x| pixel(&doc, x, 130)[1]).collect();
    assert!(rim.iter().any(|&green| green > 20 && green < 235), "{rim:?}");
    // Clipped layers follow what the mask leaves showing.
    doc.add_layer();
    doc.draw_shape(Shape::Rectangle, (0.0, 0.0), (300.0, 200.0), [0, 0, 255], 1.0, true, 1.0);
    let mut props = doc.active().props.clone();
    props.clip = true;
    doc.set_layer_props(1, props, false);
    assert_eq!(pixel(&doc, 150, 100), [0, 0, 255, 255]);
    assert_eq!(pixel(&doc, 20, 20), [255, 255, 255, 255]);
    // Text layers can be masked too, though not painted on.
    let (spec, w, h, rgba) = written("Hola", 60.0, 100, 70);
    doc.add_text_layer(spec, w, h, &rgba);
    assert!(doc.add_mask());
    doc.edit_mask = true;
    let before = doc.render_rgba8(doc.bounds());
    line(&mut doc, &hard_brush(80.0), [0, 0, 0], true, (90.0, 100.0), (260.0, 100.0));
    assert_ne!(doc.render_rgba8(doc.bounds()), before, "the eraser hid the text");
    assert!(doc.active_is_text());
}

#[test]
fn fills_can_go_by_the_reference_layers_alone() {
    // Bottom: a splash of yellow. Middle: the layer to colour. Top: line art,
    // a closed box.
    let mut doc = Document::new(200, 200);
    doc.draw_shape(Shape::Ellipse, (60.0, 60.0), (120.0, 120.0), [255, 255, 0], 1.0, true, 1.0);
    doc.add_layer();
    doc.add_layer();
    doc.draw_shape(Shape::Rectangle, (40.0, 40.0), (160.0, 160.0), [0, 0, 0], 6.0, false, 1.0);
    let mut props = doc.active().props.clone();
    props.reference = true;
    doc.set_layer_props(2, props, false);
    assert!(doc.has_reference_layers());
    doc.set_active_layer(1);

    // Going by every layer, the fill stops at the yellow as well as at the lines.
    assert!(doc.flood_fill_from(150, 150, [255, 0, 0], 0.1, FillSource::All));
    assert_eq!(doc.layers()[1].pixel(150, 150)[3], 32768);
    assert_eq!(doc.layers()[1].pixel(90, 90)[3], 0, "the yellow kept the fill out");
    doc.undo();
    // Going by the line art alone, it fills the whole box, on the layer in hand.
    assert!(doc.flood_fill_from(150, 150, [255, 0, 0], 0.1, FillSource::Reference));
    assert_eq!(doc.layers()[1].pixel(150, 150)[3], 32768);
    assert_eq!(doc.layers()[1].pixel(90, 90)[3], 32768, "the yellow is ignored");
    assert_eq!(doc.layers()[1].pixel(20, 20)[3], 0, "outside the lines stays empty");
    assert_eq!(doc.layers()[2].pixel(100, 100)[3], 0, "the line art itself is untouched");
    assert_eq!(pixel(&doc, 40, 100), [0, 0, 0, 255], "and still on top");
    // Filling again recolours the same area: what is already there does not count.
    assert!(doc.flood_fill_from(100, 100, [0, 0, 255], 0.1, FillSource::Reference));
    assert_eq!(pixel(&doc, 150, 150), [0, 0, 255, 255]);
    assert_eq!(pixel(&doc, 90, 90), [0, 0, 255, 255]);
    // Going by the layer in hand, the whole of the earlier fill is one area.
    doc.undo();
    assert!(doc.flood_fill_from(100, 100, [0, 255, 0], 0.1, FillSource::Layer));
    assert_eq!(pixel(&doc, 150, 150), [0, 255, 0, 255]);

    // The magic wand goes by them too.
    doc.select_similar_from(100, 100, 0.1, FillSource::Reference, true, SelectMode::Replace);
    let selection = doc.selection().unwrap();
    assert_eq!((selection.coverage(90, 90), selection.coverage(150, 150), selection.coverage(20, 20)), (255, 255, 0));
    doc.deselect();

    // The mark is saved with the project.
    let mut file = Vec::new();
    doc.write_to(&mut file).unwrap();
    let loaded = Document::read_from(&mut file.as_slice()).unwrap();
    let marks: Vec<bool> = loaded.layers().iter().map(|l| l.props.reference).collect();
    assert_eq!(marks, [false, false, true]);

    // With no layer marked, asking for the reference goes by everything.
    let mut props = doc.layers()[2].props.clone();
    props.reference = false;
    doc.set_layer_props(2, props, false);
    assert!(!doc.has_reference_layers());
    doc.set_active_layer(1);
    doc.clear_active_layer();
    assert!(doc.flood_fill_from(150, 150, [255, 0, 0], 0.1, FillSource::Reference));
    assert_eq!(doc.layers()[1].pixel(90, 90)[3], 0, "the yellow counts again");
}

/// Five layers, bottom to top, each a block of its own colour side by side.
fn five_layers() -> Document {
    let mut doc = Document::new(250, 50);
    let colors = [[0, 0, 0], [255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 0]];
    for (i, color) in colors.into_iter().enumerate() {
        if i > 0 {
            doc.add_layer();
        }
        let x = 10.0 + 50.0 * i as f32;
        doc.draw_shape(Shape::Rectangle, (x, 10.0), (x + 30.0, 40.0), color, 1.0, true, 1.0);
    }
    doc
}

/// The stack as text, bottom first: each layer's number, then the names of
/// the groups it is in, outermost first.
fn nesting(doc: &Document) -> Vec<String> {
    doc.layers()
        .iter()
        .map(|layer| {
            let mut chain = doc.group_chain(layer.group);
            chain.reverse();
            let groups: Vec<&str> = chain.iter().map(|id| doc.group(*id).unwrap().name.as_str()).collect();
            format!("{}{}{}", &layer.props.name[5..], if groups.is_empty() { "" } else { ":" }, groups.join("/"))
        })
        .collect()
}

fn rename_group(doc: &mut Document, id: u64, name: &str) {
    let mut group = doc.group(id).unwrap().clone();
    group.name = name.into();
    doc.set_group(group, false);
}

#[test]
fn groups_can_hold_other_groups() {
    let mut doc = five_layers();
    let whole = doc.render_rgba8(doc.bounds());
    // Group A around layer 2; layer 3 steps down into it; then B around 3, inside A.
    doc.set_active_layer(1);
    let a = doc.group_active_layer().unwrap();
    rename_group(&mut doc, a, "A");
    doc.set_active_layer(2);
    assert!(doc.move_layer(false));
    let b = doc.group_active_layer().unwrap();
    rename_group(&mut doc, b, "B");
    assert_eq!(nesting(&doc), ["1", "2:A", "3:A/B", "4", "5"]);
    assert_eq!(doc.group(b).unwrap().parent, a);
    assert_eq!((doc.group_depth(a), doc.group_depth(b)), (1, 2));
    assert_eq!((doc.group_range(a), doc.group_range(b)), (Some((1, 2)), Some((2, 2))));
    assert!(doc.group_within(b, a) && !doc.group_within(a, b));
    assert_eq!(doc.render_rgba8(doc.bounds()), whole, "grouping changes nothing on the canvas");

    // Hiding the outer group hides what is in the inner one too.
    let mut group = doc.group(a).unwrap().clone();
    group.visible = false;
    doc.set_group(group.clone(), false);
    assert_eq!(pixel(&doc, 75, 25), [255, 255, 255, 255]);
    assert_eq!(pixel(&doc, 125, 25), [255, 255, 255, 255]);
    assert_eq!(pixel(&doc, 175, 25), [0, 0, 255, 255]);
    // Opacities multiply down the nesting: half of a half is a quarter.
    group.visible = true;
    group.opacity = 0.5;
    doc.set_group(group, false);
    let mut inner = doc.group(b).unwrap().clone();
    inner.opacity = 0.5;
    doc.set_group(inner, false);
    let half = pixel(&doc, 75, 25);
    let quarter = pixel(&doc, 125, 25);
    assert!((126..=129).contains(&half[1]), "{half:?}");
    assert!((190..=193).contains(&quarter[0]) && quarter[1] == 255, "{quarter:?}");
    doc.undo();
    doc.undo();
    doc.undo();
    assert_eq!(doc.render_rgba8(doc.bounds()), whole);

    // Stepping a layer down goes in one level at a time, and out the same way.
    doc.set_active_layer(3);
    assert!(doc.move_layer(false));
    assert_eq!(nesting(&doc), ["1", "2:A", "3:A/B", "4:A", "5"], "into the outer group first");
    assert!(doc.move_layer(false));
    assert_eq!(nesting(&doc), ["1", "2:A", "3:A/B", "4:A/B", "5"], "then into the inner one");
    assert!(doc.move_layer(false));
    assert_eq!(nesting(&doc), ["1", "2:A", "4:A/B", "3:A/B", "5"], "then past the layer in it");
    assert!(doc.move_layer(false));
    assert_eq!(nesting(&doc), ["1", "2:A", "4:A", "3:A/B", "5"], "out of the inner group at its edge");
    assert!(doc.move_layer(false));
    assert_eq!(nesting(&doc), ["1", "4:A", "2:A", "3:A/B", "5"]);
    assert!(doc.move_layer(false));
    assert_eq!(nesting(&doc), ["1", "4", "2:A", "3:A/B", "5"], "and out of the outer one");
    for _ in 0..6 {
        doc.undo();
    }
    assert_eq!(nesting(&doc), ["1", "2:A", "3:A/B", "4", "5"]);

    // A group moves with everything in it: A up past layer 4.
    assert!(doc.move_group(a, true));
    assert_eq!(nesting(&doc), ["1", "4", "2:A", "3:A/B", "5"]);
    // B, at the top edge of A, steps out of it; then past the layer above.
    assert!(doc.move_group(b, true));
    assert_eq!(nesting(&doc), ["1", "4", "2:A", "3:B", "5"]);
    assert_eq!(doc.group(b).unwrap().parent, 0);
    assert!(doc.move_group(b, true));
    assert_eq!(nesting(&doc), ["1", "4", "2:A", "5", "3:B"]);
    // Dropped back inside A, under layer 2.
    assert!(doc.place_group(b, 2, a));
    assert_eq!(nesting(&doc), ["1", "4", "3:A/B", "2:A", "5"]);
    // A group cannot go inside itself, nor inside a group that is in it.
    assert!(!doc.place_group(a, 3, b));
    assert!(!doc.place_group(a, 3, a));
    // Nor may it land where it would cut another group in two.
    doc.set_active_layer(4);
    let c = doc.group_active_layer().unwrap();
    rename_group(&mut doc, c, "C");
    assert!(!doc.place_group(c, 3, 0), "between A's layers but not in A");
    assert!(doc.place_group(c, 3, a), "between A's layers, as part of A");
    assert_eq!(nesting(&doc), ["1", "4", "3:A/B", "5:A/C", "2:A"]);

    // Wrapping a group puts a new one around it, in the same place.
    let d = doc.group_group(b).unwrap();
    rename_group(&mut doc, d, "D");
    assert_eq!(nesting(&doc), ["1", "4", "3:A/D/B", "5:A/C", "2:A"]);
    // Dissolving a group in the middle moves what it held up one level.
    assert!(doc.ungroup(d));
    assert_eq!(nesting(&doc), ["1", "4", "3:A/B", "5:A/C", "2:A"]);
    assert!(doc.ungroup(a));
    assert_eq!(nesting(&doc), ["1", "4", "3:B", "5:C", "2"]);
    doc.undo();
    assert_eq!(nesting(&doc), ["1", "4", "3:A/B", "5:A/C", "2:A"]);

    // Deleting the only layer of an inner group removes just that group.
    doc.set_active_layer(2);
    assert!(doc.delete_layer());
    assert!(doc.group(b).is_none() && doc.group(a).is_some());
    assert_eq!(nesting(&doc), ["1", "4", "5:A/C", "2:A"]);
}

#[test]
fn nested_groups_are_saved_with_the_project_and_the_psd() {
    // Three levels: A holds layer 2 and B; B holds layer 3 and C; C holds layer 4.
    let mut doc = five_layers();
    doc.set_active_layer(1);
    let a = doc.group_active_layer().unwrap();
    rename_group(&mut doc, a, "A");
    doc.set_active_layer(2);
    assert!(doc.move_layer(false));
    let b = doc.group_active_layer().unwrap();
    rename_group(&mut doc, b, "B");
    doc.set_active_layer(3);
    assert!(doc.move_layer(false) && doc.move_layer(false));
    let c = doc.group_active_layer().unwrap();
    rename_group(&mut doc, c, "C");
    let layout = ["1", "2:A", "3:A/B", "4:A/B/C", "5"];
    assert_eq!(nesting(&doc), layout);
    let mut group = doc.group(b).unwrap().clone();
    group.blend = BlendMode::Multiply;
    group.opacity = 0.5;
    doc.set_group(group, false);
    let picture = doc.render_rgba8(doc.bounds());

    let mut file = Vec::new();
    doc.write_to(&mut file).unwrap();
    let loaded = Document::read_from(&mut file.as_slice()).unwrap();
    assert_eq!(nesting(&loaded), layout);
    assert_eq!(loaded.groups().len(), 3);
    assert_eq!(loaded.render_rgba8(loaded.bounds()), picture);
    // Cut anywhere inside the nesting, the file is refused or read with flat groups.
    for cut in file.len() - 20..file.len() {
        if let Ok(partial) = Document::read_from(&mut &file[..cut]) {
            assert_eq!(partial.layers().len(), 5);
        }
    }

    let mut psd = Vec::new();
    doc.write_psd(&mut psd).unwrap();
    let from_psd = read_psd(&psd).unwrap();
    assert_eq!(nesting(&from_psd), layout);
    let inner = from_psd.groups().iter().find(|group| group.name == "B").unwrap();
    assert_eq!(inner.blend, BlendMode::Multiply);
    assert!((inner.opacity - 0.5).abs() < 0.01);
    let (ours, theirs) = (pixel(&doc, 125, 25), pixel(&from_psd, 125, 25));
    for channel in 0..3 {
        assert!((ours[channel] as i32 - theirs[channel] as i32).abs() <= 1, "{ours:?} {theirs:?}");
    }
}

#[test]
fn nested_groups_blend_one_inside_another() {
    // Grey at the bottom. Above it, an outer group that multiplies, holding a
    // red layer and an inner group, which screens, holding a blue layer.
    let mut doc = Document::new(100, 50);
    doc.draw_shape(Shape::Rectangle, (0.0, 0.0), (100.0, 50.0), [128, 128, 128], 1.0, true, 1.0);
    doc.add_layer();
    doc.draw_shape(Shape::Rectangle, (0.0, 0.0), (100.0, 50.0), [255, 0, 0], 1.0, true, 1.0);
    let outer = doc.group_active_layer().unwrap();
    doc.add_layer();
    doc.draw_shape(Shape::Rectangle, (0.0, 0.0), (50.0, 50.0), [0, 0, 255], 1.0, true, 1.0);
    let inner = doc.group_active_layer().unwrap();
    assert_eq!(doc.group(inner).unwrap().parent, outer);
    assert_eq!(pixel(&doc, 25, 25), [0, 0, 255, 255], "plain groups: blue covers red");

    let mut group = doc.group(inner).unwrap().clone();
    group.blend = BlendMode::Screen;
    doc.set_group(group, false);
    assert_eq!(pixel(&doc, 25, 25), [255, 0, 255, 255], "blue screened over the red beneath it");
    assert_eq!(pixel(&doc, 75, 25), [255, 0, 0, 255]);
    let mut group = doc.group(outer).unwrap().clone();
    group.blend = BlendMode::Multiply;
    doc.set_group(group.clone(), false);
    // Inside the outer group: red, with magenta where blue screens over it.
    // That whole result then multiplies the grey.
    assert_eq!(pixel(&doc, 25, 25), [128, 0, 128, 255]);
    assert_eq!(pixel(&doc, 75, 25), [128, 0, 0, 255]);
    // The outer group's opacity fades the combined result.
    group.opacity = 0.5;
    doc.set_group(group, false);
    let faded = pixel(&doc, 75, 25);
    assert_eq!(faded[0], 128);
    assert!((62..=66).contains(&faded[1]), "{faded:?}");

    // Saved as a project and as a .psd file, the nesting comes back.
    let picture = doc.render_rgba8(doc.bounds());
    let mut file = Vec::new();
    doc.write_to(&mut file).unwrap();
    let loaded = Document::read_from(&mut file.as_slice()).unwrap();
    assert_eq!(nesting(&loaded), nesting(&doc));
    assert_eq!(loaded.render_rgba8(loaded.bounds()), picture);
    for cut in file.len() - 20..file.len() {
        let _ = Document::read_from(&mut &file[..cut]);
    }
    let mut psd = Vec::new();
    doc.write_psd(&mut psd).unwrap();
    let from_psd = read_psd(&psd).unwrap();
    assert_eq!(nesting(&from_psd), nesting(&doc));
    let parents: Vec<bool> = from_psd.groups().iter().map(|g| g.parent != 0).collect();
    assert_eq!(parents.iter().filter(|nested| **nested).count(), 1);
    let again = from_psd.render_rgba8(from_psd.bounds());
    let worst = picture.iter().zip(&again).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
    assert!(worst <= 2, "largest difference {worst}");
}

/// How far the drawn line strays from the straight line y = 100, at most,
/// between two columns: the lowest and highest painted rows.
fn wobble(doc: &Document, columns: std::ops::Range<i32>) -> f32 {
    let mut worst: f32 = 0.0;
    for x in columns {
        let rows: Vec<i32> = (40..160).filter(|&y| doc.layers()[0].pixel(x, y)[3] > 16_000).collect();
        let (top, bottom) = (*rows.first().expect("the line reaches this column"), *rows.last().unwrap());
        worst = worst.max(((top + bottom + 1) as f32 * 0.5 - 100.0).abs());
    }
    worst
}

/// A shaky line from left to right: waves 6 px either side of y = 100, one
/// every 40 px, fed in steps of `step` pixels.
fn shaky_line(doc: &mut Document, brush: &BrushSettings, step: f32) {
    let height = |x: f32| 100.0 + 6.0 * (x * std::f32::consts::TAU / 40.0).sin();
    doc.begin_stroke(brush, [0, 0, 0], false, StrokePoint::new(20.0, height(20.0), 1.0));
    let mut x = 20.0;
    while x < 380.0 {
        x += step;
        doc.stroke_to(StrokePoint::new(x, height(x), 1.0));
    }
    doc.end_stroke();
}

#[test]
fn smoothing_steadies_a_shaky_line() {
    let raw = hard_brush(4.0);
    let mut doc = Document::new(400, 200);
    shaky_line(&mut doc, &raw, 1.0);
    assert!(wobble(&doc, 60..340) > 5.0, "without smoothing the line shakes as the hand did");

    let smooth = BrushSettings { smoothing: 0.8, ..hard_brush(4.0) };
    let mut doc = Document::new(400, 200);
    shaky_line(&mut doc, &smooth, 1.0);
    let steady = wobble(&doc, 60..340);
    assert!(steady < 2.0, "smoothed, it keeps close to the middle: {steady}");
    // The stroke still ends where the pen was lifted.
    assert!((0..200).any(|y| doc.layers()[0].pixel(379, y)[3] > 16_000), "it catches up with the pen at the end");

    // The same hand on a tablet that reports four times as often draws the same line.
    let mut dense = Document::new(400, 200);
    shaky_line(&mut dense, &smooth, 0.25);
    assert!((wobble(&dense, 60..340) - steady).abs() < 0.6, "the result does not depend on how many samples arrive");

    // Zoomed in, the same setting covers fewer canvas pixels: the line follows the hand more closely.
    let mut close = Document::new(400, 200);
    close.view_scale = 8.0;
    shaky_line(&mut close, &smooth, 1.0);
    assert!(wobble(&close, 60..340) > steady + 1.5);

    // While the stroke is under way, the line trails behind the pen.
    let mut doc = Document::new(400, 200);
    doc.begin_stroke(&smooth, [0, 0, 0], false, StrokePoint::new(20.0, 100.0, 1.0));
    doc.stroke_to(StrokePoint::new(220.0, 100.0, 1.0));
    let (x, _) = doc.stroke_pen().unwrap();
    assert!((178.0..190.0).contains(&x), "some thirty-six pixels behind: {x}");
    doc.end_stroke();
    assert!(doc.stroke_pen().is_none());
    assert!(doc.layers()[0].pixel(219, 100)[3] > 16_000);
}

/// Share of the canvas a shape covers, out of 1.
fn painted(doc: &Document) -> f32 {
    let layer = &doc.layers()[0];
    let mut total = 0.0;
    for y in 0..doc.height as i32 {
        for x in 0..doc.width as i32 {
            total += layer.pixel(x, y)[3] as f32 / 32768.0;
        }
    }
    total / (doc.width * doc.height) as f32
}

#[test]
fn stars_hearts_arrows_and_crosses_are_drawn() {
    let ink = [200, 0, 0];
    let on = |doc: &Document, x: i32, y: i32| doc.layers()[0].pixel(x, y)[3] > 30_000;
    let off = |doc: &Document, x: i32, y: i32| doc.layers()[0].pixel(x, y)[3] == 0;

    // A filled star: its middle and its top tip are painted, the hollows between tips are not.
    let mut doc = Document::new(200, 200);
    assert!(doc.draw_shape(Shape::Star, (20.0, 20.0), (180.0, 180.0), ink, 4.0, true, 1.0));
    assert!(on(&doc, 100, 100) && on(&doc, 100, 30) && on(&doc, 30, 82) && on(&doc, 170, 82));
    assert!(off(&doc, 60, 40) && off(&doc, 140, 40) && off(&doc, 100, 172) && off(&doc, 25, 140));
    assert!(off(&doc, 100, 15) && off(&doc, 10, 100), "nothing outside the box");
    let star = painted(&doc);
    // Dragged the other way, it stands the same way up.
    let mut flipped = Document::new(200, 200);
    flipped.draw_shape(Shape::Star, (180.0, 180.0), (20.0, 20.0), ink, 4.0, true, 1.0);
    assert_eq!(flipped.render_rgba8(flipped.bounds()), doc.render_rgba8(doc.bounds()));
    // As an outline, the middle stays empty and the edge is drawn.
    let mut outline = Document::new(200, 200);
    assert!(outline.draw_shape(Shape::Star, (20.0, 20.0), (180.0, 180.0), ink, 4.0, false, 1.0));
    assert!(off(&outline, 100, 100) && on(&outline, 100, 21));
    assert!(painted(&outline) < star * 0.4);
    outline.undo();
    assert_eq!(painted(&outline), 0.0, "one undoable step");

    // A heart: two lobes with a cleft between them, coming to a point at the bottom.
    let mut doc = Document::new(200, 200);
    assert!(doc.draw_shape(Shape::Heart, (20.0, 20.0), (180.0, 180.0), ink, 4.0, true, 1.0));
    assert!(on(&doc, 60, 50) && on(&doc, 140, 50) && on(&doc, 100, 100) && on(&doc, 100, 170));
    assert!(off(&doc, 100, 24) && off(&doc, 30, 150) && off(&doc, 170, 150));
    for y in 0..200 {
        for x in 0..100 {
            let (left, right) = (doc.layers()[0].pixel(x, y)[3] as i32, doc.layers()[0].pixel(199 - x, y)[3] as i32);
            assert!((left - right).abs() < 3000, "the two halves match at {x}, {y}");
        }
    }

    // An X: both diagonals and the middle, with the four sides left open.
    let mut doc = Document::new(200, 200);
    assert!(doc.draw_shape(Shape::Cross, (20.0, 20.0), (180.0, 180.0), ink, 4.0, true, 1.0));
    assert!(on(&doc, 100, 100) && on(&doc, 40, 40) && on(&doc, 160, 40) && on(&doc, 40, 160) && on(&doc, 160, 160));
    assert!(off(&doc, 100, 30) && off(&doc, 100, 170) && off(&doc, 30, 100) && off(&doc, 170, 100));

    // An arrow points where it was dragged: a shaft as thick as asked, and a wider head at the far end.
    let mut doc = Document::new(300, 100);
    assert!(doc.draw_shape(Shape::Arrow, (30.0, 50.0), (270.0, 50.0), ink, 10.0, false, 1.0));
    assert!(on(&doc, 40, 50) && on(&doc, 150, 47) && on(&doc, 150, 53) && off(&doc, 150, 58) && off(&doc, 150, 42));
    assert!(on(&doc, 240, 60) && on(&doc, 240, 40), "the head is wider than the shaft");
    assert!(on(&doc, 266, 50) && off(&doc, 268, 56) && off(&doc, 275, 50), "and comes to a point at the end");
    assert!(off(&doc, 40, 60), "no head at the start");
    let mut both = Document::new(300, 100);
    assert!(both.draw_shape(Shape::DoubleArrow, (30.0, 50.0), (270.0, 50.0), ink, 10.0, false, 1.0));
    assert!(on(&both, 60, 60) && on(&both, 240, 60) && on(&both, 34, 50) && off(&both, 32, 56) && on(&both, 150, 50));
    // Upwards works as well as sideways, and an arrow with no length draws nothing.
    let mut up = Document::new(100, 300);
    assert!(up.draw_shape(Shape::Arrow, (50.0, 270.0), (50.0, 30.0), ink, 10.0, false, 1.0));
    assert!(on(&up, 50, 150) && on(&up, 60, 60) && on(&up, 50, 34) && off(&up, 60, 260));
    assert!(!up.draw_shape(Shape::Arrow, (50.0, 50.0), (50.0, 50.0), ink, 10.0, false, 1.0));

    // The triangles used to show a shape filled cover it exactly, notches and all.
    for shape in [Shape::Star, Shape::Heart, Shape::Cross, Shape::Arrow, Shape::DoubleArrow] {
        let points = shape.outline((20.0, 30.0), (180.0, 150.0), 12.0).unwrap();
        let cross = |a: (f32, f32), b: (f32, f32), c: (f32, f32)| ((b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)) * 0.5;
        let whole: f32 = (0..points.len()).map(|i| {
            let (p, q) = (points[i], points[(i + 1) % points.len()]);
            (p.0 * q.1 - q.0 * p.1) * 0.5
        }).sum();
        let triangles = Shape::triangles(&points);
        let covered: f32 = triangles.iter().map(|t| cross(points[t[0]], points[t[1]], points[t[2]]).abs()).sum();
        assert!((covered - whole.abs()).abs() < whole.abs() * 0.001, "{shape:?}: {covered} of {whole}");
        assert_eq!(triangles.len(), points.len() - 2, "{shape:?}");
    }
    assert!(Shape::Line.outline((0.0, 0.0), (9.0, 9.0), 2.0).is_none());

    // A big filled shape matches its outline all the way through, and stays inside the selection.
    let mut doc = Document::new(600, 600);
    doc.select_polygon_with(&rect_points(0.0, 0.0, 300.0, 600.0), SelectMode::Replace);
    assert!(doc.draw_shape(Shape::Heart, (10.0, 10.0), (590.0, 590.0), ink, 4.0, true, 1.0));
    assert!(on(&doc, 150, 150) && on(&doc, 250, 300) && on(&doc, 290, 500) && off(&doc, 310, 300) && off(&doc, 450, 150));
}

/// The ids of the layers with these numbers ("Capa 2" is 2).
fn layer_ids(doc: &Document, numbers: &[usize]) -> Vec<u64> {
    let named = |n: &usize| doc.layers().iter().find(|layer| layer.props.name == format!("Capa {n}")).unwrap().id;
    numbers.iter().map(named).collect()
}

/// Five layers: 2, 3 and 4 in group A, with 3 alone in group B inside it.
fn nested_five() -> (Document, u64, u64) {
    let mut doc = five_layers();
    doc.set_active_layer(1);
    let a = doc.group_active_layer().unwrap();
    rename_group(&mut doc, a, "A");
    doc.set_active_layer(2);
    assert!(doc.move_layer(false));
    let b = doc.group_active_layer().unwrap();
    rename_group(&mut doc, b, "B");
    doc.set_active_layer(3);
    assert!(doc.move_layer(false));
    assert_eq!(nesting(&doc), ["1", "2:A", "3:A/B", "4:A", "5"]);
    (doc, a, b)
}

#[test]
fn several_layers_are_grouped_together_in_their_order() {
    // Loose layers picked apart from each other: the group goes where the
    // topmost was, and the layer between them stays outside, underneath.
    let mut doc = five_layers();
    let picture = doc.render_rgba8(doc.bounds());
    doc.set_active_layer(3);
    let made = doc.group_together(&layer_ids(&doc, &[4, 2]), &[]).unwrap();
    rename_group(&mut doc, made, "N");
    assert_eq!(nesting(&doc), ["1", "3", "2:N", "4:N", "5"]);
    assert_eq!(doc.active().props.name, "Capa 4", "the layer in hand stays in hand");
    doc.undo();
    doc.undo();
    assert_eq!(nesting(&doc), ["1", "2", "3", "4", "5"]);
    assert_eq!(doc.render_rgba8(doc.bounds()), picture);
    assert!(doc.group_together(&[], &[]).is_none() && doc.group_together(&[12345], &[]).is_none());

    // Two layers of the same folder: the new one is made inside it.
    let (mut doc, a, b) = nested_five();
    let made = doc.group_together(&layer_ids(&doc, &[2, 4]), &[]).unwrap();
    rename_group(&mut doc, made, "N");
    assert_eq!(nesting(&doc), ["1", "3:A/B", "2:A/N", "4:A/N", "5"]);
    assert_eq!(doc.group(made).unwrap().parent, a);

    // A layer inside a folder with one outside: the new group goes at the
    // level they share. Every layer of B was picked, so B goes along whole.
    let (mut doc, ..) = nested_five();
    let made = doc.group_together(&layer_ids(&doc, &[3, 5]), &[]).unwrap();
    rename_group(&mut doc, made, "N");
    assert_eq!(nesting(&doc), ["1", "2:A", "4:A", "3:N/B", "5:N"]);
    assert_eq!(doc.group(b).unwrap().parent, made);

    // When the topmost one sits deep in a folder, the new group lands just
    // above that folder, never in the middle of it.
    let (mut doc, ..) = nested_five();
    let made = doc.group_together(&layer_ids(&doc, &[1, 3]), &[]).unwrap();
    rename_group(&mut doc, made, "N");
    assert_eq!(nesting(&doc), ["2:A", "4:A", "1:N", "3:N/B", "5"]);

    // Picking every layer of a folder takes the folder, with what is in it, as it is.
    let (mut doc, a, b) = nested_five();
    let made = doc.group_together(&layer_ids(&doc, &[2, 3, 4, 5]), &[]).unwrap();
    rename_group(&mut doc, made, "N");
    assert_eq!(nesting(&doc), ["1", "2:N/A", "3:N/A/B", "4:N/A", "5:N"]);
    assert_eq!((doc.group(a).unwrap().parent, doc.group(b).unwrap().parent), (made, a));
    doc.undo();
    doc.undo();
    assert_eq!(nesting(&doc), ["1", "2:A", "3:A/B", "4:A", "5"]);

    // A folder picked by its heading goes whole too, next to a loose layer.
    let made = doc.group_together(&layer_ids(&doc, &[1]), &[a]).unwrap();
    rename_group(&mut doc, made, "N");
    assert_eq!(nesting(&doc), ["1:N", "2:N/A", "3:N/A/B", "4:N/A", "5"]);
    // The picture is the same however the layers are filed.
    let (plain, _, _) = nested_five();
    assert_eq!(doc.render_rgba8(doc.bounds()), plain.render_rgba8(plain.bounds()));
}

#[test]
fn several_layers_move_and_go_together() {
    // Dragged to the top as one, in the order they had.
    let mut doc = five_layers();
    assert!(doc.place_together(&layer_ids(&doc, &[1, 3]), &[], 5, 0));
    assert_eq!(nesting(&doc), ["2", "4", "5", "1", "3"]);
    assert!(!doc.place_together(&layer_ids(&doc, &[1, 3]), &[], 5, 0), "already there");
    assert!(!doc.place_together(&layer_ids(&doc, &[1, 3]), &[], 4, 0), "between themselves is the same place");
    doc.undo();
    assert_eq!(nesting(&doc), ["1", "2", "3", "4", "5"]);

    // Into a folder, and with a folder among what is dragged.
    let (mut doc, a, b) = nested_five();
    assert!(doc.place_together(&layer_ids(&doc, &[1, 5]), &[], 2, a));
    assert_eq!(nesting(&doc), ["2:A", "1:A", "5:A", "3:A/B", "4:A"]);
    assert!(doc.place_together(&layer_ids(&doc, &[2]), &[b], 5, 0));
    assert_eq!(nesting(&doc), ["1:A", "5:A", "4:A", "2", "3:B"]);
    assert_eq!(doc.group(b).unwrap().parent, 0);
    // Not where it would cut a folder in two, nor a folder into itself.
    assert!(!doc.place_together(&layer_ids(&doc, &[2]), &[b], 1, 0));
    assert!(!doc.place_together(&layer_ids(&doc, &[2]), &[a], 1, a));
    assert!(!doc.place_together(&[], &[], 0, 0));

    // Deleted in one step; the layer under the one in hand takes over.
    let (mut doc, a, b) = nested_five();
    doc.set_active_layer(3);
    assert!(doc.delete_together(&layer_ids(&doc, &[4, 1]), &[b]));
    assert_eq!(nesting(&doc), ["2:A", "5"]);
    assert_eq!(doc.active().props.name, "Capa 2");
    assert!(doc.group(b).is_none() && doc.group(a).is_some());
    assert!(!doc.delete_together(&layer_ids(&doc, &[2, 5]), &[]), "one layer must be left");
    assert!(!doc.delete_together(&[], &[]));
    doc.undo();
    assert_eq!(nesting(&doc), ["1", "2:A", "3:A/B", "4:A", "5"]);
    assert_eq!(doc.active().props.name, "Capa 4");
}

#[test]
fn groups_and_several_layers_are_duplicated() {
    // A whole folder, with the folder inside it: the copy goes just above.
    let (mut doc, a, b) = nested_five();
    let picture = doc.render_rgba8(doc.bounds());
    doc.set_active_layer(0);
    let (layers, groups) = doc.duplicate_together(&[], &[a]).unwrap();
    assert!(layers.is_empty());
    assert_eq!(groups.len(), 1);
    let twin = groups[0].1;
    assert_eq!(groups[0].0, a);
    assert_eq!(nesting(&doc), ["1", "2:A", "3:A/B", "4:A", "2:A copia", "3:A copia/B", "4:A copia", "5"]);
    assert_eq!(doc.groups().len(), 4, "the folder inside was copied too");
    let inner = doc.layers()[5].group;
    assert!(inner != b && doc.group(inner).unwrap().parent == twin, "and its copy sits in the copy");
    assert_eq!(doc.group(twin).unwrap().parent, doc.group(a).unwrap().parent);
    let mut ids: Vec<u64> = doc.layers().iter().map(|layer| layer.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 8, "every copy is a layer of its own");
    assert_eq!(doc.render_rgba8(doc.bounds()), picture, "the same pixels on top of themselves");
    // A copy is its own: changing it leaves the original alone.
    let mut group = doc.group(twin).unwrap().clone();
    group.visible = false;
    doc.set_group(group, false);
    assert!(doc.group(a).unwrap().visible);
    assert_eq!(doc.active().props.name, "Capa 1", "the layer in hand was not among them");
    doc.undo();
    doc.undo();
    assert_eq!(nesting(&doc), ["1", "2:A", "3:A/B", "4:A", "5"]);
    assert_eq!(doc.groups().len(), 2);

    // Several layers picked apart: each copy lands right above its layer, in its folder.
    doc.set_active_layer(4);
    let (layers, groups) = doc.duplicate_together(&layer_ids(&doc, &[5, 2]), &[]).unwrap();
    assert!(groups.is_empty() && layers.len() == 2);
    assert_eq!(nesting(&doc), ["1", "2:A", "2 copia:A", "3:A/B", "4:A", "5", "5 copia"]);
    assert_eq!(doc.active().props.name, "Capa 5 copia", "the copy of the layer in hand is in hand");
    doc.undo();

    // The only layer of a folder, picked as a layer, is copied as a layer:
    // the folder is not copied with it.
    let (layers, groups) = doc.duplicate_together(&layer_ids(&doc, &[3]), &[]).unwrap();
    assert!(groups.is_empty() && layers.len() == 1);
    assert_eq!(nesting(&doc), ["1", "2:A", "3:A/B", "3 copia:A/B", "4:A", "5"]);
    assert_eq!(doc.groups().len(), 2);
    doc.undo();

    // A folder and a loose layer together; a layer inside the folder picked
    // as well is not copied twice.
    let (layers, groups) = doc.duplicate_together(&layer_ids(&doc, &[1, 3]), &[b]).unwrap();
    assert_eq!((layers.len(), groups.len()), (1, 1));
    assert_eq!(nesting(&doc), ["1", "1 copia", "2:A", "3:A/B", "3:A/B copia", "4:A", "5"]);
    doc.undo();
    // A folder picked along with the folder around it goes once, inside the copy.
    let (_, groups) = doc.duplicate_together(&[], &[a, b]).unwrap();
    assert_eq!(groups.len(), 1);
    assert_eq!(nesting(&doc), ["1", "2:A", "3:A/B", "4:A", "2:A copia", "3:A copia/B", "4:A copia", "5"]);
    doc.undo();
    assert_eq!(doc.render_rgba8(doc.bounds()), picture);
    assert!(doc.duplicate_together(&[], &[]).is_none() && doc.duplicate_together(&[999_999], &[999_998]).is_none());

    // What was copied is saved and read back as it is.
    doc.duplicate_together(&[], &[a]).unwrap();
    let mut file = Vec::new();
    doc.write_to(&mut file).unwrap();
    let loaded = Document::read_from(&mut file.as_slice()).unwrap();
    assert_eq!(nesting(&loaded), nesting(&doc));
}

/// Whether two pictures are the same to within one step a channel.
fn alike(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (*a as i32 - *b as i32).abs() <= 1)
}

fn layer_names(doc: &Document) -> Vec<String> {
    doc.layers().iter().map(|layer| layer.props.name.clone()).collect()
}

#[test]
fn several_layers_are_combined_into_one() {
    // Two layers picked apart become one, where the upper one was; the
    // picture stays as it was and the layer between them is left alone.
    let mut doc = five_layers();
    let picture = doc.render_rgba8(doc.bounds());
    let made = doc.merge_together(&layer_ids(&doc, &[2, 4]), &[]).unwrap();
    assert_eq!(layer_names(&doc), ["Capa 1", "Capa 3", "Capa 4", "Capa 5"]);
    assert_eq!(doc.active().id, made, "the new layer is the one in hand");
    assert_eq!(doc.render_rgba8(doc.bounds()), picture);
    let merged = &doc.layers()[2];
    assert_eq!(merged.pixel(75, 25), [32768, 0, 0, 32768], "it holds the red of layer 2");
    assert_eq!(merged.pixel(175, 25), [0, 0, 32768, 32768], "and the blue of layer 4");
    assert_eq!(merged.pixel(125, 25)[3], 0, "but not the green of the layer between");
    doc.undo();
    assert_eq!(layer_names(&doc), ["Capa 1", "Capa 2", "Capa 3", "Capa 4", "Capa 5"]);
    assert_eq!(doc.render_rgba8(doc.bounds()), picture);
    assert!(doc.merge_together(&layer_ids(&doc, &[3]), &[]).is_none(), "one layer alone is nothing to combine");
    assert!(doc.merge_together(&[], &[]).is_none());

    // Opacities are worked into the pixels: half-clear layers over each other.
    let mut doc = Document::new(120, 60);
    doc.draw_shape(Shape::Rectangle, (0.0, 0.0), (120.0, 60.0), [128, 128, 128], 1.0, true, 1.0);
    for (color, x) in [([255, 0, 0], 10.0), ([0, 255, 0], 40.0)] {
        doc.add_layer();
        doc.draw_shape(Shape::Rectangle, (x, 10.0), (x + 60.0, 50.0), color, 1.0, true, 1.0);
        let mut props = doc.active().props.clone();
        props.opacity = 0.5;
        doc.set_layer_props(doc.active_layer(), props, false);
    }
    let picture = doc.render_rgba8(doc.bounds());
    let ids: Vec<u64> = doc.layers()[1..].iter().map(|layer| layer.id).collect();
    doc.merge_together(&ids, &[]).unwrap();
    assert_eq!(doc.layers().len(), 2);
    assert!((doc.active().props.opacity - 1.0).abs() < 1e-6, "the new layer is fully there; its pixels carry the opacity");
    assert!(alike(&doc.render_rgba8(doc.bounds()), &picture));

    // A whole folder: its own opacity goes into the pixels, a hidden layer
    // in it is left out, and the layer takes the folder's name and place.
    let (mut doc, a, _) = nested_five();
    let mut group = doc.group(a).unwrap().clone();
    group.opacity = 0.5;
    doc.set_group(group, false);
    let mut hidden = doc.layers()[3].props.clone();
    hidden.visible = false;
    doc.set_layer_props(3, hidden, false);
    let picture = doc.render_rgba8(doc.bounds());
    doc.merge_together(&[], &[a]).unwrap();
    assert_eq!(layer_names(&doc), ["Capa 1", "A", "Capa 5"]);
    assert!(doc.groups().is_empty() && doc.layers()[1].group == 0);
    assert!(alike(&doc.render_rgba8(doc.bounds()), &picture));
    assert_eq!(doc.layers()[1].pixel(175, 25)[3], 0, "nothing of the hidden layer");
    assert!((16_300..=16_500).contains(&doc.layers()[1].pixel(75, 25)[3]), "half there, as the folder was");

    // Every layer of a folder picked as layers: the result stays in the
    // folder, and the folder's own setting is not counted twice.
    let (mut doc, a, b) = nested_five();
    let mut group = doc.group(a).unwrap().clone();
    group.opacity = 0.5;
    doc.set_group(group, false);
    let picture = doc.render_rgba8(doc.bounds());
    doc.merge_together(&layer_ids(&doc, &[2, 3, 4]), &[]).unwrap();
    assert_eq!(layer_names(&doc), ["Capa 1", "Capa 4", "Capa 5"]);
    assert_eq!(doc.layers()[1].group, a);
    assert!(doc.group(b).is_none() && doc.group(a).is_some());
    assert_eq!(doc.layers()[1].pixel(75, 25)[3], 32768, "whole in the layer; the folder still halves it");
    assert!(alike(&doc.render_rgba8(doc.bounds()), &picture));

    // A mask is worked in, and layers clipped to the same layer stay clipped to it.
    let mut doc = Document::new(200, 100);
    doc.draw_shape(Shape::Rectangle, (40.0, 20.0), (160.0, 80.0), [255, 0, 0], 1.0, true, 1.0);
    for color in [[0, 0, 255], [0, 255, 0]] {
        doc.add_layer();
        doc.draw_shape(Shape::Rectangle, (0.0, 0.0), (200.0, if color[2] == 255 { 50.0 } else { 100.0 }), color, 1.0, true, 0.5);
        let mut props = doc.active().props.clone();
        props.clip = true;
        doc.set_layer_props(doc.active_layer(), props, false);
    }
    assert!(doc.add_mask());
    doc.edit_mask = true;
    line(&mut doc, &hard_brush(30.0), [0, 0, 0], true, (100.0, 0.0), (100.0, 100.0));
    doc.edit_mask = false;
    let picture = doc.render_rgba8(doc.bounds());
    assert_eq!(pixel(&doc, 10, 10), [255, 255, 255, 255], "clipped: nothing outside the red");
    let ids: Vec<u64> = doc.layers()[1..].iter().map(|layer| layer.id).collect();
    doc.merge_together(&ids, &[]).unwrap();
    assert_eq!(doc.layers().len(), 2);
    assert!(doc.active().props.clip && doc.active().mask.is_none());
    assert!(alike(&doc.render_rgba8(doc.bounds()), &picture));
    // Combined with the layer they were clipped to, the clipping is in the pixels.
    let ids: Vec<u64> = doc.layers().iter().map(|layer| layer.id).collect();
    doc.merge_together(&ids, &[]).unwrap();
    assert_eq!(doc.layers().len(), 1);
    assert!(!doc.active().props.clip);
    assert!(alike(&doc.render_rgba8(doc.bounds()), &picture));
    assert_eq!(doc.active().pixel(10, 10)[3], 0);
    doc.undo();
    doc.undo();
    assert_eq!(doc.layers().len(), 3);
    assert_eq!(doc.render_rgba8(doc.bounds()), picture);
}

#[test]
fn hiding_the_paper_leaves_the_picture_transparent() {
    let mut doc = Document::new(100, 60);
    doc.draw_shape(Shape::Rectangle, (20.0, 10.0), (60.0, 40.0), [255, 0, 0], 1.0, true, 1.0);
    let at = |pixels: &[u8], x: usize, y: usize| -> [u8; 4] { pixels[(y * 100 + x) * 4..][..4].try_into().unwrap() };
    let chequer = [[200; 3], [100; 3]];
    let flat = doc.render_rgba8(doc.bounds());
    // With the paper on show, what is exported and what the canvas shows is the flat picture.
    assert!(doc.paper_visible);
    assert_eq!(doc.render_picture_rgba8(doc.bounds()), flat);
    assert_eq!(doc.render_view_rgba8(doc.bounds(), chequer), flat);

    doc.set_paper([255, 255, 255], false);
    let picture = doc.render_picture_rgba8(doc.bounds());
    assert_eq!(at(&picture, 40, 25), [255, 0, 0, 255]);
    assert_eq!(at(&picture, 80, 50), [0, 0, 0, 0], "nothing behind what is not drawn");
    // The canvas shows squares there, and the drawing as it is.
    let view = doc.render_view_rgba8(doc.bounds(), chequer);
    assert_eq!(at(&view, 40, 25), [255, 0, 0, 255]);
    assert_eq!((at(&view, 80, 50), at(&view, 88, 50)), ([200, 200, 200, 255], [100, 100, 100, 255]));
    // The fill and the colour picker still go by the paper.
    assert_eq!(doc.render_rgba8(doc.bounds()), flat);

    // A layer seen through keeps its own colour, with the alpha that says how much.
    let mut props = doc.active().props.clone();
    props.opacity = 0.5;
    doc.set_layer_props(doc.active_layer(), props, false);
    let half = at(&doc.render_picture_rgba8(doc.bounds()), 40, 25);
    assert_eq!(half[..3], [255, 0, 0]);
    assert!((127..=128).contains(&half[3]), "{half:?}");
    assert!(doc.undo());

    // Written as a PNG file, the picture keeps that transparency.
    let path = std::env::temp_dir().join(format!("sharkpaint-sin-fondo-{}.png", std::process::id()));
    sharkpaint::engine::write_png(&path, 100, 60, &picture).unwrap();
    let mut reader = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&path).unwrap())).read_info().unwrap();
    let mut decoded = vec![0; 100 * 60 * 4];
    let info = reader.next_frame(&mut decoded).unwrap();
    std::fs::remove_file(&path).ok();
    assert_eq!(info.color_type, png::ColorType::Rgba);
    assert_eq!(decoded, picture);

    // It travels with the project, in a last block that older versions do not read.
    let mut file = Vec::new();
    doc.write_to(&mut file).unwrap();
    let loaded = Document::read_from(&mut file.as_slice()).unwrap();
    assert!(!loaded.paper_visible);
    assert_eq!(loaded.render_picture_rgba8(loaded.bounds()), picture);
    let without = &file[..file.len() - 5];
    assert_eq!(&file[file.len() - 5..], b"PAPR\0");
    assert!(Document::read_from(&mut &without[..]).unwrap().paper_visible);
    // And with a .psd document, where the paper is a layer that is hidden.
    let mut psd = Vec::new();
    doc.write_psd(&mut psd).unwrap();
    let from_psd = read_psd(&psd).unwrap();
    assert!(!from_psd.paper_visible);
    assert_eq!(from_psd.layers().len(), 1);
    assert_eq!(from_psd.render_picture_rgba8(from_psd.bounds()), picture);

    // Hiding it is a step that can be undone; shown, the file is what it always was.
    assert!(doc.undo());
    assert!(doc.paper_visible);
    assert_eq!(doc.render_picture_rgba8(doc.bounds()), flat);
    let mut plain = Vec::new();
    doc.write_to(&mut plain).unwrap();
    assert_eq!(plain, without);
    assert!(doc.redo());
    assert!(!doc.paper_visible);
    // Its colour changes the same way.
    doc.set_paper([10, 20, 30], true);
    assert_eq!(pixel(&doc, 80, 50), [10, 20, 30, 255]);
    assert!(doc.undo());
    assert_eq!((doc.paper, doc.paper_visible), ([255, 255, 255], false));
}

#[test]
fn several_layers_are_moved_transformed_and_flipped_as_one() {
    let black = [0, 0, 0, 255];
    let green = [0, 255, 0, 255];
    let white = [255, 255, 255, 255];
    // Layers 1 (black, x 10..40) and 3 (green, x 110..140), both y 10..40.
    let doc = five_layers();
    let picture = doc.render_rgba8(doc.bounds());
    let pair = layer_ids(&doc, &[1, 3]);

    // Moved: both go, the others stay, and it is one step.
    let mut moved = five_layers();
    moved.begin_move_of(&pair);
    moved.move_layer_to(5, 8);
    moved.end_stroke();
    assert_eq!((pixel(&moved, 12, 12), pixel(&moved, 16, 19)), (white, black));
    assert_eq!((pixel(&moved, 112, 12), pixel(&moved, 116, 19)), (white, green));
    assert_eq!(pixel(&moved, 62, 12), [255, 0, 0, 255], "layer 2 is not among them");
    assert!(moved.undo());
    assert_eq!(moved.render_rgba8(moved.bounds()), picture);
    assert!(moved.redo());
    assert_eq!(pixel(&moved, 116, 19), green);

    // Transformed: one box around the two, and one change for both.
    let mut scaled = five_layers();
    assert_eq!(scaled.begin_transform_of(&pair), Some(IRect::new(10, 10, 140, 40)));
    scaled.set_transform(LayerTransform { scale: (0.5, 0.5), rotation: 0.0, offset: (0.0, 0.0) });
    // Half the size about (75, 25): black now x 42.5..57.5, green x 92.5..107.5, y 17.5..32.5.
    assert_eq!((pixel(&scaled, 50, 25), pixel(&scaled, 100, 25)), (black, green));
    assert_eq!((pixel(&scaled, 20, 25), pixel(&scaled, 125, 25), pixel(&scaled, 50, 12)), (white, white, white));
    assert_eq!(pixel(&scaled, 75, 25), [255, 0, 0, 255], "layer 2 stays where it was");
    scaled.end_stroke();
    assert!(!scaled.is_transforming());
    assert!(scaled.undo());
    assert_eq!(scaled.render_rgba8(scaled.bounds()), picture);
    assert!(!scaled.undo() || scaled.render_rgba8(scaled.bounds()) != picture, "it was a single step");
    // Cancelled, nothing is left of it.
    let mut cancelled = five_layers();
    cancelled.begin_transform_of(&pair);
    cancelled.set_transform(LayerTransform { scale: (2.0, 1.0), rotation: 0.3, offset: (4.0, 0.0) });
    cancelled.cancel_stroke();
    assert_eq!(cancelled.render_rgba8(cancelled.bounds()), picture);
    assert!(!cancelled.can_undo() || { cancelled.undo(); cancelled.render_rgba8(cancelled.bounds()) != picture });

    // Flipped: each about the middle of the canvas (x = 125), as one step.
    // Layer 1 lands under layer 5, so the top two are hidden to see it.
    let mut flipped = five_layers();
    for index in [3, 4] {
        let mut props = flipped.layers()[index].props.clone();
        props.visible = false;
        flipped.set_layer_props(index, props, false);
    }
    let shown = flipped.render_rgba8(flipped.bounds());
    let pair_low = layer_ids(&flipped, &[1, 2]);
    assert!(flipped.flip_of(&pair_low, true));
    // Black from x 10..40 to 210..240; red from 60..90 to 160..190.
    assert_eq!((pixel(&flipped, 225, 25), pixel(&flipped, 175, 25)), (black, [255, 0, 0, 255]));
    assert_eq!((pixel(&flipped, 25, 25), pixel(&flipped, 75, 25), pixel(&flipped, 125, 25)), (white, white, green));
    assert!(flipped.undo());
    assert_eq!(flipped.render_rgba8(flipped.bounds()), shown);

    // With a selection, only what is selected on each of them changes.
    let mut part = five_layers();
    part.select_polygon(&[(0.0, 0.0), (250.0, 0.0), (250.0, 25.0), (0.0, 25.0)]);
    assert_eq!(part.begin_transform_of(&pair), Some(IRect::new(10, 10, 140, 25)));
    part.set_transform(LayerTransform { scale: (1.0, 1.0), rotation: 0.0, offset: (0.0, -8.0) });
    part.end_stroke();
    assert_eq!((pixel(&part, 25, 5), pixel(&part, 125, 5)), (black, green));
    assert_eq!((pixel(&part, 25, 21), pixel(&part, 25, 30), pixel(&part, 125, 30)), (white, black, green));
    assert!(part.selection().is_none());
    assert!(part.undo());
    assert_eq!(part.render_rgba8(part.bounds()), picture);

    // A layer that cannot be reshaped stops all of them, and is named.
    let mut masked = five_layers();
    masked.set_active_layer(2);
    assert!(masked.add_mask());
    let before = masked.render_rgba8(masked.bounds());
    assert_eq!(masked.fixed_among(&pair).map(|layer| layer.props.name.clone()), Some("Capa 3".to_owned()));
    assert!(masked.fixed_among(&layer_ids(&masked, &[1, 2])).is_none());
    assert_eq!(masked.begin_transform_of(&pair), None);
    assert!(!masked.flip_of(&pair, false));
    assert_eq!(masked.render_rgba8(masked.bounds()), before);
    // But it can be moved, its mask with it.
    masked.begin_move_of(&pair);
    masked.move_layer_to(0, 6);
    masked.end_stroke();
    assert_eq!((pixel(&masked, 25, 12), pixel(&masked, 125, 12), pixel(&masked, 125, 43)), (white, white, green));
    assert!(masked.undo());
    assert_eq!(masked.render_rgba8(masked.bounds()), before);
}
