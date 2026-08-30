use std::future::Future;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::ToolContext;

/// Static behavioral hints advertised for a tool.
///
/// MCP treats these hints as non-authoritative. They describe effects; they do
/// not grant the caller a capability and are not a substitute for host-side
/// authorization.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ToolPolicy {
    read_only: bool,
    destructive: bool,
    idempotent: bool,
    open_world: bool,
}

impl ToolPolicy {
    /// A read-only tool using MCP's default open-world assumption.
    pub const READ_ONLY: Self = Self {
        read_only: true,
        destructive: false,
        idempotent: true,
        open_world: true,
    };

    /// A mutating tool using MCP's conservative default hints.
    pub const MUTATING: Self = Self {
        read_only: false,
        destructive: true,
        idempotent: false,
        open_world: true,
    };

    /// Marks this policy as read-only.
    #[must_use]
    pub const fn read_only(mut self) -> Self {
        self.read_only = true;
        self.destructive = false;
        self
    }

    /// Marks this policy as mutating without changing its other hints.
    #[must_use]
    pub const fn mutating(mut self) -> Self {
        self.read_only = false;
        self
    }

    /// Marks a mutating operation as potentially destructive.
    ///
    /// Applying this to a read-only policy is contradictory and is rejected by
    /// [`crate::tool_catalog!`].
    #[must_use]
    pub const fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }

    /// Marks a mutating operation as non-destructive.
    #[must_use]
    pub const fn non_destructive(mut self) -> Self {
        self.destructive = false;
        self
    }

    /// Marks a mutating operation as idempotent.
    #[must_use]
    pub const fn idempotent(mut self) -> Self {
        self.idempotent = true;
        self
    }

    /// Marks a mutating operation as non-idempotent.
    #[must_use]
    pub const fn non_idempotent(mut self) -> Self {
        self.idempotent = false;
        self
    }

    /// Marks a tool as interacting with an open world of external entities.
    #[must_use]
    pub const fn open_world(mut self) -> Self {
        self.open_world = true;
        self
    }

    /// Marks a tool's domain of interaction as closed.
    #[must_use]
    pub const fn closed_world(mut self) -> Self {
        self.open_world = false;
        self
    }

    /// Returns whether the tool is declared read-only.
    #[must_use]
    pub const fn is_read_only(self) -> bool {
        self.read_only
    }

    /// Returns whether the tool may perform destructive updates.
    #[must_use]
    pub const fn is_destructive(self) -> bool {
        self.destructive
    }

    /// Returns whether repeating a mutating call has no additional effect.
    #[must_use]
    pub const fn is_idempotent(self) -> bool {
        self.idempotent
    }

    /// Returns whether the tool may interact with external entities.
    #[must_use]
    pub const fn is_open_world(self) -> bool {
        self.open_world
    }

    pub(crate) const fn is_consistent(self) -> bool {
        !(self.read_only && self.destructive)
    }
}

impl Default for ToolPolicy {
    fn default() -> Self {
        Self::MUTATING
    }
}

/// A typed tool implemented by a host.
///
/// Structural argument decoding is performed by the protocol kernel before
/// [`Self::invoke`] is entered. Semantic validation belongs in the handler and
/// is represented by [`Self::Failure`].
pub trait Tool<Host> {
    /// The unique protocol name of this tool.
    const NAME: &'static str;

    /// An optional human-readable display title.
    const TITLE: Option<&'static str> = None;

    /// A human-readable description of the tool's behavior.
    const DESCRIPTION: &'static str;

    /// Behavioral hints advertised to clients.
    const POLICY: ToolPolicy = ToolPolicy::MUTATING;

    /// The tool's structurally decoded arguments.
    type Input: DeserializeOwned + JsonSchema;

    /// The structured value returned after successful execution.
    type Success: Serialize + JsonSchema;

    /// The structured, actionable failure returned by the host.
    type Failure: Serialize + JsonSchema;

    /// Invokes the host implementation.
    ///
    /// The returned future must be `Send` so independent calls can execute on
    /// the server runtime. Dropping it must be sufficient to cancel owned work.
    fn invoke(
        host: &Host,
        input: Self::Input,
        context: ToolContext,
    ) -> impl Future<Output = Result<Self::Success, Self::Failure>> + Send;
}

/// A strictly empty JSON object for tools without arguments or result fields.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Empty {}

impl Empty {
    /// Creates an empty object.
    #[must_use]
    pub const fn new() -> Self {
        Self {}
    }
}

/// An uninhabited tool failure type for handlers that cannot fail semantically.
#[derive(Clone, Copy, Debug, JsonSchema, Serialize)]
pub enum Never {}

/// Validates the statically declared portions of a tool catalog.
///
/// This function is public only so [`crate::tool_catalog!`] can invoke it from
/// downstream crates.
#[doc(hidden)]
pub const fn validate_catalog(names: &[&str], policies: &[ToolPolicy]) {
    assert!(
        names.len() == policies.len(),
        "tool catalog names and policies must have equal length"
    );

    let mut index = 0;
    while index < names.len() {
        assert!(valid_tool_name(names[index]), "invalid MCP tool name");
        assert!(
            policies[index].is_consistent(),
            "contradictory MCP tool policy"
        );

        let mut other = index + 1;
        while other < names.len() {
            assert!(
                !equal_bytes(names[index].as_bytes(), names[other].as_bytes()),
                "duplicate MCP tool name"
            );
            other += 1;
        }

        index += 1;
    }
}

pub(crate) const fn valid_tool_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    if bytes.is_empty() || bytes.len() > 128 {
        return false;
    }

    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if !matches!(
            byte,
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-' | b'.'
        ) {
            return false;
        }
        index += 1;
    }

    true
}

const fn equal_bytes(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }

    let mut index = 0;
    while index < left.len() {
        if left[index] != right[index] {
            return false;
        }
        index += 1;
    }

    true
}

#[cfg(test)]
mod tests {
    use super::{ToolPolicy, valid_tool_name, validate_catalog};

    #[test]
    fn validates_modern_tool_names() {
        assert!(valid_tool_name("getUser"));
        assert!(valid_tool_name("DATA_EXPORT_v2"));
        assert!(valid_tool_name("admin.tools-list"));
        assert!(!valid_tool_name(""));
        assert!(!valid_tool_name("has a space"));
        assert!(!valid_tool_name("slash/name"));
        assert!(!valid_tool_name(&"x".repeat(129)));
    }

    #[test]
    fn accepts_distinct_consistent_tools() {
        const NAMES: &[&str] = &["alpha", "beta"];
        const POLICIES: &[ToolPolicy] = &[
            ToolPolicy::READ_ONLY.closed_world(),
            ToolPolicy::MUTATING.non_destructive().idempotent(),
        ];
        validate_catalog(NAMES, POLICIES);
    }
}
