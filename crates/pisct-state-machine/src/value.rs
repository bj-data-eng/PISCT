//! Closed, totally ordered values used by compiled programs.

use std::error::Error;
use std::fmt;

const CODEC_MAGIC: &[u8; 4] = b"PSMV";
const CODEC_VERSION: u8 = 1;
const MAX_CODEC_DEPTH: usize = 128;

/// The closed schema of values admitted by a compiled program.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum ValueType {
    /// A Boolean.
    Bool,
    /// A signed 64-bit integer.
    I64,
    /// An unsigned 64-bit integer.
    U64,
    /// Exact UTF-8 text. No implicit Unicode normalization is performed.
    Text,
    /// An exact byte string.
    Bytes,
    /// A fixed-length product.
    Tuple(Vec<ValueType>),
    /// A macro-declared semantic newtype.
    Newtype {
        /// Stable type identity.
        name: String,
        /// Wrapped type.
        inner: Box<ValueType>,
    },
    /// A macro-declared record.
    Record {
        /// Stable type identity.
        name: String,
        /// Ordered field schema.
        fields: Vec<(String, ValueType)>,
    },
    /// A macro-declared closed enumeration.
    Enum {
        /// Stable type identity.
        name: String,
        /// Declaration-ordered variant identities.
        variants: Vec<String>,
    },
}

/// One owned canonical value.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Value {
    /// A Boolean.
    Bool(bool),
    /// A signed integer.
    I64(i64),
    /// An unsigned integer.
    U64(u64),
    /// Exact UTF-8 text.
    Text(String),
    /// Exact bytes.
    Bytes(Vec<u8>),
    /// A fixed-length product.
    Tuple(Vec<Value>),
    /// A semantic newtype value.
    Newtype {
        /// Stable type identity.
        type_name: String,
        /// Wrapped value.
        value: Box<Value>,
    },
    /// A semantic record value.
    Record {
        /// Stable type identity.
        type_name: String,
        /// Declaration-ordered fields.
        fields: Vec<Value>,
    },
    /// A semantic enum value.
    Enum {
        /// Stable type identity.
        type_name: String,
        /// Declaration-order variant index.
        variant: u16,
    },
}

impl Value {
    /// Encode one value with the stable, versioned canonical wire format.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut output = Vec::new();
        output.extend_from_slice(CODEC_MAGIC);
        output.push(CODEC_VERSION);
        self.canonical_bytes(&mut output);
        output
    }

    /// Strictly decode one complete canonical value.
    ///
    /// Unknown versions/tags, malformed lengths, invalid UTF-8, excessive
    /// nesting, trailing bytes, and noncanonical encodings are rejected.
    pub fn decode(bytes: &[u8]) -> Result<Self, ValueCodecError> {
        if bytes.len() < CODEC_MAGIC.len() + 1 || &bytes[..CODEC_MAGIC.len()] != CODEC_MAGIC {
            return Err(ValueCodecError::InvalidHeader);
        }
        let version = bytes[CODEC_MAGIC.len()];
        if version != CODEC_VERSION {
            return Err(ValueCodecError::UnsupportedVersion(version));
        }
        let mut cursor = CODEC_MAGIC.len() + 1;
        let value = decode_value(bytes, &mut cursor, 0)?;
        if cursor != bytes.len() {
            return Err(ValueCodecError::TrailingBytes);
        }
        if value.encode() != bytes {
            return Err(ValueCodecError::NonCanonical);
        }
        Ok(value)
    }

    pub(crate) fn canonical_bytes(&self, output: &mut Vec<u8>) {
        match self {
            Self::Bool(value) => {
                output.push(0);
                output.push(u8::from(*value));
            }
            Self::I64(value) => {
                output.push(1);
                output.extend_from_slice(&value.to_be_bytes());
            }
            Self::U64(value) => {
                output.push(2);
                output.extend_from_slice(&value.to_be_bytes());
            }
            Self::Text(value) => {
                output.push(3);
                encode_bytes(value.as_bytes(), output);
            }
            Self::Bytes(value) => {
                output.push(4);
                encode_bytes(value, output);
            }
            Self::Tuple(values) => {
                output.push(5);
                encode_len(values.len(), output);
                for value in values {
                    value.canonical_bytes(output);
                }
            }
            Self::Newtype { type_name, value } => {
                output.push(6);
                encode_bytes(type_name.as_bytes(), output);
                value.canonical_bytes(output);
            }
            Self::Record { type_name, fields } => {
                output.push(7);
                encode_bytes(type_name.as_bytes(), output);
                encode_len(fields.len(), output);
                for value in fields {
                    value.canonical_bytes(output);
                }
            }
            Self::Enum { type_name, variant } => {
                output.push(8);
                encode_bytes(type_name.as_bytes(), output);
                output.extend_from_slice(&variant.to_be_bytes());
            }
        }
    }

    pub(crate) fn conforms_to(&self, expected: &ValueType) -> bool {
        match (self, expected) {
            (Self::Bool(_), ValueType::Bool)
            | (Self::I64(_), ValueType::I64)
            | (Self::U64(_), ValueType::U64)
            | (Self::Text(_), ValueType::Text)
            | (Self::Bytes(_), ValueType::Bytes) => true,
            (Self::Tuple(values), ValueType::Tuple(types)) => {
                values.len() == types.len()
                    && values
                        .iter()
                        .zip(types)
                        .all(|(value, kind)| value.conforms_to(kind))
            }
            (Self::Newtype { type_name, value }, ValueType::Newtype { name, inner }) => {
                type_name == name && value.conforms_to(inner)
            }
            (
                Self::Record { type_name, fields },
                ValueType::Record {
                    name,
                    fields: schema,
                },
            ) => {
                type_name == name
                    && fields.len() == schema.len()
                    && fields
                        .iter()
                        .zip(schema)
                        .all(|(value, (_, kind))| value.conforms_to(kind))
            }
            (Self::Enum { type_name, variant }, ValueType::Enum { name, variants }) => {
                type_name == name && usize::from(*variant) < variants.len()
            }
            _ => false,
        }
    }
}

