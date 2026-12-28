//! Shared counter rules use the named card as a recipient, source, or
//! excluded object. Dedicated scenarios additionally resolve printed abilities.
use super::*;
use ironsmith::{
    Ability, AbilityKind, AttackTarget, AttackerInfo, ChooseSpec, CombatState, DecisionMaker,
    Effect, EffectContext, EffectExecutor, LegalAction, ManaSymbol, PlayerFilter, StackEntry,
    StaticAbility, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker,
    decisions::{
        context::{PriorityContext, ProliferateContext},
        specs::ProliferateResponse,
    },
    effects::{DealDamageEffect, MoveToZoneEffect},
    events::KeywordActionKind,
    game_loop::{execute_combat_damage_step, resolve_stack_entry_with, run_priority_loop_with},
    triggers::Trigger,
};

const P: CounterType = CounterType::PlusOnePlusOne;
const M: CounterType = CounterType::MinusOneMinusOne;
fn body() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Control body")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(5, 5))
        .build()
}
fn companion(name: &str, route: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
}
fn sba(g: &mut GameState) {
    ironsmith::rules::state_based::apply_state_based_actions_with(g, &mut SelectFirstDecisionMaker)
        .unwrap();
}
fn modify(g: &mut GameState, id: ObjectId, change: Modification) {
    let source = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(source, A, EffectTarget::Specific(id), change)
            .until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}

struct Picks {
    first: ObjectId,
    second: ObjectId,
    exiled: ObjectId,
    blank: ObjectId,
    empty: bool,
    calls: usize,
    before: bool,
    after: bool,
    total: usize,
}
impl DecisionMaker for Picks {
    fn decide_priority(&mut self, g: &GameState, _: &PriorityContext) -> LegalAction {
        if self.calls == 0 && !g.stack.is_empty() {
            self.before = true;
        }
        if self.calls > 0 {
            assert_eq!(self.calls, self.total, "priority between proliferations");
            assert_eq!(
                g.counter_count(self.first, P),
                if self.empty { 2 } else { 3 }
            );
            assert!(
                !g.player(A).unwrap().hand.is_empty(),
                "priority before final instruction"
            );
            self.after = true;
        }
        LegalAction::PassPriority
    }
    fn decide_proliferate(&mut self, _: &GameState, c: &ProliferateContext) -> ProliferateResponse {
        let offered = |x| c.eligible_permanents.iter().any(|p| p.0 == x);
        assert!(offered(self.first) && offered(self.second));
        assert!(!offered(self.exiled) && !offered(self.blank));
        assert!(c.eligible_players.iter().any(|p| p.0 == A));
        assert!(c.eligible_players.iter().any(|p| p.0 == B));
        self.calls += 1;
        if self.empty {
            ProliferateResponse::default()
        } else if self.calls == 1 {
            ProliferateResponse {
                permanents: vec![self.first],
                players: vec![B],
            }
        } else {
            ProliferateResponse {
                permanents: vec![self.second],
                players: vec![A],
            }
        }
    }
}
fn proliferate(c: &Case, kind: &str, mode: &str) {
    let mut g = game();
    let first = g.create_object_from_definition(&body(), B, Zone::Battlefield);
    // Keep the second subject alive after two -1/-1 counters.
    let second = creature(&mut g, "Mine", 4, 4);
    let blank = creature(&mut g, "Blank", 2, 2);
    let exiled = g.create_object_from_definition(&c.def, A, Zone::Exile);
    g.add_counters(exiled, CounterType::Time, 1);
    g.add_counters(first, P, 2);
    g.add_counters(first, CounterType::Charge, 3);
    g.add_counters(second, M, 1);
    g.add_player_counters_with_source(A, CounterType::Energy, 2, None, None)
        .unwrap();
    for k in [CounterType::Poison, CounterType::Rad] {
        g.add_player_counters_with_source(B, k, 2, None, None)
            .unwrap();
    }
    // Even an empty set must produce the keyword action and the trigger.
    let observer = CardDefinitionBuilder::new(CardId::new(), "Observer")
        .card_types(vec![CardType::Enchantment])
        .with_ability(Ability::triggered(
            Trigger::keyword_action(KeywordActionKind::Proliferate, PlayerFilter::You),
            vec![Effect::gain_life(1)],
        ))
        .build();
    let source = g.create_object_from_definition(&observer, A, Zone::Battlefield);
    // A pass-only prompt is automatically answered by the priority loop.
    // Give both players a legal instant-speed response which Picks declines.
    let response = CardDefinitionBuilder::new(CardId::new(), "Response")
        .card_types(vec![CardType::Artifact])
        .with_activated(ironsmith::TotalCost::free(), vec![Effect::gain_life(1)])
        .build();
    for player in [A, B] {
        g.create_object_from_definition(&response, player, Zone::Battlefield);
    }
    g.create_object_from_definition(&body(), A, Zone::Library);
    let twice = kind == "twice";
    if twice {
        g.push_to_stack(StackEntry::ability(
            source,
            A,
            vec![Effect::proliferate(2), Effect::draw(1)],
        ));
    } else {
        let spell = if mode == "spell" {
            c.def.clone()
        } else {
            companion("Steady Progress", "steady-progress")
        };
        let id = g.create_object_from_definition(&spell, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(id, A));
    }
    let mut dm = Picks {
        first,
        second,
        blank,
        exiled,
        empty: kind == "empty",
        calls: 0,
        before: false,
        after: false,
        total: if twice { 2 } else { 1 },
    };
    run_priority_loop_with(&mut g, &mut TriggerQueue::new(), &mut dm)
        .unwrap()
        .expect_complete();
    assert!(dm.before && dm.after);
    assert_eq!(dm.calls, dm.total);
    assert_eq!(g.player(A).unwrap().life, 20 + dm.total as i32);
    assert_eq!(g.player(A).unwrap().energy_counters, 2 + u32::from(twice));
    assert_eq!(g.counter_count(second, M), 1 + u32::from(twice));
    let add = u32::from(!dm.empty);
    assert_eq!(g.counter_count(first, P), 2 + add);
    assert_eq!(g.counter_count(first, CounterType::Charge), 3 + add);
    for k in [CounterType::Poison, CounterType::Rad] {
        assert_eq!(g.player(B).unwrap().counter_count(k), 2 + add);
    }
    assert_eq!(g.counter_count(exiled, CounterType::Time), 1);
}

