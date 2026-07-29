use std::{cmp::Ordering, fmt, str::FromStr};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathError {
    Empty,
    UnknownComponent,
    NonNumericCode,
    NonCanonicalCode,
    ZeroCode,
    CodeOutOfRange,
    InvalidHierarchy,
    MissingRevisionOwner,
}

impl fmt::Display for PathError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Empty => "hierarchy path must not be empty",
            Self::UnknownComponent => "hierarchy path contains an unknown component kind",
            Self::NonNumericCode => "hierarchy path codes must contain only ASCII digits",
            Self::NonCanonicalCode => {
                "hierarchy path codes must use their canonical two-digit minimum form"
            }
            Self::ZeroCode => "hierarchy path codes are one-indexed",
            Self::CodeOutOfRange => "hierarchy path code exceeds the unsigned 32-bit range",
            Self::InvalidHierarchy => "hierarchy path components are not in strict P/I/S/C/T order",
            Self::MissingRevisionOwner => "a revision path must follow a PISCT entity path",
        })
    }
}

impl std::error::Error for PathError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NumericCode(u32);

impl NumericCode {
    fn new(value: u64) -> Result<Self, PathError> {
        let value = u32::try_from(value).map_err(|_| PathError::CodeOutOfRange)?;
        if value == 0 {
            return Err(PathError::ZeroCode);
        }
        Ok(Self(value))
    }

    fn parse(component: &str, expected_prefix: u8) -> Result<Self, PathError> {
        let bytes = component.as_bytes();
        if bytes.first().copied() != Some(expected_prefix) {
            return Err(PathError::InvalidHierarchy);
        }
        let digits = bytes.get(1..).ok_or(PathError::NonNumericCode)?;
        if digits.len() < 2 || !digits.iter().all(u8::is_ascii_digit) {
            return Err(PathError::NonNumericCode);
        }
        let digits = std::str::from_utf8(digits).map_err(|_| PathError::NonNumericCode)?;
        let value = digits
            .parse::<u64>()
            .map_err(|_| PathError::CodeOutOfRange)?;
        let code = Self::new(value)?;
        if format!("{value:02}") != digits {
            return Err(PathError::NonCanonicalCode);
        }
        Ok(code)
    }

    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityKind {
    Project,
    Initiative,
    Sequence,
    Cycle,
    Task,
}

impl EntityKind {}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum HierarchyPath {
    Project {
        project: NumericCode,
    },
    Initiative {
        project: NumericCode,
        initiative: NumericCode,
    },
    Sequence {
        project: NumericCode,
        initiative: NumericCode,
        sequence: NumericCode,
    },
    Cycle {
        project: NumericCode,
        initiative: NumericCode,
        sequence: NumericCode,
        cycle: NumericCode,
    },
    Task {
        project: NumericCode,
        initiative: NumericCode,
        sequence: NumericCode,
        cycle: NumericCode,
        task: NumericCode,
    },
}

impl HierarchyPath {
    pub(super) fn project_with_code(code: u64) -> Result<Self, PathError> {
        Ok(Self::Project {
            project: NumericCode::new(code)?,
        })
    }

    pub(super) fn child_with_code(&self, code: u64) -> Result<Self, PathError> {
        let code = NumericCode::new(code)?;
        match *self {
            Self::Project { project } => Ok(Self::Initiative {
                project,
                initiative: code,
            }),
            Self::Initiative {
                project,
                initiative,
            } => Ok(Self::Sequence {
                project,
                initiative,
                sequence: code,
            }),
            Self::Sequence {
                project,
                initiative,
                sequence,
            } => Ok(Self::Cycle {
                project,
                initiative,
                sequence,
                cycle: code,
            }),
            Self::Cycle {
                project,
                initiative,
                sequence,
                cycle,
            } => Ok(Self::Task {
                project,
                initiative,
                sequence,
                cycle,
                task: code,
            }),
            Self::Task { .. } => Err(PathError::InvalidHierarchy),
        }
    }

    pub fn parse(authored: &str) -> Result<Self, PathError> {
        if authored.is_empty() {
            return Err(PathError::Empty);
        }
        let components = authored.split('/').collect::<Vec<_>>();
        if components.iter().any(|component| {
            !matches!(
                component.as_bytes().first(),
                Some(b'P' | b'I' | b'S' | b'C' | b'T')
            )
        }) {
            return Err(PathError::UnknownComponent);
        }
        let project = NumericCode::parse(components[0], b'P')?;
        match components.as_slice() {
            [_] => Ok(Self::Project { project }),
            [_, initiative] => Ok(Self::Initiative {
                project,
                initiative: NumericCode::parse(initiative, b'I')?,
            }),
            [_, initiative, sequence] => Ok(Self::Sequence {
                project,
                initiative: NumericCode::parse(initiative, b'I')?,
                sequence: NumericCode::parse(sequence, b'S')?,
            }),
            [_, initiative, sequence, cycle] => Ok(Self::Cycle {
                project,
                initiative: NumericCode::parse(initiative, b'I')?,
                sequence: NumericCode::parse(sequence, b'S')?,
                cycle: NumericCode::parse(cycle, b'C')?,
            }),
            [_, initiative, sequence, cycle, task] => Ok(Self::Task {
                project,
                initiative: NumericCode::parse(initiative, b'I')?,
                sequence: NumericCode::parse(sequence, b'S')?,
                cycle: NumericCode::parse(cycle, b'C')?,
                task: NumericCode::parse(task, b'T')?,
            }),
            _ => Err(PathError::InvalidHierarchy),
        }
    }

