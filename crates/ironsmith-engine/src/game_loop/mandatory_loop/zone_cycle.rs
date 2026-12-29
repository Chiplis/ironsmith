//! CR 104.4b, 400.7. A completely forced return / exile cycle makes fresh
//! objects and trigger identities each time. Keep this proof separate from
//! ordinary repeated resolutions, which must still distinguish incarnations.
use super::{HistoricalWindow, MAX_MANDATORY_ACTION_HISTORY, object_control_fingerprint};
use crate::{
    GameState, PlayerId, Zone, effect::Effect, effects::*, game_state::StackEntry, ids::StableId,
    object::AttachmentTarget,
};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    Return,
    Reanimate,
    Exile,
    Sacrifice,
    Observer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Step {
    source: StableId,
    controller: PlayerId,
    role: Role,
}

#[derive(Clone, Debug, Default)]
pub(super) struct ZoneCycle {
    previous: Vec<Step>,
    current: Vec<Step>,
    windows: Vec<HistoricalWindow>,
}

// Admit only ancillary instructions whose outcomes cannot themselves
// choose a way out. An empty search is different from declining to find.
fn observer(game: &GameState, effect: &Effect) -> bool {
    if effect.downcast_ref::<GainLifeEffect>().is_some() {
        return true;
    }
    if let Some(players) = effect.downcast_ref::<ForPlayersEffect>() {
        let [action] = players.effects.as_slice() else {
            return false;
        };
        if action.downcast_ref::<MillEffect>().is_some() {
            // Any successful mill invalidates the boundary comparison.
            return true;
        }
        let Some(branch) = action.downcast_ref::<ConditionalEffect>() else {
            return false;
        };
        let [sequence] = branch.if_true.as_slice() else {
            return false;
        };
        let Some(sequence) = sequence.downcast_ref::<SequenceEffect>() else {
            return false;
        };
        let [choice, put, shuffle] = sequence.effects.as_slice() else {
            return false;
        };
        return branch.if_false.is_empty()
            && choice
                .downcast_ref::<ChooseObjectsEffect>()
                .is_some_and(|choice| {
                    choice.is_search
                        && choice.zone == Some(Zone::Library)
                        && choice.additional_zones.is_empty()
                        && choice.filter.card_types.contains(&crate::CardType::Land)
                        && game.players.iter().all(|p| {
                            p.library
                                .iter()
                                .all(|id| game.object(*id).is_some_and(|o| !o.is_land()))
                        })
                })
            && put.downcast_ref::<PutOntoBattlefieldEffect>().is_some()
            && shuffle.downcast_ref::<ShuffleLibraryEffect>().is_some();
    }
    false
}

// A future face may trigger something the last two rolls did not. Query
// every possible result with the actual roller and source before treating
// the roll as immaterial (an opponent's "whenever you roll" cannot match).
fn unobserved_roll(game: &GameState, entry: &StackEntry, roll: &RollDieEffect) -> bool {
    roll.player == crate::target::PlayerFilter::You
        && roll.result_modifier.is_none()
        && (1..=MAX_MANDATORY_ACTION_HISTORY as u32).contains(&roll.sides)
        && (1..=roll.sides).all(|result| {
            let event = crate::triggers::TriggerEvent::new_with_provenance(
                crate::events::other::DieRolledEvent::new(
                    entry.controller,
                    entry.object_id,
                    result,
                    roll.sides,
                ),
                Default::default(),
            );
            crate::triggers::check_triggers_checked(game, &event)
                .is_ok_and(|triggers| triggers.is_empty())
        })
}

// Resolve randomness only up to a change in the number of otherwise
// identical, ability-free tokens. A different token type or a triggered
// token on even one face invalidates the proof.
fn vanilla_token_table(rows: &[&Effect]) -> bool {
    let mut template = None;
    for row in rows {
        let Some(branch) = row.downcast_ref::<IfEffect>() else {
            return false;
        };
        if branch.then.is_empty() || !branch.else_.is_empty() {
            return false;
        }
        for effect in &branch.then {
            let Some(create) = effect.downcast_ref::<CreateTokenEffect>() else {
                return false;
            };
            if !create.token.abilities.is_empty()
                || create.dynamic_power_toughness.is_some()
                || !matches!(create.count, crate::effect::Value::Fixed(n) if n > 0)
            {
                return false;
            }
            let mut create = create.clone();
            create.count = crate::effect::Value::Fixed(1);
            create.token.card.id = Default::default();
            if template.get_or_insert_with(|| create.clone()) != &create {
                return false;
            }
        }
    }
    template.is_some()
}

