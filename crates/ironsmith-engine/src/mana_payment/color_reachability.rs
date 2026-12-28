//! A negative-only color proof for pure mana closures. Quantities, activation
//! costs, recipients and trigger conditions are deliberately overestimated.
//! Unknown mutations or dependencies retain the complete payment search.
use crate::{ability::{AbilityKind, ActivatedAbilityRuntimeExt as _},
    color::Color, continuous::{EffectTarget, Modification}, derived_view::DerivedGameView,
    effect::{Until, Value}, game_state::GameState, mana::ManaSymbol, target::PlayerFilter,
    zone::Zone};
use super::{ManaPaymentRequest, program::ManaProduction};

const COLORS: [Color; 5] = [Color::White, Color::Blue, Color::Black, Color::Red, Color::Green];
fn add(symbol: ManaSymbol, colors: &mut Vec<ManaSymbol>) -> Option<()> {
    if !matches!(symbol, ManaSymbol::White | ManaSymbol::Blue | ManaSymbol::Black |
        ManaSymbol::Red | ManaSymbol::Green | ManaSymbol::Colorless) { return None; }
    if !colors.contains(&symbol) { colors.push(symbol); }
    Some(())
}
fn production(game: &GameState, controller: crate::ids::PlayerId,
    value: ManaProduction<'_>, triggered: bool, colors: &mut Vec<ManaSymbol>) -> Option<()> {
    match value {
        ManaProduction::Fixed { symbols, .. } => {
            for &symbol in symbols { add(symbol, colors)?; }
        }
        ManaProduction::Repeated { symbols, amount: Value::Fixed(n), .. } => {
            if *n > 0 { for &symbol in symbols { add(symbol, colors)?; } }
        }
        ManaProduction::ChooseColors { available, amount: Value::Fixed(n), .. } => {
            if *n > 0 { for &color in available { add(ManaSymbol::from_color(color), colors)?; } }
        }
        ManaProduction::DraftChosenColors { amount: Value::Fixed(n), card_name, .. } => {
            if *n > 0 {
                let drafted = game.draft_chosen_colors(controller, card_name);
                for color in COLORS {
                    if drafted.contains(color) { add(ManaSymbol::from_color(color), colors)?; }
                }
            }
        }
        ManaProduction::ChosenColor { amount, fixed_option, .. } => {
            // The fixed option is an *alternative* to the stored chosen color.
            // Quantity still reads that stored choice, not the output option.
            for color in COLORS {
                let positive = match amount {
                    Value::Fixed(n) => *n > 0,
                    Value::DevotionToChosenColor(PlayerFilter::You) => game.devotion_to_color(controller, color) > 0,
                    Value::DevotionToChosenColor(PlayerFilter::Specific(player)) => game.devotion_to_color(*player, color) > 0,
                    _ => return None,
                };
                if positive {
                    add(ManaSymbol::from_color(color), colors)?;
                    if let Some(fixed) = fixed_option { add(ManaSymbol::from_color(fixed), colors)?; }
                }
            }
        }
        // This instruction copies only colors already present in the triggering
        // event. Treating its quantity and recipients as unlimited is an upper bound.
        ManaProduction::LandProducedTypes { amount: Value::Fixed(_),
            source: crate::effects::ManaTypeSource::TriggeringEventProduced, .. } if triggered => {}
        _ => return None,
    }
    Some(())
}

