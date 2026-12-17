//! Recursive-descent parser for the XPath 1.0 grammar, with static type
//! checks and a few semantics-preserving rewrites.

use std::sync::Arc;

use crate::ast::{Axis, BinOp, Expr, Func, NodeTest, NodeTypeTest, Step, Type};
use crate::error::{Error, ErrorKind};
use crate::lexer::{Op, QName, Tok, Token, tokenize};
use crate::namespaces::Namespaces;

/// Maximum nesting depth of an expression: parentheses, predicates and
/// function arguments each open one level. Deeper expressions are rejected
/// with [`ErrorKind::TooDeep`](crate::ErrorKind::TooDeep), which bounds the
/// recursion of both compilation and evaluation: the deepest expressions need
/// about 300 KiB of stack in a release build and 1.2 MiB in a debug build,
/// within the 2 MiB of a tokio worker thread. Operator chains and location
/// paths do not nest, so their length is not limited.
///
/// ```
/// use xpath::{ErrorKind, XPath, MAX_NESTING};
///
/// let nested = |n: usize| format!("{}1{}", "(".repeat(n), ")".repeat(n));
/// assert!(XPath::compile(&nested(MAX_NESTING - 1)).is_ok());
/// assert_eq!(XPath::compile(&nested(MAX_NESTING)).unwrap_err().kind(), ErrorKind::TooDeep);
/// ```
pub const MAX_NESTING: usize = 64;

struct Parser<'s, 'n> {
    toks: Vec<Token<'s>>,
    i: usize,
    ns: &'n Namespaces,
    depth: usize,
}

pub(crate) fn parse(src: &str, ns: &Namespaces) -> Result<Expr, Error> {
    let mut p = Parser {
        toks: tokenize(src)?,
        i: 0,
        ns,
        depth: 0,
    };
    let expr = p.expr()?;
    if p.peek() != Tok::Eof {
        return Err(p.unexpected("end of expression"));
    }
    Ok(expr)
}

fn describe(tok: Tok<'_>) -> String {
    match tok {
        Tok::Eof => "end of expression".into(),
        Tok::LParen => "'('".into(),
        Tok::RParen => "')'".into(),
        Tok::LBracket => "'['".into(),
        Tok::RBracket => "']'".into(),
        Tok::Comma => "','".into(),
        Tok::Literal(_) => "a string literal".into(),
        Tok::Number(_) => "a number".into(),
        Tok::Variable(_) => "a variable reference".into(),
        Tok::Op(_) => "an operator".into(),
        _ => "a location step".into(),
    }
}

