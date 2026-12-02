//! SQL values and their types. Bottom module: depends on nothing else in the crate.
//!
//! STUB (mentor): API agreed in M1 step 4. Bodies are `todo!()`; fill them in.

/// A runtime SQL value. No `NULL` until the language can produce one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Int4(i32),
    Int8(i64),
    Text(String),
    Bool(bool),
}

/// A SQL type, without a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataType {
    Int4,
    Int8,
    Text,
    Bool,
}

impl Value {
    pub fn data_type(&self) -> DataType {
        todo!()
    }

    /// Postgres text output format, as sent in a DataRow: `3`, `-3`, `hi`, `t` / `f`.
    pub fn to_text(&self) -> String {
        todo!()
    }
}

impl DataType {
    /// The `pg_type` OID: bool 16, int8 20, int4 23, text 25.
    pub fn oid(&self) -> u32 {
        todo!()
    }

    /// The SQL name used in error messages: `integer`, `bigint`, `text`, `boolean`.
    pub fn name(&self) -> &'static str {
        todo!()
    }
}
