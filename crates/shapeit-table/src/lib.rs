//! Tables as a grid of text cells, read from and written to CSV and XLSX
//! (plan phase 5, design tables). Numbers keep the text they were typed
//! as, with either decimal separator; the document decides what they mean.

use std::io::Cursor;

/// Rows of cells; the first row is the header.
pub type Grid = Vec<Vec<String>>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableError {
    /// Not a spreadsheet this program reads.
    NotATable(String),
    /// More than this many cells: a design table is small.
    TooLarge,
    Empty,
}

impl std::fmt::Display for TableError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TableError::NotATable(why) => write!(f, "not a table: {why}"),
            TableError::TooLarge => write!(f, "the table is too large"),
            TableError::Empty => write!(f, "the table is empty"),
        }
    }
}

/// The most cells a table may have.
pub const MAX_CELLS: usize = 100_000;

/// Reads CSV: `;`, `,` or tab between cells, whichever the header uses
/// most; quotes as in RFC 4180. A UTF-8 byte order mark is skipped.
pub fn read_csv(text: &str) -> Result<Grid, TableError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let header = text.lines().next().unwrap_or("");
    let separator = [';', '\t', ',']
        .into_iter()
        .max_by_key(|c| header.matches(*c).count())
        .unwrap_or(';');
    let mut grid: Grid = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut cells = 0usize;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cell.push('"');
                } else {
                    quoted = false;
                }
            } else {
                cell.push(c);
            }
            continue;
        }
        match c {
            '"' if cell.is_empty() => quoted = true,
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut cell));
                grid.push(std::mem::take(&mut row));
            }
            c if c == separator => {
                row.push(std::mem::take(&mut cell));
                cells += 1;
                if cells > MAX_CELLS {
                    return Err(TableError::TooLarge);
                }
            }
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        grid.push(row);
    }
    tidy(grid)
}

/// Writes CSV with `;` between cells when `comma` is the decimal
/// separator (as spreadsheets in Russian expect), `,` otherwise.
pub fn write_csv(grid: &Grid, comma: bool) -> String {
    let separator = if comma { ';' } else { ',' };
    let mut out = String::new();
    for row in grid {
        let line: Vec<String> = row
            .iter()
            .map(|cell| {
                if cell.contains([separator, '"', '\n', '\r']) {
                    format!("\"{}\"", cell.replace('"', "\"\""))
                } else {
                    cell.clone()
                }
            })
            .collect();
        out.push_str(&line.join(&separator.to_string()));
        out.push_str("\r\n");
    }
    out
}

/// Reads the first worksheet of an XLSX workbook.
pub fn read_xlsx(bytes: &[u8]) -> Result<Grid, TableError> {
    use calamine::{Data, Reader, Xlsx};
    let wrong = |e: calamine::XlsxError| TableError::NotATable(e.to_string());
    let mut book: Xlsx<_> = Xlsx::new(Cursor::new(bytes)).map_err(wrong)?;
    let range = book
        .worksheet_range_at(0)
        .ok_or(TableError::Empty)?
        .map_err(wrong)?;
    let (height, width) = range.get_size();
    if height.saturating_mul(width) > MAX_CELLS {
        return Err(TableError::TooLarge);
    }
    let grid = range
        .rows()
        .map(|row| {
            row.iter()
                .map(|cell| match cell {
                    Data::Empty => String::new(),
                    Data::Float(f) => format_number(*f),
                    #[allow(clippy::cast_precision_loss)]
                    Data::Int(i) => format_number(*i as f64),
                    other => other.to_string(),
                })
                .collect()
        })
        .collect();
    tidy(grid)
}

/// Writes a workbook of one sheet; cells that read as numbers are
/// written as numbers.
pub fn write_xlsx(grid: &Grid) -> Result<Vec<u8>, TableError> {
    let wrong = |e: rust_xlsxwriter::XlsxError| TableError::NotATable(e.to_string());
    let mut book = rust_xlsxwriter::Workbook::new();
    let sheet = book.add_worksheet();
    for (r, row) in grid.iter().enumerate() {
        let r = u32::try_from(r).map_err(|_| TableError::TooLarge)?;
        for (c, cell) in row.iter().enumerate() {
            let c = u16::try_from(c).map_err(|_| TableError::TooLarge)?;
            match cell.replace(',', ".").parse::<f64>() {
                Ok(n) if r > 0 && n.is_finite() => sheet.write_number(r, c, n).map_err(wrong)?,
                _ => sheet.write_string(r, c, cell).map_err(wrong)?,
            };
        }
    }
    book.save_to_buffer().map_err(wrong)
}

/// A number without needless zeros: 2.5, 10.
fn format_number(n: f64) -> String {
    let text = format!("{n}");
    text.strip_suffix(".0").map_or(text.clone(), str::to_owned)
}

/// Trims cells, drops empty rows, and refuses a table with no header.
fn tidy(grid: Grid) -> Result<Grid, TableError> {
    let grid: Grid = grid
        .into_iter()
        .map(|row| {
            row.into_iter()
                .map(|c| c.trim().to_owned())
                .collect::<Vec<_>>()
        })
        .filter(|row| row.iter().any(|c| !c.is_empty()))
        .collect();
    if grid.is_empty() {
        return Err(TableError::Empty);
    }
    Ok(grid)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn csv_with_semicolons_quotes_and_commas_reads_and_round_trips() {
        let text = "\u{feff}Исполнение;wall;height\r\n\"Малый; лёгкий\";2,5;40\r\nБольшой;3;\"6\"\"0\"\r\n\r\n";
        let grid = read_csv(text).unwrap();
        assert_eq!(grid[0], ["Исполнение", "wall", "height"]);
        assert_eq!(grid[1], ["Малый; лёгкий", "2,5", "40"]);
        assert_eq!(grid[2], ["Большой", "3", "6\"0"]);
        assert_eq!(grid.len(), 3);
        assert_eq!(read_csv(&write_csv(&grid, true)).unwrap(), grid);
        assert_eq!(read_csv("a,b\n1.5,2\n").unwrap()[1], ["1.5", "2"]);
    }

    #[test]
    fn xlsx_round_trips() {
        let grid: Grid = vec![
            vec!["name".into(), "wall".into(), "note".into()],
            vec!["small".into(), "2.5".into(), "light".into()],
            vec!["big".into(), "10".into(), String::new()],
        ];
        let bytes = write_xlsx(&grid).unwrap();
        let back = read_xlsx(&bytes).unwrap();
        assert_eq!(back[0], grid[0]);
        assert_eq!(back[1], grid[1]);
        assert_eq!(back[2][..2], grid[2][..2]);
        assert!(read_xlsx(b"not a zip").is_err());
        assert_eq!(read_csv("\n\n"), Err(TableError::Empty));
    }
}
