//! Design tables (plan phase 5): rows of named configurations, columns of
//! variables. Choosing a row sets the variables to its values, and the
//! steps that follow them change with them. Read from and written to CSV
//! and XLSX by `shapeit-table`; here a table is text cells.

use serde::{Deserialize, Serialize};

use crate::model::Document;
use crate::variables::{VariableError, bad_name};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TableRow {
    pub name: String,
    /// One per column; empty leaves the variable as it is.
    pub values: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DesignTable {
    /// The variables, in column order.
    pub columns: Vec<String>,
    pub rows: Vec<TableRow>,
    /// The row last applied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TableError {
    /// The header has no variable columns.
    NoColumns,
    /// A column header is not a variable name.
    BadColumn(String, &'static str),
    /// The same variable heads two columns.
    Twice(String),
    NoRows,
    NoRow(usize),
    Variable(VariableError),
}

impl std::fmt::Display for TableError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TableError::NoColumns => write!(f, "the first row names no variables"),
            TableError::BadColumn(n, why) => write!(f, "column {n}: {why}"),
            TableError::Twice(n) => write!(f, "{n} heads two columns"),
            TableError::NoRows => write!(f, "the table has no configurations"),
            TableError::NoRow(i) => write!(f, "there is no row {}", i + 1),
            TableError::Variable(e) => write!(f, "{e}"),
        }
    }
}

/// A cell as an expression: a number with a decimal comma becomes one with
/// a point; anything else is kept.
fn expression(cell: &str) -> String {
    let cell = cell.trim();
    match shapeit_numbers::parse(cell) {
        Ok(n) => shapeit_numbers::format(n, 12, false),
        Err(_) => cell.to_owned(),
    }
}

impl DesignTable {
    /// A table from a grid: the first row is the header, its first cell
    /// heads the names of the configurations, the others name variables.
    pub fn from_grid(grid: &[Vec<String>]) -> Result<Self, TableError> {
        let header = grid.first().ok_or(TableError::NoColumns)?;
        let columns: Vec<String> = header.iter().skip(1).map(|c| c.trim().to_owned()).collect();
        if columns.is_empty() {
            return Err(TableError::NoColumns);
        }
        for (i, name) in columns.iter().enumerate() {
            if let Some(why) = bad_name(name) {
                return Err(TableError::BadColumn(name.clone(), why));
            }
            if columns[..i].contains(name) {
                return Err(TableError::Twice(name.clone()));
            }
        }
        let rows: Vec<TableRow> = grid[1..]
            .iter()
            .enumerate()
            .map(|(i, row)| TableRow {
                name: row
                    .first()
                    .map(|n| n.trim().to_owned())
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| format!("{}", i + 1)),
                values: (0..columns.len())
                    .map(|c| row.get(c + 1).map(|v| expression(v)).unwrap_or_default())
                    .collect(),
            })
            .collect();
        if rows.is_empty() {
            return Err(TableError::NoRows);
        }
        Ok(Self {
            columns,
            rows,
            active: None,
        })
    }

    /// The grid to write: `first` heads the names column; numbers with a
    /// decimal comma when `comma`.
    pub fn to_grid(&self, first: &str, comma: bool) -> Vec<Vec<String>> {
        let mut grid = vec![
            std::iter::once(first.to_owned())
                .chain(self.columns.iter().cloned())
                .collect::<Vec<_>>(),
        ];
        for row in &self.rows {
            grid.push(
                std::iter::once(row.name.clone())
                    .chain(row.values.iter().map(|v| match v.parse::<f64>() {
                        Ok(n) => shapeit_numbers::format(n, 12, comma),
                        Err(_) => v.clone(),
                    }))
                    .collect(),
            );
        }
        grid
    }
}

impl Document {
    /// Sets the variables to row `index` of the table, adding the ones
    /// that are not there yet.
    pub fn apply_table_row(&mut self, index: usize) -> Result<(), TableError> {
        let table = self.table.clone().ok_or(TableError::NoRows)?;
        let row = table.rows.get(index).ok_or(TableError::NoRow(index))?;
        let before = self.clone();
        for (name, value) in table.columns.iter().zip(&row.values) {
            if value.trim().is_empty() {
                continue;
            }
            if let Err(e) = self.set_variable(name, value, None) {
                // All or nothing.
                *self = before;
                return Err(TableError::Variable(e));
            }
        }
        if let Some(t) = &mut self.table {
            t.active = Some(index);
        }
        crate::variables::refresh(self);
        Ok(())
    }

    /// A table of one row: every variable as it is now.
    pub fn table_from_variables(&mut self, row: &str) {
        let columns: Vec<String> = self.variables.iter().map(|v| v.name.clone()).collect();
        let values = self
            .variables
            .iter()
            .map(|v| v.expression.clone())
            .collect();
        self.table = Some(DesignTable {
            columns,
            rows: vec![TableRow {
                name: row.to_owned(),
                values,
            }],
            active: Some(0),
        });
    }

    /// Adds a row holding the variables' values now.
    pub fn add_table_row(&mut self, name: &str) {
        let values: Vec<String> = match &self.table {
            Some(t) => t
                .columns
                .iter()
                .map(|c| {
                    self.variables
                        .iter()
                        .find(|v| &v.name == c)
                        .map(|v| v.expression.clone())
                        .unwrap_or_default()
                })
                .collect(),
            None => return self.table_from_variables(name),
        };
        if let Some(t) = &mut self.table {
            t.rows.push(TableRow {
                name: name.to_owned(),
                values,
            });
            t.active = Some(t.rows.len() - 1);
        }
    }
}
