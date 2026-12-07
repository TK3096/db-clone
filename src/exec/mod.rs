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
use crate::exec::eval::{column_name, eval};
use crate::sql::ast::Statement;
use crate::sql::parser::parse;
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
    match parse(sql)? {
        Statement::Empty => Ok(QueryResult::Empty),
        Statement::Select(exprs) => {
            let row: Vec<Value> = exprs.iter().map(eval).collect::<Result<_, _>>()?;
            let columns = exprs
                .iter()
                .zip(row.iter())
                .map(|(expr, value)| (column_name(expr), value.data_type()))
                .collect();

            Ok(QueryResult::Rows {
                columns,
                rows: vec![row],
            })
        }
    }
}