/// The negative bounds inspect only functioning activations and mana
/// triggers. A journal-backed absence proof lets both skip the other
/// zones. The layer index includes every battlefield object, even staged
/// permanents outside the battlefield sequence. These set and matching
/// proofs are order independent and never enumerate actions.
pub(super) fn bound_sources<'a>(
    game: &'a GameState,
    view: &DerivedGameView<'_>,
) -> impl Iterator<Item = &'a std::sync::Arc<crate::object::Object>> + use<'a> {
    let battlefield_only = game.effect_free_gate_open()
        && std::ptr::eq(game, view.game_state())
        && view
            .ability_scan_summary()
            .is_some_and(|summary| !summary.off_board_activation && !summary.off_board_trigger);
    #[cfg(feature = "paranoid-invariants")]
    if battlefield_only {
        for object in game
            .objects_map()
            .values()
            .filter(|o| o.zone != Zone::Battlefield)
        {
            let abilities = view.abilities_rc(object.id).expect("off-board abilities");
            assert!(
                !abilities.iter().any(|ability| {
                    ability.functions_in(&object.zone)
                        && matches!(
                            ability.kind,
                            AbilityKind::Activated(_) | AbilityKind::Triggered(_)
                        )
                }),
                "off-board payment source omitted: {:?}",
                object.id
            );
        }
    }
    let indexed = battlefield_only.then(|| game.non_inert_object_ids(&[]));
    let mut all = game.objects_map().values();
    let mut next = 0;
    std::iter::from_fn(move || {
        let Some(ids) = &indexed else { return all.next() };
        loop {
            let id = ids.get(next)?;
            next += 1;
            let object = &game.objects_map()[id];
            if object.zone == Zone::Battlefield {
                return Some(object);
            }
        }
    })
}

/// Whether paying changes no characteristic. `cards_move` says whether a counted
/// activation can put a card into another zone (a sacrifice, a discard).
pub(super) fn stable_characteristics(game: &GameState, view: &DerivedGameView<'_>, cards_move: bool) -> bool {
    characteristics_are_stable(game, view, false, cards_move)
}

/// Abilities that act at another moment than a payment: as a permanent enters,
/// in combat, on a spell being cast, on a draw. None of these ids emits a
/// continuous effect today, whatever the cautious default of
/// `may_generate_continuous_effects` leaves open; the caller also asks the
/// ability itself, so one that gains an effect later stops counting as stable.
/// Such a line is on nearly every board ("enters with X +1/+1 counters on it"),
/// or on a card in a library ("this spell can't be copied").
///
/// Kinds that say what may be activated or tapped, and those that hand out
/// abilities by another way (levels, grants), do not belong here.
fn acts_at_another_moment(ability: &crate::static_abilities::StaticAbility) -> bool {
    use crate::static_abilities::StaticAbilityId as Id;
    matches!(
        ability.id(),
        // As it enters or is turned face up.
        Id::EnterWithCounters
        | Id::EnterWithCountersIfCondition
        | Id::EntersPrepared
        | Id::EntersTappedUnlessCondition
        | Id::EntersTappedUnlessControlTwoOrMoreBasicLands
        | Id::EntersTappedUnlessAPlayerHas13OrLessLife
        | Id::EntersTappedUnlessTwoOrMoreOpponents
        | Id::EnterAsCopyAsEnters
        | Id::ChooseBasicLandTypeAsEnters
        | Id::ChooseCardNameAsEnters
        | Id::ChooseColorAsEnters
        | Id::ChooseCreatureTypeAsEnters
        | Id::ChooseLandTypeAsEnters
        | Id::ChooseNamedOptionAsEnters
        | Id::ChoosePlayerAsEnters
        | Id::ChoosePowerToughnessAsEntersOrTurnsFaceUp
        | Id::NoteLifeTotalAsEnters
        | Id::RevealFromHandAsEnters
        | Id::DiscardHandAsEnters
        | Id::Morph
        | Id::Megamorph
        | Id::Disguise
        // In combat.
        | Id::Unblockable
        | Id::CantBlock
        | Id::CantAttack
        | Id::CantAttackUnlessCondition
        | Id::MustAttack
        | Id::MustBlock
        | Id::CantBeBlockedByMoreThan
        | Id::CantBeBlockedExceptByNOrMore
        | Id::CantBeBlockedByPowerOrLess
        | Id::CantBeBlockedByPowerOrGreater
        | Id::CantBeBlockedByLowerPowerThanSource
        | Id::CanBlockAdditionalCreatureEachCombat
        | Id::CanBlockFlying
        | Id::CanBlockOnlyFlying
        | Id::FlyingRestriction
        | Id::FlyingOnlyRestriction
        | Id::Landwalk
        | Id::CantAttackYouUnlessControllerPaysPerAttacker
        | Id::CantAttackYouOrPlaneswalkersUnlessControllerPaysPerAttacker
        // While a spell is cast or copied.
        | Id::CantBeCopied
        | Id::ThisSpellCastRestriction
        | Id::ThisSpellCostReductionManaCost
        | Id::ThisSpellXMaximum
        | Id::ThisSpellXMinimum
        | Id::CostReduction
        | Id::CostReductionManaCost
        | Id::CostIncrease
        | Id::CostIncreaseManaCost
        | Id::Rebound
        | Id::SplitSecond
        | Id::ConditionalSpellKeyword
        | Id::LookAtTopCardOfLibrary
        // On draws, damage, tokens, counters and turns.
        | Id::BoastTwiceEachTurn
        | Id::CantHaveCountersPlaced
        | Id::DamageCantBePrevented
        | Id::DoesntUntap
        | Id::DoubleCountersReplacement
        | Id::DrawReplacementDouble
        | Id::Dredge
        | Id::EventAmountReplacement
        | Id::ModifyDamageAmountReplacement
        | Id::MayChooseNotToUntapDuringUntapStep
        | Id::PreventAllCombatDamageToSelf
        | Id::PreventAllDamageToSelf
        | Id::TokenCreationTemplates
        | Id::UntapDuringEachOtherPlayersUntapStep
        | Id::UmbraArmor
        | Id::YouCantLoseGame
        | Id::OpponentsCantWinGame
        | Id::PlayersCantGainLife
        | Id::PregameAction
        | Id::CanBeCommander
        | Id::KeywordMarker
        | Id::KeywordText
    )
}

