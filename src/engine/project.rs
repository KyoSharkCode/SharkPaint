//! The SharkPaint project file format.
//!
//! Layout (all integers little-endian):
//!
//! ```text
//! magic      8 bytes  "SHARKPNT"
//! version    u32      currently 1
//! width      u32
//! height     u32
//! paper      3 bytes  sRGB paper colour
//! layers     u32      layer count
//! active     u32      index of the active layer
//! per layer:
//!   name     u32 length + UTF-8 bytes
//!   flags    u8       bit 0 = visible, bit 1 = transparency locked,
//!                     bit 2 = clipped to the layer beneath,
//!                     bit 3 = reference layer for fills
//!   opacity  u16      0..=32768
//!   blend    u8       0 = normal
//!   tiles    u32      number of stored tiles
//!   per tile:
//!     index  u32      position in the layer's tile grid
//!     size   u32      compressed byte count
//!     data   zlib stream of 64×64 premultiplied RGBA pixels, u16 per channel
//! ```
//!
//! Tiles that are fully transparent are not stored. Layers are listed bottom first.
//!
//! An optional trailer holds the reference images (files without it are valid,
//! and readers that do not know it stop before it):
//!
//! ```text
//! magic      4 bytes  "REFS"
//! count      u32
//! per reference:
//!   name     u32 length + UTF-8 bytes
//!   width    u32
//!   height   u32
//!   size     u32      compressed byte count
//!   data     zlib stream of width × height RGBA pixels, u8 per channel
//! ```
//!
//! A second optional trailer, after the references if there are any, holds
//! the layer groups (older readers stop before it and see loose layers):
//!
//! ```text
//! magic      4 bytes  "GRPS"
//! count      u32      group count
//! per group:
//!   name     u32 length + UTF-8 bytes
//!   flags    u8       bit 0 = visible, bit 1 = folded in the layer list
//!   opacity  u16      0..=32768
//!   blend    u8       0 = normal: the layers blend one by one
//! per layer, in file order:
//!   group    u32      0 = none, otherwise 1 + position in the list above
//! ```
//!
//! Groups can be inside other groups. Which is inside which comes in a
//! trailer of its own, written last, so that readers from before groups could
//! nest still read everything else (they see the groups side by side):
//!
//! ```text
//! magic      4 bytes  "GRPP"
//! count      u32      group count, as in "GRPS"
//! per group:
//!   parent   u32      0 = none, otherwise 1 + position of the group it is in
//! ```
//!
//! A third optional trailer says which layers are text that can still be
//! rewritten (older readers see them as the pictures they are):
//!
//! ```text
//! magic      4 bytes  "TEXT"
//! count      u32
//! per text layer:
//!   layer    u32      position of the layer in the file
//!   x, y     i32 × 2  top-left corner of the text on the canvas
//!   size     f32      height of the text in pixels
//!   colour   3 bytes  sRGB
//!   font     u32 length + UTF-8 bytes
//!   content  u32 length + UTF-8 bytes
//! ```
//!
//! A fourth optional trailer holds the layer masks (older readers show the
//! layers whole):
//!
//! ```text
//! magic      4 bytes  "MASK"
//! count      u32
//! per mask:
//!   layer    u32      position of the layer in the file
//!   flags    u8       bit 0 = the mask is in effect
//!   tiles    u32      number of stored tiles
//!   per tile:
//!     index  u32      position in the layer's tile grid
//!     size   u32      compressed byte count
//!     data   zlib stream of 64×64 values, u16 each: how much of the layer
//!            is hidden there, 0..=32768
//! ```
//!
//! A last optional trailer, written only while the paper is hidden, says so
//! (older readers stop before it and show the paper):
//!
//! ```text
//! magic      4 bytes  "PAPR"
//! flags      u8       bit 0 = the paper shows
//! ```

use crate::i18n::tr;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::Path;
use std::sync::Arc;

use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;

use super::document::{Document, ProjectSnapshot, Reference};
use super::layer::{BlendMode, Layer, LayerGroup, TextSpec, Tile, ONE, TILE};