/// Failure to decode the stable canonical value format.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ValueCodecError {
    /// Magic bytes were absent or incorrect.
    InvalidHeader,
    /// The encoded version is not supported by this crate.
    UnsupportedVersion(u8),
    /// The input ended within a value.
    UnexpectedEnd,
    /// A value tag is not defined by this format version.
    UnknownTag(u8),
    /// A Boolean payload was not exactly zero or one.
    InvalidBoolean(u8),
    /// A declared collection/string length cannot fit the remaining input.
    InvalidLength,
    /// A text payload was not valid UTF-8.
    InvalidUtf8,
    /// A hostile or malformed value exceeded the nesting limit.
    NestingLimit,
    /// Bytes remained after the one decoded value.
    TrailingBytes,
    /// The input decoded but was not the unique canonical representation.
    NonCanonical,
}

impl fmt::Display for ValueCodecError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidHeader => formatter.write_str("invalid canonical value header"),
            Self::UnsupportedVersion(version) => {
                write!(formatter, "unsupported canonical value version {version}")
            }
            Self::UnexpectedEnd => formatter.write_str("canonical value ended unexpectedly"),
            Self::UnknownTag(tag) => write!(formatter, "unknown canonical value tag {tag}"),
            Self::InvalidBoolean(value) => {
                write!(formatter, "invalid canonical Boolean payload {value}")
            }
            Self::InvalidLength => formatter.write_str("invalid canonical value length"),
            Self::InvalidUtf8 => formatter.write_str("canonical text is not valid UTF-8"),
            Self::NestingLimit => formatter.write_str("canonical value nesting limit exceeded"),
            Self::TrailingBytes => formatter.write_str("trailing bytes after canonical value"),
            Self::NonCanonical => formatter.write_str("value encoding is not canonical"),
        }
    }
}

impl Error for ValueCodecError {}

/// Failure to decode an internal value as a generated Rust type.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DecodeError {
    expected: String,
    found: Value,
}

impl DecodeError {
    /// Construct a typed boundary error.
    #[must_use]
    pub fn new(expected: impl Into<String>, found: Value) -> Self {
        Self {
            expected: expected.into(),
            found,
        }
    }

    /// Expected generated type.
    #[must_use]
    pub fn expected(&self) -> &str {
        &self.expected
    }

    /// Value that failed decoding.
    #[must_use]
    pub fn found(&self) -> &Value {
        &self.found
    }
}

impl fmt::Display for DecodeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "cannot decode {:?} as {}",
            self.found, self.expected
        )
    }
}

impl Error for DecodeError {}

/// Conversion implemented by admitted primitive and macro-generated values.
pub trait StateValue: Clone + Eq + Ord + Sized + 'static {
    /// Lower to the engine's closed canonical value.
    fn into_value(self) -> Value;

    /// Recover the generated Rust value.
    fn from_value(value: Value) -> Result<Self, DecodeError>;

    /// Return the exact schema of the value.
    fn value_type() -> ValueType;
}

