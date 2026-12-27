//! Declaration legality and consequences of changing combat characteristics.
use super::*;
use ironsmith::{
    Ability, AttackTarget, AttackerInfo, ChooseSpec, CombatState, EffectContext, EffectExecutor,
    StaticAbility, Step, Target,
    combat_state::{
        combat_damage_assignment_player, declare_attackers, declare_blockers, set_attacking_band,
    },
    decision::SelectFirstDecisionMaker,
    effects::{DealDamageEffect, GoadEffect},
    static_abilities::StaticAbilityId as Keyword,
};

const C: PlayerId = PlayerId(2);
const D: PlayerId = PlayerId(3);

fn body(g: &mut GameState, p: PlayerId, abilities: Vec<StaticAbility>) -> ObjectId {
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Combatant")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(3, 8));
    for a in abilities {
        b = b.with_ability(Ability::static_ability(a));
    }
    let x = g.create_object_from_definition(&b.build(), p, Zone::Battlefield);
    g.remove_summoning_sickness(x);
    x
}
fn fight(attacker: ObjectId, target: AttackTarget) -> CombatState {
    let mut combat = CombatState::default();
    combat.attackers.push(AttackerInfo {
        creature: attacker,
        target,
    });
    combat
}
fn attack(g: &GameState, x: ObjectId, p: Option<PlayerId>) -> bool {
    let mut state = g.clone();
    let d = p
        .into_iter()
        .map(|v| (x, AttackTarget::Player(v)))
        .collect();
    declare_attackers(&mut state, &mut CombatState::default(), d).is_ok()
}
fn can_block(g: &GameState, a: ObjectId, b: ObjectId) -> bool {
    ironsmith::can_block(g.object(a).unwrap(), g.object(b).unwrap(), g)
}

fn siege(c: &Case, g: &mut GameState) {
    let battle = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let printed = c.def.card.defense.unwrap();
    assert!(printed > 0);
    assert_eq!(g.counter_count(battle, CounterType::Defense), printed);
    let opts = g.legal_battle_protectors(battle);
    assert!(!opts.contains(&A) && opts.contains(&B) && opts.contains(&C));
    assert!(!g.set_battle_protector(battle, A));
    assert!(g.set_battle_protector(battle, B));
    let a = body(g, A, vec![]);
    let b = body(g, B, vec![]);
    let d = body(g, C, vec![]);
    g.refresh_continuous_state().unwrap();
    let target = AttackTarget::Battle(battle);
    match c.scenario.as_str() {
        "siege_choice" => {
            assert!(g.set_battle_protector(battle, C));
            assert_eq!(g.battle_protector(battle), Some(C));
        }
        "siege_control" | "siege_leave" => {
            if c.scenario == "siege_control" {
                g.set_current_controller(battle, B).unwrap();
            } else {
                g.leave_game(B).unwrap();
            }
            ironsmith::rules::state_based::apply_state_based_actions_with(
                g,
                &mut SelectFirstDecisionMaker,
            )
            .unwrap();
            let protector = g.battle_protector(battle).unwrap();
            assert_ne!(protector, B);
            assert!(g.legal_battle_protectors(battle).contains(&protector));
        }
        "siege_attack" => {
            for (player, x) in [(A, a), (B, b), (C, d)] {
                g.turn.active_player = player;
                let mut state = g.clone();
                assert_eq!(
                    declare_attackers(
                        &mut state,
                        &mut CombatState::default(),
                        vec![(x, target.clone())]
                    )
                    .is_ok(),
                    player != B
                );
            }
        }
        "siege_block" => {
            g.turn.active_player = C;
            let combat = fight(d, target);
            for x in [a, b] {
                assert_eq!(
                    declare_blockers(g, &mut combat.clone(), vec![(x, d)]).is_ok(),
                    x == b
                );
            }
        }
        "siege_animate" => {
            let mut overlay = c.def.clone();
            overlay.card.card_types = vec![CardType::Battle, CardType::Creature];
            overlay.card.power_toughness = Some(PowerToughness::fixed(3, 3));
            g.object_mut(battle)
                .unwrap()
                .apply_card_definition(&overlay);
            g.remove_summoning_sickness(battle);
            g.refresh_continuous_state().unwrap();
            assert!(
                g.calculated_card_types(battle)
                    .contains(&CardType::Creature)
            );
            assert!(!ironsmith::can_attack(g.object(battle).unwrap(), g));
            assert!(!can_block(g, b, battle));
        }
        "siege_change" => {
            g.turn.active_player = C;
            let mut combat = fight(d, target);
            combat.record_attacked_permanent_types(g);
            g.combat = Some(combat);
            g.set_current_controller(battle, D).unwrap();
            assert!(matches!(
                g.combat.as_ref().unwrap().attackers[0].target,
                AttackTarget::Nothing { .. }
            ));
        }
        "siege_zero" | "siege_never" => {
            // Install a zero-defense state without firing a last-counter-removal event.
            g.object_mut(battle)
                .unwrap()
                .counters
                .remove(&CounterType::Defense);
            ironsmith::apply_state_based_actions(g).unwrap();
            assert!(!g.battlefield.contains(&battle));
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            assert!(g.stack.is_empty());
        }
        "siege_target" | "siege_damage" | "siege_defense" => {
            assert!(
                ironsmith::compute_legal_targets(g, &ChooseSpec::AnyTarget, C, Some(d))
                    .contains(&Target::Object(battle))
            );
            g.add_counters(battle, CounterType::Defense, 2).unwrap();
            DealDamageEffect::new(2, ChooseSpec::SpecificObject(battle))
                .execute(
                    g,
                    &mut EffectContext::new_default(d, C)
                        .with_decision_maker(&mut SelectFirstDecisionMaker),
                )
                .unwrap();
            assert_eq!(g.counter_count(battle, CounterType::Defense), printed);
            assert_eq!(g.damage_on(battle), 0);
        }
        _ => unreachable!(),
    }
}

