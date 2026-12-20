use ironsmith::{ObjectId, game_state::Target};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Pass,
    Done,
    CastVia(ObjectId, u8),
    LandBack(ObjectId),
    Cast(ObjectId),
    Activate(ObjectId, usize),
    Land(ObjectId),
    Target(Target),
    Card(ObjectId),
    Mode(usize),
    Yes(bool),
    Number(u32),
    Attack(ObjectId, bool),
    Block(ObjectId, Option<ObjectId>),
}
#[derive(Clone, Copy)]
#[allow(dead_code)] // Only the standalone actor reads the complete choice set.
pub struct Sequence<'a> {
    pub offered: &'a [Item],
    pub prior: &'a [Item],
    pub min: usize,
    pub max: usize,
}
/// Public priority bookkeeping needed by the flat observation. Held separately
/// for the live controller and each sampled branch.
#[derive(Default, Clone, Copy)]
pub struct Observation {
    pub passed: bool,
    pub cast: Option<ObjectId>,
    pub origin: Option<ironsmith::Zone>,
    pub activation: Option<ObjectId>,
    pub ability: usize,
}
impl Observation {
    pub fn at(state: &ironsmith::PriorityLoopState) -> Self {
        Self {
            passed: state.priority_tracker_snapshot().0 > 0,
            origin: state.pending_cast.as_ref().map(|c| c.from_zone),
            cast: state.pending_cast.as_ref().map(|c| c.spell_id),
            ability: state
                .pending_activation
                .as_ref()
                .map_or(0, |a| a.ability_index),
            activation: state.pending_activation.as_ref().map(|a| a.source),
        }
    }
}
