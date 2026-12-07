//! M1 step 6: server + session (mentor-owned tests).
//!
//! Expected messages and codes were checked against PostgreSQL 18 (`compose.yaml`).

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use db_clone::error::Error;
use db_clone::exec::{QueryResult, execute};
use db_clone::server::{Config, Server};
use db_clone::sql::ast::Statement;
use db_clone::sql::parser::parse;
use db_clone::types::{DataType, Value};
use postgres::{Client, NoTls, SimpleQueryMessage};

// --- helpers --------------------------------------------------------------------------------

/// Starts a server on a free port in a background thread and returns its address.
fn start_server() -> SocketAddr {
    let server = Server::bind(Config {
        port: 0,
        data_dir: PathBuf::from("unused-in-m1"),
    })
    .unwrap();
    let addr = server.local_addr();
    thread::spawn(move || server.serve());
    addr
}

fn connect(addr: SocketAddr) -> Client {
    let url = format!(
        "host={} port={} user=postgres connect_timeout=5",
        addr.ip(),
        addr.port()
    );
    Client::connect(&url, NoTls).unwrap_or_else(|e| panic!("connect failed: {e}"))
}

/// Runs `sql` with the simple-query protocol and returns the rows as text.
fn rows(client: &mut Client, sql: &str) -> Vec<Vec<String>> {
    client
        .simple_query(sql)
        .unwrap_or_else(|e| panic!("{sql:?} failed: {e}"))
        .into_iter()
        .filter_map(|m| match m {
            SimpleQueryMessage::Row(row) => Some(
                (0..row.len())
                    .map(|i| row.get(i).unwrap().to_string())
                    .collect(),
            ),
            _ => None,
        })
        .collect()
}

fn raw_connect(addr: SocketAddr) -> TcpStream {
    let stream = TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    stream
}

fn startup_packet(code: i32, body: &[u8]) -> Vec<u8> {
    let mut out = (8 + body.len() as i32).to_be_bytes().to_vec();
    out.extend(code.to_be_bytes());
    out.extend(body);
    out
}

fn startup_message() -> Vec<u8> {
    startup_packet(196608, b"user\0postgres\0\0")
}

fn message(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    out.extend((4 + body.len() as i32).to_be_bytes());
    out.extend(body);
    out
}

/// Reads one backend message: `(tag, body)`.
fn read_message(stream: &mut TcpStream) -> (u8, Vec<u8>) {
    let mut header = [0u8; 5];
    stream.read_exact(&mut header).unwrap();
    let len = i32::from_be_bytes(header[1..5].try_into().unwrap()) as usize;
    let mut body = vec![0u8; len - 4];
    stream.read_exact(&mut body).unwrap();
    (header[0], body)
}

/// Splits an ErrorResponse body into `(field type, value)` pairs.
fn error_fields(body: &[u8]) -> Vec<(char, String)> {
    let mut fields = Vec::new();
    let mut rest = body;
    while rest[0] != 0 {
        let end = rest.iter().position(|&b| b == 0).unwrap();
        fields.push((
            rest[0] as char,
            String::from_utf8(rest[1..end].to_vec()).unwrap(),
        ));
        rest = &rest[end + 1..];
    }
    fields
}

fn field(fields: &[(char, String)], ty: char) -> Option<&str> {
    fields
        .iter()
        .find(|(t, _)| *t == ty)
        .map(|(_, v)| v.as_str())
}

/// Asserts the server closed the connection (EOF, not a timeout).
fn assert_closed(stream: &mut TcpStream) {
    let mut buf = [0u8; 1];
    match stream.read(&mut buf) {
        Ok(0) => {}
        Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => {}
        other => panic!("expected the server to close the connection, got {other:?}"),
    }
}

/// Sends a StartupMessage and reads the handshake up to and including `Z`.
fn raw_handshake(stream: &mut TcpStream) -> Vec<(u8, Vec<u8>)> {
    stream.write_all(&startup_message()).unwrap();
    let mut messages = Vec::new();
    loop {
        let msg = read_message(stream);
        let done = msg.0 == b'Z';
        messages.push(msg);
        if done {
            return messages;
        }
    }
}

