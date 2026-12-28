//! Compare legality at declaration with changes after attackers or blockers are locked in.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AttackTarget, AttackerDeclaration, CardType as T, CombatState, DecisionMaker, LegalAction,
    SelectObjectsContext, StackEntry, StaticAbility as S, Step, Subtype, Target, TriggerQueue,
    Until,
    combat_state::{
        declare_attackers, declare_blockers, get_blockers, is_attacking, is_blocked, is_blocking,
    },
    continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer},
    decision::{BlockerDeclaration, SelectFirstDecisionMaker as First},
    decisions::context::{SelectOptionsContext, TargetsContext},
    game_loop::{
        apply_attacker_declarations_with_dm, apply_blocker_declarations,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with,
    },
    object::AttachmentTarget,
};
const P: CounterType = CounterType::PlusOnePlusOne;
fn named(name: &str, route: &str) -> CardDefinition {
    subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn ready(g: &mut GameState, id: ObjectId) {
    g.untap(id);
    g.remove_summoning_sickness(id);
}
fn enter(g: &mut GameState, c: &Case, p: PlayerId) -> ObjectId {
    let x = g.create_object_from_definition(&c.def, p, Zone::Battlefield);
    ready(g, x);
    x
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let s = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(s, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn set(g: &mut GameState, x: ObjectId, n: i32) {
    change(
        g,
        x,
        Modification::SetPowerToughness {
            power: n.into(),
            toughness: n.into(),
            sublayer: PtSublayer::Setting,
        },
    );
}
fn start(g: &mut GameState, xs: &[ObjectId]) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    let mut combat = CombatState::default();
    for &x in xs {
        ready(g, x);
    }
    declare_attackers(
        g,
        &mut combat,
        xs.iter().map(|&x| (x, AttackTarget::Player(B))).collect(),
    )
    .unwrap();
    g.combat = Some(combat);
}
fn legal(g: &GameState, x: ObjectId, b: ObjectId) -> bool {
    let mut g = g.clone();
    g.turn.step = Some(Step::DeclareBlockers);
    declare_blockers(&g, &mut g.combat.clone().unwrap(), vec![(b, x)]).is_ok()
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
    apply_blocker_declarations(g, &mut combat, &mut q, &ds, B).unwrap();
    g.combat = Some(combat);
    q
}
fn remains(g: &GameState, x: ObjectId, b: ObjectId) {
    let co = g.combat.as_ref().unwrap();
    assert!(is_blocked(co, x) && is_blocking(co, b) && get_blockers(co, x).contains(&b));
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn stack(g: &mut GameState, q: &mut TriggerQueue) {
    put_triggers_on_stack_with_dm(g, q, &mut First).unwrap();
}
struct Pick(Vec<ObjectId>);
impl DecisionMaker for Pick {
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.0.is_empty() {
            First.decide_targets(g, c)
        } else {
            self.0.iter().copied().map(Target::Object).collect()
        }
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if let Some(&id) = self
            .0
            .iter()
            .find(|&&x| c.candidates.iter().any(|a| a.id == x && a.legal))
        {
            vec![id]
        } else {
            First.decide_objects(g, c)
        }
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(a) = c
            .options
            .iter()
            .find(|o| o.legal && o.object_id.is_some_and(|x| self.0.contains(&x)))
        {
            vec![a.index]
        } else {
            First.decide_options(g, c)
        }
    }
}
fn activate(g: &mut GameState, src: ObjectId, p: PlayerId, n: usize, targets: Vec<ObjectId>) {
    g.turn.priority_player = Some(p);
    let actions = ironsmith::compute_legal_actions(g, p).unwrap();
    let a = actions
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==src))
        .nth(n)
        .expect("legal activation");
    act(g, p, a, &mut Pick(targets.clone())).unwrap();
    let entry = g
        .stack
        .iter()
        .find(|e| e.object_id == src && e.is_ability && e.targets.len() == targets.len())
        .unwrap();
    for t in targets {
        assert!(entry.targets.contains(&Target::Object(t)));
    }
}
fn attack(g: &mut GameState, ds: &[(ObjectId, AttackTarget)]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.refresh_continuous_state().unwrap();
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    let ds = ds
        .iter()
        .map(|(x, t)| AttackerDeclaration {
            creature: *x,
            target: t.clone(),
        })
        .collect::<Vec<_>>();
    apply_attacker_declarations_with_dm(g, &mut combat, &mut q, &ds, &mut First).unwrap();
    g.combat = Some(combat);
    q
}
fn piece(g: &mut GameState, p: PlayerId, z: Zone, t: T, kind: Option<Subtype>) -> ObjectId {
    let mut d = CardDefinitionBuilder::new(CardId::new(), "Sample")
        .card_types(vec![t])
        .subtypes(kind.into_iter().collect());
    if t == T::Creature {
        d = d.power_toughness(PowerToughness::fixed(3, 3));
    }
    let x = g.create_object_from_definition(&d.build(), p, z);
    if z == Zone::Battlefield {
        ready(g, x);
    }
    x
}
fn body(g: &mut GameState, p: PlayerId) -> ObjectId {
    piece(g, p, Zone::Battlefield, T::Creature, None)
}
fn remove(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, Zone::Library).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn grant(g: &mut GameState, x: ObjectId, s: S) {
    change(g, x, Modification::AddAbility(s));
}
fn flight(g: &mut GameState, x: ObjectId, on: bool) {
    change(
        g,
        x,
        if on {
            Modification::AddAbility(S::flying())
        } else {
            Modification::RemoveAbility(S::flying())
        },
    );
    assert_eq!(flying(g, x), on);
}
fn flying(g: &GameState, x: ObjectId) -> bool {
    g.object_has_ability(x, &S::flying())
}
fn attach(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    g.refresh_continuous_state().unwrap();
}
fn can(g: &GameState, x: ObjectId) -> bool {
    let mut h = g.clone();
    h.turn.phase = Phase::Combat;
    h.turn.step = Some(Step::DeclareAttackers);
    h.refresh_continuous_state().unwrap();
    declare_attackers(
        &mut h,
        &mut CombatState::default(),
        vec![(x, AttackTarget::Player(B))],
    )
    .is_ok()
}
fn cast(g: &mut GameState, c: &Case, targets: Vec<ObjectId>) {
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let mut e =
        StackEntry::new(id, A).with_targets(targets.into_iter().map(Target::Object).collect());
    if matches!(c.id, 19293 | 31888 | 40306 | 75510 | 75511) {
        g.object_mut(id).unwrap().x_value = Some(2);
        e = e.with_x(2);
    }
    if matches!(c.id, 16778 | 29106) {
        e.chosen_modes = Some(vec![usize::from(c.id == 16778)]);
    }
    g.push_to_stack(e);
}
fn ground(c: &Case) {
    let mut g = game();
    let conditional = matches!(c.id, 12397 | 62378);
    let x = if conditional {
        g.create_object_from_definition(
            &named("Kargan Dragonrider", "kargan-dragonrider"),
            A,
            Zone::Battlefield,
        )
    } else {
        body(&mut g, A)
    };
    let blunt = matches!(c.id, 12396 | 40246 | 62383 | 59750 | 43821 | 51480);
    if !blunt && !conditional {
        flight(&mut g, x, true);
    }
    if c.id == 19276 {
        cast(&mut g, c, vec![x]);
        let src = g.stack.last().unwrap().object_id;
        g.object_mut(src).unwrap().ensure_aura_cast_spell_effect();
        resolve(&mut g);
        let mut q = TriggerQueue::new();
        ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        stack(&mut g, &mut q);
        resolve(&mut g);
        assert_eq!(g.damage_on(x), 2);
        assert!(!flying(&g, x));
        flight(&mut g, x, true);
        return;
    }
    let s = enter(&mut g, c, A);
    match c.id {
        43818 | 43821 | 51480 => {
            if c.id != 51480 {
                g.add_counters(s, CounterType::Loyalty, 2).unwrap();
            }
            activate(&mut g, s, A, 0, vec![x]);
            resolve(&mut g);
            assert_eq!(g.current_power(x), Some(if c.id == 51480 { 3 } else { 1 }));
        }
        28498 => {
            g.refresh_continuous_state().unwrap();
            let y = g.create_object_from_definition(
                &CardDefinitionBuilder::new(CardId::new(), "Late")
                    .card_types(vec![T::Creature])
                    .power_toughness(PowerToughness::fixed(2, 2))
                    .flying()
                    .build(),
                A,
                Zone::Battlefield,
            );
            assert!(!flying(&g, y));
        }
        _ => attach(&mut g, s, x),
    }
    assert!(!flying(&g, x));
    if conditional {
        let y = g.create_object_from_definition(
            &named("Kargan Dragonrider", "kargan-dragonrider"),
            A,
            Zone::Battlefield,
        );
        piece(
            &mut g,
            A,
            Zone::Battlefield,
            T::Creature,
            Some(Subtype::Dragon),
        );
        g.refresh_continuous_state().unwrap();
        assert!(flying(&g, y) && !flying(&g, x));
    } else if !blunt {
        flight(&mut g, x, true);
    } else if c.id == 59750 {
        assert!(!can(&g, x));
    } else if matches!(c.id, 12396 | 40246 | 62383) {
        assert!(g.current_power(x).unwrap() > 3);
    }
}
fn airborne(c: &Case) {
    let mut g = game();
    let a = body(&mut g, A);
    let s = if c.id == 35575 {
        a
    } else {
        enter(
            &mut g,
            c,
            if matches!(c.id, 11951 | 41104 | 56011 | 4325) {
                B
            } else {
                A
            },
        )
    };
    let b = body(&mut g, B);
    match c.id {
        11951 | 41104 | 16553 => {
            let y = body(&mut g, A);
            flight(&mut g, y, true);
            start(&mut g, &[a, y]);
            match c.id {
                11951 => {
                    assert!(legal(&g, y, s) && !legal(&g, a, s));
                    flight(&mut g, s, false);
                    assert!(!legal(&g, y, s) && !legal(&g, a, s));
                }
                41104 => {
                    g.tap(b);
                    assert!(legal(&g, a, b) && !legal(&g, y, b));
                    grant(&mut g, b, S::reach());
                    assert!(legal(&g, y, b));
                }
                _ => {
                    grant(&mut g, b, S::reach());
                    assert!(legal(&g, a, b) && legal(&g, y, b));
                    flight(&mut g, b, true);
                    assert!(!legal(&g, a, b) && legal(&g, y, b));
                }
            }
        }
        56011 | 63138 => {
            assert_eq!(can(&g, a), c.id == 56011);
            let y = body(&mut g, A);
            flight(&mut g, y, true);
            assert_eq!(can(&g, y), c.id == 63138);
            if c.id == 56011 {
                start(&mut g, &[a]);
                flight(&mut g, a, true);
                assert!(is_attacking(g.combat.as_ref().unwrap(), a));
            }
        }
        76895 => {
            start(&mut g, &[s]);
            assert!(legal(&g, s, b));
            flight(&mut g, s, true);
            assert!(!legal(&g, s, b));
        }
        4324 | 4325 | 60437 => {
            let p = if c.id == 4325 { B } else { A };
            for _ in 0..if c.id == 60437 { 1 } else { 2 } {
                piece(&mut g, p, Zone::Battlefield, T::Artifact, None);
            }
            let (x, y) = if p == B {
                flight(&mut g, a, true);
                (a, s)
            } else {
                (s, b)
            };
            start(&mut g, &[x]);
            assert_eq!(legal(&g, x, y), p == A);
            let z = piece(&mut g, p, Zone::Battlefield, T::Artifact, None);
            g.refresh_continuous_state().unwrap();
            assert_eq!(legal(&g, x, y), p == B);
            if p == A {
                remove(&mut g, z);
            }
            block(&mut g, &[(y, x)]);
            if p == B {
                remove(&mut g, z);
            } else {
                piece(&mut g, p, Zone::Battlefield, T::Artifact, None);
                g.refresh_continuous_state().unwrap();
            }
            assert!(!legal(&g, x, y));
            remains(&g, x, y);
        }
        _ => {
            let x = if matches!(c.id, 35979 | 46313 | 73552) {
                s
            } else {
                a
            };
            start(&mut g, &[x]);
            for late in [false, true] {
                let mut h = g.clone();
                if late {
                    block(&mut h, &[(b, x)]);
                }
                match c.id {
                    8134 => flight(&mut h, b, true),
                    10407 => attach(&mut h, s, x),
                    35575 => {
                        cast(&mut h, c, vec![x]);
                        resolve(&mut h);
                    }
                    35979 => {
                        piece(
                            &mut h,
                            A,
                            Zone::Battlefield,
                            T::Creature,
                            Some(Subtype::Dragon),
                        );
                    }
                    46313 | 73552 => {
                        h.add_counters(x, P, 4).unwrap();
                    }
                    62880 => {
                        set(&mut h, x, 2);
                        activate(&mut h, s, A, 0, vec![x]);
                        resolve(&mut h);
                    }
                    _ => unreachable!(),
                }
                h.refresh_continuous_state().unwrap();
                assert!(flying(&h, if c.id == 8134 { b } else { x }));
                if late {
                    remains(&h, x, b);
                } else {
                    assert!(!legal(&h, x, b));
                }
            }
        }
    }
}
fn vigilance(c: &Case) {
    let mut g = game();
    let s = enter(&mut g, c, A);
    let subtype = match c.id {
        9760 => Some(Subtype::Soldier),
        30606 => Some(Subtype::Warrior),
        48853 => Some(Subtype::Phyrexian),
        _ => None,
    };
    let a = piece(&mut g, A, Zone::Battlefield, T::Creature, subtype);
    let (x, enabler) = match c.id {
        3543 => (
            s,
            piece(&mut g, A, Zone::Battlefield, T::Land, Some(Subtype::Gate)),
        ),
        37077 => {
            for _ in 0..3 {
                piece(&mut g, A, Zone::Hand, T::Land, None);
            }
            (s, piece(&mut g, A, Zone::Hand, T::Land, None))
        }
        65964 => {
            g.add_counters(a, CounterType::MinusOneMinusOne, 1).unwrap();
            (s, a)
        }
        40107 | 27049 => {
            attach(&mut g, s, a);
            (a, s)
        }
        _ => (a, s),
    };
    g.refresh_continuous_state().unwrap();
    assert!(g.object_has_ability(x, &S::vigilance()));
    if c.id == 9760 {
        assert_eq!(g.current_power(x), Some(4));
    }
    let b = body(&mut g, B);
    start(&mut g, &[x]);
    assert!(!g.is_tapped(x));
    if c.id == 27049 {
        assert!(!legal(&g, x, b));
    }
    remove(&mut g, enabler);
    assert!(!g.object_has_ability(x, &S::vigilance()));
    assert!(!g.is_tapped(x) && is_attacking(g.combat.as_ref().unwrap(), x));
    if c.id == 27049 {
        assert!(legal(&g, x, b));
    }
}
fn threshold(c: &Case) {
    let mut g = game();
    let s = if c.id == 17647 {
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        g.set_summoning_sick(id);
        id
    } else {
        enter(&mut g, c, A)
    };
    if c.id == 72980 {
        g.add_counters(s, P, 5).unwrap();
        assert!(!can(&g, s) && !g.object_has_ability(s, &S::defender()));
        return;
    }
    let x = if matches!(c.id, 20908 | 74303 | 74304) {
        body(&mut g, A)
    } else {
        s
    };
    if c.id == 74304 {
        grant(&mut g, x, S::defender());
    }
    if matches!(c.id, 17647 | 30147) {
        for _ in 0..2 {
            piece(&mut g, A, Zone::Hand, T::Land, None);
        }
    }
    assert_eq!(can(&g, x), c.id == 74303);
    let mut deps = vec![];
    match c.id {
        8687 => set(&mut g, x, 4),
        74303 | 74304 => {
            attach(&mut g, s, x);
            assert_eq!(g.current_power(x), Some(5));
            assert_eq!(g.object_has_ability(x, &S::defender()), c.id == 74304);
            deps.push(s);
        }
        46453 => deps.push(piece(
            &mut g,
            A,
            Zone::Battlefield,
            T::Land,
            Some(Subtype::Gate),
        )),
        6911 => deps.push(piece(
            &mut g,
            A,
            Zone::Battlefield,
            T::Creature,
            Some(Subtype::Giant),
        )),
        18726 => {
            let y = body(&mut g, A);
            set(&mut g, y, 4);
            deps.push(y);
        }
        39990 => {
            let y = body(&mut g, B);
            flight(&mut g, y, true);
            deps.push(y);
        }
        26110 => {
            for t in [T::Creature, T::Artifact, T::Instant, T::Land] {
                deps.push(piece(&mut g, A, Zone::Graveyard, t, None));
            }
        }
        17647 | 30147 => {
            let h = g.player(A).unwrap().hand[0];
            remove(&mut g, h);
        }
        _ => {
            let (p, z, n) = match c.id {
                61719 => (A, Zone::Battlefield, 3),
                25559 => (A, Zone::Battlefield, 4),
                16725 => (A, Zone::Battlefield, 1),
                16141 => (A, Zone::Graveyard, 7),
                21970 => (B, Zone::Graveyard, 8),
                20908 => (A, Zone::Hand, 3),
                36387 => (A, Zone::Hand, 7),
                36616 => (A, Zone::Exile, 7),
                _ => unreachable!(),
            };
            for _ in 0..n {
                deps.push(piece(&mut g, p, z, T::Artifact, None));
            }
        }
    }
    assert!(can(&g, x));
    if matches!(c.id, 61719 | 8687) {
        assert!(g.object_has_ability(x, &S::defender()));
    }
    let b = body(&mut g, B);
    let mut q = CombatState::default();
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.refresh_continuous_state().unwrap();
    declare_attackers(&mut g, &mut q, vec![(x, AttackTarget::Player(B))]).unwrap();
    g.combat = Some(q);
    if c.id == 21970 {
        assert!(!legal(&g, x, b));
    }
    match c.id {
        8687 => set(&mut g, x, 3),
        17647 | 30147 => {
            piece(&mut g, A, Zone::Hand, T::Land, None);
        }
        _ => remove(&mut g, deps[0]),
    }
    g.refresh_continuous_state().unwrap();
    if c.id == 17647 {
        assert!(!g.object_has_ability(x, &S::haste()));
        assert!(!g.is_tapped(x));
    }
    if c.id == 21970 {
        assert!(legal(&g, x, b));
    }
    assert!(is_attacking(g.combat.as_ref().unwrap(), x));
}
fn blocked(c: &Case) {
    let mut g = game();
    let s = enter(&mut g, c, A);
    let x = if matches!(c.id, 31405 | 37521) {
        s
    } else {
        body(&mut g, A)
    };
    let b = body(&mut g, B);
    if c.id == 31405 {
        body(&mut g, A);
    }
    if c.id == 30358 {
        attach(&mut g, s, x);
    }
    if c.id == 26419 {
        fund(&mut g, "2g");
        activate(&mut g, s, A, 0, vec![x]);
        resolve(&mut g);
    }
    let mut ds = vec![(b, x)];
    if matches!(c.id, 5616 | 10655 | 24473) {
        ds.push((body(&mut g, B), x));
    }
    if c.id == 32448 {
        change(
            &mut g,
            b,
            Modification::SetPowerToughness {
                power: 3.into(),
                toughness: 4.into(),
                sublayer: PtSublayer::Setting,
            },
        );
    }
    if c.id == 32449 {
        fund(&mut g, "3");
        activate(&mut g, s, A, 0, vec![]);
        resolve(&mut g);
    }
    start(&mut g, &[x]);
    for late in [false, true] {
        let mut h = g.clone();
        h.turn.step = Some(Step::DeclareBlockers);
        if late {
            block(&mut h, &ds);
        }
        match c.id {
            5616 | 30637 => {
                h.add_counters(x, P, 1).unwrap();
            }
            10655 | 24473 => set(&mut h, x, 4),
            16378 | 58895 => set(&mut h, x, 2),
            26419 => set(&mut h, b, 2),
            30358 => set(&mut h, b, 4),
            31405 => {
                body(&mut h, B);
            }
            32448 => {
                fund(&mut h, "3");
                activate(&mut h, s, A, 0, vec![]);
                resolve(&mut h);
            }
            32449 => change(
                &mut h,
                b,
                Modification::SetPowerToughness {
                    power: 3.into(),
                    toughness: 4.into(),
                    sublayer: PtSublayer::Setting,
                },
            ),
            37521 => {
                for _ in 0..4 {
                    piece(&mut h, A, Zone::Battlefield, T::Land, Some(Subtype::Island));
                }
            }
            _ => unreachable!(),
        }
        h.refresh_continuous_state().unwrap();
        if late {
            for &(y, _) in &ds {
                remains(&h, x, y);
            }
        } else {
            assert!(declare_blockers(&h, &mut h.combat.clone().unwrap(), ds.clone()).is_err());
        }
    }
}
fn target(c: &Case) {
    let mut g = game();
    let x = body(&mut g, B);
    let s = g.create_object_from_definition(&c.def, A, Zone::Hand);
    fund(
        &mut g,
        match c.id {
            11828 => "1g",
            72344 => "u",
            49125 => "4g",
            _ => "2g",
        },
    );
    let legal = |g: &GameState| {
        ironsmith::compute_legal_actions(g, A)
            .unwrap()
            .into_iter()
            .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if spell_id==s))
    };
    assert_eq!(legal(&g), matches!(c.id, 11828 | 72344));
    flight(&mut g, x, true);
    assert!(legal(&g));
    if c.id == 11828 {
        let y = body(&mut g, B);
        cast(&mut g, c, vec![]);
        resolve(&mut g);
        assert!(!g.battlefield.contains(&x) && g.battlefield.contains(&y));
    }
    if c.id == 72344 {
        let spell = ironsmith::compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==s))
            .unwrap();
        act(&mut g, A, spell, &mut Pick(vec![x])).unwrap();
        resolve(&mut g);
        assert!(flying(&g, x) && !g.is_tapped(x));
    }
}
fn sweep(c: &Case) {
    let mut g = game();
    if matches!(c.id, 29851 | 56747) {
        let s = enter(&mut g, c, A);
        let a = body(&mut g, B);
        flight(&mut g, a, true);
        flight(&mut g, s, false);
        fund(&mut g, if c.id == 29851 { "2r" } else { "1r" });
        activate(&mut g, s, A, 0, vec![]);
        resolve(&mut g);
        assert_eq!(g.damage_on(s), if c.id == 29851 { 1 } else { 2 });
        assert_eq!(g.damage_on(a), 0);
        return;
    }
    let x = body(&mut g, A);
    let y = body(&mut g, B);
    let z = body(&mut g, B);
    flight(&mut g, y, true);
    if c.id == 40306 {
        grant(&mut g, y, S::hexproof());
    }
    let winter = matches!(c.id, 75510 | 75511);
    if c.id == 75511 {
        g.tap(x);
        g.tap(y);
    }
    cast(&mut g, c, if winter { vec![x, y] } else { vec![] });
    flight(&mut g, y, false);
    flight(&mut g, x, true);
    flight(&mut g, z, true);
    resolve(&mut g);
    let air = winter || c.id == 31888;
    assert_eq!(g.damage_on(x), if air { 2 } else { 0 });
    assert_eq!(g.damage_on(y), if air { 0 } else { 2 });
    assert_eq!(
        g.damage_on(z),
        if matches!(c.id, 31888 | 24101) { 2 } else { 0 }
    );
    if winter {
        assert!(g.is_tapped(x) && g.is_tapped(y) && !g.is_tapped(z));
    }
}
fn wave(c: &Case) {
    let mut g = game();
    let a = body(&mut g, A);
    let b = body(&mut g, B);
    let y = body(&mut g, B);
    flight(&mut g, y, true);
    let ts = if matches!(c.id, 64067 | 65579) {
        vec![piece(&mut g, B, Zone::Battlefield, T::Land, None)]
    } else {
        vec![]
    };
    let mut baseline = g.clone();
    start(&mut baseline, &[a]);
    assert!(legal(&baseline, a, b) && legal(&baseline, a, y));
    cast(&mut g, c, ts);
    resolve(&mut g);
    let z = body(&mut g, B);
    start(&mut g, &[a]);
    let all = matches!(c.id, 13502 | 30116);
    assert!(!legal(&g, a, z) && !legal(&g, a, b));
    assert_eq!(legal(&g, a, y), !all);
    flight(&mut g, y, false);
    flight(&mut g, z, true);
    assert!(!legal(&g, a, y));
    assert_eq!(legal(&g, a, z), !all);
}
fn trigger(c: &Case) {
    let mut g = game();
    let p = if matches!(c.id, 28500 | 28501 | 75413 | 75414) {
        B
    } else {
        A
    };
    let s = enter(&mut g, c, p);
    let x = piece(
        &mut g,
        A,
        Zone::Battlefield,
        T::Creature,
        Some(Subtype::Human),
    );
    let y = body(&mut g, A);
    let b = body(&mut g, B);
    let mut attackers = vec![x];
    let mut witness = s;
    let mut count = 1;
    match c.id {
        10299 | 51629 => {
            change(
                &mut g,
                x,
                Modification::SetPowerToughness {
                    power: 0.into(),
                    toughness: 2.into(),
                    sublayer: PtSublayer::Setting,
                },
            );
            attackers.push(y);
        }
        10311 | 10312 | 72972 | 35897 => {
            attackers.extend([s, y]);
            if c.id == 35897 {
                flight(&mut g, y, true);
            }
        }
        68545 | 68546 => {
            piece(&mut g, A, Zone::Library, T::Land, None);
            flight(&mut g, x, true);
            flight(&mut g, y, true);
            attackers.extend([s, y]);
        }
        75413 | 75414 => {
            flight(&mut g, x, true);
            attackers.push(y);
            if c.id == 75413 {
                flight(&mut g, y, true);
                count = 2;
            }
        }
        28500 | 28501 => {
            flight(&mut g, x, true);
            attackers.push(y);
        }
        37022 => {
            witness = g.create_object_from_definition(
                &named("Windreader Sphinx", "windreader-sphinx"),
                B,
                Zone::Battlefield,
            );
            assert!(!flying(&g, s));
            attackers.push(s);
        }
        _ => unreachable!(),
    }
    let mut q = attack(
        &mut g,
        &attackers
            .iter()
            .map(|&x| (x, AttackTarget::Player(B)))
            .collect::<Vec<_>>(),
    );
    q.entries.retain(|e| e.source == witness);
    assert_eq!(q.entries.len(), count);
    if c.id == 37022 {
        assert!(flying(&g, s) && !legal(&g, s, b));
        return;
    }
    if matches!(c.id, 75413 | 75414) {
        assert!(q.entries.iter().all(|e| e.controller == B));
        return;
    }
    stack(&mut g, &mut q);
    if c.id == 68546 {
        for a in attackers {
            flight(&mut g, a, false);
        }
    }
    if c.id == 35897 {
        flight(&mut g, x, true);
        flight(&mut g, y, false);
    }
    resolve(&mut g);
    match c.id {
        10299 | 51629 => assert_eq!(g.player(B).unwrap().life, 19),
        68545 | 68546 => assert_eq!(g.player(A).unwrap().hand.len(), 1),
        10311 | 10312 => {
            remove(&mut g, s);
            assert!(flying(&g, x) && !legal(&g, x, b) && legal(&g, y, b));
        }
        72972 => {
            for a in [x, y, s] {
                assert!(flying(&g, a) && g.object_has_ability(a, &S::lifelink()));
            }
        }
        35897 => {
            flight(&mut g, x, false);
            flight(&mut g, y, true);
            assert_eq!(g.current_power(x), Some(4));
            assert_eq!(g.current_power(y), Some(3));
        }
        28500 | 28501 => {
            assert!(!flying(&g, x) && legal(&g, x, b));
            flight(&mut g, x, true);
            assert!(!legal(&g, x, b));
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "threshold" => threshold(c),
        "blocked" => blocked(c),
        "vigilance" => vigilance(c),
        "wave" => wave(c),
        "sweep" => sweep(c),
        "target" => target(c),
        "trigger" => trigger(c),
        "airborne" => airborne(c),
        "ground" => ground(c),
        _ => unreachable!(),
    }
}
