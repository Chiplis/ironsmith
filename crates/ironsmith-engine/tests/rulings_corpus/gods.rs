//! Live characteristic changes, intervening comparisons and attack targets.
use super::*;
use ironsmith::{
    Ability, AbilityKind, AttackTarget, AttackerDeclaration, ColorSet, CombatState, EffectContext,
    EffectExecutor, ManaCost, ManaSymbol, StaticAbility, Step, Subtype, Target, TriggerQueue,
    Until, apply_attacker_declarations,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker,
    effects::{CreateTokenEffect, EmitKeywordActionEffect},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    types::Supertype,
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn apply(g: &mut GameState, id: ObjectId, m: Modification) {
    let source = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(source, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn attack(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    for &id in ids {
        g.remove_summoning_sickness(id);
    }
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut state = CombatState::default();
    let mut q = TriggerQueue::new();
    let list: Vec<_> = ids
        .iter()
        .map(|&creature| AttackerDeclaration {
            creature,
            target: AttackTarget::Player(B),
        })
        .collect();
    apply_attacker_declarations(g, &mut state, &mut q, &list).unwrap();
    g.combat = Some(state);
    q
}

fn god(c: &Case, mode: &str, symbol: &str, missing: usize) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let pip = match symbol {
        "W" => ManaSymbol::White,
        "U" => ManaSymbol::Blue,
        "B" => ManaSymbol::Black,
        "R" => ManaSymbol::Red,
        "G" => ManaSymbol::Green,
        _ => unreachable!(),
    };
    let support = CardDefinitionBuilder::new(CardId::new(), "Offering")
        .card_types(vec![CardType::Enchantment])
        .mana_cost(ManaCost::from_symbols(vec![pip]))
        .build();
    let check = |g: &GameState, on: bool, lost: bool| {
        assert_eq!(g.current_is_creature(id), on);
        assert!(g.current_has_supertype(id, Supertype::Legendary));
        assert!(g.object_has_card_type(id, CardType::Enchantment));
        assert_eq!(
            g.object_has_ability(id, &StaticAbility::indestructible()),
            !lost
        );
        if mode == "type" {
            assert_eq!(g.current_has_subtype(id, Subtype::God), on);
        }
    };
    check(&g, false, false);
    for _ in 1..missing {
        g.create_object_from_definition(&support, A, Zone::Battlefield);
    }
    g.create_object_from_definition(&support, B, Zone::Battlefield);
    check(&g, false, false);
    let last = g.create_object_from_definition(&support, A, Zone::Battlefield);
    check(&g, true, false);
    if mode == "combat" {
        attack(&mut g, &[id]);
        assert!(ironsmith::combat_state::is_attacking(
            g.combat.as_ref().unwrap(),
            id
        ));
    }
    if mode == "lose" {
        apply(&mut g, id, Modification::RemoveAllAbilities);
        check(&g, true, true);
    }
    let before = g.calculated_power(id).unwrap();
    g.add_counters(id, PLUS, 2).unwrap();
    assert_eq!(g.calculated_power(id), Some(before + 2));
    g.move_object_by_effect(last, Zone::Exile).unwrap();
    g.refresh_continuous_state().unwrap();
    check(&g, false, mode == "lose");
    assert_eq!(g.counter_count(id, PLUS), 2);
    if mode == "combat" {
        assert!(!ironsmith::combat_state::is_attacking(
            g.combat.as_ref().unwrap(),
            id
        ));
    }
    g.create_object_from_definition(&support, A, Zone::Battlefield);
    g.refresh_continuous_state().unwrap();
    check(&g, true, mode == "lose");
    assert_eq!(g.calculated_power(id), Some(before + 2));
    if mode == "combat" {
        assert!(!ironsmith::combat_state::is_attacking(
            g.combat.as_ref().unwrap(),
            id
        ));
    }
}

fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
}

fn evolve(c: &Case, mode: &str, holder: &str) {
    let mut base = game();
    let src = base.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let id = if holder == "token" {
        let d = CardDefinitionBuilder::new(CardId::new(), "Learner")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 3))
            .build();
        base.create_token_object_from_definition(&d, A, Zone::Battlefield)
    } else {
        src
    };
    let p = base.calculated_power(id).unwrap();
    let t = base.calculated_toughness(id).unwrap();
    let enter = |power: i32, toughness: i32, counters: bool, n: i32, expected: usize| {
        let mut g = base.clone();
        let mut d = CardDefinitionBuilder::new(CardId::new(), "Newcomer")
            .token()
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(power, toughness));
        if counters {
            d = d.with_ability(Ability::static_ability(
                StaticAbility::enters_with_counters(PLUS, 2),
            ));
        }
        CreateTokenEffect::you(d.build(), n)
            .execute(&mut g, &mut EffectContext::new_default(src, A))
            .unwrap();
        let newcomer = *g.battlefield.last().unwrap();
        assert_ne!(newcomer, id);
        assert_eq!(
            g.counter_count(newcomer, PLUS),
            if counters { 2 } else { 0 }
        );
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        q.entries.retain(|e| e.source == id);
        assert_eq!(
            q.entries.len(),
            expected,
            "newcomer {power}/{toughness}, subject {p}/{t}"
        );
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut SelectFirstDecisionMaker).unwrap();
        assert_eq!(g.stack.len(), expected);
        (g, newcomer)
    };
    enter(p, t, false, 1, 0);
    let counter = |mut g: GameState, want: u32| {
        resolve(&mut g);
        assert_eq!(g.counter_count(id, PLUS), want);
    };
    match mode {
        "compare" => {
            counter(enter(p + 1, t, false, 1, 1).0, 1);
            counter(enter(p, t + 1, false, 1, 1).0, 1);
        }
        "counters" => counter(enter(p, t, true, 1, 1).0, 1),
        "multiple" => {
            let (mut g, _) = enter(p + 1, t + 1, false, 2, 2);
            resolve(&mut g);
            assert_eq!(g.counter_count(id, PLUS), 1);
            counter(g, 1);
        }
        "swap" => {
            let (mut g, other) = enter(p, t + 1, false, 1, 1);
            apply(
                &mut g,
                other,
                Modification::ModifyPowerToughness {
                    power: 1,
                    toughness: -1,
                },
            );
            counter(g, 1);
        }
        "recheck" => {
            let (mut g, other) = enter(p + 1, t, false, 1, 1);
            let mut gone = g.clone();
            gone.move_object_by_effect(other, Zone::Exile).unwrap();
            counter(gone, 1);
            apply(
                &mut g,
                other,
                Modification::ModifyPowerToughness {
                    power: -1,
                    toughness: 0,
                },
            );
            counter(g.clone(), 0);
            g.move_object_by_effect(other, Zone::Exile).unwrap();
            counter(g, 0);
        }
        _ => unreachable!(),
    }
}

