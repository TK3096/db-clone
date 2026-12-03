//! M1 step 4: evaluator and values (mentor-owned tests).
//!
//! Expected results were checked against PostgreSQL 18 (`compose.yaml`), except where a test
//! says "divergence".

use db_clone::error::Error;
use db_clone::exec::eval::{column_name, eval};
use db_clone::sql::ast::{BinaryOp, Expr, Statement, UnaryOp};
use db_clone::sql::parser::parse;
use db_clone::types::{DataType, Value};

use DataType::{Bool, Int4, Int8, Text};

// --- helpers --------------------------------------------------------------------------------

/// Parses `SELECT <e>` and returns the single expression.
fn expr(e: &str) -> Expr {
    let sql = format!("SELECT {e}");
    match parse(&sql) {
        Ok(Statement::Select(mut exprs)) if exprs.len() == 1 => exprs.remove(0),
        other => panic!("parse({sql:?}) should give one expression, got {other:?}"),
    }
}

/// Evaluates `e`, panicking on error.
fn value(e: &str) -> Value {
    eval(&expr(e)).unwrap_or_else(|err| panic!("eval({e:?}) failed: {err:?}"))
}

/// Evaluates `e`, expecting an error.
fn error(e: &str) -> Error {
    match eval(&expr(e)) {
        Err(err) => err,
        Ok(v) => panic!("eval({e:?}) should fail, got {v:?}"),
    }
}

fn int4(n: i32) -> Value {
    Value::Int4(n)
}

fn int8(n: i64) -> Value {
    Value::Int8(n)
}

fn text(s: &str) -> Value {
    Value::Text(s.to_string())
}

// --- types.rs -------------------------------------------------------------------------------

#[test]
fn data_type_of_each_value() {
    assert_eq!(int4(1).data_type(), Int4);
    assert_eq!(int8(1).data_type(), Int8);
    assert_eq!(text("a").data_type(), Text);
    assert_eq!(Value::Bool(true).data_type(), Bool);
}

#[test]
fn oids_match_pg_type() {
    assert_eq!(Bool.oid(), 16);
    assert_eq!(Int8.oid(), 20);
    assert_eq!(Int4.oid(), 23);
    assert_eq!(Text.oid(), 25);
}

#[test]
fn type_names_are_the_sql_names() {
    assert_eq!(Int4.name(), "integer");
    assert_eq!(Int8.name(), "bigint");
    assert_eq!(Text.name(), "text");
    assert_eq!(Bool.name(), "boolean");
}

#[test]
fn text_output_format() {
    assert_eq!(int4(3).to_text(), "3");
    assert_eq!(int4(-3).to_text(), "-3");
    assert_eq!(
        int8(-9_223_372_036_854_775_808).to_text(),
        "-9223372036854775808"
    );
    assert_eq!(text("hi").to_text(), "hi");
    assert_eq!(text("").to_text(), "");
    assert_eq!(Value::Bool(true).to_text(), "t");
    assert_eq!(Value::Bool(false).to_text(), "f");
}

#[test]
fn operator_symbols() {
    assert_eq!(BinaryOp::Add.symbol(), "+");
    assert_eq!(BinaryOp::Sub.symbol(), "-");
    assert_eq!(BinaryOp::Mul.symbol(), "*");
    assert_eq!(BinaryOp::Div.symbol(), "/");
    assert_eq!(UnaryOp::Neg.symbol(), "-");
}

// --- literals -------------------------------------------------------------------------------

#[test]
fn literals() {
    assert_eq!(value("1"), int4(1));
    assert_eq!(value("007"), int4(7));
    assert_eq!(value("'hi'"), text("hi"));
    assert_eq!(value("''"), text(""));
    assert_eq!(value("TRUE"), Value::Bool(true));
    assert_eq!(value("false"), Value::Bool(false));
}

#[test]
fn number_literal_is_int4_if_it_fits_else_int8() {
    assert_eq!(value("2147483647"), int4(2_147_483_647));
    assert_eq!(value("2147483648"), int8(2_147_483_648));
    assert_eq!(value("9223372036854775807"), int8(i64::MAX));
}

#[test]
fn number_literal_too_big_for_int8() {
    // Divergence: PG makes this `numeric`. We have no numeric type.
    let err = error("9223372036854775808");
    assert!(
        matches!(&err, Error::ValueOutOfRange { value, ty: Int8 } if value == "9223372036854775808"),
        "got {err:?}"
    );
    assert_eq!(
        err.to_string(),
        "value \"9223372036854775808\" is out of range for type bigint"
    );
}

// --- arithmetic -----------------------------------------------------------------------------

#[test]
fn int4_arithmetic() {
    assert_eq!(value("1 + 2"), int4(3));
    assert_eq!(value("1 - 2 - 3"), int4(-4));
    assert_eq!(value("1 + 2 * 3"), int4(7));
    assert_eq!(value("(1 + 2) * 3"), int4(9));
    assert_eq!(value("-2 * 3"), int4(-6));
    assert_eq!(value("- - 2"), int4(2));
}

