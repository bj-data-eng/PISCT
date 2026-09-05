use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    num::{NonZeroU16, NonZeroU64},
    str::FromStr,
};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

use crate::{ErrorKind, LedgerError, LedgerLimits, Phase, Result};

const MAX_WORKSPACE_NAME_BYTES: usize = 64;
const MAX_LABEL_BYTES: usize = 256;
const MAX_REFERENCE_BYTES: usize = 4 * 1024;

fn invalid(message: impl Into<String>) -> LedgerError {
    LedgerError::message(ErrorKind::InvalidInput, Phase::Normalize, message)
}

macro_rules! validated_text {
    ($name:ident, $label:literal, $max:expr, $validator:expr) => {
        #[doc = $label]
        #[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
        #[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
        #[serde(transparent)]
        pub struct $name(
            #[cfg_attr(feature = "json-schema", schemars(length(min = 1, max = $max)))] String,
        );

        impl $name {
            pub fn new(value: impl Into<String>) -> Result<Self> {
                let value = value.into();
                if value.is_empty() || value.len() > $max || !($validator)(&value) {
                    return Err(invalid(format!("invalid {}", $label)));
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
                self.0.fmt(formatter)
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
            where
                D: Deserializer<'de>,
            {
                let value = String::deserialize(deserializer)?;
                Self::new(value).map_err(de::Error::custom)
            }
        }
    };
}

fn workspace_name(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes
        .first()
        .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        && bytes
            .last()
            .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        && bytes.iter().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

fn column_key(value: &str) -> bool {
    let mut bytes = value.bytes();
    bytes.next().is_some_and(|byte| byte.is_ascii_lowercase())
        && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

fn visible_text(value: &str) -> bool {
    value.trim() == value && !value.chars().any(char::is_control)
}

validated_text!(
    WorkspaceName,
    "workspace name",
    MAX_WORKSPACE_NAME_BYTES,
    workspace_name
);
validated_text!(LedgerTitle, "ledger title", MAX_LABEL_BYTES, visible_text);
validated_text!(ColumnKey, "column key", 64, column_key);
validated_text!(ColumnLabel, "column label", MAX_LABEL_BYTES, visible_text);
validated_text!(ChoiceValue, "choice value", MAX_LABEL_BYTES, visible_text);
validated_text!(
    ReferenceValue,
    "reference value",
    MAX_REFERENCE_BYTES,
    visible_text
);

macro_rules! positive_code {
    ($name:ident, $inner:ty, $primitive:ty) => {
        #[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
        #[derive(
            Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize,
        )]
        #[serde(transparent)]
        pub struct $name($inner);

        impl $name {
            pub const INITIAL: Self = Self::new(1).expect("one is positive");
            pub const fn new(value: $primitive) -> Option<Self> {
                match <$inner>::new(value) {
                    Some(value) => Some(Self(value)),
                    None => None,
                }
            }
            pub const fn get(self) -> $primitive {
                self.0.get()
            }
            pub const fn checked_next(self) -> Option<Self> {
                match self.get().checked_add(1) {
                    Some(value) => Self::new(value),
                    None => None,
                }
            }
        }
    };
}

positive_code!(LedgerCode, NonZeroU16, u16);
positive_code!(DefectCode, NonZeroU16, u16);
positive_code!(LogicalRevision, NonZeroU64, u64);

/// A monotonic workspace mutation guard. Zero denotes an absent workspace.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(
    Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct WorkspaceRevision(u64);

impl WorkspaceRevision {
    pub const ABSENT: Self = Self(0);
    pub const fn new(value: u64) -> Self {
        Self(value)
    }
    pub const fn get(self) -> u64 {
        self.0
    }
    pub const fn checked_next(self) -> Option<Self> {
        match self.0.checked_add(1) {
            Some(value) => Some(Self(value)),
            None => None,
        }
    }
}

/// A bounded workspace discovery page size.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub struct WorkspacePageSize(
    #[cfg_attr(feature = "json-schema", schemars(range(min = 1, max = 256)))] u16,
);

impl WorkspacePageSize {
    /// Largest workspace-name page returned by this crate.
    pub const MAX: u16 = 256;

    pub const fn new(value: u16) -> Option<Self> {
        if value == 0 || value > Self::MAX {
            None
        } else {
            Some(Self(value))
        }
    }

    pub const fn get(self) -> u16 {
        self.0
    }
}

impl<'de> Deserialize<'de> for WorkspacePageSize {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = u16::deserialize(deserializer)?;
        Self::new(value).ok_or_else(|| {
            de::Error::custom(format!(
                "workspace page size must be between 1 and {}",
                Self::MAX
            ))
        })
    }
}

