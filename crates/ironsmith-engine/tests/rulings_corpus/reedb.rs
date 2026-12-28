use super::myriad::{act, fund};
use super::*;
use Target::{Object as O, Player as P};
use Zone::{Battlefield as BF, Exile, Graveyard as GY, Hand, Library, Stack};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, CombatState, DecisionMaker, Effect,
    LegalAction, StackEntry, Step, Subtype, Target, TriggerQueue, apply_attacker_declarations,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, NumberContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
};
use ironsmith::{
    CardType::*,
    ChooseSpec, ColorSet, ManaCost, ManaSymbol, ObjectKind, StaticAbility, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    object::AttachmentTarget,
};
fn real(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace(',',"").replace([' ','\''],"-"),"faces":[n]}))
        .remove(0)
}
fn attack(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    let v = ids
        .iter()
        .map(|&x| {
            g.remove_summoning_sickness(x);
            AttackerDeclaration {
                creature: x,
                target: AttackTarget::Player(B),
            }
        })
        .collect::<Vec<_>>();
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut q = TriggerQueue::new();
    let mut state = CombatState::default();
    apply_attacker_declarations(g, &mut state, &mut q, &v).unwrap();
    g.combat = Some(state);
    q
}
fn sba(g: &mut GameState) {
    for _ in 0..6 {
        if !ironsmith::rules::state_based::apply_state_based_actions_with(g, &mut First).unwrap() {
            return;
        }
    }
    panic!("attachments not stable")
}
fn add(g: &mut GameState, d: &CardDefinition, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, p, z)
}
fn permanent(g: &mut GameState, n: &str, p: PlayerId) -> ObjectId {
    add(g, &real(n), p, BF)
}
fn put(g: &mut GameState, c: &Case) -> ObjectId {
    add(g, &c.def, A, BF)
}
fn body(p: i32, t: i32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(p, t))
        .build()
}
fn fill(g: &mut GameState, n: usize) {
    for _ in 0..n {
        add(g, &body(2, 2), A, Library);
    }
}
fn draw_count(g: &GameState) -> usize {
    g.player(A).unwrap().hand.len()
}
fn resolve(g: &mut GameState) {
    finish(g, &mut First);
}
fn finish(g: &mut GameState, dm: &mut impl DecisionMaker) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn stage(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) -> ObjectId {
    let s = add(g, d, p, Stack);
    g.push_to_stack(StackEntry::new(s, p).with_targets(ts));
    s
}
fn enter(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let s = stage(g, d, p, vec![]);
    let k = g.object(s).unwrap().stable_id;
    resolve(g);
    let x = g.find_object_by_stable_id(k).unwrap();
    assert!(g.battlefield.contains(&x));
    x
}
fn pend(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(
    g: &mut GameState,
    mut q: TriggerQueue,
    s: ObjectId,
    n: usize,
    dm: &mut impl DecisionMaker,
) {
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), n, "matching triggers");
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
}
fn trigger(g: &mut GameState, s: ObjectId, n: usize) {
    let q = pend(g);
    stack(g, q, s, n, &mut First);
}
fn program(g: &mut GameState, s: ObjectId, active: bool, n: usize, ts: Vec<Target>) {
    let (index, effects) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Triggered(t) if !active => Some((i, t.effects)),
            AbilityKind::Activated(t) if active => Some((i, t.effects)),
            _ => None,
        })
        .nth(n)
        .unwrap();
    let source = g.object(s).unwrap();
    g.push_to_stack(
        StackEntry::ability(s, A, effects)
            .with_source_info(source.stable_id, source.name.to_string())
            .with_ability_index(index)
            .with_targets(ts),
    );
}
fn activate(g: &mut GameState, s: ObjectId, dm: &mut impl DecisionMaker) {
    g.turn.priority_player = Some(A);
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==s))
        .expect("legal activation");
    act(g, A, a, dm).unwrap()
}
fn play(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let x = add(g, d, p, Hand);
    let k = g.object(x).unwrap().stable_id;
    g.turn.priority_player = Some(p);
    let a = ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
        .expect("legal cast");
    act(g, p, a, &mut First).unwrap();
    g.find_object_by_stable_id(k).unwrap()
}
#[derive(Default)]
struct Pick {
    ts: Vec<Target>,
    yes: bool,
    choice: Option<ObjectId>,
    who: Vec<PlayerId>,
    num: u32,
    last: bool,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.yes && c.can_accept
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        self.num.clamp(c.min, c.max)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.ts.is_empty() {
            First.decide_targets(g, c)
        } else {
            for t in &self.ts {
                assert!(c.requirements.iter().any(|r| r.legal_targets.contains(t)));
            }
            self.ts.clone()
        }
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.who.push(c.player);
        if let Some(x) = self.choice {
            assert!(c.candidates.iter().any(|i| i.id == x && i.legal));
            vec![x]
        } else if self.yes {
            First.decide_objects(g, c)
        } else {
            c.candidates
                .iter()
                .filter(|i| i.legal)
                .take(c.min)
                .map(|i| i.id)
                .collect()
        }
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if !self.yes && c.min == 0 {
            return vec![];
        }
        if self.last && c.description.to_lowercase().contains("replacement") {
            vec![c.options.iter().rev().find(|o| o.legal).unwrap().index]
        } else {
            First.decide_options(g, c)
        }
    }
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::Forever),
    );
    g.refresh_continuous_state().unwrap();
}
use CounterType::{Charge, PlusOnePlusOne as PLUS};
fn offered(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
}
fn step(g: &mut GameState, step: Step) -> TriggerQueue {
    g.turn.phase = match step {
        Step::EndCombat => Phase::Combat,
        Step::End => Phase::Ending,
        _ => Phase::Beginning,
    };
    g.turn.step = Some(step);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ObjectKind::Token)
        .collect()
}
fn damage(g: &mut GameState, s: ObjectId, t: ObjectId, n: i32) {
    g.push_to_stack(StackEntry::ability(
        s,
        A,
        vec![Effect::deal_damage(n, ChooseSpec::SpecificObject(t))],
    ));
    resolve(g);
}
fn prevent(c: &Case) {
    let mut results = vec![];
    for last in [false, true] {
        let g = &mut game();
        let s = put(g, c);
        let mut dm = Pick {
            yes: true,
            last,
            ..Default::default()
        };
        if c.id == 64947 {
            for _ in 0..6 {
                add(g, &body(2, 2), B, Library);
            }
            stage(g, &real("Mending Hands"), B, vec![P(B)]);
            resolve(g);
            let before = g.player(B).unwrap().graveyard.len();
            attack(g, &[s]);
            g.turn.step = Some(Step::CombatDamage);
            let co = g.combat.clone().unwrap();
            ironsmith::game_loop::execute_combat_damage_step_with_dm(g, &co, false, &mut dm);
            let n = g.counter_count(s, PLUS);
            assert_eq!(g.player(B).unwrap().graveyard.len() - before, n as usize);
            assert_eq!(g.player(B).unwrap().life, 20);
            results.push(n);
        } else {
            let mut d = body(2, 8);
            d.card.subtypes.push(Subtype::Dinosaur);
            let x = add(g, &d, A, BF);
            if c.id == 65797 {
                stage(g, &real("Healing Salve"), A, vec![O(x)]);
                g.stack.last_mut().unwrap().chosen_modes = Some(vec![1]);
                resolve(g);
            } else if last {
                put(g, c);
            }
            g.push_to_stack(StackEntry::ability(
                s,
                B,
                vec![Effect::deal_damage(6, ChooseSpec::SpecificObject(x))],
            ));
            finish(g, &mut dm);
            results.push(g.damage_on(x));
        }
    }
    results.sort_unstable();
    assert_eq!(
        results,
        match c.id {
            64947 => vec![1, 5],
            65797 => vec![0, 1],
            _ => vec![1, 1],
        }
    );
}
fn engine(c: &Case) {
    use ironsmith::special_actions::SpecialAction;
    let g = &mut game();
    let engine = permanent(g, "Damping Engine", B);
    put(g, c);
    let victim = creature(g, "Spare", 1, 1);
    creature(g, "Other", 2, 2);
    let id = add(g, &real("Forest"), A, Hand);
    let allowed = |g: &GameState| {
        ironsmith::compute_legal_actions(g, A)
            .unwrap()
            .contains(&LegalAction::PlayLand { land_id: id })
    };
    assert!(!allowed(g));
    let a=ironsmith::compute_legal_actions(g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::SpecialAction(SpecialAction::IgnoreSourceEffect{source_id,..})if *source_id==engine)).unwrap();
    act(
        g,
        A,
        a,
        &mut Pick {
            choice: Some(victim),
            yes: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(!g.battlefield.contains(&victim));
    assert!(allowed(g));
    assert!(g.stack.is_empty());
}
fn proliferate(c: &Case) {
    use ironsmith::decisions::{context::ProliferateContext, specs::ProliferateResponse};
    struct Pro(ObjectId, usize);
    impl DecisionMaker for Pro {
        fn decide_proliferate(
            &mut self,
            _: &GameState,
            c: &ProliferateContext,
        ) -> ProliferateResponse {
            assert!(c.eligible_permanents.iter().any(|x| x.0 == self.0));
            self.1 += 1;
            ProliferateResponse {
                permanents: vec![self.0],
                players: vec![],
            }
        }
    }
    for alt in [false, true] {
        let g = &mut game();
        let s = put(g, c);
        let walker = |t| {
            CardDefinitionBuilder::new(CardId::new(), "Walker")
                .card_types(vec![Planeswalker])
                .subtypes(vec![t])
                .loyalty(3)
                .build()
        };
        let x = add(g, &walker(Subtype::Jace), A, BF);
        g.add_counters(x, Charge, 1).unwrap();
        program(g, s, true, 0, vec![]);
        add(
            g,
            &walker(if alt { Subtype::Chandra } else { Subtype::Jace }),
            A,
            BF,
        );
        let mut dm = Pro(x, 0);
        finish(g, &mut dm);
        assert_eq!(dm.1, 1 + usize::from(alt));
        assert_eq!(g.counter_count(x, Charge), 2 + u32::from(alt));
    }
}
fn combat(c: &Case) {
    for alt in [false, true] {
        let g = &mut game();
        let s = put(g, c);
        match c.id {
            65298 => {
                let x = creature(g, "Other", 2, 2);
                fill(g, 2);
                g.set_soulbond_pair(s, x);
                g.refresh_continuous_state().unwrap();
                let donor = if alt { s } else { x };
                let other = if alt { x } else { s };
                let blocker = add(g, &body(6, 6), B, BF);
                attack(g, &[donor, other]);
                g.turn.step = Some(Step::DeclareBlockers);
                let mut state = g.combat.clone().unwrap();
                ironsmith::combat_state::declare_blockers(g, &mut state, vec![(blocker, other)])
                    .unwrap();
                g.combat = Some(state);
                g.turn.step = Some(Step::CombatDamage);
                let co = g.combat.clone().unwrap();
                let events = ironsmith::execute_combat_damage_step(g, &co, false);
                let mut q = TriggerQueue::new();
                ironsmith::queue_combat_damage_triggers(g, &events, &mut q);
                sba(g);
                assert!(!g.battlefield.contains(&other));
                assert_eq!(q.entries.len(), 1);
                put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
                resolve(g);
                assert_eq!(draw_count(g), 1);
            }
            65303 => {
                g.move_object_by_effect(s, GY).unwrap();
                let x = creature(g, "Attacker", 2, 2);
                if !alt {
                    stage(g, &c.def, A, vec![]);
                    resolve(g);
                }
                attack(g, &[x]);
                if alt {
                    stage(g, &c.def, A, vec![]);
                    resolve(g);
                }
                assert!(g.is_tapped(x));
                g.next_turn();
                g.next_turn();
                g.turn.phase = Phase::Beginning;
                g.turn.step = Some(Step::Untap);
                ironsmith::turn::execute_untap_step(g);
                assert_eq!(g.is_tapped(x), alt);
            }
            65564 => {
                g.add_counters(s, PLUS, 6).unwrap();
                let attacker = if alt {
                    s
                } else {
                    creature(g, "Attacker", 3, 4)
                };
                if !alt {
                    change(g, s, Modification::ChangeController(B));
                }
                attack(g, &[attacker]);
                let mut state = g.combat.take().unwrap();
                if !alt {
                    g.turn.step = Some(Step::DeclareBlockers);
                    ironsmith::combat_state::declare_blockers(g, &mut state, vec![(s, attacker)])
                        .unwrap();
                }
                g.combat = Some(state);
                g.remove_counters(s, PLUS, 6, None, None).unwrap();
                assert!(g.current_power(s).unwrap() < 6);
                assert!(ironsmith::combat_state::is_attacking(
                    g.combat.as_ref().unwrap(),
                    attacker
                ));
                if !alt {
                    assert!(ironsmith::combat_state::is_blocked(
                        g.combat.as_ref().unwrap(),
                        attacker
                    ));
                }
            }
            _ => {
                let x = creature(g, "Attacker", 2, 3);
                let q = attack(g, &[x]);
                stack(g, q, s, 1, &mut First);
                resolve(g);
                if alt {
                    g.mark_damage(x, 3);
                    sba(g);
                }
                let q = step(g, Step::EndCombat);
                let mut q = q;
                put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
                while !g.stack.is_empty() {
                    resolve(g);
                }
                assert_eq!(g.player(A).unwrap().graveyard.len(), usize::from(alt));
                if !alt {
                    assert!(g.is_phased_out(x));
                }
            }
        }
    }
}
fn station(c: &Case) {
    for alt in [false, true] {
        let g = &mut game();
        let s = put(g, c);
        let x = creature(g, "Pilot", 2, 5);
        let ship = permanent(g, "Transwarp Hub", A);
        g.tap(s);
        activate(
            g,
            ship,
            &mut Pick {
                yes: true,
                choice: Some(x),
                ..Default::default()
            },
        );
        assert!(g.is_tapped(x));
        assert_eq!(g.current_power(x), Some(2));
        if alt {
            g.move_object_by_effect(if c.id == 65355 { x } else { s }, GY)
                .unwrap();
        }
        resolve(g);
        assert_eq!(
            g.counter_count(ship, Charge),
            if alt && c.id != 65355 { 2 } else { 5 }
        );
        if c.id == 65357 {
            g.untap(x);
            attack(g, &[x]);
            let co = g.combat.clone().unwrap();
            g.turn.step = Some(Step::CombatDamage);
            ironsmith::execute_combat_damage_step(g, &co, false);
            assert_eq!(g.player(B).unwrap().life, if alt { 18 } else { 15 });
            assert_eq!(g.current_power(x), Some(2));
        }
    }
}
fn land(c: &Case) {
    for alt in [false, true] {
        let g = &mut game();
        let s = put(g, c);
        if c.id == 65390 {
            let x = permanent(g, "Forest", A);
            assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
            g.refresh_continuous_state().unwrap();
            fund(g, "1g");
            activate(g, x, &mut First);
            resolve(g);
            let ids = tokens(g);
            assert_eq!(ids.len(), 1);
            let t = ids[0];
            assert_eq!(g.current_name(t).as_deref(), Some("Tarmogoyf"));
            assert!(g.current_has_subtype(t, Subtype::Lhurgoyf));
            assert_eq!(
                g.object(t).unwrap().mana_cost_owned().unwrap().mana_value(),
                2
            );
            if alt {
                add(g, &real("Forest"), B, GY);
                add(g, &body(2, 2), A, GY);
            }
            assert_eq!(
                (g.current_power(t), g.current_toughness(t)),
                if alt {
                    (Some(2), Some(3))
                } else {
                    (Some(0), Some(1))
                }
            );
        } else {
            use ironsmith::ability::ActivatedAbilityRuntimeExt;
            for col in [
                ColorSet::WHITE,
                ColorSet::BLUE,
                ColorSet::BLACK,
                ColorSet::RED,
                ColorSet::GREEN,
                ColorSet::RED,
            ] {
                if !alt && col == ColorSet::GREEN {
                    continue;
                }
                let mut d = body(2, 3);
                d.card.mana_cost = Some(ManaCost::from_symbols(vec![if col == ColorSet::RED {
                    ManaSymbol::Red
                } else if col == ColorSet::GREEN {
                    ManaSymbol::Green
                } else if col == ColorSet::BLUE {
                    ManaSymbol::Blue
                } else if col == ColorSet::BLACK {
                    ManaSymbol::Black
                } else {
                    ManaSymbol::White
                }]));
                add(g, &d, A, BF);
            }
            let i = g
                .current_abilities(s)
                .unwrap()
                .into_iter()
                .enumerate()
                .filter_map(|(i, a)| match a.kind {
                    AbilityKind::Activated(t) if t.is_runtime_mana_ability(g, s, A) => Some(i),
                    _ => None,
                })
                .last()
                .unwrap();
            fund(g, "1");
            ironsmith::special_actions::perform_activate_mana_ability(g, A, s, i, &mut First)
                .unwrap();
            let p = &g.player(A).unwrap().mana_pool;
            assert_eq!(
                (p.red, p.blue, p.black, p.white, p.green),
                (1, 1, 1, 1, u64::from(alt))
            );
        }
    }
}
fn tomb(c: &Case) {
    for twice in [false, true] {
        let g = &mut game();
        let s = add(g, &c.faces[1], A, BF);
        for _ in 0..if twice { 2 } else { 1 } {
            g.untap(s);
            activate(g, s, &mut First);
            assert!(g.stack[0].targets.is_empty());
            resolve(g);
        }
        let a = add(g, &real("Ornithopter"), A, GY);
        let b = add(g, &real("Ornithopter"), A, GY);
        let d = add(g, &real("Ornithopter"), A, GY);
        g.turn.priority_player = Some(A);
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        assert!(offered(g, a).is_none());
        g.turn.phase = Phase::NextMain;
        g.turn.step = None;
        for id in [a, b] {
            let k = g.object(id).unwrap().stable_id;
            let Some(legal) = offered(g, id) else {
                assert_eq!(id, b);
                assert!(!twice);
                break;
            };
            assert!(twice || id == a);
            act(g, A, legal, &mut First).unwrap();
            assert!(g.current_has_subtype(g.stack[0].object_id, Subtype::Vampire));
            resolve(g);
            let x = g.find_object_by_stable_id(k).unwrap();
            assert!(g.current_has_subtype(x, Subtype::Vampire));
            assert!(g.current_has_subtype(x, Subtype::Thopter));
            assert_eq!(g.counter_count(x, CounterType::Finality), 1);
            g.turn.priority_player = Some(A);
        }
        assert!(offered(g, d).is_none());
    }
}
fn tasha(c: &Case) {
    for alt in [false, true] {
        let g = &mut game();
        let s = put(g, c);
        if c.id == 65404 {
            let n = g.current_power(s);
            if alt {
                g.add_counters(s, PLUS, 3).unwrap();
            }
            let id = g.move_object_by_effect(s, GY).unwrap();
            let _ = pend(g);
            fund(g, "2r");
            activate(g, id, &mut First);
            resolve(g);
            let t = tokens(g);
            assert_eq!(t.len(), 1);
            assert_eq!(g.current_power(t[0]), n);
            assert_eq!(g.counter_count(t[0], PLUS), 0);
        } else {
            let id = add(g, &real("Sacred Nectar"), B, Exile);
            g.add_counters(id, CounterType::Page, 1).unwrap();
            program(g, s, true, 1, vec![]);
            finish(
                g,
                &mut Pick {
                    yes: alt,
                    ..Default::default()
                },
            );
            assert_eq!(
                g.stack.iter().filter(|e| !e.is_ability).count(),
                usize::from(alt)
            );
            if !alt {
                assert!(g.exile.contains(&id));
                assert!(offered(g, id).is_none());
            } else {
                while !g.stack.is_empty() {
                    resolve(g);
                }
                assert_eq!(g.player(A).unwrap().life, 24);
            }
        }
    }
}
fn goblins(c: &Case) {
    for alt in [false, true] {
        let g = &mut game();
        let s = put(g, c);
        for _ in 0..4 {
            add(g, &body(1, 1), B, Hand);
        }
        let x = permanent(g, "Goblin Piker", A);
        program(g, s, false, 0, vec![P(B)]);
        if alt {
            g.move_object_by_effect(x, GY).unwrap();
        }
        struct Reveal(usize);
        impl DecisionMaker for Reveal {
            fn view_cards(
                &mut self,
                _: &GameState,
                p: PlayerId,
                ids: &[ObjectId],
                c: &ironsmith::decisions::context::ViewCardsContext,
            ) {
                if p == A && c.public {
                    self.0 = self.0.max(ids.len());
                }
            }
            fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
                First.decide_objects(g, c)
            }
        }
        let mut dm = Reveal(0);
        finish(g, &mut dm);
        assert_eq!(dm.0, if alt { 1 } else { 2 });
        assert_eq!(g.exile.len(), 1);
    }
}
fn wither(c: &Case) {
    for alt in [false, true] {
        let g = &mut game();
        let s = put(g, c);
        let aura = permanent(g, "Spirit Link", A);
        let y = creature(g, "Attacker", 1, 3);
        assert!(g.attach_object_to_target(aura, AttachmentTarget::Object(y)));
        g.refresh_continuous_state().unwrap();
        if alt {
            change(g, y, Modification::AddAbility(StaticAbility::wither()));
        }
        damage(g, y, s, 1);
        assert_eq!(g.damage_on(s), u32::from(!alt));
        assert_eq!(g.counter_count(s, CounterType::MinusOneMinusOne), 0);
        trigger(g, aura, 1);
        resolve(g);
        assert_eq!(g.player(A).unwrap().life, 21);
    }
}
fn copies(c: &Case) {
    for alt in [false, true] {
        let g = &mut game();
        let s = put(g, c);
        fill(g, 6);
        let name = if alt {
            "Arcbound Worker"
        } else {
            "Wall of Omens"
        };
        let mut donor = real(name);
        if !alt {
            donor.card.card_types.push(Artifact);
        }
        let original = add(g, &donor, A, BF);
        let x = if c.id == 65792 {
            original
        } else {
            let e = ironsmith::effects::CreateTokenCopyEffect::one(ChooseSpec::SpecificObject(
                original,
            ));
            g.push_to_stack(StackEntry::ability(s, A, vec![Effect::new(e)]));
            resolve(g);
            tokens(g)[0]
        };
        let _ = pend(g);
        g.add_counters(x, PLUS, 3).unwrap();
        change(g, x, Modification::AddAbility(StaticAbility::flying()));
        program(g, s, true, 0, vec![O(x)]);
        resolve(g);
        let t = tokens(g).into_iter().find(|&i| i != x).unwrap();
        assert_eq!(g.current_name(t).as_deref(), Some(name));
        assert!(!g.object_has_ability(t, &StaticAbility::flying()));
        assert_eq!(g.counter_count(t, PLUS), u32::from(alt));
        if !alt {
            trigger(g, t, 1);
            resolve(g);
            assert_eq!(draw_count(g), 1);
        }
    }
}
fn ability(c: &Case) {
    for alt in [false, true] {
        let g = &mut game();
        let s = put(g, c);
        fill(g, 5);
        if c.id == 65524 {
            let x = creature(g, "Donor", 2, 5);
            let kind = if alt { PLUS } else { CounterType::Vigilance };
            g.add_counters(x, kind.clone(), 3).unwrap();
            fund(g, "3");
            activate(g, s, &mut First);
            assert_eq!(g.counter_count(x, kind), 0);
            resolve(g);
            assert!(g.player(A).unwrap().graveyard.len() >= 2);
        } else {
            let d = real(if alt {
                "Hollow One"
            } else {
                "Street Wraith"
            });
            let source = add(g, &d, A, Hand);
            if alt {
                fund(g, "2");
            }
            activate(g, source, &mut First);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1, "cycling cost, artifact={alt}");
            let id = g.stack[0].target_id();
            fund(g, "ur");
            g.remove_summoning_sickness(s);
            let legal = ironsmith::compute_legal_actions(g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==s));
            assert_eq!(legal.is_some(), alt);
            if let Some(a) = legal {
                act(
                    g,
                    A,
                    a,
                    &mut Pick {
                        ts: vec![O(id)],
                        yes: true,
                        ..Default::default()
                    },
                )
                .unwrap();
                resolve(g);
                assert_eq!(g.stack.len(), 2);
                resolve(g);
                resolve(g);
                assert_eq!(draw_count(g), 2);
            }
        }
    }
}
fn unity(c: &Case) {
    for alt in [false, true] {
        let g = &mut game();
        let s = put(g, c);
        if c.id == 65540 {
            let id = add(
                g,
                &real(if alt {
                    "Street Wraith"
                } else {
                    "Grizzly Bears"
                }),
                A,
                BF,
            );
            g.remove_summoning_sickness(id);
            g.refresh_continuous_state().unwrap();
            let option = ironsmith::compute_legal_actions(g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==id));
            assert_eq!(option.is_some(), alt);
            if let Some(a) = option {
                act(g, A, a, &mut First).unwrap();
                assert_eq!(g.player(A).unwrap().mana_pool.black, 1);
            }
        } else {
            for t in [
                Subtype::Bear,
                Subtype::Bear,
                Subtype::Bear,
                Subtype::Ally,
                Subtype::Wizard,
                Subtype::Warrior,
            ] {
                let mut d = body(2, 2);
                d.card.subtypes.push(if !alt && t != Subtype::Ally {
                    Subtype::Bear
                } else {
                    t
                });
                add(g, &d, A, Library);
            }
            program(g, s, true, 0, vec![]);
            resolve(g);
            assert_eq!(draw_count(g), if alt { 2 } else { 1 });
            if !alt {
                assert!(g.current_has_subtype(g.player(A).unwrap().hand[0], Subtype::Ally));
            }
        }
    }
}
fn amount(c: &Case) {
    for n in [0, 2, 4] {
        let g = &mut game();
        if c.id == 65550 {
            fill(g, 4);
            stage(g, &c.def, A, vec![]);
            for _ in 0..n {
                add(g, &body(1, 1), B, Hand);
            }
            resolve(g);
            assert_eq!(
                draw_count(g),
                if n == 0 {
                    0
                } else if n == 4 {
                    3
                } else {
                    2
                }
            );
        } else {
            let x = add(g, &body(4, 7), B, BF);
            let id = add(g, &c.def, A, Hand);
            fund(g, "2w");
            activate(
                g,
                id,
                &mut Pick {
                    ts: vec![O(x)],
                    yes: true,
                    ..Default::default()
                },
            );
            for _ in 0..n {
                creature(g, "Ally", 1, 1);
            }
            resolve(g);
            assert_eq!(g.damage_on(x), n);
        }
    }
}
fn exile(c: &Case) {
    if c.id == 65563 {
        struct Kick(bool, Vec<Target>);
        impl DecisionMaker for Kick {
            fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                self.0 && c.can_accept
            }
            fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
                if let Some(o) = c
                    .options
                    .iter()
                    .find(|o| o.legal && o.description.to_lowercase().contains("kicker"))
                {
                    if self.0 {
                        return vec![o.index];
                    }
                    if c.min == 0 {
                        return vec![];
                    }
                }
                First.decide_options(g, c)
            }
            fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
                self.1 = c.requirements[0].legal_targets.clone();
                vec![self.1.last().unwrap().clone()]
            }
        }
        for kick in [false, true] {
            let g = &mut game();
            let xs = [Artifact, Enchantment, Land, Creature].map(|t| {
                let d = CardDefinitionBuilder::new(CardId::new(), "Target")
                    .card_types(vec![t])
                    .power_toughness(PowerToughness::fixed(2, 5))
                    .build();
                add(g, &d, B, BF)
            });
            let s = add(g, &c.def, A, Hand);
            fund(g, if kick { "2bg" } else { "1g" });
            let action = offered(g, s).unwrap();
            let mut dm = Kick(kick, vec![]);
            act(g, A, action, &mut dm).unwrap();
            assert_eq!(g.stack[0].optional_costs_paid.was_kicked(), kick);
            for (x, ok) in xs.into_iter().zip([true, true, false, kick]) {
                assert_eq!(
                    dm.1.contains(&O(x)),
                    ok,
                    "announced targets {kick:?} {xs:?} {:?}",
                    dm.1
                );
            }
            let O(chosen) = dm.1.last().unwrap() else {
                unreachable!()
            };
            let key = g.object(*chosen).unwrap().stable_id;
            resolve(g);
            assert!(g.exile.contains(&g.find_object_by_stable_id(key).unwrap()));
        }
    } else {
        let g = &mut game();
        let s = put(g, c);
        for _ in 0..2 {
            add(g, &real("Ornithopter"), A, Library);
        }
        let (i, t) = g
            .current_abilities(s)
            .unwrap()
            .into_iter()
            .enumerate()
            .find_map(|(i, a)| match a.kind {
                AbilityKind::Triggered(t) => Some((i, t)),
                _ => None,
            })
            .unwrap();
        g.push_to_stack(
            StackEntry::ability(s, A, t.effects)
                .with_ability_index(i)
                .with_chosen_modes(Some(vec![1])),
        );
        resolve(g);
        assert_eq!(g.exile.len(), 2);
        let available: Vec<_> = g.exile.iter().filter_map(|&id| offered(g, id)).collect();
        assert_eq!(available.len(), 1);
        act(g, A, available[0].clone(), &mut First).unwrap();
        resolve(g);
        assert_eq!(g.exile.len(), 1);
        assert!(offered(g, g.exile[0]).is_none());
    }
}
fn box_draw(c: &Case) {
    for n in 1..=2 {
        let g = &mut game();
        fill(g, 10);
        add(g, &body(1, 1), A, Hand);
        for _ in 0..n {
            put(g, c);
        }
        let mut q = step(g, Step::Draw);
        ironsmith::turn::execute_draw_step(g).unwrap();
        assert_eq!(draw_count(g), 2);
        assert!(g.stack.is_empty());
        put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
        assert_eq!(g.stack.len(), n);
        for _ in 0..n {
            let previous = g.player(A).unwrap().hand.clone();
            resolve(g);
            assert_eq!(draw_count(g), 2);
            assert!(
                previous
                    .iter()
                    .all(|i| !g.player(A).unwrap().hand.contains(i))
            );
        }
        assert_eq!(
            g.turn_store.turn_history.cards_drawn_by_player(A) as usize,
            1 + 2 * n
        );
    }
}
fn realm(c: &Case) {
    struct Name(&'static str);
    impl DecisionMaker for Name {
        fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
            vec![
                c.options
                    .iter()
                    .find(|x| x.legal && x.description.to_lowercase().contains(self.0))
                    .unwrap()
                    .index,
            ]
        }
    }
    for enchant in [false, true] {
        let g = &mut game();
        let s = put(g, c);
        let x = creature(g, "Witness", 1, 1);
        let y = creature(g, "Token", 2, 2);
        g.object_mut(y).unwrap().kind = ObjectKind::Token;
        let q = step(g, Step::Upkeep);
        stack(g, q, s, 1, &mut First);
        finish(
            g,
            &mut Name(if enchant { "enchantment" } else { "creature" }),
        );
        assert_eq!(g.is_phased_out(s), enchant);
        assert_eq!(g.is_phased_out(x), !enchant);
        assert!(!g.is_phased_out(y));
    }
}
fn response(c: &Case) {
    for name in ["Spreading Seas", "Stone Rain", "Armageddon"] {
        let g = &mut game();
        fill(g, 2);
        let land = permanent(g, "Forest", A);
        let targeted = name != "Armageddon";
        let s = stage(
            g,
            &real(name),
            B,
            if targeted { vec![O(land)] } else { vec![] },
        );
        let id = add(g, &c.def, A, Hand);
        fund(g, "1u");
        let legal = offered(g, id);
        assert_eq!(legal.is_some(), targeted);
        if let Some(a) = legal {
            act(
                g,
                A,
                a,
                &mut Pick {
                    ts: vec![O(s)],
                    yes: true,
                    ..Default::default()
                },
            )
            .unwrap();
            resolve(g);
            assert!(g.stack.is_empty());
            assert_eq!(draw_count(g), 2);
            assert!(g.battlefield.contains(&land));
        }
    }
}
fn loyalty(c: &Case) {
    let g = &mut game();
    let s = put(g, c);
    fill(g, 5);
    match c.id {
        65656 => {
            program(g, s, true, 2, vec![]);
            resolve(g);
            assert_eq!(g.command_zone.len(), 1);
            let x = permanent(g, "Forest", B);
            permanent(g, "Island", B);
            let top = *g.player(A).unwrap().library.last().unwrap();
            let key = g.object(top).unwrap().stable_id;
            g.push_to_stack(StackEntry::ability(s, A, vec![Effect::draw(1)]));
            resolve(g);
            let mut q = pend(g);
            let new_id = g.find_object_by_stable_id(key).unwrap();
            struct Seen(ObjectId, ObjectId);
            impl DecisionMaker for Seen {
                fn decide_targets(&mut self, g: &GameState, _: &TargetsContext) -> Vec<Target> {
                    assert!(g.player(A).unwrap().hand.contains(&self.0));
                    vec![O(self.1)]
                }
            }
            put_triggers_on_stack_with_dm(g, &mut q, &mut Seen(new_id, x)).unwrap();
            assert_eq!(g.stack[0].targets, vec![O(x)]);
            resolve(g);
            assert!(!g.battlefield.contains(&x));
        }
        65671 => {
            g.add_counters(s, CounterType::Loyalty, 10).unwrap();
            for p in [A, B] {
                if p == B {
                    g.next_turn();
                }
                g.turn.active_player = p;
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::BeginCombat);
                activate(g, s, &mut First);
                resolve(g);
                g.turn.priority_player = Some(A);
                assert_eq!(g.loyalty_activations_this_turn(s), 1);
                assert!(
                    !ironsmith::compute_legal_actions(g, A)
                        .unwrap()
                        .iter()
                        .any(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==s))
                );
            }
        }
        _ => {
            program(g, s, true, 2, vec![]);
            resolve(g);
            let x = permanent(g, "Island", A);
            let y = permanent(g, "Mountain", B);
            add(g, &body(1, 1), B, Library);
            g.tap(x);
            g.tap(y);
            g.turn.active_player = B;
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Untap);
            ironsmith::turn::execute_untap_step(g);
            assert!(!g.is_tapped(x) && !g.is_tapped(y));
            g.turn.step = Some(Step::Draw);
            ironsmith::turn::execute_draw_step(g).unwrap();
            assert_eq!(g.player(B).unwrap().hand.len(), 1);
            assert_eq!(draw_count(g), 1);
            assert!(g.stack.is_empty());
        }
    }
}
fn wish(c: &Case) {
    for outside in [false, true] {
        let g = &mut game();
        let s = put(g, c);
        let x = add(
            g,
            &real("Forest"),
            A,
            if outside { Zone::OutsideGame } else { Library },
        );
        let key = g.object(x).unwrap().stable_id;
        if outside {
            stage(g, &real("Living Wish"), A, vec![]);
            resolve(g);
        } else {
            g.move_object_by_effect(x, Hand).unwrap();
        }
        let now = g.find_object_by_stable_id(key).unwrap();
        assert!(g.player(A).unwrap().hand.contains(&now));
        let id = g.move_object_by_effect(now, BF).unwrap();
        assert_eq!(g.object(id).unwrap().owner, A);
        activate(
            g,
            s,
            &mut Pick {
                ts: vec![O(id)],
                yes: true,
                ..Default::default()
            },
        );
        resolve(g);
        assert_eq!(
            g.player(A).unwrap().library[0],
            g.find_object_by_stable_id(key).unwrap()
        );
    }
}
fn tell(c: &Case) {
    for alt in [false, true] {
        let g = &mut game();
        let s = put(g, c);
        if c.id == 65734 {
            fill(g, 4);
            let price = if alt { 8 } else { 7 };
            let spell = CardDefinitionBuilder::new(CardId::new(), "Large spell")
                .card_types(vec![Artifact])
                .mana_cost(ManaCost::from_generic(price))
                .build();
            fund(g, &price.to_string());
            play(g, &spell, A);
            assert_eq!(g.stack.len(), 2);
            g.move_object_by_effect(s, GY).unwrap();
            resolve(g);
            assert_eq!(draw_count(g), 2);
            assert_eq!(g.player(B).unwrap().life, if alt { 12 } else { 20 });
        } else {
            let x = creature(g, "Target", 2, 3);
            program(g, s, false, 0, vec![O(x)]);
            if alt {
                g.tap(x);
            }
            struct Tap(bool);
            impl DecisionMaker for Tap {
                fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                    c.can_accept
                }
                fn decide_options(
                    &mut self,
                    g: &GameState,
                    c: &SelectOptionsContext,
                ) -> Vec<usize> {
                    if let Some(o) = c.options.iter().find(|o| {
                        o.legal
                            && o.description.to_lowercase().starts_with(if self.0 {
                                "untap"
                            } else {
                                "tap"
                            })
                    }) {
                        vec![o.index]
                    } else {
                        First.decide_options(g, c)
                    }
                }
            }
            finish(g, &mut Tap(alt));
            assert_eq!(g.is_tapped(x), !alt);
        }
    }
}
fn aperture(c: &Case) {
    for alt in [false, true] {
        let g = &mut game();
        let s = put(g, c);
        let d = if c.id == 65843 {
            real("Village Rites")
        } else {
            real("Grizzly Bears")
        };
        let x = add(g, &d, A, Library);
        fund(g, "5");
        activate(g, s, &mut First);
        resolve(g);
        g.turn.priority_player = Some(A);
        if c.id == 65843 {
            assert!(offered(g, x).is_none());
            let v = creature(g, "Sacrifice", 1, 1);
            let a = offered(g, x).unwrap();
            act(g, A, a, &mut First).unwrap();
            assert!(!g.battlefield.contains(&v));
        } else {
            let a = offered(g, x).unwrap();
            if c.id == 65841 {
                if alt {
                    g.shuffle_player_library(A);
                } else {
                    add(g, &body(1, 1), A, Library);
                }
                assert!(offered(g, x).is_none());
            } else {
                act(g, A, a, &mut First).unwrap();
                assert!(g.player(A).unwrap().library.is_empty());
                assert_eq!(g.stack.len(), 1);
                resolve(g);
                assert_eq!(g.battlefield.len(), 2);
            }
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "prevent" => prevent(c),
        "engine" => engine(c),
        "proliferate" => proliferate(c),
        "combat" => combat(c),
        "station" => station(c),
        "land" => land(c),
        "tomb" => tomb(c),
        "tasha" => tasha(c),
        "goblins" => goblins(c),
        "wither" => wither(c),
        "copies" => copies(c),
        "ability" => ability(c),
        "unity" => unity(c),
        "amount" => amount(c),
        "exile" => exile(c),
        "box" => box_draw(c),
        "realm" => realm(c),
        "response" => response(c),
        "loyalty" => loyalty(c),
        "wish" => wish(c),
        "tell" => tell(c),
        "aperture" => aperture(c),
        _ => unreachable!(),
    }
}
