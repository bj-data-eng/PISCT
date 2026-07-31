use std::{
    collections::{BTreeMap, BTreeSet, btree_map::Entry},
    path::Path,
};

use super::{
    operation_catalog::catalog_scenario_ids,
    scenario_loader::{discover_scenario_files, load_scenario_file},
    scenario_model::Tier,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RunnerTier {
    Fast,
    Comprehensive,
    Stress,
}

impl RunnerTier {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Comprehensive => "comprehensive",
            Self::Stress => "stress",
        }
    }

    const fn admits(self, minimum_tier: Tier) -> bool {
        match self {
            Self::Fast => matches!(minimum_tier, Tier::Fast),
            Self::Comprehensive => {
                matches!(minimum_tier, Tier::Fast | Tier::Comprehensive)
            }
            Self::Stress => matches!(minimum_tier, Tier::Stress),
        }
    }

    pub(crate) const fn cargo_arguments(self) -> &'static str {
        match self {
            Self::Fast => "fast -- --exact --nocapture",
            Self::Comprehensive => "comprehensive -- --ignored --exact --nocapture",
            Self::Stress => "stress -- --ignored --exact --nocapture",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScenarioAuthority {
    Declarative,
    ImperativeOverlay,
}

impl ScenarioAuthority {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Declarative => "declarative",
            Self::ImperativeOverlay => "imperative-overlay",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ImperativeScenario {
    pub(crate) id: &'static str,
    pub(crate) minimum_tier: Tier,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RegistryEntry {
    pub(crate) id: String,
    pub(crate) minimum_tier: Tier,
    pub(crate) authority: ScenarioAuthority,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ScenarioRegistry {
    entries: Vec<RegistryEntry>,
}

impl ScenarioRegistry {
    pub(crate) fn checked_in(imperative: &[ImperativeScenario]) -> Result<Self, String> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/conformance/scenario_cases/schema-v1");
        let paths = discover_scenario_files(&root).map_err(|error| error.to_string())?;
        if !paths.windows(2).all(|pair| pair[0] < pair[1]) {
            return Err("checked-in scenario discovery is not strictly sorted".to_owned());
        }
        let mut entries = Vec::with_capacity(paths.len() + imperative.len());
        for path in paths {
            let scenario = load_scenario_file(&path).map_err(|error| error.to_string())?;
            entries.push(RegistryEntry {
                id: scenario.document().id().to_owned(),
                minimum_tier: scenario.document().tier(),
                authority: ScenarioAuthority::Declarative,
            });
        }
        entries.extend(imperative.iter().map(|scenario| RegistryEntry {
            id: scenario.id.to_owned(),
            minimum_tier: scenario.minimum_tier,
            authority: ScenarioAuthority::ImperativeOverlay,
        }));
        Self::validate(entries, &catalog_scenario_ids()?)
    }

    pub(crate) fn validate(
        entries: Vec<RegistryEntry>,
        catalog_scenario_ids: &BTreeSet<String>,
    ) -> Result<Self, String> {
        let mut indexed = BTreeMap::new();
        for entry in entries {
            validate_id(&entry.id)?;
            match indexed.entry(entry.id.clone()) {
                Entry::Vacant(slot) => {
                    slot.insert(entry);
                }
                Entry::Occupied(_) => {
                    return Err(format!("duplicate scenario ID {:?}", entry.id));
                }
            }
        }
        let declared = indexed
            .values()
            .filter(|entry| entry.authority == ScenarioAuthority::Declarative)
            .map(|entry| entry.id.clone())
            .collect::<BTreeSet<_>>();
        let omitted = catalog_scenario_ids
            .difference(&declared)
            .cloned()
            .collect::<Vec<_>>();
        let unlinked = declared
            .difference(catalog_scenario_ids)
            .cloned()
            .collect::<Vec<_>>();
        if !omitted.is_empty() || !unlinked.is_empty() {
            return Err(format!(
                "scenario registry/catalog asymmetry: omitted={omitted:?} unlinked={unlinked:?}"
            ));
        }
        Ok(Self {
            entries: indexed.into_values().collect(),
        })
    }

    pub(crate) fn report(&self) -> String {
        let declarative = self
            .entries
            .iter()
            .filter(|entry| entry.authority == ScenarioAuthority::Declarative)
            .count();
        let rendered = self
            .entries
            .iter()
            .map(|entry| {
                format!(
                    "{}:{}:{}",
                    entry.id,
                    entry.minimum_tier.as_str(),
                    entry.authority.as_str()
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "SCENARIO_REGISTRY_VALIDATED total={} declarative={} imperative_overlays={} entries={rendered}",
            self.entries.len(),
            declarative,
            self.entries.len() - declarative,
        )
    }

    pub(crate) fn select(
        &self,
        runner: RunnerTier,
        selected_id: Option<&str>,
    ) -> Result<Vec<&RegistryEntry>, String> {
        let eligible = self
            .entries
            .iter()
            .filter(|entry| runner.admits(entry.minimum_tier))
            .collect::<Vec<_>>();
        let Some(selected_id) = selected_id else {
            return Ok(eligible);
        };
        let selected = self
            .entries
            .iter()
            .find(|entry| entry.id == selected_id)
            .ok_or_else(|| {
                format!(
                    "unknown scenario {selected_id:?}; runner={} eligible={:?}",
                    runner.as_str(),
                    eligible
                        .iter()
                        .map(|entry| entry.id.as_str())
                        .collect::<Vec<_>>()
                )
            })?;
        if !runner.admits(selected.minimum_tier) {
            return Err(format!(
                "scenario {selected_id:?} has minimum tier {} and is not a member of runner {}; eligible={:?}",
                selected.minimum_tier.as_str(),
                runner.as_str(),
                eligible
                    .iter()
                    .map(|entry| entry.id.as_str())
                    .collect::<Vec<_>>()
            ));
        }
        Ok(vec![selected])
    }
}

fn validate_id(id: &str) -> Result<(), String> {
    if !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    {
        Ok(())
    } else {
        Err(format!(
            "scenario ID {id:?} is not normalized lowercase-kebab"
        ))
    }
}

pub(crate) fn exact_filter(runner: RunnerTier, scenario_id: &str) -> String {
    format!(
        "SURGEIST_CONFORMANCE_SCENARIO={scenario_id} cargo test --offline --locked --test \
mcp_conformance {}",
        runner.cargo_arguments()
    )
}

pub(crate) fn validate_mandatory_tier(
    row: &str,
    minimum_tier: Tier,
    evidence_tiers: &[Tier],
) -> Result<(), String> {
    if minimum_tier == Tier::Stress {
        return Err(format!(
            "{row} declares stress as a mandatory minimum tier; stress evidence is supplementary only"
        ));
    }
    if evidence_tiers.is_empty() {
        return Err(format!("{row} has no mandatory tier evidence"));
    }
    if evidence_tiers
        .iter()
        .copied()
        .any(|tier| tier <= minimum_tier)
    {
        Ok(())
    } else {
        Err(format!(
            "{row} has expensive-only evidence for mandatory {} membership",
            minimum_tier.as_str()
        ))
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::{BTreeMap, BTreeSet},
        path::Path,
    };

    use serde_json::json;

    use super::*;
    use crate::conformance::{scenario_loader::parse_scenario_bytes, scenario_model::Tier};

    fn entry(id: &str, minimum_tier: Tier, authority: ScenarioAuthority) -> RegistryEntry {
        RegistryEntry {
            id: id.to_owned(),
            minimum_tier,
            authority,
        }
    }

    fn catalog_ids() -> BTreeSet<String> {
        ["alpha", "beta"].into_iter().map(str::to_owned).collect()
    }

    fn top_level_functions<'a>(sources: &[&'a str]) -> BTreeMap<&'a str, String> {
        let mut functions = BTreeMap::new();
        for source in sources {
            let lines = source.lines().collect::<Vec<_>>();
            let starts = lines
                .iter()
                .enumerate()
                .filter_map(|(index, line)| {
                    if line.starts_with(char::is_whitespace) {
                        return None;
                    }
                    let signature = line
                        .strip_prefix("fn ")
                        .or_else(|| line.strip_prefix("pub(crate) fn "))
                        .or_else(|| line.strip_prefix("pub(super) fn "))?;
                    let name = signature.split_once('(')?.0;
                    Some((index, name))
                })
                .collect::<Vec<_>>();
            for (offset, (start, name)) in starts.iter().enumerate() {
                let end = starts
                    .get(offset + 1)
                    .map_or(lines.len(), |(next, _)| *next);
                let body = lines[*start..end].join("\n");
                assert!(
                    functions.insert(*name, body).is_none(),
                    "duplicate top-level function name {name:?} in architecture sources"
                );
            }
        }
        functions
    }

    fn integration_calls(source: &str) -> BTreeSet<&str> {
        source
            .lines()
            .filter_map(|line| {
                line.trim()
                    .strip_prefix("conformance::")
                    .and_then(|tail| tail.split_once('('))
                    .map(|(name, _)| name)
            })
            .collect()
    }

    fn reaches_raw_executor(
        function: &str,
        functions: &BTreeMap<&str, String>,
        visited: &mut BTreeSet<String>,
    ) -> bool {
        if !visited.insert(function.to_owned()) {
            return false;
        }
        let Some(body) = functions.get(function) else {
            return false;
        };
        if [
            "LifecycleScenario::new(",
            "McpProcess::spawn(",
            "run_checked_in_scenario_by_id(",
            "run_checked_in_scenario_reversing_parallel_for_test(",
            "run_failing_validated_scenario_for_test(",
        ]
        .into_iter()
        .any(|sink| body.contains(sink))
        {
            return true;
        }
        functions.keys().copied().any(|callee| {
            body.contains(&format!("{callee}(")) && reaches_raw_executor(callee, functions, visited)
        })
    }

    #[test]
    fn p04_c02_t08_omitted_scenario_fails_registry_validation() {
        let error = ScenarioRegistry::validate(
            vec![entry("alpha", Tier::Fast, ScenarioAuthority::Declarative)],
            &catalog_ids(),
        )
        .expect_err("an omitted catalog scenario was accepted");
        assert!(error.contains("omitted"), "unexpected diagnostic: {error}");
    }

    #[test]
    fn p04_c02_t08_duplicate_scenario_fails_registry_validation() {
        let error = ScenarioRegistry::validate(
            vec![
                entry("alpha", Tier::Fast, ScenarioAuthority::Declarative),
                entry("alpha", Tier::Fast, ScenarioAuthority::Declarative),
                entry("beta", Tier::Fast, ScenarioAuthority::Declarative),
            ],
            &catalog_ids(),
        )
        .expect_err("a duplicate scenario was accepted");
        assert!(
            error.contains("duplicate"),
            "unexpected diagnostic: {error}"
        );
    }

    #[test]
    fn p04_c02_t08_invalid_minimum_tier_is_rejected_before_execution() {
        let mut document: serde_json::Value =
            serde_json::from_str(include_str!("scenario_cases/schema-v1/valid-minimal.json"))
                .expect("valid minimum-tier fixture");
        document["id"] = json!("invalid-minimum-tier");
        document["tier"] = json!("overnight");
        let bytes = serde_json::to_vec(&document).expect("serialize invalid tier fixture");
        let error = parse_scenario_bytes(Path::new("p04-c02-t08-invalid-tier.json"), &bytes)
            .expect_err("invalid minimum tier was admitted")
            .to_string();
        assert!(error.contains("unknown variant `overnight`"), "{error}");
    }

    #[test]
    fn p04_c02_t08_expensive_only_evidence_cannot_satisfy_mandatory_row() {
        let error = validate_mandatory_tier("coordinator_status", Tier::Fast, &[Tier::Stress])
            .expect_err("stress-only evidence satisfied a mandatory fast row");
        assert!(
            error.contains("expensive-only"),
            "unexpected diagnostic: {error}"
        );
        assert!(
            validate_mandatory_tier(
                "future-comprehensive-row",
                Tier::Comprehensive,
                &[Tier::Stress],
            )
            .is_err(),
            "stress-only evidence satisfied a mandatory comprehensive row"
        );
    }

    #[test]
    fn p04_c02_t08_registry_report_and_membership_are_sorted() {
        let registry = ScenarioRegistry::validate(
            vec![
                entry("beta", Tier::Fast, ScenarioAuthority::Declarative),
                entry(
                    "overlay",
                    Tier::Stress,
                    ScenarioAuthority::ImperativeOverlay,
                ),
                entry("alpha", Tier::Fast, ScenarioAuthority::Declarative),
            ],
            &catalog_ids(),
        )
        .expect("equivalent unsorted discovery input validates");
        assert_eq!(
            registry.report(),
            "SCENARIO_REGISTRY_VALIDATED total=3 declarative=2 imperative_overlays=1 \
entries=alpha:fast:declarative,beta:fast:declarative,overlay:stress:imperative-overlay"
        );
        assert_eq!(
            registry
                .select(RunnerTier::Comprehensive, None)
                .expect("comprehensive membership")
                .iter()
                .map(|entry| entry.id.as_str())
                .collect::<Vec<_>>(),
            ["alpha", "beta"]
        );
    }

    #[test]
    fn p04_c02_t08_named_runners_cannot_bypass_foundation_validation() {
        let source = include_str!("scenarios.rs");
        for runner in ["run_fast", "run_comprehensive", "run_stress"] {
            let signature = format!("pub(crate) fn {runner}()");
            let start = source.find(&signature).expect("named runner source");
            let body = &source[start..];
            let end = body.find("\n}\n").expect("named runner closing brace");
            assert!(
                body[..end].contains("run_named_tier("),
                "{runner} bypasses the shared registry/catalog foundation"
            );
        }
    }

    #[test]
    fn p04_c02_t08_integration_execution_exposes_only_named_tier_dispatchers() {
        let scenarios_source = include_str!("scenarios.rs");
        let exported_execution_runners = scenarios_source
            .lines()
            .filter_map(|line| {
                line.trim_start()
                    .strip_prefix("pub(crate) fn ")
                    .and_then(|tail| tail.split_once('('))
                    .map(|(name, _)| name)
                    .filter(|name| name.starts_with("run_"))
            })
            .collect::<Vec<_>>();
        assert_eq!(
            exported_execution_runners,
            ["run_fast", "run_comprehensive", "run_stress"],
            "scenario execution outside the named validated tier dispatchers is exported"
        );

        let conformance_module_source = include_str!("mod.rs");
        assert!(
            !conformance_module_source.contains("pub(crate) use scenario_runner"),
            "the raw declarative scenario executor is re-exported to integration tests"
        );

        let integration_source = include_str!("../mcp_conformance.rs");
        let integration_calls = integration_source
            .lines()
            .filter_map(|line| {
                line.trim()
                    .strip_prefix("conformance::")
                    .and_then(|tail| tail.split_once('('))
                    .map(|(name, _)| name)
            })
            .collect::<Vec<_>>();
        assert_eq!(
            integration_calls,
            [
                "run_fast",
                "test_checked_in_scenarios",
                "validate_t05_stateful_decision_catalog",
                "run_comprehensive",
                "run_stress",
            ],
            "the frozen integration entrypoint inventory changed"
        );
        for runner in exported_execution_runners {
            assert_eq!(
                integration_source
                    .matches(&format!("conformance::{runner}();"))
                    .count(),
                1,
                "named tier dispatcher {runner} does not have exactly one integration entrypoint"
            );
        }
        for forbidden in [
            "run_legacy_",
            "run_imperative_overlay",
            "run_checked_in_scenario_by_id",
        ] {
            assert!(
                !integration_source.contains(forbidden),
                "integration tests directly expose scenario executor {forbidden}"
            );
        }
        assert!(
            !conformance_module_source.contains("pub(crate) use operation_catalog"),
            "operation-catalog probes are re-exported to integration tests"
        );
    }

    #[test]
    fn p04_c02_t08_transitive_integration_execution_requires_named_dispatcher() {
        let functions = top_level_functions(&[
            include_str!("mod.rs"),
            include_str!("scenario_loader.rs"),
            include_str!("scenario_runner.rs"),
            include_str!("operation_catalog.rs"),
            include_str!("scenarios.rs"),
        ]);
        let integration_source = include_str!("../mcp_conformance.rs");
        let named_dispatchers = BTreeSet::from(["run_fast", "run_comprehensive", "run_stress"]);
        let entrypoints = integration_calls(integration_source);
        let unresolved = entrypoints
            .iter()
            .copied()
            .filter(|entrypoint| !functions.contains_key(entrypoint))
            .collect::<Vec<_>>();
        assert!(
            unresolved.is_empty(),
            "integration entrypoints are absent from the transitive architecture closure: {unresolved:?}"
        );
        let bypasses = entrypoints
            .into_iter()
            .filter(|entrypoint| !named_dispatchers.contains(entrypoint))
            .filter(|entrypoint| reaches_raw_executor(entrypoint, &functions, &mut BTreeSet::new()))
            .collect::<Vec<_>>();
        assert!(
            bypasses.is_empty(),
            "integration entrypoints transitively execute scenarios outside a named validated tier dispatcher: {bypasses:?}"
        );
    }

    #[test]
    fn p04_c02_t08_default_gate_has_no_direct_checked_in_scenario_entrypoint() {
        let integration_source = include_str!("../mcp_conformance.rs");
        assert!(
            !integration_source.contains("p04_c02_t03_checked_in_scenarios_execute"),
            "the ordinary all-targets gate retains a direct checked-in scenario target"
        );

        let runner_source = include_str!("scenario_runner.rs");
        assert!(
            !runner_source.contains("pub(crate) fn run_t03_checked_in_scenarios"),
            "checked-in scenario execution can bypass the validated tier dispatcher"
        );
    }

    #[test]
    fn p04_c02_t08_single_id_filter_has_no_direct_t03_entrypoint() {
        let integration_source = include_str!("../mcp_conformance.rs");
        assert!(
            !integration_source.contains("p04_c02_t03_run_one_scenario"),
            "the direct T03 single-ID target bypasses registry and catalog validation"
        );

        let runner_source = include_str!("scenario_runner.rs");
        assert!(
            !runner_source.contains("pub(crate) fn run_t03_selected_scenario"),
            "single-ID selection can bypass the validated tier dispatcher"
        );
        assert!(
            !runner_source.contains("std::env::var(\"SURGEIST_CONFORMANCE_SCENARIO\")"),
            "the raw scenario runner still owns a bypassing filter path"
        );
    }

    #[test]
    fn p04_c02_t08_documented_filters_match_named_runners_and_retire_stale_text() {
        let documentation =
            include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/conformance.md"));
        for command in [
            "SURGEIST_CONFORMANCE_SCENARIO=public-operation-contract cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture",
            "SURGEIST_CONFORMANCE_SCENARIO=legacy-comprehensive-observability cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture",
            "SURGEIST_CONFORMANCE_SCENARIO=legacy-stress-seventeen-processes cargo test --offline --locked --test mcp_conformance stress -- --ignored --exact --nocapture",
        ] {
            assert!(
                documentation.contains(command),
                "missing exact filter: {command}"
            );
        }
        for stale in ["SURGEIST_CONFORMANCE_CASE", "p04_c02_t03_run_one_scenario"] {
            assert!(
                !documentation.contains(stale),
                "stale conformance command remains: {stale}"
            );
        }
    }
}