/// Devoid and changeling: a constant effect of an object on itself.
fn describes_itself(ability: &crate::static_abilities::StaticAbility) -> bool {
    ability.is_devoid()
        || ability.id() == crate::static_abilities::StaticAbilityId::Changeling
            && !crate::continuous::static_ability_has_condition(ability)
}

/// Abilities given at all times to the permanent the source is attached to
/// (Lightning Greaves), or to permanents picked only by what they are
/// ("Treasures you control have ...", Goldspan Dragon). No permanent enters,
/// becomes attached or changes its types during a payment, so an activation can
/// end such a grant (its source or the permanent leaves), never make one. What
/// is given must not be a continuous effect itself: an attachment that takes
/// abilities away gives them back when it leaves.
fn grants_only_what_is_there(ability: &crate::static_abilities::StaticAbility) -> bool {
    use ironsmith_core::StaticAbilityPayload as Payload;
    let plain_static = |given: &crate::static_abilities::CompiledStaticAbility| {
        !crate::static_abilities::StaticAbility::from_model(given.clone()).may_generate_continuous_effects()
    };
    let plain = |given: &ironsmith_core::AbilityKind<crate::static_abilities::CompiledStaticAbility, _, _, _, _>| match given {
        ironsmith_core::AbilityKind::Static(given) => plain_static(given),
        _ => true,
    };
    ability.compiled_model().is_some_and(|model| match &model.payload {
        Payload::EquipmentGrant(given) => given.iter().all(plain_static),
        Payload::AttachedAbilityGrant(grant) => {
            grant.condition.is_none()
                && std::iter::once(&grant.ability).chain(&grant.additional_abilities).all(|given| plain(&given.kind))
        }
        Payload::GrantObjectAbilityForFilter(grant) => {
            grant.condition.is_none()
                && grant.filter.zone == Some(Zone::Battlefield)
                && super::tally_bound::asks_about_one_object(&grant.filter)
                && std::iter::once(&grant.ability).chain(&grant.additional_abilities).all(|given| plain(&given.kind))
        }
        _ => false,
    })
}

/// Whether no mana activation can add a mana ability anywhere. Weaker than
/// `stable_characteristics` in two ways, for a bound that counts every ability
/// there is now: power and toughness may change ("+X/+0, where X is the number
/// of artifacts you control" when a Treasure is sacrificed), which make no
/// ability come or go, and a granted ability may be lost.
pub(super) fn abilities_can_only_be_lost(game: &GameState, view: &DerivedGameView<'_>, cards_move: bool) -> bool {
    characteristics_are_stable(game, view, true, cards_move)
}

