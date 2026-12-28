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
use ironsmith::{CardType as T, ColorSet as Color, Subtype};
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
fn artifact(g: &mut GameState, p: PlayerId) -> ObjectId {
    let mut d = unit();
    d.card.card_types.push(T::Artifact);
    place(g, p, &d)
}
fn count(c: &Case) {
    let mut g = game();
    if c.id == 42523 {
        let mirri = place(&mut g, B, &c.def);
        let x = body(&mut g, A);
        let y = body(&mut g, A);
        let w = pw(&mut g, B);
        let siege = CardDefinitionBuilder::new(CardId::new(), "Fortress")
            .card_types(vec![T::Battle])
            .subtypes(vec![Subtype::Siege])
            .defense(6)
            .build();
        let z = place(&mut g, A, &siege);
        assert!(g.set_battle_protector(z, B));
        start(&mut g.clone(), &[x, y]);
        g.tap(mirri);
        g.refresh_continuous_state().unwrap();
        assert!(attack(&mut g.clone(), &[(x, At::Player(B)), (y, At::Player(B))]).is_err());
        for dest in [At::Planeswalker(w), At::Battle(z)] {
            attack(&mut g.clone(), &[(x, dest.clone()), (y, dest)]).unwrap();
        }
        return;
    }
    if c.id == 31300 {
        let x = place(&mut g, A, &c.def);
        assert!(attack(&mut g.clone(), &[(x, At::Player(B))]).is_err());
        let y = body(&mut g, A);
        assert!(attack(&mut g.clone(), &[(x, At::Player(B)), (y, At::Player(B))]).is_err());
        start(&mut g, &[x]);
        assert!(g.is_tapped(y));
        return;
    }
    let x = if matches!(c.id, 8408 | 9106 | 36062 | 69885) {
        place(&mut g, A, &c.def)
    } else {
        body(&mut g, A)
    };
    let y = if c.id == 8408 {
        place(&mut g, A, &c.def)
    } else {
        body(&mut g, A)
    };
    let z = body(&mut g, A);
    let u = body(&mut g, A);
    let b = if matches!(c.id, 13945 | 24808 | 24810 | 29254 | 34842) {
        place(&mut g, B, &c.def)
    } else {
        body(&mut g, B)
    };
    let d = body(&mut g, B);
    if c.id == 24810 {
        last(&mut g, b, vec![]);
    }
    if c.id == 13945 {
        grant(&mut g, b, S::must_block());
    }
    if matches!(c.id, 22669 | 27754) {
        place(&mut g, A, &c.def);
    }
    if c.id == 6724 {
        grant(&mut g, z, S::flying());
    }
    if c.id == 9106 {
        stage(&mut g, x, true, 0, vec![Target::Object(b)]);
        stage(&mut g, x, true, 1, vec![Target::Object(b)]);
    }
    if c.id == 69885 {
        start(&mut g, &[x]);
    } else {
        start(&mut g, &[x, y, z, u]);
    }
    let one = [(b, x)];
    let two = [(b, x), (b, y)];
    let both = [(b, x), (d, x)];
    match c.id {
        478 | 479 | 8325 => {
            assert!(!legal(&g, &two));
            let ds = [(b, x), (b, y), (b, z), (b, u)];
            for i in 1..=2 {
                if c.id == 8325 {
                    place(&mut g, B, &c.def);
                } else {
                    spell(&mut g, &c.def, B, vec![Target::Object(b)]);
                    assert_eq!(power(&g, b), 3 + 2 * i as i32);
                    assert!(!g.is_tapped(b));
                }
                assert!(legal(&g, &ds[..i + 1]));
                assert!(!legal(&g, &ds[..i + 2]));
            }
        }
        6724 => {
            spell(&mut g, &c.def, B, vec![Target::Object(b)]);
            let ds = [(b, x), (b, y), (b, u)];
            assert!(legal(&g, &ds));
            assert!(!legal(&g, &two));
            assert!(!legal(&g, &[(b, x), (b, y), (b, z), (b, u)]));
            g.tap(b);
            assert!(legal(&g, &[]));
            assert!(!legal(&g, &ds));
        }
        8408 => {
            g.tap(d);
            assert!(legal(&g, &one) && legal(&g, &[(b, y)]));
            assert!(!legal(&g, &[]));
            place(&mut g, B, &named("Brave the Sands"));
            assert!(!legal(&g, &one));
            assert!(legal(&g, &two));
        }
        9106 => {
            assert!(!legal(&g, &one) && legal(&g, &[(b, y)]) && legal(&g, &[]));
        }
        13945 | 34842 => {
            assert!(!legal(&g, &one));
            assert!(legal(&g, &both));
            assert!(legal(&g, &[(b, x), (d, y)]));
            assert_eq!(legal(&g, &[]), c.id == 34842);
            if c.id == 13945 {
                assert!(!legal(&g, &[(d, y)]));
                g.tap(d);
                assert!(legal(&g, &[]));
            }
        }
        22669 | 27754 => {
            assert_eq!(legal(&g, &one), c.id == 22669);
            assert_eq!(legal(&g, &both), c.id == 27754);
            place(
                &mut g,
                A,
                &named(if c.id == 22669 {
                    "Goblin War Drums"
                } else {
                    "Familiar Ground"
                }),
            );
            assert!(!legal(&g, &one) && !legal(&g, &both));
        }
        24808 | 24810 => {
            assert!(legal(&g, &two));
            grant(&mut g, b, S::cant_block());
            assert!(!legal(&g, &one) && !legal(&g, &two));
        }
        29254 | 36062 => {
            let (s, ds) = if c.id == 29254 { (b, two) } else { (x, both) };
            let orig = power(&g, s);
            let q = block(&mut g, &ds);
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
            assert_eq!(power(&g, s), orig + if c.id == 29254 { 2 } else { -4 });
        }
        69885 => {
            assert!(legal(&g, &both) && legal(&g, &[]));
            assert!(!legal(&g, &one));
            g.tap(d);
            assert!(!legal(&g, &one));
            assert!(legal(&g, &[]));
        }
        _ => unreachable!(),
    }
}
fn shade(c: &Case) {
    let mut g = game();
    let x = if matches!(c.id, 37408 | 64320) {
        place(&mut g, A, &c.def)
    } else {
        body(&mut g, A)
    };
    let b = if matches!(c.id, 901 | 902) {
        place(&mut g, B, &c.def)
    } else {
        body(&mut g, B)
    };
    let y = body(&mut g, A);
    let only = [(b, x)];
    match c.id {
        895 | 896 | 901 | 902 => {
            if c.id < 900 {
                let s = place(&mut g, B, &c.def);
                attach(&mut g, s, b);
            }
            grant(&mut g, x, S::shadow());
            start(&mut g, &[x, y]);
            assert!(legal(&g, &only) && legal(&g, &[(b, y)]));
            if matches!(c.id, 895 | 902) {
                grant(&mut g, b, S::shadow());
                assert!(!legal(&g, &[(b, y)]), "shadow blocker vs ordinary attacker");
                assert!(!legal(&g, &only), "shadow blocker vs shadow attacker");
            }
        }
        37408 => {
            start(&mut g, &[x]);
            for t in [
                vec![Subtype::Scion],
                vec![Subtype::Eldrazi],
                vec![Subtype::Eldrazi, Subtype::Scion],
            ] {
                let mut h = g.clone();
                let n = t.len();
                change(&mut h, b, Modification::AddSubtypes(t));
                assert_eq!(legal(&h, &only), n == 1);
            }
        }
        39571 => {
            for (t, n) in [(Subtype::Forest, "Forest"), (Subtype::Plains, "Plains")] {
                let mut h = g.clone();
                place(&mut h, B, &named(n));
                grant(&mut h, x, S::landwalk(t));
                start(&mut h, &[x]);
                assert!(!legal(&h, &only));
                place(&mut h, A, &c.def);
                assert!(legal(&h, &only));
            }
        }
        42202 | 65869 => {
            let s = place(&mut g, A, &c.def);
            if c.id == 42202 {
                last(&mut g, s, vec![Target::Object(x)]);
            } else {
                attach(&mut g, s, x);
            }
            grant(&mut g, x, S::flying());
            start(&mut g, &[x]);
            for i in 0..4 {
                let mut h = g.clone();
                if i & 1 != 0 {
                    grant(&mut h, b, S::shadow());
                }
                if i & 2 != 0 {
                    grant(&mut h, b, S::flying());
                }
                assert_eq!(legal(&h, &only), i == 3);
            }
        }
        60290 | 64320 => {
            let a = artifact(&mut g, B);
            let black = body(&mut g, B);
            change(&mut g, black, Modification::SetColors(Color::BLACK));
            if c.id == 60290 {
                let s = place(&mut g, A, &c.def);
                let q = start(&mut g, &[s, x]);
                trig(&mut g, q, s, None, 1);
                resolve(&mut g, true);
                assert!(legal(&g, &[(b, s)]));
            } else {
                stage(&mut g, x, false, 0, vec![]);
                start(&mut g, &[x]);
            }
            assert!(!legal(&g, &only));
            assert!(legal(&g, &[(a, x)]) && legal(&g, &[(black, x)]));
            if c.id == 64320 {
                change(&mut g, x, Modification::SetColors(Color::RED));
                change(&mut g, b, Modification::SetColors(Color::RED));
                assert!(legal(&g, &only) && !legal(&g, &[(black, x)]));
            }
        }
        _ => unreachable!(),
    }
}
const PLUS: CounterType = CounterType::PlusOnePlusOne;
const MINUS: CounterType = CounterType::MinusOneMinusOne;
fn may(g: &GameState, x: ObjectId) -> bool {
    attack(&mut g.clone(), &[(x, At::Player(B))]).is_ok()
}
fn restrict(c: &Case) {
    let mut g = game();
    let s = if matches!(c.id, 33452 | 47130) {
        g.new_object_id()
    } else {
        place(
            &mut g,
            if matches!(c.id, 1094 | 44991 | 60196 | 65585 | 69028) {
                B
            } else {
                A
            },
            &c.def,
        )
    };
    let x = body(&mut g, A);
    let b = if c.id == 4323 {
        artifact(&mut g, B)
    } else {
        body(&mut g, B)
    };
    let t = Target::Object(b);
    let ds = [(b, x)];
    match c.id {
        1094 => {
            grant(&mut g, x, S::flying());
            start(&mut g, &[x]);
            let q = block(&mut g, &[(s, x)]);
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
            g.combat = None;
            g.turn.active_player = B;
            assert!(!g.current_has_subtype(s, Subtype::Wall));
            attack(&mut g, &[(s, At::Player(A))]).unwrap();
        }
        4323 => {
            stage(&mut g, s, true, 0, vec![t.clone()]);
            stage(&mut g, s, true, 1, vec![t]);
            start(&mut g, &[s, x]);
            assert!(legal(&g, &[]) && legal(&g, &ds) && !legal(&g, &[(b, s)]));
        }
        13908 => {
            let q = start(&mut g, &[s]);
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
            assert!(!legal(&g, &[]));
            g.tap(b);
            assert!(legal(&g, &[]));
        }
        18643 => {
            let e = entry(&g, s, true, 0, vec![]).with_x(0);
            g.push_to_stack(e);
            resolve(&mut g, true);
            let late = body(&mut g, A);
            let late_b = body(&mut g, B);
            let a = place(&mut g, A, &named("Raging Goblin"));
            let other = place(&mut g, B, &named("Raging Goblin"));
            assert!(!may(&g, x), "current zero mana value attacker");
            assert!(!may(&g, late), "late zero mana value attacker");
            start(&mut g, &[a]);
            assert!(
                legal(&g, &[(other, a)]) && !legal(&g, &[(b, a)]) && !legal(&g, &[(late_b, a)])
            );
        }
        23411 | 40994 | 41312 => {
            if c.id == 41312 {
                stage(&mut g, s, false, 0, vec![]);
            } else {
                stage(&mut g, s, false, 0, vec![t]);
            }
            let q = start(&mut g, &[s, x]);
            if c.id == 41312 {
                trig(&mut g, q, s, Some(b), 1);
                resolve_stack_entry_with(&mut g, &mut Choose(true, Some(b)))
                    .unwrap()
                    .expect_complete();
                let q = drain(&mut g);
                if !q.entries.is_empty() {
                    trig(&mut g, q, s, Some(b), 1);
                }
                if !g.stack.is_empty() {
                    resolve(&mut g, true);
                }
            }
            assert!(!legal(&g, &[(b, s)]) && !legal(&g, &ds));
            let d = body(&mut g, B);
            assert!(legal(&g, &[(d, x)]));
        }
        29424 => {
            g.create_object_from_definition(&unit(), B, Zone::Library);
            last(&mut g, s, vec![t]);
            start(&mut g, &[x]);
            assert!(!legal(&g, &ds));
            g.move_object_by_effect(s, Zone::Exile).unwrap();
            assert_eq!(g.counter_count(b, CounterType::Named("bribery".into())), 1);
            assert!(legal(&g, &ds));
        }
        31406 => {
            let y = body(&mut g, B);
            start(&mut g, &[s]);
            assert!(!legal(&g, &[(b, s)]));
            g.move_object_by_effect(y, Zone::Exile).unwrap();
            assert!(legal(&g, &[(b, s)]));
        }
        33452 => {
            let y = body(&mut g, A);
            for dies in [false, true] {
                let mut h = g.clone();
                if dies {
                    h.add_counters(x, MINUS, 1).unwrap();
                }
                spell(&mut h, &c.def, B, vec![Target::Object(x)]);
                ironsmith::apply_state_based_actions(&mut h).unwrap();
                assert_eq!(h.battlefield.contains(&x), !dies);
                assert!(!may(&h, y));
                let late = body(&mut h, A);
                assert!(!may(&h, late));
                if !dies {
                    assert!(may(&h, x));
                }
            }
        }
        39968 => {
            let serpent = place(&mut g, A, &named("Floodtide Serpent"));
            let aura = place(&mut g, A, &named("Brave the Sands"));
            g.create_object_from_definition(&unit(), B, Zone::Hand);
            let q = start(&mut g, &[s, serpent]);
            assert!(q.entries.is_empty());
            assert!(!g.battlefield.contains(&aura));
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            assert!(is_attacking(g.combat.as_ref().unwrap(), s));
        }
        40562 | 57135 => {
            let a = if c.id == 40562 {
                let host = body(&mut g, A);
                attach(&mut g, s, host);
                host
            } else {
                s
            };
            let id = if c.id == 40562 { x } else { s };
            start(&mut g, &[id]);
            let ts = if c.id == 40562 { vec![t] } else { vec![] };
            let mut early = g.clone();
            last(&mut early, a, ts.clone());
            assert!(!legal(&early, &[(b, id)]));
            block(&mut g, &[(b, id)]);
            last(&mut g, a, ts);
            blocked(&g, b, id);
        }
        41719 => {
            last(&mut g, s, vec![t]);
            assert_eq!(g.counter_count(b, MINUS), 1);
            g.remove_counters(b, MINUS, 1, None, None).unwrap();
            start(&mut g, &[x]);
            assert!(!legal(&g, &ds));
        }
        43770 | 55161 | 55163 => {
            if c.id == 43770 {
                for ty in [T::Artifact, T::Land, T::Sorcery, T::Enchantment] {
                    let d = CardDefinitionBuilder::new(CardId::new(), "Type")
                        .card_types(vec![ty])
                        .build();
                    g.create_object_from_definition(&d, A, Zone::Graveyard);
                }
            }
            if c.id == 55163 {
                g.add_counters(x, PLUS, 2).unwrap();
            }
            stage(&mut g, s, false, 0, vec![]);
            if c.id == 55163 {
                g.remove_counters(x, PLUS, 2, None, None).unwrap();
            }
            start(&mut g, &[x]);
            assert!(legal(&g, &ds));
            let change = if c.id == 55161 { 3 } else { 1 };
            g.add_counters(b, MINUS, change).unwrap();
            assert!(!legal(&g, &ds));
            g.remove_counters(b, MINUS, 1, None, None).unwrap();
            assert!(legal(&g, &ds));
        }
        44991 => {
            let mut early = g.clone();
            last(&mut early, s, vec![Target::Object(x)]);
            assert!(!may(&early, x));
            start(&mut g, &[x]);
            last(&mut g, s, vec![Target::Object(x)]);
            block(&mut g, &[]);
            damage(&mut g);
            assert_eq!(g.player(B).unwrap().life, 17);
        }
        47130 | 57424 => {
            if c.id == 47130 {
                spell(&mut g, &c.faces[1], A, vec![]);
            } else {
                let wings = place(&mut g, B, &named("Flight"));
                attach(&mut g, wings, b);
                stage(&mut g, s, false, 0, vec![]);
                start(&mut g, &[x]);
                assert!(legal(&g, &ds));
                g.move_object_by_effect(wings, Zone::Graveyard).unwrap();
            }
            if c.id == 47130 {
                start(&mut g, &[x]);
            }
            let d = body(&mut g, B);
            assert!(!legal(&g, &ds) && !legal(&g, &[(d, x)]));
            grant(&mut g, d, S::flying());
            assert_eq!(legal(&g, &[(d, x)]), c.id == 57424);
        }
        58626 | 61718 => {
            assert!(!may(&g, s));
            if c.id == 58626 {
                let id = g.create_object_from_definition(&named("Ornithopter"), A, Zone::Stack);
                let k = g.object(id).unwrap().stable_id;
                g.push_to_stack(StackEntry::new(id, A));
                resolve(&mut g, true);
                let y = g.find_object_by_stable_id(k).unwrap();
                g.move_object_by_effect(y, Zone::Exile).unwrap();
                start(&mut g, &[s]);
            } else {
                let t = artifact(&mut g, A);
                artifact(&mut g, A);
                artifact(&mut g, A);
                start(&mut g, &[s]);
                g.move_object_by_effect(t, Zone::Exile).unwrap();
                g.refresh_continuous_state().unwrap();
            }
            assert!(is_attacking(g.combat.as_ref().unwrap(), s));
        }
        60196 => {
            g.add_counters(s, PLUS, 4).unwrap();
            let q = start(&mut g, &[x]);
            assert!(!legal(&g, &[(s, x)]));
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
            assert_eq!(g.counter_count(s, PLUS), 5);
            assert!(legal(&g, &[(s, x)]));
        }
        65585 | 69028 => {
            let w = pw(&mut g, B);
            let y = body(&mut g, A);
            if c.id == 65585 {
                g.set_chosen_color(s, ironsmith::Color::Red);
                change(&mut g, x, Modification::SetColors(Color::RED));
                assert!(!may(&g, x));
            } else {
                assert!(
                    attack(
                        &mut g.clone(),
                        &[(x, At::Planeswalker(w)), (y, At::Planeswalker(w))]
                    )
                    .is_err()
                );
            }
            attack(&mut g, &[(x, At::Planeswalker(w)), (y, At::Player(B))]).unwrap();
        }
        73991 => {
            grant(&mut g, x, S::defender());
            assert!(!may(&g, x));
            last(&mut g, s, vec![]);
            let y = place(&mut g, A, &named("Wall of Wood"));
            assert!(may(&g, x), "original defender");
            assert!(may(&g, y), "late defender");
            start(&mut g, &[x, y]);
        }
        _ => unreachable!(),
    }
}
fn tax(c: &Case) {
    let mut g = game();
    let x = body(&mut g, A);
    let b = body(&mut g, B);
    if c.id == 76209 {
        let mut g = table(false);
        let s = place(&mut g, C, &c.def);
        g.set_current_controller(s, A).unwrap();
        g.set_summoning_sick(s);
        start(&mut g.clone(), &[]);
        g.remove_summoning_sickness(s);
        assert!(attack(&mut g.clone(), &[]).is_err());
        let mut h = g.clone();
        h.tap(s);
        start(&mut h, &[]);
        let tax = place(&mut g, B, &named("War Tax"));
        let e = entry(&g, tax, true, 0, vec![]).with_x(1);
        g.push_to_stack(e);
        resolve(&mut g, true);
        g.player_mut(A).unwrap().mana_pool.colorless = 1;
        start(&mut g.clone(), &[]);
        start(&mut g, &[s]);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        return;
    }
    if matches!(c.id, 74169 | 74185 | 74186) {
        let s = place(&mut g, A, &c.def);
        if c.id == 74185 {
            let mut h = g.clone();
            let e = entry(&h, s, true, 0, vec![]).with_x(2);
            h.push_to_stack(e);
            resolve(&mut h, true);
            assert!(!may(&h, x));
            start(&mut g, &[x]);
            let e = entry(&g, s, true, 0, vec![]).with_x(2);
            g.push_to_stack(e);
            resolve(&mut g, true);
            assert!(is_attacking(g.combat.as_ref().unwrap(), x));
            block(&mut g, &[]);
            damage(&mut g);
            assert_eq!(g.player(B).unwrap().life, 17);
            return;
        }
        if c.id == 74169 {
            grant(&mut g, b, S::must_block());
            start(&mut g, &[x]);
            assert!(!legal(&g, &[]));
        } else {
            grant(&mut g, x, S::must_attack());
            assert!(attack(&mut g.clone(), &[]).is_err());
        }
        let e = entry(&g, s, true, 0, vec![]).with_x(0);
        g.push_to_stack(e);
        resolve(&mut g, true);
        if c.id == 74169 {
            assert!(legal(&g, &[]));
            block(&mut g, &[(b, x)]);
        } else {
            start(&mut g.clone(), &[]);
            start(&mut g, &[x]);
        }
        return;
    }
    let mut xs = vec![x];
    let s = if c.id == 6132 {
        g.new_object_id()
    } else {
        place(&mut g, A, &c.def)
    };
    if c.id == 46401 {
        xs.extend([s, body(&mut g, A), body(&mut g, A)]);
    }
    let q = start(&mut g, &xs);
    match c.id {
        6132 => {
            g.force_next_die_roll(20);
            g.force_next_die_roll(16);
            spell(&mut g, &c.def, A, vec![]);
        }
        8905 => last(&mut g, s, vec![]),
        46401 => {
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
        }
        _ => unreachable!(),
    }
    assert_eq!(g.combat_choice_controller_for_blockers(), Some(A));
    let tax = place(&mut g, A, &named("War Cadence"));
    let e = entry(&g, tax, true, 0, vec![]).with_x(1);
    g.push_to_stack(e);
    resolve(&mut g, true);
    g.turn.step = Some(Step::DeclareBlockers);
    g.player_mut(A).unwrap().mana_pool.colorless = 1;
    let mut h = g.clone();
    let mut co = h.combat.take().unwrap();
    assert!(
        apply_multiplayer_blocker_declarations(
            &mut h,
            &mut co,
            &mut TriggerQueue::new(),
            &[BlockerDeclaration {
                blocker: b,
                blocking: x
            }]
        )
        .is_err(),
        "chooser cannot fund the defending player's block"
    );
    block(&mut g.clone(), &[]);
    g.player_mut(B).unwrap().mana_pool.colorless = 1;
    block(&mut g, &[(b, x)]);
    assert_eq!(g.player(B).unwrap().mana_pool.total(), 0);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
}
fn solo(c: &Case) {
    for i in 0..4 {
        let mut g = table(false);
        let s = place(&mut g, A, if c.id == 16617 { &c.faces[1] } else { &c.def });
        let x = body(&mut g, A);
        let y = body(&mut g, A);
        let w = pw(&mut g, B);
        let src = match c.id {
            20525 => {
                last(&mut g, s, vec![Target::Object(x)]);
                x
            }
            41683 => {
                let d = CardDefinitionBuilder::new(CardId::new(), "Clue")
                    .card_types(vec![T::Artifact])
                    .subtypes(vec![Subtype::Clue])
                    .build();
                place(&mut g, A, &d)
            }
            51858 => {
                let z = body(&mut g, A);
                grant(&mut g, z, S::defender());
                stage(&mut g, s, false, 1, vec![]);
                z
            }
            _ => s,
        };
        let mut ds = vec![(x, At::Player(B))];
        if i > 0 {
            ds.push((
                y,
                match i {
                    1 => At::Player(B),
                    2 => At::Player(C),
                    _ => At::Planeswalker(w),
                },
            ));
        }
        let q = attack(&mut g, &ds).unwrap();
        let n = if c.id == 35284 {
            [1, 0, 2, 1][i]
        } else {
            usize::from(i == 0)
        };
        trig(&mut g, q, src, None, n);
        if i > 0 {
            g.move_object_by_effect(y, Zone::Exile).unwrap();
            assert!(!drain(&mut g).entries.iter().any(|e| e.source == src));
        }
        if c.id != 35284 {
            if i == 0 {
                g.combat
                    .as_mut()
                    .unwrap()
                    .attackers
                    .push(ironsmith::AttackerInfo {
                        creature: y,
                        target: At::Player(B),
                    });
                resolve(&mut g, true);
            }
            assert_eq!(power(&g, x), if i == 0 { 4 } else { 3 });
        }
    }
}
fn timing(c: &Case) {
    let mut g = game();
    let s = place(&mut g, A, &c.def);
    let mut xs = vec![s];
    let z = match c.id {
        6448 | 16874 | 18347 => Zone::Graveyard,
        10670 => Zone::Hand,
        21488 | 76405 => Zone::Library,
        _ => Zone::Battlefield,
    };
    let y = g.create_object_from_definition(&named("Raging Goblin"), A, z);
    if c.id == 7829 {
        g.remove_summoning_sickness(y);
        assert!(attack(&mut g.clone(), &[(s, At::Player(B)), (y, At::Player(B))]).is_err());
        start(&mut g, &[y]);
        g.move_object_by_effect(y, Zone::Graveyard).unwrap();
        assert!(!is_attacking(g.combat.as_ref().unwrap(), s));
        let mut h = g.clone();
        h.combat = None;
        assert!(may(&h, s));
        return;
    }
    if c.id == 43064 {
        change(&mut g, s, Modification::AddCardTypes(vec![T::Creature]));
    }
    if c.id == 42170 {
        xs.push(body(&mut g, A));
    }
    if z == Zone::Battlefield {
        g.tap(y);
        let mut all = xs.clone();
        all.push(y);
        assert!(
            attack(
                &mut g.clone(),
                &all.iter().map(|&a| (a, At::Player(B))).collect::<Vec<_>>()
            )
            .is_err()
        );
    }
    let k = g.object(y).unwrap().stable_id;
    let q = start(&mut g, &xs);
    trig(
        &mut g,
        q,
        s,
        if matches!(c.id, 6448 | 16874 | 15482 | 42170 | 43064) {
            Some(y)
        } else {
            None
        },
        1,
    );
    resolve(&mut g, true);
    if !g.stack.is_empty() {
        resolve(&mut g, true);
    }
    let late = g.find_object_by_stable_id(k).unwrap();
    assert!(g.battlefield.contains(&late));
    assert!(!g.is_tapped(late));
    block(&mut g, &[]);
    let co = g.combat.as_ref().unwrap();
    assert!(!is_attacking(co, late) && is_attacking(co, s));
    assert_eq!(co.attackers.len(), xs.len());
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "count" => count(c),
        "shade" => shade(c),
        "restrict" => restrict(c),
        "tax" => tax(c),
        "solo" => solo(c),
        "timing" => timing(c),
        _ => unreachable!(),
    }
}
