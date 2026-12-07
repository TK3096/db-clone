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

use std::net::TcpStream;
use std::sync::Arc;

use crate::error::Error;
use crate::server::Database;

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
    pub fn run(self) -> Result<(), Error> {
        todo!()
    }
}
