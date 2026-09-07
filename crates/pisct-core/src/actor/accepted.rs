use super::*;

impl CoreReader {
    /// Shares exact accepted-selection assembly across bounded downstream views.
    /// Check the document bound before cloning each retained immutable document.
    pub(super) fn accepted_planning_content(
        &self,
        project: &ProjectKey,
        document_byte_limit: usize,
    ) -> Result<(crate::ProjectRevision, AcceptedPlanningContent)> {
        let planning = self.project(project)?;
        let accepted = planning
            .accepted_revision()
            .ok_or_else(|| not_found("project has no accepted planning"))?;
        let selection = planning.accepted_selection().collect::<Vec<_>>();
        let mut required_documents = selection
            .iter()
            .map(|(_, revision)| *revision)
            .collect::<BTreeSet<_>>();
        required_documents.extend(
            planning
                .accepted_references()
                .as_slice()
                .iter()
                .map(|reference| reference.target().revision()),
        );
        let mut bytes = 0usize;
        let documents = required_documents
            .into_iter()
            .map(|revision| {
                let document = planning.document(revision).ok_or_else(|| {
                    corrupt("accepted planning references a missing immutable document")
                })?;
                bytes = bytes
                    .checked_add(crate::planning::encode_document(document).encode().len())
                    .ok_or_else(|| {
                        CoreError::message(
                            ErrorKind::ResourceLimit,
                            Phase::Normalize,
                            "accepted planning document size overflowed",
                        )
                    })?;
                if bytes > document_byte_limit {
                    return Err(CoreError::message(
                        ErrorKind::ResourceLimit,
                        Phase::Normalize,
                        "accepted planning exceeds the intrinsic package byte limit",
                    ));
                }
                Ok((revision, document.clone()))
            })
            .collect::<Result<Vec<_>>>()?;
        Ok((
            accepted,
            AcceptedPlanningContent {
                selection,
                documents,
                dependencies: planning.accepted_dependencies().collect(),
                references: planning.accepted_references().clone(),
                lineage: planning.lineage().collect(),
            },
        ))
    }
}