#[test]
fn integer_division_truncates_toward_zero() {
    assert_eq!(value("7 / 2"), int4(3));
    assert_eq!(value("-7 / 2"), int4(-3));
    assert_eq!(value("7 / -2"), int4(-3));
    assert_eq!(value("-7 / -2"), int4(3));
    assert_eq!(value("0 / 5"), int4(0));
}

#[test]
fn int8_on_either_side_widens_the_result() {
    // PG: pg_typeof(1 + 2147483648) = bigint, pg_typeof(2147483648 * 1) = bigint.
    assert_eq!(value("1 + 2147483648"), int8(2_147_483_649));
    assert_eq!(value("2147483648 * 1"), int8(2_147_483_648));
    assert_eq!(value("2147483647 + 2147483648"), int8(4_294_967_295));
    assert_eq!(value("4294967296 / 2"), int8(2_147_483_648));
}

#[test]
fn int4_result_stays_int4_even_when_small() {
    assert_eq!(value("2147483647 - 1"), int4(2_147_483_646));
    assert_eq!(value("-2147483647"), int4(-2_147_483_647));
}

#[test]
fn negative_int4_min_literal_is_int8() {
    // Divergence: PG folds `-2147483648` into an int4 literal. We parse it as
    // Neg(2147483648), and 2147483648 is int8, so the value is right but the type is int8.
    assert_eq!(value("-2147483648"), int8(-2_147_483_648));
}

// --- arithmetic errors ----------------------------------------------------------------------

#[test]
fn int4_overflow() {
    for e in [
        "2147483647 + 1",
        "-2147483647 - 2",
        "65536 * 65536",
        "(-2147483647 - 1) / -1",
        "-(-2147483647 - 1)",
    ] {
        let err = error(e);
        assert!(
            matches!(err, Error::NumericOutOfRange(Int4)),
            "{e}: got {err:?}"
        );
        assert_eq!(err.to_string(), "integer out of range", "{e}");
    }
}

#[test]
fn int8_overflow() {
    for e in [
        "9223372036854775807 + 1",
        "3000000000 * 4000000000",
        "(-9223372036854775807 - 1) / -1",
        "-(-9223372036854775807 - 1)",
    ] {
        let err = error(e);
        assert!(
            matches!(err, Error::NumericOutOfRange(Int8)),
            "{e}: got {err:?}"
        );
        assert_eq!(err.to_string(), "bigint out of range", "{e}");
    }
}

#[test]
fn division_by_zero() {
    for e in ["1 / 0", "2147483648 / 0", "1 / (2 - 2)"] {
        let err = error(e);
        assert!(matches!(err, Error::DivisionByZero), "{e}: got {err:?}");
        assert_eq!(err.to_string(), "division by zero", "{e}");
    }
}

#[test]
fn errors_short_circuit_left_to_right() {
    // The left operand fails first, so its error wins.
    assert!(matches!(
        error("(1 / 0) + (2147483647 + 1)"),
        Error::DivisionByZero
    ));
}

// --- type errors ----------------------------------------------------------------------------

#[test]
fn binary_operator_on_wrong_types() {
    let cases = [
        (
            "TRUE + 1",
            Bool,
            Int4,
            "operator does not exist: boolean + integer",
        ),
        (
            "1 - TRUE",
            Int4,
            Bool,
            "operator does not exist: integer - boolean",
        ),
        (
            "TRUE + TRUE",
            Bool,
            Bool,
            "operator does not exist: boolean + boolean",
        ),
        (
            "2147483648 * FALSE",
            Int8,
            Bool,
            "operator does not exist: bigint * boolean",
        ),
        // Divergence: PG coerces the `unknown` literal ('a' + 1 → 22P02, '2' + 1 = 3).
        (
            "'a' + 1",
            Text,
            Int4,
            "operator does not exist: text + integer",
        ),
        (
            "'a' / 'b'",
            Text,
            Text,
            "operator does not exist: text / text",
        ),
    ];
    for (e, left, right, message) in cases {
        let err = error(e);
        assert!(
            matches!(err, Error::UndefinedBinaryOperator { left: l, right: r, .. } if l == left && r == right),
            "{e}: got {err:?}"
        );
        assert_eq!(err.to_string(), message, "{e}");
    }
}

#[test]
fn unary_minus_on_wrong_types() {
    let err = error("-TRUE");
    assert!(
        matches!(
            err,
            Error::UndefinedUnaryOperator {
                op: UnaryOp::Neg,
                operand: Bool
            }
        ),
        "got {err:?}"
    );
    assert_eq!(err.to_string(), "operator does not exist: - boolean");

    // Divergence: PG says `operator is not unique: - unknown` (42725).
    assert_eq!(error("-'a'").to_string(), "operator does not exist: - text");
}

// --- column names ---------------------------------------------------------------------------

#[test]
fn every_m1_column_is_named_question_column() {
    // PG 18: SELECT 1, 'hi', true, -1, 1+2, (1) → all `?column?`.
    for e in ["1", "'hi'", "TRUE", "-1", "1 + 2", "(1)"] {
        assert_eq!(column_name(&expr(e)), "?column?", "{e}");
    }
}