fn band(c: &Case, g: &mut GameState, x: ObjectId) {
    let ally = body(g, A, vec![StaticAbility::banding()]);
    let plain = body(g, A, vec![]);
    let extra = body(g, A, vec![]);
    let blocker = body(g, B, vec![]);
    let mut combat = fight(x, AttackTarget::Player(B));
    for y in [ally, plain, extra] {
        combat.attackers.push(AttackerInfo {
            creature: y,
            target: AttackTarget::Player(B),
        });
    }
    g.refresh_continuous_state().unwrap();
    assert!(set_attacking_band(g, &mut combat.clone(), vec![x, plain]).is_ok());
    assert!(set_attacking_band(g, &mut combat.clone(), vec![x, ally, plain, extra]).is_err());
    let mut split = combat.clone();
    split.attackers[1].target = AttackTarget::Player(C);
    assert!(set_attacking_band(g, &mut split, vec![x, ally]).is_err());
    set_attacking_band(g, &mut combat, vec![x, ally, plain]).unwrap();
    declare_blockers(g, &mut combat, vec![(blocker, plain)]).unwrap();
    for member in [x, ally, plain] {
        assert!(combat.blockers[&member].contains(&blocker));
    }
    assert!(!combat.blockers.contains_key(&extra));
    assert_eq!(
        combat_damage_assignment_player(g, &combat, blocker),
        Some(A)
    );
    if c.scenario == "band_damage" {
        let mut reverse = fight(blocker, AttackTarget::Player(A));
        reverse.blockers.insert(blocker, vec![x]);
        g.turn.active_player = B;
        assert_eq!(
            combat_damage_assignment_player(g, &reverse, blocker),
            Some(A)
        );
    }
}

fn shadow(c: &Case, g: &mut GameState, x: ObjectId) {
    let plain = body(g, B, vec![]);
    let wings = body(g, B, vec![StaticAbility::flying()]);
    let both = body(g, B, vec![StaticAbility::flying(), StaticAbility::shadow()]);
    let shade = body(g, B, vec![StaticAbility::shadow()]);
    g.refresh_continuous_state().unwrap();
    assert!(can_block(g, x, both));
    assert!(!can_block(g, x, wings));
    if c.scenario == "shadow_late" {
        let mut combat = fight(x, AttackTarget::Player(B));
        declare_blockers(g, &mut combat, vec![(both, x)]).unwrap();
        g.object_mut(both).unwrap().abilities_mut().clear();
        g.combat = Some(combat.clone());
        g.refresh_continuous_state().unwrap();
        assert!(!can_block(g, x, both));
        // Soltari Lancer has first strike only while attacking. The 3/8
        // blocker survives that step to deal damage in the regular one.
        if ironsmith::rules::combat::deals_first_strike_damage_with_game(g.object(x).unwrap(), g) {
            ironsmith::execute_combat_damage_step(g, &combat, true);
        }
        ironsmith::execute_combat_damage_step(g, &combat, false);
        assert!(g.damage_on(x) > 0);
        assert!(g.damage_on(both) > 0);
    } else {
        let flying = g.current_has_static_ability_id(x, Keyword::Flying);
        let add_flying = c.scenario == "shadow_flying";
        g.object_mut(x)
            .unwrap()
            .abilities_mut()
            .push(Ability::static_ability(if add_flying {
                StaticAbility::flying()
            } else {
                StaticAbility::shadow()
            }));
        g.refresh_continuous_state().unwrap();
        assert!(!can_block(g, x, plain));
        assert!(!can_block(g, x, wings));
        assert!(can_block(g, x, both));
        assert_eq!(can_block(g, x, shade), !flying && !add_flying);
    }
}