fn format_code(prefix: char, code: u16) -> String {
    format!("{prefix}{code:02}")
}

/// Canonical workspace-local ledger path.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[cfg_attr(feature = "json-schema", schemars(with = "LedgerPathWire"))]
pub struct LedgerPath {
    workspace: WorkspaceName,
    code: LedgerCode,
}

impl LedgerPath {
    pub const fn new(workspace: WorkspaceName, code: LedgerCode) -> Self {
        Self { workspace, code }
    }
    pub const fn workspace(&self) -> &WorkspaceName {
        &self.workspace
    }
    pub const fn code(&self) -> LedgerCode {
        self.code
    }
    pub fn address(&self) -> String {
        format_code('L', self.code.get())
    }
}

impl fmt::Display for LedgerPath {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.address().fmt(formatter)
    }
}

/// Canonical defect-row path.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[cfg_attr(feature = "json-schema", schemars(with = "DefectPathWire"))]
pub struct DefectPath {
    ledger: LedgerPath,
    code: DefectCode,
}

impl DefectPath {
    pub const fn new(ledger: LedgerPath, code: DefectCode) -> Self {
        Self { ledger, code }
    }
    pub const fn ledger(&self) -> &LedgerPath {
        &self.ledger
    }
    pub const fn code(&self) -> DefectCode {
        self.code
    }
    pub fn address(&self) -> String {
        format!(
            "{}/{}",
            self.ledger.address(),
            format_code('D', self.code.get())
        )
    }
}

impl fmt::Display for DefectPath {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.address().fmt(formatter)
    }
}

/// Exact immutable ledger-definition revision.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[cfg_attr(feature = "json-schema", schemars(with = "LedgerRevisionPathWire"))]
pub struct LedgerRevisionPath {
    path: LedgerPath,
    revision: LogicalRevision,
}

impl LedgerRevisionPath {
    pub const fn new(path: LedgerPath, revision: LogicalRevision) -> Self {
        Self { path, revision }
    }
    pub const fn path(&self) -> &LedgerPath {
        &self.path
    }
    pub const fn revision(&self) -> LogicalRevision {
        self.revision
    }
    pub fn address(&self) -> String {
        format!("{}/V{:02}", self.path.address(), self.revision.get())
    }
}

impl fmt::Display for LedgerRevisionPath {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.address().fmt(formatter)
    }
}

/// Exact immutable defect-row revision.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[cfg_attr(feature = "json-schema", schemars(with = "DefectRevisionPathWire"))]
pub struct DefectRevisionPath {
    path: DefectPath,
    revision: LogicalRevision,
}

impl DefectRevisionPath {
    pub const fn new(path: DefectPath, revision: LogicalRevision) -> Self {
        Self { path, revision }
    }
    pub const fn path(&self) -> &DefectPath {
        &self.path
    }
    pub const fn revision(&self) -> LogicalRevision {
        self.revision
    }
    pub fn address(&self) -> String {
        format!("{}/V{:02}", self.path.address(), self.revision.get())
    }
}

impl fmt::Display for DefectRevisionPath {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.address().fmt(formatter)
    }
}