fn cancel(c: &Case) {
    for (plus, minus) in [(3, 2), (2, 2), (2, 3)] {
        let mut g = game();
        let exile = g.create_object_from_definition(&c.def, A, Zone::Exile);
        let live = if c.def.is_permanent()
            && !c.def.card.subtypes.contains(&ironsmith::Subtype::Aura)
            && plus > minus
        {
            g.create_object_from_definition(&c.def, A, Zone::Battlefield)
        } else {
            creature(&mut g, "Body", 4, 4)
        };
        for id in [live, exile] {
            let o = g.object_mut(id).unwrap();
            o.add_counters(P, plus);
            o.add_counters(M, minus);
            o.add_counters(CounterType::Charge, 2);
        }
        sba(&mut g);
        assert_eq!(g.counter_count(live, P), plus.saturating_sub(minus));
        assert_eq!(g.counter_count(live, M), minus.saturating_sub(plus));
        assert_eq!(g.counter_count(live, CounterType::Charge), 2);
        assert_eq!(
            (g.counter_count(exile, P), g.counter_count(exile, M)),
            (plus, minus)
        );
    }
}

fn finality(c: &Case) {
    for n in [0, 1, 3] {
        for dest in [Zone::Hand, Zone::Graveyard, Zone::Library] {
            let mut g = game();
            let src = g.create_object_from_definition(
                &c.def,
                A,
                if c.def.is_permanent() {
                    Zone::Battlefield
                } else {
                    Zone::Stack
                },
            );
            let candidate = if c.scenario == "finality_any" {
                CardDefinitionBuilder::new(CardId::new(), "Host")
                    .card_types(vec![CardType::Artifact])
                    .build()
            } else if c.def.is_permanent() {
                c.def.clone()
            } else {
                body()
            };
            let id = g.create_object_from_definition(&candidate, B, Zone::Battlefield);
            let stable = g.object(id).unwrap().stable_id;
            if n > 0 {
                g.add_counters(id, CounterType::Finality, n);
            }
            if c.scenario == "finality_strip" {
                modify(&mut g, id, Modification::RemoveAllAbilities);
                assert!(g.current_abilities(id).unwrap().is_empty());
            }
            MoveToZoneEffect::new(ChooseSpec::SpecificObject(id), dest, false)
                .execute(&mut g, &mut EffectContext::new_default(src, A))
                .unwrap();
            let moved = g.find_object_by_stable_id(stable).unwrap();
            let actual = g.object(moved).unwrap().zone;
            assert_eq!(
                actual,
                if n > 0 && dest == Zone::Graveyard {
                    Zone::Exile
                } else {
                    dest
                }
            );
            assert_eq!(g.counter_count(moved, CounterType::Finality), 0);
        }
    }
}

