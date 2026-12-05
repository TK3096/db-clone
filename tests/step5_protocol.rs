//! M1 step 5: wire codec (mentor-owned tests).
//!
//! Byte layouts follow PG docs 54.7 (Message Formats). All integers are big-endian.

use std::collections::HashMap;

use db_clone::error::Error;
use db_clone::protocol::{
    Backend, Frontend, MAX_MESSAGE_LEN, Severity, Startup, read_frontend, read_startup,
    write_backend,
};

// --- helpers --------------------------------------------------------------------------------

fn i16b(n: i16) -> Vec<u8> {
    n.to_be_bytes().to_vec()
}

fn i32b(n: i32) -> Vec<u8> {
    n.to_be_bytes().to_vec()
}

/// A startup packet: `Int32 len` (counting itself) + `Int32 code` + body.
fn startup_packet(code: i32, body: &[u8]) -> Vec<u8> {
    let mut out = i32b(8 + body.len() as i32);
    out.extend(i32b(code));
    out.extend(body);
    out
}

/// A typed message: `Byte1 tag` + `Int32 len` (counting itself, not the tag) + body.
fn message(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    out.extend(i32b(4 + body.len() as i32));
    out.extend(body);
    out
}

fn write(msg: &Backend) -> Vec<u8> {
    let mut out = Vec::new();
    write_backend(&mut out, msg).unwrap_or_else(|e| panic!("write_backend({msg:?}) failed: {e:?}"));
    out
}

fn assert_protocol_error<T: std::fmt::Debug>(result: Result<T, Error>, what: &str) {
    match result {
        Err(Error::Protocol(_)) => {}
        other => panic!("{what}: expected Error::Protocol, got {other:?}"),
    }
}

fn assert_eof<T: std::fmt::Debug>(result: Result<T, Error>, what: &str) {
    match result {
        Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {}
        other => panic!("{what}: expected Error::Io(UnexpectedEof), got {other:?}"),
    }
}

const SSL_REQUEST: i32 = 80877103;
const GSSENC_REQUEST: i32 = 80877104;
const CANCEL_REQUEST: i32 = 80877102;
const PROTOCOL_3_0: i32 = 196608;

// --- read_startup ---------------------------------------------------------------------------

#[test]
fn ssl_and_gssenc_requests() {
    let bytes = startup_packet(SSL_REQUEST, &[]);
    assert_eq!(read_startup(&mut &bytes[..]).unwrap(), Startup::SslRequest);

    let bytes = startup_packet(GSSENC_REQUEST, &[]);
    assert_eq!(
        read_startup(&mut &bytes[..]).unwrap(),
        Startup::GssEncRequest
    );
}

#[test]
fn cancel_request() {
    let mut body = i32b(1234);
    body.extend(i32b(5678));
    let bytes = startup_packet(CANCEL_REQUEST, &body);
    assert_eq!(
        read_startup(&mut &bytes[..]).unwrap(),
        Startup::CancelRequest
    );
}

#[test]
fn startup_message_with_params() {
    // What psql 17 sent over a pipe (research/psql-wire-protocol.md).
    let body = b"user\0demo\0database\0demo\0application_name\0psql\0\0";
    let bytes = startup_packet(PROTOCOL_3_0, body);
    let expected = HashMap::from([
        ("user".to_string(), "demo".to_string()),
        ("database".to_string(), "demo".to_string()),
        ("application_name".to_string(), "psql".to_string()),
    ]);
    assert_eq!(
        read_startup(&mut &bytes[..]).unwrap(),
        Startup::Startup(expected)
    );
}

#[test]
fn startup_message_with_no_params() {
    let bytes = startup_packet(PROTOCOL_3_0, b"\0");
    assert_eq!(
        read_startup(&mut &bytes[..]).unwrap(),
        Startup::Startup(HashMap::new())
    );
}

#[test]
fn psql_sequence_ssl_then_startup() {
    // Over TCP psql sends SSLRequest first, then (after our 'N') the StartupMessage.
    let mut bytes = startup_packet(SSL_REQUEST, &[]);
    bytes.extend(startup_packet(PROTOCOL_3_0, b"user\0demo\0\0"));
    let mut r = &bytes[..];
    assert_eq!(read_startup(&mut r).unwrap(), Startup::SslRequest);
    assert!(matches!(read_startup(&mut r).unwrap(), Startup::Startup(_)));
    assert!(r.is_empty(), "each read must consume exactly one packet");
}