fn mentor(c: &Case, mode: &str, holder: &str) {
    let mut base = game();
    let src = base.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let id = if holder == "equipment" {
        let host = creature(&mut base, "Standard bearer", 2, 3);
        assert!(base.attach_object_to_target(src, AttachmentTarget::Object(host)));
        host
    } else {
        src
    };
    let p = base.calculated_power(id).unwrap();
    let announce = |power: i32, expect: bool| {
        let mut g = base.clone();
        let target = creature(&mut g, "Student", power, 3);
        creature(&mut g, "Not attacking", 0, 2);
        let mut q = attack(&mut g, &[id, target]);
        // Ordruun Mentor has a second attack trigger. Isolate mentor.
        q.entries.retain(|e| {
            e.source == id
                && (c.name != "Ordruun Mentor"
                    || e.ability
                        .effects
                        .flattened_default_effects()
                        .iter()
                        .any(|e| e.downcast_ref::<EmitKeywordActionEffect>().is_some()))
        });
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut SelectFirstDecisionMaker).unwrap();
        assert_eq!(g.stack.len(), usize::from(expect));
        if expect {
            assert_eq!(g.stack.last().unwrap().targets, [Target::Object(target)]);
        }
        (g, target)
    };
    announce(p, false);
    let (mut g, target) = announce(p - 1, true);
    let check = |mut state: GameState, want: u32| {
        resolve(&mut state);
        assert_eq!(state.counter_count(target, PLUS), want);
    };
    check(g.clone(), 1);
    if mode == "leave" {
        let mut okay = g.clone();
        okay.move_object_by_effect(id, Zone::Exile).unwrap();
        check(okay, 1);
        apply(
            &mut g,
            id,
            Modification::ModifyPowerToughness {
                power: -1,
                toughness: 0,
            },
        );
        g.move_object_by_effect(id, Zone::Exile).unwrap();
        check(g, 0);
    } else {
        apply(
            &mut g,
            target,
            Modification::ModifyPowerToughness {
                power: 1,
                toughness: 0,
            },
        );
        check(g, 0);
    }
}