/// File extension of SharkPaint projects, without the dot.
pub const PROJECT_EXTENSION: &str = "spaint";

const MAGIC: &[u8; 8] = b"SHARKPNT";
const VERSION: u32 = 1;
/// Largest canvas side accepted when reading a file.
const MAX_SIDE: u32 = 32_768;
const TILE_BYTES: usize = TILE * TILE * 8;
const REFERENCES_MAGIC: &[u8; 4] = b"REFS";
const GROUPS_MAGIC: &[u8; 4] = b"GRPS";
const TEXT_MAGIC: &[u8; 4] = b"TEXT";
const MASK_MAGIC: &[u8; 4] = b"MASK";
const PARENTS_MAGIC: &[u8; 4] = b"GRPP";
const PAPER_MAGIC: &[u8; 4] = b"PAPR";
/// Largest reference image side accepted when reading a file.
const MAX_REFERENCE_SIDE: u32 = 16_384;

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_string())
}

fn read_u32(r: &mut impl Read) -> io::Result<u32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}

fn read_u16(r: &mut impl Read) -> io::Result<u16> {
    let mut b = [0u8; 2];
    r.read_exact(&mut b)?;
    Ok(u16::from_le_bytes(b))
}

fn read_u8(r: &mut impl Read) -> io::Result<u8> {
    let mut b = [0u8; 1];
    r.read_exact(&mut b)?;
    Ok(b[0])
}