fn syntax_error(sql: &str) -> Error {
    match parse(sql) {
        Err(err @ Error::Syntax { .. }) => err,
        other => panic!("parse({sql:?}) should be a syntax error, got {other:?}"),
    }
}

// --- parser: empty queries and error text ---------------------------------------------------

#[test]
fn empty_queries_parse_to_empty() {
    for sql in [
        "",
        "   ",
        "\n\t",
        ";",
        "  ;  ",
        "-- just a comment",
        "-- c\n;",
    ] {
        assert_eq!(parse(sql).unwrap(), Statement::Empty, "{sql:?}");
    }
}

#[test]
fn a_statement_still_needs_select() {
    assert!(matches!(
        syntax_error("1"),
        Error::Syntax { position: 1, .. }
    ));
}

#[test]
fn syntax_error_quotes_the_token_as_written() {
    // PG 18 messages for the same input.
    let cases = [
        ("SELECT 1 2", "2"),
        ("SELECT 007 008", "008"),
        ("SELECT 1 + )", ")"),
        ("SELECT 1 + *", "*"),
        ("SELECT 1 (", "("),
        ("SELECT ,", ","),
        ("SELECT 1 'x'", "'x'"),
        ("SELECT 1 'it''s'", "'it''s'"),
        ("SELECT SELECT", "SELECT"),
    ];
    for (sql, token) in cases {
        let Error::Syntax { message, .. } = syntax_error(sql) else {
            unreachable!()
        };
        assert_eq!(
            message,
            format!("syntax error at or near \"{token}\""),
            "{sql:?}"
        );
    }
}

// --- execute --------------------------------------------------------------------------------

#[test]
fn execute_select() {
    assert_eq!(
        execute("SELECT 1 + 2, 'hi', TRUE, 2147483648").unwrap(),
        QueryResult::Rows {
            columns: vec![
                ("?column?".to_string(), DataType::Int4),
                ("?column?".to_string(), DataType::Text),
                ("?column?".to_string(), DataType::Bool),
                ("?column?".to_string(), DataType::Int8),
            ],
            rows: vec![vec![
                Value::Int4(3),
                Value::Text("hi".to_string()),
                Value::Bool(true),
                Value::Int8(2_147_483_648),
            ]],
        }
    );
}

#[test]
fn execute_empty() {
    assert_eq!(execute("").unwrap(), QueryResult::Empty);
    assert_eq!(execute(" ; ").unwrap(), QueryResult::Empty);
}

#[test]
fn execute_errors() {
    assert!(matches!(
        execute("SELECT 1 +"),
        Err(Error::Syntax { position: 11, .. })
    ));
    assert!(matches!(
        execute("SELECT 1 / 0"),
        Err(Error::DivisionByZero)
    ));
    // An error in a later column fails the whole query.
    assert!(matches!(
        execute("SELECT 1, 1 / 0"),
        Err(Error::DivisionByZero)
    ));
}

// --- Error → ErrorResponse fields -----------------------------------------------------------

#[test]
fn sqlstate_codes() {
    use db_clone::sql::ast::{BinaryOp, UnaryOp};
    let cases = [
        (
            Error::Syntax {
                message: "x".into(),
                position: 1,
            },
            "42601",
        ),
        (Error::NumericOutOfRange(DataType::Int4), "22003"),
        (
            Error::ValueOutOfRange {
                value: "9".into(),
                ty: DataType::Int8,
            },
            "22003",
        ),
        (Error::DivisionByZero, "22012"),
        (
            Error::UndefinedBinaryOperator {
                op: BinaryOp::Add,
                left: DataType::Bool,
                right: DataType::Int4,
            },
            "42883",
        ),
        (
            Error::UndefinedUnaryOperator {
                op: UnaryOp::Neg,
                operand: DataType::Bool,
            },
            "42883",
        ),
        (Error::Protocol("bad".into()), "08P01"),
        (Error::Io(std::io::Error::other("boom")), "58030"),
    ];
    for (err, code) in cases {
        assert_eq!(err.sqlstate(), code, "{err:?}");
    }
}

#[test]
fn position_only_for_syntax_errors() {
    let err = Error::Syntax {
        message: "x".into(),
        position: 7,
    };
    assert_eq!(err.position(), Some(7));
    assert_eq!(Error::DivisionByZero.position(), None);
    assert_eq!(Error::Protocol("bad".into()).position(), None);
}

