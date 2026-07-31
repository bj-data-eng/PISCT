use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

use serde::Deserialize;

use super::MutationProcedure;

const CATALOG_JSON: &str = include_str!("../../tests/conformance/catalog/mutation-procedures.json");

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct SourceLocation {
    path: String,
    module: String,
    function: String,
    cfg_test: bool,
}

impl SourceLocation {
    fn new(path: &str, module: &str, function: &str, cfg_test: bool) -> Self {
        Self {
            path: path.to_owned(),
            module: module.to_owned(),
            function: function.to_owned(),
            cfg_test,
        }
    }
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct ProcedureSource {
    id: String,
    location: SourceLocation,
    variant: String,
}

impl ProcedureSource {
    fn new(
        id: &str,
        path: &str,
        module: &str,
        function: &str,
        variant: &str,
        cfg_test: bool,
    ) -> Self {
        Self {
            id: id.to_owned(),
            location: SourceLocation::new(path, module, function, cfg_test),
            variant: variant.to_owned(),
        }
    }

    fn site(&self) -> ProcedureSite {
        ProcedureSite {
            location: self.location.clone(),
            variant: self.variant.clone(),
        }
    }
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct ProcedureSite {
    location: SourceLocation,
    variant: String,
}

macro_rules! define_source_inventory {
    (
        $(
            $(#[$variant_attribute:meta])*
            $variant:ident => {
                id: $id:literal,
                path: $path:literal,
                module: $module:literal,
                function: $function:literal,
                cfg_test: $cfg_test:literal
            }
        ),+ $(,)?
    ) => {
        const MAPPED_PROCEDURES: &[MutationProcedure] = &[
            $($(#[$variant_attribute])* MutationProcedure::$variant),+
        ];

        fn mapped_procedure(procedure: MutationProcedure) -> ProcedureSource {
            match procedure {
                $(
                    $(#[$variant_attribute])*
                    MutationProcedure::$variant => ProcedureSource::new(
                        $id,
                        $path,
                        $module,
                        $function,
                        stringify!($variant),
                        $cfg_test,
                    )
                ),+
            }
        }
    };
}

define_source_inventory! {
    AdvanceGeneratedOperation => {
        id: "advance-generated-operation",
        path: "src/coordination/git_operation.rs",
        module: "git_operation",
        function: "advance_generated_operation",
        cfg_test: false
    },
    AppendRoleEvent => {
        id: "append-role-event",
        path: "src/coordination/lifecycle.rs",
        module: "lifecycle",
        function: "append_role_event",
        cfg_test: false
    },
    BeginPublicationAttempt => {
        id: "begin-publication-attempt",
        path: "src/coordination/git_publication.rs",
        module: "git_publication",
        function: "persist_consuming_attempt",
        cfg_test: false
    },
    #[cfg(test)]
    CancelGeneratedOperation => {
        id: "cancel-generated-operation",
        path: "src/coordination/git_operation.rs",
        module: "git_operation",
        function: "cancel_generated_operation",
        cfg_test: true
    },
    #[cfg(test)]
    CancelPublicationAttestation => {
        id: "cancel-publication-attestation",
        path: "src/coordination/git_publication.rs",
        module: "git_publication",
        function: "cancel_publication_attestation",
        cfg_test: true
    },
    #[cfg(test)]
    CheckoutGitAssignment => {
        id: "checkout-git-assignment",
        path: "src/coordination/git_store.rs",
        module: "git_store",
        function: "checkout_git_assignment",
        cfg_test: true
    },
    CreateHierarchy => {
        id: "create-hierarchy",
        path: "src/coordination/store.rs",
        module: "store",
        function: "create",
        cfg_test: false
    },
    ExecuteCoordinationCommand => {
        id: "execute-coordination-command",
        path: "src/coordination/store.rs",
        module: "store",
        function: "execute",
        cfg_test: false
    },
    InitializeSchema => {
        id: "initialize-schema",
        path: "src/coordination/store.rs",
        module: "store",
        function: "initialize_fresh",
        cfg_test: false
    },
    MarkPublicationExternalApplied => {
        id: "mark-publication-external-applied",
        path: "src/coordination/git_publication.rs",
        module: "git_publication",
        function: "mark_external_applied",
        cfg_test: false
    },
    MarkPublicationKnownNoMutation => {
        id: "mark-publication-known-no-mutation",
        path: "src/coordination/git_publication.rs",
        module: "git_publication",
        function: "mark_known_no_mutation",
        cfg_test: false
    },
    PrepareGeneratedOperation => {
        id: "prepare-generated-operation",
        path: "src/coordination/git_operation.rs",
        module: "git_operation",
        function: "prepare_generated_operation",
        cfg_test: false
    },
    PreparePublicationOperation => {
        id: "prepare-publication-operation",
        path: "src/coordination/git_publication.rs",
        module: "git_publication",
        function: "prepare_publication_operation",
        cfg_test: false
    },
    PublishPlanningSnapshot => {
        id: "publish-planning-snapshot",
        path: "src/coordination/lifecycle.rs",
        module: "lifecycle",
        function: "publish_planning_snapshot",
        cfg_test: false
    },
    PurgeWorkspace => {
        id: "purge-workspace",
        path: "src/coordination/lifecycle.rs",
        module: "lifecycle",
        function: "purge_workspace",
        cfg_test: false
    },
    #[cfg(test)]
    RebuildProjections => {
        id: "rebuild-projections",
        path: "src/coordination/store.rs",
        module: "store",
        function: "rebuild_projections",
        cfg_test: true
    },
    RecordGitSubmission => {
        id: "record-git-submission",
        path: "src/coordination/git_store.rs",
        module: "git_store",
        function: "submit_git_assignment_with_status_policy",
        cfg_test: false
    },
    RecordPublication => {
        id: "record-publication",
        path: "src/coordination/git_publication.rs",
        module: "git_publication",
        function: "record_publication",
        cfg_test: false
    },
    RecordReconciledGeneratedOperation => {
        id: "record-reconciled-generated-operation",
        path: "src/coordination/git_operation.rs",
        module: "git_operation",
        function: "reconcile_generated_operation",
        cfg_test: false
    },
    RegisterAndCheckoutGitAssignment => {
        id: "register-and-checkout-git-assignment",
        path: "src/coordination/git_store.rs",
        module: "git_store",
        function: "register_and_checkout_git_assignment",
        cfg_test: false
    },
    #[cfg(test)]
    RegisterGitWorktree => {
        id: "register-git-worktree",
        path: "src/coordination/git_store.rs",
        module: "git_store",
        function: "register_git_worktree",
        cfg_test: true
    },
    RegisterPublicationAttestation => {
        id: "register-publication-attestation",
        path: "src/coordination/git_publication.rs",
        module: "git_publication",
        function: "register_publication_attestation",
        cfg_test: false
    },
    ReleaseGitReservation => {
        id: "release-git-reservation",
        path: "src/coordination/git_store.rs",
        module: "git_store",
        function: "release_git_reservation",
        cfg_test: false
    },
    ReopenAcceptedAction => {
        id: "reopen-accepted-action",
        path: "src/coordination/lifecycle.rs",
        module: "lifecycle",
        function: "reopen_accepted",
        cfg_test: false
    },
    StartProjectLifecycle => {
        id: "start-project-lifecycle",
        path: "src/coordination/lifecycle.rs",
        module: "lifecycle",
        function: "start_project_lifecycle_in",
        cfg_test: false
    },
    #[cfg(test)]
    SupersedePublicationAttestations => {
        id: "supersede-publication-attestations",
        path: "src/coordination/git_publication.rs",
        module: "git_publication",
        function: "supersede_publication_attestations",
        cfg_test: true
    },
    TransitionPlanningSnapshotReview => {
        id: "transition-planning-snapshot-review",
        path: "src/coordination/lifecycle.rs",
        module: "lifecycle",
        function: "transition_planning_snapshot_review",
        cfg_test: false
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Catalog {
    schema: u64,
    procedures: Vec<CatalogProcedure>,
    deferred_reads: Vec<CatalogRead>,
    immediate_opener: CatalogRead,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogProcedure {
    id: String,
    path: String,
    module: String,
    function: String,
    variant: String,
    cfg_test: bool,
}

impl CatalogProcedure {
    fn source(&self) -> ProcedureSource {
        ProcedureSource {
            id: self.id.clone(),
            location: self.location(),
            variant: self.variant.clone(),
        }
    }

    fn site(&self) -> ProcedureSite {
        self.source().site()
    }

    fn location(&self) -> SourceLocation {
        SourceLocation::new(&self.path, &self.module, &self.function, self.cfg_test)
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogRead {
    #[serde(default)]
    id: String,
    path: String,
    module: String,
    function: String,
    cfg_test: bool,
}

impl CatalogRead {
    fn location(&self) -> SourceLocation {
        SourceLocation::new(&self.path, &self.module, &self.function, self.cfg_test)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum TokenKind {
    Ident(String),
    String(String),
    Punct(char),
}

#[derive(Clone, Debug)]
struct Token {
    kind: TokenKind,
    line: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TransactionMode {
    Immediate,
    Deferred,
    Other,
}

#[derive(Clone, Debug)]
struct Opening {
    location: SourceLocation,
    mode: TransactionMode,
    constructor: &'static str,
    line: usize,
}

#[derive(Default)]
struct Analysis {
    procedures: Vec<ProcedureSite>,
    openings: Vec<Opening>,
    violations: Vec<String>,
}

#[derive(Clone, Debug)]
enum ItemKind {
    Module(String),
    Function(String),
}

#[derive(Clone, Debug)]
struct Item {
    kind: ItemKind,
    cfg_test: bool,
}

#[derive(Clone, Debug)]
struct ActiveItem {
    item: Item,
    depth: usize,
}

fn load_catalog() -> Result<Catalog, String> {
    let catalog: Catalog = serde_json::from_str(CATALOG_JSON)
        .map_err(|error| format!("mutation procedure catalog JSON is invalid: {error}"))?;
    validate_catalog(&catalog)?;
    Ok(catalog)
}

fn validate_catalog(catalog: &Catalog) -> Result<(), String> {
    let mut failures = BTreeSet::new();
    if catalog.schema != 1 {
        failures.insert(format!(
            "mutation procedure catalog schema must equal 1, observed {}",
            catalog.schema
        ));
    }
    let procedure_ids = catalog
        .procedures
        .iter()
        .map(|row| row.id.as_str())
        .collect::<Vec<_>>();
    require_strict_order("procedure IDs", &procedure_ids, &mut failures);
    let variants = catalog
        .procedures
        .iter()
        .map(|row| row.variant.as_str())
        .collect::<Vec<_>>();
    require_unique("procedure variants", &variants, &mut failures);
    let procedure_sites = catalog
        .procedures
        .iter()
        .map(CatalogProcedure::site)
        .collect::<Vec<_>>();
    require_unique("procedure call sites", &procedure_sites, &mut failures);

    let read_ids = catalog
        .deferred_reads
        .iter()
        .map(|row| row.id.as_str())
        .collect::<Vec<_>>();
    require_strict_order("deferred read IDs", &read_ids, &mut failures);
    let read_sites = catalog
        .deferred_reads
        .iter()
        .map(CatalogRead::location)
        .collect::<Vec<_>>();
    require_unique("deferred read sites", &read_sites, &mut failures);

    for row in &catalog.procedures {
        validate_row(
            &row.id,
            &row.path,
            &row.module,
            &row.function,
            Some(&row.variant),
            &mut failures,
        );
    }
    for row in &catalog.deferred_reads {
        validate_row(
            &row.id,
            &row.path,
            &row.module,
            &row.function,
            None,
            &mut failures,
        );
    }
    validate_row(
        "immediate-opener",
        &catalog.immediate_opener.path,
        &catalog.immediate_opener.module,
        &catalog.immediate_opener.function,
        None,
        &mut failures,
    );
    if !catalog.immediate_opener.id.is_empty() {
        failures.insert("immediate opener must not declare an ID".to_owned());
    }

    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.into_iter().collect::<Vec<_>>().join("\n"))
    }
}

fn validate_row(
    id: &str,
    path: &str,
    module: &str,
    function: &str,
    variant: Option<&str>,
    failures: &mut BTreeSet<String>,
) {
    if !is_kebab(id) {
        failures.insert(format!("catalog ID is not normalized kebab-case: {id:?}"));
    }
    let expected_path = format!("src/coordination/{module}.rs");
    if path != expected_path {
        failures.insert(format!(
            "catalog path/module mismatch for {id:?}: expected {expected_path:?}, observed {path:?}"
        ));
    }
    if !is_snake(function) {
        failures.insert(format!(
            "catalog function is not normalized snake_case for {id:?}: {function:?}"
        ));
    }
    if variant.is_some_and(|value| !is_upper_camel(value)) {
        failures.insert(format!(
            "catalog variant is not normalized UpperCamelCase for {id:?}: {variant:?}"
        ));
    }
}

fn require_strict_order<T: Ord + std::fmt::Debug>(
    label: &str,
    values: &[T],
    failures: &mut BTreeSet<String>,
) {
    if values.windows(2).any(|pair| pair[0] >= pair[1]) {
        failures.insert(format!("{label} must be unique and strictly sorted"));
    }
}

fn require_unique<T: Ord + Clone>(label: &str, values: &[T], failures: &mut BTreeSet<String>) {
    let unique = values.iter().cloned().collect::<BTreeSet<_>>();
    if unique.len() != values.len() {
        failures.insert(format!("{label} must be unique"));
    }
}

fn is_kebab(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with('-')
        && !value.ends_with('-')
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        && !value.contains("--")
}

fn is_snake(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with('_')
        && !value.ends_with('_')
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
        && !value.contains("__")
}

fn is_upper_camel(value: &str) -> bool {
    value
        .bytes()
        .next()
        .is_some_and(|byte| byte.is_ascii_uppercase())
        && value.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

fn mapped_inventory() -> Vec<ProcedureSource> {
    let mut inventory = MAPPED_PROCEDURES
        .iter()
        .copied()
        .map(mapped_procedure)
        .collect::<Vec<_>>();
    inventory.sort();
    inventory
}

fn analyze_repository() -> Analysis {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let coordination = root.join("src/coordination");
    let mut paths = rust_sources(&coordination);
    paths.sort();
    let mut combined = Analysis::default();
    for path in paths {
        let relative = path
            .strip_prefix(root)
            .expect("repository-relative coordination path")
            .to_string_lossy()
            .replace('\\', "/");
        let source = fs::read_to_string(&path).expect("coordination Rust source");
        let analysis = analyze_source(&relative, &source);
        combined.procedures.extend(analysis.procedures);
        combined.openings.extend(analysis.openings);
        combined.violations.extend(analysis.violations);
    }
    combined.procedures.sort();
    combined.openings.sort_by(|left, right| {
        left.location
            .cmp(&right.location)
            .then(left.line.cmp(&right.line))
    });
    combined.violations.sort();
    combined
}

fn analyze_source(path: &str, source: &str) -> Analysis {
    let tokens = lex(source);
    let item_openings = item_openings(&tokens);
    let string_values = string_values(&tokens);
    let mut raw_transaction_sql_indices =
        raw_transaction_sql_expression_indices(&tokens, &string_values);
    let file_module = Path::new(path)
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("<unknown>")
        .to_owned();
    let mut analysis = Analysis::default();
    let mut active = Vec::<ActiveItem>::new();
    let mut depth = 0usize;

    for (index, token) in tokens.iter().enumerate() {
        if token.kind == TokenKind::Punct('{') {
            depth += 1;
            if let Some(item) = item_openings.get(&index) {
                active.push(ActiveItem {
                    item: item.clone(),
                    depth,
                });
            }
            continue;
        }
        if token.kind == TokenKind::Punct('}') {
            while active.last().is_some_and(|item| item.depth == depth) {
                active.pop();
            }
            depth = depth.saturating_sub(1);
            continue;
        }
        let location = location(path, &file_module, &active);
        if raw_transaction_sql_indices.remove(&index)
            && !allows_transaction_classifier_keyword(&location, token)
        {
            analysis.openings.push(Opening {
                location: location.clone(),
                mode: TransactionMode::Other,
                constructor: "raw SQL transaction",
                line: token.line,
            });
        }
        if let Some(reason) = unsupported_transaction_reference(&tokens, index) {
            analysis
                .violations
                .push(format!("{path}:{} {reason}", token.line));
        }
        let Some(identifier) = ident(token) else {
            continue;
        };
        if !is_call(&tokens, index) {
            continue;
        }
        let open = index + 1;
        let Some((arguments, _close)) = call_arguments(&tokens, open) else {
            analysis.violations.push(format!(
                "{path}:{} has an unbalanced call to {identifier}",
                token.line
            ));
            continue;
        };

        if identifier == "begin_mutation" {
            if arguments.len() != 2 {
                analysis.violations.push(format!(
                    "{path}:{} begin_mutation must have exactly connection and procedure arguments",
                    token.line
                ));
                continue;
            }
            match procedure_variant(&tokens[arguments[1].0..arguments[1].1]) {
                Some(variant) => analysis
                    .procedures
                    .push(ProcedureSite { location, variant }),
                None => analysis.violations.push(format!(
                    "{path}:{} begin_mutation has no exact MutationProcedure variant argument",
                    token.line
                )),
            }
            continue;
        }

        if identifier == "transaction_with_behavior" {
            let behavior = arguments
                .last()
                .map(|range| behavior(&tokens[range.0..range.1]))
                .unwrap_or(TransactionMode::Other);
            analysis.openings.push(Opening {
                location,
                mode: behavior,
                constructor: "transaction_with_behavior",
                line: token.line,
            });
            continue;
        }

        if is_default_transaction_call(&tokens, index, identifier) {
            analysis.openings.push(Opening {
                location,
                mode: TransactionMode::Other,
                constructor: canonical_constructor(identifier),
                line: token.line,
            });
        }
    }
    for index in raw_transaction_sql_indices {
        let line = tokens[index].line;
        analysis.violations.push(format!(
            "{path}:{line} transaction-control SQL could not be assigned a source context"
        ));
    }
    analysis
}

fn allows_transaction_classifier_keyword(location: &SourceLocation, token: &Token) -> bool {
    location.path == "src/coordination/transaction_boundary_tests.rs"
        && location.module == "transaction_boundary_tests"
        && location.function == "starts_transaction_sql"
        && matches!(
            &token.kind,
            TokenKind::String(value)
                if value.bytes().eq([98, 101, 103, 105, 110])
        )
}

fn location(path: &str, file_module: &str, active: &[ActiveItem]) -> SourceLocation {
    let nested_modules = active
        .iter()
        .filter_map(|item| match &item.item.kind {
            ItemKind::Module(name) => Some(name.as_str()),
            ItemKind::Function(_) => None,
        })
        .collect::<Vec<_>>();
    let module = if nested_modules.is_empty() {
        file_module.to_owned()
    } else {
        format!("{file_module}::{}", nested_modules.join("::"))
    };
    let function = active
        .iter()
        .rev()
        .find_map(|item| match &item.item.kind {
            ItemKind::Function(name) => Some(name.clone()),
            ItemKind::Module(_) => None,
        })
        .unwrap_or_else(|| "<module>".to_owned());
    let cfg_test = active.iter().any(|item| item.item.cfg_test);
    SourceLocation::new(path, &module, &function, cfg_test)
}

fn item_openings(tokens: &[Token]) -> BTreeMap<usize, Item> {
    let mut openings = BTreeMap::new();
    for (index, token) in tokens.iter().enumerate() {
        let Some(keyword) = ident(token) else {
            continue;
        };
        if keyword != "fn" && keyword != "mod" {
            continue;
        }
        let Some(name) = tokens.get(index + 1).and_then(ident) else {
            continue;
        };
        let Some(body) = find_item_body(tokens, index + 2) else {
            continue;
        };
        let kind = if keyword == "fn" {
            ItemKind::Function(name.to_owned())
        } else {
            ItemKind::Module(name.to_owned())
        };
        openings.insert(
            body,
            Item {
                kind,
                cfg_test: cfg_test_before(tokens, index),
            },
        );
    }
    openings
}

fn find_item_body(tokens: &[Token], start: usize) -> Option<usize> {
    let mut parentheses = 0usize;
    let mut brackets = 0usize;
    for (offset, token) in tokens[start..].iter().enumerate() {
        match token.kind {
            TokenKind::Punct('(') => parentheses += 1,
            TokenKind::Punct(')') => parentheses = parentheses.saturating_sub(1),
            TokenKind::Punct('[') => brackets += 1,
            TokenKind::Punct(']') => brackets = brackets.saturating_sub(1),
            TokenKind::Punct('{') if parentheses == 0 && brackets == 0 => {
                return Some(start + offset);
            }
            TokenKind::Punct(';') if parentheses == 0 && brackets == 0 => return None,
            _ => {}
        }
    }
    None
}

fn cfg_test_before(tokens: &[Token], index: usize) -> bool {
    let start = (0..index)
        .rev()
        .find(|position| matches!(tokens[*position].kind, TokenKind::Punct(';' | '{' | '}')))
        .map_or(0, |position| position + 1);
    let slice = &tokens[start..index];
    slice.windows(4).any(|window| {
        ident(&window[0]) == Some("cfg")
            && window[1].kind == TokenKind::Punct('(')
            && ident(&window[2]) == Some("test")
            && window[3].kind == TokenKind::Punct(')')
    })
}

fn unsupported_transaction_reference(tokens: &[Token], index: usize) -> Option<&'static str> {
    let identifier = ident(tokens.get(index)?)?;
    match identifier {
        "begin_mutation" => {
            if is_call(tokens, index)
                || tokens.get(index.wrapping_sub(1)).and_then(ident) == Some("fn")
            {
                None
            } else {
                Some("begin_mutation may not be used as a first-class value")
            }
        }
        "transaction_with_behavior" => {
            if is_call(tokens, index) {
                None
            } else {
                Some("transaction_with_behavior may not be used as a first-class value")
            }
        }
        "unchecked_transaction" => {
            if is_call(tokens, index) {
                None
            } else {
                Some("unchecked_transaction may not be used as a first-class value")
            }
        }
        "transaction" if terminal_member_or_path(tokens, index) => {
            if is_call(tokens, index) {
                None
            } else {
                Some("transaction may not be used as a first-class value")
            }
        }
        "Transaction" if transaction_type_alias(tokens, index) => {
            Some("Transaction aliases are unsupported because constructors must remain direct")
        }
        "new" if is_transaction_new_at(tokens, index) && !is_call(tokens, index) => {
            Some("Transaction::new may not be used as a first-class value")
        }
        _ => None,
    }
}

fn terminal_member_or_path(tokens: &[Token], index: usize) -> bool {
    let member = index >= 1 && tokens[index - 1].kind == TokenKind::Punct('.');
    let path = index >= 2
        && tokens[index - 1].kind == TokenKind::Punct(':')
        && tokens[index - 2].kind == TokenKind::Punct(':')
        && !matches!(
            tokens.get(index + 1).map(|token| &token.kind),
            Some(TokenKind::Punct(':'))
        );
    member || path
}

fn transaction_type_alias(tokens: &[Token], index: usize) -> bool {
    if tokens.get(index + 1).and_then(ident) == Some("as") {
        return true;
    }
    let start = (0..index)
        .rev()
        .find(|position| matches!(tokens[*position].kind, TokenKind::Punct(';' | '{' | '}')))
        .map_or(0, |position| position + 1);
    let statement = &tokens[start..index];
    statement.iter().any(|token| ident(token) == Some("type"))
        && statement
            .iter()
            .any(|token| token.kind == TokenKind::Punct('='))
}

fn string_values(tokens: &[Token]) -> BTreeMap<String, String> {
    let mut values = BTreeMap::new();
    for index in 0..tokens.len() {
        if !matches!(ident(&tokens[index]), Some("let" | "const" | "static")) {
            continue;
        }
        let Some(name) = tokens.get(index + 1).and_then(ident) else {
            continue;
        };
        let Some(end) = tokens[index + 2..]
            .iter()
            .position(|token| token.kind == TokenKind::Punct(';'))
            .map(|offset| index + 2 + offset)
        else {
            continue;
        };
        let statement = &tokens[index + 2..end];
        if let Some(equal) = statement
            .iter()
            .position(|token| token.kind == TokenKind::Punct('='))
            && let Some(value) = expression_string(&statement[equal + 1..], &values)
        {
            values.insert(name.to_owned(), value);
        }
    }
    values
}

fn raw_transaction_sql_expression_indices(
    tokens: &[Token],
    values: &BTreeMap<String, String>,
) -> BTreeSet<usize> {
    let mut indices = BTreeSet::new();
    for (index, token) in tokens.iter().enumerate() {
        if let TokenKind::String(value) = &token.kind
            && starts_transaction_sql(value)
        {
            indices.insert(index);
        }
    }

    for index in 0..tokens.len() {
        if !is_call(tokens, index) {
            continue;
        }
        let Some((arguments, _)) = call_arguments(tokens, index + 1) else {
            continue;
        };
        for (start, end) in arguments {
            let expression = &tokens[start..end];
            if expression_string(expression, values).is_some_and(|sql| starts_transaction_sql(&sql))
            {
                indices.insert(start);
            }
        }
    }

    let mut statement_start = 0usize;
    for (index, token) in tokens.iter().enumerate() {
        if token.kind != TokenKind::Punct(';') {
            continue;
        }
        let statement = &tokens[statement_start..index];
        if expression_string(statement, values).is_some_and(|sql| starts_transaction_sql(&sql)) {
            let offset = statement
                .iter()
                .position(|token| matches!(token.kind, TokenKind::String(_)))
                .unwrap_or(0);
            indices.insert(statement_start + offset);
        }
        statement_start = index + 1;
    }
    indices
}

fn is_call(tokens: &[Token], index: usize) -> bool {
    tokens
        .get(index + 1)
        .is_some_and(|token| token.kind == TokenKind::Punct('('))
        && tokens
            .get(index.wrapping_sub(1))
            .and_then(ident)
            .is_none_or(|value| value != "fn")
        && tokens
            .get(index.wrapping_sub(1))
            .is_none_or(|token| token.kind != TokenKind::Punct('!'))
}

fn call_arguments(tokens: &[Token], open: usize) -> Option<(Vec<(usize, usize)>, usize)> {
    if tokens.get(open)?.kind != TokenKind::Punct('(') {
        return None;
    }
    let mut depth = 0usize;
    let mut start = open + 1;
    let mut arguments = Vec::new();
    for (index, token) in tokens.iter().enumerate().skip(open + 1) {
        match token.kind {
            TokenKind::Punct('(' | '[' | '{') => depth += 1,
            TokenKind::Punct(')' | ']' | '}') if depth > 0 => depth -= 1,
            TokenKind::Punct(')') => {
                if start < index {
                    arguments.push((start, index));
                }
                return Some((arguments, index));
            }
            TokenKind::Punct(',') if depth == 0 => {
                arguments.push((start, index));
                start = index + 1;
            }
            _ => {}
        }
    }
    None
}

fn procedure_variant(tokens: &[Token]) -> Option<String> {
    let identifiers = tokens.iter().filter_map(ident).collect::<Vec<_>>();
    if identifiers.len() != 2 || identifiers[0] != "MutationProcedure" {
        return None;
    }
    Some(identifiers[1].to_owned())
}

fn behavior(tokens: &[Token]) -> TransactionMode {
    match tokens.iter().filter_map(ident).next_back() {
        Some("Immediate") => TransactionMode::Immediate,
        Some("Deferred") => TransactionMode::Deferred,
        _ => TransactionMode::Other,
    }
}

fn is_default_transaction_call(tokens: &[Token], index: usize, identifier: &str) -> bool {
    if matches!(identifier, "transaction" | "unchecked_transaction") {
        return true;
    }
    identifier == "new" && is_transaction_new_at(tokens, index)
}

fn canonical_constructor(identifier: &str) -> &'static str {
    match identifier {
        "transaction" => "transaction",
        "unchecked_transaction" => "unchecked_transaction",
        "new" => "Transaction::new",
        _ => "unknown transaction constructor",
    }
}

fn is_transaction_new_at(tokens: &[Token], index: usize) -> bool {
    index >= 2
        && tokens[index - 1].kind == TokenKind::Punct(':')
        && tokens[index - 2].kind == TokenKind::Punct(':')
        && index >= 3
        && ident(&tokens[index - 3]) == Some("Transaction")
}

fn expression_string(tokens: &[Token], values: &BTreeMap<String, String>) -> Option<String> {
    const PREFIX_LIMIT: usize = 4_096;
    let mut result = String::new();
    let mut found = false;
    for token in tokens {
        let value = match &token.kind {
            TokenKind::String(value) => Some(value.as_str()),
            TokenKind::Ident(name) => values.get(name).map(String::as_str),
            TokenKind::Punct(_) => None,
        };
        if let Some(value) = value {
            let remaining = PREFIX_LIMIT.saturating_sub(result.len());
            result.extend(value.chars().take(remaining));
            found = true;
            if result.len() >= PREFIX_LIMIT {
                break;
            }
        }
    }
    found.then_some(result)
}

fn starts_transaction_sql(sql: &str) -> bool {
    let normalized = sql_without_comments(sql);
    let Some((first, remainder)) = take_sql_word(normalized.trim_start()) else {
        return false;
    };
    if !first.eq_ignore_ascii_case("begin") {
        return false;
    }
    let remainder = remainder.trim_start();
    if remainder.is_empty() || remainder.starts_with(';') {
        return true;
    }
    take_sql_word(remainder).is_some_and(|(word, _)| {
        matches!(
            word.to_ascii_lowercase().as_str(),
            "deferred" | "exclusive" | "immediate" | "transaction"
        )
    })
}

fn sql_without_comments(sql: &str) -> String {
    let bytes = sql.as_bytes();
    let mut normalized = String::with_capacity(sql.len());
    let mut index = 0usize;
    let mut quote = None;
    while index < bytes.len() {
        if let Some(delimiter) = quote {
            normalized.push(char::from(bytes[index]));
            if bytes[index] == delimiter {
                if bytes.get(index + 1) == Some(&delimiter) {
                    normalized.push(char::from(delimiter));
                    index += 2;
                    continue;
                }
                quote = None;
            }
            index += 1;
            continue;
        }
        if matches!(bytes[index], b'\'' | b'"') {
            quote = Some(bytes[index]);
            normalized.push(char::from(bytes[index]));
            index += 1;
        } else if bytes.get(index..index + 2) == Some(b"--") {
            normalized.push(' ');
            index += 2;
            while index < bytes.len() && bytes[index] != b'\n' {
                index += 1;
            }
        } else if bytes.get(index..index + 2) == Some(b"/*") {
            normalized.push(' ');
            index += 2;
            let mut nesting = 1usize;
            while index < bytes.len() && nesting > 0 {
                if bytes.get(index..index + 2) == Some(b"/*") {
                    nesting += 1;
                    index += 2;
                } else if bytes.get(index..index + 2) == Some(b"*/") {
                    nesting -= 1;
                    index += 2;
                } else {
                    if bytes[index] == b'\n' {
                        normalized.push('\n');
                    }
                    index += 1;
                }
            }
        } else {
            normalized.push(char::from(bytes[index]));
            index += 1;
        }
    }
    normalized
}

fn take_sql_word(sql: &str) -> Option<(&str, &str)> {
    let end = sql
        .char_indices()
        .take_while(|(_, character)| character.is_ascii_alphabetic())
        .map(|(index, character)| index + character.len_utf8())
        .last()?;
    Some((&sql[..end], &sql[end..]))
}

fn ident(token: &Token) -> Option<&str> {
    match &token.kind {
        TokenKind::Ident(value) => Some(value),
        TokenKind::String(_) | TokenKind::Punct(_) => None,
    }
}

fn lex(source: &str) -> Vec<Token> {
    let bytes = source.as_bytes();
    let mut tokens = Vec::new();
    let mut index = 0usize;
    let mut line = 1usize;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == b'\n' {
            line += 1;
            index += 1;
        } else if byte.is_ascii_whitespace() {
            index += 1;
        } else if bytes.get(index..index + 2) == Some(b"//") {
            index += 2;
            while index < bytes.len() && bytes[index] != b'\n' {
                index += 1;
            }
        } else if bytes.get(index..index + 2) == Some(b"/*") {
            index += 2;
            let mut nesting = 1usize;
            while index < bytes.len() && nesting > 0 {
                if bytes.get(index..index + 2) == Some(b"/*") {
                    nesting += 1;
                    index += 2;
                } else if bytes.get(index..index + 2) == Some(b"*/") {
                    nesting -= 1;
                    index += 2;
                } else {
                    if bytes[index] == b'\n' {
                        line += 1;
                    }
                    index += 1;
                }
            }
        } else if let Some((value, next, added_lines)) = raw_string(source, index) {
            tokens.push(Token {
                kind: TokenKind::String(value),
                line,
            });
            line += added_lines;
            index = next;
        } else if byte == b'"' || (byte == b'b' && bytes.get(index + 1) == Some(&b'"')) {
            let quote = if byte == b'b' { index + 1 } else { index };
            let (value, next, added_lines) = quoted_string(source, quote);
            tokens.push(Token {
                kind: TokenKind::String(value),
                line,
            });
            line += added_lines;
            index = next;
        } else if byte == b'\'' && char_literal(bytes, index) {
            index = skip_char(bytes, index);
        } else if byte.is_ascii_alphabetic() || byte == b'_' {
            let start = index;
            index += 1;
            while index < bytes.len()
                && (bytes[index].is_ascii_alphanumeric() || bytes[index] == b'_')
            {
                index += 1;
            }
            tokens.push(Token {
                kind: TokenKind::Ident(source[start..index].to_owned()),
                line,
            });
        } else {
            tokens.push(Token {
                kind: TokenKind::Punct(char::from(byte)),
                line,
            });
            index += 1;
        }
    }
    tokens
}

fn raw_string(source: &str, index: usize) -> Option<(String, usize, usize)> {
    let bytes = source.as_bytes();
    let raw = if bytes.get(index) == Some(&b'r') {
        index
    } else if bytes.get(index..index + 2) == Some(b"br") {
        index + 1
    } else {
        return None;
    };
    let mut cursor = raw + 1;
    let mut hashes = 0usize;
    while bytes.get(cursor) == Some(&b'#') {
        hashes += 1;
        cursor += 1;
    }
    if bytes.get(cursor) != Some(&b'"') {
        return None;
    }
    let content = cursor + 1;
    cursor = content;
    while cursor < bytes.len() {
        if bytes[cursor] == b'"'
            && bytes
                .get(cursor + 1..cursor + 1 + hashes)
                .is_some_and(|suffix| suffix.iter().all(|byte| *byte == b'#'))
        {
            let value = source[content..cursor].to_owned();
            let lines = value.bytes().filter(|byte| *byte == b'\n').count();
            return Some((value, cursor + 1 + hashes, lines));
        }
        cursor += 1;
    }
    Some((source[content..].to_owned(), bytes.len(), 0))
}

fn quoted_string(source: &str, quote: usize) -> (String, usize, usize) {
    let bytes = source.as_bytes();
    let mut value = String::new();
    let mut index = quote + 1;
    let mut lines = 0usize;
    while index < bytes.len() {
        match bytes[index] {
            b'"' => return (value, index + 1, lines),
            b'\\' if index + 1 < bytes.len() => {
                index += 1;
                match bytes[index] {
                    b'n' => value.push('\n'),
                    b'r' => value.push('\r'),
                    b't' => value.push('\t'),
                    b'\\' => value.push('\\'),
                    b'"' => value.push('"'),
                    b'x' if index + 2 < bytes.len() => {
                        if let (Some(high), Some(low)) =
                            (hex_digit(bytes[index + 1]), hex_digit(bytes[index + 2]))
                        {
                            value.push(char::from(high * 16 + low));
                            index += 2;
                        }
                    }
                    b'u' if bytes.get(index + 1) == Some(&b'{') => {
                        let digits_start = index + 2;
                        if let Some(close) = bytes[digits_start..]
                            .iter()
                            .position(|byte| *byte == b'}')
                            .map(|offset| digits_start + offset)
                            && let Ok(digits) = std::str::from_utf8(&bytes[digits_start..close])
                            && let Ok(codepoint) = u32::from_str_radix(digits, 16)
                            && let Some(character) = char::from_u32(codepoint)
                        {
                            value.push(character);
                            index = close;
                        }
                    }
                    b'\n' => lines += 1,
                    other => value.push(char::from(other)),
                }
                index += 1;
            }
            b'\n' => {
                value.push('\n');
                lines += 1;
                index += 1;
            }
            other => {
                value.push(char::from(other));
                index += 1;
            }
        }
    }
    (value, bytes.len(), lines)
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn char_literal(bytes: &[u8], index: usize) -> bool {
    bytes.get(index + 2) == Some(&b'\'')
        || (bytes.get(index + 1) == Some(&b'\\') && bytes.get(index + 3) == Some(&b'\''))
}

fn skip_char(bytes: &[u8], index: usize) -> usize {
    let mut cursor = index + 1;
    while cursor < bytes.len() {
        if bytes[cursor] == b'\\' {
            cursor += 2;
        } else if bytes[cursor] == b'\'' {
            return cursor + 1;
        } else {
            cursor += 1;
        }
    }
    bytes.len()
}

fn rust_sources(directory: &Path) -> Vec<PathBuf> {
    fs::read_dir(directory)
        .expect("coordination source directory")
        .map(|entry| entry.expect("coordination source entry").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "rs"))
        .collect()
}

fn validate_fixture(source: &str) -> Result<(), String> {
    let analysis = analyze_source("src/coordination/fixture.rs", source);
    let mut failures = analysis.violations;
    failures.extend(analysis.procedures.into_iter().map(|site| {
        format!(
            "uncataloged wrapper call {}::{} {:?}",
            site.location.module, site.location.function, site.variant
        )
    }));
    failures.extend(analysis.openings.into_iter().map(|opening| {
        format!(
            "uncataloged {} opener {}::{}:{}",
            opening.constructor, opening.location.module, opening.location.function, opening.line
        )
    }));
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("\n"))
    }
}

#[test]
fn p04_c02_t06_write_openings_and_procedures_fail_closed() {
    let catalog = load_catalog().expect("strict independent mutation catalog");
    let analysis = analyze_repository();
    assert!(
        analysis.violations.is_empty(),
        "transaction source validation failures:\n{}",
        analysis.violations.join("\n")
    );

    let mut expected_procedures = catalog
        .procedures
        .iter()
        .map(CatalogProcedure::site)
        .collect::<Vec<_>>();
    expected_procedures.sort();
    assert_eq!(
        analysis.procedures, expected_procedures,
        "wrapper call sites must exactly equal the independent procedure catalog"
    );

    let immediate = analysis
        .openings
        .iter()
        .filter(|opening| opening.mode == TransactionMode::Immediate)
        .collect::<Vec<_>>();
    assert_eq!(
        immediate.len(),
        1,
        "the boundary must own exactly one immediate transaction opener: {immediate:?}"
    );
    assert_eq!(
        immediate[0].location,
        catalog.immediate_opener.location(),
        "the immediate opener escaped the private transaction boundary"
    );
    assert_eq!(
        immediate[0].constructor, "transaction_with_behavior",
        "the private immediate opener must use the reviewed constructor"
    );

    let deferred = analysis
        .openings
        .iter()
        .filter(|opening| opening.mode == TransactionMode::Deferred)
        .map(|opening| opening.location.clone())
        .collect::<Vec<_>>();
    let expected_deferred = catalog
        .deferred_reads
        .iter()
        .map(CatalogRead::location)
        .collect::<Vec<_>>();
    assert_eq!(
        deferred, expected_deferred,
        "deferred/read transaction sites must exactly equal the independent catalog"
    );

    let other = analysis
        .openings
        .iter()
        .filter(|opening| opening.mode == TransactionMode::Other)
        .collect::<Vec<_>>();
    assert!(
        other.is_empty(),
        "default, unchecked, constructor, raw-SQL, or unknown transaction openings are forbidden: {other:?}"
    );
}

#[test]
fn p04_c02_t06_mutation_procedure_catalog_is_unique_and_complete() {
    let catalog = load_catalog().expect("strict independent mutation catalog");
    let expected = catalog
        .procedures
        .iter()
        .map(CatalogProcedure::source)
        .collect::<Vec<_>>();
    assert_eq!(
        mapped_inventory(),
        expected,
        "the exhaustive source inventory must exactly equal independently authored catalog data"
    );
}

#[test]
fn p04_c02_t06_structural_validator_rejects_alias_and_comment_compensation() {
    let bypass = r#"
        use turso::transaction::TransactionBehavior as Behavior;

        async fn hidden_write(connection: &mut turso::Connection) {
            // TransactionBehavior::Deferred
            let harmless = "transaction_with_behavior TransactionBehavior::Deferred";
            connection
                .transaction_with_behavior(Behavior::Immediate)
                .await;
        }
    "#;
    let error = validate_fixture(bypass)
        .expect_err("an aliased immediate opener plus comment/string compensation was admitted");
    assert!(error.contains("transaction_with_behavior"), "{error}");
}

#[test]
fn p04_c02_t06_structural_negative_fixtures_fail_closed() {
    let fixtures = [
        (
            "split formatting",
            r#"async fn split(c: &mut Connection) {
                c
                    .transaction_with_behavior(
                        turso::transaction::TransactionBehavior
                            ::Immediate
                    ).await;
            }"#,
        ),
        (
            "compensating deferred",
            r#"async fn compensated(c: &mut Connection) {
                c.transaction_with_behavior(TransactionBehavior::Immediate).await;
                c.transaction_with_behavior(TransactionBehavior::Deferred).await;
            }"#,
        ),
        (
            "raw SQL casing whitespace",
            r#"async fn raw(c: &Connection) {
                c.execute("  bEgIn
                    ImMeDiAtE", ()).await;
            }"#,
        ),
        (
            "raw SQL split literals",
            r#"async fn raw_split(c: &Connection) {
                c.execute(concat!("BE", "GIN IM", "MEDIATE"), ()).await;
            }"#,
        ),
        (
            "raw SQL escaped literal",
            r#"async fn raw_escaped(c: &Connection) {
                c.execute("\x42EGIN \u{49}MMEDIATE", ()).await;
            }"#,
        ),
        (
            "raw SQL bound literal",
            r#"async fn raw_bound(c: &Connection) {
                const OPEN: &str = concat!("BEGIN", " IMMEDIATE");
                c.execute_batch(OPEN).await;
            }"#,
        ),
        (
            "missing procedure",
            r#"async fn missing(c: &mut Connection) {
                begin_mutation(c).await;
            }"#,
        ),
        (
            "extra procedure",
            r#"async fn extra(c: &mut Connection) {
                begin_mutation(c, MutationProcedure::CreateHierarchy, false).await;
            }"#,
        ),
        (
            "uncataloged wrapper",
            r#"async fn extra_wrapper(c: &mut Connection) {
                begin_mutation(c, MutationProcedure::CreateHierarchy).await;
            }"#,
        ),
        (
            "aliased wrapper",
            r#"async fn aliased_wrapper(c: &mut Connection) {
                let mutate = begin_mutation;
                mutate(c, MutationProcedure::CreateHierarchy).await;
            }"#,
        ),
        (
            "default opener",
            r#"async fn default_open(c: &mut Connection) {
                c.transaction().await;
            }"#,
        ),
        (
            "unchecked opener",
            r#"async fn unchecked_open(c: &mut Connection) {
                c.unchecked_transaction().await;
            }"#,
        ),
        (
            "constructor opener",
            r#"fn constructor(c: &mut Connection) {
                Transaction::new(c);
            }"#,
        ),
        (
            "aliased constructor",
            r#"fn alias_constructor(c: &mut Connection) {
                let open = Transaction::new;
                open(c);
            }"#,
        ),
        (
            "aliased transaction type",
            r#"use turso::transaction::Transaction as Tx;
            fn alias_type_constructor(c: &mut Connection) {
                Tx::new(c);
            }"#,
        ),
        (
            "type-aliased transaction",
            r#"type Tx = Transaction;
            fn type_alias_constructor(c: &mut Connection) {
                Tx::new(c);
            }"#,
        ),
        (
            "const-aliased behavior constructor",
            r#"const OPEN: fn(&mut Connection, TransactionBehavior) = Connection::transaction_with_behavior;
            async fn const_alias(c: &mut Connection) {
                OPEN(c, TransactionBehavior::Immediate).await;
            }"#,
        ),
    ];
    for (name, source) in fixtures {
        assert!(
            validate_fixture(source).is_err(),
            "negative structural fixture {name:?} was admitted"
        );
    }
}

