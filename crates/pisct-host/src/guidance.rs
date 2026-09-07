use pisct_core::{ACTIVE_GUIDANCE_IDS, GuidanceId};

macro_rules! guidance_registry {
    ($($id:ident => $skill:literal),+ $(,)?) => {
        const GUIDANCE_REGISTRY: &[(GuidanceId, &str)] = &[
            $((GuidanceId::$id, $skill),)+
        ];

        /// Resolve stable domain guidance through the application's single skill mapping.
        pub fn skill_name(id: GuidanceId) -> Option<&'static str> {
            GUIDANCE_REGISTRY
                .iter()
                .find_map(|(registered, skill)| (*registered == id).then_some(*skill))
        }
    };
}

// This invocation is the sole owner of user-facing skill spellings in the
// standalone host. Core persists only the stable logical GuidanceId.
guidance_registry! {
    Workflow => "pisct:plane-coordination",
    Versioning => "pisct:versioning",
}

const fn same_bytes(left: &str, right: &str) -> bool {
    let left = left.as_bytes();
    let right = right.as_bytes();
    if left.len() != right.len() {
        return false;
    }
    let mut index = 0;
    while index < left.len() {
        if left[index] != right[index] {
            return false;
        }
        index += 1;
    }
    true
}

const fn valid_skill_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    const PREFIX_LEN: usize = 6;
    if bytes.len() <= PREFIX_LEN
        || bytes[0] != b'p'
        || bytes[1] != b'i'
        || bytes[2] != b's'
        || bytes[3] != b'c'
        || bytes[4] != b't'
        || bytes[5] != b':'
    {
        return false;
    }
    if bytes[PREFIX_LEN] == b'-' || bytes[bytes.len() - 1] == b'-' {
        return false;
    }
    let mut index = PREFIX_LEN;
    let mut prior_hyphen = false;
    while index < bytes.len() {
        let byte = bytes[index];
        let valid = byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-';
        if !valid || (byte == b'-' && prior_hyphen) {
            return false;
        }
        prior_hyphen = byte == b'-';
        index += 1;
    }
    true
}

const fn registry_is_closed() -> bool {
    let mut index = 0;
    while index < GUIDANCE_REGISTRY.len() {
        let (id, name) = GUIDANCE_REGISTRY[index];
        if !valid_skill_name(name) {
            return false;
        }
        let mut prior = 0;
        while prior < index {
            if GUIDANCE_REGISTRY[prior].0 as u8 == id as u8
                || same_bytes(GUIDANCE_REGISTRY[prior].1, name)
            {
                return false;
            }
            prior += 1;
        }
        index += 1;
    }
    if GUIDANCE_REGISTRY.len() != ACTIVE_GUIDANCE_IDS.len() {
        return false;
    }
    index = 0;
    while index < ACTIVE_GUIDANCE_IDS.len() {
        let required = ACTIVE_GUIDANCE_IDS[index];
        let mut found = false;
        let mut registered = 0;
        while registered < GUIDANCE_REGISTRY.len() {
            if GUIDANCE_REGISTRY[registered].0 as u8 == required as u8 {
                found = true;
                break;
            }
            registered += 1;
        }
        if !found {
            return false;
        }
        index += 1;
    }
    true
}

const _: () = assert!(registry_is_closed());

#[cfg(test)]
fn validate() -> Result<(), &'static str> {
    registry_is_closed()
        .then_some(())
        .ok_or("host guidance registry does not exactly cover active core guidance")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_is_exhaustive_unique_and_canonical() {
        validate().expect("closed guidance registry");
        assert_eq!(GUIDANCE_REGISTRY.len(), ACTIVE_GUIDANCE_IDS.len());
        for required in ACTIVE_GUIDANCE_IDS {
            assert!(skill_name(*required).is_some());
        }
    }
}
