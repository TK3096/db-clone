//! Crate-wide error type. Maps to SQLSTATE codes in later steps.

use std::fmt;

use crate::sql::ast::{BinaryOp, UnaryOp};
use crate::types::DataType;

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    /// SQLSTATE 42601. `position` is a 1-based char offset into the query (ErrorResponse field `P`).
    Syntax {
        message: String,
        position: usize,
    },
    /// SQLSTATE 22003. Arithmetic overflow. Display: `integer out of range` / `bigint out of range`.
    NumericOutOfRange(DataType),
    /// SQLSTATE 22003. A literal too big for `ty`.
    /// Display: `value "99999999999999999999" is out of range for type bigint`.
    ValueOutOfRange {
        value: String,
        ty: DataType,
    },
    /// SQLSTATE 22012. Display: `division by zero`.
    DivisionByZero,
    /// SQLSTATE 42883. Display: `operator does not exist: boolean + integer`.
    UndefinedBinaryOperator {
        op: BinaryOp,
        left: DataType,
        right: DataType,
    },
    /// SQLSTATE 42883. Display: `operator does not exist: - boolean`.
    UndefinedUnaryOperator {
        op: UnaryOp,
        operand: DataType,
    },
    /// SQLSTATE 08P01, severity FATAL: a malformed or unsupported frontend message.
    /// The connection is closed after reporting it. Display: the message as is.
    Protocol(String),
}

impl From<std::io::Error> for Error {
    fn from(err: std::io::Error) -> Self {
        Error::Io(err)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "I/O error: {e}"),
            Error::Syntax { message, position } => {
                write!(f, "syntax error at position {position}: {message}")
            }
            Error::NumericOutOfRange(ty) => write!(f, "{} out of range", ty.name()),
            Error::ValueOutOfRange { value, ty } => write!(
                f,
                "value \"{value}\" is out of range for type {}",
                ty.name()
            ),
            Error::DivisionByZero => write!(f, "division by zero"),
            Error::UndefinedBinaryOperator { op, left, right } => write!(
                f,
                "operator does not exist: {} {} {}",
                left.name(),
                op.symbol(),
                right.name()
            ),
            Error::UndefinedUnaryOperator { op, operand } => write!(
                f,
                "operator does not exist: {} {}",
                op.symbol(),
                operand.name()
            ),
            // STUB (mentor, M1 step 5)
            Error::Protocol(_) => todo!(),
        }
    }
}