// Start at the resolution of the goad instruction. This isolates the
// declaration rules from the source-specific cost or trigger that led to it.
fn goad(c: &Case, g: &mut GameState) {
    let source = g.create_object_from_definition(&c.def, B, Zone::Stack);
    let x = body(g, A, vec![StaticAbility::flying()]);
    assert!(attack(g, x, None));
    let apply = |g: &mut GameState, player| {
        GoadEffect::new(ChooseSpec::SpecificObject(x))
            .execute(g, &mut EffectContext::new_default(source, player))
            .unwrap();
        g.refresh_continuous_state().unwrap();
    };
    apply(g, B);
    assert!(g.is_goaded(x));
    assert!(!attack(g, x, None));
    assert!(!attack(g, x, Some(B)));
    assert!(attack(g, x, Some(C)));
    match c.scenario.as_str() {
        "goad_multiple" => {
            apply(g, C);
            assert!(!attack(g, x, Some(B)) && !attack(g, x, Some(C)));
            assert!(attack(g, x, Some(D)));
            apply(g, D);
            for p in [B, C, D] {
                assert!(attack(g, x, Some(p)));
            }
            assert!(!attack(g, x, None));
        }
        "goad_again" => {
            declare_attackers(
                g,
                &mut CombatState::default(),
                vec![(x, AttackTarget::Player(C))],
            )
            .unwrap();
            g.untap(x);
            assert!(g.is_goaded(x));
            assert!(!attack(g, x, None) && attack(g, x, Some(C)));
        }
        "goad_tapped" => {
            g.tap(x);
            assert!(attack(g, x, None) && !attack(g, x, Some(C)));
            g.untap(x);
            g.set_summoning_sick(x);
            assert!(attack(g, x, None) && !attack(g, x, Some(C)));
        }
        "goad_loss" => {
            g.object_mut(x).unwrap().abilities_mut().clear();
            g.refresh_continuous_state().unwrap();
            assert!(!g.current_has_static_ability_id(x, Keyword::Flying));
            assert!(g.is_goaded(x) && !attack(g, x, None) && attack(g, x, Some(C)));
        }
        "goad_other" => assert!(attack(g, x, Some(D))),
        _ => unreachable!(),
    }
}

pub(super) fn run(c: &Case) {
    let mut g = GameState::new(
        vec!["Alice".into(), "Bob".into(), "Carol".into(), "Dave".into()],
        20,
    );
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    if c.scenario.starts_with("siege_") {
        return siege(c, &mut g);
    }
    if c.scenario.starts_with("goad_") {
        return goad(c, &mut g);
    }
    let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    g.remove_summoning_sickness(x);
    if c.scenario.starts_with("band_") {
        return band(c, &mut g, x);
    }
    if c.scenario.starts_with("shadow_") {
        return shadow(c, &mut g, x);
    }
    if c.scenario == "saddle" {
        let y = body(&mut g, B, vec![]);
        assert!(!g.is_saddled(x));
        assert!(attack(&g, x, Some(B)) && can_block(&g, y, x));
        g.tap(x);
        assert!(!attack(&g, x, Some(B)) && !can_block(&g, y, x));
    } else {
        assert!(matches!(c.scenario.as_str(), "dash" | "dash_forced"));
        g.set_summoning_sick(x);
        assert!(!attack(&g, x, Some(B)));
        g.add_counters(x, CounterType::Haste, 1).unwrap();
        assert!(attack(&g, x, Some(B)));
        assert_eq!(attack(&g, x, None), c.scenario == "dash");
    }
}
