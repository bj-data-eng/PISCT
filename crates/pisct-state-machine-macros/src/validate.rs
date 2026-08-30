use std::collections::{BTreeMap, BTreeSet};

use proc_macro2::Span;
use syn::{Error, Ident, Type, Visibility};

use crate::ast::{
    Atom, AuthoredProgram, ComparisonOperator, Literal, ProgramItem, RelationOwnership, Rule,
    RuleModule, RuleModuleItem, Term, TermKind, TypeDeclaration,
};

const MAX_U16_ITEMS: usize = u16::MAX as usize;
const MAX_STATIC_DEPTH: usize = 128;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ResolvedType {
    Bool,
    I64,
    U64,
    Text,
    Bytes,
    Tuple(Vec<Self>),
    Named(String),
}

#[derive(Debug, Clone)]
pub(crate) struct ValidatedProgram {
    pub(crate) visibility: Visibility,
    pub(crate) name: Ident,
    pub(crate) identity: String,
    pub(crate) types: Vec<ValidatedType>,
    pub(crate) relations: Vec<ValidatedRelation>,
    pub(crate) rules: Vec<ValidatedRule>,
    pub(crate) strata: Vec<Vec<u64>>,
}

#[derive(Debug, Clone)]
pub(crate) struct ValidatedType {
    pub(crate) name: Ident,
    pub(crate) identity: String,
    pub(crate) kind: ValidatedTypeKind,
}

#[derive(Debug, Clone)]
pub(crate) enum ValidatedTypeKind {
    Newtype(ResolvedType),
    Enum(Vec<Ident>),
    Record(Vec<ValidatedField>),
}

#[derive(Debug, Clone)]
pub(crate) struct ValidatedField {
    pub(crate) name: Ident,
    pub(crate) ty: ResolvedType,
}

#[derive(Debug, Clone)]
pub(crate) struct ValidatedRelation {
    pub(crate) id: u64,
    pub(crate) identity: String,
    pub(crate) ownership: RelationOwnership,
    pub(crate) name: Ident,
    pub(crate) columns: Vec<ValidatedField>,
}

#[derive(Debug, Clone)]
pub(crate) struct ValidatedRule {
    pub(crate) id: u64,
    pub(crate) identity: String,
    pub(crate) name: String,
    pub(crate) head: ResolvedAtom,
    pub(crate) body: Vec<ResolvedLiteral>,
    pub(crate) stratum: u16,
    pub(crate) aggregate: bool,
    head_relation_index: usize,
    dependencies: Vec<DependencyEdge>,
    span: Span,
}

#[derive(Debug, Clone)]
pub(crate) struct ResolvedAtom {
    pub(crate) relation_id: u64,
    pub(crate) terms: Vec<ResolvedTerm>,
}

