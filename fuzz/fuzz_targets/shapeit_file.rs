//! Any bytes as a `.shapeit` file: the reader answers with a document or
//! an error, never a crash, and a document it accepts saves and reads back
//! the same. Seeds: `tests/corpus/shapeit/`.
#![no_main]

use std::io::Cursor;

use libfuzzer_sys::fuzz_target;
use shapeit_document::file;

fuzz_target!(|data: &[u8]| {
    if let Ok(document) = file::from_reader(Cursor::new(data)) {
        let bytes = file::to_bytes(&document).expect("an accepted document saves");
        let again = file::from_reader(Cursor::new(bytes)).expect("a saved document reads");
        assert_eq!(again, document);
    }
});
