//! Encoded-byte accounting for read-only navigation, never mutation results.

use std::io::{self, Write};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::ToolFailure;

/// Caller-selected successful navigation-response budget, including framing.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(transparent)]
pub(super) struct Budget(#[schemars(range(min = 1, max = 1_048_576))] u32);

impl Budget {
    pub(super) const MAX: u32 = 1_048_576;

    pub(super) const fn new(bytes: u32) -> Option<Self> {
        if bytes == 0 || bytes > Self::MAX {
            None
        } else {
            Some(Self(bytes))
        }
    }

    pub(super) const fn get(self) -> usize {
        self.0 as usize
    }
}

impl Default for Budget {
    fn default() -> Self {
        Self(65_536)
    }
}

impl<'de> Deserialize<'de> for Budget {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(u32::deserialize(deserializer)?).ok_or_else(|| {
            serde::de::Error::custom("navigation budget must be between 1 and 1048576 bytes")
        })
    }
}

/// Explicit envelope avoids flattening a closed tagged selector through Serde.
/// Exact reads retain this shape but do not apply the navigation-response cap.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct NavigationRequest<T> {
    selector: T,
    #[serde(default)]
    budget_bytes: Budget,
}

impl<T> NavigationRequest<T> {
    pub(super) fn new(selector: T) -> Self {
        Self {
            selector,
            budget_bytes: Budget::default(),
        }
    }

    pub(super) const fn with_budget(mut self, budget_bytes: Budget) -> Self {
        self.budget_bytes = budget_bytes;
        self
    }

    pub(super) const fn selector(&self) -> &T {
        &self.selector
    }

    pub(super) const fn budget_bytes(&self) -> Budget {
        self.budget_bytes
    }

    pub(super) fn into_parts(self) -> (T, Budget) {
        (self.selector, self.budget_bytes)
    }
}

/// The fixed allowance exceeds current JSON-RPC/MCP success framing. The
/// request-ID contribution is separately counted as an escaped JSON string;
/// that is conservative for numeric IDs and exact for string IDs.
const PROTOCOL_ALLOWANCE: usize = 512;

#[derive(Clone, Copy, Debug)]
pub(super) struct ResponseBudget {
    body_bytes: usize,
}

impl ResponseBudget {
    pub(super) fn new(
        budget: Budget,
        context: &pisct_mcp::ToolContext,
    ) -> Result<Self, ToolFailure> {
        Self::for_request_id(budget, &context.request_id().to_string())
    }

    fn for_request_id(budget: Budget, request_id: &str) -> Result<Self, ToolFailure> {
        let quoted_id = encoded_size(request_id, budget.get())?.ok_or_else(exhausted)?;
        let body_bytes = budget
            .get()
            .checked_sub(PROTOCOL_ALLOWANCE)
            .and_then(|remaining| remaining.checked_sub(quoted_id))
            .ok_or_else(exhausted)?;
        Ok(Self { body_bytes })
    }

    /// Counts the same adjacent-tag object emitted by the operation registry.
    /// `value` must include every metadata field and the proposed continuation.
    pub(super) fn fits<T: Serialize + ?Sized>(
        &self,
        op: &str,
        value: &T,
    ) -> Result<bool, ToolFailure> {
        #[derive(Serialize)]
        struct Operation<'a, T: ?Sized> {
            op: &'a str,
            value: &'a T,
        }
        Ok(encoded_size(&Operation { op, value }, self.body_bytes)?.is_some())
    }
}

pub(super) fn exhausted() -> ToolFailure {
    ToolFailure::resource_limit(
        "navigation response budget cannot fit its metadata and exact next entry; increase budget_bytes or use the exact read selector",
    )
}

/// Inline domain item or an explicit exact-read selector; never clipped content.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(untagged)]
pub(super) enum NavigationEntry<T, R> {
    Item(T),
    Deferred { deferred: R },
}

/// Preserve source order and consume exactly the delivered items/references.
/// `fits` must measure the complete proposed response and its next request.
pub(super) fn fit_entries<T, R>(
    entries: Vec<T>,
    mut reference: impl FnMut(&T, usize) -> Result<R, ToolFailure>,
    mut fits: impl FnMut(&[NavigationEntry<T, R>]) -> Result<bool, ToolFailure>,
) -> Result<Vec<NavigationEntry<T, R>>, ToolFailure> {
    let entries = entries
        .into_iter()
        .map(NavigationEntry::Item)
        .collect::<Vec<_>>();
    // A complete final page may be cheaper than a prefix plus a large cursor.
    if fits(&entries)? {
        return Ok(entries);
    }
    if entries.is_empty() {
        return Err(exhausted());
    }
    let mut delivered = Vec::with_capacity(entries.len());
    for (position, entry) in entries.into_iter().enumerate() {
        let NavigationEntry::Item(item) = entry else {
            unreachable!("source items are inline")
        };
        delivered.push(NavigationEntry::Item(item));
        if fits(&delivered)? {
            continue;
        }
        let NavigationEntry::Item(item) = delivered.pop().expect("just appended item") else {
            unreachable!("just appended inline item")
        };
        if !delivered.is_empty() {
            // Stop before this item. A continuation will present it first, so
            // an entry is not deferred merely because a prior item used space.
            break;
        }
        delivered.push(NavigationEntry::Deferred {
            deferred: reference(&item, position)?,
        });
        if !fits(&delivered)? {
            return Err(exhausted());
        }
    }
    Ok(delivered)
}