#[derive(Debug, Clone)]
pub(crate) enum ResolvedLiteral {
    Positive(ResolvedAtom),
    Negative(ResolvedAtom),
    Comparison {
        operator: ComparisonOperator,
        left: ResolvedTerm,
        right: ResolvedTerm,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AggregateKind {
    Count,
    Min,
    Max,
    Sum,
}

#[derive(Debug, Clone)]
pub(crate) enum ResolvedTerm {
    Variable(u16),
    Wildcard,
    Constant(ConstantValue),
    Aggregate(AggregateKind, u16),
}

#[derive(Debug, Clone)]
pub(crate) enum ConstantValue {
    Bool(bool),
    I64(i64),
    U64(u64),
    Text(String),
    Bytes(Vec<u8>),
    Tuple(Vec<Self>),
    Newtype {
        type_name: String,
        value: Box<Self>,
    },
    Record {
        type_name: String,
        fields: Vec<Self>,
    },
    Enum {
        type_name: String,
        variant: u16,
    },
}

#[derive(Default)]
struct Errors(Option<Error>);

impl Errors {
    fn push(&mut self, error: Error) {
        if let Some(current) = &mut self.0 {
            current.combine(error);
        } else {
            self.0 = Some(error);
        }
    }

    fn at(&mut self, span: Span, message: impl std::fmt::Display) {
        self.push(Error::new(span, message));
    }

    fn finish(self) -> Result<(), Error> {
        self.0.map_or(Ok(()), Err)
    }
}

#[derive(Debug)]
struct AuthoredRule {
    module_path: Vec<String>,
    rule: Rule,
}

#[derive(Debug, Clone)]
enum PendingTerm {
    Variable(String),
    Wildcard,
    Constant(ConstantValue),
    Aggregate(AggregateKind, String),
}

#[derive(Debug, Clone)]
struct PendingAtom {
    relation_id: u64,
    terms: Vec<PendingTerm>,
}

#[derive(Debug, Clone)]
enum PendingLiteral {
    Positive(PendingAtom),
    Negative(PendingAtom),
    Comparison {
        operator: ComparisonOperator,
        left: PendingTerm,
        right: PendingTerm,
    },
}

#[derive(Debug)]
struct PendingRule {
    id: u64,
    identity: String,
    name: String,
    head_relation_index: usize,
    head: PendingAtom,
    body: Vec<PendingLiteral>,
    aggregate: bool,
    dependencies: Vec<DependencyEdge>,
    span: Span,
}

#[derive(Debug, Clone)]
struct DependencyEdge {
    relation_index: usize,
    negative: bool,
    span: Span,
}

pub(crate) fn validate(authored: AuthoredProgram) -> Result<ValidatedProgram, Error> {
    let mut errors = Errors::default();
    if !matches!(authored.visibility, Visibility::Public(_)) {
        errors.at(
            authored.name.span(),
            "a state-machine program must use exactly `pub mod name { ... }`",
        );
    }
    validate_name(&authored.name, NameContext::Program, &mut errors);

    let mut type_declarations = Vec::new();
    let mut relation_declarations = Vec::new();
    let mut authored_rules = Vec::new();
    let mut root_rule_names = BTreeMap::new();
    for item in authored.items {
        match item {
            ProgramItem::Type(declaration) => type_declarations.push(declaration),
            ProgramItem::Relation(declaration) => relation_declarations.push(declaration),
            ProgramItem::Rule(rule) => {
                check_scoped_duplicate(
                    &mut root_rule_names,
                    &rule.name,
                    "rule or rule module",
                    &mut errors,
                );
                authored_rules.push(AuthoredRule {
                    module_path: Vec::new(),
                    rule,
                });
            }
            ProgramItem::Module(module) => {
                check_scoped_duplicate(
                    &mut root_rule_names,
                    &module.name,
                    "rule or rule module",
                    &mut errors,
                );
                flatten_rule_module(module, &[], &mut authored_rules, &mut errors);
            }
        }
    }

    let program_identity = authored.name.to_string();
    let types = validate_types(&program_identity, type_declarations, &mut errors);
    let relations = validate_relations(
        &program_identity,
        relation_declarations,
        &types,
        &mut errors,
    );
    errors.finish()?;

    let mut semantic_errors = Errors::default();
    let mut rules = validate_rules(
        &program_identity,
        authored_rules,
        &types,
        &relations,
        &mut semantic_errors,
    );
    let strata = validate_graph(&relations, &mut rules, &mut semantic_errors);
    semantic_errors.finish()?;

    Ok(ValidatedProgram {
        visibility: authored.visibility,
        name: authored.name,
        identity: program_identity,
        types,
        relations,
        rules,
        strata,
    })
}

#[derive(Clone, Copy)]
enum NameContext {
    Program,
    Type,
    Relation,
    Field,
    Variant,
    Rule,
    Module,
}

fn validate_name(name: &Ident, context: NameContext, errors: &mut Errors) {
    let authored = name.to_string();
    let display = match context {
        NameContext::Program => "program",
        NameContext::Type => "type",
        NameContext::Relation => "relation",
        NameContext::Field => "field",
        NameContext::Variant => "enum variant",
        NameContext::Rule => "rule",
        NameContext::Module => "rule module",
    };
    if authored.starts_with("__") || authored.starts_with("r#") {
        errors.at(
            name.span(),
            format!("{display} names may not use raw identifiers or the reserved `__` prefix"),
        );
    }
    let generated = [
        "Program",
        "Machine",
        "Snapshot",
        "Delta",
        "Row",
        "Pattern",
        "Relation",
        "DESCRIPTOR",
    ];
    if !matches!(context, NameContext::Field | NameContext::Variant)
        && generated.contains(&authored.as_str())
    {
        errors.at(
            name.span(),
            format!("{display} name `{authored}` is reserved by generated code"),
        );
    }
    if matches!(context, NameContext::Type)
        && ["String", "Vec", "count", "min", "max", "sum"].contains(&authored.as_str())
    {
        errors.at(
            name.span(),
            format!("type name `{authored}` is reserved by the closed state syntax"),
        );
    }
}

fn check_scoped_duplicate(
    names: &mut BTreeMap<String, Span>,
    name: &Ident,
    kind: &str,
    errors: &mut Errors,
) {
    let text = name.to_string();
    if let Some(first) = names.insert(text.clone(), name.span()) {
        let mut error = Error::new(name.span(), format!("duplicate {kind} name `{text}`"));
        error.combine(Error::new(first, "the first declaration is here"));
        errors.push(error);
    }
}

fn flatten_rule_module(
    module: RuleModule,
    parent: &[String],
    output: &mut Vec<AuthoredRule>,
    errors: &mut Errors,
) {
    validate_name(&module.name, NameContext::Module, errors);
    let mut path = parent.to_vec();
    path.push(module.name.to_string());
    let mut names = BTreeMap::new();
    if module.items.is_empty() {
        errors.at(module.name.span(), "a rule module may not be empty");
    }
    for item in module.items {
        match item {
            RuleModuleItem::Rule(rule) => {
                check_scoped_duplicate(&mut names, &rule.name, "rule or rule module", errors);
                output.push(AuthoredRule {
                    module_path: path.clone(),
                    rule,
                });
            }
            RuleModuleItem::Module(child) => {
                check_scoped_duplicate(&mut names, &child.name, "rule or rule module", errors);
                flatten_rule_module(child, &path, output, errors);
            }
        }
    }
}

fn validate_types(
    program_identity: &str,
    declarations: Vec<TypeDeclaration>,
    errors: &mut Errors,
) -> Vec<ValidatedType> {
    let mut names = BTreeMap::<String, Span>::new();
    for declaration in &declarations {
        validate_name(declaration.name(), NameContext::Type, errors);
        check_scoped_duplicate(&mut names, declaration.name(), "type", errors);
    }
    let known = names.keys().cloned().collect::<BTreeSet<_>>();
    let mut output = Vec::new();
    for declaration in declarations {
        let name = declaration.name().clone();
        let identity = format!("{program_identity}::type::{name}");
        let kind = match declaration {
            TypeDeclaration::Newtype { inner, .. } => {
                parse_type(&inner, &known, errors).map(ValidatedTypeKind::Newtype)
            }
            TypeDeclaration::Enum { variants, .. } => {
                let mut variant_names = BTreeMap::new();
                if variants.is_empty() {
                    errors.at(name.span(), "a unit enum must declare at least one variant");
                }
                if variants.len() > MAX_U16_ITEMS {
                    errors.at(
                        name.span(),
                        "a unit enum may declare at most 65535 variants",
                    );
                }
                for variant in &variants {
                    validate_name(variant, NameContext::Variant, errors);
                    check_scoped_duplicate(&mut variant_names, variant, "enum variant", errors);
                }
                Some(ValidatedTypeKind::Enum(variants))
            }
            TypeDeclaration::Record { fields, .. } => {
                let mut field_names = BTreeMap::new();
                if fields.is_empty() {
                    errors.at(name.span(), "a record must declare at least one field");
                }
                let mut validated = Vec::new();
                for field in fields {
                    validate_name(&field.name, NameContext::Field, errors);
                    check_scoped_duplicate(&mut field_names, &field.name, "record field", errors);
                    if let Some(ty) = parse_type(&field.ty, &known, errors) {
                        validated.push(ValidatedField {
                            name: field.name,
                            ty,
                        });
                    }
                }
                Some(ValidatedTypeKind::Record(validated))
            }
        };
        if let Some(kind) = kind {
            output.push(ValidatedType {
                name,
                identity,
                kind,
            });
        }
    }
    validate_type_cycles(&output, errors);
    validate_expanded_type_depths(&output, errors);
    output
}

fn parse_type(ty: &Type, known: &BTreeSet<String>, errors: &mut Errors) -> Option<ResolvedType> {
    parse_type_at_depth(ty, known, 0, errors)
}

fn parse_type_at_depth(
    ty: &Type,
    known: &BTreeSet<String>,
    depth: usize,
    errors: &mut Errors,
) -> Option<ResolvedType> {
    if depth >= MAX_STATIC_DEPTH {
        errors.push(Error::new_spanned(
            ty,
            "state type nesting exceeds the maximum depth of 128",
        ));
        return None;
    }
    match ty {
        Type::Path(path) if path.qself.is_none() && path.path.segments.len() == 1 => {
            let segment = &path.path.segments[0];
            let name = segment.ident.to_string();
            if name == "Vec" {
                if let syn::PathArguments::AngleBracketed(arguments) = &segment.arguments
                    && let Some(syn::GenericArgument::Type(value)) = arguments.args.first()
                    && arguments.args.len() == 1
                    && is_plain_type(value, "u8")
                {
                    return Some(ResolvedType::Bytes);
                }
                errors.push(Error::new_spanned(
                    ty,
                    "only `Vec<u8>` is a supported generic Rust type",
                ));
                return None;
            }
            if !matches!(segment.arguments, syn::PathArguments::None) {
                errors.push(Error::new_spanned(
                    ty,
                    "generic Rust types are closed; use `Vec<u8>` or a declared state type",
                ));
                return None;
            }
            match name.as_str() {
                "bool" => Some(ResolvedType::Bool),
                "i64" => Some(ResolvedType::I64),
                "u64" => Some(ResolvedType::U64),
                "String" => Some(ResolvedType::Text),
                "f32" | "f64" => {
                    errors.push(Error::new_spanned(
                        ty,
                        "floating-point state types are not supported",
                    ));
                    None
                }
                _ if known.contains(&name) => Some(ResolvedType::Named(name)),
                _ => {
                    errors.push(Error::new_spanned(
                        ty,
                        format!("unknown Rust state type `{name}`"),
                    ));
                    None
                }
            }
        }
        Type::Tuple(tuple) => {
            if tuple.elems.len() > 12 {
                errors.push(Error::new_spanned(
                    ty,
                    "tuple state types support at most 12 elements",
                ));
                return None;
            }
            let mut values = Vec::new();
            for element in &tuple.elems {
                if let Some(element) = parse_type_at_depth(element, known, depth + 1, errors) {
                    values.push(element);
                }
            }
            (values.len() == tuple.elems.len()).then_some(ResolvedType::Tuple(values))
        }
        _ => {
            errors.push(Error::new_spanned(
                ty,
                "unsupported Rust state type; expected bool, i64, u64, String, Vec<u8>, a tuple, or a declared state type",
            ));
            None
        }
    }
}

fn is_plain_type(ty: &Type, expected: &str) -> bool {
    matches!(
        ty,
        Type::Path(path)
            if path.qself.is_none()
                && path.path.segments.len() == 1
                && path.path.segments[0].ident == expected
                && matches!(path.path.segments[0].arguments, syn::PathArguments::None)
    )
}

fn validate_type_cycles(types: &[ValidatedType], errors: &mut Errors) {
    let indices = types
        .iter()
        .enumerate()
        .map(|(index, ty)| (ty.name.to_string(), index))
        .collect::<BTreeMap<_, _>>();
    let mut adjacency = vec![Vec::new(); types.len()];
    for (index, ty) in types.iter().enumerate() {
        let mut dependencies = BTreeSet::new();
        match &ty.kind {
            ValidatedTypeKind::Newtype(inner) => collect_named_types(inner, &mut dependencies),
            ValidatedTypeKind::Record(fields) => {
                for field in fields {
                    collect_named_types(&field.ty, &mut dependencies);
                }
            }
            ValidatedTypeKind::Enum(_) => {}
        }
        adjacency[index].extend(
            dependencies
                .into_iter()
                .filter_map(|dependency| indices.get(&dependency).copied()),
        );
    }
    let components = strongly_connected_components(&adjacency);
    for component in components {
        let recursive = component.len() > 1
            || component
                .first()
                .is_some_and(|index| adjacency[*index].contains(index));
        if recursive {
            for index in component {
                errors.at(
                    types[index].name.span(),
                    "recursive state types have no finite Rust representation",
                );
            }
        }
    }
}

fn collect_named_types(ty: &ResolvedType, output: &mut BTreeSet<String>) {
    match ty {
        ResolvedType::Named(name) => {
            output.insert(name.clone());
        }
        ResolvedType::Tuple(values) => {
            for value in values {
                collect_named_types(value, output);
            }
        }
        ResolvedType::Bool
        | ResolvedType::I64
        | ResolvedType::U64
        | ResolvedType::Text
        | ResolvedType::Bytes => {}
    }
}

struct TypeDepthState<'a> {
    active: BTreeSet<usize>,
    errors: &'a mut Errors,
}

fn validate_expanded_type_depths(types: &[ValidatedType], errors: &mut Errors) {
    let indices = types
        .iter()
        .enumerate()
        .map(|(index, ty)| (ty.name.to_string(), index))
        .collect::<BTreeMap<_, _>>();
    let mut state = TypeDepthState {
        active: BTreeSet::new(),
        errors,
    };
    for (index, ty) in types.iter().enumerate() {
        state.active.clear();
        validate_declared_type_depth(&mut state, types, &indices, index, 0, ty.name.span());
    }
}

fn validate_declared_type_depth(
    state: &mut TypeDepthState<'_>,
    types: &[ValidatedType],
    indices: &BTreeMap<String, usize>,
    index: usize,
    depth: usize,
    origin: Span,
) -> bool {
    if depth >= MAX_STATIC_DEPTH {
        state.errors.at(
            origin,
            "state type nesting exceeds the maximum depth of 128",
        );
        return false;
    }
    if !state.active.insert(index) {
        return true;
    }
    let valid = match &types[index].kind {
        ValidatedTypeKind::Newtype(inner) => {
            validate_resolved_type_depth(state, types, indices, inner, depth + 1, origin)
        }
        ValidatedTypeKind::Enum(_) => true,
        ValidatedTypeKind::Record(fields) => fields.iter().all(|field| {
            validate_resolved_type_depth(state, types, indices, &field.ty, depth + 1, origin)
        }),
    };
    state.active.remove(&index);
    valid
}

fn validate_resolved_type_depth(
    state: &mut TypeDepthState<'_>,
    types: &[ValidatedType],
    indices: &BTreeMap<String, usize>,
    ty: &ResolvedType,
    depth: usize,
    origin: Span,
) -> bool {
    if let ResolvedType::Named(name) = ty {
        return indices.get(name).is_none_or(|index| {
            validate_declared_type_depth(state, types, indices, *index, depth, origin)
        });
    }
    if depth >= MAX_STATIC_DEPTH {
        state.errors.at(
            origin,
            "state type nesting exceeds the maximum depth of 128",
        );
        return false;
    }
    match ty {
        ResolvedType::Tuple(values) => values.iter().all(|value| {
            validate_resolved_type_depth(state, types, indices, value, depth + 1, origin)
        }),
        ResolvedType::Bool
        | ResolvedType::I64
        | ResolvedType::U64
        | ResolvedType::Text
        | ResolvedType::Bytes => true,
        ResolvedType::Named(_) => unreachable!("named state types return before depth checking"),
    }
}

fn validate_relations(
    program_identity: &str,
    declarations: Vec<crate::ast::RelationDeclaration>,
    types: &[ValidatedType],
    errors: &mut Errors,
) -> Vec<ValidatedRelation> {
    let known_types = types
        .iter()
        .map(|ty| ty.name.to_string())
        .collect::<BTreeSet<_>>();
    let type_indices = types
        .iter()
        .enumerate()
        .map(|(index, ty)| (ty.name.to_string(), index))
        .collect::<BTreeMap<_, _>>();
    let mut top_names = types
        .iter()
        .map(|ty| (ty.name.to_string(), ty.name.span()))
        .collect::<BTreeMap<_, _>>();
    let mut identities = BTreeMap::<u64, (String, Span)>::new();
    let mut output = Vec::new();
    for declaration in declarations {
        validate_name(&declaration.name, NameContext::Relation, errors);
        check_scoped_duplicate(
            &mut top_names,
            &declaration.name,
            "top-level type or relation",
            errors,
        );
        if declaration.columns.is_empty() {
            errors.at(
                declaration.name.span(),
                "a relation must declare at least one named column",
            );
        }
        let identity = format!("{program_identity}::relation::{}", declaration.name);
        let id = stable_id(&identity);
        validate_stable_id(
            id,
            &identity,
            declaration.name.span(),
            &mut identities,
            errors,
        );
        let mut column_names = BTreeMap::new();
        let mut columns = Vec::new();
        for column in declaration.columns {
            validate_name(&column.name, NameContext::Field, errors);
            check_scoped_duplicate(&mut column_names, &column.name, "relation column", errors);
            if let Some(ty) = parse_type(&column.ty, &known_types, errors) {
                let mut state = TypeDepthState {
                    active: BTreeSet::new(),
                    errors,
                };
                validate_resolved_type_depth(
                    &mut state,
                    types,
                    &type_indices,
                    &ty,
                    0,
                    column.name.span(),
                );
                columns.push(ValidatedField {
                    name: column.name,
                    ty,
                });
            }
        }
        output.push(ValidatedRelation {
            id,
            identity,
            ownership: declaration.ownership,
            name: declaration.name,
            columns,
        });
    }
    output
}

fn validate_stable_id(
    id: u64,
    identity: &str,
    span: Span,
    identities: &mut BTreeMap<u64, (String, Span)>,
    errors: &mut Errors,
) {
    if let Some((prior, prior_span)) = identities.insert(id, (identity.to_owned(), span)) {
        let mut error = Error::new(
            span,
            format!("stable identity `{identity}` collides with `{prior}` at numeric ID {id}"),
        );
        error.combine(Error::new(prior_span, "the colliding identity is here"));
        errors.push(error);
    }
}

fn stable_id(identity: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in identity.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn validate_rules(
    program_identity: &str,
    authored_rules: Vec<AuthoredRule>,
    types: &[ValidatedType],
    relations: &[ValidatedRelation],
    errors: &mut Errors,
) -> Vec<ValidatedRule> {
    let relation_indices = relations
        .iter()
        .enumerate()
        .map(|(index, relation)| (relation.name.to_string(), index))
        .collect::<BTreeMap<_, _>>();
    let relation_ids = relations
        .iter()
        .enumerate()
        .map(|(index, relation)| (relation.id, index))
        .collect::<BTreeMap<_, _>>();
    let type_indices = types
        .iter()
        .enumerate()
        .map(|(index, ty)| (ty.name.to_string(), index))
        .collect::<BTreeMap<_, _>>();
    let mut stable_ids = BTreeMap::<u64, (String, Span)>::new();
    let mut pending = Vec::new();

    for authored in authored_rules {
        validate_name(&authored.rule.name, NameContext::Rule, errors);
        let mut path = authored.module_path.clone();
        path.push(authored.rule.name.to_string());
        let display_name = path.join("::");
        let identity = format!("{program_identity}::rule::{display_name}");
        let id = stable_id(&identity);
        validate_stable_id(
            id,
            &identity,
            authored.rule.name.span(),
            &mut stable_ids,
            errors,
        );
        let Some(&head_relation_index) =
            relation_indices.get(&authored.rule.head.relation.to_string())
        else {
            errors.at(
                authored.rule.head.relation.span(),
                format!("unknown head relation `{}`", authored.rule.head.relation),
            );
            continue;
        };
        if relations[head_relation_index].ownership != RelationOwnership::Derived {
            errors.at(
                authored.rule.head.relation.span(),
                format!(
                    "input relation `{}` is assertion-owned and cannot be defined by a rule",
                    authored.rule.head.relation
                ),
            );
        }

        let mut variable_types = BTreeMap::<String, (ResolvedType, Span)>::new();
        let mut positive_variables = BTreeSet::new();
        let mut body = vec![None; authored.rule.body.len()];

        for (index, literal) in authored.rule.body.iter().enumerate() {
            if let Literal::Positive(atom) = literal
                && let Some(resolved) = resolve_atom(
                    atom,
                    false,
                    relations,
                    &relation_indices,
                    types,
                    &type_indices,
                    &mut variable_types,
                    errors,
                )
            {
                collect_atom_variables(atom, &mut positive_variables);
                body[index] = Some(PendingLiteral::Positive(resolved));
            }
        }
        for (index, literal) in authored.rule.body.iter().enumerate() {
            if let Literal::Negative { atom, .. } = literal
                && let Some(resolved) = resolve_atom(
                    atom,
                    false,
                    relations,
                    &relation_indices,
                    types,
                    &type_indices,
                    &mut variable_types,
                    errors,
                )
            {
                body[index] = Some(PendingLiteral::Negative(resolved));
            }
        }
        let head = resolve_atom(
            &authored.rule.head,
            true,
            relations,
            &relation_indices,
            types,
            &type_indices,
            &mut variable_types,
            errors,
        );
        for (index, literal) in authored.rule.body.iter().enumerate() {
            if let Literal::Comparison {
                left,
                operator,
                right,
            } = literal
                && let Some((left, right)) =
                    resolve_comparison(left, right, &variable_types, types, &type_indices, errors)
            {
                body[index] = Some(PendingLiteral::Comparison {
                    operator: *operator,
                    left,
                    right,
                });
            }
        }

        validate_range_restriction(&authored.rule, &positive_variables, &variable_types, errors);
        if variable_types.len() > MAX_U16_ITEMS {
            errors.at(
                authored.rule.name.span(),
                "a rule may bind at most 65535 variables",
            );
            continue;
        }

        let Some(head) = head else {
            continue;
        };
        let Some(body) = body.into_iter().collect::<Option<Vec<_>>>() else {
            continue;
        };
        let aggregate = head
            .terms
            .iter()
            .any(|term| matches!(term, PendingTerm::Aggregate(_, _)));
        let dependencies = authored
            .rule
            .body
            .iter()
            .filter_map(|literal| match literal {
                Literal::Positive(atom) => Some((atom, false, atom.relation.span())),
                Literal::Negative { not_span, atom } => Some((atom, true, *not_span)),
                Literal::Comparison { .. } => None,
            })
            .filter_map(|(atom, negative, span)| {
                relation_indices
                    .get(&atom.relation.to_string())
                    .copied()
                    .map(|relation_index| DependencyEdge {
                        relation_index,
                        negative,
                        span,
                    })
            })
            .collect();
        pending.push(PendingRule {
            id,
            identity,
            name: display_name,
            head_relation_index,
            head,
            body,
            aggregate,
            dependencies,
            span: authored.rule.name.span(),
        });

        // Preserve the one-to-one relationship between a resolved ID and its relation index.
        debug_assert_eq!(
            relation_ids.get(&relations[head_relation_index].id),
            Some(&head_relation_index)
        );
    }

    validate_definition_ownership(relations, &pending, errors);

    pending
        .into_iter()
        .map(|rule| {
            let mut variable_names = BTreeSet::new();
            collect_pending_atom_variables(&rule.head, &mut variable_names);
            for literal in &rule.body {
                collect_pending_literal_variables(literal, &mut variable_names);
            }
            let variables = variable_names
                .into_iter()
                .enumerate()
                .map(|(index, name)| {
                    (
                        name,
                        u16::try_from(index).expect("variable count was bounded"),
                    )
                })
                .collect::<BTreeMap<_, _>>();
            ValidatedRule {
                id: rule.id,
                identity: rule.identity,
                name: rule.name,
                head: lower_atom(rule.head, &variables),
                body: rule
                    .body
                    .into_iter()
                    .map(|literal| lower_literal(literal, &variables))
                    .collect(),
                stratum: 0,
                aggregate: rule.aggregate,
                head_relation_index: rule.head_relation_index,
                dependencies: rule.dependencies,
                span: rule.span,
            }
        })
        .collect()
}

#[expect(
    clippy::too_many_arguments,
    reason = "atom resolution binds one atom to its relation, type, and variable contexts"
)]
fn resolve_atom(
    atom: &Atom,
    allow_aggregates: bool,
    relations: &[ValidatedRelation],
    relation_indices: &BTreeMap<String, usize>,
    types: &[ValidatedType],
    type_indices: &BTreeMap<String, usize>,
    variables: &mut BTreeMap<String, (ResolvedType, Span)>,
    errors: &mut Errors,
) -> Option<PendingAtom> {
    let Some(&relation_index) = relation_indices.get(&atom.relation.to_string()) else {
        errors.at(
            atom.relation.span(),
            format!("unknown relation `{}`", atom.relation),
        );
        return None;
    };
    let relation = &relations[relation_index];
    if atom.terms.len() != relation.columns.len() {
        errors.at(
            atom.relation.span(),
            format!(
                "relation `{}` has arity {}, but this atom supplies {} terms",
                atom.relation,
                relation.columns.len(),
                atom.terms.len()
            ),
        );
        return None;
    }
    let mut terms = Vec::new();
    for (term, column) in atom.terms.iter().zip(&relation.columns) {
        if let Some(term) = resolve_relation_term(
            term,
            &column.ty,
            allow_aggregates,
            types,
            type_indices,
            variables,
            errors,
        ) {
            terms.push(term);
        }
    }
    (terms.len() == atom.terms.len()).then_some(PendingAtom {
        relation_id: relation.id,
        terms,
    })
}