fn parse_positive(value: &str, prefix: char) -> std::result::Result<u16, String> {
    let digits = value
        .strip_prefix(prefix)
        .ok_or_else(|| format!("path must begin with {prefix}"))?;
    let number = digits
        .parse::<u16>()
        .map_err(|_| "invalid path number".to_owned())?;
    if number == 0 || format_code(prefix, number) != value {
        return Err("noncanonical path".to_owned());
    }
    Ok(number)
}

impl FromStr for LedgerCode {
    type Err = String;
    fn from_str(value: &str) -> std::result::Result<Self, Self::Err> {
        Self::new(parse_positive(value, 'L')?)
            .ok_or_else(|| "ledger code must be positive".to_owned())
    }
}

impl FromStr for DefectCode {
    type Err = String;
    fn from_str(value: &str) -> std::result::Result<Self, Self::Err> {
        Self::new(parse_positive(value, 'D')?)
            .ok_or_else(|| "defect code must be positive".to_owned())
    }
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LedgerPathWire {
    workspace: WorkspaceName,
    path: String,
}
impl Serialize for LedgerPath {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        LedgerPathWire {
            workspace: self.workspace.clone(),
            path: self.address(),
        }
        .serialize(serializer)
    }
}
impl<'de> Deserialize<'de> for LedgerPath {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = LedgerPathWire::deserialize(deserializer)?;
        Ok(Self::new(
            wire.workspace,
            wire.path.parse().map_err(de::Error::custom)?,
        ))
    }
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DefectPathWire {
    ledger: LedgerPath,
    path: String,
}
impl Serialize for DefectPath {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        DefectPathWire {
            ledger: self.ledger.clone(),
            path: format_code('D', self.code.get()),
        }
        .serialize(serializer)
    }
}
impl<'de> Deserialize<'de> for DefectPath {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = DefectPathWire::deserialize(deserializer)?;
        Ok(Self::new(
            wire.ledger,
            wire.path.parse().map_err(de::Error::custom)?,
        ))
    }
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LedgerRevisionPathWire {
    path: LedgerPath,
    revision: LogicalRevision,
}
impl Serialize for LedgerRevisionPath {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        LedgerRevisionPathWire {
            path: self.path.clone(),
            revision: self.revision,
        }
        .serialize(serializer)
    }
}
impl<'de> Deserialize<'de> for LedgerRevisionPath {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = LedgerRevisionPathWire::deserialize(deserializer)?;
        Ok(Self::new(wire.path, wire.revision))
    }
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DefectRevisionPathWire {
    path: DefectPath,
    revision: LogicalRevision,
}
impl Serialize for DefectRevisionPath {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        DefectRevisionPathWire {
            path: self.path.clone(),
            revision: self.revision,
        }
        .serialize(serializer)
    }
}
impl<'de> Deserialize<'de> for DefectRevisionPath {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = DefectRevisionPathWire::deserialize(deserializer)?;
        Ok(Self::new(wire.path, wire.revision))
    }
}

/// Closed column value type.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", content = "options", rename_all = "snake_case")]
#[cfg_attr(feature = "json-schema", schemars(with = "ColumnTypeWire"))]
pub enum ColumnType {
    Text,
    Integer,
    Boolean,
    Choice(ChoiceOptions),
    Reference,
}

impl ColumnType {
    pub fn choice(options: Vec<ChoiceValue>) -> Result<Self> {
        ChoiceOptions::new(options).map(Self::Choice)
    }
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(
    tag = "kind",
    content = "options",
    rename_all = "snake_case",
    deny_unknown_fields
)]
enum ColumnTypeWire {
    Text,
    Integer,
    Boolean,
    Choice(ChoiceOptions),
    Reference,
}

