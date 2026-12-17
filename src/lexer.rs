//! Tokenizer for XPath 1.0 expressions (section 3.7 of the Recommendation),
//! including the context-dependent disambiguation rules for `*` and
//! operator names.

use crate::ast::{Axis, NodeTypeTest};
use crate::error::{Error, ErrorKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Op {
    And,
    Or,
    Mod,
    Div,
    Mul,
    Slash,
    DoubleSlash,
    Pipe,
    Plus,
    Minus,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

/// A qualified name as written in the expression: optional prefix and local part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct QName<'s> {
    pub prefix: Option<&'s str>,
    pub local: &'s str,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Tok<'s> {
    LParen,
    RParen,
    LBracket,
    RBracket,
    Dot,
    DotDot,
    At,
    Comma,
    ColonColon,
    /// `*`, `prefix:*` (local `None`) or a QName.
    NameTest {
        prefix: Option<&'s str>,
        local: Option<&'s str>,
    },
    NodeType(NodeTypeTest),
    FunctionName(QName<'s>),
    Axis(Axis),
    Op(Op),
    Literal(&'s str),
    Number(f64),
    Variable(QName<'s>),
    Eof,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Token<'s> {
    pub tok: Tok<'s>,
    pub pos: usize,
}

pub(crate) fn is_xml_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\n')
}

/// `NameStartChar` of XML 1.0 (Fifth Edition), without `:`.
pub(crate) fn is_name_start(c: char) -> bool {
    matches!(c,
        'A'..='Z' | '_' | 'a'..='z'
        | '\u{C0}'..='\u{D6}' | '\u{D8}'..='\u{F6}' | '\u{F8}'..='\u{2FF}'
        | '\u{370}'..='\u{37D}' | '\u{37F}'..='\u{1FFF}' | '\u{200C}'..='\u{200D}'
        | '\u{2070}'..='\u{218F}' | '\u{2C00}'..='\u{2FEF}' | '\u{3001}'..='\u{D7FF}'
        | '\u{F900}'..='\u{FDCF}' | '\u{FDF0}'..='\u{FFFD}' | '\u{10000}'..='\u{EFFFF}')
}

/// `NameChar` of XML 1.0 (Fifth Edition), without `:`.
pub(crate) fn is_name_char(c: char) -> bool {
    is_name_start(c)
        || matches!(c,
            '-' | '.' | '0'..='9' | '\u{B7}' | '\u{300}'..='\u{36F}' | '\u{203F}'..='\u{2040}')
}

struct Lexer<'s> {
    src: &'s str,
    pos: usize,
    tokens: Vec<Token<'s>>,
}

impl<'s> Lexer<'s> {
    fn peek(&self) -> Option<char> {
        self.src[self.pos..].chars().next()
    }

    fn peek_at(&self, offset: usize) -> Option<char> {
        self.src[self.pos..].chars().nth(offset)
    }

    fn skip_space(&mut self) {
        while let Some(c) = self.peek() {
            if !is_xml_space(c) {
                break;
            }
            self.pos += 1;
        }
    }

    /// The first non-space character at or after `from`, with its byte offset.
    fn next_significant(&self, from: usize) -> (usize, Option<char>) {
        let rest = &self.src[from..];
        let skip = rest.len() - rest.trim_start_matches(is_xml_space).len();
        (from + skip, self.src[from + skip..].chars().next())
    }

    fn ncname(&mut self) -> &'s str {
        let start = self.pos;
        let rest = &self.src[start..];
        let len = rest
            .char_indices()
            .find(|&(i, c)| {
                if i == 0 {
                    !is_name_start(c)
                } else {
                    !is_name_char(c)
                }
            })
            .map_or(rest.len(), |(i, _)| i);
        self.pos += len;
        &self.src[start..start + len]
    }

    /// Whether the previous token ends an operand, which makes `*` a multiply
    /// operator and an NCName an operator name (XPath 1.0, section 3.7).
    fn after_operand(&self) -> bool {
        match self.tokens.last() {
            None => false,
            Some(t) => !matches!(
                t.tok,
                Tok::At | Tok::ColonColon | Tok::LParen | Tok::LBracket | Tok::Comma | Tok::Op(_)
            ),
        }
    }

    fn push(&mut self, tok: Tok<'s>, pos: usize) {
        self.tokens.push(Token { tok, pos });
    }

    fn number(&mut self, start: usize) -> Result<(), Error> {
        let bytes = self.src.as_bytes();
        let mut end = start;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
        }
        if end < bytes.len() && bytes[end] == b'.' {
            end += 1;
            while end < bytes.len() && bytes[end].is_ascii_digit() {
                end += 1;
            }
        }
        let text = &self.src[start..end];
        let value = text
            .parse::<f64>()
            .map_err(|_| Error::new(ErrorKind::Syntax, start, "invalid number"))?;
        self.pos = end;
        self.push(Tok::Number(value), start);
        Ok(())
    }

    fn name_token(&mut self, start: usize) -> Result<(), Error> {
        let first = self.ncname();
        if self.after_operand() {
            let op = match first {
                "and" => Op::And,
                "or" => Op::Or,
                "mod" => Op::Mod,
                "div" => Op::Div,
                _ => {
                    return Err(Error::new(
                        ErrorKind::Syntax,
                        start,
                        format!("expected an operator, found '{first}'"),
                    ));
                }
            };
            self.push(Tok::Op(op), start);
            return Ok(());
        }
        // `prefix:*` and `prefix:local` (no whitespace allowed inside a QName).
        if self.peek() == Some(':') && self.peek_at(1) != Some(':') {
            match self.peek_at(1) {
                Some('*') => {
                    self.pos += 2;
                    self.push(
                        Tok::NameTest {
                            prefix: Some(first),
                            local: None,
                        },
                        start,
                    );
                    return Ok(());
                }
                Some(c) if is_name_start(c) => {
                    self.pos += 1;
                    let local = self.ncname();
                    let qname = QName {
                        prefix: Some(first),
                        local,
                    };
                    let (_, next) = self.next_significant(self.pos);
                    let tok = if next == Some('(') {
                        Tok::FunctionName(qname)
                    } else {
                        Tok::NameTest {
                            prefix: Some(first),
                            local: Some(local),
                        }
                    };
                    self.push(tok, start);
                    return Ok(());
                }
                _ => {
                    return Err(Error::new(
                        ErrorKind::Syntax,
                        self.pos + 1,
                        "expected a name or '*' after ':'",
                    ));
                }
            }
        }
        let (at, next) = self.next_significant(self.pos);
        if next == Some('(') {
            let tok = match NodeTypeTest::from_name(first) {
                Some(t) => Tok::NodeType(t),
                None => Tok::FunctionName(QName {
                    prefix: None,
                    local: first,
                }),
            };
            self.push(tok, start);
        } else if self.src[at..].starts_with("::") {
            let axis = Axis::from_name(first).ok_or_else(|| {
                Error::new(ErrorKind::Syntax, start, format!("unknown axis '{first}'"))
            })?;
            self.push(Tok::Axis(axis), start);
        } else {
            self.push(
                Tok::NameTest {
                    prefix: None,
                    local: Some(first),
                },
                start,
            );
        }
        Ok(())
    }

    #[allow(clippy::too_many_lines)]
    fn run(mut self) -> Result<Vec<Token<'s>>, Error> {
        loop {
            self.skip_space();
            let start = self.pos;
            let Some(c) = self.peek() else {
                self.push(Tok::Eof, start);
                return Ok(self.tokens);
            };
            let simple = |t| Some((t, 1));
            let fixed: Option<(Tok<'s>, usize)> = match c {
                '(' => simple(Tok::LParen),
                ')' => simple(Tok::RParen),
                '[' => simple(Tok::LBracket),
                ']' => simple(Tok::RBracket),
                ',' => simple(Tok::Comma),
                '@' => simple(Tok::At),
                '|' => simple(Tok::Op(Op::Pipe)),
                '+' => simple(Tok::Op(Op::Plus)),
                '-' => simple(Tok::Op(Op::Minus)),
                '=' => simple(Tok::Op(Op::Eq)),
                '!' if self.peek_at(1) == Some('=') => Some((Tok::Op(Op::Ne), 2)),
                '<' if self.peek_at(1) == Some('=') => Some((Tok::Op(Op::Le), 2)),
                '<' => simple(Tok::Op(Op::Lt)),
                '>' if self.peek_at(1) == Some('=') => Some((Tok::Op(Op::Ge), 2)),
                '>' => simple(Tok::Op(Op::Gt)),
                '/' if self.peek_at(1) == Some('/') => Some((Tok::Op(Op::DoubleSlash), 2)),
                '/' => simple(Tok::Op(Op::Slash)),
                ':' if self.peek_at(1) == Some(':') => Some((Tok::ColonColon, 2)),
                '.' if self.peek_at(1) == Some('.') => Some((Tok::DotDot, 2)),
                '.' if !self.peek_at(1).is_some_and(|d| d.is_ascii_digit()) => simple(Tok::Dot),
                '*' => {
                    if self.after_operand() {
                        simple(Tok::Op(Op::Mul))
                    } else {
                        simple(Tok::NameTest {
                            prefix: None,
                            local: None,
                        })
                    }
                }
                _ => None,
            };
            if let Some((tok, len)) = fixed {
                self.pos += len;
                self.push(tok, start);
                continue;
            }
            match c {
                '"' | '\'' => {
                    let body = start + 1;
                    let Some(len) = self.src[body..].find(c) else {
                        return Err(Error::new(
                            ErrorKind::Syntax,
                            start,
                            "unterminated string literal",
                        ));
                    };
                    self.pos = body + len + 1;
                    self.push(Tok::Literal(&self.src[body..body + len]), start);
                }
                '0'..='9' | '.' => self.number(start)?,
                '$' => {
                    self.pos += 1;
                    if !self.peek().is_some_and(is_name_start) {
                        return Err(Error::new(
                            ErrorKind::Syntax,
                            self.pos,
                            "expected a variable name after '$'",
                        ));
                    }
                    let first = self.ncname();
                    let qname =
                        if self.peek() == Some(':') && self.peek_at(1).is_some_and(is_name_start) {
                            self.pos += 1;
                            QName {
                                prefix: Some(first),
                                local: self.ncname(),
                            }
                        } else {
                            QName {
                                prefix: None,
                                local: first,
                            }
                        };
                    self.push(Tok::Variable(qname), start);
                }
                c if is_name_start(c) => self.name_token(start)?,
                _ => {
                    return Err(Error::new(
                        ErrorKind::Syntax,
                        start,
                        format!("unexpected character '{c}'"),
                    ));
                }
            }
        }
    }
}

/// Splits an expression into tokens, ending with [`Tok::Eof`].
pub(crate) fn tokenize(src: &str) -> Result<Vec<Token<'_>>, Error> {
    Lexer {
        src,
        pos: 0,
        tokens: Vec::new(),
    }
    .run()
}
