use std::fmt;

use serde::{Serialize, Serializer};

use crate::model::{EntityKind, RevisionOwnerKind};

const MAX_PATH_BYTES: usize = 160;
const MAX_ORDINAL: u32 = 1_000_000;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct EntityPath(String);

impl EntityPath {
    pub(crate) fn parse(value: String) -> Result<Self, PathError> {
        validate_path_text(&value)?;
        let components = value.split('/').collect::<Vec<_>>();
        if !(1..=5).contains(&components.len()) {
            return Err(PathError::new(
                value,
                "an entity path must contain one to five components",
            ));
        }
        for (component, prefix) in components.iter().zip(['P', 'I', 'S', 'C', 'T']) {
            validate_component(component, prefix)
                .map_err(|reason| PathError::new(value.clone(), reason))?;
        }
        Ok(Self(value))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn kind(&self) -> EntityKind {
        let depth = self.0.bytes().filter(|byte| *byte == b'/').count() + 1;
        [
            EntityKind::Project,
            EntityKind::Initiative,
            EntityKind::Sequence,
            EntityKind::Cycle,
            EntityKind::Task,
        ][depth - 1]
    }

    pub(crate) fn parent(&self) -> Option<Self> {
        self.0
            .rsplit_once('/')
            .map(|(parent, _)| Self(parent.to_owned()))
    }

    pub(crate) fn code(&self) -> &str {
        self.0.rsplit('/').next().unwrap_or(self.0.as_str())
    }

    pub(crate) fn ordinal(&self) -> u32 {
        self.code()[1..]
            .parse()
            .expect("validated entity path component")
    }

    pub(crate) fn components(&self) -> impl Iterator<Item = &str> {
        self.0.split('/')
    }

    pub(crate) fn ancestor_or_self(&self, kind: EntityKind) -> Option<Self> {
        let depth = entity_depth(kind);
        let components = self.components().collect::<Vec<_>>();
        (depth <= components.len()).then(|| Self(components[..depth].join("/")))
    }
}

impl Serialize for EntityPath {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct RevisionPath(String);

impl RevisionPath {
    pub(crate) fn parse(value: String) -> Result<Self, PathError> {
        validate_path_text(&value)?;
        let Some((owner, revision)) = value.rsplit_once('/') else {
            return Err(PathError::new(
                value,
                "a revision path requires an owner and terminal version",
            ));
        };
        let owner = EntityPath::parse(owner.to_owned())
            .map_err(|_| PathError::new(value.clone(), "revision owner path is invalid"))?;
        if !matches!(owner.kind(), EntityKind::Project | EntityKind::Initiative) {
            return Err(PathError::new(
                value,
                "revisions may be owned only by a project or initiative",
            ));
        }
        validate_component(revision, 'V')
            .map_err(|reason| PathError::new(value.clone(), reason))?;
        Ok(Self(value))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn owner(&self) -> EntityPath {
        let (owner, _) = self
            .0
            .rsplit_once('/')
            .expect("validated revision path has an owner");
        EntityPath(owner.to_owned())
    }

    pub(crate) fn owner_kind(&self) -> RevisionOwnerKind {
        match self.owner().kind() {
            EntityKind::Project => RevisionOwnerKind::Project,
            EntityKind::Initiative => RevisionOwnerKind::Initiative,
            _ => unreachable!("validated revision owner kind"),
        }
    }

    pub(crate) fn revision(&self) -> &str {
        self.0.rsplit('/').next().expect("validated revision path")
    }
}

impl Serialize for RevisionPath {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SubjectPath {
    Entity(EntityPath),
    Revision(RevisionPath),
}

impl SubjectPath {
    pub(crate) fn parse(value: String) -> Result<Self, PathError> {
        if value
            .rsplit('/')
            .next()
            .is_some_and(|part| part.starts_with('V'))
        {
            RevisionPath::parse(value).map(Self::Revision)
        } else {
            EntityPath::parse(value).map(Self::Entity)
        }
    }

