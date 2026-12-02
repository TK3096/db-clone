//! Expression evaluator: `Expr` → `Value`. No tables yet (M1).
//!
//! STUB (mentor): API agreed in M1 step 4. Bodies are `todo!()`; fill them in.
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
use crate::sql::ast::Expr;
use crate::types::Value;

/// Evaluates a constant expression.
pub fn eval(expr: &Expr) -> Result<Value, Error> {
    let _ = expr;
    todo!()
}

/// The output column name for `expr` (RowDescription). Every M1 expression is `?column?`.
pub fn column_name(expr: &Expr) -> String {
    let _ = expr;
    todo!()
}