/// Whether the ability does not work where its card is, but would after a
/// payment moved the card: Anger gives haste from the graveyard, so sacrificing
/// or discarding it can make a creature with summoning sickness a mana source.
/// Mana abilities take no card out of a library (CR 605.1a), and a cost that
/// returns one to a hand is declined by the caller.
fn starts_working_when_moved(zone: Zone, ability: &crate::ability::Ability) -> bool {
    matches!(zone, Zone::Battlefield | Zone::Hand | Zone::Graveyard)
        && !ability.functions_in(&zone)
        && [Zone::Graveyard, Zone::Exile].iter().any(|zone| ability.functions_in(zone))
}

fn characteristics_are_stable(
    game: &GameState,
    view: &DerivedGameView<'_>,
    only_additions_matter: bool,
    cards_move: bool,
) -> bool {
    // Explicit object targets and fixed scalar modifications cannot change from
    // paying mana, tapping, or recording a chosen color. Unknown descriptors are
    // intentionally excluded, including duration predicates and copy/text roots.
    if game.effect_store.continuous_effects.effects().iter().any(|effect| {
        effect.condition.is_some()
            || !matches!(effect.applies_to, EffectTarget::Specific(_) | EffectTarget::Source)
            || !matches!(effect.duration, Until::Forever | Until::EndOfTurn)
            || !match &effect.modification {
                Modification::AddCardTypes(_) | Modification::RemoveCardTypes(_)
                | Modification::SetCardTypes(_) | Modification::AddSubtypes(_)
                | Modification::RemoveSubtypes(_) | Modification::SetSubtypes(_) => true,
                Modification::ModifyPowerToughness { .. } => only_additions_matter,
                Modification::SetPowerToughness { power: Value::Fixed(_), toughness: Value::Fixed(_), .. } => true,
                Modification::AddAbility(ability) => ability.id() == crate::static_abilities::StaticAbilityId::Haste,
                _ => false,
            }
    }) { return false; }
    let may_change = |object: &crate::object::Object, ability: &crate::static_abilities::StaticAbility| {
        ability.may_generate_continuous_effects()
            && !(only_additions_matter
                && (ability.only_modifies_power_and_toughness() || grants_only_what_is_there(ability)))
            && !(acts_at_another_moment(ability) && ability
                .generate_effects(object.id, game.controller_of(object), game).is_empty())
            && !describes_itself(ability)
    };
    let stable = |object: &crate::object::Object| {
        // What a face-down permanent does after it leaves is not in its text.
        if cards_move && object.zone == Zone::Battlefield && game.is_face_down(object.id) { return false; }
        let Some(abilities) = view.abilities_rc(object.id) else { return false; };
        object.abilities.iter().chain(abilities.iter()).all(|ability| {
            let starts = cards_move && starts_working_when_moved(object.zone, ability);
            match &ability.kind {
                AbilityKind::Static(fixed) => !(starts || ability.functions_in(&object.zone)) || !may_change(object, fixed),
                // The bound counts mana abilities where the cards are now.
                AbilityKind::Activated(activated) => !starts
                    || !activated.is_runtime_mana_ability(game, object.id, game.controller_of(object)),
                AbilityKind::Triggered(triggered) => !starts
                    || !super::sources::may_be_triggered_mana_ability(&triggered.trigger, &triggered.effects),
            }
        })
    };
    // Without layers, the replacement index covers every object with
    // functioning static text, even when it generates no replacement.
    // It includes optional text, counters, split faces and temporary grants.
    if view.effects().is_empty()
        && std::ptr::eq(game, view.game_state())
        && view.answers_as_the_game_alone()
        && game.effect_free_gate_open()
        && crate::continuous::characteristic_memo_context(game).is_none()
    {
        // The proof checks raw text too. A printed emitter could have
        // disappeared during materialization (e.g. a color variant).
        if game.board_static_summary().may_emit {
            return game.objects_map().values().all(|object| stable(object));
        }
        let eligible = game.replacement_source_ids(&[]);
        // The index leaves out text that does not work where the card is.
        let result = eligible.iter().all(|&id| game.object(id).is_some_and(stable))
            && (!cards_move || game.objects_map().values().all(|object| {
                !object.abilities.iter().any(|ability| starts_working_when_moved(object.zone, ability))
                    || stable(object)
            }));
        #[cfg(feature = "paranoid-invariants")]
        assert_eq!(result, game.objects_map().values().all(|object| stable(object)),
            "mana closure lost a static source");
        return result;
    }
    game.objects_map().values().all(|object| stable(object))
}