#[test]
fn startup_unknown_code_is_a_protocol_error() {
    // e.g. protocol 2.0, or 3.2 (which psql 18 does not send by default).
    assert_protocol_error(
        read_startup(&mut &startup_packet(131072, b"\0")[..]),
        "protocol 2.0",
    );
    assert_protocol_error(
        read_startup(&mut &startup_packet(196610, b"\0")[..]),
        "protocol 3.2",
    );
}

#[test]
fn startup_bad_lengths_are_protocol_errors() {
    // Length below the 8-byte minimum.
    let mut bytes = i32b(4);
    bytes.extend(i32b(SSL_REQUEST));
    assert_protocol_error(read_startup(&mut &bytes[..]), "len 4");

    // Negative length.
    let mut bytes = i32b(-1);
    bytes.extend(i32b(SSL_REQUEST));
    assert_protocol_error(read_startup(&mut &bytes[..]), "len -1");

    // Huge length: must be rejected before allocating or reading the body.
    let mut bytes = i32b(MAX_MESSAGE_LEN as i32 + 1);
    bytes.extend(i32b(PROTOCOL_3_0));
    assert_protocol_error(read_startup(&mut &bytes[..]), "len above MAX_MESSAGE_LEN");

    // SSLRequest with a body.
    let bytes = startup_packet(SSL_REQUEST, &[0, 0, 0, 0]);
    assert_protocol_error(read_startup(&mut &bytes[..]), "SSLRequest with a body");
}

#[test]
fn startup_malformed_params_are_protocol_errors() {
    // Missing the final terminator.
    let bytes = startup_packet(PROTOCOL_3_0, b"user\0demo\0");
    assert_protocol_error(read_startup(&mut &bytes[..]), "no final \\0");

    // A name with no value.
    let bytes = startup_packet(PROTOCOL_3_0, b"user\0");
    assert_protocol_error(read_startup(&mut &bytes[..]), "name without value");

    // Bytes after the final terminator.
    let bytes = startup_packet(PROTOCOL_3_0, b"user\0demo\0\0x");
    assert_protocol_error(read_startup(&mut &bytes[..]), "trailing bytes");

    // Not UTF-8.
    let bytes = startup_packet(PROTOCOL_3_0, b"user\0\xff\0\0");
    assert_protocol_error(read_startup(&mut &bytes[..]), "invalid UTF-8");
}

#[test]
fn startup_eof_is_an_io_error() {
    assert_eof(read_startup(&mut &[][..]), "empty input");
    assert_eof(read_startup(&mut &[0, 0][..]), "half a length");
    // Length says 16 bytes, but only the header arrives.
    let mut bytes = i32b(16);
    bytes.extend(i32b(PROTOCOL_3_0));
    assert_eof(read_startup(&mut &bytes[..]), "truncated body");
}

// --- read_frontend --------------------------------------------------------------------------

#[test]
fn query_message() {
    let bytes = message(b'Q', b"SELECT 1 + 2, 'hi';\0");
    assert_eq!(
        read_frontend(&mut &bytes[..]).unwrap(),
        Frontend::Query("SELECT 1 + 2, 'hi';".to_string())
    );
}

#[test]
fn query_keeps_non_ascii_and_empty_text() {
    let bytes = message(b'Q', "SELECT 'สวัสดี'\0".as_bytes());
    assert_eq!(
        read_frontend(&mut &bytes[..]).unwrap(),
        Frontend::Query("SELECT 'สวัสดี'".to_string())
    );
    // An empty query is valid on the wire (the session answers it with EmptyQueryResponse).
    let bytes = message(b'Q', b"\0");
    assert_eq!(
        read_frontend(&mut &bytes[..]).unwrap(),
        Frontend::Query(String::new())
    );
}

#[test]
fn terminate_message() {
    let bytes = message(b'X', &[]);
    assert_eq!(read_frontend(&mut &bytes[..]).unwrap(), Frontend::Terminate);
}