fn resolve_relation_term(
    term: &Term,
    expected: &ResolvedType,
    allow_aggregates: bool,
    types: &[ValidatedType],
    type_indices: &BTreeMap<String, usize>,
    variables: &mut BTreeMap<String, (ResolvedType, Span)>,
    errors: &mut Errors,
) -> Option<PendingTerm> {
    match &term.kind {
        TermKind::Variable(variable) => {
            unify_variable(variable, expected, variables, errors);
            Some(PendingTerm::Variable(variable.to_string()))
        }
        TermKind::Wildcard => Some(PendingTerm::Wildcard),
        TermKind::Call {
            function,
            arguments,
        } if aggregate_kind(function).is_some() => {
            let aggregate = aggregate_kind(function).expect("matched aggregate name");
            if !allow_aggregates {
                errors.at(
                    function.span(),
                    "aggregates are permitted only in a rule head",
                );
                return None;
            }
            let [argument] = arguments.as_slice() else {
                errors.at(
                    function.span(),
                    "a head aggregate accepts exactly one bound variable",
                );
                return None;
            };
            let TermKind::Variable(variable) = &argument.kind else {
                errors.at(
                    argument.span,
                    "an aggregate argument must be a positive-range-restricted variable",
                );
                return None;
            };
            let Some((input, _)) = variables.get(&variable.to_string()) else {
                errors.at(
                    variable.span(),
                    format!(
                        "aggregate variable `{variable}` has no type from a positive body atom"
                    ),
                );
                return None;
            };
            let valid = match aggregate {
                AggregateKind::Count => expected == &ResolvedType::U64,
                AggregateKind::Min | AggregateKind::Max => expected == input,
                AggregateKind::Sum => {
                    matches!(input, ResolvedType::I64 | ResolvedType::U64) && expected == input
                }
            };
            if !valid {
                let requirement = match aggregate {
                    AggregateKind::Count => "count produces u64",
                    AggregateKind::Min | AggregateKind::Max => {
                        "min/max produce the aggregate variable's exact type"
                    }
                    AggregateKind::Sum => "sum requires and produces i64 or u64",
                };
                errors.at(
                    function.span(),
                    format!("aggregate type mismatch: {requirement}"),
                );
                return None;
            }
            Some(PendingTerm::Aggregate(aggregate, variable.to_string()))
        }
        _ => {
            resolve_constant(term, expected, types, type_indices, errors).map(PendingTerm::Constant)
        }
    }
}

