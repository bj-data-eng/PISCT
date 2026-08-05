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