fn role(game: &GameState, entry: &StackEntry, host: StableId) -> Option<Role> {
    if !entry.targets.is_empty()
        || !entry.target_assignments.is_empty()
        || entry.triggering_event.as_ref()?.kind() != crate::events::EventKind::ZoneChange
    {
        return None;
    }
    let effects = entry.ability_effects.as_ref()?.all_effects();
    if matches!(
        entry.intervening_if,
        Some(crate::ConditionExpr::SourceIsInZone(Zone::Battlefield))
    ) {
        let aura = game.object(entry.object_id)?;
        let AttachmentTarget::Object(attached) = aura.attached_to? else {
            return None;
        };
        let [tag, change, move_card, delayed] = effects.as_slice() else {
            return None;
        };
        return (aura.zone == Zone::Battlefield
            && game.object(attached)?.stable_id == host
            && tag.downcast_ref::<TagAttachedToSourceEffect>().is_some()
            && change.downcast_ref::<SequenceEffect>().is_some()
            && move_card.downcast_ref::<SequenceEffect>().is_some()
            && delayed
                .downcast_ref::<ScheduleDelayedTriggerEffect>()
                .is_some()
            && !super::program_contains_control_branch(entry.ability_effects.as_ref()?))
        .then_some(Role::Reanimate);
    }
    if entry.intervening_if.is_some() {
        return None;
    }
    if let [action] = effects.as_slice() {
        if action
            .downcast_ref::<ReturnAllToBattlefieldEffect>()
            .is_some_and(|r| r.filter.zone == Some(Zone::Exile))
        {
            return Some(Role::Return);
        }
        if let Some(exile) = action.downcast_ref::<ExileEffect>()
            && let crate::ChooseSpec::All(filter) = &exile.spec
            && filter.other
            && filter.zone == Some(Zone::Battlefield)
        {
            return Some(Role::Exile);
        }
        if action.downcast_ref::<SacrificeTargetEffect>().is_some() {
            return Some(Role::Sacrifice);
        }
        if observer(game, action) {
            return Some(Role::Observer);
        }
    }
    // All faces of the die must make only tokens. Those tokens must
    // actually disappear by the next return for the boundary to match.
    if let [roll, rows @ ..] = effects.as_slice()
        && let Some(roll) = roll
            .downcast_ref::<WithIdEffect>()?
            .effect
            .downcast_ref::<RollDieEffect>()
        && vanilla_token_table(rows)
        && unobserved_roll(game, entry, roll)
    {
        return Some(Role::Observer);
    }
    None
}

fn forced_host(game: &GameState, host: StableId) -> bool {
    let mut creatures = game
        .players
        .iter()
        .flat_map(|p| p.graveyard.iter())
        .filter_map(|id| game.object(*id))
        .filter(|o| o.is_creature());
    creatures.next().is_some_and(|o| o.stable_id == host) && creatures.next().is_none()
}

// A rising total is progress if a permanent can test a life threshold,
// even when that ability has not triggered yet. Only ignore it on a board
// with no unaccounted-for passive abilities, including the exiled cards
// about to re-enter.
fn life_independent(object: &crate::object::Object, actions: &[Step]) -> bool {
    use crate::ability::AbilityKind;
    use crate::static_abilities::StaticAbilityId;
    use ironsmith_core::AnthemValue;
    let mut triggers = 0;
    for ability in object.abilities.iter() {
        match &ability.kind {
            AbilityKind::Activated(_) => {}
            AbilityKind::Triggered(_) => triggers += 1,
            AbilityKind::Static(a)
                if matches!(
                    a.id(),
                    StaticAbilityId::SourceLineKeywordGroup
                        | StaticAbilityId::Flying
                        | StaticAbilityId::Trample
                        | StaticAbilityId::Enchant
                ) => {}
            AbilityKind::Static(a)
                if a.anthem_payload().is_some_and(|anthem| {
                    anthem.condition.is_none()
                        && matches!(anthem.power, AnthemValue::Fixed(_))
                        && matches!(anthem.toughness, AnthemValue::Fixed(_))
                }) => {}
            _ => return false,
        }
    }
    if triggers == 0 {
        return true;
    }
    // Two printed triggers for the host. The Aura's sacrifice is delayed,
    // and repeated life-gain triggers can all be the same printed ability.
    actions
        .iter()
        .find(|step| step.source == object.stable_id)
        .is_some_and(|step| triggers == if step.role == Role::Return { 2 } else { 1 })
}

