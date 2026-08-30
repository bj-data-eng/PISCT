use proc_macro2::Span;
use syn::{Ident, LitByteStr, LitFloat, LitInt, LitStr, Type, Visibility};

#[derive(Debug)]
pub(crate) struct AuthoredProgram {
    pub(crate) visibility: Visibility,
    pub(crate) name: Ident,
    pub(crate) items: Vec<ProgramItem>,
}

#[derive(Debug)]
pub(crate) enum ProgramItem {
    Type(TypeDeclaration),
    Relation(RelationDeclaration),
    Rule(Rule),
    Module(RuleModule),
}

#[derive(Debug, Clone)]
pub(crate) enum TypeDeclaration {
    Newtype { name: Ident, inner: Type },
    Enum { name: Ident, variants: Vec<Ident> },
    Record { name: Ident, fields: Vec<TypedName> },
}

impl TypeDeclaration {
    pub(crate) fn name(&self) -> &Ident {
        match self {
            Self::Newtype { name, .. } | Self::Enum { name, .. } | Self::Record { name, .. } => {
                name
            }
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct TypedName {
    pub(crate) name: Ident,
    pub(crate) ty: Type,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RelationOwnership {
    Input,
    Derived,
}

#[derive(Debug, Clone)]
pub(crate) struct RelationDeclaration {
    pub(crate) ownership: RelationOwnership,
    pub(crate) name: Ident,
    pub(crate) columns: Vec<TypedName>,
}

#[derive(Debug)]
pub(crate) struct RuleModule {
    pub(crate) name: Ident,
    pub(crate) items: Vec<RuleModuleItem>,
}

#[derive(Debug)]
pub(crate) enum RuleModuleItem {
    Rule(Rule),
    Module(RuleModule),
}

#[derive(Debug, Clone)]
pub(crate) struct Rule {
    pub(crate) name: Ident,
    pub(crate) head: Atom,
    pub(crate) body: Vec<Literal>,
}

#[derive(Debug, Clone)]
pub(crate) struct Atom {
    pub(crate) relation: Ident,
    pub(crate) terms: Vec<Term>,
}

#[derive(Debug, Clone)]
pub(crate) enum Literal {
    Positive(Atom),
    Negative {
        not_span: Span,
        atom: Atom,
    },
    Comparison {
        left: Term,
        operator: ComparisonOperator,
        right: Term,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ComparisonOperator {
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
}

#[derive(Debug, Clone)]
pub(crate) struct Term {
    pub(crate) kind: TermKind,
    pub(crate) span: Span,
}

#[derive(Debug, Clone)]
pub(crate) enum TermKind {
    Variable(Ident),
    Wildcard,
    Integer {
        negative: bool,
        literal: LitInt,
    },
    Float(LitFloat),
    Boolean(bool),
    Text(LitStr),
    Bytes(LitByteStr),
    Tuple(Vec<Term>),
    Path {
        ty: Ident,
        member: Ident,
    },
    Call {
        function: Ident,
        arguments: Vec<Term>,
    },
    Record {
        ty: Ident,
        fields: Vec<(Ident, Term)>,
    },
}