impl<'de> Deserialize<'de> for ColumnType {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        match ColumnTypeWire::deserialize(deserializer)? {
            ColumnTypeWire::Text => Ok(Self::Text),
            ColumnTypeWire::Integer => Ok(Self::Integer),
            ColumnTypeWire::Boolean => Ok(Self::Boolean),
            ColumnTypeWire::Reference => Ok(Self::Reference),
            ColumnTypeWire::Choice(options) => Ok(Self::Choice(options)),
        }
    }
}

/// A nonempty, duplicate-free ordered choice domain.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub struct ChoiceOptions(
    #[cfg_attr(feature = "json-schema", schemars(length(min = 1)))] Vec<ChoiceValue>,
);

impl ChoiceOptions {
    pub fn new(options: Vec<ChoiceValue>) -> Result<Self> {
        if options.is_empty() {
            return Err(invalid("choice columns require at least one option"));
        }
        let unique = options.iter().collect::<BTreeSet<_>>();
        if unique.len() != options.len() {
            return Err(invalid("choice options must be unique"));
        }
        Ok(Self(options))
    }

    pub fn values(&self) -> &[ChoiceValue] {
        &self.0
    }

    pub fn contains(&self, value: &ChoiceValue) -> bool {
        self.0.contains(value)
    }
}

impl<'de> Deserialize<'de> for ChoiceOptions {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        Self::new(Vec::<ChoiceValue>::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}

/// One ordered ledger column.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Column {
    key: ColumnKey,
    label: ColumnLabel,
    column_type: ColumnType,
    required: bool,
}

impl Column {
    pub const fn new(
        key: ColumnKey,
        label: ColumnLabel,
        column_type: ColumnType,
        required: bool,
    ) -> Self {
        Self {
            key,
            label,
            column_type,
            required,
        }
    }
    pub const fn key(&self) -> &ColumnKey {
        &self.key
    }
    pub const fn label(&self) -> &ColumnLabel {
        &self.label
    }
    pub const fn column_type(&self) -> &ColumnType {
        &self.column_type
    }
    pub const fn required(&self) -> bool {
        self.required
    }
}

/// Ordered versioned schema for one ledger.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub struct LedgerSchema(
    #[cfg_attr(feature = "json-schema", schemars(length(min = 1)))] Vec<Column>,
);

impl LedgerSchema {
    pub fn new(columns: Vec<Column>) -> Result<Self> {
        if columns.is_empty() {
            return Err(invalid("ledger schemas require at least one column"));
        }
        let keys = columns.iter().map(Column::key).collect::<BTreeSet<_>>();
        if keys.len() != columns.len() {
            return Err(invalid("column keys must be unique"));
        }
        Ok(Self(columns))
    }
    pub fn columns(&self) -> &[Column] {
        &self.0
    }
    pub(crate) fn validate_limits(&self, limits: &LedgerLimits) -> Result<()> {
        if self.0.len() > limits.max_columns_per_ledger() {
            return Err(LedgerError::message(
                ErrorKind::ResourceLimit,
                Phase::Validate,
                "ledger schema exceeds the configured column limit",
            ));
        }
        Ok(())
    }
    fn by_key(&self) -> BTreeMap<&ColumnKey, &Column> {
        self.0.iter().map(|column| (&column.key, column)).collect()
    }
}

impl<'de> Deserialize<'de> for LedgerSchema {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        Self::new(Vec::<Column>::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}

/// One typed cell value.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum CellValue {
    Text(String),
    Integer(i64),
    Boolean(bool),
    Choice(ChoiceValue),
    Reference(ReferenceValue),
}

/// One uniquely keyed row cell.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cell {
    key: ColumnKey,
    value: CellValue,
}

impl Cell {
    pub const fn new(key: ColumnKey, value: CellValue) -> Self {
        Self { key, value }
    }
    pub const fn key(&self) -> &ColumnKey {
        &self.key
    }
    pub const fn value(&self) -> &CellValue {
        &self.value
    }
}

/// Canonical defect-row payload.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub struct DefectRow(Vec<Cell>);

