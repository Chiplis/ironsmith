//! Compare legal declaration sets before and after adding combat costs or restrictions.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget as At, AttackerDeclaration, CombatState, DecisionMaker, StackEntry,
    StaticAbility as S, Step, Target, TriggerQueue, Until,
    combat_state::{declare_blockers, is_attacking, is_blocking},
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::{BlockerDeclaration, SelectFirstDecisionMaker as First},
    decisions::context::{BooleanContext, TargetsContext},
    game_loop::{
        apply_attacker_declarations_with_dm, apply_multiplayer_blocker_declarations,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with,
    },
    object::AttachmentTarget,
};
const C: PlayerId = PlayerId(2);
const D: PlayerId = PlayerId(3);
fn table(team: bool) -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
    if team {
        g.enable_two_headed_giant(vec![vec![A, B], vec![C, D]])
            .unwrap();
    }
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 3;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn named(name: &str) -> CardDefinition {
    let route = name.to_ascii_lowercase().replace(",", "").replace(' ', "-");
    subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn place(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Zone::Battlefield);
    g.remove_summoning_sickness(x);
    x
}
fn unit() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(3, 4))
        .build()
}
fn body(g: &mut GameState, p: PlayerId) -> ObjectId {
    place(g, p, &unit())
}
fn pw(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Walker")
        .card_types(vec![CardType::Planeswalker])
        .loyalty(8)
        .build();
    let x = place(g, p, &d);
    g.add_counters(x, CounterType::Loyalty, 8).unwrap();
    x
}
fn grant(g: &mut GameState, x: ObjectId, s: S) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(
            src,
            A,
            EffectTarget::Specific(x),
            Modification::AddAbility(s),
        )
        .until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
