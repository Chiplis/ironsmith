//! Test historical battlefield state through actual zone changes. Snapshot
//! triggers are counted before target availability or optional effects matter.
use super::*;
use ironsmith::{
    ChooseSpec, DecisionMaker, Effect, EffectContext, EffectExecutor, ManaCost, ObjectFilter,
    ObjectKind, PlayerFilter, StackEntry, Step, Subtype, Target, TriggerQueue,
    costs::{Cost, CostContext},
    decision::SelectFirstDecisionMaker,
    decisions::context::{BooleanContext, SelectObjectsContext},
    effects::PayEnergyEffect,
    game_loop::{
        check_and_apply_sbas, generate_and_queue_step_triggers, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
};
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
}
fn gather(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    check_and_apply_sbas(g, &mut q).unwrap();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut SelectFirstDecisionMaker).unwrap();
}
fn count(q: &TriggerQueue, id: ObjectId) -> usize {
    q.entries
        .iter()
        .filter(|e| e.source == id && e.controller == A)
        .count()
}
fn body() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Ally")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 4))
        .build()
}
fn enter(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let spell = g.create_object_from_definition(d, A, Zone::Stack);
    let stable = g.object(spell).unwrap().stable_id;
    g.push_to_stack(StackEntry::new(spell, A));
    resolve(g);
    let id = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.battlefield.contains(&id));
    id
}
fn leave(g: &mut GameState, why: &str) {
    let mut v = body();
    match why {
        "energy" => {
            g.player_mut(A).unwrap().energy_counters = 1;
            let mut ctx = EffectContext::new_default(g.new_object_id(), A);
            PayEnergyEffect::new(1, ChooseSpec::Player(PlayerFilter::You))
                .execute(g, &mut ctx)
                .unwrap();
            assert_eq!(g.player(A).unwrap().energy_counters, 0);
        }
        "sacrifice" => {
            v.card.card_types = vec![CardType::Artifact];
            let id = g.create_object_from_definition(&v, A, Zone::Battlefield);
            Cost::sacrifice_self()
                .pay(
                    g,
                    &mut CostContext::new(id, A, &mut SelectFirstDecisionMaker),
                )
                .unwrap();
            assert!(!g.battlefield.contains(&id));
        }
        "destroy" => {
            let id = g.create_object_from_definition(&v, A, Zone::Battlefield);
            let src = g.new_object_id();
            g.push_to_stack(StackEntry::ability(
                src,
                B,
                vec![Effect::destroy(ChooseSpec::SpecificObject(id))],
            ));
            resolve(g);
            assert!(!g.battlefield.contains(&id));
        }
        "multiple" => {
            for _ in 0..3 {
                let id = g.create_object_from_definition(&v, A, Zone::Battlefield);
                let next = g.move_object_by_effect(id, Zone::Exile).unwrap();
                g.move_object_by_effect(next, Zone::Library).unwrap();
            }
        }
        "token" | "opponent" | "bounce" => {
            if why == "bounce" {
                v.card.card_types = vec![CardType::Enchantment];
            }
            v.card.is_token = why == "token";
            let id = g.create_object_from_definition(
                &v,
                if why == "opponent" { B } else { A },
                Zone::Battlefield,
            );
            g.move_object_by_effect(id, Zone::Hand).unwrap();
        }
        _ => panic!(),
    }
    let _ = gather(g);
}
fn spell(g: &mut GameState, d: &CardDefinition, own: bool, active: bool) {
    let push = d.card.name == "Fatal Push";
    let mut target = body();
    target.card.mana_cost = Some(ManaCost::new().add_generic(4));
    if !push {
        target.card.card_types = vec![CardType::Artifact];
    }
    let victim =
        g.create_object_from_definition(&target, if own { A } else { B }, Zone::Battlefield);
    let spell = g.create_object_from_definition(d, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(spell, A).with_targets(vec![Target::Object(victim)]));
    resolve(g);
    assert_eq!(g.battlefield.contains(&victim), push && !active);
    assert_eq!(
        g.player(A).unwrap().life,
        if !push && (own || active) { 23 } else { 20 }
    );
}
fn revolt(d: &CardDefinition, why: &str, mode: &str) {
    let samples: &[&str] = match why {
        "cause" => &["opponent", "destroy", "sacrifice", "bounce"],
        "energy" => &["energy", "destroy"],
        "early" => &["opponent", "destroy"],
        _ => &["opponent", why],
    };
    for &sample in samples {
        let mut g = game();
        let active = !matches!(sample, "opponent" | "energy");
        let source = if mode == "end" {
            Some(g.create_object_from_definition(d, A, Zone::Battlefield))
        } else {
            None
        };
        leave(&mut g, sample);
        match mode {
            "spell" => spell(&mut g, d, false, active),
            "one" | "two" => {
                let id = enter(&mut g, d);
                assert_eq!(
                    g.counter_count(id, CounterType::PlusOnePlusOne),
                    if !active {
                        0
                    } else if mode == "one" {
                        1
                    } else {
                        2
                    }
                );
            }
            "end" | "enters" => {
                let foe = g.create_object_from_definition(&body(), B, Zone::Battlefield);
                g.tap(foe);
                g.create_object_from_definition(&body(), A, Zone::Graveyard);
                let (id, q) = if let Some(id) = source {
                    g.turn.phase = Phase::Ending;
                    g.turn.step = Some(Step::End);
                    let mut q = TriggerQueue::new();
                    generate_and_queue_step_triggers(&mut g, &mut q);
                    (id, q)
                } else {
                    let id = enter(&mut g, d);
                    (id, gather(&mut g))
                };
                assert_eq!(count(&q, id), usize::from(active), "departure={sample}");
                if !active && why == "early" {
                    leave(&mut g, "bounce");
                    assert_eq!(count(&gather(&mut g), id), 0);
                    assert!(g.stack.is_empty());
                }
            }
            _ => panic!(),
        }
    }
}
struct Choose(Option<ObjectId>);
impl DecisionMaker for Choose {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        self.0.is_some()
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|x| x.legal && Some(x.id) == self.0)
            .map(|x| x.id)
            .collect()
    }
}
fn exploit(d: &CardDefinition, rule: &str) {
    for yes in [false, true] {
        let mut g = game();
        let id = enter(&mut g, d);
        let q = gather(&mut g);
        assert_eq!(count(&q, id), 1);
        stack(&mut g, q);
        assert!(g.stack.last().unwrap().targets.is_empty());
        // This creature did not exist when exploit went on the stack.
        let ally = creature(&mut g, "Late arrival", 3, 4);
        let backup = creature(&mut g, "Spare", 2, 2);
        if rule == "gone" {
            g.move_object_by_effect(id, Zone::Exile).unwrap();
        }
        let victim = if rule == "self" { id } else { ally };
        let small = g.create_object_from_definition(&body(), B, Zone::Battlefield);
        let big = g.create_object_from_definition(&body(), B, Zone::Battlefield);
        g.add_counters(small, CounterType::MinusOneMinusOne, 1);
        resolve_stack_entry_with(&mut g, &mut Choose(yes.then_some(victim)))
            .unwrap()
            .expect_complete();
        let q = gather(&mut g);
        assert_eq!(g.battlefield.contains(&victim), !yes);
        assert!(g.battlefield.contains(&backup));
        if victim == id {
            assert!(g.battlefield.contains(&ally));
        }
        if rule != "gone" && victim != id {
            assert!(g.battlefield.contains(&id));
        }
        let bonus = yes
            && rule != "gone"
            && !(rule == "self"
                && matches!(
                    d.card.name.as_str(),
                    "Henry Wu, InGen Geneticist" | "Silumgar Scavenger"
                ));
        assert_eq!(count(&q, id), usize::from(bonus));
        if rule == "profane" && yes {
            stack(&mut g, q);
            resolve(&mut g);
            assert!(!g.battlefield.contains(&small));
            assert!(g.battlefield.contains(&big));
            assert_eq!(g.player(B).unwrap().hand.len(), 1);
        }
    }
}
fn wipe(c: &Case, all: usize, alone: usize) {
    use Subtype::*;
    for many in [false, true] {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let mut victims = vec![id];
        if many {
            for (p, token) in [(A, false), (A, true), (B, false)] {
                let mut v = CardDefinitionBuilder::new(CardId::new(), "Bystander")
                    .card_types(vec![CardType::Creature])
                    .power_toughness(PowerToughness::fixed(3, 5))
                    .subtypes(vec![Saproling, Faerie, Mutant, Cleric, Rogue, Elemental])
                    .flying()
                    .build();
                v.card.is_token = token;
                let who = g.create_object_from_definition(&v, p, Zone::Battlefield);
                if c.id == 59815 {
                    g.add_counters(who, CounterType::PlusOnePlusOne, 1);
                }
                victims.push(who);
            }
        }
        if c.id == 57594 {
            for &x in &victims {
                g.mark_damage(x, 100);
            }
        } else {
            let src = g.new_object_id();
            g.push_to_stack(StackEntry::ability(
                src,
                B,
                vec![Effect::destroy_all(ObjectFilter::permanent())],
            ));
            resolve(&mut g);
        }
        let q = gather(&mut g);
        assert!(victims.iter().all(|x| !g.battlefield.contains(x)));
        let expected = if many { all } else { alone };
        assert_eq!(count(&q, id), expected);
        if matches!(c.id, 49501 | 47544 | 57594) && many {
            stack(&mut g, q);
            for _ in 0..expected {
                resolve(&mut g);
            }
            assert!(!g.battlefield.contains(&id));
            if c.id == 49501 {
                assert_eq!(g.player(B).unwrap().life, 17);
            }
            if c.id == 47544 {
                assert_eq!(g.player(A).unwrap().life, 22);
            }
        }
    }
}
fn token_death(c: &Case, rule: &str) {
    for token in [true, false] {
        let mut g = game();
        let mut v = body();
        v.card.is_token = token;
        let (watch, victim) = match rule {
            "self" | "anax" => {
                let mut d = c.def.clone();
                d.card.is_token = token;
                let id = g.create_object_from_definition(&d, A, Zone::Battlefield);
                (id, id)
            }
            "moth" | "artifact" => {
                let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                if rule == "artifact" {
                    v.card.card_types.push(CardType::Artifact);
                }
                (
                    id,
                    g.create_object_from_definition(&v, A, Zone::Battlefield),
                )
            }
            _ => {
                if rule == "will" {
                    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
                    g.push_to_stack(StackEntry::new(id, A));
                    resolve(&mut g);
                } else {
                    g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                }
                let witness = super::subject(
                    &serde_json::json!({"route":"blood-artist","faces":["Blood Artist"]}),
                )
                .remove(0);
                let id = g.create_object_from_definition(&witness, A, Zone::Battlefield);
                (
                    id,
                    g.create_object_from_definition(
                        &v,
                        if rule == "opponent" { B } else { A },
                        Zone::Battlefield,
                    ),
                )
            }
        };
        assert_eq!(g.object(victim).unwrap().kind == ObjectKind::Token, token);
        g.mark_damage(victim, 100);
        let q = gather(&mut g);
        assert!(!g.battlefield.contains(&victim));
        let expected = match rule {
            "self" => !token,
            "opponent" | "will" => token,
            "all" => false,
            _ => true,
        };
        assert_eq!(count(&q, watch), usize::from(expected));
        if rule == "moth" || rule == "artifact" {
            stack(&mut g, q);
            resolve(&mut g);
            if rule == "moth" {
                assert_eq!(g.battlefield.len(), if token { 1 } else { 2 });
            } else {
                assert_eq!(g.counter_count(watch, CounterType::PlusOnePlusOne), 1);
            }
        }
    }
}
fn specials(c: &Case, key: &str) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let plus = CounterType::PlusOnePlusOne;
    match key {
        "counters" => {
            for x in [id, creature(&mut g, "Other", 2, 3)] {
                g.add_counters(x, plus, 1);
                g.mark_damage(x, 100);
            }
            let plain = creature(&mut g, "Plain", 1, 1);
            g.mark_damage(plain, 1);
            assert_eq!(count(&gather(&mut g), id), 2);
        }
        "negative" => {
            let x = creature(&mut g, "Debuffed", 1, 1);
            g.add_counters(x, plus, 1);
            g.add_counters(x, CounterType::MinusOneMinusOne, 2);
            assert_eq!(count(&gather(&mut g), id), 1);
            assert!(!g.battlefield.contains(&x));
        }
        "wizard" => {
            let other = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            g.mark_damage(other, 100);
            g.mark_damage(id, 100);
            let q = gather(&mut g);
            assert_eq!((count(&q, id), count(&q, other)), (1, 1));
        }
        "elenda" => {
            let other = creature(&mut g, "Friend", 2, 2);
            g.mark_damage(other, 100);
            g.mark_damage(id, 100);
            let q = gather(&mut g);
            assert_eq!(count(&q, id), 2);
            stack(&mut g, q);
            resolve(&mut g);
            resolve(&mut g);
            assert_eq!(g.battlefield.len(), 1);
            assert_eq!(
                g.object(*g.battlefield.iter().next().unwrap())
                    .unwrap()
                    .kind,
                ObjectKind::Token
            );
        }
        "drizzt" => {
            assert_eq!(g.current_power(id), Some(3));
            for _ in 0..2 {
                let x = creature(&mut g, "Giant", 6, 6);
                g.mark_damage(x, 6);
            }
            let q = gather(&mut g);
            assert_eq!(count(&q, id), 2);
            stack(&mut g, q);
            resolve(&mut g);
            assert_eq!(g.current_power(id), Some(6));
            resolve(&mut g);
            assert_eq!(g.current_power(id), Some(6));
        }
        "seven" => {
            for _ in 0..7 {
                g.create_object_from_definition(&body(), A, Zone::Library);
                let x = creature(&mut g, "Crew", 1, 1);
                g.mark_damage(x, 1);
            }
            let q = gather(&mut g);
            assert_eq!(count(&q, id), 7);
            stack(&mut g, q);
            for i in 1..=7 {
                resolve(&mut g);
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(i == 7));
                assert_eq!(g.current_is_creature(id), i >= 4);
            }
        }
        _ => panic!(),
    }
}
pub(super) fn run(c: &Case) {
    let parts: Vec<_> = c.scenario.split(':').collect();
    match parts.as_slice() {
        ["left", why, mode] => revolt(&c.def, why, mode),
        ["own-artifact"] => spell(&mut game(), &c.def, true, false),
        ["exploit", rule] => exploit(&c.def, rule),
        ["wipe", all, alone] => wipe(c, all.parse().unwrap(), alone.parse().unwrap()),
        [key @ ("opponent" | "all" | "will" | "artifact" | "anax" | "moth" | "self")] => {
            token_death(c, key)
        }
        [key] => specials(c, key),
        _ => panic!(),
    }
}
