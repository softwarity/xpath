//! Recursive-descent parser for the XPath 1.0 grammar, with static type
//! checks and a semantics-preserving rewrite of `//x[p]`.

use std::sync::Arc;

use crate::ast::{Axis, BinOp, Expr, Func, NodeTest, NodeTypeTest, Step, Type};
use crate::error::{Error, ErrorKind, quoted};
use crate::lexer::{Lexer, Op, QName, Tok, Token};
use crate::namespaces::Namespaces;

/// Maximum nesting depth of an expression. The expression itself is level 1,
/// and parentheses, predicates and function arguments each open one more, so
/// at most 31 of them can nest, far more than any real selector needs.
/// Deeper expressions are rejected with
/// [`ErrorKind::TooDeep`](crate::ErrorKind::TooDeep), which bounds the
/// recursion of both compilation and evaluation: the deepest expressions need
/// about 130 KiB of stack in a release build and 650 KiB in a debug build,
/// within the 1 MiB of a Windows main thread and the 2 MiB of a tokio worker
/// thread. Operator chains and location paths do not nest, so their length
/// is not limited.
///
/// ```
/// use xpath::{ErrorKind, XPath, MAX_NESTING};
///
/// let nested = |n: usize| format!("{}1{}", "(".repeat(n), ")".repeat(n));
/// assert!(XPath::compile(&nested(MAX_NESTING - 1)).is_ok());
/// assert_eq!(XPath::compile(&nested(MAX_NESTING)).unwrap_err().kind(), ErrorKind::TooDeep);
/// ```
pub const MAX_NESTING: usize = 32;

type R<T> = Result<T, Error>;

struct Parser<'s, 'n> {
    lexer: Lexer<'s>,
    /// The current token (one token of lookahead): the lexer has not read
    /// past it.
    cur: Token<'s>,
    ns: &'n Namespaces,
    depth: usize,
}

pub(crate) fn parse(src: &str, ns: &Namespaces) -> R<Expr> {
    let mut lexer = Lexer::new(src);
    let cur = lexer.next_token()?;
    let mut p = Parser {
        lexer,
        cur,
        ns,
        depth: 0,
    };
    let expr = p.expr()?;
    if p.peek() != Tok::Eof {
        return Err(p.unexpected("end of expression"));
    }
    Ok(expr)
}

