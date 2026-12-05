//! Wire codec for the Postgres v3 protocol: bytes ⇄ messages. Knows nothing about SQL,
//! `Value` or the engine's `Error` kinds beyond `Io` and `Protocol`.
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
const SSL_REQUEST_CODE: i32 = 80877103;
const GSS_ENC_REQUEST_CODE: i32 = 80877104;
const CANCEL_REQUEST_CODE: i32 = 80877102;
const PROTOCOL_VERSION_3_CODE: i32 = 196608;
const STARTUP_LAYOUT_ERROR: &str =
    "invalid startup packet layout: expected terminator as last byte";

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
    let len = read_i32(r)?;

    if len < 8 || (len as usize) > MAX_MESSAGE_LEN {
        return Err(Error::Protocol("invalid message length".to_string()));
    }

    let code = read_i32(r)?;
    let mut body = vec![0u8; (len - 8) as usize];
    r.read_exact(&mut body)?;

    match code {
        SSL_REQUEST_CODE if body.is_empty() => Ok(Startup::SslRequest),
        GSS_ENC_REQUEST_CODE if body.is_empty() => Ok(Startup::GssEncRequest),
        CANCEL_REQUEST_CODE if body.len() == 8 => Ok(Startup::CancelRequest),
        PROTOCOL_VERSION_3_CODE => {
            let mut params = HashMap::new();
            let mut rest = &body[..];

            loop {
                match rest.first() {
                    None => {
                        return Err(Error::Protocol(STARTUP_LAYOUT_ERROR.to_string()));
                    }
                    Some(&0) => {
                        if rest.len() != 1 {
                            return Err(Error::Protocol(STARTUP_LAYOUT_ERROR.to_string()));
                        }

                        break;
                    }
                    Some(_) => {
                        let (name, r) = take_cstr(rest)?;
                        let (value, r) = take_cstr(r)?;

                        params.insert(name, value);
                        rest = r;
                    }
                }
            }

            Ok(Startup::Startup(params))
        }
        SSL_REQUEST_CODE | GSS_ENC_REQUEST_CODE | CANCEL_REQUEST_CODE => Err(Error::Protocol(
            "invalid length of startup packet".to_string(),
        )),
        _ => Err(Error::Protocol(format!("invalid startup code {code}"))),
    }
}

fn take_cstr(bytes: &[u8]) -> Result<(String, &[u8]), Error> {
    let i = bytes
        .iter()
        .position(|&b| b == 0)
        .ok_or_else(|| Error::Protocol("invalid string in message".to_string()))?;
    let s = std::str::from_utf8(&bytes[..i])
        .map_err(|_| Error::Protocol("invalid UTF-8".to_string()))?;

    Ok((s.to_string(), &bytes[i + 1..]))
}

/// Reads one frontend message.
pub fn read_frontend(r: &mut impl Read) -> Result<Frontend, Error> {
    let tag = read_u8(r)?;
    let len = read_i32(r)?;

    if len < 4 || (len as usize) > MAX_MESSAGE_LEN {
        return Err(Error::Protocol("invalid message length".to_string()));
    }

    let mut body = vec![0u8; (len - 4) as usize];
    r.read_exact(&mut body)?;

    match tag {
        b'X' if body.is_empty() => Ok(Frontend::Terminate),
        b'Q' => {
            let (query, rest) = take_cstr(&body)?;

            if !rest.is_empty() {
                return Err(Error::Protocol("invalid string in message".to_string()));
            }

            Ok(Frontend::Query(query))
        }
        _ => Err(Error::Protocol(format!(
            "invalid frontend message type {tag}"
        ))),
    }
}

fn read_u8(r: &mut impl Read) -> Result<u8, Error> {
    let mut buf = [0u8; 1];
    r.read_exact(&mut buf)?;

    Ok(buf[0])
}

fn read_i32(r: &mut impl Read) -> Result<i32, Error> {
    let mut buf = [0u8; 4];
    r.read_exact(&mut buf)?;

    Ok(i32::from_be_bytes(buf))
}

/// Writes one backend message.
pub fn write_backend(w: &mut impl Write, msg: &Backend) -> Result<(), Error> {
    let mut body: Vec<u8> = Vec::new();

    let tag = match msg {
        Backend::AuthenticationOk => {
            put_i32(&mut body, 0);

            b'R'
        }
        Backend::ParameterStatus { name, value } => {
            put_cstr(&mut body, name);
            put_cstr(&mut body, value);

            b'S'
        }
        Backend::BackendKeyData { pid, secret } => {
            body.extend_from_slice(&pid.to_be_bytes());
            body.extend_from_slice(&secret.to_be_bytes());

            b'K'
        }
        Backend::ReadyForQuery => {
            body.push(b'I');

            b'Z'
        }
        Backend::RowDescription(columns) => {
            put_i16(&mut body, columns.len() as i16);

            for (name, oid) in columns {
                put_cstr(&mut body, name);
                put_i32(&mut body, 0);
                put_i16(&mut body, 0);
                put_i32(&mut body, *oid as i32);
                put_i16(&mut body, typlen(*oid));
                put_i32(&mut body, -1);
                put_i16(&mut body, 0);
            }

            b'T'
        }
        Backend::DataRow(values) => {
            put_i16(&mut body, values.len() as i16);

            for value in values {
                put_i32(&mut body, value.len() as i32);
                body.extend_from_slice(value.as_bytes());
            }

            b'D'
        }
        Backend::CommandComplete(command_tag) => {
            put_cstr(&mut body, command_tag);

            b'C'
        }
        Backend::EmptyQueryResponse => b'I',
        Backend::ErrorResponse {
            severity,
            code,
            message,
            position,
        } => {
            let sev = match severity {
                Severity::Error => "ERROR",
                Severity::Fatal => "FATAL",
            };

            body.push(b'S');
            put_cstr(&mut body, sev);

            body.push(b'V');
            put_cstr(&mut body, sev);

            body.push(b'C');
            put_cstr(&mut body, code);

            body.push(b'M');
            put_cstr(&mut body, message);

            if let Some(p) = position {
                body.push(b'P');
                put_cstr(&mut body, &p.to_string());
            }

            body.push(0);

            b'E'
        }
    };

    w.write_all(&[tag])?;

    let len = (4 + body.len()) as i32;
    w.write_all(&len.to_be_bytes())?;

    w.write_all(&body)?;

    Ok(())
}

fn put_cstr(body: &mut Vec<u8>, s: &str) {
    body.extend_from_slice(s.as_bytes());
    body.push(0);
}

fn typlen(oid: u32) -> i16 {
    match oid {
        16 => 1,
        20 => 8,
        23 => 4,
        _ => -1,
    }
}

fn put_i16(body: &mut Vec<u8>, n: i16) {
    body.extend_from_slice(&n.to_be_bytes());
}

fn put_i32(body: &mut Vec<u8>, n: i32) {
    body.extend_from_slice(&n.to_be_bytes());
}