// A reduction bound to an inactive/non-mana ability of its own source cannot
// change this mana closure. Keep all unbound, cross-source and potentially
// mana-relevant modifiers conservative; increases may add state-changing costs.
pub(super) fn has_relevant_cost_modifiers(game: &GameState, view: &DerivedGameView<'_>) -> bool {
    use crate::static_abilities::ActivatedAbilityCostCondition;
    view.activated_ability_cost_modifier_sources().into_iter().any(|source| {
        let Some(object) = game.object(source) else { return true; };
        view.static_abilities_rc(source).unwrap_or_default().iter().any(|ability| {
            if ability.activated_ability_cost_increase().is_some() { return true; }
            let Some(reduction) = ability.activated_ability_cost_reduction() else { return false; };
            if reduction.filter != crate::target::ObjectFilter::source() { return true; }
            let Some(ActivatedAbilityCostCondition::ThisAbility { ability_index: Some(index) })
                = &reduction.condition else { return true; };
            let Some(abilities) = view.abilities_rc(source) else { return true; };
            let Some(priced) = abilities.get(*index) else { return true; };
            priced.functions_in(&object.zone) && match &priced.kind {
                AbilityKind::Activated(activated) => activated.is_runtime_mana_ability(
                    game, source, game.controller_of(object)),
                _ => true,
            }
        })
    })
}

fn reachable_colors(game: &GameState, request: &ManaPaymentRequest,
    view: &DerivedGameView<'_>) -> Option<Vec<ManaSymbol>> {
    if has_relevant_cost_modifiers(game, view)
        || !stable_characteristics(game, view, false)
        || super::sources::has_mana_modifying_replacements(game)
        || !game.effect_store.mana_spend_effects.permissions.is_empty()
        || !game.effect_store.granted_mana_abilities.is_empty()
        || !game.effect_store.pending_reflexive_triggers.is_empty()
        || game.effect_store.delayed_triggers.iter().any(|trigger|
            trigger.effects.all_effects().iter().any(|effect| effect.contains_mana_production()))
        || game.effect_store.pending_trigger_entries.iter().any(|entry|
            entry.ability.effects.all_effects().iter().any(|effect| effect.contains_mana_production()))
    { return None; }
    let pool = &game.player(request.payer)?.mana_pool;
    let mut colors = [(ManaSymbol::White, pool.white), (ManaSymbol::Blue, pool.blue),
        (ManaSymbol::Black, pool.black), (ManaSymbol::Red, pool.red),
        (ManaSymbol::Green, pool.green), (ManaSymbol::Colorless, pool.colorless)]
        .into_iter().filter_map(|(symbol, amount)| (amount > 0).then_some(symbol)).collect::<Vec<_>>();
    if !request.allow_mana_abilities { return Some(colors); }
    // Every activation counted here only taps and takes mana, so no card moves.
    // Scan every active ability, rather than only currently affordable ones:
    // another activation may fund an input cost. Other recipients and untapped
    // requirements are ignored to enlarge, never shrink, the reachable set.
    for object in bound_sources(game, view) {
        let abilities = view.abilities_rc(object.id)?;
        for ability in abilities.iter().filter(|ability| ability.functions_in(&object.zone)) {
            match &ability.kind {
                AbilityKind::Activated(activated) if activated.is_runtime_mana_ability(
                    game, object.id, game.controller_of(object)) => {
                    if object.zone != Zone::Battlefield { return None; }
                    if game.controller_of(object) != request.payer {
                        if activated.allows_any_player_to_activate()
                            || game.may_tap_uncontrolled_land_for_mana(request.payer, object.id, activated)
                        {
                            return None;
                        }
                        continue;
                    }
                    let costs = activated.mana_cost.as_all()?;
                    if activated.is_exhaust_ability() || !activated.choices.is_empty()
                        || costs.iter().any(|cost| !cost.requires_tap() && !cost.is_mana_cost())
                        || activated.effects.segments.iter().any(|segment| !segment.self_replacements.is_empty())
                    { return None; }
                    if let Some(output) = &activated.mana_output {
                        for &symbol in output { add(symbol, &mut colors)?; }
                    }
                    for effect in activated.effects.iter() {
                        if effect.downcast_ref::<crate::effects::ChooseColorEffect>().is_some() { continue; }
                        production(game, game.controller_of(object), effect.mana_production()?, false, &mut colors)?;
                    }
                }
                AbilityKind::Triggered(trigger) if trigger.effects.all_effects().iter()
                    .any(|effect| effect.contains_mana_production()) => {
                    if !trigger.choices.is_empty() || trigger.effects.segments.iter()
                        .any(|segment| !segment.self_replacements.is_empty()) { return None; }
                    for effect in trigger.effects.iter() {
                        production(game, game.controller_of(object), effect.mana_production()?, true, &mut colors)?;
                    }
                }
                _ => {}
            }
        }
    }
    Some(colors)
}