struct Choose(bool, Option<ObjectId>);
impl DecisionMaker for Choose {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 && c.can_accept
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(t) = self.1 {
            assert!(c.requirements[0].legal_targets.contains(&Target::Object(t)));
            vec![Target::Object(t)]
        } else {
            First.decide_targets(g, c)
        }
    }
}
fn resolve(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(g, &mut Choose(yes, None))
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn entry(g: &GameState, s: ObjectId, activated: bool, n: usize, ts: Vec<Target>) -> StackEntry {
    let (i, es) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(a) if activated => Some((i, a.effects)),
            AbilityKind::Triggered(a) if !activated => Some((i, a.effects)),
            _ => None,
        })
        .nth(n)
        .expect("printed ability");
    let obj = g.object(s).unwrap();
    StackEntry::ability(s, g.current_controller(s).unwrap(), es)
        .with_ability_index(i)
        .with_source_info(obj.stable_id, obj.name.to_string())
        .with_targets(ts)
}
fn stage(g: &mut GameState, s: ObjectId, act: bool, n: usize, ts: Vec<Target>) {
    let e = entry(g, s, act, n, ts);
    g.push_to_stack(e);
    resolve(g, true);
}
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) {
    let s = g.create_object_from_definition(d, p, Zone::Stack);
    g.push_to_stack(StackEntry::new(s, p).with_targets(ts));
    resolve(g, true)
}
fn cadence(g: &mut GameState, s: ObjectId) {
    let e = entry(g, s, true, 0, vec![]).with_x(1);
    g.push_to_stack(e);
    resolve(g, true)
}
fn attack(g: &mut GameState, pairs: &[(ObjectId, At)]) -> Result<TriggerQueue, String> {
    if g.turn.step != Some(Step::BeginCombat) {
        g.mark_combat_phase_started();
    }
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.refresh_continuous_state().unwrap();
    let mut co = CombatState::default();
    let mut q = TriggerQueue::new();
    let ds = pairs
        .iter()
        .map(|(x, t)| AttackerDeclaration {
            creature: *x,
            target: t.clone(),
        })
        .collect::<Vec<_>>();
    apply_attacker_declarations_with_dm(g, &mut co, &mut q, &ds, &mut Choose(true, None))
        .map_err(|e| format!("{e:?}"))?;
    g.combat = Some(co);
    g.refresh_continuous_state().unwrap();
    Ok(q)
}
fn start(g: &mut GameState, xs: &[ObjectId]) -> TriggerQueue {
    attack(
        g,
        &xs.iter().map(|&x| (x, At::Player(B))).collect::<Vec<_>>(),
    )
    .unwrap()
}
fn trig(g: &mut GameState, mut q: TriggerQueue, s: ObjectId, t: Option<ObjectId>, n: usize) {
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(g, &mut q, &mut Choose(true, t)).unwrap();
    assert_eq!(g.stack.len(), n);
}
fn legal(g: &GameState, ds: &[(ObjectId, ObjectId)]) -> bool {
    let mut h = g.clone();
    h.turn.step = Some(Step::DeclareBlockers);
    let mut co = h.combat.take().unwrap();
    h.combat = Some(co.clone());
    declare_blockers(&h, &mut co, ds.to_vec()).is_ok()
}
fn exempt(g: &GameState, b: ObjectId) {
    let mut h = g.clone();
    h.tap(b);
    assert!(legal(&h, &[]), "tapped blocker exempt");
    let mut h = g.clone();
    grant(&mut h, b, S::cant_block());
    assert!(legal(&h, &[]), "prohibited blocker exempt");
    let mut h = g.clone();
    let s = place(&mut h, A, &named("War Cadence"));
    cadence(&mut h, s);
    h.player_mut(B).unwrap().mana_pool.colorless = 1;
    assert!(
        legal(&h, &[]),
        "defender need not pay War Cadence even when able"
    );
}
fn tax(c: &Case) {
    if matches!(c.id, 3228 | 4893 | 24701 | 59493) {
        let mut g = table(true);
        let s = place(&mut g, C, &c.def);
        let x = body(&mut g, A);
        let w = pw(&mut g, C);
        let v = pw(&mut g, D);
        if matches!(c.id, 24701 | 59493) {
            stage(&mut g, s, c.id == 59493, 0, vec![]);
        }
        for (target, charged) in [
            (At::Player(D), false),
            (At::Planeswalker(v), false),
            (At::Player(C), true),
            (At::Planeswalker(w), true),
        ] {
            let mut h = g.clone();
            if c.id == 59493 {
                let before = h.player(A).unwrap().life;
                attack(&mut h, &[(x, target)]).unwrap();
                assert_eq!(
                    h.player(A).unwrap().life,
                    before - if charged { 2 } else { 0 }
                );
            } else {
                let n = if c.id == 24701 { 2 } else { 1 };
                assert_eq!(attack(&mut h, &[(x, target.clone())]).is_ok(), !charged);
                let mut h = g.clone();
                h.player_mut(A).unwrap().mana_pool.colorless = n;
                attack(&mut h, &[(x, target)]).unwrap();
                assert_eq!(
                    h.player(A).unwrap().mana_pool.total(),
                    if charged { 0 } else { n as u32 }
                );
            }
        }
        return;
    }
    let mut g = game();
    match c.id {
        10411 | 21815 => {
            let x = place(&mut g, A, &c.def);
            place(&mut g, B, &named("Baird, Steward of Argive"));
            if c.id == 10411 {
                g.untap(x);
                let n = g
                    .current_abilities(x)
                    .unwrap()
                    .into_iter()
                    .filter(|a| matches!(a.kind, AbilityKind::Activated(_)))
                    .count();
                stage(&mut g, x, true, n - 1, vec![]);
                assert!(g.current_has_card_type(x, CardType::Creature));
                assert!(g.current_has_static_ability_id(
                    x,
                    ironsmith::static_abilities::StaticAbilityId::Vigilance
                ));
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                // The direct declaration helper assumes floating mana. Use
                // the turn runner to open the CR 508.1 mana ability window.
                use ironsmith::{TurnAction, TurnRunner, TurnRunnerState, decisions::context::DecisionContext};
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                g.mark_combat_phase_started();
                g.refresh_continuous_state().unwrap();
                let mut runner = TurnRunner::from_state_for_sync(TurnRunnerState::DeclareAttackersApply);
                let mut q = TriggerQueue::new();
                runner.respond_attackers(vec![AttackerDeclaration { creature: x, target: At::Player(B) }]);
                let TurnAction::Decision(DecisionContext::SelectOptions(menu)) =
                    runner.advance(&mut g, &mut q).unwrap() else { panic!("expected attack mana window") };
                assert!(!g.is_tapped(x));
                let option = menu.options.iter().find(|o| o.object_id == Some(x) && o.legal).unwrap();
                runner.respond_options(vec![option.index]);
                let mut progress = runner.advance(&mut g, &mut q).unwrap();
                if let TurnAction::Decision(DecisionContext::Colors(_)) = &progress {
                    runner.respond_colors(vec![ironsmith::color::Color::Blue]);
                    progress = runner.advance(&mut g, &mut q).unwrap();
                }
                if let TurnAction::Decision(DecisionContext::SelectOptions(menu)) = &progress {
                    let finish = menu.options.iter().find(|o| o.description.starts_with("Finish")).unwrap();
                    runner.respond_options(vec![finish.index]);
                    progress = runner.advance(&mut g, &mut q).unwrap();
                }
                assert!(matches!(progress, TurnAction::RunPriority), "{progress:?}");
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                assert!(g.is_tapped(x));
                assert!(is_attacking(runner.combat(), x));
            } else {
                for (land, mana) in [(false, true), (true, false), (true, true)] {
                    let mut h = g.clone();
                    if land {
                        let y = place(&mut h, A, &named("Forest"));
                        h.tap(y);
                    }
                    if mana {
                        h.player_mut(A).unwrap().mana_pool.colorless = 1;
                    }
                    assert_eq!(attack(&mut h, &[(x, At::Player(B))]).is_ok(), land && mana);
                    if land && mana {
                        assert_eq!(h.player(A).unwrap().graveyard.len(), 1);
                        assert_eq!(h.player(A).unwrap().mana_pool.total(), 0);
                    }
                }
            }
        }
        59492 => {
            let x = body(&mut g, A);
            grant(&mut g, x, S::must_attack());
            assert!(attack(&mut g.clone(), &[]).is_err());
            let s = place(&mut g, B, &c.def);
            stage(&mut g, s, true, 0, vec![]);
            start(&mut g.clone(), &[]);
            start(&mut g, &[x]);
            assert_eq!(g.player(A).unwrap().life, 18);
        }
        53896 => {
            let s = place(&mut g, B, &c.def);
            let w = pw(&mut g, B);
            let a = body(&mut g, A);
            let b = body(&mut g, A);
            assert!(g.player(A).unwrap().library.is_empty());
            let q = attack(&mut g, &[(a, At::Player(B)), (b, At::Planeswalker(w))]).unwrap();
            trig(&mut g, q, s, None, 2);
            resolve(&mut g, true);
            resolve(&mut g, true);
            assert!(
                is_attacking(g.combat.as_ref().unwrap(), a)
                    && is_attacking(g.combat.as_ref().unwrap(), b)
            );
        }
        74168 => {
            let s = place(&mut g, A, &c.def);
            let x = body(&mut g, A);
            let b = body(&mut g, B);
            start(&mut g, &[x]);
            let block = |h: &mut GameState| {
                h.turn.step = Some(Step::DeclareBlockers);
                let mut co = h.combat.take().unwrap();
                let r = apply_multiplayer_blocker_declarations(
                    h,
                    &mut co,
                    &mut TriggerQueue::new(),
                    &[BlockerDeclaration {
                        blocker: b,
                        blocking: x,
                    }],
                );
                h.combat = Some(co);
                r.is_ok()
            };
            let mut h = g.clone();
            cadence(&mut h, s);
            assert!(!block(&mut h), "unfunded early tax");
            assert!(block(&mut g));
            cadence(&mut g, s);
            assert!(is_blocking(g.combat.as_ref().unwrap(), b));
        }
        _ => unreachable!(),
    }
}
fn defending(c: &Case) {
    let mut g = table(false);
    let s = place(&mut g, A, &c.def);
    let w = pw(&mut g, B);
    if matches!(c.id, 8907 | 9527) {
        let mut ds = vec![
            (body(&mut g, A), At::Player(C)),
            (body(&mut g, A), At::Player(C)),
        ];
        if c.id == 8907 {
            ds.push((s, At::Player(B)))
        } else {
            ds.extend([
                (body(&mut g, A), At::Player(B)),
                (body(&mut g, A), At::Player(B)),
            ]);
        }
        let q = attack(&mut g, &ds).unwrap();
        trig(&mut g, q, s, None, ds.len());
        for _ in &ds {
            resolve(&mut g, true)
        }
        assert_eq!(
            [A, B, C, D].map(|p| g.player(p).unwrap().life),
            if c.id == 8907 {
                [23, 19, 18, 20]
            } else {
                [24, 18, 18, 20]
            }
        );
        return;
    }
    if matches!(c.id, 5079 | 5080) {
        let q = attack(
            &mut g,
            &[(
                s,
                if c.id == 5079 {
                    At::Planeswalker(w)
                } else {
                    At::Player(B)
                },
            )],
        )
        .unwrap();
        trig(&mut g, q, s, None, 1);
        resolve(&mut g, true);
        assert_eq!(g.exile.len(), 1);
        assert!(!g.battlefield.contains(&w));
        assert!(is_attacking(g.combat.as_ref().unwrap(), s));
        if c.id == 5079 {
            let b = body(&mut g, B);
            assert!(legal(&g, &[(b, s)]));
            let mut co = g.combat.clone().unwrap();
            declare_blockers(&g, &mut co, vec![]).unwrap();
            g.combat = Some(co.clone());
            let events = ironsmith::execute_combat_damage_step(&mut g, &co, false);
            assert!(events.is_empty());
            assert_eq!(g.player(B).unwrap().life, 20);
        }
        return;
    }
    let b = body(&mut g, B);
    let d = body(&mut g, C);
    if matches!(c.id, 11098 | 39989 | 60132) {
        if c.id == 60132 {
            place(&mut g, A, &named("Island"));
        }
        for p in [B, C] {
            let mut h = g.clone();
            match c.id {
                11098 => {
                    place(&mut h, p, &named("Forest"));
                }
                39989 => grant(&mut h, if p == B { b } else { d }, S::flying()),
                _ => {
                    place(&mut h, p, &named("Island"));
                }
            }
            let can = attack(&mut h, &[(s, At::Planeswalker(w))]).is_ok();
            if c.id == 11098 {
                assert!(can);
                assert_eq!(legal(&h, &[(b, s)]), p != B)
            } else {
                assert_eq!(can, p == B)
            }
        }
        return;
    }
    for target in [At::Planeswalker(w), At::Player(B)] {
        let mut h = g.clone();
        let top = if matches!(c.id, 27662 | 27663) {
            let def = if c.id == 27662 {
                named("Island")
            } else {
                unit()
            };
            h.create_object_from_definition(&named("Forest"), C, Zone::Library);
            Some(h.create_object_from_definition(&def, B, Zone::Library))
        } else {
            None
        };
        let q = attack(&mut h, &[(s, target)]).unwrap();
        trig(&mut h, q, s, None, 1);
        if c.id == 23519 {
            assert_eq!(h.stack.last().unwrap().targets, vec![Target::Object(b)]);
        }
        resolve(&mut h, true);
        match c.id {
            27662 | 27663 => {
                assert_eq!(h.player(C).unwrap().library.len(), 1);
                assert_eq!(h.player(B).unwrap().hand.len(), usize::from(c.id == 27662));
                if c.id == 27663 {
                    assert_eq!(h.player(B).unwrap().library.last().copied(), top);
                }
            }
            64558 => {
                assert_eq!(h.damage_on(b), 1);
                assert_eq!(h.damage_on(d), 0);
            }
            69226 | 23519 => assert!(h.is_tapped(b) && !h.is_tapped(d)),
            _ => unreachable!(),
        }
    }
}
fn battleshaper(g: &mut GameState, source: ObjectId, recipient: ObjectId) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::BeginCombat);
    g.mark_combat_phase_started();
    g.refresh_continuous_state().unwrap();
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    trig(g, q, source, Some(recipient), 1);
    let entry = g.stack.last().unwrap();
    assert_eq!(entry.targets, vec![Target::Object(recipient)]);
    assert_eq!(entry.target_assignments[0].range, 0..1);
    resolve(g, true);
}
fn forced(c: &Case) {
    let mut g = if c.id == 28949 { table(false) } else { game() };
    let x = match c.id {
        49372 => g.create_object_from_definition(&c.def, A, Zone::Battlefield),
        _ => g.create_object_from_definition(&unit(), A, Zone::Battlefield),
    };
    g.set_summoning_sick(x);
    match c.id {
        49372 => (),
        7975 => {
            let source = place(&mut g, B, &c.def);
            battleshaper(&mut g, source, x);
        }
        32433 => spell(&mut g, &c.def, B, vec![Target::Player(A)]),
        31912 => spell(&mut g, &c.faces[0], B, vec![Target::Object(x)]),
        28949 | 28950 => {
            let s = place(&mut g, B, &c.faces[1]);
            stage(&mut g, s, true, 0, vec![])
        }
        _ => {
            let s = place(&mut g, B, &c.def);
            stage(
                &mut g,
                s,
                false,
                usize::from(c.id == 66481),
                if matches!(c.id, 66481 | 50899) {
                    vec![]
                } else {
                    vec![Target::Object(x)]
                },
            )
        }
    }
    if c.id == 50899 {
        assert_eq!(g.battlefield.len(), 3);
    }
    attack(&mut g.clone(), &[]).expect("summoning sickness");
    g.remove_summoning_sickness(x);
    assert!(
        attack(&mut g.clone(), &[]).is_err(),
        "able creature must attack"
    );
    start(&mut g.clone(), &[x]);
    if c.id == 28949 {
        let w = pw(&mut g, C);
        attack(&mut g.clone(), &[(x, At::Player(C))]).unwrap();
        attack(&mut g, &[(x, At::Planeswalker(w))]).unwrap();
        return;
    }
    let mut h = g.clone();
    h.tap(x);
    attack(&mut h, &[]).expect("tapped");
    let mut h = g.clone();
    grant(&mut h, x, S::defender());
    attack(&mut h, &[]).expect("defender");
    place(&mut g, B, &named("Baird, Steward of Argive"));
    g.player_mut(A).unwrap().mana_pool.colorless = 1;
    attack(&mut g.clone(), &[]).expect("may decline an attack tax");
    start(&mut g, &[x]);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
}
fn require(c: &Case) {
    let mut g = game();
    let b = body(&mut g, B);
    let other = body(&mut g, A);
    let x = match c.id {
        27621 | 32896 => place(&mut g, A, &c.def),
        31134 => place(&mut g, A, &c.faces[1]),
        2632 | 27370 => {
            let s = place(&mut g, A, &c.def);
            let mut e = entry(&g, s, c.id == 2632, 0, vec![]);
            if c.id == 27370 {
                e.chosen_modes = Some(vec![0]);
            }
            g.push_to_stack(e);
            resolve(&mut g, true);
            s
        }
        49907 | 57869 => {
            let x = body(&mut g, A);
            let s = place(&mut g, A, &c.def);
            if c.id == 57869 {
                for _ in 0..7 {
                    g.create_object_from_definition(&unit(), A, Zone::Graveyard);
                }
            }
            assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
            x
        }
        19867 | 20370 | 36847 | 72536 => {
            let x = if matches!(c.id, 19867 | 72536) {
                place(&mut g, A, &named("Forest"))
            } else {
                body(&mut g, A)
            };
            spell(&mut g, &c.def, A, vec![Target::Object(x)]);
            x
        }
        _ => {
            let x = body(&mut g, A);
            let s = place(&mut g, A, &c.def);
            let ney = matches!(c.id, 45110..=45113);
            if ney {
                super::myriad::fund(&mut g, "2g");
            }
            stage(&mut g, s, false, usize::from(ney), vec![Target::Object(x)]);
            if matches!(c.id, 9011 | 27926) {
                stage(&mut g, s, false, 0, vec![Target::Object(other)]);
            }
            x
        }
    };
    if c.id == 45111 {
        grant(&mut g, x, S::menace());
    }
    start(&mut g, &[x, other]);
    if c.id == 45111 {
        assert!(legal(&g, &[]));
        let d = body(&mut g, B);
        assert!(!legal(&g, &[]));
        assert!(legal(&g, &[(b, x), (d, x)]));
        return;
    }
    assert!(!legal(&g, &[]), "must block when able");
    assert!(legal(&g, &[(b, x)]));
    exempt(&g, b);
    let d = body(&mut g, B);
    if matches!(c.id, 9011 | 27926) {
        assert!(!legal(&g, &[(b, x), (d, x)]));
        assert!(legal(&g, &[(b, x), (d, other)]));
    } else if c.id == 57869 {
        assert!(!legal(&g, &[(b, x)]));
        assert!(legal(&g, &[(b, x), (d, x)]));
    } else {
        assert!(legal(&g, &[(b, x)]) && legal(&g, &[(d, x)]));
        assert!(legal(&g, &[(b, x), (d, x)]) && legal(&g, &[(b, x), (d, other)]));
    }
}
fn block(c: &Case) {
    if c.id == 31912 {
        forced(c);
    }
    let mut g = table(false);
    let b = body(&mut g, B);
    let y = body(&mut g, A);
    let two = matches!(c.id, 39981 | 70183);
    let d = two.then(|| body(&mut g, B));
    let x = match c.id {
        4469 | 4470 | 32577 | 28316..=28319 => {
            let s = place(&mut g, A, &c.def);
            let x = if c.id >= 28316 && c.id <= 28319 {
                let x = body(&mut g, A);
                assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
                x
            } else {
                s
            };
            let q = start(&mut g, &[x, y]);
            trig(&mut g, q, s, Some(b), 1);
            if c.id == 28317 {
                g.move_object_by_effect(s, Zone::Graveyard).unwrap();
            }
            if c.id == 28318 {
                let mut h = g.clone();
                resolve(&mut h, false);
                assert!(legal(&h, &[]));
            }
            resolve(&mut g, true);
            x
        }
        26585..=26588 => {
            let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let key = g.object(id).unwrap().stable_id;
            g.push_to_stack(StackEntry::new(id, A));
            resolve(&mut g, true);
            let s = g.find_object_by_stable_id(key).unwrap();
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            trig(&mut g, q, s, Some(b), 1);
            if c.id == 26588 {
                let mut h = g.clone();
                resolve(&mut h, false);
                start(&mut h, &[s]);
                assert!(legal(&h, &[]));
            }
            resolve(&mut g, true);
            s
        }
        70182..=70186 | 39975 | 39976 | 39978 | 39981 | 40742 | 40743 => {
            let s = place(&mut g, A, &c.def);
            let act = matches!(c.id, 39975 | 39976 | 39978 | 39981 | 40742 | 40743);
            if matches!(c.id, 39975 | 39976 | 39978 | 39981) {
                body(&mut g, A);
            }
            let e = entry(&g, s, act, 0, vec![Target::Object(b)]);
            g.push_to_stack(e);
            if c.id == 70186 {
                let mut h = g.clone();
                resolve(&mut h, false);
                start(&mut h, &[s]);
                assert!(legal(&h, &[]));
            }
            resolve(&mut g, true);
            if let Some(d) = d {
                stage(&mut g, s, act, 0, vec![Target::Object(d)]);
            }
            s
        }
        _ => {
            let x = body(&mut g, A);
            let t = Target::Object(b);
            match c.id {
                23336 | 23339 | 23340 | 43462 | 43463 | 43464 => {
                    spell(&mut g, &c.def, A, vec![Target::Object(x), t])
                }
                31912 => spell(&mut g, &c.faces[0], A, vec![t]),
                7976 => {
                    let source = place(&mut g, A, &c.def);
                    battleshaper(&mut g, source, b);
                }
                40963 => spell(&mut g, &c.def, A, vec![t]),
                17801 => {
                    g.tap(b);
                    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
                    let targets = vec![Target::Player(B), t];
                    let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                        &g, c.def.spell_effect.as_ref().unwrap(), A, Some(id), None,
                    );
                    let mut entry = StackEntry::new(id, A);
                    entry.target_assignments = ironsmith::game_loop::build_target_assignments(&reqs, &targets, 0).unwrap();
                    g.push_to_stack(entry.with_targets(targets));
                    resolve(&mut g, true);
                    assert!(!g.is_tapped(b));
                }
                50610 => {
                    assert!(!g.is_tapped(b));
                    g.create_object_from_definition(&unit(), A, Zone::Library);
                    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
                    super::myriad::fund(&mut g, "1g");
                    let action=ironsmith::compute_legal_actions(&g,A).unwrap().into_iter().find(|a| matches!(a,ironsmith::LegalAction::CastSpell{spell_id,..}if *spell_id==id)).expect("Provoke may target an untapped creature");
                    super::myriad::act(&mut g, A, action, &mut Choose(true, Some(b))).unwrap();
                    assert_eq!(g.stack.last().unwrap().targets, vec![t]);
                    resolve(&mut g, true);
                    assert_eq!(g.player(A).unwrap().hand.len(), 1);
                }
                _ => {
                    let s = place(&mut g, A, &c.def);
                    stage(&mut g, s, matches!(c.id, 48314 | 48315), 0, vec![t]);
                }
            }
            x
        }
    };
    if matches!(c.id, 23336 | 26585 | 39975 | 70182) {
        let mut h = g.clone();
        start(&mut h, &[y]);
        assert!(legal(&h, &[]) && legal(&h, &[(b, y)]));
    }
    if g.combat.is_none() {
        start(&mut g, &[x, y]);
    }
    if c.id == 43463 {
        grant(&mut g, x, S::menace());
        assert!(legal(&g, &[]) && legal(&g, &[(b, y)]));
        let d = body(&mut g, B);
        assert!(!legal(&g, &[]));
        assert!(legal(&g, &[(b, x), (d, x)]));
        return;
    }
    assert!(!legal(&g, &[]), "able creature must block");
    if let Some(d) = d {
        assert!(!legal(&g, &[(b, x)]) && !legal(&g, &[(d, x)]));
        assert!(legal(&g, &[(b, x), (d, x)]));
        return;
    }
    let any = matches!(
        c.id,
        7976 | 14547 | 17801 | 31912 | 40963 | 48314 | 48315 | 50610 | 58454
    );
    assert!(legal(&g, &[(b, x)]));
    assert_eq!(legal(&g, &[(b, y)]), any);
    if !any {
        let mut h = g.clone();
        grant(&mut h, x, S::flying());
        assert!(
            legal(&h, &[]) && legal(&h, &[(b, y)]),
            "unable to block specified creature"
        );
        let mut h = g.clone();
        let d = body(&mut h, B);
        assert!(legal(&h, &[(b, x), (d, x)]));
    }
    if matches!(c.id, 7976 | 17801 | 23340 | 26587 | 28319 | 48315 | 70185) {
        let mut h = g.clone();
        // Compare against a declaration where neither creature attacks B.
        for a in &mut h.combat.as_mut().unwrap().attackers {
            a.target = At::Player(C);
        }
        h.refresh_continuous_state().unwrap();
        assert!(legal(&h, &[]));
    }
    if matches!(
        c.id,
        4470 | 7976
            | 14547
            | 17801
            | 23340
            | 26587
            | 28319
            | 31912
            | 32577
            | 39978
            | 40743
            | 40963
            | 43464
            | 48315
            | 58454
            | 70185
    ) {
        exempt(&g, b);
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "tax" => tax(c),
        "forced" => forced(c),
        "block" => block(c),
        "require" => require(c),
        "defending" => defending(c),
        _ => unreachable!(),
    }
}
