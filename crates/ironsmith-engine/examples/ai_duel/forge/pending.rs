// SPDX-License-Identifier: GPL-3.0-or-later
//! The engine removes a stack entry before it asks about a "may" effect.
//! Remember only the public object identities needed for such decisions,
//! including when the last priority window was automatically passed.
use super::*;
use ironsmith::{ChooseSpec, Effect, game_state::StackEntry, tag::GRANTING_SOURCE_TAG};

#[derive(Clone, Copy)]
pub(super) struct Pending {
    source: ObjectId,
    depth: usize,
    step: Option<Step>,
    phase: Phase,
    choice: Choice,
}

#[derive(Clone, Copy)]
enum Choice {
    Fight(ObjectId),
    Imprint(ObjectId),
}

fn granted_fight(e: &Effect, grantor: ObjectId, depth: u8) -> bool {
    if depth >= 32 {
        return false;
    }
    // A live grant can already have substituted the granting permanent's
    // id. Older and deferred programs preserve its symbolic tag.
    if let Some(f) = e.downcast_ref::<ironsmith::effects::FightEffect>() {
        return [&f.creature1, &f.creature2]
            .iter()
            .any(|spec| match spec.base() {
                ChooseSpec::Tagged(tag) => tag.as_str() == GRANTING_SOURCE_TAG,
                ChooseSpec::SpecificObject(id) => *id == grantor,
                _ => false,
            });
    }
    let mut yes = false;
    e.visit_child_effects(&mut |child| yes |= granted_fight(child, grantor, depth + 1));
    yes
}

fn choice(g: &GameState, s: &StackEntry) -> Option<Choice> {
    let effects = s.ability_effects.as_ref()?;
    if let Some(change) = s
        .triggering_event
        .as_ref()
        .and_then(|event| event.downcast::<ironsmith::events::ZoneChangeEvent>())
        && change.from == Zone::Battlefield
        && change.to == Zone::Graveyard
        && let Some(o) = g.object(s.object_id)
        && o.abilities
            .iter()
            .any(|a| matches!(&a.kind,AbilityKind::Activated(act) if vat_copy(act)))
        && Plan::from_program(effects).primary == Role::Exile
    {
        let grave = change.result_objects.iter().copied().find(|&id| {
            g.object(id)
                .is_some_and(|o| o.zone == Zone::Graveyard && o.is_creature())
        })?;
        return Some(Choice::Imprint(grave));
    }
    let host = s.tagged_objects.get(GRANTING_SOURCE_TAG)?.first()?;
    if !g.battlefield.contains(&host.object_id)
        || !effects
            .segments
            .iter()
            .flat_map(|s| &s.default_effects)
            .any(|e| granted_fight(e, host.object_id, 0))
    {
        return None;
    }
    Some(Choice::Fight(host.object_id))
}

impl Memory {
    pub(crate) fn observe_stack(&mut self, g: &GameState, p: PlayerId) {
        // Cost probes are part of selecting a play. The separate payment
        // pass happens only when that play actually reaches the stack.
        if let Some((source, n)) = self.payment_rolls.take()
            && g.stack.iter().any(|s| {
                s.controller == p
                    && s.ability_id.is_none()
                    && g.object(s.object_id)
                        .is_some_and(|o| o.stable_id.object_id() == source)
            })
        {
            for _ in 0..n {
                self.percent_roll();
            }
        }
        self.pending = g.stack.last().filter(|s| s.controller == p).and_then(|s| {
            Some(Pending {
                source: s.object_id,
                depth: g.stack.len() - 1,
                step: g.turn.step,
                phase: g.turn.phase,
                choice: choice(g, s)?,
            })
        });
    }
}

pub(super) fn confirm(g: &GameState, p: PlayerId, id: ObjectId, memory: &Memory) -> Option<bool> {
    let seen = memory
        .pending
        .filter(|s| {
            s.source == id
                && s.depth == g.stack.len()
                && s.phase == g.turn.phase
                && s.step == g.turn.step
        })
        .map(|s| s.choice)
        .or_else(|| {
            g.stack
                .last()
                .filter(|s| s.object_id == id && s.controller == p)
                .and_then(|s| choice(g, s))
        })?;
    match seen {
        Choice::Imprint(dead) => {
            if !g
                .object(dead)
                .is_some_and(|o| o.zone == Zone::Graveyard && o.is_creature())
            {
                return Some(false);
            }
            Some(imprinted(g, id).is_none_or(|prior| body(g, dead).value > body(g, prior).value))
        }
        // Grothama uses full toughness and never fights an allied host.
        Choice::Fight(host) => {
            if ![host, id].into_iter().all(|i| {
                g.battlefield.contains(&i)
                    && !g.is_phased_out(i)
                    && g.calculated_card_types(i).contains(&CardType::Creature)
            }) || !g
                .current_controller(host)
                .is_some_and(|q| g.are_opponents(p, q))
            {
                return Some(false);
            }
            let fighter = body(g, id);
            let opponent = body(g, host);
            Some(
                !opponent.protected
                    && fighter.power >= g.calculated_toughness(host)?
                    && (opponent.power < g.calculated_toughness(id)?
                        || fighter.protected
                        || opponent.value > fighter.value),
            )
        }
    }
}

// SpecialCardAi.MimicVat. Distinguish an exiled source link from a targeted
// battlefield copy that also gains haste and expires at end of turn.
pub(super) fn vat_copy(act: &ironsmith::ability::ActivatedAbility) -> bool {
    act.effects.segments.iter().flat_map(|s|&s.default_effects).any(|e|
        cards::instruction(e).downcast_ref::<ironsmith::effects::CreateTokenCopyEffect>()
        .is_some_and(|c|c.has_haste && c.exile_at_next_end_step &&
           matches!(c.target.base(),ChooseSpec::Tagged(t) if t.as_str()==ironsmith::tag::SOURCE_EXILED_TAG)))
}

fn imprinted(g: &GameState, source: ObjectId) -> Option<ObjectId> {
    g.get_exiled_with_source_links(source)
        .iter()
        .copied()
        .find(|&id| {
            !g.is_face_down(id)
                && g.object(id)
                    .is_some_and(|o| o.zone == Zone::Exile && o.is_creature())
        })
}

pub(super) fn copy_now(g: &GameState, p: PlayerId, id: ObjectId, memory: &mut Memory) -> bool {
    let Some(creature) = imprinted(g, id) else {
        return false;
    };
    if g.are_opponents(p, g.turn.active_player)
        && g.combat.as_ref().is_some_and(|c| !c.attackers.is_empty())
    {
        return true;
    }
    // Forge asks its attack controller about the imprint itself before
    // applying any abilities the future token would gain.
    if !matches!(g.turn.phase, Phase::Beginning | Phase::FirstMain)
        && g.turn.step != Some(Step::BeginCombat)
        || !g.object_has_static_ability_id(creature, Key::Haste)
    {
        return false;
    }
    let Some(foe) = multiplayer::preferred(g, p, true, memory) else {
        return false;
    };
    let menu = AttackersContext::new(
        p,
        vec![AttackerOptionContext {
            creature,
            creature_name: String::new(),
            must_attack: false,
            valid_targets: vec![ironsmith::combat_state::AttackTarget::Player(foe)],
        }],
    );
    !combat::declare(g, &menu, foe, None, memory).is_empty()
}
