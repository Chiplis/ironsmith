//! Separate continuous counts from values fixed at entry or resolution.
use super::myriad::{act, fund};
use super::*;
use CardType::{Artifact, Creature, Enchantment};
use Zone::{Battlefield as BF, Exile, Graveyard as GY, Hand, Library};
use ironsmith::{
    AbilityKind, DecisionMaker, LegalAction, ObjectKind, PtValue, StackEntry, Step, Subtype,
    Supertype, Target, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, TargetsContext},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
const P: CounterType = CounterType::PlusOnePlusOne;
const BEAR: &str = "Runeclaw Bear";
struct Aim(ObjectId);
impl DecisionMaker for Aim {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        let t = Target::Object(self.0);
        if c.requirements[0].legal_targets.contains(&t) {
            vec![t]
        } else {
            First.decide_targets(g, c)
        }
    }
}
fn d(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace(' ',"-"),"faces":[n]})).remove(0)
}
fn place(g: &mut GameState, n: &str, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(&d(n), p, z)
}
fn add(g: &mut GameState, n: &str) -> ObjectId {
    place(g, n, A, BF)
}
fn body(ts: &[Subtype]) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Creature])
        .subtypes(ts.to_vec())
        .power_toughness(PowerToughness::fixed(2, 2))
        .build()
}
fn unit(g: &mut GameState, p: PlayerId, ts: &[Subtype]) -> ObjectId {
    g.create_object_from_definition(&body(ts), p, BF)
}
fn piece(g: &mut GameState, p: PlayerId, t: &[CardType]) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Piece")
        .card_types(t.to_vec())
        .build();
    g.create_object_from_definition(&d, p, BF)
}
fn refresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap();
}
fn out(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, Exile).unwrap();
    refresh(g);
}
fn pt(g: &mut GameState, x: ObjectId, a: i32, b: i32) {
    refresh(g);
    assert_eq!(
        (g.current_power(x), g.current_toughness(x)),
        (Some(a), Some(b)),
        "{} in {:?}",
        g.object(x).unwrap().name,
        g.object(x).unwrap().zone
    );
}
fn value(v: PtValue, n: i32) -> i32 {
    match v {
        PtValue::Fixed(k) => k,
        PtValue::Star => n,
        _ => panic!("unexpected P/T"),
    }
}
fn variable(c: &Case) {
    let mut g = game();
    let id = c.id;
    let d = if id == 29819 { &c.faces[1] } else { &c.def };
    let printed = d.card.power_toughness.as_ref().unwrap();
    // The expected varying axis comes from the ruling and Oracle text.
    // Never infer it from a potentially miscompiled star value.
    let check = |g: &mut GameState, x, n| {
        let (p, t) = match id {
            69671 | 75546 => (value(printed.power, 0), n),
            3264 | 15534 | 34450 | 48572 | 58153 | 58154 | 61081 => {
                (n, value(printed.toughness, 0))
            }
            _ => (n, n),
        };
        pt(g, x, p, t)
    };
    let z = match id {
        7517 => Hand,
        53667 => GY,
        _ => BF,
    };
    let x = g.create_object_from_definition(d, A, z);
    let base = if matches!(id, 18959 | 48572 | 62171 | 69671) {
        0
    } else {
        1
    };
    check(&mut g, x, base);
    let put = |g: &mut GameState, p| match id {
        168 => place(g, "Snow-Covered Island", p, BF),
        180 => unit(g, p, &[Subtype::Elf]),
        3264 => unit(g, p, &[Subtype::Wizard]),
        3787 => place(g, "Island", p, BF),
        5989 => unit(g, p, &[Subtype::Soldier]),
        7517 => place(g, BEAR, p, Hand),
        15448 => piece(g, p, &[Artifact]),
        15534 => g.create_object_from_definition(d, p, BF),
        18959 | 69671 => place(g, "Forest", p, BF),
        48572 => unit(g, p, &[Subtype::Rat]),
        53667 => place(g, BEAR, p, GY),
        58153 | 58154 => piece(g, p, &[Artifact, Enchantment]),
        62171 => place(g, "Swamp", p, BF),
        75546 => unit(g, p, &[Subtype::Knight]),
        _ => unit(g, p, &[]),
    };
    let y = put(&mut g, A);
    check(&mut g, x, base + 1);
    let w = put(&mut g, B);
    let extra = i32::from(matches!(id, 15534 | 48572));
    check(&mut g, x, base + 1 + extra);
    out(&mut g, w);
    out(&mut g, y);
    check(&mut g, x, base);
    match id {
        180 => {
            let y = g.move_object_by_effect(x, GY).unwrap();
            check(&mut g, y, 1);
            put(&mut g, A);
            check(&mut g, y, 2);
        }
        3787 => {
            assert!(g.object_has_card_type(x, CardType::Land));
            unit(&mut g, A, &[]);
            check(&mut g, x, 2);
        }
        58153 | 58154 => {
            piece(&mut g, A, &[Artifact]);
            piece(&mut g, A, &[Enchantment]);
            check(&mut g, x, 3);
        }
        18959 | 62171 | 61081 => {
            put(&mut g, A);
            for z in [Hand, Library, GY, Exile, Zone::Stack] {
                let k = g.create_object_from_definition(d, A, z);
                check(&mut g, k, 1 + i32::from(id == 61081));
            }
        }
        _ => {}
    }
}
fn battlefield(c: &Case) {
    let mut g = game();
    let id = c.id;
    let p = c.def.card.power_toughness.as_ref().unwrap();
    let (a, b) = (value(p.power, 0), value(p.toughness, 0));
    let mut power_only = false;
    let delta = match id {
        1803 => {
            place(&mut g, BEAR, A, Hand);
            1
        }
        9906 => {
            power_only = true;
            place(&mut g, BEAR, A, GY);
            2
        }
        15892 => {
            g.player_mut(A).unwrap().life = 7;
            -7
        }
        19586 | 58180 => {
            add(&mut g, BEAR);
            2
        }
        20514 => {
            power_only = true;
            add(&mut g, "Sol Ring");
            1
        }
        20805 => {
            place(&mut g, BEAR, B, Hand);
            -1
        }
        23517 | 38980 => {
            place(&mut g, BEAR, A, GY);
            1
        }
        37219 => {
            place(&mut g, "Island", A, GY);
            1
        }
        43889 => {
            add(&mut g, "Island");
            place(&mut g, "Island", A, GY);
            2
        }
        53923 => {
            place(&mut g, "Opt", A, GY);
            power_only = true;
            1
        }
        59764 => {
            add(&mut g, "Serra Angel");
            1
        }
        64628 => {
            for _ in 0..10 {
                place(&mut g, BEAR, A, GY);
            }
            power_only = true;
            3
        }
        65754 => {
            add(&mut g, "Island");
            power_only = true;
            1
        }
        75119 => {
            place(&mut g, BEAR, B, GY);
            1
        }
        _ => unreachable!(),
    };
    for z in [Hand, Library, GY, Exile, Zone::Stack, BF] {
        let mut h = g.clone();
        let x = h.create_object_from_definition(&c.def, A, z);
        let n = if z == BF { delta } else { 0 };
        pt(&mut h, x, a + n, b + if power_only { 0 } else { n });
    }
}
fn attach(g: &mut GameState, e: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(e, AttachmentTarget::Object(x)));
    refresh(g);
}
fn connected(c: &Case) {
    let mut g = game();
    let x = g.create_object_from_definition(&c.def, A, BF);
    let id = c.id;
    match id {
        12108 | 12109 => {
            let y = unit(&mut g, A, &[Subtype::Elf, Subtype::Wizard]);
            unit(&mut g, B, &[Subtype::Elf]);
            unit(&mut g, A, &[Subtype::Wizard]);
            unit(&mut g, A, &[Subtype::Elf, Subtype::Wizard]);
            unit(&mut g, A, &[Subtype::Human]);
            pt(&mut g, y, 5, 5);
        }
        14255 | 40783 => {
            let land = if id == 14255 { "Swamp" } else { "Plains" };
            let a = g.current_power(x).unwrap();
            let b = g.current_toughness(x).unwrap();
            add(&mut g, land);
            pt(&mut g, x, a, b);
            place(&mut g, land, B, BF);
            pt(&mut g, x, a + 1, b + 1);
        }
        30789 | 30790 => {
            let mut l = body(&[]);
            l.card.supertypes.push(Supertype::Legendary);
            let y = g.create_object_from_definition(&l, A, BF);
            assert_eq!(
                g.current_power(y),
                Some(2),
                "lone legend and the noncreature Podium"
            );
            unit(&mut g, A, &[]);
            pt(&mut g, y, 2, 2);
            let w = g.create_object_from_definition(&l, A, BF);
            pt(&mut g, y, 3, 3);
            pt(&mut g, w, 3, 3);
            ironsmith::rules::state_based::apply_legend_rule_choice(&mut g, y).unwrap();
            assert!(!g.battlefield.contains(&w));
            pt(&mut g, y, 2, 2);
        }
        35450 | 37768 => {
            let t = if id == 35450 {
                Subtype::Elf
            } else {
                Subtype::Human
            };
            let y = unit(&mut g, A, &[t]);
            let w = unit(&mut g, B, &[t]);
            g.add_counters(x, P, 1).unwrap();
            pt(&mut g, y, 3, 3);
            g.add_counters(x, CounterType::Charge, 2).unwrap();
            let n = if id == 35450 { 3 } else { 5 };
            pt(&mut g, y, n, n);
            pt(&mut g, w, 2, 2);
        }
        42529 => {
            let y = add(&mut g, BEAR);
            let w = g.create_token_object_from_definition(&d(BEAR), A, BF);
            pt(&mut g, y, 3, 3);
            pt(&mut g, w, 2, 2);
            out(&mut g, w);
            pt(&mut g, y, 2, 2);
        }
        70990 => {
            place(&mut g, BEAR, A, Exile);
            pt(&mut g, x, 1, 1);
            place(&mut g, BEAR, B, Exile);
            pt(&mut g, x, 2, 2);
        }
        4282 => {
            for (p, n) in [(A, 3), (B, 4)] {
                let y = unit(&mut g, p, &[]);
                let aura = place(&mut g, "Giant Strength", p, BF);
                attach(&mut g, aura, y);
                pt(&mut g, x, n, n);
            }
        }
        27636 | 42167 => {
            let a = g.current_power(x).unwrap();
            let b = g.current_toughness(x).unwrap();
            let e = add(&mut g, "Bonesplitter");
            let n = if id == 27636 { 0 } else { 1 };
            pt(&mut g, x, a + n, b);
            attach(&mut g, e, x);
            pt(&mut g, x, a + if id == 27636 { 4 } else { 3 }, b);
        }
        13896 | 27964 | 27965 | 31423 | 21918 => {
            let y = add(&mut g, BEAR);
            attach(&mut g, x, y);
            if id == 21918 {
                for (p, n) in [(A, 3), (B, 4)] {
                    place(&mut g, BEAR, p, GY);
                    pt(&mut g, y, n, n);
                }
            } else if id == 31423 {
                pt(&mut g, y, 3, 3);
                unit(&mut g, A, &[]);
                pt(&mut g, y, 4, 4);
            } else {
                pt(&mut g, y, 3, 2);
                let e = add(&mut g, "Bonesplitter");
                pt(&mut g, y, if id == 13896 { 4 } else { 3 }, 2);
                attach(&mut g, e, y);
                pt(&mut g, y, 6, 2);
            }
        }
        _ => unreachable!(),
    }
}
fn pop(g: &mut GameState, t: ObjectId) {
    resolve_stack_entry_with(g, &mut Aim(t))
        .unwrap()
        .expect_complete();
    refresh(g);
}
fn queue(g: &mut GameState, t: ObjectId) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(g, &mut q, &mut Aim(t)).unwrap();
    assert_eq!(g.stack.len(), 1);
}
fn spell_entry(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let x = g.create_object_from_definition(d, A, Zone::Stack);
    let k = g.object(x).unwrap().stable_id;
    g.push_to_stack(StackEntry::new(x, A));
    pop(g, x);
    g.find_object_by_stable_id(k).unwrap()
}
fn enter(c: &Case) {
    let id = c.id;
    for remove in [false, true] {
        let mut g = game();
        let z = place(&mut g, BEAR, B, BF);
        for _ in 0..5 {
            place(&mut g, BEAR, A, Library);
        }
        if id == 68755 {
            place(&mut g, BEAR, A, Hand);
        }
        let s = spell_entry(&mut g, &c.def);
        if id == 68754 {
            // Match the ETB before Tishana dies. Put it on the stack after SBAs.
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut q).unwrap();
            assert!(!g.battlefield.contains(&s));
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            assert!(g.player(A).unwrap().hand.is_empty());
            assert_eq!(q.entries.len(), 1);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Aim(z)).unwrap();
            assert_eq!(g.stack.len(), 1);
            pop(&mut g, z);
            assert!(g.player(A).unwrap().hand.is_empty());
            break;
        }
        queue(&mut g, z);
        if remove {
            out(&mut g, s);
        }
        for _ in 0..2 {
            match id {
                11766 => {
                    g.create_object_from_definition(&c.def, A, BF);
                }
                3526 => {
                    let w = unit(&mut g, A, &[]);
                    g.add_counters(w, P, 2).unwrap();
                }
                52658 => {
                    piece(&mut g, A, &[Artifact]);
                }
                52864 => {
                    add(&mut g, BEAR);
                }
                75463 => {
                    add(&mut g, "Wall of Wood");
                }
                _ => {
                    unit(&mut g, A, &c.def.card.subtypes);
                }
            }
        }
        let n = 2 + usize::from(!remove && !matches!(id, 3526 | 52658 | 27950));
        let old = g.battlefield.len();
        let h = g.player(A).unwrap().hand.len();
        pop(&mut g, z);
        match id {
            5687 | 10667 | 3526 | 52864 | 68755 => {
                assert_eq!(g.player(A).unwrap().hand.len(), h + n);
                if matches!(id, 5687 | 10667) {
                    assert_eq!(g.player(A).unwrap().life, 20 - n as i32);
                }
            }
            6453 | 29086 | 58132 => assert_eq!(g.player(B).unwrap().life, 20 - n as i32),
            2294 | 19138 | 11766 | 27950 => assert_eq!(
                g.player(A).unwrap().life,
                20 + n as i32 * if matches!(id, 11766 | 27950) { 2 } else { 1 }
            ),
            38400 | 75463 => assert_eq!(g.battlefield.len(), old + n),
            _ => assert_eq!(g.damage_on(z), n as u32),
        }
    }
}
fn counters(c: &Case) {
    let hand = c.id == 52431;
    let z = if hand { Hand } else { GY };
    for count_self in [false, true] {
        let mut g = game();
        let zombie = body(&[Subtype::Zombie]);
        for p in [A, B] {
            g.create_object_from_definition(&zombie, p, z);
        }
        let x =
            g.create_object_from_definition(&c.def, A, if count_self { z } else { Zone::Stack });
        let k = g.object(x).unwrap().stable_id;
        let r = g.move_object_with_etb_processing(x, BF).unwrap();
        assert!(!r.pending && r.programs.is_empty());
        let y = g.find_object_by_stable_id(k).unwrap();
        let n = 1 + u32::from(hand || c.id == 18303) + u32::from(count_self);
        assert_eq!(g.counter_count(y, P), n, "enter from {z:?} = {count_self}");
    }
}
fn spell(c: &Case) {
    let mut g = game();
    let id = c.id;
    let a = unit(&mut g, A, &[Subtype::Elf]);
    let b = unit(&mut g, B, &[Subtype::Elf]);
    let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let mut e = StackEntry::new(x, A);
    let mut destroyed = None;
    e.targets = match id {
        20147 | 38542 => vec![],
        18456 => vec![Target::Player(B)],
        41186 | 62919 | 74816 => vec![Target::Object(b)],
        68576 => {
            let w = add(&mut g, "Memnite");
            destroyed = Some(w);
            vec![Target::Object(w)]
        }
        _ => vec![Target::Object(a)],
    };
    g.push_to_stack(e);
    for _ in 0..3 {
        place(&mut g, BEAR, B, Library);
    }
    for _ in 0..2 {
        match id {
            18456 | 38542 | 62919 => {
                add(&mut g, "Island");
            }
            68576 | 74816 => {
                piece(&mut g, A, &[Artifact]);
            }
            _ => {
                unit(&mut g, A, &[Subtype::Elf]);
            }
        }
    }
    let n = g.battlefield.len();
    pop(&mut g, b);
    match id {
        18456 => assert_eq!(g.player(B).unwrap().graveyard.len(), 2),
        20147 => assert_eq!(g.battlefield.len(), n + 3),
        38542 => {
            assert_eq!(g.battlefield.len(), n + 1);
            let t = *g
                .battlefield
                .iter()
                .find(|&&i| g.object(i).unwrap().kind == ObjectKind::Token)
                .unwrap();
            assert_eq!(g.counter_count(t, P), 2);
        }
        41186 | 62919 | 74816 => assert_eq!(
            g.damage_on(b),
            match id {
                41186 => 3,
                62919 => 2,
                _ => 5,
            }
        ),
        68576 => {
            assert!(!g.battlefield.contains(&destroyed.unwrap()));
            assert_eq!(g.player(A).unwrap().life, 22);
        }
        _ => {
            pt(&mut g, a, 5, 5);
            unit(&mut g, A, &[]);
            pt(&mut g, a, 5, 5);
        }
    }
}
fn activate_action(g: &mut GameState, x: ObjectId, n: usize, cost: &str, t: ObjectId) {
    fund(g, cost);
    g.remove_summoning_sickness(x);
    g.turn.priority_player = Some(A);
    refresh(g);
    let i = g
        .current_abilities(x)
        .unwrap()
        .iter()
        .enumerate()
        .filter(|(_, a)| matches!(&a.kind, AbilityKind::Activated(_)))
        .nth(n)
        .unwrap()
        .0;
    let action=ironsmith::compute_legal_actions(g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::ActivateAbility{source,ability_index,..}if *source==x&&*ability_index==i)).unwrap();
    act(g, A, action, &mut Aim(t)).unwrap();
    assert_eq!(g.stack.len(), 1);
}
fn activate(c: &Case) {
    let id = c.id;
    for remove in [false, true] {
        let mut g = game();
        let x = g.create_object_from_definition(&c.def, A, BF);
        let t = creature(&mut g, "Recipient", 5, 5);
        if id == 40083 {
            place(&mut g, "Llanowar Elves", A, Hand);
        }
        if id == 31706 {
            g.add_counters(x, CounterType::Loyalty, 4).unwrap();
        }
        if id == 11222 {
            g.add_counters(x, CounterType::Charge, 2).unwrap();
        }
        let cost = match id {
            6878 => "3w",
            11222 => "1",
            19691 | 19692 => "3g",
            30520 => "1r",
            54097 => "rgw",
            64492 => "3bg",
            _ => "",
        };
        activate_action(
            &mut g,
            x,
            usize::from(matches!(id, 6878 | 31706 | 64492)),
            cost,
            t,
        );
        if remove {
            out(&mut g, x);
        }
        let extra = |g: &mut GameState| match id {
            30520 => piece(g, A, &[Artifact]),
            54097 => unit(g, A, &[Subtype::Dog, Subtype::Cat]),
            64492 => place(g, BEAR, A, GY),
            _ => unit(g, A, &[Subtype::Elf]),
        };
        let y = extra(&mut g);
        if id == 68627 {
            unit(&mut g, B, &[Subtype::Elf]);
        }
        pop(&mut g, t);
        let n = 1 + i32::from(!remove);
        match id {
            6878 => assert_eq!(g.player(A).unwrap().life, 24),
            11222 => {
                pt(&mut g, x, 2, 2);
                g.add_counters(x, CounterType::Charge, 1).unwrap();
                pt(&mut g, x, 3, 3);
            }
            19691 | 19692 | 31706 => {
                let k = if id == 31706 { 7 } else { 8 };
                pt(&mut g, t, k, k);
                out(&mut g, y);
                pt(&mut g, t, k, k);
            }
            30520 => {
                pt(&mut g, x, 6, 5);
                out(&mut g, y);
                pt(&mut g, x, 6, 5);
            }
            40083 => pt(&mut g, t, 5 - n, 5 - n),
            54097 => {
                assert_eq!(g.damage_on(t), n as u32);
                assert_eq!(g.player(A).unwrap().life, 20 + n);
            }
            64492 => {
                pt(&mut g, x, 1, 1);
                extra(&mut g);
                pt(&mut g, x, 2, 2);
                out(&mut g, y);
                pt(&mut g, x, 1, 1);
            }
            68627 => pt(&mut g, t, 6 + n, 6 + n),
            _ => unreachable!(),
        }
        if !matches!(id, 40083 | 54097 | 68627) {
            break;
        }
    }
}
fn token(c: &Case) {
    let mut g = game();
    let id = c.id;
    match id {
        7827 | 35834 => {
            add(&mut g, "Forest");
        }
        19893 => {
            place(&mut g, BEAR, A, GY);
            place(&mut g, BEAR, B, GY);
        }
        43602 => {
            place(&mut g, BEAR, A, Hand);
        }
        _ => {}
    }
    let src = match id {
        1288 | 36060 | 43602 => {
            let x = g.create_object_from_definition(&c.def, A, BF);
            g.add_counters(x, CounterType::Loyalty, 8).unwrap();
            activate_action(&mut g, x, if id == 43602 { 1 } else { 2 }, "", x);
            x
        }
        19893 | 57447 | 71803 => {
            let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let mut e = StackEntry::new(x, A);
            if id == 71803 {
                e = e.with_chosen_modes(Some(vec![0, 2]));
            }
            g.push_to_stack(e);
            x
        }
        17891 | 71836 => {
            let x = g.create_object_from_definition(&c.def, A, BF);
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(Step::End);
            let mut q = TriggerQueue::new();
            ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            x
        }
        73548 => {
            let x = g.create_object_from_definition(&c.def, A, BF);
            g.move_object_by_effect(x, GY).unwrap();
            queue(&mut g, x);
            x
        }
        _ => {
            let x = spell_entry(&mut g, &c.def);
            queue(&mut g, x);
            x
        }
    };
    assert_eq!(g.stack.len(), 1);
    pop(&mut g, src);
    let tokens: Vec<_> = g
        .battlefield
        .iter()
        .copied()
        .filter(|&x| {
            g.object(x).unwrap().kind == ObjectKind::Token && g.current_controller(x) == Some(A)
        })
        .collect();
    assert_eq!(tokens.len(), 1);
    let x = tokens[0];
    let base = match id {
        1288 => 20,
        43602 | 67987 | 67989 | 67990 => 2,
        _ => 1,
    };
    pt(&mut g, x, base, base);
    let (y, n) = match id {
        1288 => {
            g.lose_life(A, 3);
            pt(&mut g, x, 17, 17);
            g.gain_life(A, 3);
            pt(&mut g, x, 20, 20);
            return;
        }
        7827 | 35834 => (add(&mut g, "Forest"), 2),
        17891 => (unit(&mut g, A, &[Subtype::Sculpture]), 2),
        19893 => (place(&mut g, BEAR, A, GY), 2),
        43602 => (place(&mut g, BEAR, A, Hand), 4),
        57447 => {
            place(&mut g, "Think Twice", A, Exile);
            pt(&mut g, x, 2, 2);
            (place(&mut g, "Opt", A, GY), 3)
        }
        67987 | 67989 | 67990 => (add(&mut g, "Memnite"), 3),
        73548 => (unit(&mut g, A, &[]), 2),
        _ => (piece(&mut g, A, &[Artifact]), 2),
    };
    pt(&mut g, x, n, n);
    if id == 35834 {
        pt(&mut g, src, n, n);
    }
    out(&mut g, y);
    pt(
        &mut g,
        x,
        if id == 57447 { 2 } else { base },
        if id == 57447 { 2 } else { base },
    );
}
fn overlap(c: &Case) {
    let mut g = game();
    let hybrid = CardDefinitionBuilder::new(CardId::new(), "Hybrid")
        .card_types(vec![Artifact, Enchantment])
        .build();
    match c.id {
        17691 => {
            let x = spell_entry(&mut g, &c.def);
            queue(&mut g, x);
            g.create_object_from_definition(&hybrid, B, BF);
            piece(&mut g, B, &[Artifact]);
            piece(&mut g, A, &[Artifact]);
            let size = g.battlefield.len();
            pop(&mut g, x);
            assert_eq!(g.battlefield.len(), size + 2);
        }
        40797 => {
            let x = g.create_object_from_definition(&c.def, A, BF);
            pt(&mut g, x, 1, 1);
            let y = add(&mut g, "Memnite");
            pt(&mut g, x, 2, 2);
            g.tap(y);
            pt(&mut g, x, 1, 1);
        }
        55182 => {
            let x = g.create_object_from_definition(&c.def, A, BF);
            let p = g.current_power(x).unwrap();
            let t = g.current_toughness(x).unwrap();
            let y = g.create_object_from_definition(&hybrid, A, GY);
            pt(&mut g, x, p + 1, t);
            out(&mut g, y);
            pt(&mut g, x, p, t);
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "overlap" => overlap(c),
        "variable" => variable(c),
        "battlefield" => battlefield(c),
        "connected" => connected(c),
        "enter" => enter(c),
        "counters" => counters(c),
        "spell" => spell(c),
        "activate" => activate(c),
        "token" => token(c),
        _ => unreachable!(),
    }
}
