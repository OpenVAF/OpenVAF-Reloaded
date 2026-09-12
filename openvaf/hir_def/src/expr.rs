//! This module describes hir-level representation of expressions.
//!
//! This representation is:
//!
//! 1. Identity-based. Each expression has an `id`, so we can distinguish
//!    between different `1` in `1 + 1`.
//! 2. Independent of syntax. Though syntactic provenance information can be
//!    attached separately via id-based side map.
//! 3. Unresolved. Paths are stored as sequences of names, and not as defs the
//!    names refer to.
//!
//! See also a neighboring `body` module.

use std::fmt::Debug;

use arena::Idx;
use stdx::{impl_debug, Ieee64};
use syntax::ast::{self, BinaryOp, UnaryOp};

use crate::Path;

pub type ExprId = Idx<Expr>;

#[derive(Clone, Eq, PartialEq)]
pub enum Literal {
    String(Box<str>),
    Int(i32),
    Float(Ieee64),
    Inf,
}

impl Literal {
    pub fn unwrap_str(&self) -> &str {
        if let Literal::String(lit) = self {
            lit
        } else {
            unreachable!("called unwrap str on {self:?}")
        }
    }
    pub fn is_zero(&self) -> bool {
        match self {
            Literal::Int(0) => true,
            Literal::Float(val) => val.is_zero(),
            _ => false,
        }
    }
}