macro_rules! primitive_value {
    ($rust:ty, $variant:ident, $kind:ident) => {
        impl StateValue for $rust {
            fn into_value(self) -> Value {
                Value::$variant(self)
            }

            fn from_value(value: Value) -> Result<Self, DecodeError> {
                match value {
                    Value::$variant(value) => Ok(value),
                    found => Err(DecodeError::new(stringify!($rust), found)),
                }
            }

            fn value_type() -> ValueType {
                ValueType::$kind
            }
        }
    };
}

primitive_value!(bool, Bool, Bool);
primitive_value!(i64, I64, I64);
primitive_value!(u64, U64, U64);
primitive_value!(String, Text, Text);
primitive_value!(Vec<u8>, Bytes, Bytes);

impl StateValue for () {
    fn into_value(self) -> Value {
        Value::Tuple(Vec::new())
    }

    fn from_value(value: Value) -> Result<Self, DecodeError> {
        match value {
            Value::Tuple(values) if values.is_empty() => Ok(()),
            found => Err(DecodeError::new("()", found)),
        }
    }

    fn value_type() -> ValueType {
        ValueType::Tuple(Vec::new())
    }
}

macro_rules! tuple_value {
    ($($type:ident:$index:tt),+ $(,)?) => {
        impl<$($type: StateValue),+> StateValue for ($($type,)+) {
            fn into_value(self) -> Value {
                Value::Tuple(vec![$(self.$index.into_value()),+])
            }

            fn from_value(value: Value) -> Result<Self, DecodeError> {
                match value {
                    Value::Tuple(values) if values.len() == tuple_value!(@count $($type),+) => {
                        let mut values = values.into_iter();
                        Ok(($(
                            $type::from_value(values.next().expect("tuple arity checked"))?,
                        )+))
                    }
                    found => Err(DecodeError::new(stringify!(($($type,)+)), found)),
                }
            }

            fn value_type() -> ValueType {
                ValueType::Tuple(vec![$($type::value_type()),+])
            }
        }
    };
    (@count $first:ident $(,$rest:ident)*) => {
        1_usize $(+ { let _ = stringify!($rest); 1_usize })*
    };
}

tuple_value!(A:0);
tuple_value!(A:0, B:1);
tuple_value!(A:0, B:1, C:2);
tuple_value!(A:0, B:1, C:2, D:3);
tuple_value!(A:0, B:1, C:2, D:3, E:4);
tuple_value!(A:0, B:1, C:2, D:3, E:4, F:5);
tuple_value!(A:0, B:1, C:2, D:3, E:4, F:5, G:6);
tuple_value!(A:0, B:1, C:2, D:3, E:4, F:5, G:6, H:7);
tuple_value!(A:0, B:1, C:2, D:3, E:4, F:5, G:6, H:7, I:8);
tuple_value!(A:0, B:1, C:2, D:3, E:4, F:5, G:6, H:7, I:8, J:9);
tuple_value!(A:0, B:1, C:2, D:3, E:4, F:5, G:6, H:7, I:8, J:9, K:10);
tuple_value!(A:0, B:1, C:2, D:3, E:4, F:5, G:6, H:7, I:8, J:9, K:10, L:11);

fn encode_len(length: usize, output: &mut Vec<u8>) {
    output.extend_from_slice(&(length as u64).to_be_bytes());
}

fn encode_bytes(bytes: &[u8], output: &mut Vec<u8>) {
    encode_len(bytes.len(), output);
    output.extend_from_slice(bytes);
}

fn decode_value(bytes: &[u8], cursor: &mut usize, depth: usize) -> Result<Value, ValueCodecError> {
    if depth > MAX_CODEC_DEPTH {
        return Err(ValueCodecError::NestingLimit);
    }
    let tag = read_byte(bytes, cursor)?;
    match tag {
        0 => match read_byte(bytes, cursor)? {
            0 => Ok(Value::Bool(false)),
            1 => Ok(Value::Bool(true)),
            value => Err(ValueCodecError::InvalidBoolean(value)),
        },
        1 => Ok(Value::I64(i64::from_be_bytes(read_array(bytes, cursor)?))),
        2 => Ok(Value::U64(u64::from_be_bytes(read_array(bytes, cursor)?))),
        3 => String::from_utf8(read_blob(bytes, cursor)?.to_vec())
            .map(Value::Text)
            .map_err(|_| ValueCodecError::InvalidUtf8),
        4 => Ok(Value::Bytes(read_blob(bytes, cursor)?.to_vec())),
        5 => {
            let length = read_collection_length(bytes, cursor)?;
            let mut values = Vec::with_capacity(length);
            for _ in 0..length {
                values.push(decode_value(bytes, cursor, depth + 1)?);
            }
            Ok(Value::Tuple(values))
        }
        6 => {
            let type_name = read_text(bytes, cursor)?;
            let value = decode_value(bytes, cursor, depth + 1)?;
            Ok(Value::Newtype {
                type_name,
                value: Box::new(value),
            })
        }
        7 => {
            let type_name = read_text(bytes, cursor)?;
            let length = read_collection_length(bytes, cursor)?;
            let mut fields = Vec::with_capacity(length);
            for _ in 0..length {
                fields.push(decode_value(bytes, cursor, depth + 1)?);
            }
            Ok(Value::Record { type_name, fields })
        }
        8 => Ok(Value::Enum {
            type_name: read_text(bytes, cursor)?,
            variant: u16::from_be_bytes(read_array(bytes, cursor)?),
        }),
        unknown => Err(ValueCodecError::UnknownTag(unknown)),
    }
}

