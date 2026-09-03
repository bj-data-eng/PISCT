use super::*;

macro_rules! evidence_identity {
    ($name:ident, $label:literal, $doc:literal) => {
        #[doc = $doc]
        #[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
        #[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
        #[cfg_attr(feature = "json-schema", schemars(transparent))]
        pub struct $name(
            #[cfg_attr(
                feature = "json-schema",
                schemars(
                    length(min = 1, max = 256),
                    regex(pattern = r"^[^\u0000-\u001f\u007f]+$")
                )
            )]
            Box<str>,
        );

        impl $name {
            pub fn new(value: impl Into<Box<str>>) -> Result<Self> {
                let value = value.into();
                if value.is_empty() || value.trim() != &*value {
                    return Err(invalid(
                        Phase::Normalize,
                        concat!($label, " must be nonempty without surrounding whitespace"),
                    ));
                }
                if value.len() > MAX_EVIDENCE_IDENTITY_BYTES {
                    return Err(CoreError::message(
                        ErrorKind::ResourceLimit,
                        Phase::Normalize,
                        concat!($label, " exceeds the evidence identity byte limit"),
                    ));
                }
                if value.contains(['\0', '\r', '\n']) || value.chars().any(char::is_control) {
                    return Err(invalid(
                        Phase::Normalize,
                        concat!($label, " cannot contain control characters"),
                    ));
                }
                Ok(Self(value))
            }

            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(self.as_str())
            }
        }

        impl Serialize for $name {
            fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
            where
                S: Serializer,
            {
                serializer.serialize_str(self.as_str())
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
            where
                D: Deserializer<'de>,
            {
                Self::new(Box::<str>::deserialize(deserializer)?).map_err(de::Error::custom)
            }
        }
    };
}

evidence_identity!(
    CheckPolicyBasis,
    "check-policy basis",
    "Exact identity of the configured check policy used by evidence."
);
evidence_identity!(
    ToolchainBasis,
    "toolchain basis",
    "Exact identity of the relevant toolchain used by evidence."
);
evidence_identity!(
    ConfigurationBasis,
    "configuration basis",
    "Exact identity of relevant non-policy configuration."
);
evidence_identity!(
    EvidenceIdentity,
    "evidence identity",
    "Exact identity of externally established verification evidence."
);
evidence_identity!(
    ArtifactIdentity,
    "artifact identity",
    "Exact identity of a generated or published artifact."
);
evidence_identity!(
    ReadbackIdentity,
    "readback identity",
    "Exact identity of an observed publication readback."
);
evidence_identity!(
    ProcessCleanupIdentity,
    "process-cleanup identity",
    "Exact evidence that known role-owned processes were closed and reaped."
);
evidence_identity!(
    WorkspaceCleanupIdentity,
    "workspace-cleanup identity",
    "Exact evidence that the required workspace cleanup completed."
);
evidence_identity!(
    ManifestBasis,
    "manifest basis",
    "Exact identity of finalized manifest and lockfile state."
);
