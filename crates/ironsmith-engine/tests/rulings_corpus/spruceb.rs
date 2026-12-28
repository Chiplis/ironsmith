//! Compare legal declaration sets before and after adding combat costs or restrictions.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget as At, AttackerDeclaration, CombatState, DecisionMaker, StackEntry,
    StaticAbility as S, Step, Target, TriggerQueue, Until,
    combat_state::{declare_blockers, is_blocked},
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
    let route = name
        .to_ascii_lowercase()
        .replace([',', '\''], "")
        .replace(' ', "-");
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
// Choose a legal card even for a "may" search. The default picks the minimum (often zero).
struct Take(bool);
impl DecisionMaker for Take {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 && c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .take(c.max.unwrap_or(1).min(c.min.max(1)))
            .collect()
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if c.description.starts_with("Choose ") && c.description.contains("mode") {
            return vec![0];
        }
        First.decide_options(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        First.decide_targets(g, c)
    }
}
fn take(g: &mut GameState, accept: bool) {
    resolve_stack_entry_with(g, &mut Take(accept))
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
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
use ironsmith::{
    EffectContext, EffectExecutor,
    decisions::context::{OrderContext, SelectObjectsContext, SelectOptionsContext},
    effects::{DealDamageEffect, DestroyEffect},
};
fn kill(g: &mut GameState, x: ObjectId) {
    DestroyEffect::with_spec(ChooseSpec::SpecificObject(x))
        .execute(g, &mut EffectContext::new_default(x, A))
        .unwrap();
}
fn hit(g: &mut GameState, s: ObjectId, x: ObjectId, n: i32) {
    DealDamageEffect::new(n, ChooseSpec::SpecificObject(x))
        .execute(g, &mut EffectContext::new_default(s, A))
        .unwrap();
}
fn card(g: &mut GameState, name: &str, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(&named(name), p, z)
}
fn hand(g: &GameState) -> usize {
    g.player(A).unwrap().hand.len()
}
fn front(g: &mut GameState, c: &Case) -> ObjectId {
    place(g, A, &c.def)
}
fn begin(g: &mut GameState) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::BeginCombat);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn push(g: &mut GameState, d: &CardDefinition, ts: Vec<Target>) -> ObjectId {
    let x = g.create_object_from_definition(d, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(x, A).with_targets(ts));
    x
}
fn activate(g: &mut GameState, x: ObjectId) {
    let a = options(g, x)
        .into_iter()
        .next()
        .expect("payable activation");
    act(g, A, a, &mut First).unwrap();
}
#[derive(Default)]
struct Select {
    target: Option<ObjectId>,
    chooser: Option<PlayerId>,
    reverse: bool,
    orders: usize,
}
impl DecisionMaker for Select {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept && !self.reverse
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if self.reverse && c.min == 1 {
            if let Some(x) = c.options.iter().rev().find(|o| o.legal) {
                return vec![x.index];
            }
        }
        First.decide_options(g, c)
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.chooser = Some(c.player);
        if let Some(x) = self.target {
            if c.candidates.iter().any(|t| t.id == x && t.legal) {
                return vec![x];
            }
        }
        First.decide_objects(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(x) = self.target {
            if c.requirements
                .iter()
                .any(|r| r.legal_targets.contains(&Target::Object(x)))
            {
                return vec![Target::Object(x)];
            }
        }
        First.decide_targets(g, c)
    }
    fn decide_order(&mut self, g: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        self.orders += 1;
        self.chooser = Some(c.player);
        let mut ids = First.decide_order(g, c);
        if self.reverse {
            ids.reverse();
        }
        ids
    }
}
fn pick(g: &mut GameState, dm: &mut Select) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn knowledge(c: &Case) {
    for reverse in [false, true] {
        let mut g = GameState::new(vec!["Alice".into(), "Bob".into(), "Carol".into()], 20);
        g.turn.active_player = A;
        let third = PlayerId(2);
        for _ in 0..3 {
            g.create_object_from_definition(&unit(), B, L);
        }
        let x = body(&mut g, B);
        let mut ks = vec![g.object(x).unwrap().stable_id];
        if c.id == 68920 {
            let y = body(&mut g, B);
            change(&mut g, y, Modification::ChangeController(third));
            ks.push(g.object(y).unwrap().stable_id);
        }
        let s = enter(&mut g, c, A);
        resolve_event(&mut g, s);
        let q = step(&mut g, false);
        trig(&mut g, q, s, None, 1);
        assert_eq!(g.stack[0].targets.len(), ks.len());
        pick(
            &mut g,
            &mut Select {
                reverse,
                ..Default::default()
            },
        );
        let ids = ks
            .iter()
            .map(|&k| g.find_object_by_stable_id(k).unwrap())
            .collect::<Vec<_>>();
        let library = &g.player(B).unwrap().library;
        assert!(ids.iter().all(|i| library.contains(i)));
        let top = ids.contains(library.last().unwrap());
        let bounds = if top {
            (0, ids.len() - 1)
        } else {
            (3, 3 + ids.len() - 1)
        };
        for viewer in [A, third] {
            let known = g.known_library_positions(viewer, B);
            for id in &ids {
                assert_eq!(known.get(id), Some(&bounds));
            }
        }
    }
}
fn combat(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        match c.id {
            69042 | 69043 => {
                let s = front(&mut g, c);
                let base = power(&g, s);
                assert!(begin(&mut g).entries.is_empty());
                let a = card(&mut g, "Sol Ring", A, F);
                let q = begin(&mut g);
                trig(&mut g, q, s, None, 1);
                if yes {
                    card(&mut g, "Sol Ring", A, F);
                    card(&mut g, "Sol Ring", A, F);
                } else if c.id == 69042 {
                    g.move_object_by_effect(a, X).unwrap();
                }
                resolve(&mut g, true);
                if yes {
                    g.move_object_by_effect(a, X).unwrap();
                }
                assert_eq!(
                    power(&g, s),
                    base + if yes || c.id == 69043 { 2 } else { 0 }
                );
                assert_eq!(g.object_has_ability(s, &S::first_strike()), yes);
            }
            69183 => {
                let s = front(&mut g, c);
                let x = body(&mut g, A);
                let y = body(&mut g, A);
                change(
                    &mut g,
                    x,
                    Modification::SetColors(if yes {
                        Color::RED.union(Color::WHITE)
                    } else {
                        Color::RED
                    }),
                );
                let q = start(&mut g, &[s, x]);
                trig(&mut g, q, s, None, 1);
                resolve(&mut g, true);
                assert_eq!(power(&g, x), 4);
                assert_eq!(power(&g, y), 3);
                assert!(g.object_has_ability(x, &S::trample()));
                assert_eq!(g.is_tapped(x), !yes);
            }
            69207 | 69317 | 69702 => {
                let x = if c.id == 69317 {
                    place(&mut g, A, &c.faces[1])
                } else {
                    body(&mut g, A)
                };
                if c.id == 69207 {
                    let a = front(&mut g, c);
                    attach(&mut g, a, x);
                }
                if c.id == 69702 {
                    let a = place(&mut g, B, &c.def);
                    stage(&mut g, a, false, 0, vec![Target::Object(x)]);
                }
                let w = pw(&mut g, B);
                assert!(attack(&mut g.clone(), &[]).is_err());
                let t = if yes {
                    At::Planeswalker(w)
                } else {
                    At::Player(B)
                };
                attack(&mut g, &[(x, t.clone())]).unwrap();
                assert_eq!(g.combat.as_ref().unwrap().attackers[0].target, t);
            }
            69250 => {
                let s = front(&mut g, c);
                let x = body(&mut g, A);
                let y = body(&mut g, A);
                if yes {
                    g.tap(y);
                }
                let q = start(&mut g, &[x]);
                trig(&mut g, q, s, None, 1);
                assert!(g.battlefield.contains(&y));
                resolve(&mut g, true);
                assert!(g.battlefield.contains(&x));
                assert_eq!(g.battlefield.contains(&y), yes);
            }
            69252 => {
                let x = body(&mut g, A);
                let y = body(&mut g, if yes { A } else { B });
                spell(&mut g, &c.def, A, vec![Target::Object(x)]);
                hit(&mut g, x, y, 5);
                let mut q = TriggerQueue::new();
                ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut q).unwrap();
                ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                resolve(&mut g, true);
                assert_eq!(g.player(A).unwrap().life, if yes { 18 } else { 20 });
                assert_eq!(g.player(B).unwrap().life, if yes { 20 } else { 18 });
            }
            69308 => {
                let x = body(&mut g, A);
                let y = body(&mut g, A);
                let b = body(&mut g, B);
                grant(&mut g, x, S::flying());
                spell(&mut g, &c.def, A, vec![Target::Object(x)]);
                let q = start(&mut g, &[x, y]);
                trig(&mut g, q, x, Some(if yes { b } else { y }), 1);
                resolve(&mut g, true);
                assert!(legal(&g, &[]));
                assert!(legal(&g, &[(b, y)]));
                assert!(!legal(&g, &[(b, x)]));
            }
            69337 => {
                let s = front(&mut g, c);
                let x = body(&mut g, B);
                grant(&mut g, if yes { s } else { x }, S::first_strike());
                let p = power(&g, s);
                last(&mut g, s, vec![Target::Object(x)]);
                assert_eq!(g.damage_on(x), p as u32);
                assert_eq!(g.damage_on(s), 3);
            }
            69510 => {
                let s = place(&mut g, B, &c.def);
                let x = body(&mut g, A);
                if yes {
                    grant(&mut g, x, S::trample());
                }
                start(&mut g, &[x]);
                block(&mut g, &[]);
                last(&mut g, s, vec![Target::Object(x)]);
                assert!(is_blocked(g.combat.as_ref().unwrap(), x));
                damage(&mut g);
                assert_eq!(g.player(B).unwrap().life, if yes { 17 } else { 20 });
            }
            _ => unreachable!(),
        }
    }
}
fn hammer(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        let x = body(&mut g, A);
        let y = body(&mut g, B);
        if c.id == 69150 {
            let s = front(&mut g, c);
            let n = if yes { 6 } else { 3 };
            hit(&mut g, x, y, n);
            assert_eq!(g.damage_on(y), n as u32);
            let q = drain(&mut g);
            trig(&mut g, q, s, Some(x), yes as usize);
            if yes {
                resolve(&mut g, true);
                assert_eq!(g.damage_on(x), 2);
            }
        } else {
            for d in &c.faces {
                g.register_linked_face_definition(d);
            }
            let s = place(&mut g, A, &c.faces[1]);
            attach(&mut g, s, x);
            fund(&mut g, "1r");
            let a = options(&g, x).into_iter().next().unwrap();
            act(
                &mut g,
                A,
                a,
                &mut Select {
                    target: Some(y),
                    ..Default::default()
                },
            )
            .unwrap();
            assert!(g.object(s).unwrap().attached_to.is_none());
            assert_eq!(g.stack[0].targets, vec![Target::Object(y)]);
            if yes {
                g.move_object_by_effect(y, X).unwrap();
            }
            resolve(&mut g, true);
            assert_eq!(hand(&g), (!yes) as usize);
            if yes {
                assert!(g.battlefield.contains(&s));
                assert!(g.object(s).unwrap().attached_to.is_none());
            }
        }
    }
}
fn tokens(g: &GameState, t: Subtype) -> usize {
    g.battlefield
        .iter()
        .filter(|&&x| {
            g.current_has_subtype(x, t) && g.object(x).unwrap().kind == ironsmith::ObjectKind::Token
        })
        .count()
}
fn grave(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        match c.id {
            69034 => {
                let x = body(&mut g, A);
                let y = if yes {
                    card(&mut g, "Thassa, God of the Sea", A, G)
                } else {
                    g.create_object_from_definition(&unit(), A, G)
                };
                spell(&mut g, &c.def, A, vec![Target::Object(y)]);
                assert_eq!(g.damage_on(x), if yes { 0 } else { 3 });
            }
            69215 => {
                let s = front(&mut g, c);
                for _ in 0..if yes { 3 } else { 1 } {
                    g.create_object_from_definition(&unit(), A, G);
                }
                let e = Effect::move_to_zone(
                    ChooseSpec::All(ironsmith::ObjectFilter::permanent_card().in_zone(G)),
                    X,
                    false,
                );
                g.push_to_stack(StackEntry::ability(s, A, vec![e]));
                resolve(&mut g, true);
                assert!(g.player(A).unwrap().graveyard.is_empty());
                resolve_event(&mut g, s);
                assert_eq!(tokens(&g, Subtype::Zombie), 1);
            }
            69227 => {
                let x = body(&mut g, B);
                card(&mut g, if yes { "Murder" } else { "Forest" }, A, H);
                g.create_object_from_definition(&unit(), A, L);
                push(&mut g, &c.faces[1], vec![]);
                assert!(g.stack[0].targets.is_empty());
                resolve(&mut g, true);
                assert_eq!(hand(&g), 1);
                let mut q = drain(&mut g);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                assert_eq!(g.stack.len(), yes as usize);
                if yes {
                    assert_eq!(g.stack[0].targets, vec![Target::Object(x)]);
                    resolve(&mut g, true);
                    assert_eq!(g.damage_on(x), 3);
                }
            }
            69230 => {
                let s = enter(&mut g, c, A);
                let q = drain(&mut g);
                trig(&mut g, q, s, None, 1);
                assert!(g.stack[0].targets.is_empty());
                if yes {
                    card(&mut g, "Murder", A, G);
                }
                resolve(&mut g, true);
                assert_eq!(g.counter_count(s, PLUS), 2 * yes as u32);
                assert!(g.player(A).unwrap().graveyard.is_empty());
            }
            69243 | 69246 | 69247 => {
                let s = front(&mut g, c);
                let y = body(&mut g, B);
                body(&mut g, B);
                if c.id == 69247 {
                    spell(&mut g, &named("Murder"), A, vec![Target::Object(y)]);
                } else {
                    card(&mut g, "Murder", A, G);
                    if c.id == 69246 {
                        kill(&mut g, y);
                    }
                }
                let id = g.player(A).unwrap().graveyard[0];
                if c.id == 69243 {
                    let e = entry(&g, s, false, 0, vec![Target::Object(id)]);
                    g.push_to_stack(e);
                } else {
                    let q = drain(&mut g);
                    trig(&mut g, q, s, Some(id), 1);
                    if yes {
                        fund(&mut g, "1bb");
                    }
                }
                resolve(&mut g, yes || c.id != 69243);
                assert_eq!(g.stack.len(), yes as usize);
                if yes {
                    assert_eq!(
                        g.object(g.stack[0].object_id).unwrap().name.as_str(),
                        "Murder"
                    );
                } else {
                    assert!(g.player(A).unwrap().graveyard.contains(&id));
                    fund(&mut g, "1bb");
                    assert!(offer(&g, id).is_none());
                }
            }
            69333 => {
                front(&mut g, c);
                let x = body(&mut g, if yes { B } else { A });
                g.add_counters(x, CounterType::Slime, 2).unwrap();
                assert_eq!(power(&g, x), if yes { 1 } else { 3 });
                kill(&mut g, x);
                let mut q = drain(&mut g);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                if yes {
                    resolve(&mut g, true);
                }
                assert_eq!(tokens(&g, Subtype::Slug), yes as usize);
            }
            69586 => {
                // Published under Traveling Minister, the ruling explicitly names Undead Butler.
                let d = named("Undead Butler");
                let x = place(&mut g, A, &d);
                let minister = g.create_object_from_definition(&c.def, A, G);
                kill(&mut g, x);
                let q = drain(&mut g);
                trig(&mut g, q, x, None, 1);
                assert!(g.stack[0].targets.is_empty());
                resolve(&mut g, yes);
                let mut q = drain(&mut g);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                assert_eq!(g.stack.len(), yes as usize);
                if yes {
                    assert_eq!(g.stack[0].targets, vec![Target::Object(minister)]);
                    resolve(&mut g, true);
                    assert_eq!(hand(&g), 1);
                }
            }
            69589 => {
                let p = if yes { B } else { A };
                let x = body(&mut g, p);
                body(&mut g, A);
                body(&mut g, B);
                let s = front(&mut g, c);
                attach(&mut g, s, x);
                kill(&mut g, x);
                let mut q = TriggerQueue::new();
                ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut q).unwrap();
                ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                trig(&mut g, q, s, None, 1);
                let mut dm = Select::default();
                pick(&mut g, &mut dm);
                assert_eq!(dm.chooser, Some(p));
            }
            _ => unreachable!(),
        }
    }
}
fn actions(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        match c.id {
            69109 => {
                front(&mut g, c);
                let x = card(&mut g, "Sol Ring", A, H);
                if yes {
                    fund(&mut g, "1");
                }
                assert!(
                    !ironsmith::compute_legal_actions(&g, A)
                        .unwrap()
                        .contains(&LegalAction::PlayLand { land_id: x })
                );
                assert_eq!(offer(&g, x).is_some(), yes);
                if yes {
                    let a = offer(&g, x).unwrap();
                    act(&mut g, A, a, &mut First).unwrap();
                    resolve(&mut g, true);
                    assert!(
                        g.battlefield
                            .iter()
                            .any(|&i| g.object_has_card_type(i, T::Artifact)
                                && g.object_has_card_type(i, T::Land))
                    );
                }
            }
            69231 | 69232 => {
                let x = body(&mut g, A);
                let y = body(&mut g, B);
                assert!(options(&g, x).is_empty());
                let z = g.create_object_from_definition(&c.def, A, Zone::Stack);
                let n = if yes { 2 } else { 0 };
                g.push_to_stack(StackEntry::new(z, A).with_x(n));
                g.refresh_continuous_state().unwrap();
                activate(&mut g, x);
                assert!(g.is_tapped(x));
                resolve(&mut g, true);
                assert_eq!(g.stack.len(), 1);
                resolve(&mut g, true);
                assert_eq!(g.damage_on(y), n);
                assert_eq!(g.damage_on(x), n.saturating_sub(1));
                assert!(options(&g, y).is_empty());
            }
            69278 => {
                let s = front(&mut g, c);
                let a = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .filter(
                        |a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==s),
                    )
                    .last()
                    .unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                let mut d = named("Knights' Charge");
                if yes {
                    d.card.card_types.push(T::Kindred);
                    d.card.subtypes.push(Subtype::Knight);
                }
                fund(&mut g, "wb");
                let id = g.create_object_from_definition(&d, A, H);
                assert_eq!(offer(&g, id).is_some(), yes);
            }
            69384 => {
                if yes {
                    front(&mut g, c);
                }
                let a = card(&mut g, "Azure Mage", A, F);
                g.remove_summoning_sickness(a);
                let b = card(&mut g, "Jayemdae Tome", A, F);
                fund(&mut g, "1u");
                assert_eq!(!options(&g, a).is_empty(), yes);
                assert!(options(&g, b).is_empty());
                fund(&mut g, "2");
                assert!(!options(&g, b).is_empty());
            }
            69500 | 69503 => {
                let s = front(&mut g, c);
                let z = card(&mut g, "Class-F Shuttlecraft", A, F);
                g.add_counters(s, CounterType::Charge, if yes { 6 } else { 2 })
                    .unwrap();
                g.add_counters(z, CounterType::Charge, if yes { 6 } else { 5 })
                    .unwrap();
                assert!(!g.current_is_creature(s));
                assert_eq!(g.current_is_creature(z), yes);
                assert_eq!(g.object_has_ability(z, &S::flying()), yes);
            }
            69585 => {
                front(&mut g, c);
                let d = if yes {
                    named("Forest")
                } else {
                    named("Storm Crow")
                };
                if !yes {
                    mana(&mut g, &d);
                }
                let id = g.create_object_from_definition(&d, A, L);
                let available = |h: &GameState| {
                    if yes {
                        ironsmith::compute_legal_actions(h, A)
                            .unwrap()
                            .contains(&LegalAction::PlayLand { land_id: id })
                    } else {
                        offer(h, id).is_some()
                    }
                };
                assert!(available(&g));
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::BeginCombat);
                assert!(!available(&g));
            }
            69649 => {
                let s = front(&mut g, c);
                g.add_counters(
                    s,
                    CounterType::Named("landmark".into()),
                    if yes { 3 } else { 2 },
                )
                .unwrap();
                let e = entry(&g, s, true, 0, vec![]);
                g.push_to_stack(e);
                g.move_object_by_effect(s, X).unwrap();
                resolve(&mut g, true);
                assert_eq!(tokens(&g, Subtype::Treasure), if yes { 3 } else { 0 });
            }
            _ => unreachable!(),
        }
    }
}
fn choices(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        match c.id {
            69029 => {
                // Mirror Gallery lets both legendary replacements remain in play.
                card(&mut g, "Mirror Gallery", A, F);
                let s = front(&mut g, c);
                if yes {
                    front(&mut g, c);
                }
                for _ in 0..6 {
                    g.create_object_from_definition(&unit(), A, L);
                }
                let library = g.player(A).unwrap().library.clone();
                g.push_to_stack(StackEntry::ability(s, A, vec![Effect::draw(1)]));
                resolve(&mut g, true);
                assert_eq!(hand(&g), 1);
                assert_eq!(g.player(A).unwrap().library.len(), 5);
                assert_eq!(g.player(A).unwrap().library.last(), Some(&library[2]));
            }
            69350 | 69351 => {
                let mut d = unit();
                d.card.card_types.push(T::Artifact);
                let a = place(&mut g, A, &d);
                let b = body(&mut g, A);
                let mut d = unit();
                d.card.card_types.push(T::Enchantment);
                let e = place(&mut g, A, &d);
                let w = pw(&mut g, A);
                let land = card(&mut g, "Forest", A, F);
                if yes {
                    for x in [a, b, e, w] {
                        grant(&mut g, x, S::shroud());
                    }
                }
                push(&mut g, &c.def, vec![]);
                assert!(g.stack[0].targets.is_empty());
                pick(
                    &mut g,
                    &mut Select {
                        target: Some(b),
                        ..Default::default()
                    },
                );
                for x in [a, b, e, w, land] {
                    assert!(g.battlefield.contains(&x));
                }
            }
            69352 => {
                let mut dm = Select {
                    reverse: yes,
                    ..Default::default()
                };
                let land = card(&mut g, "Forest", A, F);
                push(&mut g, &c.def, vec![]);
                assert!(g.stack[0].targets.is_empty());
                for _ in 0..2 {
                    g.create_object_from_definition(&unit(), A, L);
                }
                pick(&mut g, &mut dm);
                assert!(g.player(A).unwrap().library.is_empty());
                if g.battlefield.contains(&land) {
                    assert_eq!(hand(&g), 1);
                    assert_eq!(g.player(A).unwrap().graveyard.len(), 2);
                } else {
                    assert_eq!(hand(&g), 3);
                }
            }
            69354 => {
                let s = enter(&mut g, c, A);
                resolve_event(&mut g, s);
                let t = *g
                    .battlefield
                    .iter()
                    .find(|&&i| g.current_has_subtype(i, Subtype::Food))
                    .unwrap();
                for _ in 0..5 {
                    g.create_object_from_definition(&unit(), A, L);
                }
                fund(&mut g, if yes { "2" } else { "1" });
                g.push_to_stack(StackEntry::ability(t, A, vec![Effect::sacrifice_source()]));
                resolve(&mut g, true);
                let q = drain(&mut g);
                trig(&mut g, q, s, None, 1);
                take(&mut g, true);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), yes as u32);
                assert_eq!(hand(&g), 1);
            }
            69415 => {
                let x = body(&mut g, B);
                let y = body(&mut g, B);
                push(&mut g, &c.def, vec![Target::Object(x)]);
                push(
                    &mut g,
                    &c.def,
                    vec![Target::Object(if yes { x } else { y })],
                );
                resolve(&mut g, true);
                assert_eq!(g.player(B).unwrap().life, 17);
                resolve(&mut g, true);
                assert_eq!(g.player(B).unwrap().life, if yes { 17 } else { 14 });
            }
            69422 => {
                let a = card(&mut g, "Sol Ring", B, F);
                let s = enter(&mut g, c, A);
                let q = drain(&mut g);
                trig(&mut g, q, s, None, 1);
                assert!(g.stack[0].targets.is_empty() && g.stack[0].chosen_modes.is_none());
                if yes {
                    fund(&mut g, "g");
                }
                resolve(&mut g, true);
                let mut q = drain(&mut g);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Take(true)).unwrap();
                assert_eq!(g.stack.len(), yes as usize);
                if yes {
                    assert_eq!(g.stack[0].chosen_modes, Some(vec![0]));
                    assert_eq!(g.stack[0].targets, vec![Target::Object(a)]);
                    resolve(&mut g, true);
                    assert!(!g.battlefield.contains(&a));
                }
            }
            69558 => {
                for n in ["Forest", "Island", "Swamp", "Plains", "Mountain", "Wastes"] {
                    card(&mut g, n, B, L);
                }
                push(&mut g, &c.def, vec![Target::Player(B)]);
                let mut dm = Select {
                    reverse: yes,
                    ..Default::default()
                };
                pick(&mut g, &mut dm);
                assert_eq!(g.player(B).unwrap().graveyard.len(), 3);
                assert_eq!(dm.chooser, Some(B));
                assert_eq!(dm.orders, 1);
            }
            69607 => {
                let s = front(&mut g, c);
                let x = card(&mut g, "Disenchant", A, H);
                fund(&mut g, "1w");
                let a = offer(&g, x).unwrap();
                act(
                    &mut g,
                    A,
                    a,
                    &mut Select {
                        target: Some(s),
                        ..Default::default()
                    },
                )
                .unwrap();
                let mut q = drain(&mut g);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                assert_eq!(g.stack.len(), 3);
                if yes {
                    g.stack.swap(1, 2);
                }
                resolve(&mut g, true);
                resolve(&mut g, true);
                assert!(!g.battlefield.contains(&s));
                assert_eq!(g.player(A).unwrap().life, 19);
            }
            69610 => {
                let x = g.create_object_from_definition(&unit(), B, H);
                let k = g.object(x).unwrap().stable_id;
                push(&mut g, &c.def, vec![Target::Player(B)]);
                take(&mut g, true);
                let y = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.current_controller(y), Some(A));
                if yes {
                    change(&mut g, y, Modification::ChangeController(B));
                }
                let mut q = step(&mut g, false);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                resolve(&mut g, true);
                assert_eq!(g.battlefield.contains(&y), yes);
                if yes {
                    assert!(g.object_has_ability(y, &S::haste()));
                }
            }
            69630 | 69635 => {
                let s = front(&mut g, c);
                let x = card(&mut g, "Sol Ring", A, L);
                let k = g.object(x).unwrap().stable_id;
                g.force_next_die_roll(20);
                let e = entry(&g, s, true, 0, vec![]);
                g.push_to_stack(e);
                take(&mut g, yes);
                let y = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.object(y).unwrap().zone, if yes { F } else { H });
                if !yes {
                    assert!(!g.is_publicly_revealed_hidden_card(y));
                }
            }
            69692 => {
                for _ in 0..if yes { 3 } else { 2 } {
                    g.create_object_from_definition(&unit(), A, G);
                }
                g.create_object_from_definition(&unit(), A, L);
                let s = enter(&mut g, c, A);
                let q = drain(&mut g);
                trig(&mut g, q, s, None, 1);
                assert!(g.stack[0].targets.is_empty());
                resolve(&mut g, true);
                assert_eq!(hand(&g), yes as usize);
                assert_eq!(
                    g.player(A).unwrap().graveyard.len(),
                    if yes { 0 } else { 2 }
                );
            }
            _ => unreachable!(),
        }
    }
}
fn transmute(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        let top = card(
            &mut g,
            if c.id == 69482 && yes {
                "Sol Ring"
            } else {
                "Mind Stone"
            },
            A,
            L,
        );
        let k = g.object(top).unwrap().stable_id;
        let s = card(
            &mut g,
            if c.id == 69482 {
                "Mind Stone"
            } else {
                "Sol Ring"
            },
            A,
            F,
        );
        let extra = if c.id == 69484 {
            // Keep the second artifact available for sacrifice without
            // letting the payment planner fund the supposedly unpaid case.
            let spare = card(&mut g, "Sol Ring", A, F);
            g.tap(spare);
            Some(spare)
        } else {
            None
        };
        let id = g.create_object_from_definition(&c.def, A, H);
        fund(&mut g, "uu");
        let a = offer(&g, id).unwrap();
        act(&mut g, A, a, &mut First).unwrap();
        assert!(g.battlefield.contains(&s));
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        assert!(g.stack[0].targets.is_empty());
        if yes && c.id != 69482 {
            fund(&mut g, "1");
        }
        take(&mut g, true);
        assert!(!g.battlefield.contains(&s));
        if let Some(other) = extra {
            assert!(g.battlefield.contains(&other));
        }
        let y = g.find_object_by_stable_id(k).unwrap();
        assert_eq!(
            g.object(y).unwrap().zone,
            if yes || c.id == 69482 { F } else { G }
        );
        assert_eq!(g.turn_store.turn_history.total_spells_cast_this_turn(), 1);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    }
}
fn gorger(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        if c.id == 69714 {
            let x = body(&mut g, A);
            let s = front(&mut g, c);
            attach(&mut g, s, x);
            card(&mut g, "Island", B, L);
            if yes {
                g.create_object_from_definition(&unit(), B, L);
            }
            let q = start(&mut g, &[x]);
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
            assert_eq!(power(&g, x), 4 + yes as i32);
            assert_eq!(g.player(B).unwrap().graveyard.len(), 1 + yes as usize);
            continue;
        }
        let x = card(&mut g, "Island", A, L);
        let key = g.object(x).unwrap().stable_id;
        if yes {
            card(&mut g, "Forest", A, L);
        }
        let s = enter(&mut g, c, A);
        let q = drain(&mut g);
        trig(&mut g, q, s, None, 1);
        assert_eq!(power(&g, s), 6);
        if c.id == 69708 && yes {
            kill(&mut g, s);
        }
        struct All;
        impl DecisionMaker for All {
            fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                c.can_accept
            }
            fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
                c.candidates
                    .iter()
                    .filter(|i| i.legal)
                    .map(|i| i.id)
                    .collect()
            }
        }
        resolve_stack_entry_with(&mut g, &mut All)
            .unwrap()
            .expect_complete();
        let y = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(g.object(y).unwrap().zone, X);
        assert!(g.player(A).unwrap().library.is_empty());
        if c.id != 69708 || !yes {
            assert_eq!(power(&g, s), 1 + yes as i32);
            g.move_object_by_effect(y, H).unwrap();
            assert_eq!(power(&g, s), 1 + yes as i32);
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "other" => other(c),
        "knowledge" => knowledge(c),
        "combat" => combat(c),
        "hammer" => hammer(c),
        "grave" => grave(c),
        "actions" => actions(c),
        "choices" => choices(c),
        "transmute" => transmute(c),
        "gorger" => gorger(c),
        _ => unreachable!(),
    }
}
use ironsmith::{
    PriorityLoopState, PriorityResponse,
    decision::GameProgress,
    decisions::context::DecisionContext,
    game_loop::{
        CastStage, apply_decision_context_with_dm as auto,
        apply_priority_response_with_dm as answer, try_drain_pending_trigger_events,
    },
};
fn perform(g: &mut GameState, a: LegalAction, x: u32, kick: bool, targets: &[Target]) {
    let mut q = TriggerQueue::new();
    let mut s = PriorityLoopState::new(g.players_in_game());
    let mut out = answer(
        g,
        &mut q,
        &mut s,
        &PriorityResponse::PriorityAction(a),
        &mut First,
    )
    .unwrap();
    for _ in 0..30 {
        if s.pending_activation.is_none()
            && s.pending_cast.is_none()
            && s.pending_method_selection.is_none()
        {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = out else {
            panic!("payment interrupted")
        };
        let response = if !targets.is_empty() && matches!(&ctx, DecisionContext::Targets(_)) {
            Some(PriorityResponse::Targets(targets.to_vec()))
        } else if matches!(&ctx,DecisionContext::Number(n) if n.is_x_value) {
            Some(PriorityResponse::XValue(x))
        } else if s
            .pending_cast
            .as_ref()
            .is_some_and(|p| p.stage == CastStage::ChoosingOptionalCosts)
        {
            Some(PriorityResponse::OptionalCosts(if kick {
                vec![(0, 1)]
            } else {
                vec![]
            }))
        } else {
            None
        };
        out = if let Some(r) = response {
            answer(g, &mut q, &mut s, &r, &mut First)
        } else {
            auto(g, &mut q, &mut s, &ctx, &mut First)
        }
        .unwrap();
    }
    assert!(
        s.pending_activation.is_none()
            && s.pending_cast.is_none()
            && s.pending_method_selection.is_none()
    );
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn other(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        match c.id {
            68806 => {
                let s = front(&mut g, c);
                g.create_object_from_definition(&unit(), A, G);
                let a = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==s))
                    .unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
                let id = card(&mut g, "Thieving Skydiver", A, H);
                fund(&mut g, if yes { "1u" } else { "u" });
                let a = offer(&g, id).unwrap();
                perform(&mut g, a, if yes { 1 } else { 0 }, yes, &[]);
                assert_eq!(g.stack[0].optional_costs_paid.was_kicked(), yes);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            }
            69182 => {
                let x = g.create_object_from_definition(&c.def, A, H);
                for _ in 0..if yes { 4 } else { 3 } {
                    body(&mut g, A);
                }
                fund(&mut g, "b");
                assert!(offer(&g, x).is_none());
                fund(&mut g, "b");
                let a = offer(&g, x).unwrap();
                struct All;
                impl DecisionMaker for All {
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        c.can_accept
                    }
                    fn decide_objects(
                        &mut self,
                        _: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        c.candidates
                            .iter()
                            .filter(|o| o.legal)
                            .map(|o| o.id)
                            .take(c.max.unwrap_or(4))
                            .collect()
                    }
                    fn decide_number(
                        &mut self,
                        _: &GameState,
                        c: &ironsmith::decisions::context::NumberContext,
                    ) -> u32 {
                        c.max.min(4)
                    }
                }
                act(&mut g, A, a, &mut All).unwrap();
                assert!(g.battlefield.is_empty());
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            }
            69300 => {
                let d = subject(
                    &json!({"route":"village-ironsmith-ironfang","faces":["Village Ironsmith","Ironfang"]}),
                );
                for f in d.iter().chain(c.faces.iter()) {
                    g.register_linked_face_definition(f);
                }
                let s = front(&mut g, c);
                let x = place(&mut g, A, &d[0]);
                if yes {
                    let mut wolf = unit();
                    wolf.card.subtypes.push(Subtype::Wolf);
                    place(&mut g, A, &wolf);
                }
                let q = step(&mut g, true);
                trig(&mut g, q, s, None, yes as usize);
                if yes {
                    resolve_stack_entry_with(&mut g, &mut First)
                        .unwrap()
                        .expect_complete();
                }
                assert_eq!(
                    g.current_name(x).as_deref(),
                    Some(if yes { "Ironfang" } else { "Village Ironsmith" })
                );
            }
            69389 => {
                if yes {
                    front(&mut g, c);
                }
                let x = card(&mut g, "Flexible Waterbender", A, F);
                g.tap(x);
                fund(&mut g, "1");
                assert_eq!(!options(&g, x).is_empty(), yes);
                let d = named("Benevolent River Spirit");
                let id = g.create_object_from_definition(&d, A, H);
                mana(&mut g, &d);
                fund(&mut g, "3");
                assert!(offer(&g, id).is_none());
                fund(&mut g, "1");
                assert!(offer(&g, id).is_some());
            }
            69402 => {
                struct Words(usize);
                impl DecisionMaker for Words {
                    fn decide_options(
                        &mut self,
                        _: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        for word in [
                            "Basic land type",
                            if self.0 == 0 { "Swamp" } else { "Island" },
                        ] {
                            if let Some(o) = c
                                .options
                                .iter()
                                .find(|o| o.legal && o.description.eq_ignore_ascii_case(word))
                            {
                                if word != "Basic land type" {
                                    self.0 += 1;
                                }
                                return vec![o.index];
                            }
                        }
                        vec![c.options.iter().find(|o| o.legal).unwrap().index]
                    }
                }
                let x = place(&mut g, A, &named("Bog Wraith"));
                let b = body(&mut g, B);
                card(&mut g, if yes { "Swamp" } else { "Island" }, B, F);
                let mut h = g.clone();
                start(&mut h, &[x]);
                assert_eq!(legal(&h, &[(b, x)]), !yes);
                push(&mut g, &c.def, vec![Target::Object(x)]);
                resolve_stack_entry_with(&mut g, &mut Words(0))
                    .unwrap()
                    .expect_complete();
                start(&mut g, &[x]);
                assert_eq!(legal(&g, &[(b, x)]), yes);
            }
            69572 => {
                let x = body(&mut g, A);
                let b = body(&mut g, B);
                let a = front(&mut g, c);
                let ty = if yes { Subtype::Gate } else { Subtype::Island };
                g.set_chosen_land_type(a, ty);
                attach(&mut g, a, x);
                let mut h = g.clone();
                start(&mut h, &[x]);
                assert!(legal(&h, &[(b, x)]));
                let land = card(&mut g, "Forest", B, F);
                change(&mut g, land, Modification::AddSubtypes(vec![ty]));
                start(&mut g, &[x]);
                assert!(!legal(&g, &[(b, x)]));
            }
            _ => unreachable!(),
        }
    }
}
