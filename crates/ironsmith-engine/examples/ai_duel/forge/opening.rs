// SPDX-License-Identifier: GPL-3.0-or-later
//! AiController.chooseSaToActivateFromOpeningHand, the Urza piece preference
//! of ComputerUtilCard.getBestLandAI, the legendary-land filter of
//! AiController.filterLandsToPlay and the Living End mode of
//! AiController.chooseSpellAbilityToPlayFromList and ComputerUtil.scoreHand.
//! Every card is recognized from its compiled instructions.
use super::*;
use ironsmith::{
    Effect, Subtype, Supertype,
    ability::{ActivatedAbility, TriggeredAbility},
    effects::{ChooseObjectsEffect, PutOntoBattlefieldEffect, SearchLibraryEffect},
    static_abilities::PregameActionKind,
};
use ironsmith_core::ActivatedAbilityKeyword;

fn pregame_kind(o: &Object, index: usize) -> Option<PregameActionKind> {
    match &o.abilities.get(index)?.kind {
        AbilityKind::Static(s) => s.pregame_action_kind(),
        _ => None,
    }
}

// Forge keeps one Leyline of Singularity and one Gemstone Caverns: a card
// that is legendary itself or makes itself legendary on the battlefield.
fn unique(g: &GameState, p: PlayerId, id: ObjectId, o: &Object) -> bool {
    o.supertypes.contains(&Supertype::Legendary)
        || (o.is_permanent()
            && !o.is_land()
            && o.abilities.iter().any(|a| {
                matches!(&a.kind, AbilityKind::Static(s) if s
                    .generate_effects(id, p, g)
                    .iter()
                    .any(|e| matches!(&e.modification,
                        ironsmith::Modification::AddSupertypes(v) if v.contains(&Supertype::Legendary))))
            }))
}

/// The opening-hand actions in the order Forge returns them. Forge's
/// doTrigger accepts every action; only the duplicates are dropped.
pub(super) fn opening_actions(
    g: &GameState,
    p: PlayerId,
    actions: &[&LegalAction],
) -> Vec<LegalAction> {
    let mut chosen = vec![];
    let mut names: Vec<&str> = vec![];
    let mut last = None;
    for &a in actions {
        let LegalAction::UsePregameAction {
            card_id,
            ability_index,
        } = *a
        else {
            continue;
        };
        let Some(o) = g.object(card_id) else { continue };
        let kind = pregame_kind(o, ability_index);
        // Gemstone Caverns: entering exiles a card from hand, so it goes last.
        let exiles = matches!(&kind, Some(PregameActionKind::BeginOnBattlefield(spec))
            if spec.exile_cards_from_hand > 0);
        if unique(g, p, card_id, o) {
            let name = o.name.as_str();
            let in_play = g.battlefield.iter().any(|&id| {
                g.current_controller(id) == Some(p)
                    && g.object(id).is_some_and(|x| x.name.as_str() == name)
            });
            if in_play || names.contains(&name) {
                continue;
            }
            names.push(name);
        }
        if exiles && last.is_none() {
            last = Some(a.clone());
            continue;
        }
        chosen.push(a.clone());
    }
    chosen.extend(last);
    chosen
}

fn urza_piece(o: &Object, subtypes: &[Subtype], piece: Subtype) -> bool {
    o.is_land()
        && subtypes.contains(&Subtype::Urzas)
        && subtypes.contains(&piece)
        && o.abilities.iter().any(|a| a.is_mana_ability())
}

fn subtypes_of(g: &GameState, id: ObjectId, o: &Object) -> Vec<Subtype> {
    if o.zone == Zone::Battlefield {
        g.calculated_subtypes(id).to_vec()
    } else {
        o.subtypes.to_vec()
    }
}

