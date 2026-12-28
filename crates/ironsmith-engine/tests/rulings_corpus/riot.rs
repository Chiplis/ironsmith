//! Entry replacements, sacrifice choices, trigger multiplicity and linked cards.
use super::*;
use ironsmith::{
    Ability, AbilityKind,
    CardType::*,
    ChooseSpec, DecisionMaker, Effect, EffectContext, ObjectFilter, SelectObjectsContext,
    StackEntry, StaticAbility, Subtype, Supertype, Target, TriggerQueue,
    decisions::context::{BooleanContext, SelectOptionsContext, TargetsContext},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
};
const P: CounterType = CounterType::PlusOnePlusOne;

#[derive(Default)]
struct Pick {
    yes: bool,
    victim: Option<ObjectId>,
    target: Vec<ObjectId>,
    choices: Vec<usize>,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.yes && c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if let Some(x) = self.victim {
            assert!(c.candidates.iter().any(|a| a.id == x && a.legal));
            assert_eq!(c.max, Some(1));
            vec![x]
        } else {
            c.candidates
                .iter()
                .filter(|a| a.legal)
                .map(|a| a.id)
                .take(c.min)
                .collect()
        }
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        c.requirements
            .iter()
            .flat_map(|r| {
                if let Some(&id) = self.target.first() {
                    assert!(r.legal_targets.contains(&Target::Object(id)));
                    self.target.remove(0);
                    vec![Target::Object(id)]
                } else {
                    r.legal_targets
                        .iter()
                        .copied()
                        .take(r.min_targets)
                        .collect()
                }
            })
            .collect()
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if c.options
            .iter()
            .any(|o| o.description.to_lowercase().contains("haste"))
            && !self.choices.is_empty()
        {
            let index = self.choices.remove(0);
            if let Some(o) = c.options.iter().find(|o| o.legal && o.index == index) {
                return vec![o.index];
            }
        }
        c.options
            .iter()
            .filter(|o| o.legal)
            .take(c.min)
            .map(|o| o.index)
            .collect()
    }
}
fn resolve(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn pop(g: &mut GameState) {
    resolve(g, &mut Pick::default())
}
fn events(g: &mut GameState, src: ObjectId) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|a| a.source == src);
    q
}
fn queue(g: &mut GameState, src: ObjectId, n: usize, dm: &mut Pick) {
    let mut q = events(g, src);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
}
fn enter(g: &mut GameState, d: &CardDefinition, dm: &mut Pick) -> ObjectId {
    let x = g.create_object_from_definition(d, A, Zone::Stack);
    let stable = g.object(x).unwrap().stable_id;
    g.push_to_stack(StackEntry::new(x, A));
    resolve(g, dm);
    let id = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.battlefield.contains(&id));
    id
}
fn body(name: &str, p: i32, t: i32) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(p, t))
}
fn riot(c: &Case, k: &str) {
    let twice = k == "twice";
    for choice in 0..=if twice {
        2
    } else if k == "blocked" {
        0
    } else {
        1
    } {
        let mut g = game();
        let lord = matches!(c.name.as_str(), "Rhythm of the Wild" | "Uncivil Unrest");
        let mut source = None;
        let mut d = if lord {
            source = Some(g.create_object_from_definition(&c.def, A, Zone::Battlefield));
            let b = body("Guest", 2, 2);
            if twice { b.riot().build() } else { b.build() }
        } else {
            c.def.clone()
        };
        if k == "blocked" {
            d.abilities.push(Ability::static_ability(
                StaticAbility::cant_have_counters_placed(),
            ));
        }
        let mut dm = Pick {
            choices: if twice {
                vec![usize::from(choice > 0), usize::from(choice == 2)]
            } else {
                vec![choice]
            },
            ..Default::default()
        };
        let id = enter(&mut g, &d, &mut dm);
        assert!(g.stack.is_empty());
        let expected = if k == "blocked" {
            0
        } else {
            (if twice { 2 } else { 1 }) - choice as u32
                + if c.name == "Arcbound Slasher" { 4 } else { 0 }
        };
        let haste = k == "blocked" || choice > 0;
        let check = |g: &GameState| {
            assert_eq!(g.counter_count(id, P), expected, "riot choice {choice}");
            assert_eq!(g.object_has_ability(id, &StaticAbility::haste()), haste);
        };
        check(&g);
        if k == "lasting" {
            if let Some(a) = source {
                g.move_object_by_effect(a, Zone::Graveyard).unwrap();
            }
            g.next_turn();
            g.set_current_controller(id, B).unwrap();
            g.refresh_continuous_state().unwrap();
            check(&g);
        }
    }
}
fn exploit(c: &Case, k: &str) {
    for sacrifice in [false, true] {
        let mut g = game();
        let extra = creature(&mut g, "Remaining", 2, 3);
        let foe = body("Opponent", 1, 2).build();
        g.create_object_from_definition(&foe, B, Zone::Battlefield);
        if c.name == "Silumgar Sorcerer" {
            let s = g.create_object_from_definition(&foe, B, Zone::Stack);
            g.push_to_stack(StackEntry::new(s, B));
        }
        let mut dm = Pick::default();
        let src = enter(&mut g, &c.def, &mut dm);
        let before = g.stack.len();
        queue(&mut g, src, 1, &mut dm);
        assert_eq!(g.stack.len(), before + 1);
        assert!(g.stack.last().unwrap().targets.is_empty());
        let id = if k == "self" {
            src
        } else {
            creature(&mut g, "Newcomer", 3, 3)
        };
        if k == "left" {
            g.move_object_by_effect(src, Zone::Exile).unwrap();
        }
        let stable = g.object(id).unwrap().stable_id;
        assert!(g.battlefield.contains(&id));
        dm.yes = sacrifice;
        if sacrifice {
            dm.victim = Some(id);
        }
        resolve(&mut g, &mut dm);
        assert_eq!(g.stack.len(), before);
        assert!(g.battlefield.contains(&extra));
        assert_eq!(g.player(A).unwrap().graveyard.len(), usize::from(sacrifice));
        assert_eq!(
            g.object(g.find_object_by_stable_id(stable).unwrap())
                .unwrap()
                .zone,
            if sacrifice {
                Zone::Graveyard
            } else {
                Zone::Battlefield
            }
        );
        let expected = sacrifice && k != "left" && !(k == "self" && c.name.starts_with("Henry Wu"));
        let mut q = events(&mut g, src);
        assert_eq!(
            q.entries.len(),
            usize::from(expected),
            "exploit bonus, sacrifice={sacrifice}"
        );
        if expected && c.name == "Silumgar Scavenger" {
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Pick::default()).unwrap();
            pop(&mut g);
            assert_eq!(g.counter_count(src, P), 1);
            assert!(g.object_has_ability(src, &StaticAbility::haste()));
        }
    }
}