fn describe(tok: Tok<'_>) -> &'static str {
    match tok {
        Tok::Eof => "end of expression",
        Tok::LParen => "'('",
        Tok::RParen => "')'",
        Tok::LBracket => "'['",
        Tok::RBracket => "']'",
        Tok::Comma => "','",
        Tok::Dot => "'.'",
        Tok::DotDot => "'..'",
        Tok::At => "'@'",
        Tok::ColonColon => "'::'",
        Tok::Literal(_) => "a string literal",
        Tok::Number(_) => "a number",
        Tok::Variable(_) => "a variable reference",
        Tok::Op(_) => "an operator",
        Tok::FunctionName(_) => "a function call",
        Tok::NodeType(_) => "a node type test",
        Tok::Axis(_) => "an axis",
        Tok::NameTest(_) => "a name",
    }
}

fn starts_step(tok: Tok<'_>) -> bool {
    matches!(
        tok,
        Tok::NameTest(_) | Tok::NodeType(_) | Tok::Axis(_) | Tok::At | Tok::Dot | Tok::DotDot
    )
}

fn step(axis: Axis, test: NodeTest) -> Step {
    Step {
        axis,
        test,
        predicates: Vec::new(),
    }
}

fn require_node_set(e: &Expr, pos: usize, what: &str) -> R<()> {
    match e.static_type() {
        Type::NodeSet | Type::Any => Ok(()),
        Type::String | Type::Number | Type::Boolean => Err(Error::new(
            ErrorKind::Type,
            pos,
            format!("{what} must be a node-set"),
        )),
    }
}

impl<'s> Parser<'s, '_> {
    fn peek(&self) -> Tok<'s> {
        self.cur.tok
    }

    fn pos(&self) -> usize {
        self.cur.pos
    }

    fn bump(&mut self) -> R<()> {
        if self.cur.tok != Tok::Eof {
            self.cur = self.lexer.next_token()?;
        }
        Ok(())
    }

    fn unexpected(&self, expected: &str) -> Error {
        Error::new(
            ErrorKind::Syntax,
            self.pos(),
            format!("expected {expected}, found {}", describe(self.peek())),
        )
    }

    fn expect(&mut self, tok: Tok<'s>, what: &str) -> R<()> {
        if self.peek() == tok {
            self.bump()
        } else {
            Err(self.unexpected(what))
        }
    }

    fn eat_op(&mut self, op: Op) -> R<bool> {
        if self.peek() == Tok::Op(op) {
            self.bump()?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn resolve(&self, prefix: &str, pos: usize) -> R<Arc<str>> {
        self.ns.get(prefix).map(Arc::from).ok_or_else(|| {
            Error::new(
                ErrorKind::UnknownPrefix,
                pos,
                format!("namespace prefix '{}' is not declared", quoted(prefix)),
            )
        })
    }

    fn expr(&mut self) -> R<Expr> {
        if self.depth >= MAX_NESTING {
            return Err(Error::new(
                ErrorKind::TooDeep,
                self.pos(),
                format!("expression nests deeper than {MAX_NESTING} levels"),
            ));
        }
        self.depth += 1;
        let e = self.list(Op::Or, Self::and_expr, Expr::Or);
        self.depth -= 1;
        e
    }

    fn and_expr(&mut self) -> R<Expr> {
        self.list(Op::And, Self::equality_expr, Expr::And)
    }

    /// `next (op next)*`, as `wrap(items)` when there are several.
    fn list(
        &mut self,
        op: Op,
        next: fn(&mut Self) -> R<Expr>,
        wrap: fn(Vec<Expr>) -> Expr,
    ) -> R<Expr> {
        let first = next(self)?;
        if self.peek() != Tok::Op(op) {
            return Ok(first);
        }
        let mut items = vec![first];
        while self.eat_op(op)? {
            items.push(next(self)?);
        }
        Ok(wrap(items))
    }

    /// A left-associative chain of the operators `ops`.
    fn chain(&mut self, ops: &[(Op, BinOp)], next: fn(&mut Self) -> R<Expr>) -> R<Expr> {
        let first = next(self)?;
        let mut rest = Vec::new();
        loop {
            let tok = self.peek();
            let Some(&(_, bin)) = ops.iter().find(|(op, _)| tok == Tok::Op(*op)) else {
                break;
            };
            self.bump()?;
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

    fn equality_expr(&mut self) -> R<Expr> {
        self.chain(
            &[(Op::Eq, BinOp::Eq), (Op::Ne, BinOp::Ne)],
            Self::relational_expr,
        )
    }

    fn relational_expr(&mut self) -> R<Expr> {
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

    fn additive_expr(&mut self) -> R<Expr> {
        self.chain(
            &[(Op::Plus, BinOp::Add), (Op::Minus, BinOp::Sub)],
            Self::multiplicative_expr,
        )
    }

    fn multiplicative_expr(&mut self) -> R<Expr> {
        self.chain(
            &[
                (Op::Mul, BinOp::Mul),
                (Op::Div, BinOp::Div),
                (Op::Mod, BinOp::Mod),
            ],
            Self::unary_expr,
        )
    }

    fn unary_expr(&mut self) -> R<Expr> {
        let mut signs = 0usize;
        while self.eat_op(Op::Minus)? {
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

    fn union_expr(&mut self) -> R<Expr> {
        let pos = self.pos();
        let first = self.path_expr()?;
        if self.peek() != Tok::Op(Op::Pipe) {
            return Ok(first);
        }
        require_node_set(&first, pos, "the operand of '|'")?;
        let mut items = vec![(first, pos)];
        while self.eat_op(Op::Pipe)? {
            let pos = self.pos();
            let e = self.path_expr()?;
            require_node_set(&e, pos, "the operand of '|'")?;
            items.push((e, pos));
        }
        Ok(Expr::Union(items))
    }

    fn path_expr(&mut self) -> R<Expr> {
        let tok = self.peek();
        match tok {
            Tok::Variable(_)
            | Tok::LParen
            | Tok::Literal(_)
            | Tok::Number(_)
            | Tok::FunctionName(_) => self.filter_path(),
            Tok::Op(Op::Slash) => {
                self.bump()?;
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

    /// `FilterExpr`, then `('/' | '//') RelativeLocationPath` if present.
    fn filter_path(&mut self) -> R<Expr> {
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

    /// Parses `('/' | '//') RelativeLocationPath`, the separator included.
    fn relative_path(&mut self, steps: &mut Vec<Step>) -> R<()> {
        if self.eat_op(Op::DoubleSlash)? {
            steps.push(step(Axis::DescendantOrSelf, NodeTest::Node));
        } else {
            self.bump()?; // '/'
        }
        self.step_list(steps)
    }

    fn step_list(&mut self, steps: &mut Vec<Step>) -> R<()> {
        steps.push(self.step()?);
        loop {
            if self.eat_op(Op::DoubleSlash)? {
                steps.push(step(Axis::DescendantOrSelf, NodeTest::Node));
            } else if !self.eat_op(Op::Slash)? {
                return Ok(());
            }
            steps.push(self.step()?);
        }
    }

    fn step(&mut self) -> R<Step> {
        let axis = match self.peek() {
            Tok::Dot => {
                self.bump()?;
                return Ok(step(Axis::SelfAxis, NodeTest::Node));
            }
            Tok::DotDot => {
                self.bump()?;
                return Ok(step(Axis::Parent, NodeTest::Node));
            }
            Tok::Axis(axis) => {
                self.bump()?;
                self.expect(Tok::ColonColon, "'::'")?;
                axis
            }
            Tok::At => {
                self.bump()?;
                Axis::Attribute
            }
            _ => Axis::Child,
        };
        let test = self.node_test()?;
        Ok(Step {
            axis,
            test,
            predicates: self.predicates()?,
        })
    }

    fn node_test(&mut self) -> R<NodeTest> {
        let pos = self.pos();
        match self.peek() {
            Tok::NameTest(QName { prefix, local }) => {
                // Resolved before reading on, so that an undeclared prefix is
                // reported before an error further right.
                let ns = prefix.map(|p| self.resolve(p, pos)).transpose()?;
                self.bump()?;
                Ok(NodeTest::Name {
                    ns,
                    local: local.map(Arc::from),
                })
            }
            Tok::NodeType(kind) => {
                self.bump()?;
                self.expect(Tok::LParen, "'('")?;
                let test = match kind {
                    NodeTypeTest::Node => NodeTest::Node,
                    NodeTypeTest::Text => NodeTest::Text,
                    NodeTypeTest::Comment => NodeTest::Comment,
                    NodeTypeTest::ProcessingInstruction => match self.peek() {
                        Tok::Literal(target) => {
                            self.bump()?;
                            NodeTest::Pi(Some(Arc::from(target)))
                        }
                        _ => NodeTest::Pi(None),
                    },
                };
                self.expect(Tok::RParen, "')'")?;
                Ok(test)
            }
            _ => Err(self.unexpected("a node test")),
        }
    }

    fn predicates(&mut self) -> R<Vec<Expr>> {
        let mut preds = Vec::new();
        while self.peek() == Tok::LBracket {
            self.bump()?;
            preds.push(self.expr()?);
            self.expect(Tok::RBracket, "']'")?;
        }
        Ok(preds)
    }

    fn primary_expr(&mut self) -> R<Expr> {
        let pos = self.pos();
        match self.peek() {
            Tok::Variable(QName { prefix, local }) => {
                let name = match prefix {
                    Some(p) => {
                        Arc::from(crate::value::expanded_name(&self.resolve(p, pos)?, local))
                    }
                    None => Arc::from(local),
                };
                self.bump()?;
                Ok(Expr::Variable { name, pos })
            }
            Tok::LParen => {
                self.bump()?;
                let e = self.expr()?;
                self.expect(Tok::RParen, "')'")?;
                Ok(e)
            }
            Tok::Literal(s) => {
                self.bump()?;
                Ok(Expr::Literal(Arc::from(s)))
            }
            Tok::Number(n) => {
                self.bump()?;
                Ok(Expr::Number(n))
            }
            Tok::FunctionName(name) => self.call(name, pos),
            _ => Err(self.unexpected("an expression")),
        }
    }

    fn call(&mut self, name: QName<'s>, pos: usize) -> R<Expr> {
        let QName { prefix, local } = name;
        let func = prefix
            .is_none()
            .then(|| Func::from_name(local))
            .flatten()
            .ok_or_else(|| {
                let shown =
                    quoted(&prefix.map_or_else(|| local.to_string(), |p| format!("{p}:{local}")));
                Error::new(
                    ErrorKind::UnknownFunction,
                    pos,
                    format!("unknown function '{shown}()'"),
                )
            })?;
        self.bump()?;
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
                self.bump()?;
            }
        }
        // Checked before reading past ')', so that these errors, to its left,
        // come before any error after it.
        if self.peek() == Tok::RParen {
            check_arity(func, local, args.len(), pos)?;
            if func.wants_node_set() {
                for (arg, &p) in args.iter().zip(&arg_pos) {
                    require_node_set(arg, p, &format!("the argument of {local}()"))?;
                }
            }
        }
        self.expect(Tok::RParen, "')' or ','")?;
        Ok(Expr::Call {
            func,
            args,
            arg_pos,
        })
    }
}

fn check_arity(func: Func, name: &str, found: usize, pos: usize) -> R<()> {
    let (min, max) = func.arity();
    if (min..=max).contains(&found) {
        return Ok(());
    }
    let expected = if min == max {
        format!("{min} argument{}", if min == 1 { "" } else { "s" })
    } else if max == usize::MAX {
        format!("at least {min} arguments")
    } else {
        format!("{min} to {max} arguments")
    };
    Err(Error::new(
        ErrorKind::ArgumentCount,
        pos,
        format!("{name}() takes {expected}, found {found}"),
    ))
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
            && step.predicates.iter().all(Expr::is_position_independent)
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
