pub struct SimulatedState {
    pub generation: u64,
    pub label: &'static str,
}

pub const BASELINE: SimulatedState = SimulatedState {
    generation: 0,
    label: "baseline",
};
