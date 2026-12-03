//! Decode raster previews carried by OLE2FRAME without changing its saved OLE data.

use std::io::{Cursor, Read};
use std::sync::Arc;

use cadcraft_doc::{Drawing, Entity, EntityKind, Raster, RawTag, ole_raster_key};

use crate::raster;

const CFB_SIGNATURE: &[u8] = b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1";
const MAX_OLE_BYTES: usize = raster::MAX_IMAGE_BYTES + (16 << 20);

fn ole_bytes(tags: &[RawTag]) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    for tag in tags.iter().filter(|tag| tag.code == 310) {
        let hex = tag.value.trim();
        if hex.len() % 2 != 0 || !hex.is_ascii() || bytes.len().checked_add(hex.len() / 2)? > MAX_OLE_BYTES {
            return None;
        }
        for pair in hex.as_bytes().as_chunks::<2>().0 {
            let digits = std::str::from_utf8(pair).ok()?;
            bytes.push(u8::from_str_radix(digits, 16).ok()?);
        }
    }
    Some(bytes)
}

fn preview(tags: &[RawTag]) -> Option<Raster> {
    let bytes = ole_bytes(tags)?;
    let start = bytes.windows(CFB_SIGNATURE.len()).position(|part| part == CFB_SIGNATURE)?;
    let mut compound = cfb::CompoundFile::open(Cursor::new(&bytes[start..])).ok()?;
    let mut stream = compound.open_stream("/CONTENTS").ok()?;
    let mut image = Vec::new();
    stream.by_ref().take((raster::MAX_IMAGE_BYTES as u64) + 1).read_to_end(&mut image).ok()?;
    if image.len() > raster::MAX_IMAGE_BYTES {
        return None;
    }
    raster::decode(&image).ok()
}

fn raster_for(entity: &Entity) -> Option<(String, Arc<Raster>)> {
    let EntityKind::Unknown(unknown) = &entity.kind else { return None };
    if !unknown.is_ole_frame() {
        return None;
    }
    Some((ole_raster_key(entity.handle), Arc::new(preview(&unknown.tags)?)))
}

/// Load supported embedded previews once when a DXF or DWG opens. The OLE tags remain untouched.
pub(crate) fn load(drawing: &mut Drawing) {
    let found: Vec<_> = drawing
        .model
        .iter()
        .chain(drawing.layouts.iter().flat_map(|layout| layout.entities.iter()))
        .chain(drawing.blocks.values().flat_map(|block| block.entities.iter()))
        .filter_map(|entity| raster_for(entity))
        .collect();
    for (key, raster) in found {
        drawing.rasters.insert(&key, raster);
    }
}