fn lord(name: &str, route: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}

fn sliver(c: &Case, mode: &str) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let ally = CardDefinitionBuilder::new(CardId::new(), "Red Sliver")
        .card_types(vec![CardType::Creature])
        .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Red]))
        .subtypes(vec![Subtype::Sliver])
        .power_toughness(PowerToughness::fixed(2, 3))
        .build();
    let other = g.create_object_from_definition(&ally, A, Zone::Battlefield);
    let outsider = creature(&mut g, "Non-Sliver", 2, 3);
    if mode == "stack" {
        let (p, t) = (
            g.calculated_power(src).unwrap(),
            g.calculated_toughness(src).unwrap(),
        );
        let muscle = lord("Muscle Sliver", "muscle-sliver");
        let wing = lord("Winged Sliver", "winged-sliver");
        let per = if c.name == "Sliver Legion" { 3 } else { 1 };
        for i in 1..=2 {
            g.create_object_from_definition(&muscle, A, Zone::Battlefield);
            g.create_object_from_definition(&wing, A, Zone::Battlefield);
            assert_eq!(
                (g.calculated_power(src), g.calculated_toughness(src)),
                (Some(p + i * per), Some(t + i * per))
            );
            assert!(g.object_has_ability(src, &StaticAbility::flying()));
            assert_eq!(g.calculated_power(outsider), Some(2));
            assert!(!g.object_has_ability(outsider, &StaticAbility::flying()));
        }
    } else {
        let swamp = CardDefinitionBuilder::new(CardId::new(), "Swamp")
            .card_types(vec![CardType::Land])
            .subtypes(vec![Subtype::Swamp])
            .build();
        g.create_object_from_definition(&swamp, A, Zone::Battlefield);
        let trigger = |g: &GameState, who| {
            g.current_abilities(who)
                .unwrap()
                .iter()
                .filter(|a| matches!(&a.kind, AbilityKind::Triggered(_)))
                .count()
        };
        if mode == "damage" {
            let (departing, damage) = if c.name == "Sliver Legion" {
                (
                    g.create_object_from_definition(&ally, A, Zone::Battlefield),
                    4,
                )
            } else {
                (src, 3)
            };
            assert_eq!(g.calculated_toughness(other), Some(damage + 1));
            g.mark_damage(other, damage as u32);
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut q).unwrap();
            assert!(g.battlefield.contains(&other));
            g.move_object_by_effect(departing, Zone::Exile).unwrap();
            assert_eq!(g.calculated_toughness(other), Some(damage));
            ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut q).unwrap();
            assert!(!g.battlefield.contains(&other));
        } else {
            let check = |g: &GameState, on: bool| match c.name.as_str() {
                "Sedge Sliver" | "Sliver Legion" => {
                    assert_eq!(
                        g.calculated_power(src),
                        Some(g.object(src).unwrap().power().unwrap() + i32::from(on))
                    );
                    assert_eq!(
                        g.calculated_power(other),
                        Some(if c.name == "Sliver Legion" && !on {
                            2
                        } else {
                            3
                        })
                    );
                }
                "Ghostflame Sliver" => {
                    assert_eq!(g.current_colors(src) == Some(ColorSet::COLORLESS), on);
                    assert_eq!(g.current_colors(other), Some(ColorSet::COLORLESS));
                }
                _ => {
                    assert_eq!(trigger(g, src), usize::from(on));
                    assert_eq!(trigger(g, other), 1);
                }
            };
            check(&g, true);
            apply(&mut g, src, Modification::SetSubtypes(vec![Subtype::Human]));
            assert!(!g.current_has_subtype(src, Subtype::Sliver));
            check(&g, false);
        }
    }
}

pub(super) fn run(c: &Case) {
    let parts: Vec<_> = c.scenario.split(':').collect();
    match parts.as_slice() {
        ["god", mode, pip, n] => god(c, mode, pip, n.parse().unwrap()),
        ["evolve", mode, holder] => evolve(c, mode, holder),
        ["mentor", mode, holder] => mentor(c, mode, holder),
        ["sliver", mode] => sliver(c, mode),
        _ => unreachable!(),
    }
}
