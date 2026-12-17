//! The compiled form of an expression.

use std::sync::Arc;

/// The thirteen XPath 1.0 axes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::enum_variant_names)]
pub(crate) enum Axis {
    Ancestor,
    AncestorOrSelf,
    Attribute,
    Child,
    Descendant,
    DescendantOrSelf,
    Following,
    FollowingSibling,
    Namespace,
    Parent,
    Preceding,
    PrecedingSibling,
    SelfAxis,
}

impl Axis {
    pub(crate) fn from_name(name: &str) -> Option<Axis> {
        Some(match name {
            "ancestor" => Axis::Ancestor,
            "ancestor-or-self" => Axis::AncestorOrSelf,
            "attribute" => Axis::Attribute,
            "child" => Axis::Child,
            "descendant" => Axis::Descendant,
            "descendant-or-self" => Axis::DescendantOrSelf,
            "following" => Axis::Following,
            "following-sibling" => Axis::FollowingSibling,
            "namespace" => Axis::Namespace,
            "parent" => Axis::Parent,
            "preceding" => Axis::Preceding,
            "preceding-sibling" => Axis::PrecedingSibling,
            "self" => Axis::SelfAxis,
            _ => return None,
        })
    }

    /// Reverse axes deliver nodes in reverse document order, and proximity
    /// positions in their predicates count backwards.
    pub(crate) fn is_reverse(self) -> bool {
        matches!(
            self,
            Axis::Ancestor | Axis::AncestorOrSelf | Axis::Preceding | Axis::PrecedingSibling
        )
    }
}

/// `comment()`, `text()`, `processing-instruction()` and `node()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NodeTypeTest {
    Comment,
    Text,
    ProcessingInstruction,
    Node,
}

