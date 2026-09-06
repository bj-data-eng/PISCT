//! Exact typed agent operations. Domain owners retain authority.

use crate::{guidance, mutation::MutationHandle};
use pisct_core::{ACTIVE_HOST_CAPABILITY_IDS, CoreHandle, HostCapabilityId};
use pisct_ledger::LedgerHandle;
use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::Deserialize;
use std::borrow::Cow;

pub(crate) mod action;
pub(crate) mod budget;
pub(crate) mod error;
pub(crate) mod inspect;
mod ledger;
mod plan;
mod purge;
pub(crate) mod recovery;
mod recovery_routes;
mod registry;
mod repository;
pub(crate) mod workspaces;

#[cfg(test)]
mod tests;

use error::ToolFailure;

#[derive(Clone)]
pub(crate) struct ToolHost {
    core: CoreHandle,
    ledger: LedgerHandle,
    mutations: MutationHandle,
}
impl ToolHost {
    pub(crate) const fn new(
        core: CoreHandle,
        ledger: LedgerHandle,
        mutations: MutationHandle,
    ) -> Self {
        Self {
            core,
            ledger,
            mutations,
        }
    }
}

/// Keep the closed tagged union and explicitly satisfy MCP's object-root requirement.
#[derive(Debug, Deserialize)]
#[serde(transparent)]
struct ObjectInput<T>(T);
impl<T: JsonSchema> JsonSchema for ObjectInput<T> {
    fn schema_name() -> Cow<'static, str> {
        format!("ObjectInput_{}", T::schema_name()).into()
    }
    fn schema_id() -> Cow<'static, str> {
        format!("{}::ObjectInput<{}>", module_path!(), T::schema_id()).into()
    }
    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let mut schema = T::json_schema(generator);
        schema
            .as_object_mut()
            .expect("closed union schema is an object")
            .insert("type".to_owned(), "object".into());
        schema
    }
}

const REGISTRIES: &[(&[&str], &[HostCapabilityId])] = &[
    (inspect::Input::OPERATIONS, inspect::Input::CAPABILITIES),
    (plan::PlanInput::OPERATIONS, plan::PlanInput::CAPABILITIES),
    (
        action::ActionInput::OPERATIONS,
        action::ActionInput::CAPABILITIES,
    ),
    (
        ledger::LedgerInput::OPERATIONS,
        ledger::LedgerInput::CAPABILITIES,
    ),
    (
        repository::RepositoryInput::OPERATIONS,
        repository::RepositoryInput::CAPABILITIES,
    ),
    (
        purge::PurgeInput::OPERATIONS,
        purge::PurgeInput::CAPABILITIES,
    ),
];

const fn registry_closed() -> bool {
    let mut r = 0;
    while r < REGISTRIES.len() {
        let (names, capabilities) = REGISTRIES[r];
        let mut i = 0;
        while i < names.len() {
            let bytes = names[i].as_bytes();
            if bytes.is_empty() {
                return false;
            }
            let mut k = 0;
            while k < bytes.len() {
                if !bytes[k].is_ascii_lowercase() && bytes[k] != b'_' {
                    return false;
                }
                k += 1;
            }
            let mut j = 0;
            while j < i {
                if equal(names[i].as_bytes(), names[j].as_bytes()) {
                    return false;
                }
                j += 1;
            }
            i += 1;
        }
        i = 0;
        while i < capabilities.len() {
            if !contains(ACTIVE_HOST_CAPABILITY_IDS, capabilities[i]) {
                return false;
            }
            i += 1;
        }
        r += 1;
    }
    let mut i = 0;
    while i < ACTIVE_HOST_CAPABILITY_IDS.len() {
        if !contains(
            action::ActionInput::CAPABILITIES,
            ACTIVE_HOST_CAPABILITY_IDS[i],
        ) {
            return false;
        }
        i += 1;
    }
    true
}
const fn contains(values: &[HostCapabilityId], needle: HostCapabilityId) -> bool {
    let mut i = 0;
    while i < values.len() {
        if values[i] as u8 == needle as u8 {
            return true;
        }
        i += 1;
    }
    false
}
const fn equal(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}
const _: () = assert!(registry_closed());
pub(crate) fn validate_registries() -> Result<(), &'static str> {
    if !registry_closed() {
        return Err("host operations do not cover the active core capabilities");
    }
    guidance::validate()
}

use action::Action;
use inspect::Inspect;
use ledger::Ledger;
use plan::Plan;
use purge::Purge;
use repository::Repository;
pisct_mcp::tool_catalog! {
    pub(crate) catalog PisctCatalog for ToolHost { Action, Inspect, Plan, Ledger, Repository, Purge }
}