pub(super) fn rules_out_payment(game: &GameState, request: &ManaPaymentRequest,
    view: &DerivedGameView<'_>) -> bool {
    if request.spend_policy != crate::player::ManaSpendPolicy::default() { return false; }
    let pips = super::planner::mana_payment_expanded_pips(game, request);
    let absent = |colors: &[ManaSymbol]| pips.iter().any(|pip| {
        !pip.is_empty() && pip.iter().all(|symbol| match symbol {
            ManaSymbol::White | ManaSymbol::Blue | ManaSymbol::Black | ManaSymbol::Red |
            ManaSymbol::Green | ManaSymbol::Colorless => !colors.contains(symbol),
            // Life, snow, generic and symbolic operands cannot be rejected by a
            // missing-color proof, regardless of their actual affordability.
            _ => false,
        })
    });
    let Some(player) = game.player(request.payer) else { return false; };
    let pool = &player.mana_pool;
    let existing = [(ManaSymbol::White, pool.white), (ManaSymbol::Blue, pool.blue),
        (ManaSymbol::Black, pool.black), (ManaSymbol::Red, pool.red),
        (ManaSymbol::Green, pool.green), (ManaSymbol::Colorless, pool.colorless)]
        .into_iter().filter_map(|(symbol, amount)| (amount > 0).then_some(symbol)).collect::<Vec<_>>();
    // Generic-only requests and already represented colors cannot benefit from
    // this proof. Avoid discovering the board for those common calls.
    if !absent(&existing) { return false; }
    reachable_colors(game, request, view).is_some_and(|colors| absent(&colors))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payment_bounds_follow_functional_zones_across_forks() {
        use crate::{costs::PaymentReason, ids::PlayerId, mana::ManaCost};
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let definition =
            crate::cards::CardDefinitionBuilder::new(crate::ids::CardId::new(), "Mana card")
                .card_types(vec![crate::types::CardType::Creature])
                .power_toughness(crate::card::PowerToughness::fixed(1, 1))
                .with_ability(crate::Ability::mana(
                    crate::TotalCost::free(),
                    vec![ManaSymbol::Blue],
                ))
                .build();
        let source = game.create_object_from_definition(&definition, alice, Zone::Hand);
        game.refresh_continuous_state().unwrap();
        let request = ManaPaymentRequest::new(
            alice,
            source,
            PaymentReason::CastSpell,
            ManaCost::from_pips(vec![vec![ManaSymbol::Blue]]),
        );
        let check = |game: &GameState, active: bool| {
            let view = DerivedGameView::new(game);
            assert_eq!(
                bound_sources(game, &view).any(|object| object.id == source),
                active
            );
            assert_eq!(rules_out_payment(game, &request, &view), !active);
            assert_eq!(
                super::super::tally_bound::rules_out_payment(game, &request, &view),
                !active
            );
        };
        check(&game, false);
        let mut branch = game.clone();
        branch.object_mut(source).unwrap().abilities_mut()[0].functional_zones = vec![Zone::Hand];
        branch.refresh_continuous_state().unwrap();
        check(&branch, true);
        check(&game, false);
        branch.object_mut(source).unwrap().abilities_mut()[0].functional_zones =
            vec![Zone::Battlefield];
        branch.refresh_continuous_state().unwrap();
        check(&branch, false);

        // Zone membership can change before insertion into battlefield order.
        branch.object_mut(source).unwrap().zone = Zone::Battlefield;
        assert!(!branch.battlefield.contains(&source));
        let view = DerivedGameView::new(&branch);
        assert!(bound_sources(&branch, &view).any(|object| object.id == source));
        check(&game, false);
    }

    #[test]
    fn source_scoped_inactive_cost_modifier_does_not_block_color_proof() {
        use crate::{ids::PlayerId, costs::PaymentReason, mana::ManaCost};
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let mut inactive = crate::Ability::mana(crate::TotalCost::free(), vec![ManaSymbol::Blue]);
        inactive.functional_zones = vec![Zone::Hand];
        let modifier = crate::Ability::static_ability(
            crate::static_abilities::StaticAbility::reduce_activated_ability_costs_if_targets(
                crate::target::ObjectFilter::source(), 1,
                crate::static_abilities::ActivatedAbilityCostCondition::ThisAbility {
                    ability_index: Some(1),
                }, None));
        let definition = crate::cards::CardDefinitionBuilder::new(crate::ids::CardId::new(), "Scoped source")
            .card_types(vec![crate::types::CardType::Land])
            .with_ability(crate::Ability::mana(crate::TotalCost::free(), vec![ManaSymbol::Green]))
            .with_ability(inactive).with_ability(modifier).build();
        let modifier_source = game.create_object_from_definition(&definition, alice, Zone::Battlefield);
        let source = modifier_source;
        game.refresh_continuous_state().unwrap();
        let request = ManaPaymentRequest::new(alice, source, PaymentReason::CastSpell,
            ManaCost::from_pips(vec![vec![ManaSymbol::White]]));
        let view = DerivedGameView::new(&game);
        assert!(view.has_activated_ability_cost_modifiers(), "reproduces old blanket guard");
        assert!(!has_relevant_cost_modifiers(&game, &view));
        assert!(rules_out_payment(&game, &request, &view));
        drop(view);

        // The same scoped modifier on a currently active mana ability must
        // retain fallback, as must a modifier without a source-local filter.
        let make_modifier = |index, filter| crate::Ability::static_ability(
            crate::static_abilities::StaticAbility::reduce_activated_ability_costs_if_targets(
                filter, 1, crate::static_abilities::ActivatedAbilityCostCondition::ThisAbility {
                    ability_index: Some(index),
                }, None));
        game.object_mut(modifier_source).unwrap().abilities_mut().push(
            make_modifier(0, crate::target::ObjectFilter::source()));
        game.refresh_continuous_state().unwrap();
        assert!(has_relevant_cost_modifiers(&game, &DerivedGameView::new(&game)));
        game.object_mut(modifier_source).unwrap().abilities_mut().pop();
        game.object_mut(modifier_source).unwrap().abilities_mut().push(
            make_modifier(1, crate::target::ObjectFilter::default()));
        game.refresh_continuous_state().unwrap();
        assert!(has_relevant_cost_modifiers(&game, &DerivedGameView::new(&game)));
        let positive = ManaPaymentRequest::new(alice, source, PaymentReason::CastSpell,
            ManaCost::from_pips(vec![vec![ManaSymbol::Green]]));
        assert!(!rules_out_payment(&game, &positive, &DerivedGameView::new(&game)));
    }
}
