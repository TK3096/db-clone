//! Wire codec for the Postgres v3 protocol: bytes ⇄ messages. Knows nothing about SQL,
//! `Value` or the engine's `Error` kinds beyond `Io` and `Protocol`.
//!
//! STUB (mentor): API agreed in M1 step 5. Bodies are `todo!()`; fill them in.
//!
//! Agreed behaviour (PG docs 54.7, `research/psql-wire-protocol.md`):
//! - All integers are big-endian. A length counts itself (4 bytes) but not the type byte.
//! - Startup packets have no type byte: `Int32 len, Int32 code, body`.
//!   Codes: SSLRequest 80877103, GSSENCRequest 80877104, CancelRequest 80877102 (body: pid, key),
//!   StartupMessage 196608 (protocol 3.0; body: `name\0value\0`... then a final `\0`).
//! - Frontend messages: `Byte1 type, Int32 len, body`. M1 reads `Q` (`query\0`) and `X`.
//! - Errors: EOF anywhere → `Error::Io` (from `read_exact`). Anything malformed → `Error::Protocol`:
//!   unknown type byte or startup code, a length below the minimum or above `MAX_MESSAGE_LEN`
//!   (checked before allocating), a missing `\0`, a string that is not UTF-8, or bytes left over.
//! - RowDescription fields: table OID 0, attnum 0, typlen from the type OID
//!   (16 → 1, 20 → 8, 23 → 4, 25 → -1, anything else → -1), typmod -1, format 0 (text).
//! - ErrorResponse fields in order: `S`, `V` (both the severity), `C`, `M`, then `P` if present,
//!   then a final `\0`.

use std::collections::HashMap;
use std::io::{Read, Write};

use crate::error::Error;

/// Largest accepted length field (startup or frontend). Guards against huge allocations.
pub const MAX_MESSAGE_LEN: usize = 1024 * 1024;

/// First packet(s) on a connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Startup {
    SslRequest,
    GssEncRequest,
    CancelRequest,
    /// Parameters such as `user`, `database`, `application_name`.
    Startup(HashMap<String, String>),
}

/// Client → server, after startup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Frontend {
    /// `Q`: simple query. The SQL text, without the trailing `\0`.
    Query(String),
    /// `X`
    Terminate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    /// `ERROR`: the statement failed; the session continues.
    Error,
    /// `FATAL`: the connection is closed after this message.
    Fatal,
}

/// Server → client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Backend {
    /// `R` with code 0.
    AuthenticationOk,
    /// `S`
    ParameterStatus { name: String, value: String },
    /// `K`
    BackendKeyData { pid: u32, secret: u32 },
    /// `Z` with status `I` (idle). No transactions in M1.
    ReadyForQuery,
    /// `T`: one `(name, type OID)` per column.
    RowDescription(Vec<(String, u32)>),
    /// `D`: one value per column, already in text format. No NULL in M1.
    DataRow(Vec<String>),
    /// `C`: e.g. `SELECT 1`.
    CommandComplete(String),
    /// `I`
    EmptyQueryResponse,
    /// `E`
    ErrorResponse {
        severity: Severity,
        /// SQLSTATE, e.g. `42601`.
        code: String,
        message: String,
        /// 1-based char offset into the query (field `P`).
        position: Option<usize>,
    },
}

/// Reads one startup-phase packet.
pub fn read_startup(r: &mut impl Read) -> Result<Startup, Error> {
    let _ = r;
    todo!()
}

/// Reads one frontend message.
pub fn read_frontend(r: &mut impl Read) -> Result<Frontend, Error> {
    let _ = r;
    todo!()
}

/// Writes one backend message.
pub fn write_backend(w: &mut impl Write, msg: &Backend) -> Result<(), Error> {
    let _ = (w, msg);
    todo!()
}
