//! Tokenizer for XPath 1.0 expressions (section 3.7 of the Recommendation),
//! including the context-dependent disambiguation rules for `*` and
//! operator names. Tokens are produced one at a time, as the parser asks for
//! them, so that a lexical error never hides a syntax error to its left.

use crate::ast::{Axis, NodeTypeTest};
use crate::error::{Error, ErrorKind, quoted};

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

/// A qualified name as written in the expression: optional prefix and local
/// part. For a name test, the local part is `None` for `*` and `prefix:*`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct QName<'s, L = &'s str> {
    pub prefix: Option<&'s str>,
    pub local: L,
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
    NameTest(QName<'s, Option<&'s str>>),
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

pub(crate) struct Lexer<'s> {
    src: &'s str,
    pos: usize,
    /// The previous token, for the disambiguation rules.
    last: Option<Tok<'s>>,
}

/// What follows an NCName: `:local`, `:*`, or nothing.
enum Suffix<'s> {
    None,
    Star,
    Local(&'s str),
}

impl<'s> Lexer<'s> {
    pub(crate) fn new(src: &'s str) -> Self {
        Lexer {
            src,
            pos: 0,
            last: None,
        }
    }

    fn peek(&self) -> Option<char> {
        self.src[self.pos..].chars().next()
    }

    fn peek2(&self) -> Option<char> {
        self.src[self.pos..].chars().nth(1)
    }

    /// The first non-space character at or after `from`, with its offset.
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

