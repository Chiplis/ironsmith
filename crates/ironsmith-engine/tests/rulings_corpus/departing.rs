//! Use modified battlefield objects and contrast their post-move characteristics.
//! Sacrifice costs pass through the actual priority/payment machinery.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AttackTarget, AttackerInfo,
    CardType::*,
    ColorSet, CombatState, DecisionMaker, LegalAction, ManaCost, ManaSymbol, StackEntry,
    StaticAbility, Step, Subtype, Supertype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        check_and_apply_sbas, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
struct Pay {
    victim: ObjectId,
    target: Target,
}
impl DecisionMaker for Pay {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if c.candidates.iter().any(|x| x.legal && x.id == self.victim) && c.min <= 1 {
            return vec![self.victim];
        }
        First.decide_objects(g, c)
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.object_id == Some(self.victim))
        {
            return vec![o.index];
        }
        First.decide_options(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if !c.requirements.is_empty()
            && c.requirements
                .iter()
                .all(|r| r.legal_targets.contains(&self.target))
        {
            vec![self.target; c.requirements.len()]
        } else {
            First.decide_targets(g, c)
        }
    }
}
fn resolve(g: &mut GameState, dm: &mut Pay) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn drain(g: &mut GameState, dm: &mut Pay) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
}
fn finish(g: &mut GameState, dm: &mut Pay) {
    for _ in 0..8 {
        drain(g, dm);
        if g.stack.is_empty() {
            return;
        }
        resolve(g, dm);
    }
    panic!("unbounded trigger loop")
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let s = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(s, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn body(p: i32, t: i32) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(p, t))
}
fn witness(g: &mut GameState, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(
        &body(2, 5)
            .subtypes(vec![Subtype::Warrior, Subtype::Snail, Subtype::Mutant])
            .build(),
        p,
        Zone::Battlefield,
    )
}
fn add(g: &mut GameState, x: ObjectId, n: u32) {
    if n > 0 {
        g.add_counters(x, PLUS, n).unwrap();
    }
    g.refresh_continuous_state().unwrap();
}
fn load(g: &mut GameState, p: PlayerId, z: Zone, count: usize) {
    let d = CardDefinitionBuilder::new(CardId::new(), "Filler")
        .card_types(vec![Land])
        .build();
    for _ in 0..count {
        g.create_object_from_definition(&d, p, z);
    }
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ironsmith::ObjectKind::Token)
        .collect()
}
fn activate(g: &mut GameState, src: ObjectId, cost: &str, dm: &mut Pay) {
    g.remove_summoning_sickness(src);
    fund(g, cost);
    g.refresh_continuous_state().unwrap();
    let actions = ironsmith::compute_legal_actions(g, A).unwrap();
    let a = actions
        .iter()
        .find(|a| match a {
            LegalAction::ActivateAbility {
                source,
                ability_index,
            } => *source == src && (cost != "2bg" || *ability_index == 1),
            _ => false,
        })
        .or_else(|| {
            actions.iter().find(
                |a| matches!(a, LegalAction::ActivateManaAbility { source, .. } if *source == src),
            )
        })
        .expect("legal activation")
        .clone();
    act(g, A, a, dm).unwrap();
}
fn cast(g: &mut GameState, d: &CardDefinition, dm: &mut Pay, emerge: bool) {
    let src = g.create_object_from_definition(d, A, Zone::Hand);
    if emerge {
        fund(g, "5w");
    } else {
        for pip in d.card.mana_cost.as_ref().unwrap().pips() {
            let pool = &mut g.player_mut(A).unwrap().mana_pool;
            match pip[0] {
                ManaSymbol::Generic(n) => pool.add(ManaSymbol::Colorless, n as u32),
                s => pool.add(s, 1),
            }
        }
    }
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| match a {
            LegalAction::CastSpell {
                spell_id,
                casting_method,
                ..
            } => {
                *spell_id == src
                    && (!emerge
                        || matches!(casting_method, ironsmith::CastingMethod::Alternative(_)))
            }
            _ => false,
        })
        .expect("legal spell");
    act(g, A, a, dm).unwrap();
}
fn payment(c: &Case) {
    for increase in [0, 3] {
        let g = &mut game();
        let x = witness(g, A);
        let y = g.create_object_from_definition(&body(9, 12).build(), B, Zone::Battlefield);
        add(g, x, increase);
        let (p, t) = (2 + increase as i32, 5 + increase as i32);
        let mut dm = Pay {
            victim: x,
            target: match c.id {
                9368 | 57909 => Target::Object(y),
                _ => Target::Player(B),
            },
        };
        if c.id == 69199 {
            load(g, B, Zone::Hand, 9);
        }
        load(g, A, Zone::Library, 12);
        cast(g, &c.def, &mut dm, c.id == 545);
        assert!(!g.battlefield.contains(&x));
        assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.player(B).unwrap().life, 20);
        finish(g, &mut dm);
        match c.id {
            545 => assert_eq!(tokens(g).len(), t as usize),
            9368 | 32154 => assert_eq!(
                (g.current_power(y), g.current_toughness(y)),
                (Some(9 - p), Some(12 - p))
            ),
            43338 => {
                assert_eq!(g.player(A).unwrap().hand.len(), p as usize);
                assert_eq!(g.player(A).unwrap().life, 20 + t);
            }
            57909 => {
                assert!(!g.battlefield.contains(&y));
                assert_eq!(g.player(A).unwrap().life, 20 + t);
            }
            69199 => assert_eq!(g.player(B).unwrap().hand.len(), 9 - p as usize),
            _ => {
                assert_eq!(g.player(B).unwrap().life, 20 - p);
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(c.id == 51037));
            }
        }
    }
}
fn amount(c: &Case) {
    for increase in [1, 3] {
        let g = &mut game();
        let src = g.create_object_from_definition(
            if c.id == 3421 { &c.faces[1] } else { &c.def },
            A,
            Zone::Battlefield,
        );
        let x = witness(g, A);
        add(g, x, increase);
        let (p, t) = (2 + increase as i32, 5 + increase as i32);
        let mut dm = Pay {
            victim: x,
            target: if c.id == 17095 {
                Target::Object(src)
            } else {
                Target::Player(B)
            },
        };
        load(g, A, Zone::Library, 12);
        load(g, B, Zone::Library, if c.id == 1832 { 2 } else { 12 });
        let cost = match c.id {
            7137 => "1b",
            8679 => "r",
            9135 | 17099 | 17287 | 68964 => "1",
            17095 => "2",
            34998 => "1bg",
            36653 | 46897 => "1g",
            37442 => "2bg",
            75066 => "ubr",
            _ => "",
        };
        if c.id == 56751 && g.counter_count(src, PLUS) == 0 {
            add(g, src, 2);
        }
        let start = g.counter_count(src, PLUS);
        let before = g.calculated_power(src);
        activate(g, src, cost, &mut dm);
        assert!(!g.battlefield.contains(&x));
        assert!(!g.stack.is_empty());
        if c.id == 7137 {
            assert_eq!(
                g.stack.last().unwrap().targets,
                vec![Target::Player(B)],
                "Blood-Chin Fanatic must target the opponent"
            );
        }
        if c.id == 8679 && increase == 3 {
            g.move_object_by_effect(src, Zone::Exile).unwrap();
        }
        finish(g, &mut dm);
        let a = g.player(A).unwrap();
        let b = g.player(B).unwrap();
        match c.id {
            1832 | 1833 => assert_eq!(b.graveyard.len(), if c.id == 1832 { 2 } else { p as usize }),
            3421 | 9135 | 17287 | 36653 => {
                assert_eq!(a.life, 20 + t);
                assert_eq!(a.hand.len(), usize::from(c.id == 9135));
            }
            7137 | 8679 => assert_eq!((a.life, b.life), (20 + p, 20 - p)),
            17095 => {
                assert_eq!(a.life, 20 + p);
                assert_eq!(g.counter_count(src, PLUS), p as u32);
            }
            17099 => assert_eq!(g.calculated_power(src), before.map(|v| v + p)),
            28634 | 68964 => assert_eq!(
                a.hand.len(),
                (p - if c.id == 28634 { 3 } else { 1 }) as usize
            ),
            34998 | 75066 => {
                assert_eq!(b.life, 20 - p);
                if c.id == 75066 {
                    assert_eq!(a.hand.len(), p as usize);
                }
            }
            37442 => assert_eq!(tokens(g).len(), t as usize),
            46897 => {
                let ids = tokens(g);
                assert_eq!(ids.len(), 1);
                assert_eq!(
                    (g.current_power(ids[0]), g.current_toughness(ids[0])),
                    (Some(p), Some(p))
                );
            }
            56751 | 73325 => assert_eq!(
                g.counter_count(src, PLUS),
                start + (if c.id == 56751 { t } else { p }) as u32
            ),
            _ => unreachable!(),
        }
    }
}
fn self_cost(c: &Case) {
    for high in [false, true] {
        let g = &mut game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let x = if c.id == 43686 {
            let x = witness(g, A);
            assert!(g.attach_object_to_target(src, AttachmentTarget::Object(x)));
            if high {
                change(g, x, Modification::AddAbility(StaticAbility::lifelink()));
            }
            x
        } else {
            src
        };
        if c.id == 58215 && high {
            change(g, x, Modification::SetColors(ColorSet::BLUE));
        }
        add(g, x, if high { 3 } else { 1 });
        if c.id == 64934 && !high {
            change(
                g,
                x,
                Modification::ModifyPowerToughness {
                    power: -8,
                    toughness: 0,
                },
            );
        }
        let p = g.calculated_power(x).unwrap().max(0);
        let y = g.create_object_from_definition(
            &body(9, 14).protection_from(ColorSet::RED).build(),
            B,
            Zone::Battlefield,
        );
        let z = g.create_object_from_definition(&body(9, 14).build(), B, Zone::Battlefield);
        let mut dm = Pay {
            victim: x,
            target: if matches!(c.id, 6728 | 30236 | 62248) {
                Target::Object(z)
            } else {
                Target::Player(B)
            },
        };
        let cost = match c.id {
            30236 => "r",
            54869 => "3gg",
            62248 => "2b",
            64934 => "2",
            73769 => "1",
            74061 => "5bb",
            _ => "",
        };
        activate(g, x, cost, &mut dm);
        assert!(!g.battlefield.contains(&x));
        assert!(g.stack.iter().any(|e| e.object_id == x));
        assert_eq!(g.damage_on(z), 0);
        finish(g, &mut dm);
        match c.id {
            6728 | 30236 => assert_eq!(g.damage_on(z), p as u32),
            43686 => assert_eq!(
                (g.player(A).unwrap().life, g.player(B).unwrap().life),
                (20 + i32::from(high), 19)
            ),
            54869 => {
                let ids = tokens(g);
                assert_eq!(ids.len(), 1);
                assert_eq!(
                    (g.calculated_power(ids[0]), g.calculated_toughness(ids[0])),
                    (Some(3 * p), Some(3 * p))
                );
                assert!(g.object_has_ability(ids[0], &StaticAbility::haste()));
            }
            58215 => assert_eq!(
                (g.damage_on(y), g.damage_on(z)),
                (if high { 2 } else { 0 }, 2)
            ),
            62248 => assert_eq!(
                (g.calculated_power(z), g.calculated_toughness(z)),
                (Some(9 - p), Some(14 - p))
            ),
            64934 => assert_eq!(g.player(A).unwrap().life, 20 + p),
            73769 | 74061 => assert_eq!(g.player(B).unwrap().life, 20 - p),
            _ => unreachable!(),
        }
    }
}
fn types(c: &Case) {
    for changed in [false, true] {
        let g = &mut game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let x = witness(g, A);
        load(g, A, Zone::Library, 5);
        if changed {
            let m = match c.id {
                4796 => Modification::AddCardTypes(vec![Artifact, Enchantment]),
                29132 => Modification::AddSupertypes(vec![Supertype::Legendary]),
                _ => Modification::AddSubtypes(vec![match c.id {
                    7811 => Subtype::Rogue,
                    58565 => Subtype::Angel,
                    _ => Subtype::Human,
                }]),
            };
            change(g, x, m);
        }
        add(g, x, 2);
        let mut dm = Pay {
            victim: x,
            target: Target::Player(B),
        };
        if c.id == 7811 {
            assert_eq!(g.current_has_subtype(x, Subtype::Rogue), changed);
        }
        activate(g, src, if c.id == 7811 { "1b" } else { "" }, &mut dm);
        assert!(!g.battlefield.contains(&x));
        finish(g, &mut dm);
        match c.id {
            4796 => {
                let n = if changed { 3 } else { 0 };
                assert_eq!(
                    (
                        g.player(A).unwrap().life,
                        g.player(B).unwrap().life,
                        g.player(A).unwrap().hand.len()
                    ),
                    (20 + n, 20 - n, n as usize)
                );
            }
            7811 => {
                assert_eq!(tokens(g).len(), usize::from(changed));
                assert_eq!(g.counter_count(src, PLUS), 1);
            }
            22549 | 22572 => assert_eq!(g.counter_count(src, PLUS), u32::from(changed)),
            29132 => {
                assert_eq!(g.player(B).unwrap().life, 19);
                assert_eq!(tokens(g).len(), usize::from(changed));
                if changed {
                    assert_eq!(g.counter_count(tokens(g)[0], PLUS), 2);
                }
            }
            58565 => assert_eq!(tokens(g).len(), if changed { 7 } else { 1 }),
            _ => unreachable!(),
        }
    }
}
fn mana(c: &Case) {
    for mv in [2, 5] {
        let g = &mut game();
        let d = body(1, 8)
            .card_types(vec![Artifact, Creature])
            .mana_cost(ManaCost::from_generic(mv))
            .build();
        let base = g.create_object_from_definition(&d, B, Zone::Battlefield);
        let clone = subject(&json!({"route":"clone","faces":["Clone"]})).remove(0);
        let old = g.create_object_from_definition(&clone, A, Zone::Hand);
        let stable = g.object(old).unwrap().stable_id;
        let mut dm = Pay {
            victim: base,
            target: Target::Player(B),
        };
        let result = g
            .move_object_with_etb_processing_with_dm(old, Zone::Battlefield, &mut dm)
            .unwrap();
        assert!(
            !result.pending && result.programs.is_empty(),
            "Clone's entry must complete"
        );
        let x = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(
            ironsmith::UnifiedObjectSnapshot::from_object_id(g, x)
                .unwrap()
                .mana_value(),
            mv
        );
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        dm.victim = x;
        load(g, B, Zone::Library, 9);
        activate(g, src, if c.id == 32651 { "3r" } else { "" }, &mut dm);
        let dead = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(g.object(dead).unwrap().zone, Zone::Graveyard);
        assert_eq!(
            ironsmith::UnifiedObjectSnapshot::from_object_id(g, dead)
                .unwrap()
                .mana_value(),
            4
        );
        finish(g, &mut dm);
        match c.id {
            4671 => assert_eq!(
                (g.player(A).unwrap().life, g.player(B).unwrap().life),
                (20 + mv as i32, 20 - mv as i32)
            ),
            32359 => assert_eq!(g.player(A).unwrap().mana_pool.black, mv as u64),
            32651 => assert_eq!(g.player(B).unwrap().life, 20 - mv as i32),
            51725 => assert_eq!(g.exile.len(), mv as usize),
            _ => unreachable!(),
        }
    }
}
fn etb(g: &mut GameState, hand: ObjectId, dm: &mut Pay) {
    // Commit a real entry. A bare EnterBattlefieldEvent is a proposal,
    // with no completed snapshot for these triggers to inspect.
    let s = g.move_object_by_effect(hand, Zone::Battlefield).unwrap();
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == s);
    assert_eq!(
        q.entries.len(),
        1,
        "expected a trigger from the committed entry"
    );
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
}
fn step(g: &mut GameState, s: Step, dm: &mut Pay) {
    g.turn.phase = if s == Step::Upkeep {
        Phase::Beginning
    } else {
        Phase::Ending
    };
    g.turn.step = Some(s);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
}
fn die(g: &mut GameState, dm: &mut Pay) {
    let mut q = TriggerQueue::new();
    check_and_apply_sbas(g, &mut q).unwrap();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
}
fn death(c: &Case) {
    for high in [false, true] {
        let g = &mut game();
        load(g, A, Zone::Library, 16);
        let src = g.create_object_from_definition(
            &c.def,
            A,
            if c.id == 32993 {
                Zone::Hand
            } else {
                Zone::Battlefield
            },
        );
        let x = match c.id {
            8065 | 21688 | 24395 | 30234 | 38754 => src,
            40938 => g.create_object_from_definition(
                &body(2, 5).card_types(vec![Artifact, Creature]).build(),
                A,
                Zone::Battlefield,
            ),
            5103 | 73070 => witness(g, B),
            _ => witness(g, A),
        };
        let mut dm = Pay {
            victim: x,
            target: Target::Player(B),
        };
        if matches!(c.id, 5103 | 19161 | 25339 | 43935) {
            assert!(g.attach_object_to_target(src, AttachmentTarget::Object(x)));
        }
        if c.id == 32993 {
            etb(g, src, &mut dm);
            resolve(g, &mut dm);
        }
        if c.id == 21688 {
            fund(g, "1b");
        }
        if c.id == 3602 {
            if high {
                change(
                    g,
                    x,
                    Modification::ModifyPowerToughness {
                        power: -1,
                        toughness: 0,
                    },
                );
            }
        } else if c.id == 5468 {
            if high {
                add(g, x, 2);
            }
            g.add_counters(x, CounterType::MinusOneMinusOne, 7).unwrap();
        } else {
            add(g, x, if high { 3 } else { 1 });
        }
        if c.id == 40938 {
            add(g, src, 1);
        }
        let p = g.calculated_power(x).unwrap();
        let t = g.calculated_toughness(x).unwrap();
        if c.id != 5468 {
            g.mark_damage(x, 100);
        }
        die(g, &mut dm);
        assert!(!g.battlefield.contains(&x));
        let triggered = high || !matches!(c.id, 3602 | 5468);
        assert_eq!(g.stack.len(), usize::from(triggered));
        if c.id == 40938 {
            add(g, src, 2);
            if high {
                g.move_object_by_effect(src, Zone::Exile).unwrap();
            }
        }
        if c.id == 19161 {
            assert_eq!(
                g.stack[0].targets,
                vec![Target::Player(B)],
                "Dying Wish must target the opponent"
            );
        }
        finish(g, &mut dm);
        let a = g.player(A).unwrap();
        let b = g.player(B).unwrap();
        let count = tokens(g).len();
        match c.id {
            2131 => assert_eq!(count, if p >= 4 { 2 } else { 1 }),
            3602 => assert_eq!((a.life, b.life), if high { (22, 18) } else { (20, 20) }),
            5103 => assert_eq!(b.life, 20 - t),
            5468 => assert_eq!(count, usize::from(high)),
            8065 | 38754 => {
                assert_eq!(a.life, 20 + p);
                if c.id == 38754 {
                    assert_eq!(a.hand.len(), p as usize);
                }
            }
            19161 => assert_eq!((a.life, b.life), (20 + p, 20 - p)),
            21688 | 30234 => assert_eq!(b.life, 20 - p),
            24395 => {
                assert_eq!(count, 1);
                let y = tokens(g)[0];
                assert_eq!(
                    (g.calculated_power(y), g.calculated_toughness(y)),
                    (Some(p), Some(p))
                );
            }
            25339 => assert_eq!((a.life, a.hand.len()), (20 + t, t as usize)),
            32993 | 43935 => assert_eq!(count, p as usize),
            35130 => assert_eq!(a.hand.len(), p as usize),
            40938 => assert_eq!(b.life, 16),
            73070 => assert_eq!(g.counter_count(src, PLUS), p as u32),
            _ => unreachable!(),
        }
    }
}
fn choice(c: &Case) {
    for high in [false, true] {
        let g = &mut game();
        let x = witness(g, if c.id == 68718 { A } else { B });
        add(g, x, if high { 3 } else { 1 });
        let mut dm = Pay {
            victim: x,
            target: Target::Player(B),
        };
        let other = g.create_object_from_definition(
            &body(
                if c.id == 12878 {
                    g.calculated_power(x).unwrap()
                } else {
                    1
                },
                12,
            )
            .build(),
            B,
            Zone::Battlefield,
        );
        if c.id == 12877 {
            change(
                g,
                x,
                Modification::ModifyPowerToughness {
                    power: -8,
                    toughness: 0,
                },
            );
            g.move_object_by_effect(other, Zone::Exile).unwrap();
        }
        let p = g.calculated_power(x).unwrap();
        let t = g.calculated_toughness(x).unwrap();
        let d = if matches!(c.id, 12877..=12879) {
            &c.faces[1]
        } else {
            &c.def
        };
        let spell = g.create_object_from_definition(d, A, Zone::Stack);
        if c.id == 20992 {
            g.turn.active_player = B;
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            let mut com = CombatState::default();
            com.attackers.push(AttackerInfo {
                creature: x,
                target: AttackTarget::Player(A),
            });
            g.combat = Some(com);
        }
        g.push_to_stack(StackEntry::new(spell, A).with_targets(if c.id == 68718 {
            vec![]
        } else {
            vec![Target::Player(B)]
        }));
        finish(g, &mut dm);
        assert!(!g.battlefield.contains(&x));
        if c.id != 12877 {
            assert!(g.battlefield.contains(&other));
        }
        match c.id {
            12877..=12879 => assert_eq!(g.player(A).unwrap().life, 20 + p.max(0)),
            13064 | 69760 => assert_eq!(g.player(A).unwrap().life, 20 + t),
            20992 => assert_eq!(tokens(g).len(), t as usize),
            68718 => assert_eq!(g.calculated_toughness(other), Some(12 - t)),
            _ => unreachable!(),
        }
    }
}
fn trigger(c: &Case) {
    for high in [false, true] {
        let g = &mut game();
        if c.id == 66994 {
            // Gitrog may put the lands it just drew onto the battlefield.
            // Supply only nonlands to isolate the draw count.
            for _ in 0..13 {
                g.create_object_from_definition(&body(1, 1).build(), A, Zone::Library);
            }
        } else {
            load(g, A, Zone::Library, 13);
        }
        let s = g.create_object_from_definition(
            &c.def,
            A,
            if c.scenario == "etb" {
                Zone::Hand
            } else {
                Zone::Battlefield
            },
        );
        let x = if c.id == 17897 { s } else { witness(g, A) };
        add(g, x, if high { 3 } else { 1 });
        let p = g.calculated_power(x).unwrap();
        let t = g.calculated_toughness(x).unwrap();
        let target = if matches!(c.id, 7641 | 68598) {
            Target::Object(g.create_object_from_definition(
                &body(1, 18).build(),
                B,
                Zone::Battlefield,
            ))
        } else {
            Target::Player(B)
        };
        let mut dm = Pay { victim: x, target };
        match c.scenario.as_str() {
            "etb" => etb(g, s, &mut dm),
            "step" => step(
                g,
                if c.id == 17897 {
                    Step::Upkeep
                } else {
                    Step::End
                },
                &mut dm,
            ),
            "attack" => {
                if c.id == 64353 && high {
                    change(g, x, Modification::AddSubtypes(vec![Subtype::Giant]));
                }
                if c.id == 64353 {
                    assert_eq!(g.current_has_subtype(x, Subtype::Giant), high);
                }
                if c.id == 53916 {
                    add(g, s, if high { 3 } else { 1 });
                }
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                let mut q = TriggerQueue::new();
                let mut state = CombatState::default();
                let mut ds = vec![];
                for id in [s, x] {
                    g.remove_summoning_sickness(id);
                    ds.push(ironsmith::AttackerDeclaration {
                        creature: id,
                        target: AttackTarget::Player(B),
                    });
                }
                ironsmith::apply_attacker_declarations(g, &mut state, &mut q, &ds).unwrap();
                g.combat = Some(state);
                put_triggers_on_stack_with_dm(g, &mut q, &mut dm).unwrap();
                if c.id == 53916 {
                    let n = g.calculated_toughness(s).unwrap();
                    step(g, Step::End, &mut dm);
                    finish(g, &mut dm);
                    assert!(!g.battlefield.contains(&s));
                    assert_eq!(g.player(A).unwrap().hand.len(), 1);
                    assert_eq!(tokens(g).len(), n as usize);
                    continue;
                }
            }
            "hit" => {
                let attacker = if c.id == 24660 {
                    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
                    x
                } else {
                    activate(g, s, "", &mut dm);
                    finish(g, &mut dm);
                    assert!(g.is_saddled(s));
                    assert!(g.is_tapped(x));
                    s
                };
                let mut combat = CombatState::default();
                combat.attackers.push(AttackerInfo {
                    creature: attacker,
                    target: AttackTarget::Player(B),
                });
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::CombatDamage);
                g.combat = Some(combat.clone());
                let events = ironsmith::execute_combat_damage_step(g, &combat, false);
                let mut q = TriggerQueue::new();
                ironsmith::game_loop::queue_combat_damage_triggers(g, &events, &mut q);
                put_triggers_on_stack_with_dm(g, &mut q, &mut dm).unwrap();
            }
            _ => unreachable!(),
        }
        assert_eq!(g.stack.len(), 1);
        finish(g, &mut dm);
        assert!(!g.battlefield.contains(&x));
        let a = g.player(A).unwrap();
        match c.id {
            7641 | 68598 => {
                let Target::Object(id) = target else {
                    unreachable!()
                };
                assert_eq!(g.damage_on(id), p as u32);
            }
            17263 | 17285 => assert_eq!((a.life, a.hand.len()), (20 + p, p as usize)),
            17897 => assert_eq!(a.life, 20 + t),
            23193 => assert_eq!(tokens(g).len(), t as usize),
            24660 | 66994 => assert_eq!(a.hand.len(), p as usize),
            28754 => assert_eq!((a.life, a.hand.len()), (20 - t, p as usize)),
            30221 | 64353 | 76801 => {
                assert_eq!(
                    g.player(B).unwrap().life,
                    20 - p * if c.id == 64353 && high { 2 } else { 1 }
                );
                if c.id == 76801 {
                    assert_eq!(tokens(g).len(), 3);
                }
            }
            53814 => assert_eq!(g.counter_count(s, PLUS), p as u32),
            _ => unreachable!(),
        }
    }
}
fn removal(c: &Case) {
    for high in [false, true] {
        let g = &mut game();
        if c.id == 74 {
            let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            let y = g.create_object_from_definition(&body(7, 7).build(), B, Zone::Battlefield);
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareBlockers);
            let mut combat = CombatState::default();
            combat.attackers.push(AttackerInfo {
                creature: x,
                target: AttackTarget::Player(B),
            });
            ironsmith::combat_state::declare_blockers(g, &mut combat, vec![(y, x)]).unwrap();
            g.combat = Some(combat.clone());
            g.turn.step = Some(Step::CombatDamage);
            let events = ironsmith::execute_combat_damage_step(g, &combat, true);
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::queue_combat_damage_triggers(g, &events, &mut q);
            assert_eq!(g.damage_on(y), 3);
            let v = if high { -4 } else { -5 };
            change(
                g,
                y,
                Modification::ModifyPowerToughness {
                    power: v,
                    toughness: v,
                },
            );
            let mut dm = Pay {
                victim: y,
                target: Target::Player(B),
            };
            die(g, &mut dm);
            finish(g, &mut dm);
            assert_eq!(g.player(A).unwrap().life, 27 + v);
            continue;
        }
        let x = witness(g, B);
        let mut dm = Pay {
            victim: x,
            target: Target::Object(x),
        };
        if c.id == 39922 {
            let src = g.create_object_from_definition(&c.def, A, Zone::Hand);
            etb(g, src, &mut dm);
        } else {
            if c.id == 12707 {
                let mut combat = CombatState::default();
                combat.attackers.push(AttackerInfo {
                    creature: x,
                    target: AttackTarget::Player(A),
                });
                g.combat = Some(combat);
                g.turn.active_player = B;
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
            }
            let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let mut e = StackEntry::new(s, A).with_targets(vec![Target::Object(x)]);
            if c.id == 47292 {
                e = e.with_chosen_modes(Some(vec![1]));
            }
            g.push_to_stack(e);
        }
        add(g, x, if high { 3 } else { 1 });
        let p = g.calculated_power(x).unwrap();
        let t = g.calculated_toughness(x).unwrap();
        finish(g, &mut dm);
        assert!(!g.battlefield.contains(&x));
        match c.id {
            39922 => assert_eq!(g.player(B).unwrap().life, 20 + p),
            12707 => assert_eq!(g.player(B).unwrap().life, 20 + t),
            _ => assert_eq!(g.player(A).unwrap().life, 20 - t),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "spell" | "emerge" => payment(c),
        "amount" => amount(c),
        "self" | "equipment" => self_cost(c),
        "type" => types(c),
        "mv" => mana(c),
        "death" => death(c),
        "choice" => choice(c),
        "etb" | "step" | "attack" | "hit" => trigger(c),
        "change" => removal(c),
        _ => unreachable!(),
    }
}