impl<'s> Parser<'s, '_> {
    fn peek(&self) -> Tok<'s> {
        self.toks[self.i].tok
    }

    fn pos(&self) -> usize {
        self.toks[self.i].pos
    }

    fn bump(&mut self) {
        if self.i + 1 < self.toks.len() {
            self.i += 1;
        }
    }

    fn unexpected(&self, expected: &str) -> Error {
        Error::new(
            ErrorKind::Syntax,
            self.pos(),
            format!("expected {expected}, found {}", describe(self.peek())),
        )
    }

    fn expect(&mut self, tok: Tok<'s>, what: &str) -> Result<(), Error> {
        if self.peek() == tok {
            self.bump();
            Ok(())
        } else {
            Err(self.unexpected(what))
        }
    }

    fn eat_op(&mut self, op: Op) -> bool {
        if self.peek() == Tok::Op(op) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn resolve(&self, prefix: &str, pos: usize) -> Result<Arc<str>, Error> {
        self.ns.get(prefix).map(Arc::from).ok_or_else(|| {
            Error::new(
                ErrorKind::UnknownPrefix,
                pos,
                format!("namespace prefix '{prefix}' is not declared"),
            )
        })
    }

    fn expr(&mut self) -> Result<Expr, Error> {
        if self.depth >= MAX_NESTING {
            return Err(Error::new(
                ErrorKind::TooDeep,
                self.pos(),
                format!("expression nests deeper than {MAX_NESTING} levels"),
            ));
        }
        self.depth += 1;
        let e = self.or_expr();
        self.depth -= 1;
        e
    }

    fn or_expr(&mut self) -> Result<Expr, Error> {
        let mut items = vec![self.and_expr()?];
        while self.eat_op(Op::Or) {
            items.push(self.and_expr()?);
        }
        Ok(if items.len() == 1 {
            items.pop().unwrap_or(Expr::Number(0.0))
        } else {
            Expr::Or(items)
        })
    }

    fn and_expr(&mut self) -> Result<Expr, Error> {
        let mut items = vec![self.equality_expr()?];
        while self.eat_op(Op::And) {
            items.push(self.equality_expr()?);
        }
        Ok(if items.len() == 1 {
            items.pop().unwrap_or(Expr::Number(0.0))
        } else {
            Expr::And(items)
        })
    }

    fn chain(
        &mut self,
        ops: &[(Op, BinOp)],
        next: fn(&mut Self) -> Result<Expr, Error>,
    ) -> Result<Expr, Error> {
        let first = next(self)?;
        let mut rest = Vec::new();
        loop {
            let tok = self.peek();
            let Some(&(_, bin)) = ops.iter().find(|(op, _)| tok == Tok::Op(*op)) else {
                break;
            };
            self.bump();
            rest.push((bin, next(self)?));
        }
        Ok(if rest.is_empty() {
            first
        } else {
            Expr::Binary {
                first: Box::new(first),
                rest,
            }
        })
    }

    fn equality_expr(&mut self) -> Result<Expr, Error> {
        self.chain(
            &[(Op::Eq, BinOp::Eq), (Op::Ne, BinOp::Ne)],
            Self::relational_expr,
        )
    }

    fn relational_expr(&mut self) -> Result<Expr, Error> {
        self.chain(
            &[
                (Op::Lt, BinOp::Lt),
                (Op::Le, BinOp::Le),
                (Op::Gt, BinOp::Gt),
                (Op::Ge, BinOp::Ge),
            ],
            Self::additive_expr,
        )
    }

    fn additive_expr(&mut self) -> Result<Expr, Error> {
        self.chain(
            &[(Op::Plus, BinOp::Add), (Op::Minus, BinOp::Sub)],
            Self::multiplicative_expr,
        )
    }

    fn multiplicative_expr(&mut self) -> Result<Expr, Error> {
        self.chain(
            &[
                (Op::Mul, BinOp::Mul),
                (Op::Div, BinOp::Div),
                (Op::Mod, BinOp::Mod),
            ],
            Self::unary_expr,
        )
    }

    fn unary_expr(&mut self) -> Result<Expr, Error> {
        let mut signs = 0usize;
        while self.eat_op(Op::Minus) {
            signs += 1;
        }
        let e = self.union_expr()?;
        Ok(if signs == 0 {
            e
        } else {
            Expr::Neg {
                expr: Box::new(e),
                negate: signs % 2 == 1,
            }
        })
    }

    fn union_expr(&mut self) -> Result<Expr, Error> {
        let pos = self.pos();
        let first = self.path_expr()?;
        if self.peek() != Tok::Op(Op::Pipe) {
            return Ok(first);
        }
        require_node_set(&first, pos, "the operand of '|'")?;
        let mut items = vec![(first, pos)];
        while self.eat_op(Op::Pipe) {
            let pos = self.pos();
            let e = self.path_expr()?;
            require_node_set(&e, pos, "the operand of '|'")?;
            items.push((e, pos));
        }
        Ok(Expr::Union(items))
    }

    fn path_expr(&mut self) -> Result<Expr, Error> {
        match self.peek() {
            Tok::Variable(_)
            | Tok::LParen
            | Tok::Literal(_)
            | Tok::Number(_)
            | Tok::FunctionName(_) => {
                let pos = self.pos();
                let primary = self.primary_expr()?;
                let predicates = self.predicates()?;
                let filter = if predicates.is_empty() {
                    primary
                } else {
                    require_node_set(&primary, pos, "a filtered expression")?;
                    Expr::Filter {
                        primary: Box::new(primary),
                        predicates,
                        pos,
                    }
                };
                if !matches!(self.peek(), Tok::Op(Op::Slash | Op::DoubleSlash)) {
                    return Ok(filter);
                }
                require_node_set(&filter, pos, "the left side of '/'")?;
                let mut steps = Vec::new();
                self.relative_path(&mut steps)?;
                Ok(Expr::PathFrom {
                    base: Box::new(filter),
                    steps: optimize_steps(steps),
                    pos,
                })
            }
            Tok::Op(Op::Slash) => {
                self.bump();
                let mut steps = Vec::new();
                if starts_step(self.peek()) {
                    self.step_list(&mut steps)?;
                }
                Ok(Expr::Path {
                    absolute: true,
                    steps: optimize_steps(steps),
                })
            }
            Tok::Op(Op::DoubleSlash) => {
                let mut steps = Vec::new();
                self.relative_path(&mut steps)?;
                Ok(Expr::Path {
                    absolute: true,
                    steps: optimize_steps(steps),
                })
            }
            tok if starts_step(tok) => {
                let mut steps = Vec::new();
                self.step_list(&mut steps)?;
                Ok(Expr::Path {
                    absolute: false,
                    steps: optimize_steps(steps),
                })
            }
            _ => Err(self.unexpected("an expression")),
        }
    }

    /// Parses `('/' | '//') RelativeLocationPath`, the separator included.
    fn relative_path(&mut self, steps: &mut Vec<Step>) -> Result<(), Error> {
        if self.eat_op(Op::DoubleSlash) {
            steps.push(descendant_or_self());
        } else {
            self.bump(); // '/'
        }
        self.step_list(steps)
    }

    fn step_list(&mut self, steps: &mut Vec<Step>) -> Result<(), Error> {
        steps.push(self.step()?);
        loop {
            if self.eat_op(Op::DoubleSlash) {
                steps.push(descendant_or_self());
            } else if !self.eat_op(Op::Slash) {
                return Ok(());
            }
            steps.push(self.step()?);
        }
    }

    fn step(&mut self) -> Result<Step, Error> {
        let axis = match self.peek() {
            Tok::Dot => {
                self.bump();
                return Ok(Step {
                    axis: Axis::SelfAxis,
                    test: NodeTest::Node,
                    predicates: Vec::new(),
                });
            }
            Tok::DotDot => {
                self.bump();
                return Ok(Step {
                    axis: Axis::Parent,
                    test: NodeTest::Node,
                    predicates: Vec::new(),
                });
            }
            Tok::Axis(axis) => {
                self.bump();
                self.expect(Tok::ColonColon, "'::'")?;
                axis
            }
            Tok::At => {
                self.bump();
                Axis::Attribute
            }
            _ => Axis::Child,
        };
        let pos = self.pos();
        let test = match self.peek() {
            Tok::NameTest { prefix, local } => {
                self.bump();
                let ns = prefix.map(|p| self.resolve(p, pos)).transpose()?;
                NodeTest::Name {
                    any_ns: prefix.is_none() && local.is_none(),
                    ns,
                    local: local.map(Arc::from),
                }
            }
            Tok::NodeType(kind) => {
                self.bump();
                self.expect(Tok::LParen, "'('")?;
                let test = match kind {
                    NodeTypeTest::Node => NodeTest::Node,
                    NodeTypeTest::Text => NodeTest::Text,
                    NodeTypeTest::Comment => NodeTest::Comment,
                    NodeTypeTest::ProcessingInstruction => {
                        if let Tok::Literal(target) = self.peek() {
                            self.bump();
                            NodeTest::Pi(Some(Arc::from(target)))
                        } else {
                            NodeTest::Pi(None)
                        }
                    }
                };
                self.expect(Tok::RParen, "')'")?;
                test
            }
            _ => return Err(self.unexpected("a node test")),
        };
        Ok(Step {
            axis,
            test,
            predicates: self.predicates()?,
        })
    }

    fn predicates(&mut self) -> Result<Vec<Expr>, Error> {
        let mut preds = Vec::new();
        while self.peek() == Tok::LBracket {
            self.bump();
            preds.push(self.expr()?);
            self.expect(Tok::RBracket, "']'")?;
        }
        Ok(preds)
    }

    fn primary_expr(&mut self) -> Result<Expr, Error> {
        let pos = self.pos();
        match self.peek() {
            Tok::Variable(QName { prefix, local }) => {
                self.bump();
                let name = match prefix {
                    Some(p) => Arc::from(format!("{{{}}}{local}", self.resolve(p, pos)?)),
                    None => Arc::from(local),
                };
                Ok(Expr::Variable { name, pos })
            }
            Tok::LParen => {
                self.bump();
                let e = self.expr()?;
                self.expect(Tok::RParen, "')'")?;
                Ok(e)
            }
            Tok::Literal(s) => {
                self.bump();
                Ok(Expr::Literal(Arc::from(s)))
            }
            Tok::Number(n) => {
                self.bump();
                Ok(Expr::Number(n))
            }
            Tok::FunctionName(QName { prefix, local }) => self.call(prefix, local, pos),
            _ => Err(self.unexpected("an expression")),
        }
    }

    fn call(&mut self, prefix: Option<&str>, local: &str, pos: usize) -> Result<Expr, Error> {
        let func = match prefix {
            None => Func::from_name(local),
            Some(_) => None,
        }
        .ok_or_else(|| {
            let shown = prefix.map_or_else(|| local.to_string(), |p| format!("{p}:{local}"));
            Error::new(
                ErrorKind::UnknownFunction,
                pos,
                format!("unknown function '{shown}()'"),
            )
        })?;
        self.bump();
        self.expect(Tok::LParen, "'('")?;
        let mut args = Vec::new();
        let mut arg_pos = Vec::new();
        if self.peek() != Tok::RParen {
            loop {
                arg_pos.push(self.pos());
                args.push(self.expr()?);
                if self.peek() != Tok::Comma {
                    break;
                }
                self.bump();
            }
        }
        self.expect(Tok::RParen, "')' or ','")?;
        let (min, max) = func.arity();
        if args.len() < min || args.len() > max {
            let expected = if min == max {
                format!("{min}")
            } else if max == usize::MAX {
                format!("at least {min}")
            } else {
                format!("{min} to {max}")
            };
            return Err(Error::new(
                ErrorKind::ArgumentCount,
                pos,
                format!(
                    "{local}() takes {expected} argument{}, found {}",
                    if expected == "1" { "" } else { "s" },
                    args.len()
                ),
            ));
        }
        if func.wants_node_set() {
            for (arg, &p) in args.iter().zip(&arg_pos) {
                require_node_set(arg, p, &format!("the argument of {local}()"))?;
            }
        }
        Ok(Expr::Call {
            func,
            args,
            arg_pos,
        })
    }
}

