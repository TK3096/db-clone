//! sqllogictest harness (mentor-owned): runs every `tests/slt/**/*.slt` over the wire.
//!
//! Targets:
//! - default: an in-process db-clone server on a free port. Label `db-clone`.
//! - `SLT_TARGET=postgres`: a real Postgres at `SLT_HOST` (default `127.0.0.1`) and `SLT_PORT`
//!   (default `5432`), user `SLT_USER` (default `postgres`). Label `postgres`. This is the oracle:
//!   the same files must pass on PG 18, so every expected result is real Postgres behaviour.
//!
//! Divergences are written as a pair of records, one `onlyif postgres` and one `onlyif db-clone`,
//! with a `# divergence:` comment saying why.
//!
//! Each file gets a fresh connection. Values come back in text format. The empty string is shown
//! as `(empty)` (the sqllogictest-rs convention). Column types are not checked: the simple-query
//! protocol does not report them to the client.
//!
//! Run one target:  `cargo test --test slt`
//! Run the oracle:  `docker compose up -d && SLT_TARGET=postgres cargo test --test slt`

use std::fmt;
use std::path::{Path, PathBuf};
use std::thread;

use db_clone::server::{Config, Server};
use postgres::{Client, NoTls, SimpleQueryMessage};
use sqllogictest::{DBOutput, DefaultColumnType, Runner};

/// An error as the client sees it: SQLSTATE plus message.
#[derive(Debug)]
struct SltError {
    code: Option<String>,
    message: String,
}

impl fmt::Display for SltError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for SltError {}

impl From<postgres::Error> for SltError {
    fn from(err: postgres::Error) -> Self {
        match err.as_db_error() {
            Some(db) => SltError {
                code: Some(db.code().code().to_string()),
                message: db.message().to_string(),
            },
            None => SltError {
                code: None,
                message: err.to_string(),
            },
        }
    }
}

struct Conn {
    client: Client,
    engine: &'static str,
}

impl sqllogictest::DB for Conn {
    type Error = SltError;
    type ColumnType = DefaultColumnType;

    fn run(&mut self, sql: &str) -> Result<DBOutput<DefaultColumnType>, SltError> {
        let mut columns = None;
        let mut rows = Vec::new();
        for message in self.client.simple_query(sql)? {
            match message {
                SimpleQueryMessage::RowDescription(cols) => columns = Some(cols.len()),
                SimpleQueryMessage::Row(row) => rows.push(
                    (0..row.len())
                        .map(|i| match row.get(i) {
                            None => "NULL".to_string(),
                            Some("") => "(empty)".to_string(),
                            Some(v) => v.to_string(),
                        })
                        .collect(),
                ),
                _ => {}
            }
        }
        Ok(match columns {
            Some(n) => DBOutput::Rows {
                types: vec![DefaultColumnType::Any; n],
                rows,
            },
            None => DBOutput::StatementComplete(0),
        })
    }

    fn engine_name(&self) -> &str {
        self.engine
    }

    fn error_sql_state(err: &SltError) -> Option<String> {
        err.code.clone()
    }
}

/// Where to connect, and the label for `onlyif`/`skipif`.
fn target() -> (String, &'static str) {
    let env = |name: &str, default: &str| std::env::var(name).unwrap_or_else(|_| default.into());
    if env("SLT_TARGET", "db-clone") == "postgres" {
        let url = format!(
            "host={} port={} user={} connect_timeout=5",
            env("SLT_HOST", "127.0.0.1"),
            env("SLT_PORT", "5432"),
            env("SLT_USER", "postgres"),
        );
        return (url, "postgres");
    }

    let server = Server::bind(Config {
        port: 0,
        data_dir: PathBuf::from("unused-in-m1"),
    })
    .unwrap();
    let addr = server.local_addr();
    thread::spawn(move || server.serve());
    let url = format!(
        "host={} port={} user=slt connect_timeout=5",
        addr.ip(),
        addr.port()
    );
    (url, "db-clone")
}

fn slt_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            slt_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "slt") {
            out.push(path);
        }
    }
}

#[test]
fn sqllogictest() {
    let (url, label) = target();
    let mut files = Vec::new();
    slt_files(Path::new("tests/slt"), &mut files);
    files.sort();
    assert!(!files.is_empty(), "no .slt files under tests/slt");

    let mut failures = Vec::new();
    for file in &files {
        let url = url.clone();
        let mut runner = Runner::new(move || {
            let url = url.clone();
            async move {
                Ok::<_, SltError>(Conn {
                    client: Client::connect(&url, NoTls)?,
                    engine: label,
                })
            }
        });
        runner.add_label(label);
        if let Err(e) = runner.run_file(file) {
            failures.push(format!("{}", e.display(false)));
        }
    }

    assert!(
        failures.is_empty(),
        "{} of {} .slt files failed on {label}:\n\n{}",
        failures.len(),
        files.len(),
        failures.join("\n")
    );
}