impl NodeTypeTest {
    pub(crate) fn from_name(name: &str) -> Option<NodeTypeTest> {
        Some(match name {
            "comment" => NodeTypeTest::Comment,
            "text" => NodeTypeTest::Text,
            "processing-instruction" => NodeTypeTest::ProcessingInstruction,
            "node" => NodeTypeTest::Node,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum NodeTest {
    /// `node()`.
    Node,
    Text,
    Comment,
    /// `processing-instruction()` with an optional target literal.
    Pi(Option<Arc<str>>),
    /// A name test on the principal node type of the axis. `local` is `None`
    /// for `*` and `prefix:*`; `ns` is the resolved namespace URI, `None` for
    /// an unprefixed name (the null namespace) or a bare `*`, which matches
    /// any namespace (both `None`).
    Name {
        ns: Option<Arc<str>>,
        local: Option<Arc<str>>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Step {
    pub axis: Axis,
    pub test: NodeTest,
    pub predicates: Vec<Expr>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BinOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
}

/// The 27 functions of the XPath 1.0 core library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Func {
    Last,
    Position,
    Count,
    Id,
    LocalName,
    NamespaceUri,
    Name,
    String,
    Concat,
    StartsWith,
    Contains,
    SubstringBefore,
    SubstringAfter,
    Substring,
    StringLength,
    NormalizeSpace,
    Translate,
    Boolean,
    Not,
    True,
    False,
    Lang,
    Number,
    Sum,
    Floor,
    Ceiling,
    Round,
}

/// Static result type of an expression; `Any` for variable references.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Type {
    NodeSet,
    String,
    Number,
    Boolean,
    Any,
}

impl Func {
    pub(crate) fn from_name(name: &str) -> Option<Func> {
        Some(match name {
            "last" => Func::Last,
            "position" => Func::Position,
            "count" => Func::Count,
            "id" => Func::Id,
            "local-name" => Func::LocalName,
            "namespace-uri" => Func::NamespaceUri,
            "name" => Func::Name,
            "string" => Func::String,
            "concat" => Func::Concat,
            "starts-with" => Func::StartsWith,
            "contains" => Func::Contains,
            "substring-before" => Func::SubstringBefore,
            "substring-after" => Func::SubstringAfter,
            "substring" => Func::Substring,
            "string-length" => Func::StringLength,
            "normalize-space" => Func::NormalizeSpace,
            "translate" => Func::Translate,
            "boolean" => Func::Boolean,
            "not" => Func::Not,
            "true" => Func::True,
            "false" => Func::False,
            "lang" => Func::Lang,
            "number" => Func::Number,
            "sum" => Func::Sum,
            "floor" => Func::Floor,
            "ceiling" => Func::Ceiling,
            "round" => Func::Round,
            _ => return None,
        })
    }

    /// Minimum and maximum argument counts (`usize::MAX` for `concat`).
    pub(crate) fn arity(self) -> (usize, usize) {
        match self {
            Func::Last | Func::Position | Func::True | Func::False => (0, 0),
            Func::LocalName
            | Func::NamespaceUri
            | Func::Name
            | Func::String
            | Func::StringLength
            | Func::NormalizeSpace
            | Func::Number => (0, 1),
            Func::Count
            | Func::Id
            | Func::Boolean
            | Func::Not
            | Func::Lang
            | Func::Sum
            | Func::Floor
            | Func::Ceiling
            | Func::Round => (1, 1),
            Func::StartsWith | Func::Contains | Func::SubstringBefore | Func::SubstringAfter => {
                (2, 2)
            }
            Func::Substring => (2, 3),
            Func::Translate => (3, 3),
            Func::Concat => (2, usize::MAX),
        }
    }

    pub(crate) fn return_type(self) -> Type {
        match self {
            Func::Last
            | Func::Position
            | Func::Count
            | Func::StringLength
            | Func::Number
            | Func::Sum
            | Func::Floor
            | Func::Ceiling
            | Func::Round => Type::Number,
            Func::Id => Type::NodeSet,
            Func::LocalName
            | Func::NamespaceUri
            | Func::Name
            | Func::String
            | Func::Concat
            | Func::SubstringBefore
            | Func::SubstringAfter
            | Func::Substring
            | Func::NormalizeSpace
            | Func::Translate => Type::String,
            Func::StartsWith
            | Func::Contains
            | Func::Boolean
            | Func::Not
            | Func::True
            | Func::False
            | Func::Lang => Type::Boolean,
        }
    }

    /// Whether the arguments must be node-sets.
    pub(crate) fn wants_node_set(self) -> bool {
        matches!(
            self,
            Func::Count | Func::Sum | Func::LocalName | Func::NamespaceUri | Func::Name
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Expr {
    Or(Vec<Expr>),
    And(Vec<Expr>),
    /// A left-associative chain of operators of one precedence level.
    Binary {
        first: Box<Expr>,
        rest: Vec<(BinOp, Expr)>,
    },
    /// Unary minus; `negate` is false when an even number of `-` signs cancel
    /// out (the operand is still converted to a number).
    Neg {
        expr: Box<Expr>,
        negate: bool,
    },
    /// Operands with the byte position used for run-time type errors.
    Union(Vec<(Expr, usize)>),
    Path {
        absolute: bool,
        steps: Vec<Step>,
    },
    /// A filter expression with at least one predicate.
    Filter {
        primary: Box<Expr>,
        predicates: Vec<Expr>,
        pos: usize,
    },
    /// `FilterExpr '/' RelativeLocationPath` (and `//`).
    PathFrom {
        base: Box<Expr>,
        steps: Vec<Step>,
        pos: usize,
    },
    Literal(Arc<str>),
    Number(f64),
    /// A variable reference, by expanded name in Clark notation (`{uri}local`).
    Variable {
        name: Arc<str>,
        pos: usize,
    },
    Call {
        func: Func,
        args: Vec<Expr>,
        /// Byte position of each argument, for run-time type errors.
        arg_pos: Vec<usize>,
    },
}

impl Expr {
    pub(crate) fn static_type(&self) -> Type {
        match self {
            Expr::Or(_) | Expr::And(_) => Type::Boolean,
            Expr::Binary { rest, .. } => match rest.first().map(|r| r.0) {
                Some(BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod) => {
                    Type::Number
                }
                _ => Type::Boolean,
            },
            Expr::Neg { .. } | Expr::Number(_) => Type::Number,
            Expr::Union(_) | Expr::Path { .. } | Expr::Filter { .. } | Expr::PathFrom { .. } => {
                Type::NodeSet
            }
            Expr::Literal(_) => Type::String,
            Expr::Variable { .. } => Type::Any,
            Expr::Call { func, .. } => func.return_type(),
        }
    }

    /// Whether a predicate's truth is independent of the context position and
    /// size: it cannot be a number (a number tests the position) or a
    /// variable (which may hold one), and it calls neither `position()` nor
    /// `last()` outside nested predicates, which have their own context.
    pub(crate) fn is_position_independent(&self) -> bool {
        matches!(
            self.static_type(),
            Type::Boolean | Type::String | Type::NodeSet
        ) && !self.uses_position()
    }

    fn uses_position(&self) -> bool {
        match self {
            Expr::Or(items) | Expr::And(items) => items.iter().any(Expr::uses_position),
            Expr::Binary { first, rest } => {
                first.uses_position() || rest.iter().any(|(_, e)| e.uses_position())
            }
            Expr::Neg { expr, .. } => expr.uses_position(),
            Expr::Union(items) => items.iter().any(|(e, _)| e.uses_position()),
            // Predicates of steps and filters are evaluated in their own context.
            Expr::Filter { primary, .. } => primary.uses_position(),
            Expr::PathFrom { base, .. } => base.uses_position(),
            Expr::Path { .. } | Expr::Literal(_) | Expr::Number(_) | Expr::Variable { .. } => false,
            Expr::Call { func, args, .. } => {
                matches!(func, Func::Position | Func::Last) || args.iter().any(Expr::uses_position)
            }
        }
    }
}
