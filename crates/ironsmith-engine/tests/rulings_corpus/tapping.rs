//! Tap transitions and costs, independent of an object’s initial tapped status.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    Ability, AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    ChooseSpec, ColorSet, CombatState, DecisionMaker, Effect, LegalAction, ManaCost, StackEntry,
    StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectObjectsContext, TargetsContext},
    game_loop::{
        build_target_assignments, check_and_apply_sbas,
        extract_target_requirements_from_program_with_modes, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    triggers::Trigger,
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
struct Pick(Vec<Target>, bool);
impl DecisionMaker for Pick {
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut v = vec![];
        for t in &self.0 {
            if let Target::Object(x) = t
                && c.candidates.iter().any(|v| v.legal && v.id == *x)
            {
                v.push(*x);
            }
        }
        if !v.is_empty() {
            v.truncate(c.max.unwrap_or(usize::MAX));
            return v;
        }
        if !self.1 && c.min == 0 {
            return vec![];
        }
        if self.1
            && let Some(v) = c.candidates.iter().find(|v| v.legal)
        {
            return vec![v.id];
        }
        First.decide_objects(g, c)
    }
    fn decide_number(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::NumberContext,
    ) -> u32 {
        if self.1 {
            c.max.min(3).max(c.min)
        } else {
            c.min
        }
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.1 && c.can_accept
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        // This script can also contain sacrifice choices and later targets.
        let mut out = Vec::new();
        for r in &c.requirements {
            let mut selected = self
                .0
                .iter()
                .copied()
                .filter(|t| r.legal_targets.contains(t) && !out.contains(t))
                .take(r.max_targets.unwrap_or(usize::MAX))
                .collect::<Vec<_>>();
            out.append(&mut selected);
        }
        out
    }
}
fn body(p: i32, t: i32) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(p, t))
}
fn named(r: &str, n: &str) -> CardDefinition {
    subject(&json!({"route":r,"faces":[n]})).remove(0)
}
fn put(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, p, Zone::Battlefield)
}
fn unit(g: &mut GameState, p: PlayerId, a: i32, b: i32) -> ObjectId {
    put(g, p, &body(a, b).build())
}
fn load(g: &mut GameState, p: PlayerId, z: Zone, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&body(1, 1).build(), p, z);
    }
}
fn refresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap();
}
fn attach(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    refresh(g);
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let id = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(id, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    refresh(g);
}
fn gone(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, Zone::Exile).unwrap();
    refresh(g);
}
fn resolve(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    refresh(g);
}
fn play(g: &mut GameState, e: StackEntry) {
    g.push_to_stack(e);
    resolve(g, &mut Pick(vec![], true));
}
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) -> StackEntry {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    let mut e = StackEntry::new(id, p).with_targets(ts);
    let req = extract_target_requirements_from_program_with_modes(
        g,
        d.spell_effect.as_ref().unwrap(),
        p,
        Some(id),
        None,
    );
    if req.len() > 1 {
        e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
    }
    e
}
fn ability(g: &GameState, x: ObjectId, trig: bool, last: bool, targets: Vec<Target>) -> StackEntry {
    let a = g.current_abilities(x).unwrap();
    let mut it = a.iter().enumerate().filter_map(|(i, a)| match &a.kind {
        AbilityKind::Activated(t) if !trig => Some((i, t.effects.clone())),
        AbilityKind::Triggered(t) if trig => Some((i, t.effects.clone())),
        _ => None,
    });
    let (i, e) = if last { it.last() } else { it.next() }.expect("ability");
    StackEntry::ability(x, A, e)
        .with_ability_index(i)
        .with_targets(targets)
}
fn drain(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn sba(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    check_and_apply_sbas(g, &mut q).unwrap();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue, ts: Vec<Target>) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut Pick(ts, true)).unwrap();
}
fn count(g: &mut GameState, s: ObjectId) -> usize {
    drain(g).entries.iter().filter(|t| t.source == s).count()
}
fn attack(g: &mut GameState, xs: &[ObjectId]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    let mut cs = CombatState::default();
    let mut q = TriggerQueue::new();
    let ds = xs
        .iter()
        .map(|&id| {
            g.remove_summoning_sickness(id);
            AttackerDeclaration {
                creature: id,
                target: AttackTarget::Player(B),
            }
        })
        .collect::<Vec<_>>();
    refresh(g);
    ironsmith::apply_attacker_declarations(g, &mut cs, &mut q, &ds).unwrap();
    g.combat = Some(cs);
    q
}
fn effect(g: &mut GameState, x: ObjectId, e: Effect) {
    let p = g.current_controller(x).unwrap();
    play(g, StackEntry::ability(x, p, vec![e]));
}
fn tap(g: &mut GameState, x: ObjectId) {
    effect(g, x, Effect::tap(ChooseSpec::SpecificObject(x)));
    assert!(g.is_tapped(x));
}
fn step(g: &mut GameState) {
    g.next_turn();
    assert_eq!(g.turn.active_player, B);
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Untap);
    ironsmith::turn::execute_untap_step(g);
}
fn trigger(c: &Case) {
    let g = &mut game();
    let s = put(g, if matches!(c.id, 72730 | 72732) { B } else { A }, &c.def);
    let mut gear = None;
    let x = match c.id {
        33285 | 33286 | 40023 | 61754 => {
            let t = unit(g, B, 2, 10);
            if c.id == 33285 {
                g.tap(t);
            }
            attach(g, s, t);
            assert_eq!(count(g, s), 0);
            g.untap(t);
            t
        }
        34551 | 76152 => {
            let d = named("emmara-soul-of-the-accord", "Emmara, Soul of the Accord");
            let t = put(g, A, &d);
            let mut q = attack(g, &[t]);
            q.entries.extend(drain(g).entries);
            assert_eq!(q.entries.iter().filter(|v| v.source == t).count(), 1);
            return;
        }
        55062 => put(g, B, &named("badlands", "Badlands")),
        72730 | 72732 => {
            let t = unit(g, A, 2, 6);
            if c.id == 72732 {
                change(g, t, Modification::AddAbility(StaticAbility::vigilance()));
                let q = attack(g, &[t]);
                assert!(!g.is_tapped(t));
                assert!(q.entries.is_empty());
            }
            t
        }
        74220 | 74221 => {
            let a = put(g, A, &named("bonesplitter", "Bonesplitter"));
            if c.id == 74221 {
                tap(g, s);
                attach(g, a, s);
                assert_eq!(count(g, s), 0);
                g.untap(s);
            } else {
                attach(g, a, s);
            }
            gear = Some(a);
            s
        }
        63698 => {
            tap(g, s);
            assert_eq!(count(g, s), 0);
            g.untap(s);
            let e = spell_permanent(g, &named("bonesplitter", "Bonesplitter"));
            gone(g, e);
            s
        }
        72071 => {
            let mut h = g.clone();
            let mut q = attack(&mut h, &[s]);
            q.entries.extend(drain(&mut h).entries);
            assert_eq!(q.entries.iter().filter(|e| e.source == s).count(), 1);
            let mut d = c.def.clone();
            d.abilities.push(Ability::static_ability(
                StaticAbility::enters_tapped_ability(),
            ));
            let t = spell_permanent(g, &d);
            assert!(g.is_tapped(t));
            assert_eq!(count(g, t), 0);
            s
        }
        _ => s,
    };
    if c.id == 3533 {
        load(g, A, Zone::Graveyard, 1);
    }
    let _ = drain(g);
    tap(g, x);
    let mut q = drain(g);
    q.entries.retain(|v| v.source == s);
    assert_eq!(q.entries.len(), 1, "first tap");
    tap(g, x);
    assert_eq!(count(g, s), 0, "retap is not a new event");
    if c.id == 74221 {
        stack(g, q, vec![]);
        gone(g, gear.unwrap());
        let n = g.battlefield.len();
        resolve(g, &mut Pick(vec![], true));
        assert_eq!(g.battlefield.len(), n);
    } else if matches!(
        c.id,
        74220
            | 20540
            | 40224
            | 61729
            | 72071
            | 45207
            | 35535
            | 72830
            | 32437
            | 55062
            | 63698
            | 22656
            | 72730
            | 72732
    ) {
        load(g, A, Zone::Library, 5);
        load(g, B, Zone::Library, 5);
        let n = g.battlefield.len();
        stack(g, q, vec![]);
        resolve(g, &mut Pick(vec![], true));
        match c.id {
            74220 | 20540 | 40224 => assert_eq!(g.battlefield.len(), n + 1),
            61729 | 45207 | 55062 => assert_eq!(g.player(B).unwrap().life, 19),
            72071 | 35535 => assert_eq!(g.player(A).unwrap().life, 21),
            72830 | 32437 => assert_eq!(g.counter_count(x, PLUS), 1),
            63698 | 22656 => assert_eq!(g.player(A).unwrap().hand.len(), 1),
            72730 | 72732 => assert_eq!(g.player(B).unwrap().hand.len(), 1),
            _ => unreachable!(),
        }
    }
}
fn spell_permanent(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let id = g.create_object_from_definition(d, A, Zone::Stack);
    let key = g.object(id).unwrap().stable_id;
    play(g, StackEntry::new(id, A));
    g.find_object_by_stable_id(key).unwrap()
}
fn entry(c: &Case) {
    let g = &mut game();
    let s = put(g, A, &c.def);
    if c.id == 2050 {
        put(g, A, &c.def);
        let x = spell_permanent(
            g,
            &body(1, 4)
                .with_ability(Ability::static_ability(
                    StaticAbility::enters_tapped_ability(),
                ))
                .build(),
        );
        assert!(g.is_tapped(x));
        let q = drain(g);
        assert_eq!(q.entries.len(), 2);
        stack(g, q, vec![]);
        resolve(g, &mut Pick(vec![], true));
        assert!(!g.is_tapped(x));
        g.tap(x);
        resolve(g, &mut Pick(vec![], true));
        assert!(!g.is_tapped(x));
        return;
    }
    let mut d = body(1, 3).subtypes(vec![Subtype::Elf]);
    if c.id == 17152 {
        d = d.with_ability(Ability::static_ability(
            StaticAbility::enters_tapped_ability(),
        ));
    }
    let x = spell_permanent(g, &d.build());
    assert_eq!(g.is_tapped(x), c.id == 17152);
    assert_eq!(count(g, x), 0);
    g.untap(x);
    if c.id == 17156 {
        put(g, A, &named("mirror-gallery", "Mirror Gallery"));
        put(g, A, &c.def);
    }
    refresh(g);
    tap(g, x);
    let q = drain(g);
    let n = if c.id == 17156 { 2 } else { 1 };
    assert_eq!(q.entries.len(), n);
    stack(g, q, vec![]);
    while !g.stack.is_empty() {
        resolve(g, &mut Pick(vec![], true));
    }
    assert!(!g.is_tapped(x));
    assert_eq!(g.counter_count(x, PLUS), n as u32);
    tap(g, x);
    assert_eq!(count(g, x), 0);
    if c.id == 17154 {
        gone(g, s);
        put(g, A, &c.def);
        refresh(g);
        g.untap(x);
        tap(g, x);
        let q = drain(g);
        assert_eq!(q.entries.len(), 1, "new Dionus grants a fresh trigger");
        stack(g, q, vec![]);
        resolve(g, &mut Pick(vec![], true));
        assert_eq!(g.counter_count(x, PLUS), 2);
        assert!(!g.is_tapped(x));
    }
}
fn spell_case(c: &Case) {
    for bad in [false, true] {
        let g = &mut game();
        load(g, A, Zone::Library, 6);
        let mut d = body(2, if c.id == 62190 { 1 } else { 7 })
            .with_trigger(Trigger::becomes_tapped(), vec![Effect::gain_life(1)]);
        if c.id == 69124 {
            d = d.card_types(vec![Artifact, Creature]);
        }
        let x = put(g, B, &d.build());
        let y = unit(g, B, 1, 8);
        let a = Target::Object(x);
        let b = Target::Object(y);
        if !matches!(c.id, 62190 | 69124) {
            g.tap(x);
        }
        let _ = drain(g);
        let ts = match c.id {
            15826 | 48497 | 53217 => vec![a, b],
            59992 | 64232 => vec![Target::Player(B)],
            42255 => vec![Target::Player(A), a],
            _ => vec![a],
        };
        if c.id == 12124 {
            // Addendum depends on when the spell was cast, even for an already tapped target.
            if bad {
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
            }
            let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
            fund(g, "2u");
            let cast = ironsmith::compute_legal_actions(g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
                .unwrap();
            act(g, A, cast, &mut Pick(ts, true)).unwrap();
            resolve(g, &mut Pick(vec![], true));
            assert_eq!(g.current_power(x), Some(-2));
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            assert_eq!(count(g, x), 0);
            step(g);
            assert_eq!(g.is_tapped(x), !bad);
            continue;
        }
        let mut e = spell(g, if c.id == 72208 { &c.faces[1] } else { &c.def }, A, ts);
        if c.id == 42255 {
            let mut paid = ironsmith::OptionalCostsPaid::from_costs(&c.def.optional_costs);
            paid.pay_times(0, 1);
            g.object_mut(e.object_id).unwrap().optional_costs_paid = paid.clone();
            e = e.with_optional_costs_paid(paid);
        }
        if c.id == 64232 {
            g.add_player_counters_with_source(A, CounterType::Energy, 3, None, None)
                .unwrap();
        }
        if c.id == 53217 || c.id == 16571 && bad {
            gone(g, x);
            if bad && c.id == 53217 {
                gone(g, y);
            }
        }
        if c.id == 64232 {
            g.push_to_stack(e);
            resolve(g, &mut Pick(vec![b], true));
        } else {
            play(g, e);
        }
        match c.id {
            15826 => assert_eq!(g.damage_on(y), 2),
            16571 | 53217 => {
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(!bad));
                if c.id == 53217 && !bad {
                    assert!(g.is_tapped(y));
                }
            }
            42255 => {
                assert_eq!(g.counter_count(x, CounterType::Stun), 1);
                assert_eq!(g.player(A).unwrap().hand.len(), 3);
            }
            48497 | 59992 => {
                let late = unit(g, B, 1, 1);
                g.tap(late);
                assert!(g.is_tapped(x) && g.is_tapped(y));
                step(g);
                assert!(g.is_tapped(x) && g.is_tapped(y));
                assert!(!g.is_tapped(late));
            }
            62190 | 69124 => {
                if c.id == 69124 {
                    assert_eq!(g.player(A).unwrap().hand.len(), 1);
                    assert!(!g.battlefield.contains(&x));
                } else {
                    assert!(g.is_tapped(x));
                }
                let q = sba(g);
                assert!(!g.battlefield.contains(&x));
                assert!(q.entries.iter().any(|v| v.source == x));
            }
            64232 => {
                assert!(g.is_tapped(x) && g.is_tapped(y));
                assert_eq!(g.counter_count(x, CounterType::Stun), 0);
                assert_eq!(g.counter_count(y, CounterType::Stun), 1);
            }
            72208 => {
                assert!(g.battlefield.iter().any(
                    |&i| g.object(i).unwrap().attached_to == Some(AttachmentTarget::Object(x))
                ));
                assert_eq!(g.current_power(x), Some(1));
            }
            _ => unreachable!(),
        }
        if !matches!(c.id, 16571 | 53217) {
            break;
        }
    }
}
fn aura(c: &Case) {
    for tapped in [true, false] {
        let g = &mut game();
        let x = unit(g, B, 2, 7);
        if tapped {
            g.tap(x);
        }
        let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let key = g.object(s).unwrap().stable_id;
        let e = StackEntry::new(s, A).with_targets(vec![Target::Object(x)]);
        play(g, e);
        let id = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(
            g.object(id).unwrap().attached_to,
            Some(AttachmentTarget::Object(x))
        );
        let q = drain(g);
        stack(g, q, vec![]);
        while !g.stack.is_empty() {
            resolve(g, &mut Pick(vec![], true));
        }
        let persistent = !matches!(c.id, 12395);
        let does_tap = !matches!(c.id, 13112 | 47959);
        assert_eq!(g.is_tapped(x), tapped || does_tap);
        if persistent {
            g.tap(x);
            step(g);
            assert!(g.is_tapped(x));
        } else {
            assert_eq!(g.current_power(x), Some(22));
        }
    }
}
fn activate(c: &Case) {
    for already in [false, true] {
        let g = &mut game();
        let s = put(g, A, &c.def);
        let x = if matches!(c.id, 1373 | 29466) {
            unit(g, A, 2, 6)
        } else {
            s
        };
        let mut choice = vec![];
        if c.id == 1373 {
            let eq = put(g, A, &named("bonesplitter", "Bonesplitter"));
            attach(g, eq, x);
            choice.push(Target::Object(eq));
        }
        if already {
            g.tap(x);
        }
        refresh(g);
        let ts = if c.id == 29466 {
            vec![Target::Object(x)]
        } else {
            vec![]
        };
        let e = ability(g, s, false, c.id != 70583, ts);
        g.push_to_stack(e);
        resolve(g, &mut Pick(choice, true));
        assert!(g.is_tapped(x));
        assert!(g.object_has_ability(
            x,
            &if c.id == 31316 {
                StaticAbility::shroud()
            } else {
                StaticAbility::indestructible()
            }
        ));
        if c.id == 75086 {
            assert_eq!(g.counter_count(x, PLUS), 1);
        }
        if c.id == 32136 {
            assert_eq!(g.current_power(x), Some(4));
        }
    }
}
fn tap_case(c: &Case) {
    for already in [false, true] {
        let g = &mut game();
        let mut d = body(2, 6)
            .with_trigger(Trigger::becomes_tapped(), vec![Effect::gain_life(1)])
            .with_activated(
                ironsmith::TotalCost::mana(ManaCost::from_generic(0)),
                vec![Effect::gain_life(1)],
            );
        if c.id == 31314 {
            d = d.subtypes(vec![Subtype::Zombie]);
        }
        if c.id == 42754 {
            d = d.card_types(vec![Land]);
        }
        let x = put(g, B, &d.build());
        if already {
            g.tap(x);
        }
        let _ = drain(g);
        let t = Target::Object(x);
        if c.id == 50573 {
            put(g, A, &body(1, 2).subtypes(vec![Subtype::Knight]).build());
        }
        let etb = matches!(
            c.id,
            6124 | 8581 | 14045 | 25297 | 29974 | 33856 | 41796 | 50573 | 52791
        );
        let s = if etb {
            spell_permanent(g, &c.def)
        } else {
            put(g, A, &c.def)
        };
        if matches!(c.id, 41222 | 68344) {
            let attacker = if c.id == 68344 {
                let a = unit(g, A, 2, 3);
                attach(g, s, a);
                a
            } else {
                s
            };
            let mut q = attack(g, &[attacker]);
            q.entries.retain(|e| e.source == s);
            assert_eq!(q.entries.len(), 1);
            stack(g, q, vec![t]);
            assert_eq!(g.stack.last().unwrap().targets, vec![t]);
            resolve(g, &mut Pick(vec![], true));
            assert_eq!(g.turn.step, Some(Step::DeclareAttackers));
        } else if etb || c.id == 29226 {
            if c.id == 29226 {
                spell_permanent(g, &named("island", "Island"));
            }
            let mut q = drain(g);
            q.entries.retain(|e| e.source == s);
            stack(g, q, vec![t]);
            assert_eq!(g.stack.last().unwrap().targets, vec![t]);
            resolve(g, &mut Pick(vec![], true));
        } else {
            let mut e = if c.id == 23618 {
                let p = g
                    .current_abilities(s)
                    .unwrap()
                    .iter()
                    .filter_map(|a| match &a.kind {
                        AbilityKind::Activated(k) => Some(k.effects.clone()),
                        _ => None,
                    })
                    .nth(1)
                    .unwrap();
                StackEntry::ability(s, A, p).with_targets(vec![t])
            } else {
                ability(g, s, matches!(c.id, 39653 | 46871 | 57210), false, vec![t])
            };
            if c.id == 37357 {
                e = e.with_chosen_modes(Some(vec![0]));
            }
            if matches!(c.id, 20980 | 42754) {
                e = e.with_x(if c.id == 42754 { 1 } else { 3 });
            }
            if c.id == 39653 {
                fund(g, "8");
            }
            if c.id == 20980 {
                g.tap(s);
            }
            play(g, e);
        }
        let n = count(g, x);
        assert_eq!(n, usize::from(!already && c.id != 23618), "tap transition");
        if c.id == 31314 {
            assert!(!g.battlefield.contains(&x));
            continue;
        }
        if c.id == 23618 {
            assert_eq!(g.is_tapped(x), already);
            g.tap(x);
        } else {
            assert!(g.is_tapped(x));
        }
        match c.id {
            278 => assert_eq!(g.damage_on(x), g.current_power(s).unwrap() as u32),
            8581 => assert_eq!(g.player(A).unwrap().life, 22),
            50573 | 52791 | 33856 => assert_eq!(g.counter_count(x, CounterType::Stun), 1),
            20980 | 23618 | 25297 | 29226 | 39653 => {
                step(g);
                assert!(g.is_tapped(x));
            }
            37357 | 8157 | 41796 => {
                g.turn.priority_player = Some(B);
                assert!(
                    !ironsmith::compute_legal_actions(g, B)
                        .unwrap()
                        .iter()
                        .any(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
                );
            }
            _ => {}
        }
    }
}
fn action(g: &GameState, x: ObjectId, last: bool) -> Option<LegalAction> {
    let mut a=ironsmith::compute_legal_actions(g,A).unwrap().into_iter().filter(|a|matches!(a,LegalAction::ActivateAbility{source,..}|LegalAction::ActivateManaAbility{source,..} if *source==x));
    if last { a.last() } else { a.next() }
}
fn cost(c: &Case) {
    let g = &mut game();
    if matches!(c.id, 13801..=13803) {
        let s = put(g, A, &c.def);
        fund(g, "uu");
        let x = put(g, A, &body(1, 4).color_indicator(ColorSet::BLUE).build());
        let y = put(g, A, &body(2, 5).color_indicator(ColorSet::BLUE).build());
        g.tap(x);
        g.tap(y);
        g.tap(s);
        g.set_summoning_sick(s);
        refresh(g);
        assert!(g.is_summoning_sick(s));
        assert!(
            action(g, s, true).is_none(),
            "untap symbol needs control since turn began"
        );
        g.remove_summoning_sickness(s);
        g.untap(s);
        assert!(
            action(g, s, true).is_none(),
            "cannot pay untap cost while untapped"
        );
        g.tap(s);
        g.untap(x);
        assert!(action(g, s, true).is_none());
        g.tap(x);
        assert!(action(g, s, true).is_some());
        return;
    }
    let s = if c.id == 15937 {
        g.create_object_from_definition(&c.def, A, Zone::Graveyard)
    } else {
        put(g, A, &c.def)
    };
    let mut picks = vec![];
    if matches!(c.id, 39870 | 48223 | 59065) {
        let d = CardDefinitionBuilder::new(CardId::new(), "Test spell")
            .card_types(vec![Instant])
            .with_spell_effect(vec![Effect::gain_life(2)])
            .build();
        let e = spell(g, &d, B, vec![]);
        picks.push(Target::Object(e.object_id));
        g.push_to_stack(e);
    }
    if c.id == 7599 {
        let z = g.create_object_from_definition(&body(1, 2).build(), B, Zone::Graveyard);
        picks.push(Target::Object(z));
    }
    if c.id == 74771 {
        let t = unit(g, B, 1, 2);
        attach(g, s, t);
    }
    if matches!(c.id, 20218 | 48534) {
        picks.push(Target::Player(B));
        load(g, B, Zone::Library, 15);
    }
    if c.id == 59065 {
        fund(g, "1u");
    }
    if c.id == 11347 {
        g.remove_summoning_sickness(s);
    }
    let count = match c.id {
        7599 | 28268 | 48223 => 0,
        15937 | 48534 => 3,
        39870 => 6,
        74771 => 2,
        _ => 1,
    };
    let mut tapped = vec![];
    if matches!(c.id, 7599 | 28268 | 39870 | 48223 | 48534 | 59065) {
        tapped.push(s);
    }
    for _ in 0..count {
        let mut d = body(2, 5);
        let ty = match c.id {
            11347 | 15937 => Subtype::Vampire,
            20218 => Subtype::Zombie,
            39870 => Subtype::Merfolk,
            48534 => Subtype::Advisor,
            59065 | 74771 => Subtype::Wizard,
            _ => Subtype::Human,
        };
        d = d.subtypes(vec![ty]);
        if c.id == 32535 {
            d = d.color_indicator(ColorSet::RED);
        }
        tapped.push(put(g, A, &d.build()));
    }
    picks.extend(tapped.iter().copied().map(Target::Object));
    refresh(g);
    let mut h = g.clone();
    h.tap(tapped[0]);
    assert!(
        action(&h, s, true).is_none() || c.id == 64396,
        "required untapped helper missing"
    );
    let a = action(g, s, true).expect("new creature available to pay tap cost");
    act(g, A, a, &mut Pick(picks, true)).unwrap();
    for x in tapped {
        assert!(g.is_tapped(x), "chosen cost creature must tap");
    }
}
fn stacked(c: &Case) {
    let g = &mut game();
    let burn = matches!(c.id, 9053 | 9055);
    if burn || c.id == 16168 {
        let pilgrimage = if burn {
            put(g, A, &named("deeproot-pilgrimage", "Deeproot Pilgrimage"))
        } else {
            put(g, A, &c.def)
        };
        let mut ids = vec![];
        for _ in 0..2 {
            ids.push(put(
                g,
                A,
                &body(1, 4).subtypes(vec![Subtype::Merfolk]).build(),
            ));
        }
        let mut picks = vec![Target::Player(B)];
        picks.extend(ids.iter().copied().map(Target::Object));
        let a = if burn {
            let i = g.create_object_from_definition(&c.def, A, Zone::Hand);
            fund(g, "2rrr");
            ironsmith::compute_legal_actions(g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==i))
                .unwrap()
        } else {
            let s = put(g, A, &named("adaptive-gemguard", "Adaptive Gemguard"));
            action(g, s, false).unwrap()
        };
        act(g, A, a, &mut Pick(picks, true)).unwrap();
        for &i in &ids {
            assert!(g.is_tapped(i));
        }
        if g.stack.len() == 1 {
            let q = drain(g);
            stack(g, q, vec![]);
        }
        assert_eq!(g.stack.len(), 2);
        assert_eq!(g.stack[1].object_id, pilgrimage);
        resolve(g, &mut Pick(vec![], true));
        if burn {
            gone(g, ids[0]);
            g.untap(ids[1]);
            resolve(g, &mut Pick(vec![], true));
            assert_eq!(g.player(B).unwrap().life, 14);
        }
        return;
    }
    let x = put(g, A, &c.def);
    let s = put(g, A, &named("adaptive-gemguard", "Adaptive Gemguard"));
    if c.id == 56501 {
        g.create_object_from_definition(&named("forest", "Forest"), A, Zone::Hand);
    }
    if c.id == 76646 {
        put(g, A, &named("forest", "Forest"));
    }
    load(g, A, Zone::Library, 2);
    let a = action(g, s, false).unwrap();
    act(
        g,
        A,
        a,
        &mut Pick(vec![Target::Object(x), Target::Object(s)], true),
    )
    .unwrap();
    assert!(g.is_tapped(x));
    if g.stack.len() == 1 {
        let q = drain(g);
        stack(g, q, vec![]);
    }
    assert_eq!(g.stack.len(), 2);
    assert_eq!(g.stack[1].object_id, x);
    assert_eq!(g.stack[0].object_id, s);
    resolve(g, &mut Pick(vec![], true));
    assert_eq!(g.counter_count(s, PLUS), 0);
    resolve(g, &mut Pick(vec![], true));
    assert_eq!(g.counter_count(s, PLUS), 1);
}
fn other(c: &Case) {
    let g = &mut game();
    let s = put(g, if c.id == 57375 { B } else { A }, &c.def);
    match c.id {
        1180 => {
            let t = unit(g, B, 1, 4);
            for allowed in [false, true] {
                let mut h = g.clone();
                if !allowed {
                    put(&mut h, A, &named("solemnity", "Solemnity"));
                }
                refresh(&mut h);
                let e = ability(&h, s, true, false, vec![]);
                h.push_to_stack(e);
                resolve(&mut h, &mut Pick(vec![Target::Object(t)], true));
                assert_eq!(h.counter_count(t, PLUS), if allowed { 2 } else { 0 });
                assert_eq!(h.is_goaded(t), allowed);
            }
            // The choice is legal, but two successive halvings replace
            // placing two counters with placing zero. The Ant itself never
            // received counters and so must not become goaded.
            put(g, B, &named("mirror-gallery", "Mirror Gallery"));
            for _ in 0..2 {
                put(g, B, &named("vorinclex-monstrous-raider", "Vorinclex, Monstrous Raider"));
            }
            refresh(g);
            let e = ability(g, s, true, false, vec![]);
            g.push_to_stack(e);
            resolve(g, &mut Pick(vec![Target::Object(s), Target::Object(t)], true));
            assert_eq!(g.counter_count(s, PLUS), 0);
            assert!(!g.is_goaded(s));
        }
        2355 => {
            let x = unit(g, A, 1, 4);
            let y = unit(g, A, 1, 4);
            g.tap(x);
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(Step::End);
            let mut q = TriggerQueue::new();
            ironsmith::generate_and_queue_step_triggers(g, &mut q);
            stack(g, q, vec![]);
            resolve(g, &mut Pick(vec![], true));
            assert!(g.is_tapped(x) && g.is_tapped(y));
            assert_eq!(g.player(A).unwrap().life, 19);
        }
        56013 => {
            g.tap(s);
            let e = ability(g, s, true, false, vec![]);
            play(g, e);
            assert_eq!(g.player(A).unwrap().life, 18);
            assert!(g.is_tapped(s));
        }
        57375 => {
            let t = unit(g, A, 1, 5);
            g.set_summoning_sick(t);
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            let skip = |g: &GameState| {
                ironsmith::combat_state::declare_attackers(
                    &mut g.clone(),
                    &mut CombatState::default(),
                    vec![],
                )
                .is_ok()
            };
            refresh(g);
            assert!(skip(g));
            g.remove_summoning_sickness(t);
            assert!(!skip(g));
            g.tap(t);
            assert!(skip(g));
        }
        64037 => {
            let x = unit(g, A, 1, 4);
            let y = unit(g, B, 2, 4);
            let z = unit(g, B, 2, 4);
            g.tap(z);
            let e = ability(g, s, true, false, vec![]);
            g.push_to_stack(e);
            g.tap(s);
            g.tap(x);
            g.tap(y);
            g.untap(z);
            resolve(g, &mut Pick(vec![], true));
            assert!(g.battlefield.contains(&z));
            for t in [x, y, s] {
                assert!(!g.battlefield.contains(&t));
            }
        }
        69312 => {
            for after in [false, true] {
                let mut h = g.clone();
                let e = ability(&h, s, false, false, vec![]);
                if !after {
                    play(&mut h, e.clone());
                }
                attack(&mut h, &[s]);
                if after {
                    play(&mut h, e);
                }
                assert_eq!(h.is_tapped(s), after);
            }
        }
        76474 => {
            let x = unit(g, B, 2, 4);
            let y = unit(g, B, 1, 3);
            g.tap(y);
            effect(g, s, Effect::destroy(ChooseSpec::SpecificObject(s)));
            let q = drain(g);
            stack(g, q, vec![Target::Player(B), Target::Object(x)]);
            assert_eq!(
                g.stack.last().unwrap().targets,
                vec![Target::Player(B), Target::Object(x)]
            );
            gone(g, x);
            resolve(g, &mut Pick(vec![], true));
            assert_eq!(g.pending_step_skips(B, Step::Untap), 1);
            g.next_turn();
            let mut runner =
                ironsmith::TurnRunner::from_state_for_sync(ironsmith::TurnRunnerState::BeginTurn);
            runner.advance(g, &mut TriggerQueue::new()).unwrap();
            assert_eq!(g.pending_step_skips(B, Step::Untap), 0);
            assert!(g.is_tapped(y));
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "trigger" => trigger(c),
        "entry" => entry(c),
        "spell" => spell_case(c),
        "aura" => aura(c),
        "activate" => activate(c),
        "tap" => tap_case(c),
        "cost" => cost(c),
        "stack" => stacked(c),
        "other" => other(c),
        _ => unreachable!(),
    }
}
