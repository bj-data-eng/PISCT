use super::*;

/// Exact target of one declared lifecycle action.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ActionTarget {
    Candidate(CandidateReference),
    Revision(RevisionPath),
    Finding(FindingReference),
}

impl ActionTarget {
    #[must_use]
    pub fn revision(self) -> RevisionPath {
        match self {
            Self::Candidate(candidate) => RevisionPath::new(
                PlanningPath::Project(candidate.project()),
                PathVersion::new(candidate.revision().get())
                    .expect("candidate revisions are positive path versions"),
            ),
            Self::Revision(revision) => revision,
            Self::Finding(finding) => finding.review().revision(),
        }
    }

    #[must_use]
    pub fn project(self) -> ProjectPath {
        self.revision().path().project()
    }
}

/// Closed shape of a role assignment's accepted terminal return.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ReturnContract {
    Implementation,
    Review,
    ArchitecturalReview,
    Adjudication,
}

impl ReturnContract {
    pub(in crate::lifecycle) fn from_outcome(outcome: OutcomePolicy) -> Option<Self> {
        match outcome {
            OutcomePolicy::Implementation => Some(Self::Implementation),
            OutcomePolicy::Review => Some(Self::Review),
            OutcomePolicy::ArchitecturalReview => Some(Self::ArchitecturalReview),
            OutcomePolicy::Adjudication => Some(Self::Adjudication),
            OutcomePolicy::Verification
            | OutcomePolicy::Publication
            | OutcomePolicy::Cleanup
            | OutcomePolicy::Finalization
            | OutcomePolicy::Generation
            | OutcomePolicy::Attestation => None,
        }
    }
}