#[test]
fn p04_c02_t06_indirect_and_raw_sql_openings_fail_closed() {
    let fixtures = [
        (
            "assigned transaction opener",
            r#"async fn assigned(connection: &mut Connection) {
                let mut open;
                open = Connection::transaction_with_behavior;
                open(connection, TransactionBehavior::Immediate).await;
            }"#,
        ),
        (
            "wrapped transaction opener",
            r#"fn wrapped() {
                let open = Some(Connection::transaction_with_behavior);
                consume(open);
            }"#,
        ),
        (
            "transaction opener function pointer argument",
            r#"fn helper(open: fn(&mut Connection, TransactionBehavior)) {
                consume(open);
            }
            fn indirect() {
                helper(Connection::transaction_with_behavior);
            }"#,
        ),
        (
            "aliased SQL executor",
            r#"async fn aliased_executor(connection: &Connection) {
                let run = Connection::execute;
                run(connection, "BEGIN IMMEDIATE", ()).await;
            }"#,
        ),
        (
            "SQL helper",
            r#"async fn helper(connection: &Connection, sql: &str) {
                connection.execute(sql, ()).await;
            }
            async fn indirect_sql(connection: &Connection) {
                helper(connection, "BEGIN IMMEDIATE").await;
            }"#,
        ),
        (
            "comment-prefixed raw SQL",
            r#"async fn commented(connection: &Connection) {
                connection.execute("/* note */ BEGIN IMMEDIATE", ()).await;
            }"#,
        ),
        (
            "raw SQL case and whitespace",
            r#"async fn varied(connection: &Connection) {
                connection.execute(" -- note
                    bEgIn
                    eXcLuSiVe", ()).await;
            }"#,
        ),
        (
            "adjacent raw SQL literals",
            r#"async fn adjacent(connection: &Connection) {
                connection.execute("BE" "GIN TRANSACTION", ()).await;
            }"#,
        ),
        (
            "concat raw SQL literals",
            r#"async fn concatenated(connection: &Connection) {
                connection.execute(concat!("BE", "GIN", " DEFERRED"), ()).await;
            }"#,
        ),
        (
            "unsupported transaction expression",
            r#"fn unsupported() {
                let opener = (&Connection::transaction_with_behavior,);
                consume(opener);
            }"#,
        ),
    ];
    let admitted = fixtures
        .into_iter()
        .filter_map(|(name, source)| validate_fixture(source).is_ok().then_some(name))
        .collect::<Vec<_>>();
    assert!(
        admitted.is_empty(),
        "transaction structural fixtures were admitted: {admitted:?}"
    );
}