    /// After an NCName: `:local` or (`star` allowing it) `:*`, with no
    /// whitespace inside the QName; `::` is not a suffix.
    fn qname_suffix(&mut self, star: bool) -> Result<Suffix<'s>, Error> {
        if self.peek() != Some(':') || self.peek2() == Some(':') {
            return Ok(Suffix::None);
        }
        match self.peek2() {
            Some('*') if star => {
                self.pos += 2;
                Ok(Suffix::Star)
            }
            Some(c) if is_name_start(c) => {
                self.pos += 1;
                Ok(Suffix::Local(self.ncname()))
            }
            _ => Err(Error::new(
                ErrorKind::Syntax,
                self.pos + 1,
                if star {
                    "expected a name or '*' after ':'"
                } else {
                    "expected a name after ':'"
                },
            )),
        }
    }

    /// Whether the previous token ends an operand, which makes `*` a multiply
    /// operator and an NCName an operator name (XPath 1.0, section 3.7).
    fn after_operand(&self) -> bool {
        self.last.is_some_and(|t| {
            !matches!(
                t,
                Tok::At | Tok::ColonColon | Tok::LParen | Tok::LBracket | Tok::Comma | Tok::Op(_)
            )
        })
    }

    /// The next token, or the error at its position.
    pub(crate) fn next_token(&mut self) -> Result<Token<'s>, Error> {
        self.pos = self.next_significant(self.pos).0;
        let start = self.pos;
        let tok = match self.peek() {
            None => Tok::Eof,
            Some(c) => match self.punctuation(c) {
                Some((tok, len)) => {
                    self.pos += len;
                    tok
                }
                None => self.word(c, start)?,
            },
        };
        self.last = Some(tok);
        Ok(Token { tok, pos: start })
    }

    /// Single- and double-character tokens.
    fn punctuation(&self, c: char) -> Option<(Tok<'s>, usize)> {
        let next = self.peek2();
        let one = |t| Some((t, 1));
        let two = |t| Some((t, 2));
        match (c, next) {
            ('(', _) => one(Tok::LParen),
            (')', _) => one(Tok::RParen),
            ('[', _) => one(Tok::LBracket),
            (']', _) => one(Tok::RBracket),
            (',', _) => one(Tok::Comma),
            ('@', _) => one(Tok::At),
            ('|', _) => one(Tok::Op(Op::Pipe)),
            ('+', _) => one(Tok::Op(Op::Plus)),
            ('-', _) => one(Tok::Op(Op::Minus)),
            ('=', _) => one(Tok::Op(Op::Eq)),
            ('!', Some('=')) => two(Tok::Op(Op::Ne)),
            ('<', Some('=')) => two(Tok::Op(Op::Le)),
            ('<', _) => one(Tok::Op(Op::Lt)),
            ('>', Some('=')) => two(Tok::Op(Op::Ge)),
            ('>', _) => one(Tok::Op(Op::Gt)),
            ('/', Some('/')) => two(Tok::Op(Op::DoubleSlash)),
            ('/', _) => one(Tok::Op(Op::Slash)),
            (':', Some(':')) => two(Tok::ColonColon),
            ('.', Some('.')) => two(Tok::DotDot),
            ('.', d) if !d.is_some_and(|d| d.is_ascii_digit()) => one(Tok::Dot),
            ('*', _) if self.after_operand() => one(Tok::Op(Op::Mul)),
            ('*', _) => one(Tok::NameTest(QName {
                prefix: None,
                local: None,
            })),
            _ => None,
        }
    }

    /// Literals, numbers, variables and names.
    fn word(&mut self, c: char, start: usize) -> Result<Tok<'s>, Error> {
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
                Ok(Tok::Literal(&self.src[body..body + len]))
            }
            '0'..='9' | '.' => Ok(self.number(start)),
            '$' => self.variable(),
            c if is_name_start(c) => self.name(start),
            _ => Err(Error::new(
                ErrorKind::Syntax,
                start,
                format!("unexpected character '{}'", c.escape_debug()),
            )),
        }
    }

    /// `'$' QName`, with no whitespace after the `$`.
    fn variable(&mut self) -> Result<Tok<'s>, Error> {
        self.pos += 1;
        if !self.peek().is_some_and(is_name_start) {
            return Err(Error::new(
                ErrorKind::Syntax,
                self.pos,
                "expected a variable name after '$'",
            ));
        }
        let first = self.ncname();
        Ok(Tok::Variable(match self.qname_suffix(false)? {
            Suffix::Local(local) => QName {
                prefix: Some(first),
                local,
            },
            Suffix::None | Suffix::Star => QName {
                prefix: None,
                local: first,
            },
        }))
    }

    /// `Digits ('.' Digits?)? | '.' Digits`, which Rust always parses.
    fn number(&mut self, start: usize) -> Tok<'s> {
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
        self.pos = end;
        Tok::Number(self.src[start..end].parse().unwrap_or(f64::NAN))
    }

    /// An NCName or QName: operator name, name test, node type, function
    /// name or axis name, by the rules of section 3.7.
    fn name(&mut self, start: usize) -> Result<Tok<'s>, Error> {
        let first = self.ncname();
        if self.after_operand() {
            return match first {
                "and" => Ok(Tok::Op(Op::And)),
                "or" => Ok(Tok::Op(Op::Or)),
                "mod" => Ok(Tok::Op(Op::Mod)),
                "div" => Ok(Tok::Op(Op::Div)),
                _ => Err(Error::new(
                    ErrorKind::Syntax,
                    start,
                    format!("expected an operator, found '{}'", quoted(first)),
                )),
            };
        }
        let suffix = self.qname_suffix(true)?;
        let (at, next) = self.next_significant(self.pos);
        Ok(match suffix {
            Suffix::Star => Tok::NameTest(QName {
                prefix: Some(first),
                local: None,
            }),
            Suffix::Local(local) if next == Some('(') => Tok::FunctionName(QName {
                prefix: Some(first),
                local,
            }),
            Suffix::Local(local) => Tok::NameTest(QName {
                prefix: Some(first),
                local: Some(local),
            }),
            Suffix::None if next == Some('(') => match NodeTypeTest::from_name(first) {
                Some(t) => Tok::NodeType(t),
                None => Tok::FunctionName(QName {
                    prefix: None,
                    local: first,
                }),
            },
            Suffix::None if self.src[at..].starts_with("::") => {
                Tok::Axis(Axis::from_name(first).ok_or_else(|| {
                    Error::new(
                        ErrorKind::Syntax,
                        start,
                        format!("unknown axis '{}'", quoted(first)),
                    )
                })?)
            }
            Suffix::None => Tok::NameTest(QName {
                prefix: None,
                local: Some(first),
            }),
        })
    }
}
