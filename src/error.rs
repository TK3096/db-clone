//! Crate-wide error type.
//!
//! Agreed in M1 step 6 (how an `Error` becomes an ErrorResponse):
//! - `sqlstate()`: Syntax 42601, NumericOutOfRange/ValueOutOfRange 22003, DivisionByZero 22012,
//!   UndefinedBinaryOperator/UndefinedUnaryOperator 42883, Protocol 08P01, Io 58030.
//! - `position()`: `Some` only for `Syntax` (field `P`).
//! - `is_fatal()`: `Protocol` and `Io` (severity FATAL, then the connection closes).
//! - `Display` is the ErrorResponse message (field `M`). For `Syntax` that is just `message`;
//!   the position travels separately in `P`.
//! - Implements `std::error::Error` (no `source()` yet).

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

impl Error {
    /// The SQLSTATE code for ErrorResponse field `C`, e.g. `"42601"`.
    pub fn sqlstate(&self) -> &'static str {
        match self {
            Error::Syntax { .. } => "42601",
            Error::NumericOutOfRange(_) | Error::ValueOutOfRange { .. } => "22003",
            Error::DivisionByZero => "22012",
            Error::UndefinedBinaryOperator { .. } | Error::UndefinedUnaryOperator { .. } => "42883",
            Error::Protocol(_) => "08P01",
            Error::Io(_) => "58030",
        }
    }

    /// The 1-based char position for ErrorResponse field `P`. `Some` only for `Syntax`.
    pub fn position(&self) -> Option<usize> {
        match self {
            Error::Syntax { position, .. } => Some(*position),
            _ => None,
        }
    }

    /// True if the connection must close after reporting this error (severity FATAL).
    pub fn is_fatal(&self) -> bool {
        matches!(self, Error::Protocol(_) | Error::Io(_))
    }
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
            Error::Syntax { message, .. } => write!(f, "{message}"),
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
            Error::Protocol(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for Error {}