#[test]
fn frontend_messages_are_read_one_at_a_time() {
    let mut bytes = message(b'Q', b"SELECT 1\0");
    bytes.extend(message(b'Q', b"SELECT 2\0"));
    bytes.extend(message(b'X', &[]));
    let mut r = &bytes[..];
    assert_eq!(
        read_frontend(&mut r).unwrap(),
        Frontend::Query("SELECT 1".to_string())
    );
    assert_eq!(
        read_frontend(&mut r).unwrap(),
        Frontend::Query("SELECT 2".to_string())
    );
    assert_eq!(read_frontend(&mut r).unwrap(), Frontend::Terminate);
    assert!(r.is_empty());
}

#[test]
fn unsupported_message_type_is_a_protocol_error() {
    // 'P' = Parse (extended protocol, e.g. psql's \gdesc). Not in M1.
    let bytes = message(b'P', b"\0select 1 \0\0\0");
    assert_protocol_error(read_frontend(&mut &bytes[..]), "Parse");
}

#[test]
fn frontend_malformed_messages_are_protocol_errors() {
    // Query without its terminator.
    assert_protocol_error(
        read_frontend(&mut &message(b'Q', b"SELECT 1")[..]),
        "Q without \\0",
    );
    // Query with bytes after the terminator.
    assert_protocol_error(
        read_frontend(&mut &message(b'Q', b"SELECT 1\0x")[..]),
        "Q with trailing bytes",
    );
    // Query that is not UTF-8.
    assert_protocol_error(
        read_frontend(&mut &message(b'Q', b"SELECT '\xff'\0")[..]),
        "Q invalid UTF-8",
    );
    // Terminate with a body.
    assert_protocol_error(
        read_frontend(&mut &message(b'X', b"x")[..]),
        "X with a body",
    );
}

#[test]
fn frontend_bad_lengths_are_protocol_errors() {
    let mut bytes = vec![b'Q'];
    bytes.extend(i32b(3));
    assert_protocol_error(read_frontend(&mut &bytes[..]), "len 3");

    let mut bytes = vec![b'Q'];
    bytes.extend(i32b(-1));
    assert_protocol_error(read_frontend(&mut &bytes[..]), "len -1");

    let mut bytes = vec![b'Q'];
    bytes.extend(i32b(MAX_MESSAGE_LEN as i32 + 1));
    assert_protocol_error(read_frontend(&mut &bytes[..]), "len above MAX_MESSAGE_LEN");
}

#[test]
fn frontend_eof_is_an_io_error() {
    assert_eof(read_frontend(&mut &[][..]), "empty input");
    assert_eof(read_frontend(&mut &[b'Q', 0, 0][..]), "half a length");
    let mut bytes = vec![b'Q'];
    bytes.extend(i32b(20));
    bytes.extend(b"SELECT");
    assert_eof(read_frontend(&mut &bytes[..]), "truncated body");
}

// --- write_backend --------------------------------------------------------------------------

#[test]
fn authentication_ok() {
    assert_eq!(write(&Backend::AuthenticationOk), message(b'R', &i32b(0)));
}

#[test]
fn parameter_status() {
    let msg = Backend::ParameterStatus {
        name: "server_version".to_string(),
        value: "18.0".to_string(),
    };
    assert_eq!(write(&msg), message(b'S', b"server_version\x0018.0\0"));
}

#[test]
fn backend_key_data() {
    let msg = Backend::BackendKeyData {
        pid: 1,
        secret: 0xDEAD_BEEF,
    };
    assert_eq!(
        write(&msg),
        message(b'K', &[0, 0, 0, 1, 0xDE, 0xAD, 0xBE, 0xEF])
    );
}

#[test]
fn ready_for_query_is_idle() {
    assert_eq!(write(&Backend::ReadyForQuery), message(b'Z', b"I"));
}

#[test]
fn row_description() {
    let msg = Backend::RowDescription(vec![("?column?".to_string(), 23), ("t".to_string(), 25)]);

    let mut body = i16b(2);
    // ?column? int4: name, table OID 0, attnum 0, type OID 23, typlen 4, typmod -1, format 0
    body.extend(b"?column?\0");
    body.extend(i32b(0));
    body.extend(i16b(0));
    body.extend(i32b(23));
    body.extend(i16b(4));
    body.extend(i32b(-1));
    body.extend(i16b(0));
    // t text: typlen -1
    body.extend(b"t\0");
    body.extend(i32b(0));
    body.extend(i16b(0));
    body.extend(i32b(25));
    body.extend(i16b(-1));
    body.extend(i32b(-1));
    body.extend(i16b(0));

    assert_eq!(write(&msg), message(b'T', &body));
}

