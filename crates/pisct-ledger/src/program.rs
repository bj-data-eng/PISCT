//! Minimal compiled projection used to cross-check selected ledger authority.

pisct_state_machine::program! {
    pub mod ledger_projection {
        input relation selected_ledger(workspace: String, ledger: u64, revision: u64);
        input relation selected_defect(workspace: String, ledger: u64, defect: u64, revision: u64);

        derived relation active_ledger(workspace: String, ledger: u64, revision: u64);
        derived relation active_defect(workspace: String, ledger: u64, defect: u64, revision: u64);

        rule select_ledger {
            active_ledger(workspace, ledger, revision)
                :- selected_ledger(workspace, ledger, revision);
        }
        rule select_defect {
            active_defect(workspace, ledger, defect, revision)
                :- selected_defect(workspace, ledger, defect, revision),
                   active_ledger(workspace, ledger, _);
        }
    }
}
