//! Execution: turning SQL text into a result the session can send.
//!
//! Agreed in M1 step 6:
//! - `execute` parses, then evaluates **every** expression before returning, so an error
//!   never follows a half-sent result (`E` is never preceded by `T`).
//! - `SELECT e1, e2, ...` → `Rows` with one column per expression, named by
//!   `eval::column_name`, typed by the evaluated value, and exactly one row.
//! - `Statement::Empty` → `QueryResult::Empty`.

pub mod eval;

use crate::error::Error;
use crate::types::{DataType, Value};

/// What a query produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueryResult {
    /// `T`, one `D` per row, then `C` with `SELECT <rows.len()>`.
    Rows {
        columns: Vec<(String, DataType)>,
        rows: Vec<Vec<Value>>,
    },
    /// `I`: the query had no statement.
    Empty,
}

/// Parses and runs one query.
pub fn execute(sql: &str) -> Result<QueryResult, Error> {
    todo!()
}
