//! Any bytes as a design table, CSV and XLSX (plan phase 5): a table or a
//! reason, never a panic, and a table read applies or is refused.
#![no_main]

use libfuzzer_sys::fuzz_target;
use shapeit_document::Document;
use shapeit_document::design_table::DesignTable;

fuzz_target!(|data: &[u8]| {
    let grids = [
        shapeit_table::read_xlsx(data).ok(),
        shapeit_table::read_csv(&String::from_utf8_lossy(data)).ok(),
    ];
    for grid in grids.into_iter().flatten() {
        let Ok(table) = DesignTable::from_grid(&grid) else {
            continue;
        };
        let mut d = Document::new();
        let rows = table.rows.len().min(4);
        d.table = Some(table);
        for i in 0..rows {
            let _ = d.apply_table_row(i);
        }
        if let Some(t) = &d.table {
            let back = t.to_grid("n", true);
            let _ = shapeit_table::write_csv(&back, true);
        }
    }
});