fn aggregate_kind(name: &Ident) -> Option<AggregateKind> {
    match name.to_string().as_str() {
        "count" => Some(AggregateKind::Count),
        "min" => Some(AggregateKind::Min),
        "max" => Some(AggregateKind::Max),
        "sum" => Some(AggregateKind::Sum),
        _ => None,
    }
}

fn unify_variable(
    variable: &Ident,
    expected: &ResolvedType,
    variables: &mut BTreeMap<String, (ResolvedType, Span)>,
    errors: &mut Errors,
) {
    let name = variable.to_string();
    if let Some((prior, prior_span)) = variables.get(&name) {
        if prior != expected {
            let mut error = Error::new(
                variable.span(),
                format!("variable `{name}` is used with incompatible column types"),
            );
            error.combine(Error::new(
                *prior_span,
                "the first variable type is fixed here",
            ));
            errors.push(error);
        }
    } else {
        variables.insert(name, (expected.clone(), variable.span()));
    }
}

fn collect_atom_variables(atom: &Atom, output: &mut BTreeSet<String>) {
    for term in &atom.terms {
        if let TermKind::Variable(variable) = &term.kind {
            output.insert(variable.to_string());
        }
    }
}

fn validate_range_restriction(
    rule: &Rule,
    positive: &BTreeSet<String>,
    variables: &BTreeMap<String, (ResolvedType, Span)>,
    errors: &mut Errors,
) {
    for term in &rule.head.terms {
        match &term.kind {
            TermKind::Variable(variable) if !positive.contains(&variable.to_string()) => errors.at(
                variable.span(),
                format!(
                    "head variable `{variable}` is not range-restricted by a positive body atom"
                ),
            ),
            TermKind::Wildcard => {
                errors.at(term.span, "wildcards are not permitted in a rule head")
            }
            TermKind::Call {
                function,
                arguments,
            } if aggregate_kind(function).is_some() => {
                if let [argument] = arguments.as_slice()
                    && let TermKind::Variable(variable) = &argument.kind
                    && !positive.contains(&variable.to_string())
                {
                    errors.at(
                        variable.span(),
                        format!(
                            "aggregate variable `{variable}` is not range-restricted by a positive body atom"
                        ),
                    );
                }
            }
            _ => {}
        }
    }
    for literal in &rule.body {
        match literal {
            Literal::Negative { atom, .. } => {
                for term in &atom.terms {
                    if let TermKind::Variable(variable) = &term.kind
                        && !positive.contains(&variable.to_string())
                    {
                        errors.at(
                            variable.span(),
                            format!(
                                "negated variable `{variable}` is not range-restricted by a positive atom"
                            ),
                        );
                    }
                }
            }
            Literal::Comparison { left, right, .. } => {
                for term in [left, right] {
                    match &term.kind {
                        TermKind::Variable(variable)
                            if !positive.contains(&variable.to_string()) =>
                        {
                            errors.at(
                                variable.span(),
                                format!(
                                    "comparison variable `{variable}` is not range-restricted by a positive atom"
                                ),
                            );
                        }
                        TermKind::Wildcard => errors.at(
                            term.span,
                            "wildcards are not permitted as comparison operands",
                        ),
                        _ => {}
                    }
                }
            }
            Literal::Positive(_) => {}
        }
    }
    for (name, (_, span)) in variables {
        if !positive.contains(name) {
            // The occurrence-specific messages above are more precise. This catches variables
            // nested in future term forms without allowing them to escape the safety boundary.
            let appears_in_guard = rule.body.iter().any(|literal| {
                match literal {
                Literal::Negative { atom, .. } => atom.terms.iter().any(|term| {
                    matches!(&term.kind, TermKind::Variable(value) if value == name.as_str())
                }),
                Literal::Comparison { left, right, .. } => [left, right].iter().any(|term| {
                    matches!(&term.kind, TermKind::Variable(value) if value == name.as_str())
                }),
                Literal::Positive(_) => false,
            }
            });
            if !appears_in_guard
                && !rule.head.terms.iter().any(|term| {
                    matches!(&term.kind, TermKind::Variable(value) if value == name.as_str())
                })
            {
                errors.at(
                    *span,
                    format!("variable `{name}` is not positively range-restricted"),
                );
            }
        }
    }
}

fn validate_definition_ownership(
    relations: &[ValidatedRelation],
    rules: &[PendingRule],
    errors: &mut Errors,
) {
    for (index, relation) in relations.iter().enumerate() {
        let definitions = rules
            .iter()
            .filter(|rule| rule.head_relation_index == index)
            .collect::<Vec<_>>();
        match relation.ownership {
            RelationOwnership::Input if !definitions.is_empty() => errors.at(
                relation.name.span(),
                "an input relation may not have derived rules",
            ),
            RelationOwnership::Derived if definitions.is_empty() => errors.at(
                relation.name.span(),
                "a derived relation must be owned by at least one rule",
            ),
            RelationOwnership::Input | RelationOwnership::Derived => {}
        }
        let aggregate_count = definitions.iter().filter(|rule| rule.aggregate).count();
        if aggregate_count != 0 && aggregate_count != definitions.len() {
            errors.at(
                relation.name.span(),
                "a derived relation may not mix aggregate and non-aggregate definitions",
            );
        }
        if aggregate_count > 1 {
            errors.at(
                relation.name.span(),
                "an aggregate relation must have exactly one defining rule",
            );
        }
    }
}

fn collect_pending_atom_variables(atom: &PendingAtom, output: &mut BTreeSet<String>) {
    for term in &atom.terms {
        match term {
            PendingTerm::Variable(name) | PendingTerm::Aggregate(_, name) => {
                output.insert(name.clone());
            }
            PendingTerm::Wildcard | PendingTerm::Constant(_) => {}
        }
    }
}