/// Count by streaming serialization; stop at the bound without allocating JSON.
fn encoded_size<T: Serialize + ?Sized>(
    value: &T,
    limit: usize,
) -> Result<Option<usize>, ToolFailure> {
    let mut counter = Counter {
        bytes: 0,
        limit,
        exceeded: false,
    };
    match serde_json::to_writer(&mut counter, value) {
        Ok(()) => Ok(Some(counter.bytes)),
        Err(_) if counter.exceeded => Ok(None),
        Err(error) => Err(ToolFailure::internal(format!(
            "navigation serialization failed: {error}"
        ))),
    }
}

struct Counter {
    bytes: usize,
    limit: usize,
    exceeded: bool,
}

impl Write for Counter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.limit - self.bytes {
            self.exceeded = true;
            return Err(io::Error::other("encoded navigation response limit"));
        }
        self.bytes += bytes.len();
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budget_has_closed_positive_bounds_and_default() {
        assert_eq!(Budget::default().get(), 65_536);
        assert_eq!(Budget::new(Budget::MAX).unwrap().get(), 1_048_576);
        for value in [0, Budget::MAX + 1] {
            assert!(Budget::new(value).is_none());
            assert!(serde_json::from_value::<Budget>(value.into()).is_err());
        }
        let request: NavigationRequest<bool> =
            serde_json::from_str(r#"{"selector":true}"#).unwrap();
        assert!(*request.selector());
        assert_eq!(request.budget_bytes(), Budget::default());
        assert!(
            serde_json::from_str::<NavigationRequest<bool>>(r#"{"selector":true,"extra":1}"#)
                .is_err()
        );
    }

    #[test]
    fn streaming_count_matches_json_bytes_at_n_and_n_plus_one() {
        let value =
            serde_json::json!({"body": "λ\n\"\\\u{0000}", "next": {"scope": "P01", "offset": 2}});
        let expected = serde_json::to_vec(&value).unwrap();
        assert_eq!(
            encoded_size(&value, expected.len()).unwrap(),
            Some(expected.len())
        );
        assert_eq!(encoded_size(&value, expected.len() - 1).unwrap(), None);
    }

    #[test]
    fn complete_operation_metadata_continuation_and_escaped_request_id_count() {
        let value = serde_json::json!({"rows": ["one"], "next": {"offset": 1}});
        let envelope = serde_json::json!({"op": "status", "value": value});
        let id = "string-id\n\"\\λ";
        let exact = PROTOCOL_ALLOWANCE
            + serde_json::to_vec(id).unwrap().len()
            + serde_json::to_vec(&envelope).unwrap().len();
        let budget =
            ResponseBudget::for_request_id(Budget::new(u32::try_from(exact).unwrap()).unwrap(), id)
                .unwrap();
        assert!(budget.fits("status", &value).unwrap());
        let budget = ResponseBudget::for_request_id(
            Budget::new(u32::try_from(exact - 1).unwrap()).unwrap(),
            id,
        )
        .unwrap();
        assert!(!budget.fits("status", &value).unwrap());
        assert!(ResponseBudget::for_request_id(Budget::new(1).unwrap(), id).is_err());
    }

    #[test]
    fn large_content_stops_counting_at_the_bound() {
        assert!(
            encoded_size(&"x".repeat(2 * Budget::MAX as usize), 64)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn entry_fitting_never_skips_clips_or_defers_for_only_a_full_tail() {
        let result = fit_entries(
            vec!["small".to_owned(), "large".repeat(100), "last".to_owned()],
            |_, position| Ok(position),
            |entries| Ok(encoded_size(entries, 30)?.is_some()),
        )
        .unwrap();
        assert_eq!(
            serde_json::to_value(result).unwrap(),
            serde_json::json!(["small"])
        );
        let result = fit_entries(
            vec!["large".repeat(100), "last".to_owned()],
            |_, position| Ok(position),
            |entries| Ok(encoded_size(entries, 30)?.is_some()),
        )
        .unwrap();
        assert_eq!(
            serde_json::to_value(result).unwrap(),
            serde_json::json!([{"deferred":0},"last"])
        );
        assert!(
            fit_entries(
                vec!["large".repeat(100)],
                |_, _| Ok("read"),
                |entries| Ok(encoded_size(entries, 1)?.is_some())
            )
            .is_err()
        );
    }
}