impl ProjectSnapshot {
    /// Writes the project to `path`. The file is written to a temporary
    /// sibling first so a failed save never truncates an existing project.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(".tmp");
        let tmp = Path::new(&tmp);
        let result = (|| {
            let mut w = BufWriter::new(File::create(tmp)?);
            self.write_to(&mut w)?;
            w.into_inner().map_err(|e| e.into_error())?.sync_all()
        })();
        match result {
            Ok(()) => std::fs::rename(tmp, path),
            Err(e) => {
                let _ = std::fs::remove_file(tmp);
                Err(e)
            }
        }
    }

    pub fn write_to(&self, w: &mut impl Write) -> io::Result<()> {
        w.write_all(MAGIC)?;
        w.write_all(&VERSION.to_le_bytes())?;
        w.write_all(&(self.width as u32).to_le_bytes())?;
        w.write_all(&(self.height as u32).to_le_bytes())?;
        w.write_all(&self.paper)?;
        w.write_all(&(self.layers.len() as u32).to_le_bytes())?;
        w.write_all(&(self.active_layer as u32).to_le_bytes())?;
        let mut raw = vec![0u8; TILE_BYTES];
        for layer in &self.layers {
            let props = &layer.props;
            w.write_all(&(props.name.len() as u32).to_le_bytes())?;
            w.write_all(props.name.as_bytes())?;
            let flags = props.visible as u8 | (props.alpha_lock as u8) << 1 | (props.clip as u8) << 2 | (props.reference as u8) << 3;
            w.write_all(&[flags])?;
            w.write_all(&(props.opacity15() as u16).to_le_bytes())?;
            w.write_all(&[props.blend.id()])?;

            let stored: Vec<(usize, &Tile)> = layer
                .tiles
                .iter()
                .enumerate()
                .filter_map(|(idx, t)| t.as_deref().map(|t| (idx, t)))
                .filter(|(_, t)| t.0.iter().any(|px| px[3] != 0))
                .collect();
            w.write_all(&(stored.len() as u32).to_le_bytes())?;
            for (idx, tile) in stored {
                for (px, out) in tile.0.iter().zip(raw.chunks_exact_mut(8)) {
                    for (c, o) in px.iter().zip(out.chunks_exact_mut(2)) {
                        o.copy_from_slice(&c.to_le_bytes());
                    }
                }
                let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
                encoder.write_all(&raw)?;
                let data = encoder.finish()?;
                w.write_all(&(idx as u32).to_le_bytes())?;
                w.write_all(&(data.len() as u32).to_le_bytes())?;
                w.write_all(&data)?;
            }
        }
        if !self.references.is_empty() {
            w.write_all(REFERENCES_MAGIC)?;
            w.write_all(&(self.references.len() as u32).to_le_bytes())?;
            for reference in &self.references {
                w.write_all(&(reference.name.len() as u32).to_le_bytes())?;
                w.write_all(reference.name.as_bytes())?;
                w.write_all(&(reference.width as u32).to_le_bytes())?;
                w.write_all(&(reference.height as u32).to_le_bytes())?;
                let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
                encoder.write_all(&reference.rgba)?;
                let data = encoder.finish()?;
                w.write_all(&(data.len() as u32).to_le_bytes())?;
                w.write_all(&data)?;
            }
        }
        if !self.groups.is_empty() {
            w.write_all(GROUPS_MAGIC)?;
            w.write_all(&(self.groups.len() as u32).to_le_bytes())?;
            for group in &self.groups {
                w.write_all(&(group.name.len() as u32).to_le_bytes())?;
                w.write_all(group.name.as_bytes())?;
                w.write_all(&[group.visible as u8 | (group.collapsed as u8) << 1])?;
                let opacity = (group.opacity.clamp(0.0, 1.0) * ONE as f32).round() as u16;
                w.write_all(&opacity.to_le_bytes())?;
                w.write_all(&[group.blend.id()])?;
            }
            for layer in &self.layers {
                let place = self.groups.iter().position(|g| g.id == layer.group).map_or(0, |i| i as u32 + 1);
                w.write_all(&place.to_le_bytes())?;
            }
        }
        let texts: Vec<(usize, &TextSpec)> =
            self.layers.iter().enumerate().filter_map(|(i, layer)| layer.text.as_ref().map(|text| (i, text))).collect();
        if !texts.is_empty() {
            w.write_all(TEXT_MAGIC)?;
            w.write_all(&(texts.len() as u32).to_le_bytes())?;
            for (index, text) in texts {
                w.write_all(&(index as u32).to_le_bytes())?;
                w.write_all(&text.x.to_le_bytes())?;
                w.write_all(&text.y.to_le_bytes())?;
                w.write_all(&text.size.to_le_bytes())?;
                w.write_all(&text.color)?;
                for string in [&text.font, &text.content] {
                    w.write_all(&(string.len() as u32).to_le_bytes())?;
                    w.write_all(string.as_bytes())?;
                }
            }
        }
        let masks: Vec<(usize, &Layer)> =
            self.layers.iter().enumerate().filter_map(|(i, layer)| layer.mask.as_deref().map(|mask| (i, mask))).collect();
        if !masks.is_empty() {
            w.write_all(MASK_MAGIC)?;
            w.write_all(&(masks.len() as u32).to_le_bytes())?;
            let mut values = vec![0u8; TILE * TILE * 2];
            for (index, mask) in masks {
                w.write_all(&(index as u32).to_le_bytes())?;
                w.write_all(&[mask.props.visible as u8])?;
                let stored: Vec<(usize, &Tile)> = mask
                    .tiles
                    .iter()
                    .enumerate()
                    .filter_map(|(idx, t)| t.as_deref().map(|t| (idx, t)))
                    .filter(|(_, t)| t.0.iter().any(|px| px[3] != 0))
                    .collect();
                w.write_all(&(stored.len() as u32).to_le_bytes())?;
                for (idx, tile) in stored {
                    for (px, out) in tile.0.iter().zip(values.chunks_exact_mut(2)) {
                        out.copy_from_slice(&px[3].to_le_bytes());
                    }
                    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
                    encoder.write_all(&values)?;
                    let data = encoder.finish()?;
                    w.write_all(&(idx as u32).to_le_bytes())?;
                    w.write_all(&(data.len() as u32).to_le_bytes())?;
                    w.write_all(&data)?;
                }
            }
        }
        if self.groups.iter().any(|group| group.parent != 0) {
            w.write_all(PARENTS_MAGIC)?;
            w.write_all(&(self.groups.len() as u32).to_le_bytes())?;
            for group in &self.groups {
                let place = self.groups.iter().position(|g| g.id == group.parent).map_or(0, |i| i as u32 + 1);
                w.write_all(&place.to_le_bytes())?;
            }
        }
        // Last of all: a reader that does not know it has read the rest by now.
        if !self.paper_visible {
            w.write_all(PAPER_MAGIC)?;
            w.write_all(&[0])?;
        }
        Ok(())
    }
}

