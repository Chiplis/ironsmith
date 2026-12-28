//! Compare legal declaration sets before and after adding combat costs or restrictions.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget as At, AttackerDeclaration, CombatState, DecisionMaker, StackEntry,
    StaticAbility as S, Step, Target, TriggerQueue, Until,
    combat_state::{declare_blockers, get_blockers, is_attacking, is_blocked},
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
fn attack(g: &mut GameState, pairs: &[(ObjectId, At)]) -> Result<TriggerQueue, String> {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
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
fn block(g: &mut GameState, ds: &[(ObjectId, ObjectId)]) -> TriggerQueue {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut combat = g.combat.take().unwrap();
    let ds = ds
        .iter()
        .map(|&(b, x)| BlockerDeclaration {
            blocker: b,
            blocking: x,
        })
        .collect::<Vec<_>>();
    let mut q = TriggerQueue::new();
    apply_multiplayer_blocker_declarations(g, &mut combat, &mut q, &ds).unwrap();
    assert!(combat.block_declaration_complete);
    g.combat = Some(combat);
    q
}
use super::myriad::{act, fund};
use ironsmith::{CardType as T, Effect, LegalAction, SelectObjectsContext, Subtype};
fn attach(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    g.refresh_continuous_state().unwrap();
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn power(g: &GameState, x: ObjectId) -> i32 {
    g.current_power(x).unwrap()
}
fn drain(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn last(g: &mut GameState, s: ObjectId, ts: Vec<Target>) {
    let n = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a.kind, AbilityKind::Activated(_)))
        .count();
    stage(g, s, true, n - 1, ts);
}
fn damage(g: &mut GameState) -> TriggerQueue {
    g.turn.step = Some(Step::CombatDamage);
    let co = g.combat.clone().unwrap();
    let ev = ironsmith::execute_combat_damage_step(g, &co, false);
    let mut q = TriggerQueue::new();
    ironsmith::queue_combat_damage_triggers(g, &ev, &mut q);
    q
}
fn blocked(g: &GameState, b: ObjectId, x: ObjectId) {
    let co = g.combat.as_ref().unwrap();
    assert!(is_attacking(co, x) && is_blocked(co, x));
    assert!(get_blockers(co, x).contains(&b));
}
fn team(c: &Case) {
    let mut g = table(true);
    let a = body(&mut g, A);
    let b = body(&mut g, B);
    let s = if matches!(c.id, 51091 | 18747) {
        g.create_object_from_definition(&c.def, C, Zone::Hand)
    } else {
        place(
            &mut g,
            if matches!(c.id, 4647 | 21244 | 30523 | 63034) {
                A
            } else {
                C
            },
            &c.def,
        )
    };
    match c.id {
        12309 | 26537 | 37453 | 46775 | 50439 | 74187 => {
            let price = if c.id == 46775 { 1 } else { 2 };
            if c.id == 12309 {
                for n in ["Forest", "Plains"] {
                    place(&mut g, C, &named(n));
                }
            }
            if c.id == 74187 {
                let e = entry(&g, s, true, 0, vec![]).with_x(2);
                g.push_to_stack(e);
                resolve(&mut g, true);
            }
            for target in [C, D] {
                let dst = if c.id == 46775 {
                    At::Planeswalker(pw(&mut g, target))
                } else {
                    At::Player(target)
                };
                let charged = target == C || c.id == 74187;
                let ds = [(a, dst)];
                assert_eq!(attack(&mut g.clone(), &ds).is_ok(), !charged);
                let mut h = g.clone();
                h.player_mut(A).unwrap().mana_pool.colorless = price;
                attack(&mut h, &ds).unwrap();
                assert_eq!(
                    h.player(A).unwrap().mana_pool.total(),
                    if charged { 0 } else { price as u32 }
                );
            }
        }
        4647 => {
            attach(&mut g, s, a);
            let z = body(&mut g, C);
            attack(&mut g, &[(a, At::Player(C))]).unwrap();
            for amt in [2, 3] {
                let mut h = g.clone();
                h.turn.step = Some(Step::DeclareBlockers);
                h.player_mut(C).unwrap().mana_pool.colorless = amt;
                let mut co = h.combat.take().unwrap();
                let res = apply_multiplayer_blocker_declarations(
                    &mut h,
                    &mut co,
                    &mut TriggerQueue::new(),
                    &[BlockerDeclaration {
                        blocker: z,
                        blocking: a,
                    }],
                );
                assert_eq!(res.is_ok(), amt == 3);
                if amt == 3 {
                    assert_eq!(h.player(C).unwrap().mana_pool.total(), 0);
                }
            }
        }
        21244 => {
            attach(&mut g, s, a);
            let d = (a, At::Player(C));
            attack(&mut g.clone(), &[d.clone()]).unwrap();
            assert!(attack(&mut g, &[d, (b, At::Player(D))]).is_err());
        }
        24546 => {
            for n in 1..=2 {
                let mut h = g.clone();
                let ds = [(a, At::Player(C)), (b, At::Player(D))];
                let q = attack(&mut h, &ds[..n]).unwrap();
                trig(&mut h, q, s, None, n - 1);
                if n == 2 {
                    resolve(&mut h, true);
                }
                assert_eq!(legal(&h, &[(s, a)]), n == 1);
            }
        }
        30523 => {
            let x = body(&mut g, C);
            let y = body(&mut g, D);
            let q = attack(&mut g, &[(s, At::Player(C))]).unwrap();
            struct Pick(ObjectId, ObjectId);
            impl DecisionMaker for Pick {
                fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
                    let legal = &c.requirements[0].legal_targets;
                    assert!(legal.contains(&Target::Object(self.0)));
                    assert!(!legal.contains(&Target::Object(self.1)));
                    vec![Target::Object(self.0)]
                }
            }
            let mut q = q;
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Pick(x, y)).unwrap();
            resolve(&mut g, true);
            assert_eq!(g.damage_on(x), 1);
        }
        51091 => {
            for n in ["Forest", "Plains"] {
                place(&mut g, C, &named(n));
            }
            for p in [C, D] {
                let mut h = g.clone();
                attack(&mut h, &[(a, At::Player(p))]).unwrap();
                h.turn.priority_player = Some(C);
                let cast = ironsmith::compute_legal_actions(&h, C)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==s));
                assert_eq!(cast, p == C);
            }
        }
        69941 => {
            assert!(attack(&mut g.clone(), &[(a, At::Player(C)), (b, At::Player(D))]).is_err());
            assert!(attack(&mut g.clone(), &[(a, At::Player(C))]).is_err());
            attack(&mut g, &[(a, At::Player(C)), (b, At::Player(C))]).unwrap();
        }
        18747 | 63034 => {
            let x = body(&mut g, A);
            for p in [C, D] {
                let mut h = g.clone();
                attack(&mut h, &[(a, At::Player(C)), (x, At::Player(p))]).unwrap();
                block(&mut h, &[]);
                if c.id == 18747 {
                    spell(&mut h, &c.def, C, vec![]);
                }
                let before = h.player(C).unwrap().life;
                let q = damage(&mut h);
                if c.id == 18747 {
                    assert_eq!(
                        h.player(C).unwrap().life,
                        before - if p == D { 3 } else { 0 }
                    );
                } else {
                    trig(&mut h, q, s, None, if p == C { 1 } else { 2 });
                }
            }
        }
        _ => unreachable!(),
    }
}
struct Sac(ObjectId, ObjectId);
impl DecisionMaker for Sac {
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if c.requirements[0]
            .legal_targets
            .contains(&Target::Object(self.1))
        {
            return vec![Target::Object(self.1)];
        }
        First.decide_targets(g, c)
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if c.candidates.iter().any(|x| x.legal && x.id == self.0) {
            return vec![self.0];
        }
        First.decide_objects(g, c)
    }
    fn decide_options(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectOptionsContext,
    ) -> Vec<usize> {
        if let Some(x) = c
            .options
            .iter()
            .find(|x| x.legal && x.object_id == Some(self.0))
        {
            return vec![x.index];
        }
        First.decide_options(g, c)
    }
}
fn sac(c: &Case) {
    if c.id == 53184 {
        let mut g = game();
        g.turn.active_player = B;
        let x = body(&mut g, B);
        let s = place(&mut g, A, &c.def);
        attack(&mut g, &[(x, At::Player(A))]).unwrap();
        block(&mut g, &[(s, x)]);
        blocked(&g, s, x);
        g.turn.priority_player = Some(A);
        fund(&mut g, "1g");
        let a = ironsmith::compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==s))
            .unwrap();
        act(&mut g, A, a, &mut First).unwrap();
        resolve(&mut g, true);
        assert!(!g.battlefield.contains(&s) && is_blocked(g.combat.as_ref().unwrap(), x));
        damage(&mut g);
        assert_eq!(g.damage_on(x), 0);
        assert_eq!(g.player(A).unwrap().life, 20);
    }

    for before in [true, false] {
        let mut g = game();
        let self_sac = matches!(c.id, 8639 | 53184);
        let x = if self_sac {
            place(&mut g, A, &c.def)
        } else {
            body(&mut g, A)
        };
        let s = if self_sac {
            x
        } else if matches!(c.id, 12252 | 38086) {
            g.create_object_from_definition(&c.def, A, Zone::Hand)
        } else {
            place(&mut g, A, &c.def)
        };
        let b = place(
            &mut g,
            B,
            &CardDefinitionBuilder::new(CardId::new(), "Guard")
                .card_types(vec![T::Creature])
                .power_toughness(PowerToughness::fixed(6, 8))
                .build(),
        );
        let target = body(&mut g, B);
        let n = power(&g, x);
        start(&mut g, &[x]);
        block(&mut g, &[(b, x)]);
        blocked(&g, b, x);
        if before {
            g.turn.priority_player = Some(A);
            fund(
                &mut g,
                match c.id {
                    53184 => "1g",
                    12252 => "r",
                    38086 => "3b",
                    _ => "",
                },
            );
            let a = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| match a {
                    LegalAction::CastSpell { spell_id, .. } => *spell_id == s,
                    LegalAction::ActivateAbility { source, .. } => *source == s,
                    _ => false,
                })
                .unwrap();
            act(&mut g, A, a, &mut Sac(x, target)).unwrap();
            assert!(!g.battlefield.contains(&x), "sacrificed during payment");
            resolve(&mut g, true);
            damage(&mut g);
            assert_eq!(g.damage_on(b), 0);
        } else {
            let mut r = ironsmith::TurnRunner::from_state_for_sync(
                ironsmith::TurnRunnerState::DeclareBlockersPriority,
            );
            let mut q = TriggerQueue::new();
            for _ in 0..4 {
                r.advance(&mut g, &mut q).unwrap();
            }
            assert!(matches!(
                r.state(),
                ironsmith::TurnRunnerState::CombatDamageRegularPriority
            ));
            assert_eq!(g.damage_on(b), n as u32);
            assert!(!g.battlefield.contains(&x));
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
        }
    }
}
fn limit(c: &Case) {
    let mut g = game();
    let s = place(&mut g, if c.id == 17718 { B } else { A }, &c.def);
    let x = if matches!(c.id, 7742 | 17718) {
        body(&mut g, A)
    } else {
        s
    };
    let mut remove = None;
    let counter = if c.id == 22514 {
        CounterType::Named("judgment".into())
    } else {
        CounterType::PlusOnePlusOne
    };
    if c.id == 7742 {
        change(&mut g, x, Modification::AddSubtypes(vec![Subtype::Human]));
        attach(&mut g, s, x);
        assert_eq!(power(&g, x), 5);
    }
    if c.id == 39969 {
        g.create_object_from_definition(&unit(), B, Zone::Hand);
    }
    if !matches!(c.id, 7742 | 17718 | 39969 | 60137) {
        assert!(
            attack(&mut g.clone(), &[(x, At::Player(B))]).is_err(),
            "initial restriction"
        );
    }
    match c.id {
        8688 => {
            let t = body(&mut g, A);
            g.add_counters(t, CounterType::PlusOnePlusOne, 1).unwrap();
            remove = Some(t);
        }
        11177 => {
            for _ in 0..2 {
                let t = body(&mut g, A);
                change(&mut g, t, Modification::AddSubtypes(vec![Subtype::Wolf]));
                remove = Some(t);
            }
        }
        22514 | 36086 | 67974 => {
            g.add_counters(x, counter.clone(), 3).unwrap();
        }
        24541 => {
            let t = place(&mut g, A, &named("Silverblade Paladin"));
            g.set_soulbond_pair(t, x);
            remove = Some(t);
        }
        34840 => remove = Some(body(&mut g, A)),
        36617 => {
            for i in 0..7 {
                remove = Some(g.create_object_from_definition(
                    &unit(),
                    if i % 2 == 0 { A } else { B },
                    Zone::Exile,
                ));
            }
        }
        45838 | 49104 => {
            let t = place(
                &mut g,
                A,
                &named(if c.id == 45838 {
                    "Bonesplitter"
                } else {
                    "Holy Strength"
                }),
            );
            attach(&mut g, t, x);
            remove = Some(t);
        }
        49443 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Lesson")
                .card_types(vec![T::Sorcery])
                .subtypes(vec![Subtype::Lesson])
                .build();
            remove = Some(g.create_object_from_definition(&d, A, Zone::Graveyard));
        }
        _ => {}
    }
    let mut xs = vec![x];
    if c.id == 34840 {
        xs.push(remove.unwrap());
    }
    g.refresh_continuous_state().unwrap();
    if c.id == 8688 {
        assert!(power(&g, remove.unwrap()) >= 4);
    }
    if c.id == 36086 {
        assert!(power(&g, x) >= 5);
    }
    start(&mut g, &xs);
    match c.id {
        7742 => {
            change(
                &mut g,
                x,
                Modification::RemoveSubtypes(vec![Subtype::Human]),
            );
            assert_eq!(power(&g, x), 3);
        }
        17718 => attach(&mut g, s, x),
        22514 | 36086 | 67974 => {
            g.remove_counters(x, counter, 3, None, None).unwrap();
        }
        39969 | 60137 => {
            g.create_object_from_definition(&unit(), A, Zone::Hand);
        }
        _ => {
            g.move_object_by_effect(
                remove.unwrap(),
                if c.id == 36617 {
                    Zone::Hand
                } else {
                    Zone::Exile
                },
            )
            .unwrap();
        }
    }
    g.refresh_continuous_state().unwrap();
    assert!(is_attacking(g.combat.as_ref().unwrap(), x));
    let mut h = g.clone();
    h.combat = None;
    h.untap(x);
    assert!(
        attack(&mut h, &[(x, At::Player(B))]).is_err(),
        "restriction restored"
    );
    block(&mut g, &[]);
    let n = power(&g, x);
    damage(&mut g);
    assert_eq!(g.player(B).unwrap().life, 20 - n);
}
fn current_block_illegal(g: &GameState, b: ObjectId, x: ObjectId) {
    let mut h = g.clone();
    let co = h.combat.as_mut().unwrap();
    co.blockers.clear();
    co.blocked_attackers.clear();
    co.block_declaration_complete = false;
    h.refresh_continuous_state().unwrap();
    assert!(!legal(&h, &[(b, x)]), "a fresh block would now be illegal");
}
fn evasion(c: &Case) {
    let mut g = game();
    let s = if c.id == 76489 {
        g.new_object_id()
    } else {
        place(&mut g, if c.id == 60209 { B } else { A }, &c.def)
    };
    let x = if matches!(
        c.id,
        31693 | 35203 | 42204 | 54023 | 59231 | 60209 | 65871 | 76489 | 76716
    ) {
        body(&mut g, A)
    } else {
        s
    };
    let b = body(&mut g, B);
    if c.id == 35203 {
        attach(&mut g, s, x);
    }
    if c.id == 64319 {
        change(
            &mut g,
            b,
            Modification::SetColors(ironsmith::ColorSet::BLACK),
        );
        stage(&mut g, s, false, 0, vec![]);
    }
    if c.id == 72076 {
        g.create_object_from_definition(&unit(), A, Zone::Library);
    }
    start(&mut g, &[x]);
    assert!(legal(&g, &[(b, x)]));
    block(&mut g, &[(b, x)]);
    blocked(&g, b, x);
    match c.id {
        9025 => {
            g.create_token_object_from_definition(&unit(), A, Zone::Battlefield);
            let filter = ironsmith::ObjectFilter::creature().token();
            g.push_to_stack(StackEntry::ability(
                s,
                A,
                vec![Effect::sacrifice(filter, 1)],
            ));
            resolve(&mut g, true);
            let q = drain(&mut g);
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
            assert!(g.object_has_ability(s, &S::flying()));
        }
        16900 | 20143 | 27115 | 45446 | 47362 | 55621 => stage(&mut g, s, false, 0, vec![]),
        21401 => {
            g.push_to_stack(StackEntry::ability(s, A, vec![Effect::lose_life(1)]));
            resolve(&mut g, true);
        }
        26534 => last(&mut g, s, vec![]),
        54023 => {
            g.push_to_stack(StackEntry::ability(
                s,
                A,
                vec![Effect::put_counters(
                    CounterType::PlusOnePlusOne,
                    1,
                    ironsmith::ChooseSpec::SpecificObject(x),
                )],
            ));
            resolve(&mut g, true);
            let q = drain(&mut g);
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
        }
        31693 | 76716 => stage(&mut g, s, false, 0, vec![Target::Object(x)]),
        35203 => {
            place(&mut g, A, &named("Raging Goblin"));
        }
        35587 => {
            for _ in 0..2 {
                g.create_object_from_definition(&unit(), A, Zone::Library);
            }
            g.push_to_stack(StackEntry::ability(s, A, vec![Effect::draw(2)]));
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().hand.len(), 2);
        }
        42204 | 60209 => last(&mut g, s, vec![Target::Object(x)]),
        45260 => {
            g.add_player_counters_with_source(B, CounterType::Rad, 1, Some(s), Some(A))
                .unwrap();
        }
        45410 | 53011 => {
            let d = if c.id == 45410 {
                named("Giant Growth")
            } else {
                named("Shimmer Myr")
            };
            let id = g.create_object_from_definition(&d, A, Zone::Hand);
            if c.id == 53011 {
                let ally = place(&mut g, A, &named("Shimmer Myr"));
                assert_ne!(id, ally);
            }
            fund(&mut g, if c.id == 45410 { "g" } else { "3" });
            g.turn.priority_player = Some(A);
            let a = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
                .unwrap();
            act(&mut g, A, a, &mut Choose(true, Some(b))).unwrap();
            resolve(&mut g, true);
        }
        59231 | 65871 => attach(&mut g, s, x),
        64319 => change(&mut g, x, Modification::SetColors(ironsmith::ColorSet::RED)),
        72076 => {
            g.create_object_from_definition(&named("Dark Ritual"), A, Zone::Library);
        }
        76489 => {
            let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(
                StackEntry::new(id, A)
                    .with_targets(vec![Target::Object(x)])
                    .with_chosen_modes(Some(vec![1])),
            );
            resolve(&mut g, true);
        }
        _ => unreachable!(),
    }
    g.refresh_continuous_state().unwrap();
    current_block_illegal(&g, b, x);
    blocked(&g, b, x);
    let nx = power(&g, x);
    let nb = power(&g, b);
    damage(&mut g);
    assert_eq!(g.damage_on(x), nb as u32);
    assert_eq!(g.damage_on(b), if c.id == 65871 { 0 } else { nx as u32 });
    assert_eq!(g.player(B).unwrap().life, 20);
}
fn prevent(c: &Case) {
    if c.id == 34720 {
        let mut g = game();
        let x = body(&mut g, A);
        let b = body(&mut g, B);
        let banner = place(&mut g, B, &c.def);
        grant(&mut g, x, S::flanking());
        start(&mut g, &[x]);
        let q = block(&mut g, &[(b, x)]);
        trig(&mut g, q, x, None, 1);
        last(&mut g, banner, vec![Target::Object(b)]);
        resolve(&mut g, true);
        assert_eq!(power(&g, b), 2);
    }

    let mut g = game();
    let s = if c.id == 47195 {
        g.new_object_id()
    } else {
        place(&mut g, A, &c.def)
    };
    let x = if c.id == 41213 { s } else { body(&mut g, A) };
    let b = body(&mut g, B);
    if c.id == 31457 {
        assert!(g.set_face_down(s));
    }
    start(&mut g, &[x]);
    block(&mut g, &[(b, x)]);
    blocked(&g, b, x);
    match c.id {
        3368 | 60249 => stage(&mut g, s, false, 0, vec![Target::Object(b)]),
        18644 => {
            let e = entry(&g, s, true, 0, vec![]).with_x(0);
            g.push_to_stack(e);
            resolve(&mut g, true);
        }
        29423 => {
            g.create_object_from_definition(&unit(), B, Zone::Library);
            last(&mut g, s, vec![Target::Object(b)]);
        }
        31457 => {
            g.push_to_stack(StackEntry::ability(
                s,
                A,
                vec![Effect::new(ironsmith::effects::TurnFaceUpEffect::new(
                    ironsmith::ChooseSpec::Source,
                ))],
            ));
            resolve(&mut g, true);
            assert!(!g.is_face_down(s));
            let q = drain(&mut g);
            trig(&mut g, q, s, Some(b), 1);
            resolve(&mut g, true);
        }
        34720 => {
            last(&mut g, s, vec![Target::Object(x)]);
            assert!(drain(&mut g).entries.is_empty());
            assert_eq!(power(&g, b), 3);
        }
        39664 => {
            let e = entry(&g, s, true, 0, vec![Target::Object(b)]).with_chosen_modes(Some(vec![1]));
            g.push_to_stack(e);
            resolve(&mut g, true);
        }
        41213 => {
            last(&mut g, s, vec![Target::Object(b)]);
            assert!(g.is_tapped(b));
        }
        47195 => {
            let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let mut paid = ironsmith::OptionalCostsPaid::from_costs(&c.def.optional_costs);
            paid.pay_times(0, 1);
            g.object_mut(id).unwrap().optional_costs_paid = paid.clone();
            g.push_to_stack(
                StackEntry::new(id, A)
                    .with_optional_costs_paid(paid)
                    .with_targets(vec![Target::Player(B)]),
            );
            resolve(&mut g, true);
            let mut h = g.clone();
            h.combat = None;
            h.untap(x);
            assert!(attack(&mut h, &[(x, At::Player(B))]).is_err());
        }
        62927 => stage(&mut g, s, false, 0, vec![]),
        _ => unreachable!(),
    }
    if !matches!(c.id, 34720 | 47195) {
        current_block_illegal(&g, b, x);
    }
    blocked(&g, b, x);
    if c.id == 41213 {
        let co = g.combat.clone().unwrap();
        ironsmith::execute_combat_damage_step(&mut g, &co, true);
    }
    let n = power(&g, x);
    damage(&mut g);
    assert_eq!(g.damage_on(b), n as u32);
    assert_eq!(g.damage_on(x), 3);
}
fn remove(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let x = body(&mut g, A);
        let b = body(&mut g, B);
        let s = if c.id == 16904 {
            g.new_object_id()
        } else {
            place(&mut g, B, if c.id == 66468 { &c.faces[1] } else { &c.def })
        };
        if c.id == 37833 && alt {
            grant(&mut g, x, S::trample());
        }
        start(&mut g, &[x]);
        block(&mut g, &[(b, x)]);
        if c.id == 16904 {
            if alt {
                damage(&mut g);
            }
            spell(&mut g, &c.def, B, vec![Target::Object(x)]);
            assert_eq!(g.exile.len(), 1);
            if !alt {
                damage(&mut g);
            }
            assert_eq!(g.damage_on(b), if alt { 3 } else { 0 });
            continue;
        }
        let target = if c.id == 37833 || c.id == 31304 && alt {
            b
        } else {
            x
        };
        if c.id == 31304 {
            stage(&mut g, s, false, 0, vec![Target::Object(target)]);
        } else {
            last(&mut g, s, vec![Target::Object(target)]);
        }
        let co = g.combat.as_ref().unwrap();
        if target == x {
            assert!(!is_attacking(co, x));
            assert!(g.creature_attacked_this_turn(x));
            assert_eq!(g.is_tapped(x), c.id != 66468);
        } else {
            assert!(is_blocked(co, x) && get_blockers(co, x).is_empty());
        }
        if c.id == 31304 {
            g.combat = None;
            g.untap(x);
            start(&mut g, &[x]);
            block(&mut g, &[(b, x)]);
            blocked(&g, b, x);
        } else {
            damage(&mut g);
            assert_eq!(
                g.player(B).unwrap().life,
                if c.id == 37833 && alt { 17 } else { 20 }
            );
        }
    }
}
fn tap(c: &Case) {
    for alt in [false, true] {
        if alt && c.id != 43927 {
            break;
        }
        let mut g = game();
        let s = place(
            &mut g,
            if c.id == 32084 { B } else { A },
            if c.id == 49400 { &c.faces[1] } else { &c.def },
        );
        let x = if matches!(c.id, 30860 | 32084 | 34584 | 49400) {
            body(&mut g, A)
        } else {
            s
        };
        let ally = body(&mut g, A);
        let b = place(
            &mut g,
            B,
            &CardDefinitionBuilder::new(CardId::new(), "Guard")
                .card_types(vec![T::Creature])
                .power_toughness(PowerToughness::fixed(2, 12))
                .build(),
        );
        let mut xs = vec![x];
        let mut t = b;
        match c.id {
            30860 => attach(&mut g, s, x),
            32084 => grant(&mut g, x, S::vigilance()),
            38072 => {
                g.add_counters(s, CounterType::Oil, 2).unwrap();
            }
            38281 => {
                xs.push(ally);
                grant(&mut g, x, S::vigilance());
                grant(&mut g, ally, S::vigilance());
            }
            43927 => {
                t = g.create_object_from_definition(
                    &named("Forest"),
                    A,
                    if alt { Zone::Battlefield } else { Zone::Hand },
                );
            }
            _ => {}
        }
        let q = start(&mut g, &xs);
        let tapped = matches!(c.id, 25249 | 32084 | 38281 | 43927 | 62561);
        assert_eq!(g.is_tapped(x), !tapped);
        match c.id {
            30860 | 38072 | 38281 | 49400 => {
                trig(&mut g, q, s, None, 1);
                struct Select(bool);
                impl DecisionMaker for Select {
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        self.0 && c.can_accept
                    }
                    fn decide_objects(
                        &mut self,
                        g: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        if self.0 {
                            c.candidates
                                .iter()
                                .filter(|o| {
                                    o.legal
                                        && g.combat
                                            .as_ref()
                                            .is_some_and(|co| is_attacking(co, o.id))
                                })
                                .map(|o| o.id)
                                .collect()
                        } else {
                            vec![]
                        }
                    }
                }
                resolve_stack_entry_with(&mut g, &mut Select(c.id != 49400))
                    .unwrap()
                    .expect_complete();
                if c.id == 38281 {
                    assert!(g.is_tapped(ally) && is_attacking(g.combat.as_ref().unwrap(), ally));
                }
            }
            32084 | 34584 => last(&mut g, s, vec![Target::Object(x)]),
            _ => {
                if c.id == 62561 {
                    block(&mut g, &[(b, x)]);
                }
                g.turn.priority_player = Some(A);
                fund(
                    &mut g,
                    match c.id {
                        22835 => "2",
                        25249 => "1",
                        25525 => "2u",
                        43927 => "",
                        62561 => "1w",
                        _ => unreachable!(),
                    },
                );
                let a = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==s))
                    .nth(usize::from(alt))
                    .expect("ability while attacking");
                act(&mut g, A, a, &mut Choose(true, Some(t))).unwrap();
                resolve(&mut g, true);
            }
        }
        assert_eq!(g.is_tapped(x), tapped);
        assert!(is_attacking(g.combat.as_ref().unwrap(), x));
        if c.id == 62561 {
            let n = g.damage_on(b);
            assert!(n > 0 && n < 12);
            let p = power(&g, x);
            damage(&mut g);
            assert_eq!(g.damage_on(b), n + p as u32);
            assert_eq!(g.damage_on(x), 2);
        } else {
            block(&mut g, &[]);
            let n = xs.iter().map(|&id| power(&g, id)).sum::<i32>();
            damage(&mut g);
            assert_eq!(
                g.player(B).unwrap().life,
                if c.id == 34584 { 20 } else { 20 - n }
            );
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "team" => team(c),
        "sac" => sac(c),
        "limit" => limit(c),
        "evasion" => evasion(c),
        "block" => prevent(c),
        "untap" => tap(c),
        "remove" => remove(c),
        _ => unreachable!(),
    }
}
