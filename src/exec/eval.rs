//! Expression evaluator: `Expr` → `Value`. No tables yet (M1).
//!
//! Agreed behaviour (Postgres 18 semantics unless noted):
//! - Number literals: `int4` if the digits fit `i32`, else `int8` if they fit `i64`,
//!   else `Error::ValueOutOfRange { ty: Int8 }` (divergence: PG would use `numeric`).
//! - `-2147483648` is `Neg(2147483648)`, so it evaluates to `Int8(-2147483648)`
//!   (divergence: PG folds it into an int4 literal; only the type differs).
//! - `+ - * /` on integers: both `int4` → `int4`; either side `int8` → both widen to `int8`.
//!   Overflow → `Error::NumericOutOfRange(<result type>)`. That includes `MIN / -1` and `-MIN`.
//!   Division truncates toward zero (`-7 / 2` = `-3`). Dividing by zero → `Error::DivisionByZero`.
//! - Unary `-` works on `int4` and `int8` only.
//! - Any other type combination → `Error::UndefinedBinaryOperator` / `Error::UndefinedUnaryOperator`.
//!   Divergence: PG types `'2'` as `unknown` and coerces it (`'2' + 1` = 3); here it is `text`.

use crate::error::Error;
use crate::sql::ast::{BinaryOp, Expr, Literal};
use crate::types::{DataType, Value};

/// Evaluates a constant expression.
pub fn eval(expr: &Expr) -> Result<Value, Error> {
    match expr {
        Expr::Binary { op, left, right } => {
            let l = eval(left)?;
            let r = eval(right)?;

            match (&l, &r) {
                (Value::Int4(a), Value::Int4(b)) => {
                    let x = int8_arith(*op, i64::from(*a), i64::from(*b))?;
                    i32::try_from(x)
                        .map_err(|_| Error::NumericOutOfRange(DataType::Int4))
                        .map(Value::Int4)
                }
                (Value::Int8(a), Value::Int8(b)) => int8_arith(*op, *a, *b).map(Value::Int8),
                (Value::Int4(a), Value::Int8(b)) => {
                    int8_arith(*op, i64::from(*a), *b).map(Value::Int8)
                }
                (Value::Int8(a), Value::Int4(b)) => {
                    int8_arith(*op, *a, i64::from(*b)).map(Value::Int8)
                }
                _ => Err(Error::UndefinedBinaryOperator {
                    op: *op,
                    left: l.data_type(),
                    right: r.data_type(),
                }),
            }
        }
        Expr::Unary { op, expr } => {
            let v = eval(expr)?;

            match v {
                Value::Int4(n) => n
                    .checked_neg()
                    .ok_or(Error::NumericOutOfRange(DataType::Int4))
                    .map(Value::Int4),
                Value::Int8(n) => n
                    .checked_neg()
                    .ok_or(Error::NumericOutOfRange(DataType::Int8))
                    .map(Value::Int8),
                _ => Err(Error::UndefinedUnaryOperator {
                    op: *op,
                    operand: v.data_type(),
                }),
            }
        }
        Expr::Literal(Literal::String(value)) => Ok(Value::Text(value.clone())),
        Expr::Literal(Literal::Bool(value)) => Ok(Value::Bool(*value)),
        Expr::Literal(Literal::Number(digits)) => {
            if let Ok(v) = digits.parse::<i32>() {
                return Ok(Value::Int4(v));
            }

            if let Ok(v) = digits.parse::<i64>() {
                return Ok(Value::Int8(v));
            }

            Err(Error::ValueOutOfRange {
                value: digits.clone(),
                ty: DataType::Int8,
            })
        }
    }
}

fn int8_arith(op: BinaryOp, a: i64, b: i64) -> Result<i64, Error> {
    if op == BinaryOp::Div && b == 0 {
        return Err(Error::DivisionByZero);
    }

    let result = match op {
        BinaryOp::Add => a.checked_add(b),
        BinaryOp::Sub => a.checked_sub(b),
        BinaryOp::Mul => a.checked_mul(b),
        BinaryOp::Div => a.checked_div(b),
    };

    result.ok_or(Error::NumericOutOfRange(DataType::Int8))
}

/// The output column name for `expr` (RowDescription). Every M1 expression is `?column?`.
pub fn column_name(_expr: &Expr) -> String {
    "?column?".to_string()
}
