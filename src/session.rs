//! One client connection: handshake, then the simple-query loop.
//!
//! Agreed in M1 step 6:
//! - Handshake: read startup packets in a loop.
//!   - `SslRequest` / `GssEncRequest` → send the single byte `N`, then read the next packet.
//!   - `CancelRequest` → close the connection (no cancel support in M1).
//!   - `Startup(_)` → send `R` (AuthenticationOk), `S` ×3 (`server_version` = `18.0`,
//!     `server_encoding` = `UTF8`, `client_encoding` = `UTF8`), `K`, `Z`.
//! - Query loop: read frontend messages until the connection ends.
//!   - `Q` → `exec::execute`:
//!     - `Rows` → `T`, one `D` per row, `C` (`SELECT <n>`), `Z`;
//!     - `Empty` → `I`, `Z`;
//!     - an error → `E` (severity ERROR, code/message/position from the `Error`), `Z`.
//!   - `X` → close.
//! - A fatal error (`Error::is_fatal`, e.g. a malformed message) → try to send `E` with severity
//!   FATAL (ignore a failed write), then close. `run` returns that error.

use std::io::Write;
use std::net::TcpStream;
use std::sync::Arc;

use crate::error::Error;
use crate::exec::{QueryResult, execute};
use crate::protocol::{
    Backend, Frontend, Severity, Startup, read_frontend, read_startup, write_backend,
};
use crate::server::Database;

enum Handshake {
    Ready,
    Cancelled,
}

pub struct Session {
    stream: TcpStream,
    #[allow(dead_code)] // first used in M2
    db: Arc<Database>,
}

impl Session {
    pub fn new(stream: TcpStream, db: Arc<Database>) -> Session {
        Session { stream, db }
    }

    /// Runs the connection to the end. `Ok(())` when the client sent `X` or a CancelRequest.
    pub fn run(mut self) -> Result<(), Error> {
        let result = self.serve_client();

        if let Err(e) = &result
            && e.is_fatal()
        {
            let _ = write_backend(
                &mut self.stream,
                &Backend::ErrorResponse {
                    severity: Severity::Fatal,
                    code: e.sqlstate().to_string(),
                    message: e.to_string(),
                    position: e.position(),
                },
            );
        }

        result
    }

    fn serve_client(&mut self) -> Result<(), Error> {
        match self.handshake()? {
            Handshake::Ready => {
                self.query_loop()?;
            }
            Handshake::Cancelled => {}
        }

        Ok(())
    }

    fn handshake(&mut self) -> Result<Handshake, Error> {
        loop {
            match read_startup(&mut self.stream)? {
                Startup::SslRequest | Startup::GssEncRequest => {
                    self.stream.write_all(b"N")?;
                }
                Startup::CancelRequest => return Ok(Handshake::Cancelled),
                Startup::Startup(_) => break,
            }
        }

        write_backend(&mut self.stream, &Backend::AuthenticationOk)?;
        write_backend(
            &mut self.stream,
            &Backend::ParameterStatus {
                name: "server_version".to_string(),
                value: "18.0".to_string(),
            },
        )?;
        write_backend(
            &mut self.stream,
            &Backend::ParameterStatus {
                name: "server_encoding".to_string(),
                value: "UTF8".to_string(),
            },
        )?;
        write_backend(
            &mut self.stream,
            &Backend::ParameterStatus {
                name: "client_encoding".to_string(),
                value: "UTF8".to_string(),
            },
        )?;
        write_backend(
            &mut self.stream,
            &Backend::BackendKeyData { pid: 0, secret: 0 },
        )?;
        write_backend(&mut self.stream, &Backend::ReadyForQuery)?;

        Ok(Handshake::Ready)
    }

    fn query_loop(&mut self) -> Result<(), Error> {
        loop {
            match read_frontend(&mut self.stream)? {
                Frontend::Terminate => return Ok(()),
                Frontend::Query(sql) => match execute(&sql) {
                    Ok(QueryResult::Rows { columns, rows }) => {
                        let description: Vec<(String, u32)> = columns
                            .iter()
                            .map(|(name, ty)| (name.clone(), ty.oid()))
                            .collect();
                        write_backend(&mut self.stream, &Backend::RowDescription(description))?;

                        for row in &rows {
                            let data_row: Vec<String> =
                                row.iter().map(|value| value.to_text()).collect();
                            write_backend(&mut self.stream, &Backend::DataRow(data_row))?;
                        }

                        let tag = format!("SELECT {}", rows.len());
                        write_backend(&mut self.stream, &Backend::CommandComplete(tag))?;
                    }
                    Ok(QueryResult::Empty) => {
                        write_backend(&mut self.stream, &Backend::EmptyQueryResponse)?;
                    }
                    Err(e) => {
                        write_backend(
                            &mut self.stream,
                            &Backend::ErrorResponse {
                                severity: Severity::Error,
                                code: e.sqlstate().to_string(),
                                message: e.to_string(),
                                position: e.position(),
                            },
                        )?;
                    }
                },
            }

            write_backend(&mut self.stream, &Backend::ReadyForQuery)?;
        }
    }
}