impl DefectRow {
    pub fn new(cells: Vec<Cell>) -> Result<Self> {
        if cells.windows(2).any(|pair| pair[0].key >= pair[1].key) {
            return Err(invalid("row cells must be sorted by unique column key"));
        }
        Ok(Self(cells))
    }
    pub fn cells(&self) -> &[Cell] {
        &self.0
    }
    pub fn validate_against(&self, schema: &LedgerSchema) -> Result<()> {
        let columns = schema.by_key();
        for cell in &self.0 {
            let column = columns
                .get(&cell.key)
                .ok_or_else(|| invalid(format!("unknown column `{}`", cell.key)))?;
            let valid = match (&column.column_type, &cell.value) {
                (ColumnType::Text, CellValue::Text(value)) => !value.chars().any(char::is_control),
                (ColumnType::Integer, CellValue::Integer(_))
                | (ColumnType::Boolean, CellValue::Boolean(_)) => true,
                (ColumnType::Choice(options), CellValue::Choice(value)) => options.contains(value),
                (ColumnType::Reference, CellValue::Reference(_)) => true,
                _ => false,
            };
            if !valid {
                return Err(invalid(format!(
                    "cell `{}` does not match its column type",
                    cell.key
                )));
            }
        }
        for column in schema.columns().iter().filter(|column| column.required) {
            if self
                .0
                .binary_search_by(|cell| cell.key.cmp(&column.key))
                .is_err()
            {
                return Err(invalid(format!(
                    "required column `{}` is missing",
                    column.key
                )));
            }
        }
        Ok(())
    }
}

impl<'de> Deserialize<'de> for DefectRow {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        Self::new(Vec::<Cell>::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}

/// Ledger title and schema at one logical revision.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LedgerDefinition {
    title: LedgerTitle,
    schema: LedgerSchema,
}

impl LedgerDefinition {
    pub const fn new(title: LedgerTitle, schema: LedgerSchema) -> Self {
        Self { title, schema }
    }
    pub const fn title(&self) -> &LedgerTitle {
        &self.title
    }
    pub const fn schema(&self) -> &LedgerSchema {
        &self.schema
    }
}

/// Exact workspace mutation guard.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceGuard {
    workspace: WorkspaceName,
    revision: WorkspaceRevision,
}

