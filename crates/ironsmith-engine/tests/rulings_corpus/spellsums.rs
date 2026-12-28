//! Test actual mana value consumers with costs on both sides of each boundary.
use super::myriad::{act, fund};
use super::*;
use Zone::{Battlefield as BF, Graveyard as GY, Hand, Library};
use ironsmith::{
    AbilityKind,
    CardType::{Artifact, Creature, Instant, Land},
    ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost,
    ManaSymbol::{Blue, Generic, Red, X},
    ObjectKind, StackEntry, Subtype, Target, TriggerQueue, UnifiedObjectSnapshot,
    decision::{SelectFirstDecisionMaker as First, calculate_effective_mana_cost},
    decisions::context::{BooleanContext, NumberContext, SelectObjectsContext, TargetsContext},
    game_loop::{
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
};
#[derive(Default)]
struct Pick {
    targets: Vec<Target>,
    x: u32,
    decline: bool,
}
impl DecisionMaker for Pick {
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        if c.is_x_value { self.x } else { c.min }
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.decline && c.can_accept
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.targets.is_empty() {
            First.decide_targets(g, c)
        } else {
            self.targets.clone()
        }
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let n = if self.decline {
            c.min
        } else {
            c.max.unwrap_or(c.candidates.len())
        };
        c.candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .take(n)
            .collect()
    }
}
fn named(r: &str, n: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":r,"faces":[n]})).remove(0)
}
fn probe(ty: CardType, n: u8) -> CardDefinition {
    let mut b =
        CardDefinitionBuilder::new(CardId::new(), format!("Value {n}")).card_types(vec![ty]);
    if ty != Land {
        b = b.mana_cost(ManaCost::from_generic(u32::from(n)));
    }
    if ty == Creature {
        b = b.power_toughness(PowerToughness::fixed(3, 8));
    }
    b.build()
}
fn put(g: &mut GameState, d: &CardDefinition, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, A, z)
}
fn val(g: &GameState, x: ObjectId) -> u32 {
    UnifiedObjectSnapshot::from_object_id(g, x)
        .unwrap()
        .mana_value()
}
fn settle(g: &mut GameState, decline: bool) {
    resolve_stack_entry_with(
        g,
        &mut Pick {
            decline,
            ..Default::default()
        },
    )
    .unwrap()
    .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn program(g: &mut GameState, s: ObjectId, trigger: bool, n: usize, x: u32, t: Vec<Target>) {
    let (i, p) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(a) if !trigger => Some((i, a.effects)),
            AbilityKind::Triggered(a) if trigger => Some((i, a.effects)),
            _ => None,
        })
        .nth(n)
        .unwrap();
    let o = g.object(s).unwrap();
    let e = StackEntry::ability(s, A, p)
        .with_ability_index(i)
        .with_source_info(o.stable_id, o.name.to_string())
        .with_targets(t)
        .with_x(x);
    g.push_to_stack(e);
}
fn spell(g: &mut GameState, d: &CardDefinition, x: u32, t: Vec<Target>) {
    let s = put(g, d, Zone::Stack);
    g.object_mut(s).unwrap().x_value = Some(x);
    g.push_to_stack(StackEntry::new(s, A).with_x(x).with_targets(t));
}
fn offer(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
}
fn cast(g: &mut GameState, id: ObjectId, cost: &str, x: u32, targets: Vec<Target>) -> ObjectId {
    g.turn.priority_player = Some(A);
    fund(g, cost);
    let key = g.object(id).unwrap().stable_id;
    let a = offer(g, id).expect("spell available");
    act(
        g,
        A,
        a,
        &mut Pick {
            x,
            targets,
            ..Default::default()
        },
    )
    .unwrap();
    let spell = g.find_object_by_stable_id(key).unwrap();
    assert_eq!(g.object(spell).unwrap().zone, Zone::Stack);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    spell
}
fn discount(c: &Case) {
    let g = &mut game();
    let id = put(g, &c.def, Hand);
    let (printed, cost) = match c.id {
        4496 => (8, "rr"),
        4497 => (8, "ww"),
        4498 => (8, "gg"),
        4500 => (8, "uu"),
        4501 => (8, "bb"),
        19296 => (15, "g"),
        25430 => (7, "4g"),
        26379 => (9, "w"),
        26384 => (9, "g"),
        38540 => (6, "w"),
        41898 => (11, ""),
        66623 => (10, "7"),
        67363 => (11, "g"),
        62284 => (4, "1w"),
        _ => unreachable!(),
    };
    assert_eq!(val(g, id), printed);
    if c.id == 4500 {
        g.create_object_from_definition(&probe(Artifact, 1), B, Hand);
    }
    let before = calculate_effective_mana_cost(
        g,
        A,
        g.object(id).unwrap(),
        c.def.card.mana_cost.as_ref().unwrap(),
    );
    assert_eq!(before.mana_value(), printed);
    match c.id {
        4496 | 4498 => {
            for _ in 0..if c.id == 4496 { 7 } else { 4 } {
                g.create_object_from_definition(
                    &probe(if c.id == 4496 { Land } else { Creature }, 1),
                    B,
                    BF,
                );
            }
        }
        4497 => g.player_mut(A).unwrap().life = 3,
        4500 => {
            let card = g.player(B).unwrap().hand[0];
            g.move_object_by_effect(card, GY).unwrap();
        }
        4501 => {
            for p in [A, B] {
                for _ in 0..5 {
                    g.create_object_from_definition(&probe(Creature, 2), p, GY);
                }
            }
        }
        19296 => {
            let mut d = probe(Creature, 7);
            d.card.subtypes.push(Subtype::Dragon);
            put(g, &d, BF);
            put(g, &d, BF);
        }
        25430 => {
            for n in [1, 1, 2] {
                put(g, &probe(Land, n), BF);
            }
        }
        26379 => {
            creature(g, "Wall", 1, 8);
        }
        26384 => {
            creature(g, "Brute", 8, 1);
        }
        38540 => {
            for n in ["Forest", "Plains", "Island", "Swamp", "Mountain"] {
                put(g, &named(&n.to_lowercase(), n), BF);
            }
        }
        41898 => {
            for n in [5, 6] {
                put(g, &probe(Artifact, n), BF);
            }
        }
        66623 => {
            for n in 1..4 {
                put(g, &probe(Artifact, n), GY);
            }
            put(g, &probe(Creature, 2), GY);
        }
        67363 => {
            creature(g, "Wall", 1, 5);
            creature(g, "Tower", 1, 5);
        }
        62284 => {
            put(g, &probe(Creature, 1), GY);
        }
        _ => unreachable!(),
    }
    let s = cast(g, id, cost, 0, vec![]);
    assert_eq!(val(g, s), printed);
    assert_eq!(g.object(s).unwrap().mana_cost_owned(), c.def.card.mana_cost);
}
fn free(c: &Case) {
    match c.id {
        54800 => {
            let g = &mut game();
            let mut d = probe(Creature, 5);
            d.card.subtypes.push(Subtype::Zombie);
            let id = put(g, &d, Hand);
            assert!(offer(g, id).is_none());
            put(g, &c.def, BF);
            let s = cast(g, id, "", 0, vec![]);
            assert_eq!(val(g, s), 5);
            assert_eq!(g.object(s).unwrap().mana_cost_owned(), d.card.mana_cost);
            assert_eq!(g.object(s).unwrap().mana_spent_to_cast.total(), 0);
        }
        43133 => {
            let g = &mut GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
            g.turn.phase = Phase::FirstMain;
            g.turn.active_player = A;
            g.turn.turn_number = 2;
            g.turn.priority_player = Some(A);
            g.turn.step = None;
            let id = put(g, &c.def, Hand);
            let t = g.create_object_from_definition(&probe(Artifact, 1), B, BF);
            let mountain = put(g, &named("mountain", "Mountain"), BF);
            g.tap(mountain);
            assert!(offer(g, id).is_none());
            g.create_object_from_definition(&named("island", "Island"), PlayerId(2), BF);
            let s = cast(g, id, "", 0, vec![Target::Object(t)]);
            assert_eq!(g.object(s).unwrap().mana_spent_to_cast.total(), 0);
            settle(g, false);
            assert!(!g.battlefield.contains(&t));
        }
        71525 => {
            for slivers in [0, 2] {
                let g = &mut game();
                for _ in 0..slivers {
                    let mut d = probe(Creature, 1);
                    d.card.subtypes.push(Subtype::Sliver);
                    put(g, &d, BF);
                }
                let id = put(g, &named("thrumming-hivepool", "Thrumming Hivepool"), Hand);
                let s = cast(g, id, if slivers == 0 { "6" } else { "4" }, 0, vec![]);
                assert_eq!(val(g, s), 6);
                put(g, &probe(Creature, 1), Library);
                spell(g, &c.def, 0, vec![Target::Object(s)]);
                settle(g, false);
                assert!(g.stack.is_empty());
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(slivers > 0));
            }
        }
        46437 => {
            for two in [false, true] {
                let g = &mut game();
                let id = put(g, &c.def, Hand);
                let mut ts = vec![Target::Player(A)];
                if two {
                    ts.push(Target::Player(B));
                }
                let s = cast(g, id, if two { "wuwu" } else { "wu" }, 0, ts);
                assert_eq!(val(g, s), 2);
                assert_eq!(
                    g.object(s).unwrap().mana_spent_to_cast.total(),
                    if two { 4 } else { 2 }
                );
            }
        }
        _ => unreachable!(),
    }
}
fn pair(g: &mut GameState) -> (ObjectId, ObjectId) {
    let mut vanilla = probe(Creature, 0);
    vanilla.card.mana_cost = None;
    let zero = g.create_token_object_from_definition(&vanilla, A, BF);
    let mut d = probe(Creature, 5);
    d.card.card_types.push(Artifact);
    let original = put(g, &d, BF);
    g.push_to_stack(StackEntry::ability(
        original,
        A,
        vec![Effect::create_token_copy(ChooseSpec::SpecificObject(
            original,
        ))],
    ));
    settle(g, false);
    let copy = *g
        .battlefield
        .iter()
        .find(|&&x| x != zero && g.object(x).unwrap().kind == ObjectKind::Token)
        .unwrap();
    assert_eq!(val(g, zero), 0);
    assert_eq!(val(g, copy), 5);
    (zero, copy)
}
fn token(c: &Case) {
    let g = &mut game();
    let (zero, copy) = pair(g);
    match c.id {
        17371 | 26083 => spell(g, &c.def, 0, vec![]),
        49134 => {
            let s = put(g, &c.def, BF);
            program(g, s, true, 0, 0, vec![]);
        }
        6678 => {
            let s = put(g, &c.def, BF);
            program(g, s, false, 2, 0, vec![]);
            g.move_object_by_effect(s, GY).unwrap();
        }
        15487 => {
            let s = put(g, &c.def, BF);
            let a = put(g, &probe(Artifact, 4), BF);
            let b = put(g, &probe(Artifact, 6), BF);
            program(g, s, false, 0, 5, vec![]);
            settle(g, false);
            assert!(g.battlefield.contains(&a) && g.battlefield.contains(&b));
            assert!(!g.battlefield.contains(&copy));
            assert!(g.battlefield.contains(&zero));
            return;
        }
        _ => unreachable!(),
    }
    settle(g, false);
    assert!(!g.battlefield.contains(&zero));
    assert!(g.battlefield.contains(&copy));
}
fn check(c: &Case) {
    let g = &mut game();
    match c.id {
        14487 | 14489 => {
            let s = put(g, &c.def, BF);
            let (zero, copy) = pair(g);
            let p = g
                .current_abilities(s)
                .unwrap()
                .into_iter()
                .find_map(|a| {
                    if let AbilityKind::Triggered(t) = a.kind {
                        Some(t.effects)
                    } else {
                        None
                    }
                })
                .unwrap();
            let legal = |g: &GameState, x| {
                requirements(g, &p, A, Some(s), None)
                    .iter()
                    .any(|r| r.legal_targets.contains(&Target::Object(x)))
            };
            assert!(legal(g, zero));
            assert!(!legal(g, s));
            assert!(!legal(g, copy));
            g.move_object_by_effect(zero, GY).unwrap();
            assert!(legal(g, s));
            assert!(!legal(g, copy));
            program(g, s, true, 0, 0, vec![Target::Object(s)]);
            settle(g, false);
            assert!(!g.battlefield.contains(&s));
        }
        16676 | 22887 => {
            let id = put(g, &c.def, Hand);
            let t = g.create_object_from_definition(
                &probe(if c.id == 16676 { Land } else { Creature }, 5),
                B,
                BF,
            );
            let odd = g.create_object_from_definition(&probe(Creature, 3), B, BF);
            let legal = |x| {
                requirements(g, c.def.spell_effect.as_ref().unwrap(), A, Some(id), None)
                    .iter()
                    .any(|r| r.legal_targets.contains(&Target::Object(x)))
            };
            assert!(legal(t));
            assert_eq!(legal(odd), c.id == 22887);
            if c.id == 22887 {
                let small = put(g, &probe(Creature, 2), BF);
                let mut h = g.clone();
                cast(&mut h, id, "b", 0, vec![Target::Object(small)]);
                settle(&mut h, false);
                assert!(!h.battlefield.contains(&small));
                cast(g, id, "b", 0, vec![Target::Object(t)]);
                settle(g, false);
                assert!(g.battlefield.contains(&t));
            } else {
                spell(g, &c.def, 0, vec![Target::Object(t)]);
                settle(g, false);
                assert!(!g.battlefield.contains(&t));
            }
        }
        68122 => {
            let mut d = probe(Creature, 1);
            d.card.mana_cost = None;
            let x = g.create_token_object_from_definition(&d, B, BF);
            let id = put(g, &c.def, Hand);
            cast(g, id, "1uu", 0, vec![Target::Object(x)]);
            settle(g, false);
            assert_eq!(g.current_controller(x), Some(A));
        }
        _ => unreachable!(),
    }
}
fn pending(g: &mut GameState, s: ObjectId) -> usize {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == s);
    put_triggers_on_stack_with_dm(g, &mut q, &mut Pick::default()).unwrap();
    g.stack.len()
}
fn grave(c: &Case) {
    match c.id {
        53152 | 53156 | 63994 | 63996 => {
            let rallier = matches!(c.id, 53152 | 53156);
            for n in [0, 2, 3, 5] {
                let g = &mut game();
                if rallier {
                    let x = creature(g, "Departing", 3, 4);
                    g.move_object_by_effect(x, Zone::Exile).unwrap();
                }
                let mut d = probe(if n == 0 { Land } else { Artifact }, n);
                if n >= 3 {
                    d.card.mana_cost =
                        Some(ManaCost::from_symbols(vec![Generic(n - 2), Blue, Blue]));
                }
                let x = put(g, &d, GY);
                let key = g.object(x).unwrap().stable_id;
                let id = put(g, &c.def, Hand);
                let s = g.move_object_by_effect(id, BF).unwrap();
                let legal = n <= if rallier { 2 } else { 3 };
                assert_eq!(pending(g, s), usize::from(legal));
                if legal {
                    settle(g, false);
                }
                assert_eq!(
                    g.battlefield
                        .contains(&g.find_object_by_stable_id(key).unwrap()),
                    legal
                );
            }
        }
        63606 => {
            for zero in [false, true] {
                let g = &mut game();
                put(g, &probe(Land, 0), GY);
                put(g, &probe(Instant, 3), GY);
                if zero {
                    let mut d = probe(Artifact, 1);
                    d.card.mana_cost = Some(ManaCost::from_symbols(vec![X]));
                    put(g, &d, GY);
                }
                for _ in 0..4 {
                    put(g, &probe(Creature, 1), Library);
                }
                spell(g, &c.def, 0, vec![]);
                settle(g, false);
                assert_eq!(g.player(A).unwrap().hand.len(), if zero { 2 } else { 1 });
            }
        }
        57213 | 57215 => {
            let g = &mut game();
            put(g, &probe(Land, 0), GY);
            put(g, &probe(Artifact, 6), GY);
            put(g, &probe(Creature, 6), GY);
            spell(g, &c.def, 0, vec![]);
            settle(g, false);
            let mut costs: Vec<_> = g
                .player(A)
                .unwrap()
                .hand
                .iter()
                .map(|&x| val(g, x))
                .collect();
            costs.sort_unstable();
            assert_eq!(costs, vec![0, 6]);
        }
        _ => unreachable!(),
    }
}
fn select(c: &Case) {
    match c.id {
        12256 | 36264 | 55647 | 26242 | 26244 => {
            let n = match c.id {
                12256 => 6,
                36264 => 7,
                _ => 3,
            };
            let is_wave = matches!(c.id, 26242 | 26244);
            for decline in [false, true] {
                if decline && !is_wave {
                    break;
                }
                let g = &mut game();
                for _ in 0..n - 2 {
                    put(g, &probe(Artifact, 4), Library);
                }
                let d = probe(if c.id == 12256 { Creature } else { Artifact }, 3);
                put(g, &d, Library);
                let land = probe(Land, 0);
                put(g, if is_wave { &land } else { &d }, Library);
                spell(
                    g,
                    &c.def,
                    if c.id == 12256 {
                        0
                    } else if c.id == 36264 {
                        2
                    } else {
                        3
                    },
                    vec![],
                );
                settle(g, decline);
                assert_eq!(g.battlefield.len(), if decline { 0 } else { 2 });
                assert!(g.battlefield.iter().all(|&x| val(g, x) <= 3));
                if is_wave && !decline {
                    assert!(g.battlefield.iter().any(|&x| val(g, x) == 0));
                }
            }
        }
        29477 => {
            let g = &mut game();
            let s = put(g, &c.def, BF);
            for p in [A, B] {
                for n in [1, 3, 5, if p == A { 0 } else { 7 }] {
                    g.create_object_from_definition(&probe(Creature, n), p, Library);
                }
            }
            program(g, s, true, 0, 0, vec![]);
            settle(g, false);
            assert_eq!(g.battlefield.len(), 2);
            assert!(g.battlefield.iter().any(|&id| val(g, id) == 0));
        }
        69893 | 71830 => {
            for k in 0..6 {
                let g = &mut game();
                let s = put(g, &c.def, BF);
                let mut d = probe(Artifact, k);
                if k == 4 {
                    d.card.mana_cost = Some(ManaCost::from_symbols(vec![X]));
                }
                if k == 5 {
                    d.card.mana_cost = Some(ManaCost::from_symbols(vec![Blue]));
                }
                let x = put(g, &d, Library);
                let key = g.object(x).unwrap().stable_id;
                let mage = c.id == 69893;
                program(g, s, true, if mage { 0 } else { 2 }, 0, vec![]);
                settle(g, false);
                let y = g.find_object_by_stable_id(key).unwrap();
                assert_eq!(
                    g.object(y).unwrap().zone,
                    if mage && k == 3 {
                        Hand
                    } else if !mage && k <= 1 {
                        BF
                    } else {
                        Library
                    },
                    "cost group {k}"
                );
            }
        }
        _ => unreachable!(),
    }
}
fn zero(c: &Case) {
    for empty in [false, true] {
        let g = &mut game();
        if c.id == 21715 {
            let d = if empty {
                c.def.clone()
            } else {
                probe(Artifact, 3)
            };
            let id = put(g, &d, Zone::Stack);
            g.push_to_stack(StackEntry::new(id, A));
            spell(
                g,
                &named("parallectric-feedback", "Parallectric Feedback"),
                0,
                vec![Target::Object(id)],
            );
            settle(g, false);
            assert_eq!(g.player(A).unwrap().life, if empty { 20 } else { 17 });
            continue;
        }
        let mut d = probe(
            if c.id == 25118 && empty {
                Land
            } else {
                Creature
            },
            3,
        );
        if empty {
            d.card.mana_cost = None;
        }
        let h = g.create_object_from_definition(&d, B, Hand);
        let key = g.object(h).unwrap().stable_id;
        if c.id == 25118 {
            let x = g.create_object_from_definition(&probe(Creature, 2), B, BF);
            spell(g, &c.def, 0, vec![Target::Object(x)]);
            settle(g, false);
            assert_eq!(g.damage_on(x), if empty { 0 } else { 3 });
            assert_eq!(g.player(B).unwrap().life, if empty { 20 } else { 17 });
        } else {
            spell(g, &c.def, 0, vec![Target::Player(B)]);
            settle(g, false);
            assert!(g.exile.contains(&g.find_object_by_stable_id(key).unwrap()));
            assert_eq!(g.battlefield.len(), usize::from(empty));
        }
    }
}
fn xspell(c: &Case) {
    for x in [0u32, 2, 3, 5, 6] {
        let g = &mut game();
        let permanent = matches!(c.id, 37493 | 59623);
        let mut d = probe(if permanent { Creature } else { Instant }, 1);
        d.card.mana_cost = Some(ManaCost::from_symbols(vec![
            X,
            if c.id == 59623 { Generic(1) } else { Red },
        ]));
        let id = put(g, &d, Hand);
        let s = put(g, &c.def, if c.id == 42429 { Hand } else { BF });
        let before = g.current_power(s);
        if c.id == 37493 {
            for _ in 0..4 {
                put(g, &probe(Artifact, 1), Library);
            }
        }
        let cost = if c.id == 59623 {
            (x + 1).to_string()
        } else {
            format!("{x}r")
        };
        let spell = cast(g, id, &cost, x, vec![]);
        assert_eq!(val(g, spell), x + 1);
        if c.id == 42429 {
            let r = requirements(g, c.def.spell_effect.as_ref().unwrap(), A, Some(s), None);
            assert_eq!(
                r.iter()
                    .any(|r| r.legal_targets.contains(&Target::Object(spell))),
                x == 0
            );
            continue;
        }
        let yes = !matches!(c.id, 21574 | 37493) || x >= 3;
        assert_eq!(g.stack.len(), 1 + usize::from(yes));
        if yes {
            settle(g, false);
        }
        let tokens: Vec<_> = g
            .battlefield
            .iter()
            .copied()
            .filter(|&x| g.object(x).unwrap().kind == ObjectKind::Token)
            .collect();
        match c.id {
            21574 => assert_eq!(tokens.len(), usize::from(yes)),
            37493 => {
                assert_eq!(tokens.len(), if (3..=5).contains(&x) { 2 } else { 0 });
                assert_eq!(g.player(A).unwrap().hand.len(), if x >= 6 { 3 } else { 0 });
            }
            40647 | 59623 => assert_eq!(g.current_power(s), Some(before.unwrap() + x as i32 + 1)),
            41893 => {
                assert_eq!(tokens.len(), 1);
                assert_eq!(g.current_power(tokens[0]), Some(x as i32 + 1));
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "discount" => discount(c),
        "free" => free(c),
        "check" => check(c),
        "token" => token(c),
        "grave" => grave(c),
        "select" => select(c),
        "zero" => zero(c),
        "xspell" => xspell(c),
        _ => unreachable!(),
    }
}