impl Document {
    /// Writes the document to `path`. See [`ProjectSnapshot::save`].
    pub fn save(&self, path: &Path) -> io::Result<()> {
        self.snapshot().save(path)
    }

    pub fn load(path: &Path) -> io::Result<Document> {
        Document::read_from(&mut BufReader::new(File::open(path)?))
    }

    pub fn write_to(&self, w: &mut impl Write) -> io::Result<()> {
        self.snapshot().write_to(w)
    }

    pub fn read_from(r: &mut impl Read) -> io::Result<Document> {
        let mut magic = [0u8; 8];
        r.read_exact(&mut magic)?;
        if &magic != MAGIC {
            return Err(invalid(tr("no es un proyecto de SharkPaint", "it is not a SharkPaint project")));
        }
        let version = read_u32(r)?;
        if version != VERSION {
            return Err(invalid(tr("el proyecto se guardó con una versión más reciente de SharkPaint", "the project was saved with a newer version of SharkPaint")));
        }
        let (width, height) = (read_u32(r)?, read_u32(r)?);
        if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
            return Err(invalid(tr("tamaño de lienzo no válido", "invalid canvas size")));
        }
        let (width, height) = (width as usize, height as usize);
        let mut paper = [0u8; 3];
        r.read_exact(&mut paper)?;
        let layer_count = read_u32(r)? as usize;
        let active = read_u32(r)? as usize;
        if layer_count == 0 || layer_count > 4096 || active >= layer_count {
            return Err(invalid(tr("lista de capas no válida", "invalid list of layers")));
        }