fn same_boundary(before: &GameState, after: &GameState, host: StableId, actions: &[Step]) -> bool {
    if before.find_object_by_stable_id(host) == after.find_object_by_stable_id(host)
        || before.players.len() != after.players.len()
    {
        return false;
    }
    let mut gains_life = false;
    for (old, new) in before.players.iter().zip(&after.players) {
        gains_life |= old.life < new.life;
        if old.life > new.life {
            return false;
        }
        // Graveyard incarnations and library shuffles can change. Compare
        // zone membership by card below, and retain all other resources.
        let normalized = |p: &crate::player::Player| {
            let mut p = p.clone();
            p.life = 0;
            p.graveyard = Default::default();
            p.library = Default::default();
            p
        };
        if normalized(old) != normalized(new) {
            return false;
        }
    }
    let objects = before.object_ids_in_deterministic_order();
    objects.len() == after.object_ids_in_deterministic_order().len()
        && objects.into_iter().all(|id| {
            let Some(old) = before.shared_object(id) else {
                return false;
            };
            let Some(new) = after
                .find_object_by_stable_id(old.stable_id)
                .and_then(|id| after.shared_object(id))
            else {
                return false;
            };
            if gains_life
                && (matches!(old.zone, Zone::Battlefield | Zone::Exile) || old.stable_id == host)
                && !life_independent(old, actions)
            {
                return false;
            }
            if matches!(old.zone, Zone::Exile | Zone::Graveyard) && old.id != new.id {
                old.zone == new.zone
                    && old.owner == new.owner
                    && old.card == new.card
                    && old.counters == new.counters
            } else {
                object_control_fingerprint(old) == object_control_fingerprint(new)
            }
        })
}

impl ZoneCycle {
    // Extra triggers can occur more than once in a single cycle. Delimit
    // the period by the complete chain, never by one repeated observer.
    fn complete(&self, next: Step) -> bool {
        let mut core = self.current.iter().filter(|s| s.role != Role::Observer);
        let (Some(start), Some(aura), Some(exile), Some(sacrifice), None) = (
            core.next(),
            core.next(),
            core.next(),
            core.next(),
            core.next(),
        ) else {
            return false;
        };
        *start == next
            && aura.role == Role::Reanimate
            && exile.role == Role::Exile
            && exile.source == start.source
            && sacrifice.role == Role::Sacrifice
            && sacrifice.source == aura.source
    }

    fn controllers_if_forced(
        &self,
    ) -> Result<Option<HashSet<PlayerId>>, super::super::GameLoopError> {
        let sources = self.current.iter().map(|s| s.source).collect();
        for window in &self.windows {
            if window.offers_loop_action(&sources)? {
                return Ok(None);
            }
        }
        Ok(Some(self.current.iter().map(|s| s.controller).collect()))
    }

    pub(super) fn observe(
        &mut self,
        windows: &[HistoricalWindow],
    ) -> Result<Option<HashSet<PlayerId>>, super::super::GameLoopError> {
        let Some(last) = windows.last() else {
            return Ok(None);
        };
        let guard = last.0.lock().expect("historical priority window");
        let game = &*guard;
        let Some(entry) = game.stack.last() else {
            return Ok(None);
        };
        let Some(source) = entry.source_stable_id else {
            *self = Self::default();
            return Ok(None);
        };
        if self.current.is_empty()
            && !game
                .find_object_by_stable_id(source)
                .and_then(|id| game.object(id))
                .is_some_and(|o| o.zone == Zone::Graveyard && o.is_creature())
        {
            return Ok(None);
        }
        let host = self.current.first().map_or(source, |s| s.source);
        let Some(role) = role(game, entry, host) else {
            *self = Self::default();
            return Ok(None);
        };
        let step = Step {
            source,
            controller: entry.controller,
            role,
        };
        if role == Role::Return {
            if game.stack.len() != 1 || !forced_host(game, source) {
                *self = Self::default();
                return Ok(None);
            }
            if self.complete(step)
                && same_boundary(&self.windows[0].query(), game, host, &self.current)
            {
                if self.current == self.previous {
                    let result = self.controllers_if_forced()?;
                    *self = Self::default();
                    return Ok(result);
                }
                self.previous = std::mem::take(&mut self.current);
                self.windows.clear();
            } else {
                *self = Self::default();
            }
        } else if self.current.is_empty() || self.current.len() >= MAX_MANDATORY_ACTION_HISTORY {
            *self = Self::default();
            return Ok(None);
        }
        self.current.push(step);
        self.windows.extend_from_slice(windows);
        Ok(None)
    }
}