fn collect_pending_literal_variables(literal: &PendingLiteral, output: &mut BTreeSet<String>) {
    match literal {
        PendingLiteral::Positive(atom) | PendingLiteral::Negative(atom) => {
            collect_pending_atom_variables(atom, output);
        }
        PendingLiteral::Comparison { left, right, .. } => {
            for term in [left, right] {
                if let PendingTerm::Variable(name) | PendingTerm::Aggregate(_, name) = term {
                    output.insert(name.clone());
                }
            }
        }
    }
}

fn lower_atom(atom: PendingAtom, variables: &BTreeMap<String, u16>) -> ResolvedAtom {
    ResolvedAtom {
        relation_id: atom.relation_id,
        terms: atom
            .terms
            .into_iter()
            .map(|term| lower_term(term, variables))
            .collect(),
    }
}

fn lower_literal(literal: PendingLiteral, variables: &BTreeMap<String, u16>) -> ResolvedLiteral {
    match literal {
        PendingLiteral::Positive(atom) => ResolvedLiteral::Positive(lower_atom(atom, variables)),
        PendingLiteral::Negative(atom) => ResolvedLiteral::Negative(lower_atom(atom, variables)),
        PendingLiteral::Comparison {
            operator,
            left,
            right,
        } => ResolvedLiteral::Comparison {
            operator,
            left: lower_term(left, variables),
            right: lower_term(right, variables),
        },
    }
}

fn lower_term(term: PendingTerm, variables: &BTreeMap<String, u16>) -> ResolvedTerm {
    match term {
        PendingTerm::Variable(name) => ResolvedTerm::Variable(variables[&name]),
        PendingTerm::Wildcard => ResolvedTerm::Wildcard,
        PendingTerm::Constant(value) => ResolvedTerm::Constant(value),
        PendingTerm::Aggregate(kind, name) => ResolvedTerm::Aggregate(kind, variables[&name]),
    }
}

fn resolve_comparison(
    left: &Term,
    right: &Term,
    variables: &BTreeMap<String, (ResolvedType, Span)>,
    types: &[ValidatedType],
    type_indices: &BTreeMap<String, usize>,
    errors: &mut Errors,
) -> Option<(PendingTerm, PendingTerm)> {
    let left_within_depth = validate_comparison_term_depth(left, 0, errors);
    let right_within_depth = validate_comparison_term_depth(right, 0, errors);
    if !left_within_depth || !right_within_depth {
        return None;
    }
    if matches!(left.kind, TermKind::Wildcard) || matches!(right.kind, TermKind::Wildcard) {
        errors.at(
            if matches!(left.kind, TermKind::Wildcard) {
                left.span
            } else {
                right.span
            },
            "wildcards are not permitted as comparison operands",
        );
        return None;
    }
    let left_type = comparison_term_type(left, variables, type_indices, errors);
    let right_type = comparison_term_type(right, variables, type_indices, errors);
    let expected = match (left_type, right_type) {
        (Some(left), Some(right)) if left == right => left,
        (Some(left), None) => left,
        (None, Some(right)) => right,
        (None, None) => default_comparison_term_type(left, variables, type_indices)
            .or_else(|| default_comparison_term_type(right, variables, type_indices))
            .unwrap_or(ResolvedType::I64),
        (Some(_), Some(_)) => {
            errors.at(
                right.span,
                "comparison operands have incompatible state types",
            );
            return None;
        }
    };
    let left = resolve_comparison_term(left, &expected, variables, types, type_indices, errors);
    let right = resolve_comparison_term(right, &expected, variables, types, type_indices, errors);
    left.zip(right)
}

fn validate_comparison_term_depth(term: &Term, depth: usize, errors: &mut Errors) -> bool {
    if depth >= MAX_STATIC_DEPTH {
        errors.at(
            term.span,
            "constant nesting exceeds the maximum depth of 128",
        );
        return false;
    }
    match &term.kind {
        TermKind::Tuple(values)
        | TermKind::Call {
            arguments: values, ..
        } => values
            .iter()
            .all(|value| validate_comparison_term_depth(value, depth + 1, errors)),
        TermKind::Record { fields, .. } => fields
            .iter()
            .all(|(_, value)| validate_comparison_term_depth(value, depth + 1, errors)),
        TermKind::Variable(_)
        | TermKind::Wildcard
        | TermKind::Integer { .. }
        | TermKind::Float(_)
        | TermKind::Boolean(_)
        | TermKind::Text(_)
        | TermKind::Bytes(_)
        | TermKind::Path { .. } => true,
    }
}

fn comparison_term_type(
    term: &Term,
    variables: &BTreeMap<String, (ResolvedType, Span)>,
    type_indices: &BTreeMap<String, usize>,
    errors: &mut Errors,
) -> Option<ResolvedType> {
    match &term.kind {
        TermKind::Variable(variable) => variables
            .get(&variable.to_string())
            .map(|(ty, _)| ty.clone())
            .or_else(|| {
                errors.at(
                    variable.span(),
                    format!("comparison variable `{variable}` has no inferred state type"),
                );
                None
            }),
        TermKind::Integer { negative, literal } => {
            let suffix = literal.suffix();
            if *negative || suffix == "i64" {
                Some(ResolvedType::I64)
            } else if suffix == "u64" {
                Some(ResolvedType::U64)
            } else if suffix.is_empty() {
                None
            } else {
                errors.at(
                    literal.span(),
                    "integer constants may use only i64 or u64 suffixes",
                );
                None
            }
        }
        TermKind::Float(literal) => {
            errors.at(literal.span(), "floating-point constants are not supported");
            None
        }
        TermKind::Boolean(_) => Some(ResolvedType::Bool),
        TermKind::Text(_) => Some(ResolvedType::Text),
        TermKind::Bytes(_) => Some(ResolvedType::Bytes),
        TermKind::Tuple(values) => values
            .iter()
            .map(|value| comparison_term_type(value, variables, type_indices, errors))
            .collect::<Option<Vec<_>>>()
            .map(ResolvedType::Tuple),
        TermKind::Path { ty, .. }
        | TermKind::Call { function: ty, .. }
        | TermKind::Record { ty, .. } => {
            let name = ty.to_string();
            if type_indices.contains_key(&name) {
                Some(ResolvedType::Named(name))
            } else if aggregate_kind(ty).is_some() {
                errors.at(ty.span(), "aggregates are permitted only in a rule head");
                None
            } else {
                errors.at(ty.span(), format!("unknown constant type `{ty}`"));
                None
            }
        }
        TermKind::Wildcard => None,
    }
}

fn default_comparison_term_type(
    term: &Term,
    variables: &BTreeMap<String, (ResolvedType, Span)>,
    type_indices: &BTreeMap<String, usize>,
) -> Option<ResolvedType> {
    match &term.kind {
        TermKind::Variable(variable) => variables
            .get(&variable.to_string())
            .map(|(ty, _)| ty.clone()),
        TermKind::Integer { negative, literal } => {
            if *negative || matches!(literal.suffix(), "" | "i64") {
                Some(ResolvedType::I64)
            } else if literal.suffix() == "u64" {
                Some(ResolvedType::U64)
            } else {
                None
            }
        }
        TermKind::Boolean(_) => Some(ResolvedType::Bool),
        TermKind::Text(_) => Some(ResolvedType::Text),
        TermKind::Bytes(_) => Some(ResolvedType::Bytes),
        TermKind::Tuple(values) => values
            .iter()
            .map(|value| default_comparison_term_type(value, variables, type_indices))
            .collect::<Option<Vec<_>>>()
            .map(ResolvedType::Tuple),
        TermKind::Path { ty, .. }
        | TermKind::Call { function: ty, .. }
        | TermKind::Record { ty, .. }
            if type_indices.contains_key(&ty.to_string()) =>
        {
            Some(ResolvedType::Named(ty.to_string()))
        }
        TermKind::Float(_)
        | TermKind::Wildcard
        | TermKind::Path { .. }
        | TermKind::Call { .. }
        | TermKind::Record { .. } => None,
    }
}

fn resolve_comparison_term(
    term: &Term,
    expected: &ResolvedType,
    variables: &BTreeMap<String, (ResolvedType, Span)>,
    types: &[ValidatedType],
    type_indices: &BTreeMap<String, usize>,
    errors: &mut Errors,
) -> Option<PendingTerm> {
    if let TermKind::Variable(variable) = &term.kind {
        let variable_name = variable.to_string();
        let (observed, _) = variables.get(&variable_name)?;
        if observed != expected {
            errors.at(
                variable.span(),
                format!("comparison variable `{variable}` has an incompatible state type"),
            );
            return None;
        }
        Some(PendingTerm::Variable(variable.to_string()))
    } else {
        resolve_constant(term, expected, types, type_indices, errors).map(PendingTerm::Constant)
    }
}

fn resolve_constant(
    term: &Term,
    expected: &ResolvedType,
    types: &[ValidatedType],
    type_indices: &BTreeMap<String, usize>,
    errors: &mut Errors,
) -> Option<ConstantValue> {
    resolve_constant_at_depth(term, expected, types, type_indices, 0, errors)
}

