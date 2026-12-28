use super::*;
use ironsmith::{
    AttackTarget, AttackerInfo, ChooseSpec, CombatState, DecisionMaker, Effect, EffectContext,
    EffectExecutor, ObjectFilter, StackEntry, Step, Supertype, Target, TriggerQueue, TurnRunner,
    TurnRunnerState, apply_state_based_actions,
    combat_state::declare_blockers,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::BooleanContext,
    effects::RingTemptsYouEffect,
    game_loop::{put_triggers_on_stack_with_dm, resolve_stack_entry_with},
};

fn body(p: i32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(p, 6))
        .build()
}
fn populate(g: &mut GameState, n: usize) -> Vec<ObjectId> {
    (0..n).map(|_| creature(g, "Witness", 3, 6)).collect()
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn bless(g: &mut GameState, expected: bool) {
    g.refresh_continuous_state().unwrap();
    assert_eq!(g.has_citys_blessing(A), expected);
    assert!(!g.has_citys_blessing(B));
}
struct Decline(bool);
impl DecisionMaker for Decline {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        self.0 = true;
        false
    }
}

fn world(c: &Case) {
    let rival = CardDefinitionBuilder::new(CardId::new(), "Other world")
        .card_types(vec![CardType::Enchantment])
        .supertypes(vec![Supertype::World])
        .build();
    for (old, new) in [(&c.def, &rival), (&rival, &c.def)] {
        let mut g = game();
        let x = g.create_object_from_definition(old, A, Zone::Battlefield);
        let y = g.create_object_from_definition(new, B, Zone::Battlefield);
        let key = g.object(x).unwrap().stable_id;
        assert_eq!(g.battlefield.len(), 2);
        apply_state_based_actions(&mut g).unwrap();
        assert_eq!(g.battlefield.len(), 1);
        assert!(g.battlefield.contains(&y));
        assert!(
            g.players[0]
                .graveyard
                .contains(&g.find_object_by_stable_id(key).unwrap())
        );
    }
    let mut g = game();
    let source = creature(&mut g, "Return both", 1, 1);
    let keys = [&c.def, &rival].map(|d| {
        let id = g.create_object_from_definition(d, A, Zone::Hand);
        g.object(id).unwrap().stable_id
    });
    g.push_to_stack(StackEntry::ability(
        source,
        A,
        vec![Effect::move_to_zone(
            ChooseSpec::All(ObjectFilter::default().in_zone(Zone::Hand)),
            Zone::Battlefield,
            false,
        )],
    ));
    resolve(&mut g);
    assert_eq!(g.battlefield.len(), 3);
    apply_state_based_actions(&mut g).unwrap();
    for key in keys {
        assert!(
            g.players[0]
                .graveyard
                .contains(&g.find_object_by_stable_id(key).unwrap()),
            "Simultaneous worlds must both leave"
        );
    }
}
fn spell(c: &Case, d: &CardDefinition, g: &mut GameState, lose: Option<ObjectId>, expected: bool) {
    for _ in 0..4 {
        g.create_object_from_definition(&body(3), A, Zone::Library);
    }
    let target = g.create_object_from_definition(&body(3), B, Zone::Battlefield);
    let id = g.create_object_from_definition(d, A, Zone::Stack);
    let mut e = StackEntry::new(id, A);
    if d.card.name == "Expel from Orazca" {
        e.targets = vec![Target::Object(target)];
    }
    g.push_to_stack(e);
    bless(g, false);
    if let Some(x) = lose {
        g.move_object_by_effect(x, Zone::Exile).unwrap();
    }
    if c.scenario == "decline" {
        // The default effect still returns the card to hand below ten.
        let mut below = g.clone();
        let first = below.battlefield[0];
        assert_ne!(first, target);
        below.move_object_by_effect(first, Zone::Exile).unwrap();
        resolve(&mut below);
        bless(&mut below, false);
        assert_eq!(below.players[1].hand.len(), 1);
        assert!(below.players[1].library.is_empty());
        let mut accept = g.clone();
        resolve(&mut accept);
        bless(&mut accept, true);
        assert_eq!(accept.players[1].library.len(), 1);
        assert!(accept.players[1].hand.is_empty());
        let mut dm = Decline(false);
        resolve_stack_entry_with(g, &mut dm)
            .unwrap()
            .expect_complete();
        assert!(dm.0, "the blessed caster must be offered the choice");
        assert_eq!(
            g.players[1].hand.len(),
            1,
            "declined top, target still on battlefield: {}",
            g.battlefield.contains(&target)
        );
        assert!(g.players[1].library.is_empty());
    } else {
        resolve(g);
    }
    bless(g, expected);
    if d.card.name == "Secrets of the Golden City" {
        assert_eq!(g.players[0].hand.len(), if expected { 3 } else { 2 });
    }
    if d.card.name == "Golden Demise" {
        assert_eq!(g.calculated_power(target), Some(1));
    }
}
fn ascend(c: &Case) {
    let instant = matches!(
        c.name.as_str(),
        "Golden Demise"
            | "Pride of Conquerors"
            | "Expel from Orazca"
            | "Secrets of the Golden City"
            | "Vona's Hunger"
    );
    let mut g = game();
    match c.scenario.as_str() {
        "spell" | "shared:spell" => {
            for lose in [false, true] {
                let mut g = game();
                let v = populate(
                    &mut g,
                    if instant || c.name == "Arch of Orazca" {
                        10
                    } else {
                        9
                    },
                );
                let def = if c.name == "Arch of Orazca" {
                    super::subject(
                        &serde_json::json!({"route":"golden-demise","faces":["Golden Demise"]}),
                    )
                    .remove(0)
                } else {
                    c.def.clone()
                };
                spell(c, &def, &mut g, lose.then_some(v[0]), !lose);
            }
        }
        "below" => {
            let v = populate(&mut g, 10);
            bless(&mut g, false);
            g.move_object_by_effect(v[0], Zone::Exile).unwrap();
            if c.name == "Arch of Orazca" {
                g.move_object_by_effect(v[1], Zone::Exile).unwrap();
                g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                bless(&mut g, false);
            } else {
                if !instant {
                    g.move_object_by_effect(v[1], Zone::Exile).unwrap();
                }
                spell(c, &c.def, &mut g, None, false);
                if c.name == "Golden Demise" {
                    assert_eq!(g.calculated_power(v[1]), Some(1));
                }
            }
        }
        "decline" | "demise" | "pride" => {
            let blessed = c.scenario != "pride";
            let v = populate(&mut g, if blessed { 10 } else { 9 });
            spell(c, &c.def, &mut g, None, blessed);
            if c.scenario == "pride" {
                assert_eq!(g.calculated_power(v[0]), Some(4));
                g.grant_citys_blessing(A);
                bless(&mut g, true);
                assert_eq!(g.calculated_power(v[0]), Some(4));
            } else if c.scenario == "demise" {
                assert_eq!(g.calculated_power(v[0]), Some(3));
                let late = g.create_object_from_definition(&body(3), B, Zone::Battlefield);
                assert_eq!(g.calculated_power(late), Some(3));
            }
        }
        "permanent" => {
            populate(&mut g, if instant { 10 } else { 9 });
            bless(&mut g, false);
            if instant {
                spell(c, &c.def, &mut g, None, true);
            } else {
                g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                bless(&mut g, true);
            }
            let ids: Vec<_> = g.battlefield.iter().copied().collect();
            for id in ids {
                g.move_object_by_effect(id, Zone::Exile).unwrap();
            }
            assert!(g.battlefield.is_empty());
            g.next_turn();
            bless(&mut g, true);
        }
        "land" | "zero" | "shared:zero" => {
            populate(&mut g, 8);
            let d = if instant {
                super::subject(
                    &serde_json::json!({"route":"dusk-charger","faces":["Dusk Charger"]}),
                )
                .remove(0)
            } else {
                c.def.clone()
            };
            g.create_object_from_definition(&d, A, Zone::Battlefield);
            bless(&mut g, false);
            if c.scenario == "land" {
                let land = CardDefinitionBuilder::new(CardId::new(), "Tenth")
                    .card_types(vec![CardType::Land])
                    .build();
                let x = g.create_object_from_definition(&land, A, Zone::Hand);
                g.move_object_by_effect(x, Zone::Battlefield).unwrap();
                bless(&mut g, true);
                assert_eq!(g.battlefield.len(), 10);
                assert!(g.stack.is_empty());
            } else {
                let x = creature(&mut g, "Fleeting", 0, 0);
                assert_eq!(g.battlefield.len(), 10);
                apply_state_based_actions(&mut g).unwrap();
                assert!(!g.battlefield.contains(&x));
                assert_eq!(g.battlefield.len(), 9);
                bless(&mut g, true);
            }
        }
        _ => unreachable!(),
    }
}
fn initiative(c: &Case) {
    for (before, after) in [(false, true), (true, false), (true, true)] {
        let mut g = game();
        g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        for _ in 0..4 {
            g.create_object_from_definition(&body(3), A, Zone::Library);
        }
        g.record_completed_dungeon(A, "Lost Mine of Phandelver");
        g.set_initiative(Some(if before { A } else { B }));
        let mut q = TriggerQueue::new();
        TurnRunner::from_state_for_sync(TurnRunnerState::EndStep)
            .advance(&mut g, &mut q)
            .unwrap();
        assert_eq!(q.entries.len(), usize::from(before));
        if before {
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            g.set_initiative(Some(if after { A } else { B }));
            resolve(&mut g);
        }
        let n = if before && after {
            if c.id == 32499 { 2 } else { 3 }
        } else {
            0
        };
        if c.id == 32499 {
            assert_eq!(g.players[0].hand.len(), n);
        } else {
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&id| g.current_has_subtype(id, ironsmith::Subtype::Treasure))
                    .count(),
                n
            );
        }
    }
}
fn frodo(c: &Case) {
    let mut g = game();
    let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    RingTemptsYouEffect::you()
        .execute(
            &mut g,
            &mut EffectContext::new_default(x, A).with_decision_maker(&mut First),
        )
        .unwrap();
    assert_eq!(g.current_ring_bearer(A), Some(x));
    let [y, z] = [0, 1].map(|_| {
        g.create_object_from_definition(
            &body(if c.scenario == "one" { 1 } else { 5 }),
            B,
            Zone::Battlefield,
        )
    });
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareBlockers);
    g.refresh_continuous_state().unwrap();
    let mut combat = CombatState::default();
    combat.attackers.push(AttackerInfo {
        creature: x,
        target: AttackTarget::Player(B),
    });
    let legal = |pairs| declare_blockers(&g, &mut combat.clone(), pairs).is_ok();
    assert_eq!(legal(vec![]), c.scenario == "power");
    for pairs in [vec![(y, x)], vec![(z, x)], vec![(y, x), (z, x)]] {
        assert_eq!(legal(pairs), c.scenario == "one");
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "initiative" => initiative(c),
        "power" | "one" => frodo(c),
        "world" => world(c),
        _ => ascend(c),
    }
}