fn batch(c: &Case) {
    for count in [1, 3] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        for p in [B, A] {
            let d = body("Recalled", 3, 3).build();
            for _ in 0..count {
                g.create_object_from_definition(&d, p, Zone::Graveyard);
            }
            // Effect::exile wraps its argument in Target, which needs an
            // announced target. This ruling is a simultaneous, untargeted move.
            let movement = ironsmith::effects::MoveToZoneEffect::new(
                ChooseSpec::All(ObjectFilter::default().in_zone(Zone::Graveyard)),
                Zone::Exile,
                false,
            );
            g.push_to_stack(StackEntry::ability(src, A, vec![Effect::new(movement)]));
            pop(&mut g);
            assert!(g.player(p).unwrap().graveyard.is_empty());
            assert_eq!(
                events(&mut g, src).entries.len(),
                usize::from(p == A),
                "{count} cards belonging to {p:?}"
            );
        }
    }
}

fn linked(c: &Case) {
    thread_local! {static HUNTER:CardDefinition=super::subject(&serde_json::json!({"route":"fiend-hunter","faces":["Fiend Hunter"]})).remove(0);}
    for paired in [false, true] {
        let mut g = game();
        let mut hunter = HUNTER.with(|d| d.clone());
        // The linked effects are unchanged. Give the entering creature the
        // characteristics required by each printed trigger multiplier.
        hunter.card.subtypes.extend([
            Subtype::Wizard,
            Subtype::Wolf,
            Subtype::Ally,
            Subtype::Ninja,
            Subtype::Bird,
            Subtype::Elemental,
        ]);
        hunter.card.supertypes.push(Supertype::Legendary);
        if c.name == "Echoes of Eternity" {
            hunter.card.mana_cost = None;
            hunter.card.color_indicator = None;
        }
        let a = creature(&mut g, "First", 2, 2);
        let b = creature(&mut g, "Second", 3, 3);
        let cards = [a, b].map(|id| g.object(id).unwrap().stable_id);
        let untouched =
            g.create_object_from_definition(&body("Unrelated", 2, 2).build(), A, Zone::Exile);
        if paired {
            g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        }
        let mut dm = Pick {
            yes: true,
            target: if paired { vec![a, b] } else { vec![a] },
            ..Default::default()
        };
        let source = enter(&mut g, &hunter, &mut dm);
        let n = if paired { 2 } else { 1 };
        queue(&mut g, source, n, &mut dm);
        assert_eq!(g.stack.len(), n);
        for _ in 0..n {
            resolve(&mut g, &mut dm);
        }
        let zones = |g: &GameState| {
            cards.map(|s| {
                g.object(g.find_object_by_stable_id(s).unwrap())
                    .unwrap()
                    .zone
            })
        };
        assert_eq!(
            zones(&g),
            [
                Zone::Exile,
                if paired {
                    Zone::Exile
                } else {
                    Zone::Battlefield
                }
            ]
        );
        g.move_object_by_effect(source, Zone::Graveyard).unwrap();
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
        assert!(!g.stack.is_empty());
        resolve(&mut g, &mut dm);
        assert_eq!(zones(&g), [Zone::Battlefield; 2]);
        assert_eq!(g.object(untouched).unwrap().zone, Zone::Exile);
    }
}

