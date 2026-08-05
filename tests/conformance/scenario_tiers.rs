use std::{
    collections::{BTreeMap, btree_map::Entry},
    path::Path,
};

use super::{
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
        Self::validate(entries)
    }

    fn validate(entries: Vec<RegistryEntry>) -> Result<Self, String> {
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
        Ok(Self {
            entries: indexed.into_values().collect(),
        })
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