#[test]
fn fatal_errors() {
    assert!(Error::Protocol("bad".into()).is_fatal());
    assert!(Error::Io(std::io::Error::other("boom")).is_fatal());
    assert!(!Error::DivisionByZero.is_fatal());
    assert!(
        !Error::Syntax {
            message: "x".into(),
            position: 1
        }
        .is_fatal()
    );
}

#[test]
fn syntax_error_display_is_the_bare_message() {
    // The position travels in field `P`, so the message (field `M`) must not repeat it.
    assert_eq!(
        syntax_error("SELECT 1 +").to_string(),
        "syntax error at end of input"
    );
}

#[test]
fn error_is_a_std_error() {
    fn takes_std_error(_: &dyn std::error::Error) {}
    takes_std_error(&Error::DivisionByZero);
}

// --- end to end: a real client --------------------------------------------------------------

#[test]
fn client_runs_a_select() {
    let mut client = connect(start_server());
    assert_eq!(
        rows(&mut client, "SELECT 1 + 2, 'hi', true"),
        vec![vec!["3", "hi", "t"]]
    );
}

#[test]
fn client_sees_column_names() {
    let mut client = connect(start_server());
    let messages = client.simple_query("SELECT 1, 2").unwrap();
    let SimpleQueryMessage::RowDescription(columns) = &messages[0] else {
        panic!("expected RowDescription first, got {:?}", messages[0]);
    };
    let names: Vec<&str> = columns.iter().map(|c| c.name()).collect();
    assert_eq!(names, ["?column?", "?column?"]);
}

#[test]
fn command_complete_counts_rows() {
    let mut client = connect(start_server());
    let messages = client.simple_query("SELECT 1").unwrap();
    assert!(
        matches!(
            messages.last(),
            Some(SimpleQueryMessage::CommandComplete(1))
        ),
        "got {messages:?}"
    );
}

#[test]
fn errors_reach_the_client_and_the_session_continues() {
    let mut client = connect(start_server());

    let err = client.simple_query("SELECT 1 / 0").unwrap_err();
    let db = err.as_db_error().expect("a server error");
    assert_eq!(db.severity(), "ERROR");
    assert_eq!(db.code().code(), "22012");
    assert_eq!(db.message(), "division by zero");
    assert!(db.position().is_none());

    // Same connection still works.
    assert_eq!(rows(&mut client, "SELECT 2"), vec![vec!["2"]]);
}

#[test]
fn syntax_errors_carry_a_position() {
    let mut client = connect(start_server());
    let err = client.simple_query("SELECT 1 +").unwrap_err();
    let db = err.as_db_error().expect("a server error");
    assert_eq!(db.code().code(), "42601");
    assert_eq!(db.message(), "syntax error at end of input");
    assert_eq!(
        db.position(),
        Some(&postgres::error::ErrorPosition::Original(11))
    );
}

#[test]
fn empty_query_then_more_queries() {
    let mut client = connect(start_server());
    assert!(rows(&mut client, "").is_empty());
    assert!(rows(&mut client, ";").is_empty());
    assert_eq!(rows(&mut client, "SELECT 3"), vec![vec!["3"]]);
}

#[test]
fn server_keeps_serving_after_a_client_leaves() {
    let addr = start_server();
    {
        let mut first = connect(addr);
        assert_eq!(rows(&mut first, "SELECT 1"), vec![vec!["1"]]);
    } // dropping the client sends `X`
    let mut second = connect(addr);
    assert_eq!(rows(&mut second, "SELECT 2"), vec![vec!["2"]]);
}

// --- end to end: raw bytes ------------------------------------------------------------------

#[test]
fn handshake_messages_in_order() {
    let mut stream = raw_connect(start_server());
    let messages = raw_handshake(&mut stream);
    let tags: Vec<char> = messages.iter().map(|(t, _)| *t as char).collect();
    assert_eq!(tags, ['R', 'S', 'S', 'S', 'K', 'Z']);

    assert_eq!(messages[0].1, 0i32.to_be_bytes()); // AuthenticationOk
    let params: Vec<&[u8]> = messages[1..4].iter().map(|(_, b)| b.as_slice()).collect();
    assert_eq!(
        params,
        [
            &b"server_version\x0018.0\0"[..],
            b"server_encoding\0UTF8\0",
            b"client_encoding\0UTF8\0",
        ]
    );
    assert_eq!(messages[5].1, b"I");
}