fn resolve_constant_at_depth(
    term: &Term,
    expected: &ResolvedType,
    types: &[ValidatedType],
    type_indices: &BTreeMap<String, usize>,
    depth: usize,
    errors: &mut Errors,
) -> Option<ConstantValue> {
    if depth >= MAX_STATIC_DEPTH {
        errors.at(
            term.span,
            "constant nesting exceeds the maximum depth of 128",
        );
        return None;
    }
    match expected {
        ResolvedType::Bool => match &term.kind {
            TermKind::Boolean(value) => Some(ConstantValue::Bool(*value)),
            _ => constant_type_error(term, "bool", errors),
        },
        ResolvedType::I64 => resolve_i64(term, errors).map(ConstantValue::I64),
        ResolvedType::U64 => resolve_u64(term, errors).map(ConstantValue::U64),
        ResolvedType::Text => match &term.kind {
            TermKind::Text(value) => Some(ConstantValue::Text(value.value())),
            _ => constant_type_error(term, "String", errors),
        },
        ResolvedType::Bytes => match &term.kind {
            TermKind::Bytes(value) => Some(ConstantValue::Bytes(value.value())),
            _ => constant_type_error(term, "Vec<u8>", errors),
        },
        ResolvedType::Tuple(expected) => match &term.kind {
            TermKind::Tuple(values) if values.len() == expected.len() => values
                .iter()
                .zip(expected)
                .map(|(value, ty)| {
                    resolve_constant_at_depth(value, ty, types, type_indices, depth + 1, errors)
                })
                .collect::<Option<Vec<_>>>()
                .map(ConstantValue::Tuple),
            TermKind::Tuple(values) => {
                errors.at(
                    term.span,
                    format!(
                        "tuple constant has arity {}, but the column type has arity {}",
                        values.len(),
                        expected.len()
                    ),
                );
                None
            }
            _ => constant_type_error(term, "tuple", errors),
        },
        ResolvedType::Named(name) => {
            let Some(index) = type_indices.get(name).copied() else {
                errors.at(term.span, format!("unknown state type `{name}`"));
                return None;
            };
            let declaration = &types[index];
            match &declaration.kind {
                ValidatedTypeKind::Newtype(inner) => match &term.kind {
                    TermKind::Call {
                        function,
                        arguments,
                    } if function == name && arguments.len() == 1 => resolve_constant_at_depth(
                        &arguments[0],
                        inner,
                        types,
                        type_indices,
                        depth + 1,
                        errors,
                    )
                    .map(|value| ConstantValue::Newtype {
                        type_name: declaration.identity.clone(),
                        value: Box::new(value),
                    }),
                    TermKind::Call {
                        function,
                        arguments,
                    } if function == name => {
                        errors.at(
                            function.span(),
                            format!(
                                "newtype constant `{name}` expects one argument, found {}",
                                arguments.len()
                            ),
                        );
                        None
                    }
                    _ => constant_type_error(term, &format!("{name}(value)"), errors),
                },
                ValidatedTypeKind::Enum(variants) => match &term.kind {
                    TermKind::Path { ty, member } if ty == name => {
                        let Some(index) = variants.iter().position(|variant| variant == member)
                        else {
                            errors.at(
                                member.span(),
                                format!("unknown `{name}` variant `{member}`"),
                            );
                            return None;
                        };
                        Some(ConstantValue::Enum {
                            type_name: declaration.identity.clone(),
                            variant: u16::try_from(index).expect("enum variant count was bounded"),
                        })
                    }
                    _ => constant_type_error(term, &format!("{name}::Variant"), errors),
                },
                ValidatedTypeKind::Record(fields) => match &term.kind {
                    TermKind::Record {
                        ty,
                        fields: authored,
                    } if ty == name => {
                        let mut by_name = BTreeMap::<String, (&Term, Span)>::new();
                        for (field, value) in authored {
                            let field_name = field.to_string();
                            if let Some((_, prior_span)) =
                                by_name.insert(field_name.clone(), (value, field.span()))
                            {
                                let mut error = Error::new(
                                    field.span(),
                                    format!("duplicate `{name}` constant field `{field_name}`"),
                                );
                                error.combine(Error::new(prior_span, "the first field is here"));
                                errors.push(error);
                            }
                        }
                        let mut values = Vec::new();
                        for field in fields {
                            let field_name = field.name.to_string();
                            let Some((authored, _)) = by_name.remove(&field_name) else {
                                errors.at(
                                    term.span,
                                    format!("`{name}` constant is missing field `{field_name}`"),
                                );
                                continue;
                            };
                            if let Some(value) = resolve_constant_at_depth(
                                authored,
                                &field.ty,
                                types,
                                type_indices,
                                depth + 1,
                                errors,
                            ) {
                                values.push(value);
                            }
                        }
                        for (unknown, (_, span)) in by_name {
                            errors.at(span, format!("unknown `{name}` constant field `{unknown}`"));
                        }
                        (values.len() == fields.len()).then_some(ConstantValue::Record {
                            type_name: declaration.identity.clone(),
                            fields: values,
                        })
                    }
                    _ => constant_type_error(term, &format!("{name} {{ ... }}"), errors),
                },
            }
        }
    }
}

fn constant_type_error(term: &Term, expected: &str, errors: &mut Errors) -> Option<ConstantValue> {
    match &term.kind {
        TermKind::Float(literal) => {
            errors.at(literal.span(), "floating-point constants are not supported")
        }
        TermKind::Variable(variable) => errors.at(
            variable.span(),
            format!("variable `{variable}` cannot appear inside a constant value"),
        ),
        TermKind::Wildcard => errors.at(
            term.span,
            "a wildcard cannot appear inside a constant value",
        ),
        TermKind::Call { function, .. } if aggregate_kind(function).is_some() => errors.at(
            function.span(),
            "aggregates are permitted only in a rule head",
        ),
        _ => errors.at(
            term.span,
            format!("constant does not have expected type `{expected}`"),
        ),
    }
    None
}

fn resolve_i64(term: &Term, errors: &mut Errors) -> Option<i64> {
    let TermKind::Integer { negative, literal } = &term.kind else {
        constant_type_error(term, "i64", errors);
        return None;
    };
    if !matches!(literal.suffix(), "" | "i64") {
        errors.at(
            literal.span(),
            "an i64 constant may be unsuffixed or use the i64 suffix",
        );
        return None;
    }
    let magnitude = literal.base10_parse::<u128>().map_err(|_| ()).ok();
    let Some(magnitude) = magnitude else {
        errors.at(
            literal.span(),
            "integer constant is outside the supported i64 range",
        );
        return None;
    };
    if *negative {
        let minimum_magnitude = (i64::MAX as u128) + 1;
        if magnitude == minimum_magnitude {
            Some(i64::MIN)
        } else {
            i64::try_from(magnitude)
                .ok()
                .map(|value| -value)
                .or_else(|| {
                    errors.at(
                        literal.span(),
                        "integer constant is outside the supported i64 range",
                    );
                    None
                })
        }
    } else {
        i64::try_from(magnitude).ok().or_else(|| {
            errors.at(
                literal.span(),
                "integer constant is outside the supported i64 range",
            );
            None
        })
    }
}

fn resolve_u64(term: &Term, errors: &mut Errors) -> Option<u64> {
    let TermKind::Integer { negative, literal } = &term.kind else {
        constant_type_error(term, "u64", errors);
        return None;
    };
    if *negative {
        errors.at(literal.span(), "a u64 constant may not be negative");
        return None;
    }
    if !matches!(literal.suffix(), "" | "u64") {
        errors.at(
            literal.span(),
            "a u64 constant may be unsuffixed or use the u64 suffix",
        );
        return None;
    }
    literal.base10_parse::<u64>().ok().or_else(|| {
        errors.at(
            literal.span(),
            "integer constant is outside the supported u64 range",
        );
        None
    })
}

fn validate_graph(
    relations: &[ValidatedRelation],
    rules: &mut [ValidatedRule],
    errors: &mut Errors,
) -> Vec<Vec<u64>> {
    let mut positive = vec![Vec::new(); relations.len()];
    let mut complete = vec![Vec::new(); relations.len()];
    for rule in rules.iter() {
        for dependency in &rule.dependencies {
            complete[rule.head_relation_index].push(dependency.relation_index);
            if !dependency.negative {
                positive[rule.head_relation_index].push(dependency.relation_index);
            }
        }
    }
    for adjacency in [&mut positive, &mut complete] {
        for edges in adjacency {
            edges.sort_unstable();
            edges.dedup();
        }
    }

    let complete_components = strongly_connected_components(&complete);
    let complete_membership = component_membership(relations.len(), &complete_components);
    for rule in rules.iter() {
        for dependency in &rule.dependencies {
            if dependency.negative
                && complete_membership[rule.head_relation_index]
                    == complete_membership[dependency.relation_index]
            {
                errors.at(
                    dependency.span,
                    format!(
                        "negative dependency cycle between `{}` and `{}` is not stratifiable",
                        relations[rule.head_relation_index].name,
                        relations[dependency.relation_index].name
                    ),
                );
            }
        }
    }

    let positive_components = strongly_connected_components(&positive);
    let positive_membership = component_membership(relations.len(), &positive_components);
    for rule in rules.iter().filter(|rule| rule.aggregate) {
        if rule.dependencies.iter().any(|dependency| {
            !dependency.negative
                && positive_membership[rule.head_relation_index]
                    == positive_membership[dependency.relation_index]
        }) {
            errors.at(
                rule.span,
                format!(
                    "aggregate definition `{}` participates in positive recursion",
                    rule.name
                ),
            );
        }
    }

    let mut relation_strata = vec![0_u32; relations.len()];
    let mut converged = false;
    for _ in 0..=relations.len() {
        let mut changed = false;
        for rule in rules.iter() {
            for dependency in &rule.dependencies {
                let barrier = dependency.negative || rule.aggregate;
                let required = relation_strata[dependency.relation_index] + u32::from(barrier);
                if relation_strata[rule.head_relation_index] < required {
                    relation_strata[rule.head_relation_index] = required;
                    changed = true;
                }
            }
        }
        if !changed {
            converged = true;
            break;
        }
    }
    if !converged {
        errors.at(
            rules.first().map_or(Span::call_site(), |rule| rule.span),
            "rule dependency graph cannot be assigned finite strata",
        );
        return Vec::new();
    }

    let max_stratum = rules
        .iter()
        .map(|rule| relation_strata[rule.head_relation_index])
        .max();
    let Some(max_stratum) = max_stratum else {
        return Vec::new();
    };
    let Ok(max_stratum) = u16::try_from(max_stratum) else {
        errors.at(
            rules.first().map_or(Span::call_site(), |rule| rule.span),
            "rule dependency graph requires more than 65536 evaluation strata",
        );
        return Vec::new();
    };
    let mut strata = vec![Vec::new(); usize::from(max_stratum) + 1];
    for rule in rules {
        rule.stratum = u16::try_from(relation_strata[rule.head_relation_index])
            .expect("maximum relation stratum was bounded");
        strata[usize::from(rule.stratum)].push(rule.id);
    }
    for stratum in &mut strata {
        stratum.sort_unstable();
    }
    strata
}