impl_debug! {
    match Literal{
        Literal::String(_) => "\"<literal>\"";
        Literal::Int(val) => "{}",val;
        Literal::Float(val) => "{}",f64::from(*val);
        Literal::Inf => "inf";
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum Expr {
    /// This is produced if the syntax tree does not have a required expression piece.
    Missing,
    Path {
        path: Path,
        port: bool,
    },
    /// A vectored-net bit-select, e.g. `bus[2]`.
    BitSelect {
        base: Path,
        index: ExprId,
    },
    BinaryOp {
        lhs: ExprId,
        rhs: ExprId,
        op: Option<BinaryOp>,
    },
    UnaryOp {
        expr: ExprId,
        op: UnaryOp,
    },
    Select {
        cond: ExprId,
        then_val: ExprId,
        else_val: ExprId,
    },
    Call {
        fun: Option<Path>,
        args: Vec<ExprId>,
    },
    Array(Vec<ExprId>),
    /// Array element / bus node access `base[index]`.
    Index {
        base: ExprId,
        index: ExprId,
    },
    Literal(Literal),
}

impl Expr {
    #[inline]
    pub fn walk_child_exprs(&self, mut f: impl FnMut(ExprId)) {
        match *self {
            Expr::Missing | Expr::Path { .. } | Expr::Literal(_) => {}
            Expr::BitSelect { index, .. } => f(index),
            Expr::BinaryOp { lhs, rhs, .. } => {
                f(lhs);
                f(rhs);
            }
            Expr::UnaryOp { expr, .. } => f(expr),
            Expr::Select { cond, then_val, else_val } => {
                f(cond);
                f(then_val);
                f(else_val);
            }
            Expr::Index { base, index } => {
                f(base);
                f(index);
            }
            Expr::Call { args: ref exprs, .. } | Expr::Array(ref exprs) => {
                for e in exprs {
                    f(*e)
                }
            }
        }
    }

    pub fn unwrap_literal(&self) -> &Literal {
        if let Expr::Literal(lit) = self {
            lit
        } else {
            unreachable!("called unwrap_literal on {self:?}")
        }
    }
}

pub type StmtId = Idx<Stmt>;

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum Stmt {
    Missing,
    Empty,
    Expr(ExprId),
    EventControl {
        /// The event expressions ORed together with `or` (VAMS-2023 5.10.1); the
        /// body runs when any of them occurs. Usually exactly one.
        events: Vec<Event>,
        body: StmtId,
    },
    Assignment {
        dst: ExprId,
        val: ExprId,
        assignment_kind: ast::AssignOp,
    },
    Block {
        /*scope: Option<BlockId>,*/ body: Vec<StmtId>,
    },
    If {
        cond: ExprId,
        then_branch: StmtId,
        else_branch: StmtId,
    },
    ForLoop {
        init: StmtId,
        cond: ExprId,
        incr: StmtId,
        body: StmtId,
    },
    WhileLoop {
        cond: ExprId,
        body: StmtId,
    },
    Case {
        discr: ExprId,
        case_arms: Vec<Case>,
    }, // TODO lint on unreachable
    /// VAMS-2023 5.10.4: `-> event_identifier;`. `event` is the path expression
    /// naming the event so it is resolved like any other reference.
    EventTrigger {
        event: ExprId,
    },
    /// VAMS-2023 §5.11 — exit the innermost loop.
    Break,
    /// VAMS-2023 §5.11 — skip to the end of the innermost loop (re-check condition).
    Continue,
    /// VAMS-2023 §5.11 / §4.7.2.2 — early exit from an analog user-defined function.
    Return {
        value: Option<ExprId>,
    },
}

#[derive(Debug, Eq, PartialEq, Hash, Clone, Copy)]
pub enum GlobalEvent {
    InitialStep,
    FinalStep,
}

// non_exhaustive because currently the full standard is not implemented
#[derive(Debug, Eq, PartialEq, Hash, Clone)]
#[non_exhaustive]
pub enum Event {
    Global {
        kind: GlobalEvent,
        phases: Vec<String>,
    },
    /// A monitored analog event such as `@(cross(...))` / `@(timer(...))`. Variables
    /// assigned inside its body are given cross-timestep retention during lowering.
    ///
    /// `call` is the event-function call expression (VAMS-2023 5.10.3), collected so
    /// that its arguments are name-resolved and type-checked. It is `None` when the
    /// event expression was missing or was not a call. The call itself is never
    /// lowered: the event condition does not take part in scheduling, the guarded
    /// body is always evaluated (see `hir_lower`'s `EventControl`).
    Cross {
        call: Option<ExprId>,
    },
    /// A named event (VAMS-2023 5.10.4): `@(ana_event)`. `event` is the path
    /// expression naming the event.
    Named {
        event: ExprId,
    },
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum CaseCond {
    Default,
    Vals(Vec<ExprId>), // TODO PROFILE: SmallVec<[ExprId; 1]> here
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Case {
    pub cond: CaseCond,
    pub body: StmtId,
}

impl Stmt {
    #[inline]
    pub fn walk_child_exprs(&self, mut f: impl FnMut(ExprId)) {
        match *self {
            Stmt::Empty | Stmt::Missing | Stmt::Block { .. } | Stmt::Break | Stmt::Continue => (),
            Stmt::EventControl { ref events, .. } => {
                for event in events {
                    match *event {
                        Event::Named { event } => f(event),
                        Event::Cross { call: Some(call) } => f(call),
                        _ => (),
                    }
                }
            }
            Stmt::EventTrigger { event } => f(event),
            Stmt::If { cond: expr, .. }
            | Stmt::ForLoop { cond: expr, .. }
            | Stmt::WhileLoop { cond: expr, .. }
            | Stmt::Expr(expr) => f(expr),
            Stmt::Return { value: Some(expr) } => f(expr),
            Stmt::Return { value: None } => (),
            Stmt::Assignment { dst, val, .. } => {
                f(dst);
                f(val)
            }
            Stmt::Case { discr, ref case_arms, .. } => {
                f(discr);
                for case in case_arms {
                    if let CaseCond::Vals(ref vals) = case.cond {
                        for val in vals {
                            f(*val)
                        }
                    }
                }
            }
        }
    }

    #[inline]
    pub fn walk_child_stmts(&self, mut f: impl FnMut(StmtId)) {
        match *self {
            Stmt::Expr(_)
            | Stmt::Assignment { .. }
            | Stmt::Missing
            | Stmt::Empty
            | Stmt::EventTrigger { .. }
            | Stmt::Break
            | Stmt::Continue
            | Stmt::Return { .. } => (),
            Stmt::WhileLoop { body, .. } | Stmt::EventControl { body, .. } => f(body),
            Stmt::If { then_branch: true_stmt, else_branch: false_stmt, .. } => {
                f(true_stmt);
                f(false_stmt);
            }
            Stmt::ForLoop { init, incr, body, .. } => {
                f(init);
                f(incr);
                f(body);
            }
            Stmt::Case { ref case_arms, .. } => {
                for arm in case_arms {
                    f(arm.body)
                }
            }
            Stmt::Block { ref body, .. } => {
                for stmt in body {
                    f(*stmt)
                }
            }
        }
    }

    #[inline]
    pub fn unwrap_expr(&self) -> ExprId {
        if let Stmt::Expr(e) = self {
            *e
        } else {
            unreachable!("Called unwrap_expr on {:?}", self)
        }
    }
}
