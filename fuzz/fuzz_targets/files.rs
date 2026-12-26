//! Any bytes as every file ShapeIt brings in besides STEP and its own:
//! meshes (STL, OBJ, PLY, 3MF, glTF/GLB), scans (PLY, E57), drawings (DXF,
//! SVG), boards (KiCad, IDF) and pictures to trace. The first byte picks the
//! reader; each answers or refuses, never crashes, and a mesh read goes on
//! through repair and recognition as an import would. Seeds:
//! `tests/corpus/files/`.
#![no_main]

use libfuzzer_sys::fuzz_target;
use shapeit_io::{Format, Holds};

fuzz_target!(|data: &[u8]| {
    let Some((&pick, bytes)) = data.split_first() else {
        return;
    };
    match pick % 4 {
        0 => {
            let readable: Vec<Format> = Format::ALL
                .iter()
                .copied()
                .filter(|f| matches!(f.holds(), Holds::Meshes | Holds::Scans | Holds::Drawing))
                .collect();
            let format = readable[usize::from(pick / 4) % readable.len()];
            let _ = shapeit_document::import::read(
                format,
                bytes,
                &|_| None,
                &shapeit_document::import::MeshOptions::default(),
            );
            let _ = shapeit_io::read_scan(format, bytes);
            let _ = shapeit_io::read_drawing(format, bytes);
        }
        1 => {
            if let Ok(board) = shapeit_io::board::read_kicad(bytes) {
                let _ = shapeit_document::import::board_shape(&board);
            }
        }
        2 => {
            if let Ok(board) = shapeit_io::board::read_idf(bytes) {
                let _ = shapeit_document::import::board_shape(&board);
            }
        }
        3 if pick & 4 == 0 => {
            // A drawing a part is made from (DXF or vector PDF).
            if let Ok(reading) = shapeit_reconstruct::read_file(bytes) {
                let _ = shapeit_reconstruct::build(&reading, &Default::default());
            }
        }
        _ => {
            let _ = shapeit_io::trace::trace(bytes, &shapeit_io::trace::Options::default());
        }
    }
});