fn read_byte(bytes: &[u8], cursor: &mut usize) -> Result<u8, ValueCodecError> {
    let value = bytes
        .get(*cursor)
        .copied()
        .ok_or(ValueCodecError::UnexpectedEnd)?;
    *cursor += 1;
    Ok(value)
}

fn read_array<const N: usize>(
    bytes: &[u8],
    cursor: &mut usize,
) -> Result<[u8; N], ValueCodecError> {
    let end = cursor
        .checked_add(N)
        .ok_or(ValueCodecError::InvalidLength)?;
    let value = bytes
        .get(*cursor..end)
        .ok_or(ValueCodecError::UnexpectedEnd)?
        .try_into()
        .expect("slice length is exact");
    *cursor = end;
    Ok(value)
}

fn read_blob<'a>(bytes: &'a [u8], cursor: &mut usize) -> Result<&'a [u8], ValueCodecError> {
    let length = u64::from_be_bytes(read_array(bytes, cursor)?);
    let length = usize::try_from(length).map_err(|_| ValueCodecError::InvalidLength)?;
    let end = cursor
        .checked_add(length)
        .ok_or(ValueCodecError::InvalidLength)?;
    let value = bytes
        .get(*cursor..end)
        .ok_or(ValueCodecError::InvalidLength)?;
    *cursor = end;
    Ok(value)
}

fn read_collection_length(bytes: &[u8], cursor: &mut usize) -> Result<usize, ValueCodecError> {
    let length = u64::from_be_bytes(read_array(bytes, cursor)?);
    let length = usize::try_from(length).map_err(|_| ValueCodecError::InvalidLength)?;
    if length > bytes.len().saturating_sub(*cursor) {
        return Err(ValueCodecError::InvalidLength);
    }
    Ok(length)
}

fn read_text(bytes: &[u8], cursor: &mut usize) -> Result<String, ValueCodecError> {
    String::from_utf8(read_blob(bytes, cursor)?.to_vec()).map_err(|_| ValueCodecError::InvalidUtf8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primitive_tags_prevent_cross_type_collisions() {
        let mut signed = Vec::new();
        Value::I64(1).canonical_bytes(&mut signed);
        let mut unsigned = Vec::new();
        Value::U64(1).canonical_bytes(&mut unsigned);
        assert_ne!(signed, unsigned);
    }

    #[test]
    fn tuple_round_trip_is_typed() {
        let value = ("a".to_owned(), 3_u64);
        let encoded = value.clone().into_value();
        assert_eq!(<(String, u64)>::from_value(encoded).unwrap(), value);
    }

    #[test]
    fn canonical_codec_round_trips_nested_closed_values() {
        let value = Value::Record {
            type_name: "example::Pair".to_owned(),
            fields: vec![
                Value::Tuple(vec![Value::Text("x".to_owned()), Value::I64(-2)]),
                Value::Bytes(vec![0, 1, 2]),
            ],
        };
        assert_eq!(Value::decode(&value.encode()).unwrap(), value);
    }

    #[test]
    fn canonical_codec_rejects_trailing_and_malformed_data() {
        let mut trailing = Value::Bool(true).encode();
        trailing.push(0);
        assert_eq!(
            Value::decode(&trailing),
            Err(ValueCodecError::TrailingBytes)
        );

        let mut invalid = Value::Bool(true).encode();
        invalid[6] = 2;
        assert_eq!(
            Value::decode(&invalid),
            Err(ValueCodecError::InvalidBoolean(2))
        );
    }
}
