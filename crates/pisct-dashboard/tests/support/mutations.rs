//! Mutation helpers shared by test targets, separate from the seed-only example.
use super::test_support as support;

impl support::Fixture {
    pub async fn append_row(&self, seed: support::LedgerSeed, index: usize) -> support::LedgerSeed {
        let batch = pisct_ledger::ApplyLedgerBatch::new(
            seed.guard,
            seed.ledger,
            None,
            vec![pisct_ledger::DefectMutation::Create {
                row: support::row(index),
            }],
        )
        .unwrap();
        let pisct_ledger::CommandResult::BatchApplied { ledger, guard, .. } = self
            .application
            .command_ledger(
                &self.workspace,
                pisct_ledger::Command::ApplyLedgerBatch(batch),
            )
            .await
            .unwrap()
        else {
            panic!("appended ledger row")
        };
        support::LedgerSeed { ledger, guard }
    }
}