impl WorkspaceGuard {
    pub const fn new(workspace: WorkspaceName, revision: WorkspaceRevision) -> Self {
        Self {
            workspace,
            revision,
        }
    }
    pub const fn workspace(&self) -> &WorkspaceName {
        &self.workspace
    }
    pub const fn revision(&self) -> WorkspaceRevision {
        self.revision
    }
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateLedger {
    guard: WorkspaceGuard,
    definition: LedgerDefinition,
}
impl CreateLedger {
    pub const fn new(guard: WorkspaceGuard, definition: LedgerDefinition) -> Self {
        Self { guard, definition }
    }
    pub const fn guard(&self) -> &WorkspaceGuard {
        &self.guard
    }
    pub const fn definition(&self) -> &LedgerDefinition {
        &self.definition
    }
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum DefectMutation {
    Create {
        row: DefectRow,
    },
    Replace {
        target: DefectRevisionPath,
        row: DefectRow,
    },
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", schemars(with = "ApplyLedgerBatchWire"))]
pub struct ApplyLedgerBatch {
    guard: WorkspaceGuard,
    ledger: LedgerRevisionPath,
    definition: Option<LedgerDefinition>,
    mutations: Vec<DefectMutation>,
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ApplyLedgerBatchWire {
    guard: WorkspaceGuard,
    ledger: LedgerRevisionPath,
    definition: Option<LedgerDefinition>,
    mutations: Vec<DefectMutation>,
}

impl<'de> Deserialize<'de> for ApplyLedgerBatch {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = ApplyLedgerBatchWire::deserialize(deserializer)?;
        Self::new(wire.guard, wire.ledger, wire.definition, wire.mutations)
            .map_err(de::Error::custom)
    }
}
impl ApplyLedgerBatch {
    pub fn new(
        guard: WorkspaceGuard,
        ledger: LedgerRevisionPath,
        definition: Option<LedgerDefinition>,
        mutations: Vec<DefectMutation>,
    ) -> Result<Self> {
        if definition.is_none() && mutations.is_empty() {
            return Err(invalid("ledger batch cannot be empty"));
        }
        Ok(Self {
            guard,
            ledger,
            definition,
            mutations,
        })
    }
    pub const fn guard(&self) -> &WorkspaceGuard {
        &self.guard
    }
    pub const fn ledger(&self) -> &LedgerRevisionPath {
        &self.ledger
    }
    pub const fn definition(&self) -> Option<&LedgerDefinition> {
        self.definition.as_ref()
    }
    pub fn mutations(&self) -> &[DefectMutation] {
        &self.mutations
    }
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "path",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum PurgeTarget {
    Ledger(LedgerPath),
    Defect(DefectPath),
}
impl PurgeTarget {
    pub const fn workspace(&self) -> &WorkspaceName {
        match self {
            Self::Ledger(path) => path.workspace(),
            Self::Defect(path) => path.ledger().workspace(),
        }
    }
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PurgeLedger {
    guard: WorkspaceGuard,
    target: PurgeTarget,
}
impl PurgeLedger {
    pub const fn new(guard: WorkspaceGuard, target: PurgeTarget) -> Self {
        Self { guard, target }
    }
    pub const fn guard(&self) -> &WorkspaceGuard {
        &self.guard
    }
    pub const fn target(&self) -> &PurgeTarget {
        &self.target
    }
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "command",
    content = "input",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum Command {
    CreateLedger(CreateLedger),
    ApplyLedgerBatch(ApplyLedgerBatch),
    Purge(PurgeLedger),
}
impl Command {
    pub const fn guard(&self) -> &WorkspaceGuard {
        match self {
            Self::CreateLedger(value) => value.guard(),
            Self::ApplyLedgerBatch(value) => value.guard(),
            Self::Purge(value) => value.guard(),
        }
    }
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "result",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum CommandResult {
    LedgerCreated {
        ledger: LedgerRevisionPath,
        guard: WorkspaceGuard,
    },
    BatchApplied {
        ledger: LedgerRevisionPath,
        defects: Vec<DefectRevisionPath>,
        guard: WorkspaceGuard,
    },
    Purged {
        target: PurgeTarget,
        guard: WorkspaceGuard,
    },
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LedgerQuery {
    path: LedgerPath,
    revision: Option<LogicalRevision>,
}
impl LedgerQuery {
    pub const fn new(path: LedgerPath, revision: Option<LogicalRevision>) -> Self {
        Self { path, revision }
    }
    pub const fn path(&self) -> &LedgerPath {
        &self.path
    }
    pub const fn revision(&self) -> Option<LogicalRevision> {
        self.revision
    }
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", schemars(with = "TablePageQueryWire"))]
pub struct TablePageQuery {
    guard: WorkspaceGuard,
    ledger: LedgerPath,
    after: Option<DefectCode>,
    limit: usize,
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TablePageQueryWire {
    guard: WorkspaceGuard,
    ledger: LedgerPath,
    after: Option<DefectCode>,
    limit: usize,
}

impl<'de> Deserialize<'de> for TablePageQuery {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = TablePageQueryWire::deserialize(deserializer)?;
        Self::new(wire.guard, wire.ledger, wire.after, wire.limit).map_err(de::Error::custom)
    }
}
impl TablePageQuery {
    pub fn new(
        guard: WorkspaceGuard,
        ledger: LedgerPath,
        after: Option<DefectCode>,
        limit: usize,
    ) -> Result<Self> {
        if limit == 0 {
            return Err(invalid("table page limit must be positive"));
        }
        Ok(Self {
            guard,
            ledger,
            after,
            limit,
        })
    }
    pub const fn guard(&self) -> &WorkspaceGuard {
        &self.guard
    }
    pub const fn ledger(&self) -> &LedgerPath {
        &self.ledger
    }
    pub const fn after(&self) -> Option<DefectCode> {
        self.after
    }
    pub const fn limit(&self) -> usize {
        self.limit
    }
}

/// Lexical workspace-name discovery query.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkspacePageQuery {
    after: Option<WorkspaceName>,
    limit: WorkspacePageSize,
}

impl WorkspacePageQuery {
    pub const fn new(after: Option<WorkspaceName>, limit: WorkspacePageSize) -> Self {
        Self { after, limit }
    }

    pub const fn after(&self) -> Option<&WorkspaceName> {
        self.after.as_ref()
    }

    pub const fn limit(&self) -> WorkspacePageSize {
        self.limit
    }
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "query",
    content = "input",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum Query {
    WorkspacePage(WorkspacePageQuery),
    Workspace(WorkspaceName),
    Ledger(LedgerQuery),
    Defect(DefectRevisionPath),
    TablePage(TablePageQuery),
    PurgePreview(PurgeTarget),
}

/// One bounded lexical page of workspace names.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", schemars(with = "WorkspacePageWire"))]
pub struct WorkspacePage {
    workspaces: Vec<WorkspaceName>,
    next_after: Option<WorkspaceName>,
}

impl WorkspacePage {
    pub fn new(workspaces: Vec<WorkspaceName>, next_after: Option<WorkspaceName>) -> Result<Self> {
        if workspaces.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err(invalid(
                "workspace page names must be strictly sorted and unique",
            ));
        }
        if let Some(cursor) = &next_after
            && workspaces.last() != Some(cursor)
        {
            return Err(invalid(
                "workspace page next cursor must equal its last returned name",
            ));
        }
        Ok(Self {
            workspaces,
            next_after,
        })
    }

    pub fn workspaces(&self) -> &[WorkspaceName] {
        &self.workspaces
    }

    pub const fn next_after(&self) -> Option<&WorkspaceName> {
        self.next_after.as_ref()
    }
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkspacePageWire {
    workspaces: Vec<WorkspaceName>,
    next_after: Option<WorkspaceName>,
}

impl<'de> Deserialize<'de> for WorkspacePage {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = WorkspacePageWire::deserialize(deserializer)?;
        Self::new(wire.workspaces, wire.next_after).map_err(de::Error::custom)
    }
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceView {
    guard: WorkspaceGuard,
    ledgers: Vec<LedgerRevisionPath>,
}
impl WorkspaceView {
    pub const fn guard(&self) -> &WorkspaceGuard {
        &self.guard
    }
    pub fn ledgers(&self) -> &[LedgerRevisionPath] {
        &self.ledgers
    }
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LedgerView {
    revision: LedgerRevisionPath,
    definition: LedgerDefinition,
}
impl LedgerView {
    pub const fn revision(&self) -> &LedgerRevisionPath {
        &self.revision
    }
    pub const fn definition(&self) -> &LedgerDefinition {
        &self.definition
    }
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DefectView {
    revision: DefectRevisionPath,
    row: DefectRow,
}
impl DefectView {
    pub const fn revision(&self) -> &DefectRevisionPath {
        &self.revision
    }
    pub const fn row(&self) -> &DefectRow {
        &self.row
    }
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum ProgressValue {
    Boolean(bool),
    Choice(ChoiceValue),
    Unset,
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProgressCount {
    column: ColumnKey,
    value: ProgressValue,
    count: usize,
}
impl ProgressCount {
    pub const fn column(&self) -> &ColumnKey {
        &self.column
    }
    pub const fn value(&self) -> &ProgressValue {
        &self.value
    }
    pub const fn count(&self) -> usize {
        self.count
    }
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TablePage {
    guard: WorkspaceGuard,
    ledger: LedgerRevisionPath,
    rows: Vec<DefectView>,
    next_after: Option<DefectCode>,
    progress: Vec<ProgressCount>,
}
impl TablePage {
    pub(crate) fn into_navigation(
        self,
        definition: LedgerDefinition,
    ) -> Result<crate::LedgerTable> {
        let next = self
            .next_after
            .map(|after| {
                crate::LedgerTableCursor::new(self.guard.clone(), self.ledger.clone(), after)
            })
            .transpose()?;
        Ok(crate::LedgerTable::new(
            self.guard,
            self.ledger,
            definition,
            self.rows,
            next,
            self.progress,
        ))
    }

    pub const fn guard(&self) -> &WorkspaceGuard {
        &self.guard
    }
    pub const fn ledger(&self) -> &LedgerRevisionPath {
        &self.ledger
    }
    pub fn rows(&self) -> &[DefectView] {
        &self.rows
    }
    pub const fn next_after(&self) -> Option<DefectCode> {
        self.next_after
    }
    pub fn progress(&self) -> &[ProgressCount] {
        &self.progress
    }
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PurgePreview {
    guard: WorkspaceGuard,
    target: PurgeTarget,
    ledger_revisions: usize,
    defects: usize,
    defect_revisions: usize,
    orphaned_documents: usize,
}
impl PurgePreview {
    pub const fn guard(&self) -> &WorkspaceGuard {
        &self.guard
    }
    pub const fn target(&self) -> &PurgeTarget {
        &self.target
    }
    pub const fn ledger_revisions(&self) -> usize {
        self.ledger_revisions
    }
    pub const fn defects(&self) -> usize {
        self.defects
    }
    pub const fn defect_revisions(&self) -> usize {
        self.defect_revisions
    }
    pub const fn orphaned_documents(&self) -> usize {
        self.orphaned_documents
    }
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "result",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum QueryResult {
    WorkspacePage(WorkspacePage),
    Workspace(WorkspaceView),
    Ledger(LedgerView),
    Defect(DefectView),
    TablePage(TablePage),
    PurgePreview(PurgePreview),
}

pub(crate) fn workspace_page(
    workspaces: Vec<WorkspaceName>,
    next_after: Option<WorkspaceName>,
) -> Result<WorkspacePage> {
    WorkspacePage::new(workspaces, next_after)
}

pub(crate) fn workspace_view(
    guard: WorkspaceGuard,
    ledgers: Vec<LedgerRevisionPath>,
) -> WorkspaceView {
    WorkspaceView { guard, ledgers }
}
pub(crate) fn ledger_view(
    revision: LedgerRevisionPath,
    definition: LedgerDefinition,
) -> LedgerView {
    LedgerView {
        revision,
        definition,
    }
}
pub(crate) fn defect_view(revision: DefectRevisionPath, row: DefectRow) -> DefectView {
    DefectView { revision, row }
}
pub(crate) fn table_page(
    guard: WorkspaceGuard,
    ledger: LedgerRevisionPath,
    rows: Vec<DefectView>,
    next_after: Option<DefectCode>,
    progress: Vec<ProgressCount>,
) -> TablePage {
    TablePage {
        guard,
        ledger,
        rows,
        next_after,
        progress,
    }
}
pub(crate) fn progress_count(
    column: ColumnKey,
    value: ProgressValue,
    count: usize,
) -> ProgressCount {
    ProgressCount {
        column,
        value,
        count,
    }
}
pub(crate) fn purge_preview(
    guard: WorkspaceGuard,
    target: PurgeTarget,
    ledger_revisions: usize,
    defects: usize,
    defect_revisions: usize,
    orphaned_documents: usize,
) -> PurgePreview {
    PurgePreview {
        guard,
        target,
        ledger_revisions,
        defects,
        defect_revisions,
        orphaned_documents,
    }
}
