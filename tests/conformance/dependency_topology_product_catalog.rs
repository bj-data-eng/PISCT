use std::collections::BTreeSet;

use super::dependency_topology_model::{
    CaseFamily, CaseId, ExpectedResult, ProductExpectationDefinition, ProductProgramDefinition,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ProductDefinition {
    id: CaseId,
    family: CaseFamily,
    graph_or_transition: &'static str,
    request: &'static str,
    precondition: &'static str,
    expected_result: ExpectedResult,
    required_readback: &'static str,
}

impl ProductDefinition {
    const fn new(
        family: CaseFamily,
        ordinal: u8,
        graph_or_transition: &'static str,
        request: &'static str,
        precondition: &'static str,
        expected_result: ExpectedResult,
        required_readback: &'static str,
    ) -> Self {
        Self {
            id: CaseId::product(family, ordinal),
            family,
            graph_or_transition,
            request,
            precondition,
            expected_result,
            required_readback,
        }
    }

    fn program(self) -> ProductProgramDefinition {
        ProductProgramDefinition::new(
            self.id,
            self.family,
            self.graph_or_transition,
            self.request,
            self.precondition,
        )
    }

    fn expectation(self) -> ProductExpectationDefinition {
        ProductExpectationDefinition::new(
            self.id,
            self.family,
            self.expected_result,
            self.required_readback,
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ProductCatalogError {
    ProductCount { actual: usize },
    DuplicateProduct(CaseId),
    UnstableOrder { index: usize, actual: CaseId },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct C05ProductCatalog {
    kernel_cases: Vec<KernelProductCase>,
    legacy_cases: Vec<LegacyCharacterizationCase>,
}

impl C05ProductCatalog {
    pub(super) fn load() -> Result<Self, ProductCatalogError> {
        Self::from_definitions(&PRODUCT_DEFINITIONS)
    }

    fn from_definitions(definitions: &[ProductDefinition]) -> Result<Self, ProductCatalogError> {
        if definitions.len() != PRODUCT_DEFINITIONS.len() {
            return Err(ProductCatalogError::ProductCount {
                actual: definitions.len(),
            });
        }
        let mut seen = BTreeSet::new();
        for (index, (definition, expected)) in definitions
            .iter()
            .zip(PRODUCT_DEFINITIONS.iter())
            .enumerate()
        {
            if !seen.insert(definition.id) {
                return Err(ProductCatalogError::DuplicateProduct(definition.id));
            }
            if definition.id != expected.id {
                return Err(ProductCatalogError::UnstableOrder {
                    index,
                    actual: definition.id,
                });
            }
        }
        let kernel_cases = definitions
            .iter()
            .copied()
            .map(KernelProductCase::from)
            .collect();
        let legacy_cases = definitions
            .iter()
            .copied()
            .map(LegacyCharacterizationCase::from)
            .collect();
        Ok(Self {
            kernel_cases,
            legacy_cases,
        })
    }

    pub(super) fn kernel_view(&self) -> KernelProductCatalog<'_> {
        KernelProductCatalog {
            cases: &self.kernel_cases,
        }
    }

    pub(super) fn legacy_characterization_view(&self) -> LegacyCharacterizationCatalog<'_> {
        LegacyCharacterizationCatalog {
            cases: &self.legacy_cases,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct KernelProductCase {
    program: ProductProgramDefinition,
    expectation: ProductExpectationDefinition,
}

impl From<ProductDefinition> for KernelProductCase {
    fn from(definition: ProductDefinition) -> Self {
        Self {
            program: definition.program(),
            expectation: definition.expectation(),
        }
    }
}

impl KernelProductCase {
    pub(super) const fn program(&self) -> &ProductProgramDefinition {
        &self.program
    }

    pub(super) const fn expectation(&self) -> &ProductExpectationDefinition {
        &self.expectation
    }

    pub(super) const fn id(&self) -> CaseId {
        self.program.id()
    }

    pub(super) const fn family(&self) -> CaseFamily {
        self.program.family()
    }

    pub(super) fn graph_or_transition(&self) -> &str {
        self.program.graph_or_transition()
    }

    pub(super) fn request(&self) -> &str {
        self.program.request()
    }

    pub(super) fn precondition(&self) -> &str {
        self.program.precondition()
    }

    pub(super) const fn expected_result(&self) -> ExpectedResult {
        self.expectation.expected_result()
    }

    pub(super) fn required_readback(&self) -> &str {
        self.expectation.required_readback()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct LegacyCharacterizationCase {
    program: ProductProgramDefinition,
    expectation: ProductExpectationDefinition,
}

impl From<ProductDefinition> for LegacyCharacterizationCase {
    fn from(definition: ProductDefinition) -> Self {
        Self {
            program: definition.program(),
            expectation: definition.expectation(),
        }
    }
}

impl LegacyCharacterizationCase {
    pub(super) const fn program(&self) -> &ProductProgramDefinition {
        &self.program
    }

    pub(super) const fn expectation(&self) -> &ProductExpectationDefinition {
        &self.expectation
    }

    pub(super) const fn id(&self) -> CaseId {
        self.program.id()
    }

    pub(super) const fn family(&self) -> CaseFamily {
        self.program.family()
    }

    pub(super) fn required_readback(&self) -> &str {
        self.expectation.required_readback()
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct KernelProductCatalog<'a> {
    cases: &'a [KernelProductCase],
}

impl<'a> KernelProductCatalog<'a> {
    pub(super) const fn cases(self) -> &'a [KernelProductCase] {
        self.cases
    }

    pub(super) fn case(self, case_id: &str) -> Option<&'a KernelProductCase> {
        self.cases.iter().find(|case| case.id().as_str() == case_id)
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct LegacyCharacterizationCatalog<'a> {
    cases: &'a [LegacyCharacterizationCase],
}

impl<'a> LegacyCharacterizationCatalog<'a> {
    pub(super) const fn cases(self) -> &'a [LegacyCharacterizationCase] {
        self.cases
    }
}

use CaseFamily::{InvalidTopology, Replanning, Resumption, Topology};
use ExpectedResult::{CoordinationRejected, RetryableBackendFailure, StaleGeneration, Success};

const PRODUCT_DEFINITIONS: [ProductDefinition; 28] = [
    ProductDefinition::new(
        Topology,
        1,
        "no dependencies",
        "read next action",
        "four pending tasks",
        Success,
        "first task is eligible and dependency lists are empty",
    ),
    ProductDefinition::new(
        Topology,
        2,
        "chain T02->T01",
        "add T01 to T02",
        "both tasks pending",
        Success,
        "T02 is blocked until T01 implementation and immediate review are accepted",
    ),
    ProductDefinition::new(
        Topology,
        3,
        "chain T03->T02->T01",
        "add two ordered edges",
        "three tasks pending",
        Success,
        "eligibility advances T01 then T02 then T03 only after each immediate review",
    ),
    ProductDefinition::new(
        Topology,
        4,
        "fan-in T03->{T01,T02}",
        "add T02 and T01 in reverse request order",
        "three tasks pending",
        Success,
        "stored dependencies are canonical and T03 waits for both accepted reviews",
    ),
    ProductDefinition::new(
        Topology,
        5,
        "fan-out {T02,T03}->T01",
        "add the shared prerequisite to two tasks",
        "three tasks pending",
        Success,
        "T02 and T03 become eligible in numeric order after T01 review",
    ),
    ProductDefinition::new(
        Topology,
        6,
        "independent branches T02->T01 and T04->T03",
        "add two disjoint edges",
        "four tasks pending",
        Success,
        "T01 and T03 are independently eligible in numeric order",
    ),
    ProductDefinition::new(
        Topology,
        7,
        "remove blocking edge",
        "remove T01 from T02",
        "T02 is pending and blocked by T01",
        Success,
        "T02 becomes eligible without changing allocation cursor",
    ),
    ProductDefinition::new(
        Topology,
        8,
        "add then remove same edge",
        "add T01 to T02 then remove it",
        "both tasks pending",
        Success,
        "final graph and readiness equal the no-dependency baseline",
    ),
    ProductDefinition::new(
        Topology,
        9,
        "canonical dependency order",
        "add T03 T01 T02 to T04 in one batch",
        "four tasks pending",
        Success,
        "readback sorts dependencies by canonical numeric path",
    ),
    ProductDefinition::new(
        Topology,
        10,
        "canonical eligible order",
        "read next action",
        "multiple independent eligible tasks",
        Success,
        "selection follows lifecycle precedence then numeric path order",
    ),
    ProductDefinition::new(
        InvalidTopology,
        1,
        "duplicate add in one batch",
        "add T01 twice to T02",
        "both tasks pending",
        Success,
        "one canonical edge exists and readiness changes once",
    ),
    ProductDefinition::new(
        InvalidTopology,
        2,
        "repeated existing add",
        "add existing T01 edge to T02",
        "T02 already depends on T01",
        Success,
        "graph is unchanged and contains no duplicate edge",
    ),
    ProductDefinition::new(
        InvalidTopology,
        3,
        "absent remove",
        "remove T01 from T02",
        "T02 has no dependencies",
        Success,
        "graph and readiness remain unchanged",
    ),
    ProductDefinition::new(
        InvalidTopology,
        4,
        "self edge",
        "add T01 to T01",
        "T01 pending",
        CoordinationRejected,
        "full status and allocation cursor have no effect",
    ),
    ProductDefinition::new(
        InvalidTopology,
        5,
        "two-node cycle",
        "add T01 to T02",
        "T01 already depends on T02",
        CoordinationRejected,
        "prior graph readiness lifecycle revision and cursor are unchanged",
    ),
    ProductDefinition::new(
        InvalidTopology,
        6,
        "long cycle",
        "add T01 to T03",
        "T01->T02 and T02->T03 already exist",
        CoordinationRejected,
        "prior graph readiness lifecycle revision and cursor are unchanged",
    ),
    ProductDefinition::new(
        InvalidTopology,
        7,
        "unknown target",
        "add unknown same-project task to T02",
        "T02 pending",
        CoordinationRejected,
        "full status and allocation cursor have no effect",
    ),
    ProductDefinition::new(
        InvalidTopology,
        8,
        "non-task target",
        "add cycle path to T02",
        "T02 pending",
        CoordinationRejected,
        "full status and allocation cursor have no effect",
    ),
    ProductDefinition::new(
        InvalidTopology,
        9,
        "cross-project target",
        "add P02 task to P01 task",
        "both projects exist",
        CoordinationRejected,
        "both project readbacks and cursors have no effect",
    ),
    ProductDefinition::new(
        InvalidTopology,
        10,
        "stale generation",
        "add valid edge with old generation",
        "target has newer generation",
        StaleGeneration,
        "expected and observed generation plus exact no-effect readback",
    ),
    ProductDefinition::new(
        InvalidTopology,
        11,
        "ineligible target state",
        "add valid edge to checked-out completed or accepted implementation",
        "implementation is not pending or returned",
        CoordinationRejected,
        "assignment graph readiness and cursor have no effect",
    ),
    ProductDefinition::new(
        InvalidTopology,
        12,
        "active candidate freeze",
        "add valid edge while replacement snapshot is under review",
        "planning candidate active",
        CoordinationRejected,
        "accepted graph candidate basis assignments and cursor have no effect",
    ),
    ProductDefinition::new(
        InvalidTopology,
        13,
        "mixed batch dependency failure",
        "insert valid document section and add self edge",
        "T01 pending with unchanged document",
        CoordinationRejected,
        "document graph readiness lifecycle revision and allocation cursor have no effect",
    ),
    ProductDefinition::new(
        InvalidTopology,
        14,
        "mixed batch document failure",
        "replace unknown document section and add valid T01 edge to T02",
        "both tasks pending with no dependency",
        CoordinationRejected,
        "document graph readiness lifecycle revision and allocation cursor have no effect",
    ),
    ProductDefinition::new(
        Replanning,
        1,
        "active proposal",
        "publish replacement snapshot during implementation",
        "accepted snapshot and active assignments",
        Success,
        "candidate basis and one planning-review action appear atomically",
    ),
    ProductDefinition::new(
        Replanning,
        2,
        "candidate freeze",
        "attempt authoring mutation correction and dependency edit",
        "candidate under review",
        CoordinationRejected,
        "each operation has exact public no-effect readback",
    ),
    ProductDefinition::new(
        Replanning,
        3,
        "nested proposal",
        "publish a second candidate",
        "one candidate is active",
        CoordinationRejected,
        "candidate basis review action and lifecycle stage are unchanged",
    ),
    ProductDefinition::new(
        Resumption,
        3,
        "proposal rollback",
        "force pre-commit failure during proposal",
        "active implementation",
        RetryableBackendFailure,
        "no candidate review action lifecycle or cursor residue",
    ),
];