fn component_membership(node_count: usize, components: &[Vec<usize>]) -> Vec<usize> {
    let mut membership = vec![usize::MAX; node_count];
    for (component, members) in components.iter().enumerate() {
        for member in members {
            membership[*member] = component;
        }
    }
    membership
}

fn strongly_connected_components(adjacency: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let mut visited = vec![false; adjacency.len()];
    let mut order = Vec::with_capacity(adjacency.len());
    for start in 0..adjacency.len() {
        if visited[start] {
            continue;
        }
        visited[start] = true;
        let mut stack = vec![(start, 0_usize)];
        while !stack.is_empty() {
            let last = stack.len() - 1;
            let node = stack[last].0;
            let next = stack[last].1;
            if next < adjacency[node].len() {
                let target = adjacency[node][next];
                stack[last].1 += 1;
                if !visited[target] {
                    visited[target] = true;
                    stack.push((target, 0));
                }
            } else {
                let (node, _) = stack.pop().expect("component traversal stack is nonempty");
                order.push(node);
            }
        }
    }

    let mut reverse = vec![Vec::new(); adjacency.len()];
    for (source, targets) in adjacency.iter().enumerate() {
        for target in targets {
            reverse[*target].push(source);
        }
    }
    for targets in &mut reverse {
        targets.sort_unstable();
        targets.dedup();
    }
    let mut assigned = vec![false; adjacency.len()];
    let mut components = Vec::new();
    while let Some(start) = order.pop() {
        if assigned[start] {
            continue;
        }
        assigned[start] = true;
        let mut members = Vec::new();
        let mut stack = vec![start];
        while let Some(node) = stack.pop() {
            members.push(node);
            for target in reverse[node].iter().rev() {
                if !assigned[*target] {
                    assigned[*target] = true;
                    stack.push(*target);
                }
            }
        }
        members.sort_unstable();
        components.push(members);
    }
    components.sort_by_key(|members| members.first().copied().unwrap_or(usize::MAX));
    components
}

#[cfg(test)]
mod tests {
    use quote::{format_ident, quote};
    use syn::parse2;

    use super::*;

    fn valid(tokens: proc_macro2::TokenStream) -> ValidatedProgram {
        validate(parse2(tokens).expect("parse test program")).expect("validate test program")
    }

    fn invalid(tokens: proc_macro2::TokenStream) -> String {
        validate(parse2(tokens).expect("parse test program"))
            .expect_err("program must be rejected")
            .into_compile_error()
            .to_string()
    }

    #[test]
    fn positive_recursion_forms_one_stratum() {
        let program = valid(quote! {
            pub mod graph {
                newtype Node(u64);
                input relation edge(from: Node, to: Node);
                derived relation reachable(from: Node, to: Node);
                mod closure {
                    rule base { reachable(x, y) :- edge(x, y); }
                    rule transitive { reachable(x, z) :- reachable(x, y), edge(y, z); }
                }
            }
        });

        assert_eq!(program.strata.len(), 1);
        assert_eq!(program.strata[0].len(), 2);
        assert!(program.rules.iter().all(|rule| rule.stratum == 0));
    }

    #[test]
    fn negative_cycle_is_rejected() {
        let message = invalid(quote! {
            pub mod bad {
                newtype Key(u64);
                input relation seed(value: Key);
                derived relation left(value: Key);
                derived relation right(value: Key);
                mod rules {
                    rule make_left { left(x) :- seed(x), not right(x); }
                    rule make_right { right(x) :- seed(x), not left(x); }
                }
            }
        });

        assert!(message.contains("negative dependency cycle"), "{message}");
    }

    #[test]
    fn unbound_head_and_negated_variables_are_rejected() {
        let message = invalid(quote! {
            pub mod bad {
                input relation source(value: u64);
                input relation blocked(value: u64);
                derived relation output(value: u64);
                rule unsafe_rule { output(y) :- source(x), not blocked(z); }
            }
        });

        assert!(message.contains("head variable `y`"), "{message}");
        assert!(message.contains("negated variable `z`"), "{message}");
    }

    #[test]
    fn aggregate_rules_are_typed_and_stratified() {
        let program = valid(quote! {
            pub mod totals {
                newtype Group(u64);
                input relation item(group: Group, amount: i64);
                derived relation total(group: Group, amount: i64);
                mod rules {
                    rule total_by_group { total(group, sum(amount)) :- item(group, amount); }
                }
            }
        });

        assert_eq!(program.rules[0].stratum, 1);
        assert!(program.rules[0].aggregate);
    }

    #[test]
    fn aggregate_recursion_and_mixed_definitions_are_rejected() {
        let message = invalid(quote! {
            pub mod bad {
                input relation seed(value: u64);
                derived relation total(value: u64);
                mod rules {
                    rule aggregate { total(count(x)) :- total(x), seed(x); }
                    rule ordinary { total(x) :- seed(x); }
                }
            }
        });

        assert!(
            message.contains("mix aggregate and non-aggregate"),
            "{message}"
        );
        assert!(message.contains("positive recursion"), "{message}");
    }

    #[test]
    fn floats_and_unknown_types_are_rejected() {
        let unknown = invalid(quote! {
            pub mod bad {
                input relation source(value: usize);
            }
        });
        assert!(
            unknown.contains("unknown Rust state type `usize`"),
            "{unknown}"
        );

        let float = invalid(quote! {
            pub mod bad {
                input relation source(value: i64);
                derived relation output(value: i64);
                rule nope { output(x) :- source(x), x == 1.5; }
            }
        });
        assert!(float.contains("floating-point constants"), "{float}");
    }

    #[test]
    fn stable_ids_do_not_depend_on_declaration_order() {
        let first = valid(quote! {
            pub mod stable {
                input relation a(value: u64);
                input relation b(value: u64);
            }
        });
        let second = valid(quote! {
            pub mod stable {
                input relation b(value: u64);
                input relation a(value: u64);
            }
        });
        let first = first
            .relations
            .iter()
            .map(|relation| (relation.name.to_string(), relation.id))
            .collect::<BTreeMap<_, _>>();
        let second = second
            .relations
            .iter()
            .map(|relation| (relation.name.to_string(), relation.id))
            .collect::<BTreeMap<_, _>>();
        assert_eq!(first, second);
    }

    #[test]
    fn stable_ids_retain_the_full_fnv_width() {
        let identities = (0..128)
            .map(|index| stable_id(&format!("wide::relation::relation_{index}")))
            .collect::<BTreeSet<_>>();

        assert_eq!(identities.len(), 128);
        assert!(
            identities
                .iter()
                .any(|identity| *identity > u64::from(u16::MAX))
        );
    }

