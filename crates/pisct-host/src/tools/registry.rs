//! One typed operation declaration generates each tool's wire and dispatch.

macro_rules! operation_tool {
    (
        $tool:ident, $input:ident, $output:ident $(<$phase:ident> ($decode:literal))?,
        $name:literal, $description:literal, $policy:expr;
        $( $variant:ident => $wire:literal ($request:ty) -> $result:ty = $handler:path $( [ $context:ident ] )? $(=> $capability:expr)? ),+ $(,)?
    ) => {
        pub(super) struct $tool;

        super::registry::operation_models! {
            [$($phase $decode)?] $input, $output;
            $( $variant => $wire ($request) -> $result ),+
        }

        impl $input {
            pub(super) const OPERATIONS: &'static [&'static str] = &[$($wire),+];
            pub(super) const CAPABILITIES: &'static [pisct_core::HostCapabilityId] = &[$($($capability,)?)*];
        }

        impl pisct_mcp::Tool<super::ToolHost> for $tool {
            const NAME: &'static str = $name;
            const DESCRIPTION: &'static str = $description;
            const POLICY: pisct_mcp::ToolPolicy = $policy;
            type Input = super::ObjectInput<$input>;
            type Success = $output;
            type Failure = super::ToolFailure;

            async fn invoke(
                host: &super::ToolHost,
                input: Self::Input,
                context: pisct_mcp::ToolContext,
            ) -> Result<Self::Success, Self::Failure> {
                match input.0 {
                    $( $input::$variant(request) => {
                        let recovery = super::recovery::RecoveryInput::recovery_context(&request);
                        super::registry::invoke_handler!($handler, host, request, &context $(, $context)?).await
                            .map(Box::new).map($output::$variant).map_err(|error| error.with_recovery(recovery))
                    } ),+
                }
            }
        }
    };
}

pub(super) use operation_tool;

// The inspect registry opts into received decoding. Mutation inputs/results stay
// private to serving; there is no parallel client operation declaration.
macro_rules! operation_models {
    ([] $input:ident, $output:ident; $( $variant:ident => $wire:literal ($request:ty) -> $result:ty ),+) => {
        #[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
        #[serde(tag = "op", content = "request", deny_unknown_fields)]
        pub(super) enum $input { $( #[serde(rename = $wire)] $variant($request) ),+ }
        #[derive(Debug, serde::Serialize, schemars::JsonSchema)]
        #[serde(tag = "op", content = "value", deny_unknown_fields)]
        pub(super) enum $output { $( #[serde(rename = $wire)] $variant(Box<$result>) ),+ }
    };
    ([$phase:ident $decode:literal] $input:ident, $output:ident; $( $variant:ident => $wire:literal ($request:ty) -> $result:ty ),+) => {
        #[derive(Clone, Debug, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
        #[serde(tag = "op", content = "request", deny_unknown_fields)]
        pub enum $input { $( #[serde(rename = $wire)] $variant($request) ),+ }
        #[derive(Debug, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
        #[serde(tag = "op", content = "value", deny_unknown_fields)]
        #[serde(bound(deserialize = $decode))]
        #[schemars(rename = "Output")]
        pub enum $output<const $phase: bool = false> { $( #[serde(rename = $wire)] $variant(Box<$result>) ),+ }
    };
}
pub(super) use operation_models;

macro_rules! invoke_handler {
    ($handler:path, $host:expr, $request:expr, $context:expr, context) => {
        $handler($host, $request, $context)
    };
    ($handler:path, $host:expr, $request:expr, $context:expr) => {{
        let _ = $context;
        $handler($host, $request)
    }};
}
pub(super) use invoke_handler;