/// getBestLandAI: a missing Urza's Mine, Tower or Power-Plant, in that
/// order, for the controller of the first nonbasic option.
pub(super) fn urza(g: &GameState, options: &[ObjectId], nonbasic: &[ObjectId]) -> Option<ObjectId> {
    let first = g.object(*nonbasic.first()?)?;
    let who = if first.zone == Zone::Battlefield {
        g.current_controller(first.id).unwrap_or(first.owner)
    } else {
        first.owner
    };
    let available: Vec<ObjectId> = g
        .battlefield
        .iter()
        .copied()
        .filter(|&id| g.current_controller(id) == Some(who))
        .chain(g.players[who.index()].hand.iter().copied())
        .collect();
    let has = |ids: &[ObjectId], piece| {
        ids.iter().copied().find(|&id| {
            g.object(id)
                .is_some_and(|o| urza_piece(o, &subtypes_of(g, id, o), piece))
        })
    };
    for piece in [Subtype::Mine, Subtype::Tower, Subtype::PowerPlant] {
        if has(options, piece).is_some() && has(&available, piece).is_none() {
            return has(nonbasic, piece);
        }
    }
    None
}

fn effects_any(
    program: &ironsmith::resolution::ResolutionProgram,
    test: &mut dyn FnMut(&Effect) -> bool,
) -> bool {
    fn walk(e: &Effect, test: &mut dyn FnMut(&Effect) -> bool, depth: usize) -> bool {
        let e = cards::instruction(e);
        if test(e) {
            return true;
        }
        let mut found = false;
        if depth < 32 {
            e.visit_child_effects(&mut |child| found = found || walk(child, test, depth + 1));
        }
        found
    }
    program.segments.iter().any(|s| {
        s.default_effects.iter().any(|e| walk(e, test, 0))
            || s.self_replacements
                .iter()
                .any(|b| b.replacement_effects.iter().any(|e| walk(e, test, 0)))
    })
}

// Flagstones of Trokair: its trigger on going to the graveyard from the
// battlefield fetches a land, so a second copy is still worth playing.
fn replaces_itself(t: &TriggeredAbility) -> bool {
    use ironsmith_core::trigger_model::TriggerKind;
    let Some(model) = t.trigger.compiled_model() else {
        return false;
    };
    let TriggerKind::ZoneChange(z) = &model.kind else {
        return false;
    };
    let this = z.this || z.filter.as_ref().is_some_and(|f| f.source);
    if !this || z.from != Some(Zone::Battlefield) || z.to != Some(Zone::Graveyard) {
        return false;
    }
    let land = |f: &ironsmith::ObjectFilter| {
        f.card_types.contains(&CardType::Land)
            || f.subtypes
                .iter()
                .any(|&t| ironsmith::Ability::basic_land_mana(t).is_some())
    };
    let search = effects_any(&t.effects, &mut |e| {
        e.downcast_ref::<SearchLibraryEffect>()
            .is_some_and(|s| s.destination == Zone::Battlefield && land(&s.filter))
            || e.downcast_ref::<ChooseObjectsEffect>()
                .is_some_and(|c| c.filter.zone == Some(Zone::Library) && land(&c.filter))
    });
    search
        && (effects_any(&t.effects, &mut |e| {
            e.downcast_ref::<PutOntoBattlefieldEffect>().is_some()
        }) || effects_any(&t.effects, &mut |e| {
            e.downcast_ref::<SearchLibraryEffect>()
                .is_some_and(|s| s.destination == Zone::Battlefield)
        }))
}

/// filterLandsToPlay: skip a legendary land when we control one with that name.
pub(super) fn redundant_legend(g: &GameState, p: PlayerId, o: &Object) -> bool {
    o.supertypes.contains(&Supertype::Legendary)
        && !o
            .abilities
            .iter()
            .any(|a| matches!(&a.kind, AbilityKind::Triggered(t) if replaces_itself(t)))
        && g.battlefield.iter().any(|&id| {
            g.current_controller(id) == Some(p) && g.object(id).is_some_and(|x| x.name == o.name)
        })
}

/// Living End: no mana cost, suspend and a mass reanimation program.
fn living_end(
    costless: bool,
    spell: Option<&ironsmith::resolution::ResolutionProgram>,
    alts: &[ironsmith::AlternativeCastingMethod],
) -> bool {
    costless
        && alts.iter().any(|m| m.suspend_spec().is_some())
        && spell
            .is_some_and(|prog| Plan::from_program(prog).strategy == special::Sequence::Reanimate)
}

fn is_living_end(o: &Object) -> bool {
    living_end(
        o.mana_cost.is_none(),
        o.spell_effect.as_deref(),
        &o.alternative_casts,
    )
}

pub(super) fn holds_living_end(g: &GameState, p: PlayerId) -> bool {
    g.players[p.index()]
        .hand
        .iter()
        .any(|&id| g.object(id).is_some_and(is_living_end))
}

