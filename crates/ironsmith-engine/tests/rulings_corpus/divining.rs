//! Observe individual library decisions during resolution, before priority
//! or state-based actions, with independent controls for skipped instructions.
use super::*;
use ironsmith::{
    Ability, AbilityKind, ChooseSpec, DecisionMaker, Effect, EffectContext, EffectExecutor,
    LegalAction, ManaCost, StackEntry, StaticAbility, Subtype, Target, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, PartitionContext, SelectObjectsContext, TargetsContext},
    effects::ExploreEffect,
    events::SpellCastEvent,
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    snapshot::ObjectSnapshot,
    triggers::TriggerEvent,
};
const P: CounterType = CounterType::PlusOnePlusOne;
const C: PlayerId = PlayerId(2);
#[derive(Default)]
struct Look {
    sizes: Vec<usize>,
    move_n: usize,
    yes: bool,
    who: Option<Target>,
    sac: Option<ObjectId>,
    alive: Option<ObjectId>,
    dead: Option<ObjectId>,
    damage: Option<ObjectId>,
    milled: bool,
}
impl DecisionMaker for Look {
    fn decide_options(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectOptionsContext,
    ) -> Vec<usize> {
        if !self.yes
            && let Some(o) = c.options.iter().find(|o| {
                o.legal
                    && o.description
                        .starts_with("Do not apply Enhanced Surveillance")
            })
        {
            return vec![o.index];
        }
        First.decide_options(g, c)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.yes && c.can_accept
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(t) = self.who {
            assert!(c.requirements[0].legal_targets.contains(&t));
            vec![t]
        } else {
            First.decide_targets(g, c)
        }
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if let Some(id) = self.sac {
            assert!(c.candidates.iter().any(|o| o.legal && o.id == id));
            vec![id]
        } else {
            First.decide_objects(g, c)
        }
    }
    fn decide_partition(&mut self, g: &GameState, c: &PartitionContext) -> Vec<ObjectId> {
        self.sizes.push(c.cards.len());
        if let Some(id) = self.alive {
            assert!(g.battlefield.contains(&id));
            assert_eq!(g.current_toughness(id), Some(0));
        }
        if let Some(id) = self.dead {
            assert!(!g.battlefield.contains(&id));
            assert_eq!(g.player(A).unwrap().life, 20);
        }
        if let Some(id) = self.damage {
            assert_eq!(g.damage_on(id), 2);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 2);
        }
        if self.milled {
            for p in [B, C] {
                assert_eq!(g.player(p).unwrap().graveyard.len(), 2);
            }
        }
        c.cards.iter().take(self.move_n).map(|v| v.0).collect()
    }
}
fn new() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.priority_player = Some(A);
    g.turn.step = None;
    for p in [A, B, C] {
        for i in 1..=10 {
            let d = card(CardType::Sorcery, i);
            g.create_object_from_definition(&d, p, Zone::Library);
        }
    }
    g
}
fn card(t: CardType, cost: u32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![t])
        .mana_cost(ManaCost::from_generic(cost))
        .build()
}
fn unit() -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Test wizard")
        .card_types(vec![CardType::Creature])
        .subtypes(vec![Subtype::Wizard])
        .power_toughness(PowerToughness::fixed(2, 7))
}
fn permanent(g: &mut GameState, c: &Case) -> ObjectId {
    g.create_object_from_definition(&c.def, A, Zone::Battlefield)
}
fn enter(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let id = g.create_object_from_definition(d, A, Zone::Hand);
    g.move_object_by_effect(id, Zone::Battlefield).unwrap()
}
fn resolve(g: &mut GameState, dm: &mut Look) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn drain(g: &mut GameState, src: ObjectId, dm: &mut Look) -> usize {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == src);
    let count = q.entries.len();
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
    count
}
fn push(g: &mut GameState, c: &Case, ability: Option<ObjectId>, targets: Vec<Target>) -> ObjectId {
    let (id, mut entry) = if let Some(id) = ability {
        let (i, e) = c
            .def
            .abilities
            .iter()
            .enumerate()
            .find_map(|(i, a)| match &a.kind {
                AbilityKind::Activated(act) => Some((i, act.effects.clone())),
                _ => None,
            })
            .unwrap();
        (id, StackEntry::ability(id, A, e).with_ability_index(i))
    } else {
        let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
        (id, StackEntry::new(id, A))
    };
    let program = entry
        .ability_effects
        .as_ref()
        .or(c.def.spell_effect.as_ref())
        .unwrap();
    let req = extract_target_requirements_from_program_with_modes(g, program, A, Some(id), None);
    entry.target_assignments = build_target_assignments(&req, &targets, 0).unwrap();
    entry.targets = targets;
    if c.id == 12709 {
        g.object_mut(id).unwrap().x_value = Some(2);
        entry.x_value = Some(2);
    }
    g.push_to_stack(entry);
    id
}
fn act(g: &mut GameState, src: ObjectId) {
    g.turn.priority_player = Some(A);
    let action = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==src))
        .expect("printed activation");
    super::myriad::act(g, A, action, &mut First).unwrap();
}
fn ice(c: &Case) {
    for mode in 0..3 {
        let mut g = new();
        let x = permanent(&mut g, c);
        super::myriad::fund(&mut g, "3");
        act(&mut g, x);
        assert!(
            g.battlefield.contains(&x),
            "sacrifice isn't an activation cost"
        );
        assert_eq!(g.stack.len(), 1);
        let mut dm = Look::default();
        if mode == 1 {
            g.move_object_by_effect(x, Zone::Exile).unwrap();
        }
        if mode == 2 {
            g.push_to_stack(StackEntry::ability(x, A, vec![Effect::sacrifice_source()]));
            resolve(&mut g, &mut dm);
        }
        resolve(&mut g, &mut dm);
        assert!(!g.battlefield.contains(&x));
        assert_eq!(g.player(A).unwrap().graveyard.len(), usize::from(mode != 1));
        assert_eq!(dm.sizes, if mode == 0 { vec![2] } else { vec![] });
    }
}
fn counter(c: &Case) {
    for variant in [false, true] {
        let mut g = new();
        let own = c.id == 9310;
        let p = if own { A } else { B };
        let protected = variant && matches!(c.id, 2603 | 45625 | 59392);
        let mut builder = if own {
            CardDefinitionBuilder::new(CardId::new(), "My instant")
                .card_types(vec![CardType::Instant])
        } else {
            unit()
        };
        if protected {
            builder = builder.with_ability(Ability::static_ability(StaticAbility::uncounterable()));
        }
        let x = g.create_object_from_definition(&builder.build(), p, Zone::Stack);
        g.push_to_stack(StackEntry::new(x, p));
        if matches!(c.id, 9309 | 9310) {
            for _ in 0..if own { 1 } else { 2 } {
                g.create_object_from_definition(&card(CardType::Instant, 1), A, Zone::Graveyard);
            }
        }
        let mut pay = variant && matches!(c.id, 9309 | 12709 | 63539);
        if matches!(c.id, 2603 | 2604) {
            let player = if c.id == 2604 { C } else { B };
            for _ in 0..if c.id == 2604 && !variant { 7 } else { 8 } {
                g.create_object_from_definition(
                    &card(CardType::Sorcery, 1),
                    player,
                    Zone::Graveyard,
                );
            }
            pay = c.id == 2604;
        }
        let cost = match c.id {
            9309 | 9310 => 3,
            63539 => 1,
            _ => 2,
        };
        if pay {
            g.player_mut(p).unwrap().mana_pool.colorless = cost;
        }
        push(&mut g, c, None, vec![Target::Object(x)]);
        let mut dm = Look {
            yes: pay,
            move_n: 1,
            ..Default::default()
        };
        resolve(&mut g, &mut dm);
        let weak = c.id == 2604 && !variant;
        assert_eq!(
            g.stack.iter().any(|e| e.object_id == x),
            protected || weak || (pay && c.id != 2604)
        );
        assert_eq!(
            dm.sizes,
            if weak {
                vec![]
            } else if matches!(c.id, 45625 | 59392 | 63539) {
                vec![1]
            } else {
                vec![2]
            }
        );
        if pay {
            assert_eq!(
                g.player(p).unwrap().mana_pool.total(),
                if c.id == 2604 && variant {
                    cost as u32
                } else {
                    0
                }
            );
        }
        if c.id == 59392 {
            assert_eq!(g.player(A).unwrap().graveyard.len(), 2);
        }
    }
}
fn targeted(c: &Case) {
    for mode in 0..=if matches!(c.id, 49481 | 57038) {
        2
    } else if c.id == 29981 {
        0
    } else {
        1
    } {
        let mut g = new();
        let x = g.create_object_from_definition(
            &unit().color_indicator(ironsmith::ColorSet::RED).build(),
            B,
            Zone::Battlefield,
        );
        if c.id == 22469 {
            let land = CardDefinitionBuilder::new(CardId::new(), "Desert")
                .card_types(vec![CardType::Land])
                .subtypes(vec![Subtype::Desert])
                .build();
            g.create_object_from_definition(&land, A, Zone::Battlefield);
        }
        if c.id == 49480 {
            g.tap(x);
        }
        let src = (c.id == 55851).then(|| permanent(&mut g, c));
        let t = if mode == 2 {
            vec![]
        } else if c.id == 29981 {
            vec![Target::Player(B)]
        } else {
            vec![Target::Object(x)]
        };
        push(&mut g, c, src, t);
        if mode == 1 {
            g.move_object_by_effect(x, Zone::Exile).unwrap();
        }
        let mut dm = Look {
            move_n: 1,
            ..Default::default()
        };
        resolve(&mut g, &mut dm);
        let qty = match c.id {
            25087 => 2,
            53893 => 3,
            _ => 1,
        };
        assert_eq!(dm.sizes, if mode == 1 { vec![] } else { vec![qty] });
        assert_eq!(
            g.player(A).unwrap().hand.len(),
            usize::from(matches!(c.id, 49480 | 49481) && mode != 1)
        );
        if matches!(c.id, 22469 | 71017 | 72155) {
            assert_eq!(
                g.player(A).unwrap().graveyard.len(),
                if mode == 1 { 1 } else { 2 }
            );
        }
    }
}
fn scry_observer(g: &mut GameState) -> ObjectId {
    // The watcher cannot itself increase X on Ugin's Insight. Its Shaman
    // subtype also leaves Cascade Seer's party size unchanged.
    let mut d =
        subject(&json!({"route":"flamespeaker-adept","faces":["Flamespeaker Adept"]})).remove(0);
    d.card.mana_cost = None;
    g.create_object_from_definition(&d, A, Zone::Battlefield)
}
fn ordered(c: &Case) {
    for variant in [false, true] {
        let mut g = new();
        let mut dm = Look {
            move_n: 1,
            ..Default::default()
        };
        let mut targets = vec![];
        let mut n = 2;
        let mut draws = 0;
        match c.id {
            33296 => {}
            41669 => {
                let x = creature(&mut g, "Small", 1, 1);
                dm.alive = Some(x);
            }
            49324 => {
                if variant {
                    g.create_object_from_definition(&card(CardType::Sorcery, 1), A, Zone::Hand);
                }
                n = if variant { 0 } else { 3 };
                draws = 3;
            }
            49999 => {
                let x = g.create_object_from_definition(
                    &unit().with_dies_trigger(vec![Effect::gain_life(2)]).build(),
                    A,
                    Zone::Battlefield,
                );
                dm.dead = Some(x);
                targets.push(Target::Object(x));
            }
            61819 => {
                for _ in 0..2 {
                    g.create_object_from_definition(
                        &card(CardType::Instant, 2),
                        A,
                        Zone::Graveyard,
                    );
                }
                let x = creature(&mut g, "Large", 2, 5);
                dm.damage = Some(x);
                targets.push(Target::Object(x));
                n = 1;
            }
            70799 | 70800 => {
                n = if c.id == 70799 {
                    0
                } else if variant {
                    4
                } else {
                    2
                };
                draws = 3;
            }
            _ => unreachable!(),
        }
        let old = g.player(A).unwrap().hand.len();
        let top = g
            .object(*g.player(A).unwrap().library.last().unwrap())
            .unwrap()
            .stable_id;
        let observer = matches!(c.id, 70799 | 70800).then(|| scry_observer(&mut g));
        push(&mut g, c, None, targets);
        if c.id == 70800 {
            g.create_object_from_definition(&card(CardType::Artifact, 2), A, Zone::Battlefield);
            let big =
                g.create_object_from_definition(&card(CardType::Artifact, 4), A, Zone::Battlefield);
            if !variant {
                g.move_object_by_effect(big, Zone::Exile).unwrap();
            }
        }
        resolve(&mut g, &mut dm);
        assert_eq!(dm.sizes, if n == 0 { vec![] } else { vec![n] });
        if let Some(id) = observer {
            assert_eq!(drain(&mut g, id, &mut dm), usize::from(n > 0));
        }
        assert_eq!(g.player(A).unwrap().hand.len(), old + draws);
        if draws != 0 {
            assert_eq!(
                g.object(g.find_object_by_stable_id(top).unwrap())
                    .unwrap()
                    .zone
                    == Zone::Hand,
                n == 0
            );
        }
        if let Some(x) = dm.dead {
            assert_eq!(drain(&mut g, x, &mut dm), 1);
            resolve(&mut g, &mut dm);
            assert_eq!(g.player(A).unwrap().life, 22);
        }
        if let Some(x) = dm.alive {
            ironsmith::check_and_apply_sbas(&mut g, &mut TriggerQueue::new()).unwrap();
            assert!(!g.battlefield.contains(&x));
        }
        if c.id == 61819 {
            assert_eq!(g.player(A).unwrap().graveyard.len(), 3);
        }
    }
}
fn entry(c: &Case) {
    for mode in 0..=if c.id == 39173 { 2 } else { 1 } {
        let mut g = new();
        let mut dm = Look {
            yes: mode != 0,
            move_n: 1,
            ..Default::default()
        };
        let mut n = 1;
        let mut group = vec![];
        let mut skip = false;
        match c.id {
            9951 => {
                n = 0;
                if mode == 1 {
                    n = 1;
                    g.create_object_from_definition(&unit().build(), A, Zone::Battlefield);
                }
            }
            34907 => {
                n = 0;
            }
            39173 | 39176 => {
                let count = if c.id == 39176 {
                    5
                } else if mode == 0 {
                    1
                } else {
                    2
                };
                for _ in 0..count {
                    group.push(g.create_object_from_definition(
                        &unit().build(),
                        A,
                        Zone::Battlefield,
                    ));
                }
                skip = count == 1;
                if skip || mode == 2 {
                    n = 0;
                }
            }
            47589 => {
                n = 2;
                dm.milled = true;
            }
            50281 => {
                if mode == 1 {
                    let x = g.create_object_from_definition(&unit().build(), B, Zone::Battlefield);
                    dm.who = Some(Target::Object(x));
                    group.push(x);
                }
            }
            59008 => {
                n = 3;
                dm.move_n = mode;
            }
            71139 | 71140 => {
                n = if mode == 1 { 2 } else { 0 };
                for _ in 0..2 {
                    group.push(creature(&mut g, "Sacrifice option", 1, 1));
                }
                if mode == 1 {
                    dm.sac = Some(group[1]);
                }
            }
            _ => unreachable!(),
        }
        let observer = (c.id == 9951).then(|| scry_observer(&mut g));
        let src = if c.id == 34907 && mode == 1 {
            let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let key = g.object(id).unwrap().stable_id;
            g.object_mut(id).unwrap().x_value = Some(0);
            g.push_to_stack(StackEntry::new(id, A).with_x(0));
            resolve(&mut g, &mut dm);
            g.find_object_by_stable_id(key).unwrap()
        } else {
            enter(&mut g, &c.def)
        };
        let count = drain(&mut g, src, &mut dm);
        if c.id != 50281 {
            assert_eq!(count, usize::from(!skip));
        }
        if c.id == 9951 && mode == 0 {
            g.move_object_by_effect(src, Zone::Exile).unwrap();
        }
        if c.id == 39173 && mode == 2 || c.id == 50281 && mode == 1 {
            g.move_object_by_effect(group[0], Zone::Exile).unwrap();
        }
        while !g.stack.is_empty() {
            resolve(&mut g, &mut dm);
        }
        assert_eq!(dm.sizes, if n == 0 { vec![] } else { vec![n] });
        if let Some(id) = observer {
            assert_eq!(drain(&mut g, id, &mut dm), usize::from(n > 0));
        }
        if matches!(c.id, 39173 | 39176 | 34907 | 71139 | 71140) {
            assert_eq!(g.counter_count(src, P), n as u32);
        }
        if c.id == 34907 {
            assert_eq!(g.player(A).unwrap().library.len(), 10);
        }
        if c.id == 59008 {
            assert_eq!(g.player(A).unwrap().life, 30 - mode as i32);
        }
        if matches!(c.id, 71139 | 71140) {
            assert!(g.battlefield.contains(&group[0]));
            assert_eq!(g.battlefield.contains(&group[1]), mode == 0);
        }
    }
}
fn perform(g: &mut GameState, src: ObjectId, e: Effect, dm: &mut Look) {
    g.push_to_stack(StackEntry::ability(src, A, vec![e]));
    resolve(g, dm);
}
fn watch(c: &Case) {
    for yes in [false, true] {
        let mut g = new();
        let mut dm = Look {
            yes,
            move_n: 3,
            ..Default::default()
        };
        let origin = creature(&mut g, "Source", 2, 2);
        if c.id == 75001 && yes {
            perform(&mut g, origin, Effect::surveil(1), &mut dm);
            assert_eq!(drain(&mut g, origin, &mut dm), 0);
        }
        let src = permanent(&mut g, c);
        match c.id {
            20835 => {
                perform(&mut g, origin, Effect::surveil(1), &mut dm);
                let n = if yes { 3 } else { 1 };
                assert_eq!(dm.sizes, vec![n]);
                assert_eq!(g.player(A).unwrap().graveyard.len(), n);
            }
            24174 | 37275 | 37276 => {
                let n = if yes { 3 } else { 1 };
                perform(&mut g, origin, Effect::scry(n), &mut dm);
                dm.who = Some(Target::Player(B));
                assert_eq!(drain(&mut g, src, &mut dm), 1);
                if c.id != 24174 {
                    assert_eq!(g.stack[0].targets, vec![Target::Player(B)]);
                    super::myriad::fund(&mut g, "4");
                }
                let p = g.current_power(src);
                resolve(&mut g, &mut dm);
                if c.id == 24174 {
                    assert_eq!(g.current_power(src), Some(p.unwrap() + 2));
                    assert!(g.object_has_ability(src, &StaticAbility::first_strike()));
                } else {
                    assert_eq!(g.player(B).unwrap().life, if yes { 18 } else { 20 });
                    assert_eq!(
                        g.player(A).unwrap().mana_pool.total(),
                        if yes { 2 } else { 4 }
                    );
                }
            }
            60448 => {
                let d = if yes {
                    unit().build()
                } else {
                    unit()
                        .with_ability(Ability::static_ability(
                            StaticAbility::enters_with_counters(P, 1),
                        ))
                        .build()
                };
                let spell = g.create_object_from_definition(&d, A, Zone::Stack);
                let key = g.object(spell).unwrap().stable_id;
                g.push_to_stack(StackEntry::new(spell, A));
                resolve(&mut g, &mut dm);
                let x = g.find_object_by_stable_id(key).unwrap();
                assert!(g.battlefield.contains(&x));
                assert_eq!(g.current_power(x), Some(if yes { 2 } else { 3 }));
                assert_eq!(drain(&mut g, src, &mut dm), usize::from(yes));
                if yes {
                    g.add_counters(x, P, 1).unwrap();
                    resolve(&mut g, &mut dm);
                    assert_eq!(dm.sizes, vec![1]);
                }
            }
            74451 => {
                for _ in 0..2 {
                    super::myriad::fund(&mut g, "2u");
                    act(&mut g, src);
                }
                assert_eq!(g.stack.len(), 2);
                resolve(&mut g, &mut dm);
                resolve(&mut g, &mut dm);
                assert_eq!(dm.sizes, vec![1, 1]);
            }
            75001 => {
                perform(&mut g, origin, Effect::surveil(1), &mut dm);
                assert_eq!(drain(&mut g, src, &mut dm), usize::from(!yes));
            }
            _ => unreachable!(),
        }
    }
}
fn dead(c: &Case) {
    for gone in [false, true] {
        let mut g = new();
        let src = permanent(&mut g, c);
        let mut dm = Look::default();
        let x = creature(&mut g, "Exploring", 1, 1);
        let snapshot = ObjectSnapshot::from_object(g.object(x).unwrap(), &g);
        if gone {
            g.move_object_by_effect(x, Zone::Exile).unwrap();
        }
        let mut ctx = EffectContext::new(src, A, &mut dm);
        ctx.set_tagged_objects("explorer", vec![snapshot]);
        let result = ExploreEffect::new(ChooseSpec::Tagged("explorer".into()))
            .execute(&mut g, &mut ctx)
            .unwrap();
        for e in result.events {
            g.queue_trigger_event(e.provenance(), e);
        }
        assert_eq!(drain(&mut g, src, &mut dm), 1);
        let before = g.current_power(src).unwrap();
        resolve(&mut g, &mut dm);
        assert_eq!(g.current_power(src), Some(before + 1));
        if c.id == 75271 {
            assert_eq!(g.player(A).unwrap().life, 23);
        }
        if c.id == 41760 {
            assert!(!g.can_be_blocked(src));
        }
    }
}
fn explore(c: &Case) {
    if c.id == 70441 {
        for copies in 1..=3 {
            let mut g = new();
            let x = creature(&mut g, "Explorer", 1, 1);
            for _ in 0..copies {
                g.create_object_from_definition(&c.faces[0], A, Zone::Battlefield);
            }
            g.refresh_continuous_state().unwrap();
            let mut dm = Look {
                move_n: 1,
                ..Default::default()
            };
            perform(
                &mut g,
                x,
                Effect::explore(ChooseSpec::SpecificObject(x)),
                &mut dm,
            );
            assert_eq!(dm.sizes, vec![1; copies]);
            assert_eq!(g.counter_count(x, P), 1);
        }
    } else {
        for count in 0..=2 {
            let mut g = new();
            let src = permanent(&mut g, c);
            let mut dm = Look::default();
            let cards = (0..2)
                .map(|_| {
                    g.create_object_from_definition(&card(CardType::Sorcery, 1), B, Zone::Graveyard)
                })
                .collect::<Vec<_>>();
            push(
                &mut g,
                c,
                Some(src),
                cards.iter().copied().map(Target::Object).collect(),
            );
            for &id in cards.iter().take(count) {
                g.move_object_by_effect(id, Zone::Hand).unwrap();
            }
            resolve(&mut g, &mut dm);
            assert_eq!(g.counter_count(src, P), u32::from(count < 2));
            assert_eq!(g.player(B).unwrap().graveyard.len(), 0);
            assert_eq!(g.player(B).unwrap().hand.len(), count);
            assert_eq!(g.exile.len(), 2 - count);
        }
    }
}
fn land(c: &Case) {
    let mut g = new();
    let other = matches!(c.id, 22076 | 20938);
    if other {
        g.turn.active_player = B;
    }
    let cumulative = matches!(c.id, 22077 | 71708);
    let unknown = matches!(c.id, 20937 | 20938);
    let mut dm = Look::default();
    let play = |g: &GameState, id| {
        ironsmith::compute_legal_actions(g, A)
            .unwrap()
            .contains(&LegalAction::PlayLand { land_id: id })
    };
    let extra = g.create_object_from_definition(&card(CardType::Land, 0), A, Zone::Hand);
    let creature = creature(&mut g, "Exploring", 1, 1);
    let land = card(CardType::Land, 0);
    if !unknown {
        g.create_object_from_definition(&land, A, Zone::Library);
    }
    if !other {
        g.player_mut(A).unwrap().lands_played_this_turn = 1;
    }
    assert!(!play(&g, extra));
    let rounds = if cumulative { 2 } else { 1 };
    for _ in 0..rounds {
        push(
            &mut g,
            c,
            None,
            if unknown {
                vec![Target::Object(creature)]
            } else {
                vec![]
            },
        );
        assert!(!play(&g, extra));
        if c.id == 20937 {
            g.move_object_by_effect(creature, Zone::Exile).unwrap();
        }
        resolve(&mut g, &mut dm);
    }
    let invalid = c.id == 20937;
    if unknown {
        assert_eq!(g.counter_count(creature, P), u32::from(!invalid));
    } else {
        assert_eq!(
            g.player(A).unwrap().hand.len(),
            1 + rounds * if c.id == 71708 { 3 } else { 1 }
        );
    }
    if cumulative {
        let name = if c.id == 71708 {
            "Explore"
        } else {
            "Urban Evolution"
        };
        let support =
            subject(&json!({"route":name.to_lowercase().replace(' ',"-"),"faces":[name]}))
                .remove(0);
        let src = g.create_object_from_definition(&support, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(src, A));
        resolve(&mut g, &mut dm);
    }
    g.turn.priority_player = Some(A);
    assert_eq!(play(&g, extra), !invalid && !other);
    if !invalid && !other {
        g.turn.phase = Phase::Combat;
        assert!(!play(&g, extra));
        g.turn.phase = Phase::FirstMain;
        for _ in 0..if cumulative { 3 } else { 1 } {
            let id = g.create_object_from_definition(&land, A, Zone::Hand);
            assert!(play(&g, id));
            super::myriad::act(&mut g, A, LegalAction::PlayLand { land_id: id }, &mut First)
                .unwrap();
            g.turn.priority_player = Some(A);
        }
        assert!(!play(&g, extra));
    }
}
fn timing(c: &Case) {
    let mut g = new();
    let src = permanent(&mut g, c);
    let mut dm = Look {
        move_n: 1,
        ..Default::default()
    };
    let heroic = c.id == 66020;
    let d = CardDefinitionBuilder::new(CardId::new(), "Follow-up")
        .card_types(vec![CardType::Instant])
        .with_spell_effect(if heroic {
            vec![Effect::tap(ChooseSpec::target(ChooseSpec::creature()))]
        } else {
            vec![Effect::draw(1)]
        })
        .build();
    let x = g.create_object_from_definition(&d, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(x, A).with_targets(if heroic {
        vec![Target::Object(src)]
    } else {
        vec![]
    }));
    let ev = TriggerEvent::new_with_provenance(
        SpellCastEvent::from_completed_cast(x, A, Zone::Hand, &g),
        Default::default(),
    );
    let mut q = TriggerQueue::new();
    for e in ironsmith::check_triggers(&g, &ev) {
        if e.source == src {
            q.add(e);
        }
    }
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
    assert_eq!(g.stack.len(), 2);
    if heroic {
        g.move_object_by_effect(src, Zone::Exile).unwrap();
    }
    resolve(&mut g, &mut dm);
    assert_eq!(dm.sizes, vec![1]);
    assert_eq!(g.stack[0].object_id, x);
    if !heroic {
        resolve(&mut g, &mut dm);
        let h = g.player(A).unwrap().hand[0];
        assert_eq!(
            g.object(h)
                .unwrap()
                .mana_cost
                .as_ref()
                .unwrap()
                .mana_value(),
            9
        );
    }
}
fn batch(c: &Case) {
    let mut g = new();
    let src = permanent(&mut g, c);
    let mut dm = Look {
        move_n: 1,
        ..Default::default()
    };
    let expected = if matches!(c.id, 13171 | 57152) {
        let d = if c.id == 13171 {
            card(CardType::Artifact, 1)
        } else {
            unit().build()
        };
        perform(&mut g, src, Effect::create_tokens(d, 3), &mut dm);
        3
    } else {
        for _ in 0..5 {
            creature(&mut g, "Victim", 2, 2);
        }
        perform(
            &mut g,
            src,
            Effect::destroy_all(ironsmith::ObjectFilter::creature()),
            &mut dm,
        );
        if c.id == 74373 { 6 } else { 5 }
    };
    assert_eq!(drain(&mut g, src, &mut dm), expected);
    for _ in 0..expected {
        resolve(&mut g, &mut dm);
    }
    assert_eq!(dm.sizes, vec![1; expected]);
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "ice" => ice(c),
        "counter" => counter(c),
        "target" => targeted(c),
        "ordered" => ordered(c),
        "entry" => entry(c),
        "watch" => watch(c),
        "dead" => dead(c),
        "explore" => explore(c),
        "land" => land(c),
        "timing" => timing(c),
        "batch" => batch(c),
        _ => unreachable!(),
    }
}