#[test]
fn row_description_typlen_per_type() {
    // typlen is the 2 bytes after the type OID: bool 1, int8 8, int4 4, text -1, unknown -1.
    for (oid, typlen) in [(16, 1), (20, 8), (23, 4), (25, -1), (1700, -1)] {
        let bytes = write(&Backend::RowDescription(vec![("c".to_string(), oid)]));
        // 'T' + len(4) + nfields(2) + "c\0"(2) + table OID(4) + attnum(2) + type OID(4) = 19
        assert_eq!(&bytes[19..21], &i16b(typlen)[..], "typlen for OID {oid}");
    }
}

#[test]
fn row_description_with_no_columns() {
    assert_eq!(
        write(&Backend::RowDescription(vec![])),
        message(b'T', &i16b(0))
    );
}

#[test]
fn data_row() {
    let msg = Backend::DataRow(vec!["3".to_string(), "hi".to_string(), String::new()]);
    let mut body = i16b(3);
    body.extend(i32b(1));
    body.extend(b"3");
    body.extend(i32b(2));
    body.extend(b"hi");
    body.extend(i32b(0)); // empty string: length 0, not NULL (-1)
    assert_eq!(write(&msg), message(b'D', &body));
}

#[test]
fn data_row_length_counts_bytes_not_chars() {
    // 'ก' is 3 bytes in UTF-8.
    let msg = Backend::DataRow(vec!["ก".to_string()]);
    let mut body = i16b(1);
    body.extend(i32b(3));
    body.extend("ก".as_bytes());
    assert_eq!(write(&msg), message(b'D', &body));
}

#[test]
fn command_complete() {
    assert_eq!(
        write(&Backend::CommandComplete("SELECT 1".to_string())),
        message(b'C', b"SELECT 1\0")
    );
}

#[test]
fn empty_query_response() {
    assert_eq!(write(&Backend::EmptyQueryResponse), message(b'I', &[]));
}

#[test]
fn error_response_with_position() {
    let msg = Backend::ErrorResponse {
        severity: Severity::Error,
        code: "42601".to_string(),
        message: "syntax error at or near \"2\"".to_string(),
        position: Some(10),
    };
    let body = b"SERROR\0VERROR\0C42601\0Msyntax error at or near \"2\"\0P10\0\0";
    assert_eq!(write(&msg), message(b'E', body));
}

#[test]
fn error_response_fatal_without_position() {
    let msg = Backend::ErrorResponse {
        severity: Severity::Fatal,
        code: "08P01".to_string(),
        message: "invalid frontend message type 80".to_string(),
        position: None,
    };
    let body = b"SFATAL\0VFATAL\0C08P01\0Minvalid frontend message type 80\0\0";
    assert_eq!(write(&msg), message(b'E', body));
}

#[test]
fn handshake_sequence_concatenates() {
    // What the server sends after the StartupMessage (step 6).
    let mut out = Vec::new();
    for msg in [
        Backend::AuthenticationOk,
        Backend::ParameterStatus {
            name: "server_version".to_string(),
            value: "18.0".to_string(),
        },
        Backend::BackendKeyData { pid: 1, secret: 2 },
        Backend::ReadyForQuery,
    ] {
        write_backend(&mut out, &msg).unwrap();
    }
    let mut expected = message(b'R', &i32b(0));
    expected.extend(message(b'S', b"server_version\x0018.0\0"));
    expected.extend(message(b'K', &[0, 0, 0, 1, 0, 0, 0, 2]));
    expected.extend(message(b'Z', b"I"));
    assert_eq!(out, expected);
}

// --- Error::Protocol ------------------------------------------------------------------------

#[test]
fn protocol_error_displays_its_message() {
    assert_eq!(
        Error::Protocol("invalid frontend message type 80".to_string()).to_string(),
        "invalid frontend message type 80"
    );
}