    #[test]
    fn closed_type_syntax_rejects_ambiguous_and_oversized_forms() {
        let reserved = invalid(quote! {
            pub mod bad {
                newtype count(u64);
            }
        });
        assert!(
            reserved.contains("reserved by the closed state syntax"),
            "{reserved}"
        );

        let generic = invalid(quote! {
            pub mod bad {
                input relation source(value: Vec<'static, u8>);
            }
        });
        assert!(generic.contains("only `Vec<u8>`"), "{generic}");

        let oversized = invalid(quote! {
            pub mod bad {
                input relation source(value: (
                    u64, u64, u64, u64, u64, u64, u64,
                    u64, u64, u64, u64, u64, u64
                ));
            }
        });
        assert!(oversized.contains("at most 12 elements"), "{oversized}");
    }

    #[test]
    fn tuple_comparisons_inherit_the_bound_variable_type() {
        let program = valid(quote! {
            pub mod tuples {
                input relation source(value: (u64, u64));
                derived relation output(value: (u64, u64));
                rule keep { output(value) :- source(value), value == (1, 2); }
            }
        });

        assert_eq!(program.rules.len(), 1);
    }

    #[test]
    fn parenthesized_scalar_constants_are_grouped() {
        let program = valid(quote! {
            pub mod grouping {
                input relation source(value: u64);
                derived relation output(value: u64);
                rule keep { output(value) :- source(value), value == (1); }
            }
        });

        assert_eq!(program.rules.len(), 1);
    }

    fn custom_type_program(
        node_count: usize,
        module: &str,
        additional_items: proc_macro2::TokenStream,
    ) -> proc_macro2::TokenStream {
        assert!(node_count >= 2);
        let module = format_ident!("{module}");
        let wrappers = node_count - 1;
        let names = (0..wrappers)
            .map(|index| format_ident!("Layer{index:03}"))
            .collect::<Vec<_>>();
        let declarations = names.iter().enumerate().map(|(index, name)| {
            if let Some(inner) = names.get(index + 1) {
                quote!(newtype #name(#inner);)
            } else {
                quote!(newtype #name(u64);)
            }
        });
        quote! {
            pub mod #module {
                #(#declarations)*
                #additional_items
            }
        }
    }

    fn custom_type_chain(node_count: usize, module: &str) -> proc_macro2::TokenStream {
        custom_type_program(node_count, module, proc_macro2::TokenStream::new())
    }

    fn nested_syntax_tuple_type(node_count: usize) -> Type {
        assert!(node_count >= 1);
        let mut ty = syn::parse_quote!(u64);
        for _ in 1..node_count {
            let mut tuple: syn::TypeTuple = syn::parse_quote!((u64,));
            tuple.elems.clear();
            tuple.elems.push(ty);
            ty = Type::Tuple(tuple);
        }
        ty
    }

    fn nested_resolved_tuple_type(node_count: usize) -> ResolvedType {
        let mut ty = ResolvedType::U64;
        for _ in 1..node_count {
            ty = ResolvedType::Tuple(vec![ty]);
        }
        ty
    }

    fn nested_tuple_term(node_count: usize) -> Term {
        let span = Span::call_site();
        let mut term = Term {
            kind: TermKind::Integer {
                negative: false,
                literal: syn::parse_str("0u64").expect("parse integer literal"),
            },
            span,
        };
        for _ in 1..node_count {
            term = Term {
                kind: TermKind::Tuple(vec![term]),
                span,
            };
        }
        term
    }

    fn custom_newtype_constant(
        node_count: usize,
    ) -> (
        Vec<ValidatedType>,
        BTreeMap<String, usize>,
        ResolvedType,
        Term,
    ) {
        assert!(node_count >= 2);
        let span = Span::call_site();
        let names = (0..node_count - 1)
            .map(|index| Ident::new(&format!("Layer{index:03}"), span))
            .collect::<Vec<_>>();
        let types = names
            .iter()
            .enumerate()
            .map(|(index, name)| ValidatedType {
                name: name.clone(),
                identity: format!("custom_constant::type::{name}"),
                kind: ValidatedTypeKind::Newtype(
                    names.get(index + 1).map_or(ResolvedType::U64, |inner| {
                        ResolvedType::Named(inner.to_string())
                    }),
                ),
            })
            .collect::<Vec<_>>();
        let indices = types
            .iter()
            .enumerate()
            .map(|(index, ty)| (ty.name.to_string(), index))
            .collect::<BTreeMap<_, _>>();
        let mut term = nested_tuple_term(1);
        for name in names.iter().rev() {
            term = Term {
                kind: TermKind::Call {
                    function: name.clone(),
                    arguments: vec![term],
                },
                span,
            };
        }
        let expected = ResolvedType::Named(names[0].to_string());
        (types, indices, expected, term)
    }

    fn depth_boundary_program(node_count: usize) -> AuthoredProgram {
        let span = Span::call_site();
        let ty = nested_syntax_tuple_type(node_count);
        let value = nested_tuple_term(node_count);
        AuthoredProgram {
            visibility: syn::parse_quote!(pub),
            name: Ident::new("depth_boundary", span),
            items: vec![
                ProgramItem::Relation(crate::ast::RelationDeclaration {
                    ownership: RelationOwnership::Input,
                    name: Ident::new("source", span),
                    columns: vec![crate::ast::TypedName {
                        name: Ident::new("value", span),
                        ty: ty.clone(),
                    }],
                }),
                ProgramItem::Relation(crate::ast::RelationDeclaration {
                    ownership: RelationOwnership::Derived,
                    name: Ident::new("output", span),
                    columns: vec![crate::ast::TypedName {
                        name: Ident::new("value", span),
                        ty,
                    }],
                }),
                ProgramItem::Rule(Rule {
                    name: Ident::new("constants", span),
                    head: Atom {
                        relation: Ident::new("output", span),
                        terms: vec![value.clone()],
                    },
                    body: vec![
                        Literal::Positive(Atom {
                            relation: Ident::new("source", span),
                            terms: vec![value.clone()],
                        }),
                        Literal::Negative {
                            not_span: span,
                            atom: Atom {
                                relation: Ident::new("source", span),
                                terms: vec![value.clone()],
                            },
                        },
                        Literal::Comparison {
                            left: value.clone(),
                            operator: ComparisonOperator::Equal,
                            right: value,
                        },
                    ],
                }),
            ],
        }
    }

    fn comparison_depth_program(node_count: usize) -> AuthoredProgram {
        let span = Span::call_site();
        let variable = Term {
            kind: TermKind::Variable(Ident::new("value", span)),
            span,
        };
        let constant = nested_tuple_term(node_count);
        AuthoredProgram {
            visibility: syn::parse_quote!(pub),
            name: Ident::new("comparison_depth", span),
            items: vec![
                ProgramItem::Relation(crate::ast::RelationDeclaration {
                    ownership: RelationOwnership::Input,
                    name: Ident::new("source", span),
                    columns: vec![crate::ast::TypedName {
                        name: Ident::new("value", span),
                        ty: syn::parse_quote!(u64),
                    }],
                }),
                ProgramItem::Relation(crate::ast::RelationDeclaration {
                    ownership: RelationOwnership::Derived,
                    name: Ident::new("output", span),
                    columns: vec![crate::ast::TypedName {
                        name: Ident::new("value", span),
                        ty: syn::parse_quote!(u64),
                    }],
                }),
                ProgramItem::Rule(Rule {
                    name: Ident::new("constants", span),
                    head: Atom {
                        relation: Ident::new("output", span),
                        terms: vec![variable.clone()],
                    },
                    body: vec![
                        Literal::Positive(Atom {
                            relation: Ident::new("source", span),
                            terms: vec![variable],
                        }),
                        Literal::Comparison {
                            left: constant.clone(),
                            operator: ComparisonOperator::Equal,
                            right: constant,
                        },
                    ],
                }),
            ],
        }
    }

    #[test]
    fn maximum_static_depth_is_accepted_for_types_and_rule_constants() {
        let program = validate(depth_boundary_program(128)).expect("128 nodes must be valid");

        assert_eq!(program.rules.len(), 1);
    }

    #[test]
    fn first_excessive_closed_type_depth_is_rejected() {
        let message = validate(depth_boundary_program(129))
            .expect_err("129 type nodes must be rejected")
            .into_compile_error()
            .to_string();

        assert!(
            message.contains("state type nesting exceeds the maximum depth of 128"),
            "{message}"
        );
    }

    #[test]
    fn custom_type_expansion_respects_the_static_depth_boundary() {
        valid(custom_type_chain(128, "accepted_custom_depth"));
        let message = invalid(custom_type_chain(129, "rejected_custom_depth"));

        assert!(
            message.contains("state type nesting exceeds the maximum depth of 128"),
            "{message}"
        );
    }

    #[test]
    fn relation_schema_counts_expanded_custom_type_depth() {
        valid(custom_type_program(
            128,
            "accepted_relation_custom_depth",
            quote!(input relation source(value: Layer000);),
        ));
        let message = invalid(custom_type_program(
            128,
            "rejected_relation_custom_depth",
            quote!(input relation source(value: (Layer000,));),
        ));

        assert!(
            message.contains("state type nesting exceeds the maximum depth of 128"),
            "{message}"
        );
    }

    #[test]
    fn comparison_constants_respect_the_static_depth_boundary() {
        validate(comparison_depth_program(128)).expect("128 comparison nodes must be valid");
        let message = validate(comparison_depth_program(129))
            .expect_err("129 comparison nodes must be rejected")
            .into_compile_error()
            .to_string();

        assert!(
            message.contains("constant nesting exceeds the maximum depth of 128"),
            "{message}"
        );
    }

    #[test]
    fn first_excessive_constant_depth_is_rejected_by_resolution() {
        let mut accepted_errors = Errors::default();
        let accepted = resolve_constant(
            &nested_tuple_term(128),
            &nested_resolved_tuple_type(128),
            &[],
            &BTreeMap::new(),
            &mut accepted_errors,
        );
        assert!(accepted.is_some());
        accepted_errors
            .finish()
            .expect("128 constant nodes are valid");

        let mut rejected_errors = Errors::default();
        let rejected = resolve_constant(
            &nested_tuple_term(129),
            &nested_resolved_tuple_type(129),
            &[],
            &BTreeMap::new(),
            &mut rejected_errors,
        );
        assert!(rejected.is_none());
        let message = rejected_errors
            .finish()
            .expect_err("129 constant nodes must be rejected")
            .into_compile_error()
            .to_string();
        assert!(
            message.contains("constant nesting exceeds the maximum depth of 128"),
            "{message}"
        );
    }

    #[test]
    fn custom_newtype_constants_respect_the_static_depth_boundary() {
        let (types, indices, expected, term) = custom_newtype_constant(128);
        let mut accepted_errors = Errors::default();
        assert!(
            resolve_constant(&term, &expected, &types, &indices, &mut accepted_errors).is_some()
        );
        accepted_errors
            .finish()
            .expect("128 custom constant nodes are valid");

        let (types, indices, expected, term) = custom_newtype_constant(129);
        let mut rejected_errors = Errors::default();
        assert!(
            resolve_constant(&term, &expected, &types, &indices, &mut rejected_errors).is_none()
        );
        let message = rejected_errors
            .finish()
            .expect_err("129 custom constant nodes must be rejected")
            .into_compile_error()
            .to_string();
        assert!(
            message.contains("constant nesting exceeds the maximum depth of 128"),
            "{message}"
        );
    }
}
