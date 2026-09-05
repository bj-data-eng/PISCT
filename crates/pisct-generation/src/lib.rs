#![forbid(unsafe_code)]
#![doc = include_str!("../README.md")]

mod error;
mod render;

pub use error::{GenerationError, GenerationErrorKind};
pub use render::render;

/// The positive, non-persisted bound on the complete UTF-8 Markdown document.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GenerationLimits {
    max_output_bytes: usize,
}

impl GenerationLimits {
    /// Constructs an output-byte limit. Zero does not permit a document.
    pub fn new(max_output_bytes: usize) -> Result<Self, GenerationError> {
        if max_output_bytes == 0 {
            return Err(GenerationError::invalid_limit());
        }
        Ok(Self { max_output_bytes })
    }

    /// Returns the maximum encoded UTF-8 output bytes, including generated framing.
    #[must_use]
    pub const fn max_output_bytes(self) -> usize {
        self.max_output_bytes
    }
}

impl Default for GenerationLimits {
    fn default() -> Self {
        Self {
            max_output_bytes: 64 * 1024 * 1024,
        }
    }
}

/// A complete generated document, never a truncated or partially rendered result.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GeneratedMarkdown {
    markdown: String,
    document_count: usize,
}

impl GeneratedMarkdown {
    /// Borrows the complete canonical UTF-8 Markdown.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.markdown
    }

    /// Transfers ownership of the complete Markdown text.
    #[must_use]
    pub fn into_string(self) -> String {
        self.markdown
    }

    /// Returns the encoded output bytes, including the warning and all appendices.
    #[must_use]
    pub fn byte_count(&self) -> usize {
        self.markdown.len()
    }

    /// Counts selected planning documents, excluding historical clause excerpts.
    #[must_use]
    pub const fn document_count(&self) -> usize {
        self.document_count
    }
}