fn adapt(c: &Case, n: u32) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    for s in [
        ManaSymbol::Green,
        ManaSymbol::Blue,
        ManaSymbol::Black,
        ManaSymbol::White,
        ManaSymbol::Red,
    ] {
        g.player_mut(A).unwrap().mana_pool.add(s, 10);
    }
    let (index, program) = g
        .current_abilities(id)
        .unwrap()
        .into_iter()
        .enumerate()
        .find_map(|(i, a)| match a.kind {
            AbilityKind::Activated(x) if !x.is_mana_ability() => Some((i, x.effects)),
            _ => None,
        })
        .unwrap();
    g.add_counters(id, P, 1);
    for expect in [1, n] {
        assert!(ironsmith::compute_legal_actions(&g,A).unwrap().iter().any(|a|matches!(a,LegalAction::ActivateAbility{source,ability_index} if *source==id && *ability_index==index)));
        g.push_to_stack(StackEntry::ability(id, A, program.clone()));
        resolve(&mut g);
        assert_eq!(g.counter_count(id, P), expect);
        g.remove_counters(id, P, expect, None, None).unwrap();
    }
}

fn doubled(c: &Case) {
    for copies in 0..=if c.scenario == "corpsejack" { 3 } else { 1 } {
        let mut g = game();
        let target = creature(&mut g, "Recipient", 2, 2);
        g.add_counters(target, P, 3);
        g.add_counters(target, CounterType::Charge, 2);
        let source = g.create_object_from_definition(&c.def, A, Zone::Exile);
        for _ in 0..copies {
            let d = if c.scenario == "corpsejack" {
                c.def.clone()
            } else {
                companion("Branching Evolution", "branching-evolution")
            };
            g.create_object_from_definition(&d, A, Zone::Battlefield);
        }
        let recipient = ChooseSpec::SpecificObject(target);
        let action = if c.scenario == "corpsejack" {
            Effect::plus_one_counters(3, recipient)
        } else {
            Effect::double_counters((c.scenario == "double_plus").then_some(P), recipient)
        };
        g.push_to_stack(StackEntry::ability(source, A, vec![action]));
        resolve(&mut g);
        assert_eq!(g.counter_count(target, P), 3 + (3 << copies));
        assert_eq!(
            g.counter_count(target, CounterType::Charge),
            if c.scenario == "double_all" { 4 } else { 2 }
        );
    }
}
fn poison(c: &Case) {
    for n in [9, 10, 11] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Exile);
        g.add_player_counters_with_source(B, CounterType::Poison, n, Some(src), Some(A))
            .unwrap();
        assert!(g.player(B).unwrap().is_in_game());
        sba(&mut g);
        assert_eq!(g.player(B).unwrap().is_in_game(), n < 10);
        assert!(g.stack.is_empty());
    }
}
fn toxic(c: &Case, kind: &str, mode: &str) {
    let (mut def, n) = if mode == "shared" {
        (
            CardDefinitionBuilder::new(CardId::new(), "Toxic attacker")
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(2, 2))
                .toxic(1)
                .build(),
            1,
        )
    } else {
        (c.def.clone(), mode.parse::<u32>().unwrap())
    };
    // Toxic causes the damage source's controller to give poison counters.
    // Test both controllers of Vorinclex, as well as the unmodified case.
    let variants: &[Option<PlayerId>] = if kind == "vorinclex" {
        &[None, Some(A), Some(B)]
    } else {
        &[None, Some(A)]
    };
    for &variant in variants {
        let active = variant.is_some();
        let mut g = game();
        if mode == "shared" {
            g.create_object_from_definition(&c.def, A, Zone::Exile);
        }
        if active && kind == "stack" {
            def.abilities
                .push(Ability::static_ability(StaticAbility::toxic(1)));
        }
        let src = g.create_object_from_definition(&def, A, Zone::Battlefield);
        if active && kind == "multiply" {
            g.create_object_from_definition(
                &companion("Gratuitous Violence", "gratuitous-violence"),
                A,
                Zone::Battlefield,
            );
        }
        if active && kind == "vorinclex" {
            g.create_object_from_definition(
                &companion("Vorinclex, Monstrous Raider", "vorinclex-monstrous-raider"),
                variant.unwrap(),
                Zone::Battlefield,
            );
        }
        if active && kind == "damage" {
            g.add_counters(src, P, 3);
        }
        let mut combat = CombatState::default();
        combat.attackers.push(AttackerInfo {
            creature: src,
            target: AttackTarget::Player(B),
        });
        let power = g.calculated_power(src).unwrap();
        assert!(power > 0);
        let first = g.object_has_ability(src, &StaticAbility::first_strike())
            || g.object_has_ability(src, &StaticAbility::double_strike());
        if active && kind == "recipient" {
            DealDamageEffect::new(1, ChooseSpec::SpecificPlayer(B))
                .execute(&mut g, &mut EffectContext::new_default(src, A))
                .unwrap();
            assert_eq!(g.player(B).unwrap().life, 19);
            assert_eq!(g.player(B).unwrap().poison_counters, 0);
            let blocker = CardDefinitionBuilder::new(CardId::new(), "Blocker")
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(0, 30))
                .build();
            let other = g.create_object_from_definition(&blocker, B, Zone::Battlefield);
            combat.blockers.insert(src, vec![other]);
            combat.blocked_attackers.insert(src);
            combat.block_declaration_complete = true;
            execute_combat_damage_step(&mut g, &combat, first);
            assert_eq!(g.damage_on(other), power as u32);
            assert_eq!(g.player(B).unwrap().poison_counters, 0);
        } else {
            execute_combat_damage_step(&mut g, &combat, first);
            let damage = if active && kind == "multiply" {
                power * 2
            } else {
                power
            };
            let poison = if active && kind == "stack" {
                n + 1
            } else if active && kind == "vorinclex" {
                if variant == Some(A) { n * 2 } else { n / 2 }
            } else {
                n
            };
            assert_eq!(g.player(B).unwrap().life, 20 - damage);
            assert_eq!(g.player(B).unwrap().poison_counters, poison);
        }
    }
}
pub(super) fn run(c: &Case) {
    let (kind, mode) = c.scenario.split_once(':').unwrap_or((&c.scenario, ""));
    match kind {
        "eligible" | "empty" | "all_kinds" | "twice" | "priority" | "rad" => {
            proliferate(c, kind, mode)
        }
        "cancel" => cancel(c),
        "adapt" => adapt(c, mode.parse().unwrap()),
        "finality_move" | "finality_any" | "finality_strip" | "finality_multiple" => finality(c),
        "poison" => poison(c),
        "multiply" | "damage" | "recipient" | "stack" | "vorinclex" => toxic(c, kind, mode),
        "double_plus" | "double_all" | "corpsejack" => doubled(c),
        _ => panic!("unexpected counters scenario"),
    }
}
