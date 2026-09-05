//! Read-only offers reuse the exact allocator and active completion contract.

use super::*;

impl LifecycleState {
    pub(crate) fn navigation_action_offer(
        &self,
        project: &ProjectKey,
        epoch: ProjectEpoch,
        context: &LifecycleContext,
        authority: &ActionAuthority,
    ) -> Result<crate::ActionOffer> {
        let next = if !authority.is_ready() {
            None
        } else if let Some(prompt) = authority.attestation_prompt() {
            Some(crate::ReadyAction::Attestation(
                crate::AttestationOffer::new(project.clone(), epoch, prompt.clone()),
            ))
        } else if let Some(role) =
            action_spec(authority.action()).and_then(|spec| spec.executor().role())
        {
            let number = self.next_role_attempt(context, authority.target().revision(), role)?;
            Some(crate::ReadyAction::Checkout(crate::CheckoutRole::new(
                project.clone(),
                epoch,
                authority.action(),
                authority.target(),
                number,
            )?))
        } else {
            None
        };
        Ok(crate::ActionOffer::new(authority, next))
    }
}