        let mut layers = Vec::with_capacity(layer_count);
        let mut raw = vec![0u8; TILE_BYTES];
        for _ in 0..layer_count {
            let name_len = read_u32(r)? as usize;
            if name_len > 4096 {
                return Err(invalid(tr("nombre de capa no válido", "invalid layer name")));
            }
            let mut name = vec![0u8; name_len];
            r.read_exact(&mut name)?;
            let name = String::from_utf8(name).map_err(|_| invalid(tr("nombre de capa no válido", "invalid layer name")))?;
            let (flags, opacity, blend) = (read_u8(r)?, read_u16(r)?, read_u8(r)?);

            let mut layer = Layer::new(width, height, name);
            layer.props.visible = flags & 1 != 0;
            layer.props.alpha_lock = flags & 2 != 0;
            layer.props.clip = flags & 4 != 0;
            layer.props.reference = flags & 8 != 0;
            layer.props.opacity = (opacity as f32 / ONE as f32).min(1.0);
            layer.props.blend = BlendMode::from_id(blend).ok_or_else(|| invalid(tr("modo de fusión desconocido", "unknown blend mode")))?;
            let tile_count = read_u32(r)? as usize;
            if tile_count > layer.tiles.len() {
                return Err(invalid(tr("número de mosaicos no válido", "invalid number of tiles")));
            }
            for _ in 0..tile_count {
                let idx = read_u32(r)? as usize;
                let size = read_u32(r)? as u64;
                if idx >= layer.tiles.len() || size > 2 * TILE_BYTES as u64 + 1024 {
                    return Err(invalid(tr("mosaico no válido", "invalid tile")));
                }
                let mut decoder = ZlibDecoder::new(r.by_ref().take(size));
                decoder.read_exact(&mut raw)?;
                // Drain the rest of the stream so the reader ends on the next tile.
                io::copy(&mut decoder, &mut io::sink())?;
                io::copy(&mut decoder.into_inner(), &mut io::sink())?;

                let mut tile = Tile::empty();
                for (px, bytes) in tile.0.iter_mut().zip(raw.chunks_exact(8)) {
                    for (c, b) in px.iter_mut().zip(bytes.chunks_exact(2)) {
                        *c = u16::from_le_bytes([b[0], b[1]]).min(ONE as u16);
                    }
                    // Premultiplied colour can never exceed its alpha.
                    let a = px[3];
                    for c in &mut px[..3] {
                        *c = (*c).min(a);
                    }
                }
                layer.tiles[idx] = Some(Arc::new(tile));
            }
            layers.push(layer);
        }
        // Optional trailers: reference images, then layer groups.
        let mut references = Vec::new();
        let mut groups: Vec<LayerGroup> = Vec::new();
        let mut texts_read = false;
        let mut masks_read = false;
        let mut parents_read = false;
        let mut paper_visible = true;
        let mut paper_read = false;
        loop {
            let mut magic = [0u8; 4];
            match r.read(&mut magic)? {
                0 => break,
                n => r.read_exact(&mut magic[n..])?,
            }
            if &magic == GROUPS_MAGIC && groups.is_empty() {
                let count = read_u32(r)?;
                if count > 4096 {
                    return Err(invalid(tr("lista de grupos no válida", "invalid list of groups")));
                }
                for place in 1..=count {
                    let name_len = read_u32(r)? as usize;
                    if name_len > 4096 {
                        return Err(invalid(tr("nombre de grupo no válido", "invalid group name")));
                    }
                    let mut name = vec![0u8; name_len];
                    r.read_exact(&mut name)?;
                    let name = String::from_utf8(name).map_err(|_| invalid(tr("nombre de grupo no válido", "invalid group name")))?;
                    let flags = read_u8(r)?;
                    let opacity = read_u16(r)?.min(ONE as u16) as f32 / ONE as f32;
                    let blend = BlendMode::from_id(read_u8(r)?).ok_or_else(|| invalid(tr("modo de fusión de grupo no válido", "invalid group blend mode")))?;
                    groups.push(LayerGroup {
                        id: place as u64,
                        parent: 0,
                        name,
                        visible: flags & 1 != 0,
                        opacity,
                        blend,
                        collapsed: flags & 2 != 0,
                    });
                }
                for layer in &mut layers {
                    let place = read_u32(r)?;
                    if place > count {
                        return Err(invalid(tr("grupo de capa no válido", "invalid group for a layer")));
                    }
                    layer.group = place as u64;
                }
                continue;
            }
            if &magic == PARENTS_MAGIC && !parents_read {
                parents_read = true;
                let count = read_u32(r)? as usize;
                if count != groups.len() {
                    return Err(invalid(tr("lista de grupos no válida", "invalid list of groups")));
                }
                for group in &mut groups {
                    let place = read_u32(r)? as usize;
                    if place > count {
                        return Err(invalid(tr("grupo no válido", "invalid group")));
                    }
                    // Groups are numbered from one in the order they were listed.
                    group.parent = place as u64;
                }
                continue;
            }
            if &magic == PAPER_MAGIC && !paper_read {
                paper_read = true;
                paper_visible = read_u8(r)? & 1 != 0;
                continue;
            }
            if &magic == MASK_MAGIC && !masks_read {
                masks_read = true;
                let count = read_u32(r)? as usize;
                if count > layers.len() {
                    return Err(invalid(tr("lista de máscaras no válida", "invalid list of masks")));
                }
                // Stretches hidden outright share one tile.
                let mut hidden: Option<Arc<Tile>> = None;
                let mut values = vec![0u8; TILE * TILE * 2];
                for _ in 0..count {
                    let index = read_u32(r)? as usize;
                    let enabled = read_u8(r)? & 1 != 0;
                    let stored = read_u32(r)? as usize;
                    let layer = layers.get_mut(index).ok_or_else(|| invalid(tr("capa de máscara no válida", "invalid layer for a mask")))?;
                    let mut mask = Layer::new(layer.width, layer.height, "máscara");
                    mask.props.visible = enabled;
                    if stored > mask.tiles.len() {
                        return Err(invalid(tr("máscara no válida", "invalid mask")));
                    }
                    for _ in 0..stored {
                        let place = read_u32(r)? as usize;
                        let size = read_u32(r)? as u64;
                        if place >= mask.tiles.len() {
                            return Err(invalid(tr("máscara no válida", "invalid mask")));
                        }
                        let mut decoder = ZlibDecoder::new(r.by_ref().take(size));
                        decoder.read_exact(&mut values)?;
                        io::copy(&mut decoder, &mut io::sink())?;
                        io::copy(&mut decoder.into_inner(), &mut io::sink())?;
                        let amounts = values.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]]).min(ONE as u16));
                        let tile = if amounts.clone().all(|amount| amount as u32 == ONE) {
                            hidden
                                .get_or_insert_with(|| {
                                    Arc::new(Tile(vec![[0, 0, 0, ONE as u16]; TILE * TILE].into_boxed_slice().try_into().unwrap()))
                                })
                                .clone()
                        } else {
                            let mut tile = Tile::empty();
                            for (px, amount) in tile.0.iter_mut().zip(amounts) {
                                px[3] = amount;
                            }
                            Arc::new(tile)
                        };
                        mask.tiles[place] = Some(tile);
                    }
                    layer.mask = Some(Box::new(mask));
                }
                continue;
            }
            if &magic == TEXT_MAGIC && !texts_read {
                texts_read = true;
                let count = read_u32(r)? as usize;
                if count > layers.len() {
                    return Err(invalid(tr("lista de textos no válida", "invalid list of texts")));
                }
                for _ in 0..count {
                    let index = read_u32(r)? as usize;
                    let (x, y) = (read_u32(r)? as i32, read_u32(r)? as i32);
                    let size = f32::from_bits(read_u32(r)?);
                    let mut color = [0u8; 3];
                    r.read_exact(&mut color)?;
                    let mut string = |limit: usize| -> io::Result<String> {
                        let length = read_u32(r)? as usize;
                        if length > limit {
                            return Err(invalid(tr("texto no válido", "invalid text")));
                        }
                        let mut bytes = vec![0u8; length];
                        r.read_exact(&mut bytes)?;
                        String::from_utf8(bytes).map_err(|_| invalid(tr("texto no válido", "invalid text")))
                    };
                    let font = string(1024)?;
                    let content = string(1 << 20)?;
                    let layer = layers.get_mut(index).ok_or_else(|| invalid(tr("capa de texto no válida", "invalid layer for a text")))?;
                    if !size.is_finite() || size <= 0.0 {
                        return Err(invalid(tr("tamaño de texto no válido", "invalid text size")));
                    }
                    layer.text = Some(TextSpec { content, font, size, color, x, y });
                }
                continue;
            }
            if &magic != REFERENCES_MAGIC || !references.is_empty() {
                break; // something this version does not know
            }
            let count = read_u32(r)?;
            if count > 1024 {
                return Err(invalid(tr("lista de referencias no válida", "invalid list of references")));
            }
            for _ in 0..count {
                let name_len = read_u32(r)? as usize;
                if name_len > 4096 {
                    return Err(invalid(tr("nombre de referencia no válido", "invalid reference name")));
                }
                let mut name = vec![0u8; name_len];
                r.read_exact(&mut name)?;
                let name = String::from_utf8(name).map_err(|_| invalid(tr("nombre de referencia no válido", "invalid reference name")))?;
                let (w, h, size) = (read_u32(r)?, read_u32(r)?, read_u32(r)? as u64);
                if w == 0 || h == 0 || w > MAX_REFERENCE_SIDE || h > MAX_REFERENCE_SIDE {
                    return Err(invalid(tr("tamaño de referencia no válido", "invalid reference size")));
                }
                let mut rgba = vec![0u8; w as usize * h as usize * 4];
                let mut decoder = ZlibDecoder::new(r.by_ref().take(size));
                decoder.read_exact(&mut rgba)?;
                io::copy(&mut decoder, &mut io::sink())?;
                io::copy(&mut decoder.into_inner(), &mut io::sink())?;
                references.push(Reference { name, width: w as usize, height: h as usize, rgba: Arc::new(rgba) });
            }
        }
        Ok(Document::from_snapshot(ProjectSnapshot { width, height, paper, paper_visible, layers, groups, active_layer: active, references }))
    }
}
