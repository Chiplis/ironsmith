//! Compare legal declaration sets before and after adding combat costs or restrictions.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget as At, AttackerDeclaration, CombatState, DecisionMaker, StackEntry,
    StaticAbility as S, Step, Target, TriggerQueue, Until,
    combat_state::{declare_blockers, is_attacking, is_blocked},
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::{BlockerDeclaration, SelectFirstDecisionMaker as First},
    decisions::context::{BooleanContext, TargetsContext},
    game_loop::{
        apply_attacker_declarations_with_dm, apply_multiplayer_blocker_declarations,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with,
    },
    object::AttachmentTarget,
};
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
use super::myriad::{act, fund};
use Zone::{Battlefield as F, Exile as X, Graveyard as G, Hand as H, Library as L};
use ironsmith::{ChooseSpec, Effect, LegalAction, ManaSymbol};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn offer(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
}
fn mana(g: &mut GameState, d: &CardDefinition) {
    for p in d.card.mana_cost.as_ref().unwrap().pips() {
        let pool = &mut g.player_mut(A).unwrap().mana_pool;
        match p[0] {
            ManaSymbol::Generic(n) => pool.add(ManaSymbol::Colorless, n as u32),
            ManaSymbol::X => {}
            s => pool.add(s, 1),
        }
    }
}
fn options(g: &GameState, x: ObjectId) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
        .collect()
}
fn enter(g: &mut GameState, c: &Case, p: PlayerId) -> ObjectId {
    let x = g.create_object_from_definition(&c.def, p, H);
    g.move_object_by_effect(x, F).unwrap()
}
fn step(g: &mut GameState, up: bool) -> TriggerQueue {
    g.turn.phase = if up { Phase::Beginning } else { Phase::Ending };
    g.turn.step = Some(if up { Step::Upkeep } else { Step::End });
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn resolve_event(g: &mut GameState, s: ObjectId) {
    let q = drain(g);
    trig(g, q, s, None, 1);
    resolve(g, true);
}
fn attack_bonus(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        let s = place(&mut g, A, &c.def);
        let x = body(&mut g, A);
        let y = body(&mut g, A);
        match c.id {
            68426 | 68427 => {
                let ability = if c.id == 68426 {
                    S::flying()
                } else {
                    S::lifelink()
                };
                grant(&mut g, x, ability.clone());
                let q = start(&mut g, &[s]);
                trig(&mut g, q, s, None, 1);
                if !yes {
                    g.move_object_by_effect(x, X).unwrap();
                }
                resolve(&mut g, true);
                if yes {
                    g.move_object_by_effect(x, X).unwrap();
                }
                assert_eq!(g.object_has_ability(s, &ability), yes);
                assert_eq!(g.object_has_ability(s, &S::flying()), yes && c.id == 68426);
            }
            68600 | 68601 => {
                let n = power(&g, s);
                assert!(
                    !start(&mut g.clone(), &[s])
                        .entries
                        .iter()
                        .any(|e| e.source == s)
                );
                change(
                    &mut g,
                    x,
                    Modification::AddSubtypes(vec![Subtype::Dinosaur]),
                );
                let q = start(&mut g, &[s]);
                trig(&mut g, q, s, None, 1);
                if !yes {
                    g.move_object_by_effect(x, X).unwrap();
                }
                resolve(&mut g, true);
                if yes {
                    g.move_object_by_effect(x, X).unwrap();
                }
                assert_eq!(power(&g, s), n + yes as i32);
            }
            68611 => {
                struct Split(bool);
                impl DecisionMaker for Split {
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        c.can_accept
                    }
                    fn decide_number(
                        &mut self,
                        _: &GameState,
                        c: &ironsmith::decisions::context::NumberContext,
                    ) -> u32 {
                        2u32.clamp(c.min, c.max)
                    }
                    fn decide_options(
                        &mut self,
                        g: &GameState,
                        c: &ironsmith::SelectOptionsContext,
                    ) -> Vec<usize> {
                        if self.0 {
                            if let Some(o) = c
                                .options
                                .iter()
                                .find(|o| o.legal && o.description.contains("Walker"))
                            {
                                self.0 = false;
                                return vec![o.index];
                            }
                        }
                        First.decide_options(g, c)
                    }
                }
                let w = pw(&mut g, B);
                let q = start(&mut g, &[s]);
                trig(&mut g, q, s, None, 1);
                fund(&mut g, "2r");
                resolve_stack_entry_with(&mut g, &mut Split(yes))
                    .unwrap()
                    .expect_complete();
                let co = g.combat.as_ref().unwrap();
                assert_eq!(co.attackers.len(), 3);
                assert_eq!(
                    co.attackers
                        .iter()
                        .filter(|a| a.target == At::Planeswalker(w))
                        .count(),
                    yes as usize
                );
                assert_eq!(
                    ironsmith::combat_state::get_attack_target(co, s),
                    Some(&At::Player(B))
                );
            }
            68591 | 68772 => {
                if c.id == 68591 {
                    g.add_counters(x, PLUS, if yes { 4 } else { 2 }).unwrap();
                } else {
                    grant(&mut g, x, S::lifelink());
                    if yes {
                        grant(&mut g, y, S::lifelink());
                    }
                }
                start(&mut g, &[x, y]);
                block(&mut g, &[]);
                let mut q = damage(&mut g);
                let pending = drain(&mut g);
                q.entries.extend(pending.entries);
                let n = if c.id == 68591 {
                    yes as usize
                } else {
                    1 + yes as usize
                };
                trig(&mut g, q, s, None, n);
                for _ in 0..n {
                    resolve(&mut g, true);
                }
                if c.id == 68591 {
                    assert_eq!(g.is_tapped(x), !yes);
                } else {
                    assert_eq!(g.counter_count(s, PLUS), 2 * n as u32);
                }
            }
            _ => unreachable!(),
        }
    }
}
fn combat(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        let x = body(&mut g, A);
        let b = body(&mut g, B);
        if matches!(c.id, 68662 | 68663) {
            let z = if yes { b } else { x };
            let other = if yes { x } else { b };
            change(&mut g, z, Modification::AddSubtypes(vec![Subtype::Zombie]));
            let id = g.create_object_from_definition(&c.def, A, H);
            fund(&mut g, "w");
            start(&mut g, &[x]);
            assert!(offer(&g, id).is_none());
            block(&mut g, &[(b, x)]);
            assert!(offer(&g, id).is_some());
            if c.id == 68663 {
                g.move_object_by_effect(z, X).unwrap();
            }
            g.turn.phase = Phase::NextMain;
            g.turn.step = None;
            g.combat = None;
            assert!(offer(&g, id).is_some());
            let action = offer(&g, id).unwrap();
            act(&mut g, A, action, &mut First).unwrap();
            assert_eq!(g.stack[0].targets, vec![Target::Object(other)]);
            resolve(&mut g, true);
            assert!(!g.battlefield.contains(&other));
            continue;
        }
        let s = place(&mut g, if c.id >= 68547 && yes { A } else { B }, &c.def);
        start(&mut g, &[x]);
        let q = block(&mut g, &[(b, x)]);
        if c.id >= 68547 {
            trig(&mut g, q, s, None, 1);
            for face in [
                ironsmith_core::CoinFace::Heads,
                ironsmith_core::CoinFace::Tails,
            ] {
                let mut h = g.clone();
                h.force_next_coin_flip(face);
                resolve(&mut h, true);
                assert_eq!(
                    h.turn_store
                        .turn_history
                        .completed_coin_flip_count(if yes { A } else { B }),
                    1
                );
                let survived = h.battlefield.contains(&x);
                assert_ne!(survived, h.battlefield.contains(&b));
                if survived {
                    assert!(is_blocked(h.combat.as_ref().unwrap(), x));
                    damage(&mut h);
                    assert_eq!(h.player(B).unwrap().life, 20);
                }
            }
        } else {
            let e = entry(&g, s, true, 0, vec![]);
            g.push_to_stack(e);
            if c.id == 68528 && yes {
                grant(&mut g, x, S::flying());
            } else if yes {
                g.player_mut(A).unwrap().mana_pool.colorless = 1;
            }
            resolve(&mut g, true);
            assert_eq!(g.object_has_ability(b, &S::first_strike()), !yes);
            if c.id != 68528 {
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                last(&mut g, s, vec![]);
                assert!(g.object_has_ability(b, &S::first_strike()));
            }
        }
    }
}
fn stats(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        let x = body(&mut g, B);
        if c.id == 68646 {
            if yes {
                body(&mut g, A);
            }
            spell(&mut g, &c.def, A, vec![]);
            assert!(g.battlefield.is_empty());
            assert_eq!(g.player(A).unwrap().hand.len(), yes as usize);
            continue;
        }
        let s = place(&mut g, A, &c.def);
        match c.id {
            68486 => {
                let e = entry(&g, s, true, 1, vec![Target::Player(B)]);
                g.push_to_stack(e);
                let a = g.create_object_from_definition(&unit(), B, H);
                if yes {
                    g.create_object_from_definition(&unit(), B, H);
                } else {
                    g.move_object_by_effect(a, G).unwrap();
                }
                resolve(&mut g, true);
                assert_eq!(g.player(B).unwrap().life, 20 - 2 * yes as i32);
            }
            68530 => {
                if yes {
                    change(&mut g, x, Modification::SetColors(Color::BLUE));
                }
                let old = power(&g, x);
                let ct = CounterType::Tide;
                for delta in [-2, 0, 2] {
                    g.add_counters(s, ct, 1).unwrap();
                    assert_eq!(power(&g, x), old + delta * yes as i32);
                }
            }
            68619 => {
                use ironsmith::continuous::PtSublayer;
                let set = Modification::SetPowerToughness {
                    power: 7.into(),
                    toughness: 7.into(),
                    sublayer: PtSublayer::Setting,
                };
                if yes {
                    change(&mut g, s, set);
                }
                for n in [3, 5, 10] {
                    let a = place(&mut g, A, &named("Pacifism"));
                    attach(&mut g, a, s);
                    assert_eq!(power(&g, s), if yes { 7 } else { n });
                }
            }
            68631 => {
                fund(&mut g, "2uu");
                let a = place(&mut g, A, &named("Pacifism"));
                attach(&mut g, a, x);
                let e = entry(&g, s, true, 0, vec![Target::Object(x)]);
                if yes {
                    g.move_object_by_effect(a, G).unwrap();
                }
                g.push_to_stack(e);
                resolve(&mut g, true);
                assert_eq!(g.battlefield.contains(&x), !yes);
            }
            68657 | 68658 => {
                let y = body(&mut g, A);
                g.tap(y);
                let mut q = TriggerQueue::new();
                ironsmith::game_loop::add_lore_counters_and_check_chapters(&mut g, s, 1, &mut q)
                    .unwrap();
                ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                trig(&mut g, q, s, Some(x), 1);
                resolve(&mut g, true);
                assert!(g.is_tapped(x));
                if c.id == 68657 {
                    if yes {
                        g.untap(x);
                    }
                    let mut q = TriggerQueue::new();
                    g.add_counters(s, CounterType::Lore, 1).unwrap();
                    ironsmith::game_loop::add_lore_counters_and_check_chapters(
                        &mut g, s, 1, &mut q,
                    )
                    .unwrap();
                    ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                    trig(&mut g, q, s, None, 1);
                    resolve(&mut g, true);
                    assert_eq!(g.battlefield.contains(&x), yes);
                    assert!(!g.battlefield.contains(&y));
                } else {
                    if yes {
                        change(&mut g, s, Modification::ChangeController(B));
                        change(&mut g, s, Modification::ChangeController(A));
                    }
                    g.turn.active_player = B;
                    ironsmith::turn::execute_untap_step(&mut g);
                    assert_eq!(g.is_tapped(x), !yes);
                }
            }
            _ => unreachable!(),
        }
    }
}
fn vault(c: &Case) {
    use ironsmith::{TurnAction, TurnRunner, TurnRunnerState};
    for yes in [false, true] {
        let mut g = game();
        g.turn.active_player = B;
        let s = place(&mut g, A, &c.def);
        assert!(g.turn_begin_skip_offer(A).is_none());
        if c.id == 68642 {
            for _ in 0..2 {
                g.untap(s);
                g.tap(s);
                last(&mut g, s, vec![]);
            }
        } else {
            g.tap(s);
        }
        assert_eq!(g.turn_begin_skip_offer(A), Some(s));
        let mut r = TurnRunner::from_state_for_sync(TurnRunnerState::Complete);
        let mut q = TriggerQueue::new();
        assert!(matches!(
            r.advance(&mut g, &mut q).unwrap(),
            TurnAction::Decision(_)
        ));
        assert!(g.is_tapped(s));
        r.respond_boolean(yes);
        assert!(matches!(
            r.advance(&mut g, &mut q).unwrap(),
            TurnAction::TurnComplete
        ));
        assert_eq!(g.is_tapped(s), !yes);
        assert_eq!(g.turn_store.skip_next_turn.pending(A), yes as u32);
    }
}
fn bind(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        let x = body(&mut g, B);
        match c.id {
            68664 => {
                let s = place(&mut g, A, &c.def);
                assert!(g.set_face_down(s));
                g.push_to_stack(StackEntry::ability(
                    s,
                    A,
                    vec![Effect::new(ironsmith::effects::TurnFaceUpEffect::new(
                        ChooseSpec::Source,
                    ))],
                ));
                resolve(&mut g, true);
                let q = drain(&mut g);
                trig(&mut g, q, s, Some(x), 1);
                assert_eq!(g.stack[0].targets, vec![Target::Object(x)]);
                assert_eq!(g.stack[0].chosen_modes.as_ref().unwrap().len(), 1);
                if yes {
                    g.move_object_by_effect(x, X).unwrap();
                }
                resolve(&mut g, true);
            }
            68759 => {
                let a = place(&mut g, B, &named("Sol Ring"));
                let s = place(&mut g, A, &c.def);
                let e = entry(&g, s, false, 0, vec![Target::Object(a)])
                    .with_chosen_modes(Some(vec![0, 2]));
                g.push_to_stack(e);
                if yes {
                    g.move_object_by_effect(a, H).unwrap();
                }
                resolve(&mut g, true);
                assert!(!g.battlefield.contains(&a));
                assert_eq!(
                    g.battlefield
                        .iter()
                        .any(|&i| g.current_has_subtype(i, Subtype::Rhino)),
                    !yes
                );
            }
            _ => {
                grant(&mut g, x, S::flying());
                let o = g.object(x).unwrap();
                g.push_to_stack(
                    StackEntry::ability(x, B, vec![Effect::gain_life(5)])
                        .with_source_info(o.stable_id, o.name.to_string()),
                );
                let ability = g.stack.last().unwrap().target_id();
                let s = enter(&mut g, c, A);
                let mut q = drain(&mut g);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Choose(true, Some(ability)))
                    .unwrap();
                assert_eq!(g.stack.len(), 2);
                if c.id == 68743 && yes {
                    g.move_object_by_effect(s, X).unwrap();
                }
                if c.id == 68745 && yes {
                    change(&mut g, x, Modification::AddCardTypes(vec![T::Enchantment]));
                    change(&mut g, x, Modification::RemoveCardTypes(vec![T::Creature]));
                }
                resolve(&mut g, true);
                assert!(g.stack.is_empty());
                assert_eq!(g.player(B).unwrap().life, 20);
                assert_eq!(g.object_has_ability(x, &S::flying()), yes && c.id != 68744);
                if c.id == 68744 {
                    grant(&mut g, x, S::lifelink());
                    assert!(g.object_has_ability(x, &S::lifelink()));
                }
            }
        }
    }
}
fn cast(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        match c.id {
            68712 | 68852 => {
                let s = place(&mut g, A, &c.def);
                let id = g.create_object_from_definition(
                    &named("Raging Goblin"),
                    if c.id == 68712 { B } else { A },
                    X,
                );
                if c.id == 68712 {
                    fund(&mut g, "r");
                    if yes {
                        g.add_counters(id, CounterType::Named("stash".into()), 1)
                            .unwrap();
                    }
                    g.move_object_by_effect(s, G).unwrap();
                    place(&mut g, A, &c.def);
                    assert_eq!(offer(&g, id).is_some(), yes);
                } else {
                    assert!(offer(&g, id).is_none());
                    let t = g.move_object_by_effect(id, H).unwrap();
                    fund(&mut g, "r");
                    assert!(offer(&g, t).is_some());
                }
            }
            68812 => {
                let x = body(&mut g, A);
                let id = g.create_object_from_definition(&c.def, A, H);
                mana(&mut g, &c.def);
                let a = offer(&g, id).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                let mut q = drain(&mut g);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                assert_eq!(g.stack.len(), 2);
                let s = g.stack[0].object_id;
                if yes {
                    change(&mut g, x, Modification::SetColors(Color::RED));
                }
                resolve(&mut g, true);
                assert_eq!(g.counter_count(x, PLUS), (!yes) as u32);
                assert_eq!(g.counter_count(s, PLUS), 0);
                resolve(&mut g, true);
                for &i in &g.battlefield {
                    if i != x {
                        assert_eq!(g.counter_count(i, PLUS), 0);
                    }
                }
            }
            68878 => {
                let s = place(&mut g, A, &c.def);
                let x = body(&mut g, A);
                fund(&mut g, "1");
                assert!(options(&g, s).is_empty());
                let src = g.new_object_id();
                g.push_to_stack(StackEntry::ability(
                    src,
                    A,
                    vec![Effect::put_counters(
                        CounterType::MinusOneMinusOne,
                        if yes { 4 } else { 3 },
                        ChooseSpec::SpecificObject(x),
                    )],
                ));
                resolve(&mut g, true);
                ironsmith::apply_state_based_actions(&mut g).unwrap();
                assert_eq!(g.battlefield.contains(&x), !yes);
                assert_eq!(options(&g, s).is_empty(), yes);
            }
            68914 => {
                let s = place(&mut g, A, &c.def);
                if yes {
                    place(&mut g, A, &named("Ruby Medallion"));
                }
                let id = g.create_object_from_definition(&named("Goblin Piker"), A, H);
                fund(&mut g, if yes { "r" } else { "1r" });
                let a = offer(&g, id).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                // myriad::act has already stacked triggers from its private queue.
                assert_eq!(
                    g.stack
                        .iter()
                        .filter(|e| e.is_ability && e.object_id == s)
                        .count(),
                    usize::from(yes)
                );
                if yes {
                    resolve(&mut g, true);
                }
                assert_eq!(g.player(A).unwrap().life, if yes { 17 } else { 20 });
            }
            68916 => {
                let x = g.create_object_from_definition(&c.def, A, H);
                let d = if yes {
                    named("Ancestral Vision")
                } else {
                    named("Pact of Negation")
                };
                g.create_object_from_definition(&d, A, L);
                fund(&mut g, "1uu");
                let a = options(&g, x).into_iter().next().unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                resolve_stack_entry_with(&mut g, &mut First)
                    .unwrap()
                    .expect_complete();
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
                assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            }
            _ => unreachable!(),
        }
    }
}
fn beast(c: &Case) {
    for p in [A, B] {
        let mut g = game();
        let mut beasts = vec![];
        for _ in 0..if c.id == 68864 { 2 } else { 1 } {
            let s = enter(&mut g, c, p);
            resolve_event(&mut g, s);
            g.move_object_by_effect(s, G).unwrap();
            let b = *g
                .battlefield
                .iter()
                .find(|&&x| g.current_has_subtype(x, Subtype::Beast) && !beasts.contains(&x))
                .unwrap();
            g.remove_summoning_sickness(b);
            beasts.push(b);
        }
        let x = beasts[0];
        let y = if beasts.len() == 2 {
            beasts[1]
        } else {
            body(&mut g, p)
        };
        if p == A {
            assert!(attack(&mut g.clone(), &[(x, At::Player(B))]).is_err());
            if c.id == 68863 {
                grant(&mut g, x, S::must_attack());
                assert!(attack(&mut g.clone(), &[]).is_err());
            }
            if c.id == 68862 {
                let w = pw(&mut g, B);
                attack(&mut g, &[(x, At::Player(B)), (y, At::Planeswalker(w))]).unwrap();
            } else {
                start(&mut g, &[x, y]);
            }
            if c.id == 68866 {
                g.move_object_by_effect(y, G).unwrap();
                assert!(is_attacking(g.combat.as_ref().unwrap(), x));
            }
        } else {
            let z = body(&mut g, A);
            start(&mut g, &[z]);
            assert!(!legal(&g, &[(x, z)]));
            if c.id == 68863 {
                grant(&mut g, x, S::must_block());
                assert!(!legal(&g, &[]));
            }
            assert!(legal(&g, &[(x, z), (y, z)]));
            block(&mut g, &[(x, z), (y, z)]);
            if c.id == 68866 {
                g.move_object_by_effect(y, G).unwrap();
                assert!(
                    ironsmith::combat_state::get_blockers(g.combat.as_ref().unwrap(), z)
                        .contains(&x)
                );
            }
        }
    }
}
#[derive(Default)]
struct Owner(Vec<PlayerId>);
impl DecisionMaker for Owner {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0.push(c.player);
        c.can_accept
    }
    fn decide_options(&mut self, g: &GameState, c: &ironsmith::SelectOptionsContext) -> Vec<usize> {
        self.0.push(c.player);
        First.decide_options(g, c)
    }
}
fn late(c: &Case) {
    if c.id == 68985 {
        let mut returned = false;
        for seed in 1..=24 {
            let mut g = game();
            g.set_random_seed(seed);
            let s = place(&mut g, A, &c.def);
            let k = g.object(s).unwrap().stable_id;
            let mut d = unit();
            d.card.subtypes.push(Subtype::Zombie);
            for _ in 0..3 {
                g.create_object_from_definition(&d, A, G);
            }
            fund(&mut g, "2b");
            let a = options(&g, s).into_iter().next().unwrap();
            act(&mut g, A, a, &mut First).unwrap();
            assert_eq!(g.player(A).unwrap().graveyard.len(), 4);
            resolve(&mut g, true);
            assert_eq!(g.battlefield.len(), 1);
            returned |= g.object(g.battlefield[0]).unwrap().stable_id == k;
            if returned {
                break;
            }
        }
        assert!(
            returned,
            "Tomb Tyrant should be eligible among the four Zombies"
        );
        return;
    }
    for yes in [false, true] {
        let mut g = game();
        match c.id {
            68918 => {
                let owner = if yes { A } else { B };
                let x = body(&mut g, owner);
                if yes {
                    change(&mut g, x, Modification::ChangeController(B));
                }
                let k = g.object(x).unwrap().stable_id;
                let s = enter(&mut g, c, A);
                resolve_event(&mut g, s);
                let q = step(&mut g, false);
                trig(&mut g, q, s, Some(x), 1);
                let mut dm = Owner::default();
                resolve_stack_entry_with(&mut g, &mut dm)
                    .unwrap()
                    .expect_complete();
                assert!(dm.0.contains(&owner));
                assert_eq!(g.player(owner).unwrap().library.len(), 1);
                assert_eq!(
                    g.object(g.player(owner).unwrap().library[0])
                        .unwrap()
                        .stable_id,
                    k
                );
            }
            68935 => {
                let s = place(&mut g, A, &c.def);
                let x = body(&mut g, B);
                let y = body(&mut g, B);
                fund(&mut g, if yes { "2" } else { "1" });
                g.create_object_from_definition(&unit(), A, L);
                g.push_to_stack(StackEntry::ability(s, A, vec![Effect::draw(1)]));
                resolve(&mut g, true);
                resolve_event(&mut g, s);
                let q = drain(&mut g);
                trig(&mut g, q, s, Some(x), 1);
                resolve(&mut g, true);
                assert!(g.is_tapped(x) && !g.is_tapped(y));
                assert_eq!(g.player(A).unwrap().mana_pool.total(), yes as u32);
            }
            _ => {
                let s = place(&mut g, A, &c.def);
                let watcher = CardDefinitionBuilder::new(CardId::new(), "Batch witness")
                    .card_types(vec![T::Enchantment])
                    .with_trigger(
                        ironsmith::triggers::Trigger::enters_battlefield_one_or_more(
                            ironsmith::ObjectFilter::creature().token(),
                            None,
                        ),
                        vec![Effect::gain_life(1)],
                    )
                    .build();
                let observer = place(&mut g, A, &watcher);
                for p in [A, B, B] {
                    g.create_object_from_definition(&unit(), p, G);
                }
                g.turn.active_player = B;
                let q = step(&mut g, true);
                trig(&mut g, q, s, None, 1);
                assert_eq!(g.stack[0].controller, A);
                if c.id == 69011 && yes {
                    g.move_object_by_effect(s, G).unwrap();
                }
                resolve(&mut g, true);
                let zs: Vec<_> = g
                    .battlefield
                    .iter()
                    .copied()
                    .filter(|&x| g.current_has_subtype(x, Subtype::Zombie))
                    .collect();
                if c.id == 69011 && yes {
                    assert!(zs.is_empty());
                    continue;
                }
                assert_eq!(zs.len(), 3);
                assert_eq!(
                    zs.iter()
                        .filter(|&&x| g.current_controller(x) == Some(B))
                        .count(),
                    2
                );
                // Clear the observer before the end step in every branch.
                {
                    let q = drain(&mut g);
                    trig(&mut g, q, observer, None, 1);
                    resolve(&mut g, true);
                    assert_eq!(g.player(A).unwrap().life, 21);
                }
                if c.id == 69012 && yes {
                    for &x in &zs {
                        change(&mut g, x, Modification::SetName("Renamed".into()));
                    }
                }
                let q = step(&mut g, false);
                trig(&mut g, q, s, None, 1);
                resolve(&mut g, true);
                assert!(zs.iter().all(|x| !g.battlefield.contains(x)));
            }
        }
    }
}
fn saga(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        if c.id == 68961 {
            let s = place(&mut g, A, &c.def);
            let a = place(&mut g, A, &named("Time of Ice"));
            g.add_counters(a, CounterType::Lore, 4).unwrap();
            g.refresh_continuous_state().unwrap();
            assert!(g.object_has_ability(s, &S::indestructible()));
            g.push_to_stack(StackEntry::ability(
                a,
                B,
                vec![Effect::deal_damage(4, ChooseSpec::SpecificObject(s))],
            ));
            resolve(&mut g, true);
            // A four-lore Time of Ice would itself be sacrificed at the
            // first SBA check. Observe its protection before that check.
            assert!(g.battlefield.contains(&s));
            assert_eq!(g.damage_on(s), 4);
            if yes {
                g.move_object_by_effect(a, G).unwrap();
            } else {
                ironsmith::apply_state_based_actions(&mut g).unwrap();
                assert!(!g.battlefield.contains(&a));
            }
            g.refresh_continuous_state().unwrap();
            ironsmith::apply_state_based_actions(&mut g).unwrap();
            assert!(!g.battlefield.contains(&s));
            continue;
        }
        let defer = c.id == 68960 && yes;
        let s = g.create_object_from_definition(&c.def, A, if defer { G } else { F });
        let key = g.object(s).unwrap().stable_id;
        let a = place(&mut g, A, &named("Elspeth Conquers Death"));
        let final_chapter = c.id == 68960 || yes;
        g.add_counters(a, CounterType::Lore, if final_chapter { 2 } else { 1 })
            .unwrap();
        let mut q = TriggerQueue::new();
        ironsmith::game_loop::add_lore_counters_and_check_chapters(&mut g, a, 1, &mut q).unwrap();
        ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        if final_chapter && !defer {
            g.create_object_from_definition(&unit(), A, G);
        }
        trig(&mut g, q, a, if defer { Some(s) } else { None }, 1);
        let mut q = resolve_chapter(&mut g);
        let x = g.find_object_by_stable_id(key).unwrap();
        assert!(g.battlefield.contains(&x));
        ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        let pending = q.entries.iter().filter(|e| e.source == x).count();
        let stacked = g
            .stack
            .iter()
            .filter(|e| e.is_ability && e.object_id == x)
            .count();
        assert_eq!(pending + stacked, usize::from(final_chapter));
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "attack" => attack_bonus(c),
        "combat" => combat(c),
        "stats" => stats(c),
        "vault" => vault(c),
        "bind" => bind(c),
        "cast" => cast(c),
        "beast" => beast(c),
        "late" => late(c),
        "saga" => saga(c),
        _ => unreachable!(),
    }
}
fn resolve_chapter(g: &mut GameState) -> TriggerQueue {
    use ironsmith::{
        PriorityLoopState, PriorityResponse, game_loop::apply_priority_response_with_dm,
    };
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    g.turn.priority_player = Some(A);
    for _ in 0..g.players_in_game() {
        apply_priority_response_with_dm(
            g,
            &mut q,
            &mut state,
            &PriorityResponse::PriorityAction(LegalAction::PassPriority),
            &mut First,
        )
        .unwrap();
    }
    g.refresh_continuous_state().unwrap();
    q
}
