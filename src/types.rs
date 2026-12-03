//! SQL values and their types. Bottom module: depends on nothing else in the crate.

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
        match self {
            Value::Int4(_) => DataType::Int4,
            Value::Int8(_) => DataType::Int8,
            Value::Text(_) => DataType::Text,
            Value::Bool(_) => DataType::Bool,
        }
    }

    /// Postgres text output format, as sent in a DataRow: `3`, `-3`, `hi`, `t` / `f`.
    pub fn to_text(&self) -> String {
        match self {
            Value::Bool(value) => if *value { "t" } else { "f" }.to_string(),
            Value::Int4(value) => value.to_string(),
            Value::Int8(value) => value.to_string(),
            Value::Text(value) => value.to_string(),
        }
    }
}

impl DataType {
    /// The `pg_type` OID: bool 16, int8 20, int4 23, text 25.
    pub fn oid(&self) -> u32 {
        match self {
            DataType::Bool => 16,
            DataType::Int8 => 20,
            DataType::Int4 => 23,
            DataType::Text => 25,
        }
    }

    /// The SQL name used in error messages: `integer`, `bigint`, `text`, `boolean`.
    pub fn name(&self) -> &'static str {
        match self {
            DataType::Bool => "boolean",
            DataType::Int8 => "bigint",
            DataType::Int4 => "integer",
            DataType::Text => "text",
        }
    }
}
