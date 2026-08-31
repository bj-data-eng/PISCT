use std::{error::Error, fmt};

pub(crate) const REQUEST_MAGIC: [u8; 8] = *b"PISCTREQ";
pub(crate) const ACKNOWLEDGEMENT_MAGIC: [u8; 8] = *b"PISCTACK";
pub(crate) const FRAME_LEN: usize = 42;
const SCHEMA: u16 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ProtocolError;

impl fmt::Display for ProtocolError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("runtime authentication frame is invalid")
    }
}

impl Error for ProtocolError {}

pub(crate) fn encode_request(generation: &[u8; 32]) -> [u8; FRAME_LEN] {
    encode(REQUEST_MAGIC, generation)
}

pub(crate) fn encode_acknowledgement(generation: &[u8; 32]) -> [u8; FRAME_LEN] {
    encode(ACKNOWLEDGEMENT_MAGIC, generation)
}

fn encode(magic: [u8; 8], generation: &[u8; 32]) -> [u8; FRAME_LEN] {
    let mut frame = [0_u8; FRAME_LEN];
    frame[..8].copy_from_slice(&magic);
    frame[8..10].copy_from_slice(&SCHEMA.to_be_bytes());
    frame[10..].copy_from_slice(generation);
    frame
}

pub(crate) fn verify_request(
    input: &[u8],
    expected_generation: &[u8; 32],
) -> Result<(), ProtocolError> {
    verify(input, REQUEST_MAGIC, expected_generation)
}

pub(crate) fn verify_acknowledgement(
    input: &[u8],
    expected_generation: &[u8; 32],
) -> Result<(), ProtocolError> {
    verify(input, ACKNOWLEDGEMENT_MAGIC, expected_generation)
}

fn verify(
    input: &[u8],
    expected_magic: [u8; 8],
    expected_generation: &[u8; 32],
) -> Result<(), ProtocolError> {
    let prefix = input.get(..FRAME_LEN).ok_or(ProtocolError)?;
    if prefix[..8] != expected_magic || prefix[8..10] != SCHEMA.to_be_bytes() {
        return Err(ProtocolError);
    }
    let difference = prefix[10..]
        .iter()
        .zip(expected_generation)
        .fold(0_u8, |difference, (actual, expected)| {
            difference | (actual ^ expected)
        });
    if difference != 0 {
        return Err(ProtocolError);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        ACKNOWLEDGEMENT_MAGIC, FRAME_LEN, REQUEST_MAGIC, encode_acknowledgement, encode_request,
        verify_acknowledgement, verify_request,
    };

    const GENERATION: [u8; 32] = [0x5a; 32];

    #[test]
    fn request_and_acknowledgement_are_distinct_fixed_42_byte_frames() {
        let request = encode_request(&GENERATION);
        let acknowledgement = encode_acknowledgement(&GENERATION);

        assert_eq!(FRAME_LEN, 42);
        assert_eq!(&request[..8], &REQUEST_MAGIC);
        assert_eq!(&acknowledgement[..8], &ACKNOWLEDGEMENT_MAGIC);
        assert_ne!(REQUEST_MAGIC, ACKNOWLEDGEMENT_MAGIC);
        assert_eq!(&request[8..10], &1_u16.to_be_bytes());
        assert_eq!(&request[10..], &GENERATION);
        assert!(verify_request(&request, &GENERATION).is_ok());
        assert!(verify_acknowledgement(&acknowledgement, &GENERATION).is_ok());
    }

    #[test]
    fn verification_accepts_a_valid_prefix_without_consuming_pipelined_bytes() {
        let mut pipelined = encode_request(&GENERATION).to_vec();
        pipelined.extend_from_slice(b"opaque host bytes");

        assert!(verify_request(&pipelined, &GENERATION).is_ok());
        assert_eq!(&pipelined[FRAME_LEN..], b"opaque host bytes");
    }

    #[test]
    fn verification_rejects_short_wrong_kind_schema_and_generation() {
        let request = encode_request(&GENERATION);
        let acknowledgement = encode_acknowledgement(&GENERATION);
        let mut wrong_schema = request;
        wrong_schema[9] = 2;
        let mut wrong_generation = request;
        wrong_generation[10] ^= 1;

        assert!(verify_request(&request[..FRAME_LEN - 1], &GENERATION).is_err());
        assert!(verify_request(&acknowledgement, &GENERATION).is_err());
        assert!(verify_request(&wrong_schema, &GENERATION).is_err());
        assert!(verify_request(&wrong_generation, &GENERATION).is_err());
    }
}