#[test]
fn ssl_and_gssenc_requests_are_refused_with_n() {
    let mut stream = raw_connect(start_server());
    for code in [80877103, 80877104] {
        stream.write_all(&startup_packet(code, &[])).unwrap();
        let mut answer = [0u8; 1];
        stream.read_exact(&mut answer).unwrap();
        assert_eq!(answer[0], b'N');
    }
    // The client may then start up normally on the same connection.
    let messages = raw_handshake(&mut stream);
    assert_eq!(messages.last().unwrap().0, b'Z');
}

#[test]
fn cancel_request_closes_the_connection() {
    let addr = start_server();
    let mut stream = raw_connect(addr);
    let mut body = 1234i32.to_be_bytes().to_vec();
    body.extend(5678i32.to_be_bytes());
    stream.write_all(&startup_packet(80877102, &body)).unwrap();
    assert_closed(&mut stream);

    // And the server is still up.
    let mut client = connect(addr);
    assert_eq!(rows(&mut client, "SELECT 1"), vec![vec!["1"]]);
}

#[test]
fn raw_query_round_trip() {
    let mut stream = raw_connect(start_server());
    raw_handshake(&mut stream);
    stream
        .write_all(&message(b'Q', b"SELECT 1, 'a'\0"))
        .unwrap();

    let tags: Vec<char> = (0..4)
        .map(|_| read_message(&mut stream).0 as char)
        .collect();
    assert_eq!(tags, ['T', 'D', 'C', 'Z']);
}

#[test]
fn raw_error_then_ready() {
    let mut stream = raw_connect(start_server());
    raw_handshake(&mut stream);
    stream
        .write_all(&message(b'Q', b"SELECT 1, 1 / 0\0"))
        .unwrap();

    // No `T` before the error: every column is evaluated first.
    let (tag, body) = read_message(&mut stream);
    assert_eq!(tag, b'E');
    let fields = error_fields(&body);
    assert_eq!(field(&fields, 'S'), Some("ERROR"));
    assert_eq!(field(&fields, 'C'), Some("22012"));
    assert_eq!(field(&fields, 'M'), Some("division by zero"));
    assert_eq!(read_message(&mut stream), (b'Z', b"I".to_vec()));
}

#[test]
fn raw_empty_query() {
    let mut stream = raw_connect(start_server());
    raw_handshake(&mut stream);
    stream.write_all(&message(b'Q', b"\0")).unwrap();
    assert_eq!(read_message(&mut stream), (b'I', vec![]));
    assert_eq!(read_message(&mut stream), (b'Z', b"I".to_vec()));
}

#[test]
fn terminate_closes_the_connection() {
    let mut stream = raw_connect(start_server());
    raw_handshake(&mut stream);
    stream.write_all(&message(b'X', &[])).unwrap();
    assert_closed(&mut stream);
}

#[test]
fn protocol_violation_is_fatal() {
    let addr = start_server();
    let mut stream = raw_connect(addr);
    raw_handshake(&mut stream);
    // `P` (Parse, extended protocol) is not supported in M1.
    stream.write_all(&message(b'P', b"\0\0\0\0\0")).unwrap();

    let (tag, body) = read_message(&mut stream);
    assert_eq!(tag, b'E');
    let fields = error_fields(&body);
    assert_eq!(field(&fields, 'S'), Some("FATAL"));
    assert_eq!(field(&fields, 'C'), Some("08P01"));
    assert_closed(&mut stream);

    // The server itself survives.
    let mut client = connect(addr);
    assert_eq!(rows(&mut client, "SELECT 1"), vec![vec!["1"]]);
}

#[test]
fn client_disconnecting_mid_session_does_not_stop_the_server() {
    let addr = start_server();
    {
        let mut stream = raw_connect(addr);
        raw_handshake(&mut stream);
        // Half a message, then hang up.
        stream.write_all(&[b'Q', 0, 0]).unwrap();
    }
    let mut client = connect(addr);
    assert_eq!(rows(&mut client, "SELECT 1"), vec![vec!["1"]]);
}
