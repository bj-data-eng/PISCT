//! Session-local presentation replacement, separate from authoritative revisions.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct LoadId {
    pub(crate) navigation: u64,
    pub(crate) connection: u64,
}

pub(crate) struct Refresh<T> {
    pub(crate) navigation: u64,
    pub(crate) connection: u64,
    pub(crate) current: Option<T>,
    pub(crate) pending: Option<T>,
    pub(crate) stale: bool,
}

impl<T> Default for Refresh<T> {
    fn default() -> Self {
        Self {
            navigation: 0,
            connection: 0,
            current: None,
            pending: None,
            stale: true,
        }
    }
}

impl<T> Refresh<T> {
    pub(crate) fn accept(&mut self, id: LoadId, value: T, selection_active: bool) -> bool {
        if id.navigation != self.navigation || id.connection != self.connection {
            return false;
        }
        self.pending = Some(value);
        self.settle(selection_active);
        true
    }

    pub(crate) fn settle(&mut self, selection_active: bool) {
        if !selection_active && let Some(value) = self.pending.take() {
            self.current = Some(value);
            self.stale = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn late_navigation_and_connection_results_cannot_replace_current_view() {
        let mut state = Refresh {
            navigation: 4,
            connection: 3,
            current: Some("new"),
            ..Refresh::default()
        };
        assert!(!state.accept(
            LoadId {
                navigation: 3,
                connection: 3
            },
            "old navigation",
            false
        ));
        assert!(!state.accept(
            LoadId {
                navigation: 4,
                connection: 2
            },
            "old connection",
            false
        ));
        assert_eq!(state.current, Some("new"));
        assert!(state.accept(
            LoadId {
                navigation: 4,
                connection: 3
            },
            "fresh",
            false
        ));
        assert_eq!(state.current, Some("fresh"));
        assert!(!state.stale);
    }

    #[test]
    fn active_selection_defers_swap_until_released() {
        let mut state = Refresh {
            current: Some("being read"),
            ..Refresh::default()
        };
        assert!(state.accept(
            LoadId {
                navigation: 0,
                connection: 0
            },
            "updated",
            true
        ));
        assert_eq!(state.current, Some("being read"));
        assert_eq!(state.pending, Some("updated"));
        state.settle(true);
        assert_eq!(state.current, Some("being read"));
        state.settle(false);
        assert_eq!(state.current, Some("updated"));
        assert!(state.pending.is_none());
    }
}