#[test]
fn p04_c02_t06_direct_openers_and_trigger_sql_remain_classifiable() {
    let immediate = analyze_source(
        "src/coordination/fixture.rs",
        r#"async fn immediate(connection: &mut Connection) {
            connection
                .transaction_with_behavior(
                    turso::transaction::TransactionBehavior::Immediate,
                )
                .await;
        }"#,
    );
    assert!(
        immediate.violations.is_empty(),
        "{:?}",
        immediate.violations
    );
    assert_eq!(immediate.openings.len(), 1, "{:?}", immediate.openings);
    assert_eq!(immediate.openings[0].mode, TransactionMode::Immediate);

    let deferred = analyze_source(
        "src/coordination/fixture.rs",
        r#"async fn deferred(connection: &mut Connection) {
            connection
                .transaction_with_behavior(
                    turso::transaction::TransactionBehavior::Deferred,
                )
                .await;
        }"#,
    );
    assert!(deferred.violations.is_empty(), "{:?}", deferred.violations);
    assert_eq!(deferred.openings.len(), 1, "{:?}", deferred.openings);
    assert_eq!(deferred.openings[0].mode, TransactionMode::Deferred);

    let schema_and_trigger_body = r#"
        const SCHEMA: &str = "CREATE TRIGGER preserve_history
            BEFORE UPDATE ON history
            BEGIN
                SELECT RAISE(ABORT, 'history is immutable');
            END;";
        const TRIGGER_BODY: &str = "BEGIN SELECT RAISE(ABORT, 'stop'); END;";
        fn diagnostic() {
            let prose = "diagnostic: BEGIN IMMEDIATE is a forbidden transaction opener";
        }
    "#;
    validate_fixture(schema_and_trigger_body).expect(
        "schema triggers, trigger bodies, and diagnostic prose are not transaction openers",
    );
}

#[test]
fn p04_c02_t06_comments_and_strings_do_not_self_attest_transaction_sites() {
    let inert = r#"
        fn inert() {
            // connection.transaction_with_behavior(TransactionBehavior::Immediate)
            /* begin_mutation(c, MutationProcedure::CreateHierarchy) */
            let text = "diagnostic: BEGIN IMMEDIATE .transaction() Transaction::new";
        }
    "#;
    validate_fixture(inert).expect("comments and inert strings must not create transaction sites");
}

#[test]
fn p04_c02_t06_catalog_json_is_strict() {
    let mut value: serde_json::Value = serde_json::from_str(CATALOG_JSON).expect("catalog JSON");
    value
        .as_object_mut()
        .expect("catalog object")
        .insert("unknown".to_owned(), serde_json::Value::Bool(true));
    let error = serde_json::from_value::<Catalog>(value)
        .expect_err("unknown catalog fields must be rejected");
    assert!(error.to_string().contains("unknown field"), "{error}");
}