    #[must_use]
    pub const fn kind(&self) -> EntityKind {
        match self {
            Self::Project { .. } => EntityKind::Project,
            Self::Initiative { .. } => EntityKind::Initiative,
            Self::Sequence { .. } => EntityKind::Sequence,
            Self::Cycle { .. } => EntityKind::Cycle,
            Self::Task { .. } => EntityKind::Task,
        }
    }

    #[must_use]
    pub fn parent(&self) -> Option<Self> {
        match *self {
            Self::Project { .. } => None,
            Self::Initiative { project, .. } => Some(Self::Project { project }),
            Self::Sequence {
                project,
                initiative,
                ..
            } => Some(Self::Initiative {
                project,
                initiative,
            }),
            Self::Cycle {
                project,
                initiative,
                sequence,
                ..
            } => Some(Self::Sequence {
                project,
                initiative,
                sequence,
            }),
            Self::Task {
                project,
                initiative,
                sequence,
                cycle,
                ..
            } => Some(Self::Cycle {
                project,
                initiative,
                sequence,
                cycle,
            }),
        }
    }

    #[must_use]
    pub fn is_descendant_of(&self, ancestor: &Self) -> bool {
        let own = self.codes();
        let parent = ancestor.codes();
        own.len() > parent.len() && own.starts_with(&parent)
    }

    #[must_use]
    pub fn numeric_code(&self) -> NumericCode {
        *self
            .codes()
            .last()
            .expect("every hierarchy path has at least one code")
    }

    fn codes(&self) -> Vec<NumericCode> {
        match *self {
            Self::Project { project } => vec![project],
            Self::Initiative {
                project,
                initiative,
            } => vec![project, initiative],
            Self::Sequence {
                project,
                initiative,
                sequence,
            } => vec![project, initiative, sequence],
            Self::Cycle {
                project,
                initiative,
                sequence,
                cycle,
            } => vec![project, initiative, sequence, cycle],
            Self::Task {
                project,
                initiative,
                sequence,
                cycle,
                task,
            } => vec![project, initiative, sequence, cycle, task],
        }
    }
}

impl Ord for HierarchyPath {
    fn cmp(&self, other: &Self) -> Ordering {
        self.codes().cmp(&other.codes())
    }
}

impl PartialOrd for HierarchyPath {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for HierarchyPath {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let prefixes = ["P", "I", "S", "C", "T"];
        for (index, code) in self.codes().iter().enumerate() {
            if index > 0 {
                formatter.write_str("/")?;
            }
            write!(formatter, "{}{:02}", prefixes[index], code.get())?;
        }
        Ok(())
    }
}

impl FromStr for HierarchyPath {
    type Err = PathError;

    fn from_str(authored: &str) -> Result<Self, Self::Err> {
        Self::parse(authored)
    }
}

impl Serialize for HierarchyPath {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for HierarchyPath {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let authored = String::deserialize(deserializer)?;
        Self::parse(&authored).map_err(de::Error::custom)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RevisionPath {
    document: HierarchyPath,
    revision: NumericCode,
}

impl RevisionPath {
    pub fn parse(authored: &str) -> Result<Self, PathError> {
        let (owner, revision) = authored
            .rsplit_once('/')
            .ok_or(PathError::MissingRevisionOwner)?;
        if owner.is_empty() {
            return Err(PathError::MissingRevisionOwner);
        }
        Ok(Self {
            document: HierarchyPath::parse(owner)?,
            revision: NumericCode::parse(revision, b'V')?,
        })
    }

    #[must_use]
    pub const fn document(&self) -> &HierarchyPath {
        &self.document
    }

    #[must_use]
    pub const fn revision(&self) -> NumericCode {
        self.revision
    }
}

impl fmt::Display for RevisionPath {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}/V{:02}", self.document, self.revision.get())
    }
}

impl FromStr for RevisionPath {
    type Err = PathError;

    fn from_str(authored: &str) -> Result<Self, Self::Err> {
        Self::parse(authored)
    }
}

impl Serialize for RevisionPath {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for RevisionPath {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let authored = String::deserialize(deserializer)?;
        Self::parse(&authored).map_err(de::Error::custom)
    }
}

impl Ord for RevisionPath {
    fn cmp(&self, other: &Self) -> Ordering {
        (&self.document, self.revision).cmp(&(&other.document, other.revision))
    }
}

impl PartialOrd for RevisionPath {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
