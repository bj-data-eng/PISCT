//! Shared wire contract for launching the packaged native dashboard.

/// Exact launcher protocol revision consumed by the CLI and dashboard binaries.
pub const PROTOCOL_REVISION: u32 = 1;

/// Complete response to the dashboard compatibility probe.
pub const PROTOCOL_FRAME: &[u8] = b"PISCT-DASHBOARD-PROTOCOL 1\n";

/// Complete response after the dashboard has created its independent session.
pub const READY_FRAME: &[u8] = b"PISCT-DASHBOARD-READY 1\n";

/// Maximum accepted bytes for either closed launcher frame.
pub const FRAME_LIMIT: u64 = 64;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revision_one_owns_two_closed_bounded_frames() {
        assert_eq!(PROTOCOL_REVISION, 1);
        assert_eq!(PROTOCOL_FRAME, b"PISCT-DASHBOARD-PROTOCOL 1\n");
        assert_eq!(READY_FRAME, b"PISCT-DASHBOARD-READY 1\n");
        assert!(PROTOCOL_FRAME.len() < FRAME_LIMIT as usize);
        assert!(READY_FRAME.len() < FRAME_LIMIT as usize);
    }
}