fn starts_step(tok: Tok<'_>) -> bool {
    matches!(
        tok,
        Tok::NameTest { .. } | Tok::NodeType(_) | Tok::Axis(_) | Tok::At | Tok::Dot | Tok::DotDot
    )
}

fn descendant_or_self() -> Step {
    Step {
        axis: Axis::DescendantOrSelf,
        test: NodeTest::Node,
        predicates: Vec::new(),
    }
}

fn require_node_set(e: &Expr, pos: usize, what: &str) -> Result<(), Error> {
    match e.static_type() {
        Type::NodeSet | Type::Any => Ok(()),
        _ => Err(Error::new(
            ErrorKind::Type,
            pos,
            format!("{what} must be a node-set"),
        )),
    }
}

/// Rewrites `descendant-or-self::node()/child::T[p]` into `descendant::T[p]`:
/// both select the same nodes, the second without visiting every node twice.
/// This holds only when no predicate depends on the proximity position or
/// size, which differ between the two (`//a[1]` counts children, not
/// descendants), so such steps are left alone.
fn optimize_steps(steps: Vec<Step>) -> Vec<Step> {
    let mut out: Vec<Step> = Vec::with_capacity(steps.len());
    for step in steps {
        if step.axis == Axis::Child
            && step.predicates.iter().all(position_independent)
            && let Some(prev) = out.last_mut()
            && prev.axis == Axis::DescendantOrSelf
            && prev.test == NodeTest::Node
            && prev.predicates.is_empty()
        {
            prev.axis = Axis::Descendant;
            prev.test = step.test;
            prev.predicates = step.predicates;
            continue;
        }
        out.push(step);
    }
    out
}

/// Whether a predicate's truth is independent of the context position and
/// size: it cannot be a number (a number tests the position), and it calls
/// neither `position()` nor `last()` outside nested predicates, which have
/// their own context.
fn position_independent(predicate: &Expr) -> bool {
    matches!(
        predicate.static_type(),
        Type::Boolean | Type::String | Type::NodeSet
    ) && !uses_position(predicate)
}

fn uses_position(e: &Expr) -> bool {
    match e {
        Expr::Or(items) | Expr::And(items) => items.iter().any(uses_position),
        Expr::Binary { first, rest } => {
            uses_position(first) || rest.iter().any(|(_, e)| uses_position(e))
        }
        Expr::Neg { expr, .. } => uses_position(expr),
        Expr::Union(items) => items.iter().any(|(e, _)| uses_position(e)),
        // Predicates of steps and filters are evaluated in their own context.
        Expr::Filter { primary, .. } => uses_position(primary),
        Expr::PathFrom { base, .. } => uses_position(base),
        Expr::Path { .. } | Expr::Literal(_) | Expr::Number(_) | Expr::Variable { .. } => false,
        Expr::Call { func, args, .. } => {
            matches!(func, Func::Position | Func::Last) || args.iter().any(uses_position)
        }
    }
}
