//! Parser: tokens → `Statement`.
//!
//! Agreed behaviour:
//! - Grammar: `SELECT <expr> [, <expr>]... [;]`, then end of input.
//! - Precedence, low to high: `+ -` < `* /` < unary `-`. Binary operators are left-associative.
//! - Errors are `Error::Syntax` (SQLSTATE 42601), with messages matching Postgres:
//!   - an unexpected token: `syntax error at or near "<token>"`, at that token's position;
//!   - running out of tokens: `syntax error at end of input`, at position `<chars in input> + 1`.
//! - Lexer errors pass through unchanged.
//! - Not in M1 (syntax error): bare `SELECT` (PG allows an empty target list), column names,
//!   `*`, aliases, more than one statement per query.

use crate::error::Error;
use crate::sql::ast::{BinaryOp, Expr, Literal, Statement, UnaryOp};
use crate::sql::lexer::{self, Keyword, Spanned, Token};

struct Parser {
    tokens: Vec<Spanned>,
    pos: usize,
    end: usize,
}

impl Parser {
    fn new(tokens: Vec<Spanned>, end: usize) -> Self {
        Self {
            tokens,
            pos: 0,
            end,
        }
    }

    fn peek(&self) -> Option<&Spanned> {
        self.tokens.get(self.pos)
    }

    fn advance(&mut self) {
        self.pos += 1;
    }

    fn parse_statement(&mut self) -> Result<Statement, Error> {
        if self.tokens.is_empty()
            || (self.tokens.len() == 1 && matches!(self.tokens[0].token, Token::Semicolon))
        {
            return Ok(Statement::Empty);
        }

        if !matches!(self.peek_token(), Some(Token::Keyword(Keyword::Select))) {
            return Err(self.error_here());
        }

        self.advance();
        let mut exprs = vec![self.parse_expr(0)?];

        while matches!(self.peek_token(), Some(Token::Comma)) {
            self.advance();
            exprs.push(self.parse_expr(0)?);
        }

        if matches!(self.peek_token(), Some(Token::Semicolon)) {
            self.advance();
        }

        if self.peek().is_some() {
            return Err(self.error_here());
        }

        Ok(Statement::Select(exprs))
    }

    fn parse_expr(&mut self, min_bp: u8) -> Result<Expr, Error> {
        let mut lhs = match self.peek_token() {
            Some(Token::Number(n)) => {
                let value = n.clone();
                self.advance();

                Expr::Literal(Literal::Number(value))
            }
            Some(Token::String(s)) => {
                let value = s.clone();
                self.advance();

                Expr::Literal(Literal::String(value))
            }
            Some(Token::Keyword(Keyword::True)) => {
                self.advance();

                Expr::Literal(Literal::Bool(true))
            }
            Some(Token::Keyword(Keyword::False)) => {
                self.advance();

                Expr::Literal(Literal::Bool(false))
            }
            Some(Token::Minus) => {
                self.advance();

                let expr = self.parse_expr(3)?;
                Expr::Unary {
                    op: UnaryOp::Neg,
                    expr: Box::new(expr),
                }
            }
            Some(Token::LParen) => {
                self.advance();
                let inner = self.parse_expr(0)?;

                if !matches!(self.peek_token(), Some(Token::RParen)) {
                    return Err(self.error_here());
                }

                self.advance();
                inner
            }
            _ => return Err(self.error_here()),
        };

        loop {
            let (op, bp) = match self.peek_token() {
                Some(Token::Plus) => (BinaryOp::Add, 1),
                Some(Token::Minus) => (BinaryOp::Sub, 1),
                Some(Token::Star) => (BinaryOp::Mul, 2),
                Some(Token::Slash) => (BinaryOp::Div, 2),
                _ => break,
            };

            if bp <= min_bp {
                break;
            }

            self.advance();

            let rhs = self.parse_expr(bp)?;
            lhs = Expr::Binary {
                op,
                left: Box::new(lhs),
                right: Box::new(rhs),
            };
        }

        Ok(lhs)
    }

    fn error_here(&self) -> Error {
        match self.peek() {
            Some(spanned) => Error::Syntax {
                message: format!("syntax error at or near \"{}\"", spanned.token),
                position: spanned.position,
            },
            None => Error::Syntax {
                message: "syntax error at end of input".to_string(),
                position: self.end,
            },
        }
    }

    fn peek_token(&self) -> Option<&Token> {
        self.peek().map(|s| &s.token)
    }
}

/// Parses one SQL statement.
pub fn parse(sql: &str) -> Result<Statement, Error> {
    let tokens = lexer::tokenize(sql)?;
    let mut parser = Parser::new(tokens, sql.chars().count() + 1);

    parser.parse_statement()
}