/// ComputerUtil.scoreHand. Returns the score; zero or less redraws.
pub(super) fn score_hand(
    g: &GameState,
    p: PlayerId,
    returned: usize,
    lands_in_library: usize,
    profile: Profile,
) -> i64 {
    let player = &g.players[p.index()];
    let hand: Vec<&Object> = player.hand.iter().filter_map(|&id| g.object(id)).collect();
    let size = hand.len() as i64;
    let threshold = profile.settings().mulligan as i64;
    let remaining = size - returned as i64;
    if remaining < threshold || lands_in_library == 0 {
        return remaining;
    }
    let mana = hand
        .iter()
        .filter(|o| {
            mana_value(o) <= 0 && (o.is_land() || o.card_types.contains(&CardType::Artifact))
        })
        .count() as i64;
    let ends = hand.iter().filter(|o| is_living_end(o)).count() as i64;
    let mut score = if ends > 0 { -(ends * 10) } else { size };
    if size / 2 == mana || size / 2 == mana + 1 {
        score += 10;
    }
    score += 2 * hand
        .iter()
        .filter(|o| mana_value(o) <= 0 || mana_value(o) as i64 <= mana)
        .count() as i64;
    if size == threshold && mana > 0 {
        return score;
    }
    let ratio = player.library.len() / lands_in_library;
    if mana < 2 {
        return if ratio > 6 { size } else { 0 };
    }
    if mana == size || (size >= 7 && mana >= size - 1) {
        return if ratio < 2 { size } else { 0 };
    }
    score
}

/// The per-decision state of the Living End deck mode.
pub(super) struct LivingEnd {
    danger: bool,
}

impl LivingEnd {
    /// useLivingEnd: a Living End remains in our library.
    pub(super) fn new(g: &GameState, p: PlayerId, memory: &mut Memory) -> Option<Self> {
        let deck = memory.registered_deck.clone()?;
        if !deck::remaining(g, p, &deck).any(|d| {
            living_end(
                d.card.mana_cost.is_none(),
                d.spell_effect.as_ref(),
                &d.alternative_casts,
            )
        }) {
            return None;
        }
        // ComputerUtil.aiLifeInDanger(player, true, 0).
        let danger = forecast::Forecast::new(g, p).lethal(memory, &[]);
        Some(Self { danger })
    }

    /// Some(true) plays the action outright, Some(false) skips it and None
    /// leaves it to the ordinary evaluation.
    pub(super) fn decide(&self, g: &GameState, p: PlayerId, a: &LegalAction) -> Option<bool> {
        let player = &g.players[p.index()];
        let creatures = || {
            g.battlefield
                .iter()
                .filter(|&&id| {
                    g.current_controller(id) == Some(p)
                        && !g.is_phased_out(id)
                        && g.calculated_card_types(id).contains(&CardType::Creature)
                })
                .count()
        };
        match *a {
            LegalAction::ActivateAbility {
                source,
                ability_index,
            } => {
                let ability = g.current_ability(source, ability_index)?;
                let AbilityKind::Activated(act) = &ability.kind else {
                    return None;
                };
                if act.keyword != Some(ActivatedAbilityKeyword::Cycling)
                    || player.library.len() < 10
                {
                    return None;
                }
                let life = life_cost(act);
                if life > 0 && g.can_lose_game(p) && i64::from(player.life) <= 2 * life {
                    return None;
                }
                Some(true)
            }
            LegalAction::CastSpell { spell_id, .. } => {
                let o = g.object(spell_id)?;
                if !o.has_static_ability_id(Key::Cascade) {
                    return None;
                }
                if self.danger {
                    return (creatures() < 4).then_some(true);
                }
                let dead = player
                    .graveyard
                    .iter()
                    .filter(|&&id| g.object(id).is_some_and(|x| x.is_creature()))
                    .count();
                if dead <= 4 || creatures() >= 4 {
                    return Some(false);
                }
                (!o.is_permanent()).then_some(true)
            }
            _ => None,
        }
    }
}

fn life_cost(act: &ActivatedAbility) -> i64 {
    act.mana_cost
        .costs()
        .iter()
        .filter_map(|c| c.life_amount())
        .map(i64::from)
        .sum()
}
