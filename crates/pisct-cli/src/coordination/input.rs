use super::output::{Failure, Result};
use serde::de::DeserializeOwned;
use std::{fs::File, io::Read, path::Path};

// A transport/file bound, not a replacement for owner semantic limits.
const MAX_INPUT_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Default)]
pub(super) struct Inputs {
    stdin_used: bool,
}

impl Inputs {
    pub(super) fn bytes(&mut self, path: &Path) -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        let mut reader: Box<dyn Read> = if path == Path::new("-") {
            if self.stdin_used {
                return Err(Failure::input("stdin '-' can supply only one input file"));
            }
            self.stdin_used = true;
            Box::new(std::io::stdin())
        } else {
            let file = File::open(path).map_err(|error| {
                Failure::input(format!("cannot open input {}: {error}", path.display()))
            })?;
            let metadata = file
                .metadata()
                .map_err(|error| Failure::input(error.to_string()))?;
            if !metadata.is_file() || metadata.len() > MAX_INPUT_BYTES {
                return Err(Failure::input(
                    "input must be a regular file of at most 64 MiB",
                ));
            }
            Box::new(file)
        };
        reader
            .by_ref()
            .take(MAX_INPUT_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| Failure::input(format!("cannot read input: {error}")))?;
        if bytes.len() as u64 > MAX_INPUT_BYTES {
            return Err(Failure::input(
                "input exceeds 64 MiB; nothing was submitted",
            ));
        }
        Ok(bytes)
    }

    pub(super) fn text(&mut self, path: &Path) -> Result<String> {
        String::from_utf8(self.bytes(path)?).map_err(|_| Failure::input("text input must be UTF-8"))
    }

    pub(super) fn json<T: DeserializeOwned>(&mut self, path: &Path) -> Result<T> {
        serde_json::from_slice(&self.bytes(path)?)
            .map_err(|error| Failure::input(format!("invalid focused JSON input: {error}")))
    }
}

pub(super) fn choice<T: DeserializeOwned>(value: &str) -> Result<T> {
    // Deserialize a scalar through its actual closed domain representation, not
    // a reconstructed command or JSON round-trip.
    T::deserialize(serde::de::value::StrDeserializer::<serde::de::value::Error>::new(value))
        .map_err(|error| Failure::input(error.to_string()))
}