    pub(crate) fn as_str(&self) -> &str {
        match self {
            Self::Entity(path) => path.as_str(),
            Self::Revision(path) => path.as_str(),
        }
    }
}

impl Serialize for SubjectPath {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PathError {
    value: String,
    reason: &'static str,
}

impl PathError {
    const fn new(value: String, reason: &'static str) -> Self {
        Self { value, reason }
    }
}

impl fmt::Display for PathError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "invalid canonical path '{}': {}",
            self.value, self.reason
        )
    }
}

fn validate_path_text(value: &str) -> Result<(), PathError> {
    if value.is_empty() {
        return Err(PathError::new(value.to_owned(), "path is required"));
    }
    if value.len() > MAX_PATH_BYTES {
        return Err(PathError::new(value.to_owned(), "path is too long"));
    }
    if !value.is_ascii() || value.bytes().any(|byte| byte.is_ascii_control()) {
        return Err(PathError::new(
            value.to_owned(),
            "path must contain only printable ASCII",
        ));
    }
    Ok(())
}

fn validate_component(component: &str, prefix: char) -> Result<u32, &'static str> {
    let mut characters = component.chars();
    if characters.next() != Some(prefix) {
        return Err("path components must use the prefix required by their level");
    }
    let digits = characters.as_str();
    if digits.len() < 2 || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("path ordinals must contain at least two ASCII digits");
    }
    let ordinal = digits
        .parse::<u32>()
        .map_err(|_| "path ordinal is outside the supported range")?;
    if ordinal == 0 || ordinal > MAX_ORDINAL {
        return Err("path ordinal must be between 1 and 1000000");
    }
    if component != format!("{prefix}{ordinal:02}") {
        return Err("path component is not canonically zero-padded");
    }
    Ok(ordinal)
}

const fn entity_depth(kind: EntityKind) -> usize {
    match kind {
        EntityKind::Project => 1,
        EntityKind::Initiative => 2,
        EntityKind::Sequence => 3,
        EntityKind::Cycle => 4,
        EntityKind::Task => 5,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entity_paths_accept_only_complete_canonical_hierarchy_notation() {
        let cases = [
            ("P01", EntityKind::Project, None),
            ("P01/I02", EntityKind::Initiative, Some("P01")),
            ("P01/I02/S03", EntityKind::Sequence, Some("P01/I02")),
            ("P01/I02/S03/C04", EntityKind::Cycle, Some("P01/I02/S03")),
            (
                "P01/I02/S03/C04/T100",
                EntityKind::Task,
                Some("P01/I02/S03/C04"),
            ),
        ];
        for (raw, kind, parent) in cases {
            let path = EntityPath::parse(raw.to_owned()).expect("canonical entity path");
            assert_eq!(path.as_str(), raw);
            assert_eq!(path.kind(), kind);
            assert_eq!(path.parent().as_ref().map(EntityPath::as_str), parent);
            for ancestor_kind in [
                EntityKind::Project,
                EntityKind::Initiative,
                EntityKind::Sequence,
                EntityKind::Cycle,
                EntityKind::Task,
            ] {
                let ancestor = path.ancestor_or_self(ancestor_kind);
                assert_eq!(
                    ancestor.is_some(),
                    entity_depth(ancestor_kind) <= entity_depth(kind)
                );
            }
        }
    }

    #[test]
    fn entity_paths_reject_noncanonical_or_skipped_components() {
        for raw in [
            "",
            "P1",
            "P00",
            "P001",
            "p01",
            "I01",
            "P01/S01",
            "P01/I01/C01",
            "P01/I01/S01/C01/T01/X01",
            "P01//I01",
            "P1000001",
        ] {
            assert!(EntityPath::parse(raw.to_owned()).is_err(), "accepted {raw}");
        }
    }

    #[test]
    fn revision_paths_use_a_terminal_version_under_projects_or_initiatives() {
        for (raw, owner, owner_kind, revision) in [
            ("P01/V01", "P01", RevisionOwnerKind::Project, "V01"),
            (
                "P01/I02/V11",
                "P01/I02",
                RevisionOwnerKind::Initiative,
                "V11",
            ),
        ] {
            let path = RevisionPath::parse(raw.to_owned()).expect("canonical revision path");
            assert_eq!(path.as_str(), raw);
            assert_eq!(path.owner().as_str(), owner);
            assert_eq!(path.owner_kind(), owner_kind);
            assert_eq!(path.revision(), revision);
        }
        for raw in [
            "P01@V01",
            "P01/R01",
            "P01/V1",
            "P01/V00",
            "P01/I01/S01/V01",
            "P01/I01/V001",
        ] {
            assert!(
                RevisionPath::parse(raw.to_owned()).is_err(),
                "accepted {raw}"
            );
        }
    }
}