fn place(g: &mut GameState, id: ObjectId) {
    // Stack resolution publishes the counter event to the trigger queue.
    g.push_to_stack(StackEntry::ability(
        id,
        A,
        vec![Effect::plus_one_counters(1, ChooseSpec::SpecificObject(id))],
    ));
    pop(g);
}
fn evolve(c: &Case, k: &str) {
    let mut base = game();
    let granted = c.name == "Propagator Drone";
    let mut d = c.def.clone();
    if !granted && k == "twice" {
        d.abilities
            .extend(body("Extra", 2, 2).evolve().build().abilities);
    }
    let source = base.create_object_from_definition(&d, A, Zone::Battlefield);
    let x = if granted {
        base.create_token_object_from_definition(
            &body("Student", 1, 2).evolve().build(),
            A,
            Zone::Battlefield,
        )
    } else {
        source
    };
    let p = base.calculated_power(x).unwrap();
    let t = base.calculated_toughness(x).unwrap();
    let mut dm = Pick::default();
    if matches!(c.id, 22996 | 22999) {
        // Reproduce the two explicit Fathom Mage examples with a 2/2 Mage.
        let mut g = base.clone();
        g.add_counters(x, P, 1).unwrap();
        events(&mut g, x);
        assert_eq!(
            (g.calculated_power(x), g.calculated_toughness(x)),
            (Some(2), Some(2))
        );
        let newcomer = if c.id == 22996 {
            body("Arriving", 1, 1)
                .with_ability(Ability::static_ability(
                    StaticAbility::enters_with_counters(P, 2),
                ))
                .build()
        } else {
            body("Arriving", 1, 3).build()
        };
        let id = enter(&mut g, &newcomer, &mut dm);
        queue(&mut g, x, 1, &mut dm);
        if c.id == 22999 {
            use ironsmith::continuous::{ContinuousEffect, EffectTarget, Modification};
            g.effect_store.continuous_effects.add_effect(
                ContinuousEffect::new(
                    id,
                    A,
                    EffectTarget::Specific(id),
                    Modification::ModifyPowerToughness {
                        power: 2,
                        toughness: -2,
                    },
                )
                .until(ironsmith::Until::EndOfTurn),
            );
            g.refresh_continuous_state().unwrap();
            assert_eq!(
                (g.calculated_power(id), g.calculated_toughness(id)),
                (Some(3), Some(1))
            );
        } else {
            assert_eq!(g.counter_count(id, P), 2);
        }
        pop(&mut g);
        assert_eq!(g.counter_count(x, P), 2);
        return;
    }
    if k == "placed" {
        let mut g = base.clone();
        place(&mut g, x);
        assert_eq!(g.counter_count(x, P), 1);
        assert_eq!(
            events(&mut g, x).entries.len(),
            usize::from(c.name == "Fathom Mage")
        );
    }
    for delta in [0, 1, 2] {
        let mut g = base.clone();
        if k == "count" && delta == 2 {
            let doubler = CardDefinitionBuilder::new(CardId::new(), "Counter doubler")
                .card_types(vec![Enchantment])
                .with_ability(Ability::static_ability(
                    StaticAbility::double_counters_replacement(
                        ObjectFilter::creature(),
                        Some(P),
                        "Double +1/+1 counters".into(),
                    ),
                ))
                .build();
            g.create_object_from_definition(&doubler, A, Zone::Battlefield);
        }
        let stats = if k == "compare" && delta == 2 {
            (p, t + 1)
        } else {
            (p + delta, t)
        };
        enter(&mut g, &body("Arriving", stats.0, stats.1).build(), &mut dm);
        let n = if delta == 0 {
            0
        } else if k == "twice" {
            2
        } else {
            1
        };
        queue(&mut g, x, n, &mut dm);
        assert_eq!(g.stack.len(), n);
        for _ in 0..n {
            pop(&mut g);
        }
        let expected = if delta == 2 && matches!(k, "twice" | "count") {
            2
        } else {
            u32::from(delta > 0)
        };
        assert_eq!(g.counter_count(x, P), expected);
        if matches!(k, "placed" | "count") {
            assert_eq!(events(&mut g, x).entries.len(), usize::from(delta != 0));
        }
    }
}
fn activate(g: &mut GameState, id: ObjectId, targets: Vec<Target>) {
    let o = g.object(id).unwrap();
    let (i, e) = o
        .abilities
        .iter()
        .enumerate()
        .find_map(|(i, a)| {
            if let AbilityKind::Activated(a) = &a.kind {
                Some((i, a.effects.clone()))
            } else {
                None
            }
        })
        .unwrap();
    let entry = StackEntry::ability(id, A, e)
        .with_ability_index(i)
        .with_source_info(o.stable_id, o.name.to_string())
        .with_targets(targets);
    g.push_to_stack(entry);
    pop(g);
}
fn card_case(c: &Case, k: &str) {
    let mut g = game();
    let mut dm = Pick::default();
    if k == "fury" {
        for p in [-3, 0, 4] {
            let id = creature(&mut g, "Recipient", p, 3);
            let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(src, A).with_targets(vec![Target::Object(id)]));
            pop(&mut g);
            assert_eq!(g.calculated_power(id), Some(2 * p));
            place(&mut g, id);
            assert_eq!(g.calculated_power(id), Some(2 * p + 1));
        }
    } else if k == "cleaver" || k == "count" {
        let id = creature(&mut g, "Earlier", 2, 3);
        let foe = body("Opponent", 2, 2).build();
        let first = g.create_object_from_definition(&foe, B, Zone::Battlefield);
        let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(src, A));
        g.create_object_from_definition(&foe, B, Zone::Battlefield);
        pop(&mut g);
        let late = creature(&mut g, "Later", 2, 3);
        if k == "count" {
            assert_eq!(g.player(A).unwrap().life, 22);
        } else {
            assert!(g.object_has_ability(id, &StaticAbility::double_strike()));
            for other in [first, late] {
                assert!(!g.object_has_ability(other, &StaticAbility::double_strike()));
            }
        }
    } else {
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        match k {
            "familiar" => {
                let id = creature(&mut g, "Adapt", 3, 3);
                place(&mut g, id);
                let adapt = |g: &mut GameState| {
                    ironsmith::execute_effect(
                        g,
                        &Effect::adapt(2),
                        &mut EffectContext::new_default(id, A),
                    )
                    .unwrap();
                };
                adapt(&mut g);
                assert_eq!(g.counter_count(id, P), 1);
                activate(&mut g, src, vec![Target::Object(id)]);
                assert_eq!(g.counter_count(id, P), 1);
                adapt(&mut g);
                assert_eq!(g.counter_count(id, P), 3);
                adapt(&mut g);
                assert_eq!(g.counter_count(id, P), 3);
            }
            "wombat" => {
                g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                activate(&mut g, src, vec![]);
                assert_eq!(g.counter_count(src, P), 2);
                queue(&mut g, src, 2, &mut dm);
                assert_eq!(g.stack.len(), 2, "each granted instance goes on the stack");
                for n in [3, 4] {
                    pop(&mut g);
                    assert_eq!(g.counter_count(src, P), n);
                    assert!(events(&mut g, src).entries.is_empty());
                }
            }
            "imps" => {
                assert!(!g.object_has_ability(src, &StaticAbility::trample()));
                place(&mut g, src);
                assert!(g.object_has_ability(src, &StaticAbility::trample()));
                g.remove_counters(src, P, 1, Some(src), Some(A)).unwrap();
                assert!(!g.object_has_ability(src, &StaticAbility::trample()));
            }
            _ => unreachable!(),
        }
    }
}

pub(super) fn run(c: &Case) {
    match c.scenario.split_once(':') {
        Some(("riot", k)) => riot(c, k),
        Some(("sac", k)) => exploit(c, k),
        Some(("evolve", k)) => evolve(c, k),
        None if c.scenario == "linked" => linked(c),
        None if c.scenario == "batch" => batch(c),
        None => card_case(c, &c.scenario),
        _ => unreachable!(),
    }
}
