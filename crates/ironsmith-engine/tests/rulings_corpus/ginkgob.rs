//! Fortune through Fury.
use super::myriad::{act as action, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, AttackerInfo,
    CardType::*,
    ChooseSpec, Color, CombatState, DecisionMaker, Effect, LegalAction, ManaCost, StackEntry,
    StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker,
    decisions::context::{
        BooleanContext, ColorsContext, NumberContext, SelectObjectsContext, SelectOptionsContext,
        TargetsContext,
    },
    game_loop::{
        build_target_assignments, check_and_apply_sbas, execute_combat_damage_step,
        extract_target_requirements_from_program_with_modes, generate_and_queue_step_triggers,
        put_triggers_on_stack_with_dm, queue_combat_damage_triggers, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
fn resolve(g: &mut GameState, e: StackEntry) {
    g.push_to_stack(e);
    resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
}
fn combat(id: ObjectId) -> CombatState {
    let mut t = CombatState::default();
    t.attackers.push(AttackerInfo {
        creature: id,
        target: AttackTarget::Player(B),
    });
    t
}
fn plain() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Test vampire")
        .card_types(vec![CardType::Creature])
        .subtypes(vec![Subtype::Vampire])
        .power_toughness(PowerToughness::fixed(2, 6))
        .build()
}
fn named(n: &str, r: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":r,"faces":[n]})).remove(0)
}
fn put(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(d, p, Zone::Battlefield)
}
fn act(g: &mut GameState, p: PlayerId, effects: Vec<Effect>) {
    let src = g.create_object_from_definition(&plain(), p, Zone::Exile);
    resolve(g, StackEntry::ability(src, p, effects));
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn drain(g: &mut GameState, id: ObjectId) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == id);
    q
}
const BF: Zone = Zone::Battlefield;
const P: CounterType = CounterType::PlusOnePlusOne;
fn unit(g: &mut GameState, p: PlayerId, power: i32, t: i32) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Guard")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(power, t))
        .build();
    put(g, &d, p)
}
fn stock(g: &mut GameState, n: usize) {
    let d = CardDefinitionBuilder::new(CardId::new(), "Page")
        .card_types(vec![Land])
        .build();
    for _ in 0..n {
        g.create_object_from_definition(&d, A, Zone::Library);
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
fn sba(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    check_and_apply_sbas(g, &mut q).unwrap();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn step(g: &mut GameState, upkeep: bool) -> TriggerQueue {
    g.turn.phase = if upkeep {
        Phase::Beginning
    } else {
        Phase::Ending
    };
    g.turn.step = Some(if upkeep { Step::Upkeep } else { Step::End });
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    q
}
#[derive(Default)]
struct Pick {
    to: Option<Target>,
    decline: bool,
    choice: Option<ObjectId>,
    limit: Option<usize>,
    seen: Vec<Vec<ObjectId>>,
    seats: Vec<PlayerId>,
    red: bool,
    mode: Option<usize>,
}
impl DecisionMaker for Pick {
    fn decide_colors(&mut self, _: &GameState, c: &ColorsContext) -> Vec<Color> {
        vec![if self.red { Color::Red } else { Color::White }; c.count as usize]
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(id) = self.choice {
            if let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.object_id == Some(id))
            {
                return vec![o.index];
            }
        }
        if let Some(i) = self.mode {
            if c.min == 0 {
                return vec![c.options.iter().filter(|o| o.legal).nth(i).unwrap().index];
            }
        }
        SelectFirstDecisionMaker.decide_options(g, c)
    }

    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        if self.decline { 0 } else { 3.min(c.max) }
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.decline && c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut ids = c
            .candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .collect::<Vec<_>>();
        self.seats.push(c.player);
        self.seen.push(ids.clone());
        if let Some(id) = self.choice {
            ids.sort_by_key(|x| *x != id);
        }
        let n = self
            .limit
            .unwrap_or(if self.decline { c.min } else { 1 })
            .max(c.min)
            .min(c.max.unwrap_or(ids.len()));
        ids.truncate(n);
        ids
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(t) = self.to {
            assert!(c.requirements[0].legal_targets.contains(&t));
            vec![t]
        } else {
            SelectFirstDecisionMaker.decide_targets(g, c)
        }
    }
}
fn pop(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn run_queue(g: &mut GameState, mut q: TriggerQueue, n: usize, to: Option<Target>) {
    assert_eq!(q.entries.len(), n);
    let mut dm = Pick {
        to,
        ..Default::default()
    };
    put_triggers_on_stack_with_dm(g, &mut q, &mut dm).unwrap();
    assert_eq!(g.stack.len(), n);
    for _ in 0..n {
        pop(g, &mut dm);
    }
}
fn damage_step(g: &mut GameState, t: CombatState) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    g.combat = Some(t.clone());
    let ev = execute_combat_damage_step(g, &t, false);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(g, &ev, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn blocked(x: ObjectId, y: ObjectId) -> CombatState {
    let mut t = combat(x);
    t.blockers.insert(x, vec![y]);
    t.blocked_attackers.insert(x);
    t
}
fn stack(g: &mut GameState, mut q: TriggerQueue, n: usize, to: Option<Target>) {
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut Pick {
            to,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(g.stack.len(), n);
}
fn ability(c: &Case, id: ObjectId, activated: bool, last: bool) -> StackEntry {
    let effects = c
        .def
        .abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Activated(x) if activated => Some(x.effects.clone()),
            AbilityKind::Triggered(x) if !activated => Some(x.effects.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    StackEntry::ability(
        id,
        A,
        if last {
            effects.last().unwrap()
        } else {
            effects.first().unwrap()
        }
        .clone(),
    )
}
fn count(g: &GameState, p: PlayerId) -> usize {
    g.battlefield
        .iter()
        .filter(|&&i| g.current_controller(i) == Some(p))
        .count()
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn ty(t: Subtype, a: i32, b: i32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Example")
        .card_types(vec![Creature])
        .subtypes(vec![t])
        .power_toughness(PowerToughness::fixed(a, b))
        .build()
}
fn typed(g: &mut GameState, p: PlayerId, t: Subtype) -> ObjectId {
    put(g, &ty(t, 2, 7), p)
}
fn grant(g: &mut GameState, id: ObjectId, a: StaticAbility) {
    change(g, id, Modification::AddAbility(a));
}
fn from(mut q: TriggerQueue, id: ObjectId) -> TriggerQueue {
    q.entries.retain(|x| x.source == id);
    q
}
fn cast(g: &mut GameState, d: &CardDefinition, p: PlayerId, x: u32, ts: Vec<Target>) {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    g.object_mut(id).unwrap().x_value = Some(x);
    resolve(g, StackEntry::new(id, p).with_x(x).with_targets(ts));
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
fn gone(g: &mut GameState, id: ObjectId) {
    g.move_object_by_effect(id, Zone::Exile).unwrap();
}
fn card(t: CardType) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Object")
        .card_types(vec![t])
        .mana_cost(ManaCost::from_generic(3))
        .build()
}
fn activated(g: &GameState, x: ObjectId) -> LegalAction {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
        .expect("activation available")
}
fn activate(g: &mut GameState, id: ObjectId, dm: &mut Pick) {
    let a = activated(g, id);
    action(g, A, a, dm).unwrap();
}
fn play(g: &mut GameState, d: &CardDefinition, dm: &mut Pick) -> ObjectId {
    let x = g.create_object_from_definition(d, A, Zone::Hand);
    let key = g.object(x).unwrap().stable_id;
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
        .unwrap();
    action(g, A, a, dm).unwrap();
    g.find_object_by_stable_id(key).unwrap()
}
fn enter(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let id = g.create_object_from_definition(d, A, Zone::Hand);
    g.move_object_by_effect(id, BF).unwrap()
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
const C: PlayerId = PlayerId(2);
fn table(team: bool) -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
    if team {
        g.enable_two_headed_giant(vec![vec![A, B], vec![C, PlayerId(3)]])
            .unwrap();
    }
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn multi(g: &mut GameState, x: ObjectId, n: usize, split: bool) -> TriggerQueue {
    let mut t = combat(x);
    let mut ids = vec![];
    for _ in 0..n {
        let y = unit(g, B, 1, 1);
        grant(g, y, StaticAbility::flying());
        ids.push(y);
    }
    t.blockers.insert(x, ids.clone());
    t.blocked_attackers.insert(x);
    if split {
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::CombatDamage);
        g.combat = Some(t.clone());
        let prompt = ironsmith::game_loop::next_combat_damage_assignment_prompt(g, &t, false, None)
            .expect("two legal blockers");
        assert_eq!(prompt.source, x);
        assert!(prompt.total >= 2);
        prompt.record(
            g,
            &[
                (Target::Object(ids[0]), 1),
                (Target::Object(ids[1]), prompt.total - 1),
            ],
        );
    }
    damage_step(g, t)
}
fn together(g: &mut GameState, a: ObjectId, b: ObjectId, p: PlayerId) -> TriggerQueue {
    let mut t = combat(a);
    t.attackers.push(AttackerInfo {
        creature: b,
        target: AttackTarget::Player(p),
    });
    damage_step(g, t)
}
fn attack(g: &mut GameState, ds: &[(ObjectId, PlayerId)]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    let mut cs = CombatState::default();
    let mut q = TriggerQueue::new();
    let declarations = ds
        .iter()
        .map(|&(creature, p)| {
            g.remove_summoning_sickness(creature);
            AttackerDeclaration {
                creature,
                target: AttackTarget::Player(p),
            }
        })
        .collect::<Vec<_>>();
    refresh(g);
    ironsmith::apply_attacker_declarations(g, &mut cs, &mut q, &declarations).unwrap();
    g.combat = Some(cs);
    q
}
use ironsmith::{ObjectFilter, static_abilities::StaticAbilityId as K};
fn untap(g: &mut GameState, p: PlayerId) {
    g.turn.active_player = p;
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Untap);
    ironsmith::turn::execute_untap_step(g);
}
fn castable(g: &GameState, x: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
}
pub(super) fn run(c: &Case) {
    let mut g = game();
    let d = &c.def;
    let mut dm = Pick::default();
    match c.id {
        24915 | 24917 => {
            // Think Twice costs 2U via flashback. Add a tax before reducing the total.
            let s = put(&mut g, d, A);
            assert!(g.set_class_level(s, 3));
            if c.id == 24917 {
                put(
                    &mut g,
                    &named("Sphere of Resistance", "sphere-of-resistance"),
                    A,
                );
            }
            let card = named("Think Twice", "think-twice");
            let x = g.create_object_from_definition(&card, A, Zone::Graveyard);
            let h = g.create_object_from_definition(&card, A, Zone::Hand);
            refresh(&mut g);
            fund(&mut g, if c.id == 24917 { "u" } else { "2" });
            assert!(!castable(&g, x));
            if c.id == 24915 {
                g.player_mut(A).unwrap().mana_pool = Default::default();
            }
            fund(&mut g, if c.id == 24917 { "1" } else { "u" });
            assert!(castable(&g, x));
            assert!(!castable(&g, h));
        }
        24933 | 24935 | 24936 => {
            let s = put(&mut g, d, A);
            let mut rider = plain();
            rider.card.is_token = c.id == 24936;
            let x = put(&mut g, &rider, A);
            dm.choice = Some(x);
            activate(&mut g, s, &mut dm);
            pop(&mut g, &mut dm);
            assert!(g.is_tapped(x));
            let q = from(attack(&mut g, &[(s, B)]), s);
            run_queue(&mut g, q, 1, None);
            if c.id == 24933 {
                gone(&mut g, s);
            }
            g.turn.step = Some(Step::EndCombat);
            let mut q = TriggerQueue::new();
            generate_and_queue_step_triggers(&mut g, &mut q);
            stack(&mut g, q, 1, None);
            assert!(g.stack[0].targets.is_empty());
            dm.seen.clear();
            pop(&mut g, &mut dm);
            assert!(!g.battlefield.contains(&x));
            assert!(!g.battlefield.contains(&s));
            assert_eq!(count(&g, A), if c.id == 24935 { 2 } else { 1 });
        }
        24966 => {
            for dragon in [false, true] {
                let mut g = game();
                if dragon {
                    typed(&mut g, A, Subtype::Dragon);
                }
                fund(&mut g, "2b");
                dm.to = Some(Target::Player(B));
                play(&mut g, d, &mut dm);
                pop(&mut g, &mut dm);
                assert_eq!(life(&g, A), if dragon { 24 } else { 20 });
            }
        }
        24984 => {
            for paid in [false, true] {
                let mut g = game();
                let s = put(&mut g, d, A);
                let x = g.create_object_from_definition(
                    &named("Raise the Alarm", "raise-the-alarm"),
                    A,
                    Zone::Graveyard,
                );
                let key = g.object(x).unwrap().stable_id;
                if paid {
                    fund(&mut g, "1w");
                }
                g.push_to_stack(ability(c, s, false, true).with_targets(vec![Target::Object(x)]));
                pop(&mut g, &mut dm);
                assert!(g.exile.contains(&g.find_object_by_stable_id(key).unwrap()));
                assert_eq!(g.stack.len(), usize::from(paid));
                if paid {
                    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                    pop(&mut g, &mut dm);
                    assert_eq!(count(&g, A), 3);
                } else {
                    fund(&mut g, "1w");
                    assert!(
                        !ironsmith::compute_legal_actions(&g, A)
                            .unwrap()
                            .iter()
                            .any(|a| matches!(a, LegalAction::CastSpell { .. }))
                    );
                }
            }
        }
        25002 => {
            for n in [0, 2] {
                let mut g = game();
                cast(&mut g, d, A, n, vec![]);
                let s = g.battlefield[0];
                let q = drain(&mut g, s);
                run_queue(&mut g, q, 1, None);
                assert_eq!(count(&g, A), 2);
                let x = g.battlefield[1];
                assert_eq!(g.counter_count(x, P), n);
                assert_eq!(
                    g.object(s).unwrap().attached_to,
                    Some(AttachmentTarget::Object(x))
                );
                sba(&mut g);
                assert_eq!(g.battlefield.contains(&x), n > 0);
            }
        }
        25018 => {
            let s = put(&mut g, d, A);
            activate(&mut g, s, &mut dm);
            pop(&mut g, &mut dm);
            assert!(g.is_tapped(s));
            assert_eq!(
                (
                    g.player(A).unwrap().mana_pool.total(),
                    count(&g, A),
                    life(&g, A),
                    hand(&g, A)
                ),
                (0, 1, 20, 0)
            );
        }
        25028 | 25304 => {
            for p in [B, C] {
                let mut g = table(false);
                let s = if c.id == 25304 {
                    let id = g.create_object_from_definition(d, A, Zone::Hand);
                    let key = g.object(id).unwrap().stable_id;
                    assert!(
                        !g.move_object_with_etb_processing_with_dm(id, BF, &mut dm)
                            .unwrap()
                            .pending
                    );
                    g.find_object_by_stable_id(key).unwrap()
                } else {
                    enter(&mut g, d)
                };
                let x = typed(&mut g, A, Subtype::Pirate);
                let y = typed(&mut g, A, Subtype::Pirate);
                stock(&mut g, 4);
                pending(&mut g);
                let q = from(together(&mut g, x, y, p), s);
                run_queue(&mut g, q, if p == B { 1 } else { 2 }, None);
                assert_eq!(hand(&g, A), if p == B { 1 } else { 2 });
            }
        }
        25039 => {
            for n in [1, 2] {
                let mut g = game();
                for _ in 0..3 {
                    g.create_object_from_definition(&plain(), A, Zone::Graveyard);
                }
                cast(&mut g, d, A, n, vec![]);
                assert_eq!(count(&g, A), 1);
                assert_eq!(g.player(A).unwrap().graveyard.len(), 3 - n as usize);
                assert_eq!(g.exile.len(), n as usize);
            }
        }
        25040 | 25041 => {
            for n in [0, 2] {
                let mut g = game();
                stock(&mut g, 5);
                for _ in 0..n {
                    g.create_object_from_definition(d, A, Zone::Graveyard);
                }
                if c.id == 25040 {
                    let t = unit(&mut g, B, 1, 8);
                    cast(&mut g, d, A, 0, vec![Target::Object(t)]);
                    assert_eq!(g.damage_on(t), 2 + n as u32);
                } else {
                    cast(&mut g, d, A, 0, vec![]);
                    assert_eq!(hand(&g, A), 1 + n);
                }
                assert_eq!(g.player(A).unwrap().graveyard.len(), n + 1);
            }
        }
        25060 => {
            let s = put(&mut g, &named("Blood Artist", "blood-artist"), A);
            unit(&mut g, B, 1, 2);
            cast(&mut g, d, A, 0, vec![]);
            assert_eq!((life(&g, A), life(&g, B)), (10, 10));
            let q = drain(&mut g, s);
            run_queue(&mut g, q, 2, Some(Target::Player(B)));
            assert_eq!((life(&g, A), life(&g, B)), (12, 8));
        }
        25063 => {
            for p in [A, B] {
                for _ in 0..3 {
                    g.create_object_from_definition(&plain(), p, Zone::Hand);
                    put(&mut g, &plain(), p);
                }
            }
            let e = spell(&mut g, d, A, vec![]);
            g.push_to_stack(e);
            pop(&mut g, &mut dm);
            assert_eq!(dm.seats, vec![A, B, A, B]);
            for p in [A, B] {
                assert_eq!((life(&g, p), hand(&g, p), count(&g, p)), (10, 1, 1));
            }
        }
        25064 => {
            stock(&mut g, 10);
            for _ in 0..2 {
                let v = put(&mut g, &plain(), A);
                g.move_object_by_effect(v, Zone::Graveyard).unwrap();
            }
            let s = put(&mut g, d, A);
            assert!(g.attach_object_to_target(s, AttachmentTarget::Player(A)));
            let q = from(step(&mut g, false), s);
            run_queue(&mut g, q, 1, None);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 4);
        }
        25089 => {
            let s = put(&mut g, d, A);
            refresh(&mut g);
            for _ in 0..2 {
                activate(&mut g, s, &mut dm);
            }
            assert_eq!(g.stack.len(), 2);
            for _ in 0..2 {
                pop(&mut g, &mut dm);
                assert!(!g.battlefield.contains(&s));
                assert_eq!(g.turn_store.turn_history.completed_coin_flip_count(A), 1);
            }
        }
        25098 | 25099 => {
            let x = put(&mut g, &named("Phyrexian Arena", "phyrexian-arena"), B);
            g.tap(x);
            cast(&mut g, d, A, 0, vec![Target::Object(x)]);
            let s = g.battlefield[1];
            let q = drain(&mut g, s);
            run_queue(&mut g, q, 1, None);
            assert_eq!(g.current_controller(x), Some(A));
            assert!(!g.is_tapped(x));
            ironsmith::turn::execute_cleanup_step(&mut g);
            refresh(&mut g);
            assert_eq!(g.current_controller(x), Some(B));
            let q = step(&mut g, true);
            assert_eq!(q.entries.len(), 1);
            assert_eq!(q.entries[0].source, s);
            run_queue(&mut g, q, 1, None);
            assert_eq!(g.current_controller(x), Some(A));
            if c.id == 25099 {
                let q = step(&mut g, true);
                assert_eq!(from(q, x).entries.len(), 1);
            }
        }
        25100 => {
            let s = put(&mut g, d, A);
            let x = unit(&mut g, B, 2, 3);
            let y = unit(&mut g, B, 2, 3);
            let q = from(attack(&mut g, &[(s, B)]), s);
            fund(&mut g, "rr");
            stack(&mut g, q, 1, Some(Target::Object(x)));
            assert_eq!(g.stack[0].targets.len(), 1);
            pop(&mut g, &mut dm);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
            for z in [x, y] {
                assert_eq!(
                    ironsmith::can_block(g.object(s).unwrap(), g.object(z).unwrap(), &g),
                    z == y
                );
            }
        }
        25108 => {
            let mut g = table(false);
            put(&mut g, d, A);
            let x = put(&mut g, &plain(), B);
            g.turn.active_player = B;
            g.turn.priority_player = Some(B);
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            g.set_summoning_sick(x);
            refresh(&mut g);
            assert!(g.is_summoning_sick(x));
            assert!(!g.current_has_static_ability_id(x, K::Haste));
            for p in [A, C] {
                assert_eq!(
                    ironsmith::rules::combat::can_attack_target(
                        g.object(x).unwrap(),
                        p,
                        &AttackTarget::Player(p),
                        &g
                    ),
                    p == C
                );
            }
        }
        25117 => {
            let x = put(&mut g, &plain(), A);
            let y = put(&mut g, &plain(), A);
            g.tap(x);
            g.tap(y);
            put(&mut g, d, A);
            let wind = CounterType::Wind;
            for v in [x, y] {
                g.add_counters(v, wind.clone(), 2).unwrap();
            }
            refresh(&mut g);
            grant(&mut g, x, StaticAbility::doesnt_untap());
            untap(&mut g, A);
            assert!(g.is_tapped(x) && g.is_tapped(y));
            assert_eq!(g.counter_count(x, wind.clone()), 2);
            assert_eq!(g.counter_count(y, wind), 0);
        }
        25120 => {
            let s = put(&mut g, d, A);
            let land = put(&mut g, &card(Land), A);
            attach(&mut g, s, land);
            let x = unit(&mut g, A, 1, 2);
            dm.to = Some(Target::Object(x));
            fund(&mut g, "1");
            activate(&mut g, land, &mut dm);
            unit(&mut g, A, 1, 1);
            unit(&mut g, A, 1, 1);
            pop(&mut g, &mut dm);
            assert_eq!(g.current_power(x), Some(4));
        }
        25164 | 25166 | 25170 => {
            let s = put(&mut g, d, A);
            fund(&mut g, "bbb");
            if c.id == 25164 {
                change(&mut g, s, Modification::SetSubtypes(vec![Subtype::Scout]));
            }
            let actions = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==s))
                .collect::<Vec<_>>();
            assert_eq!(actions.len(), 2);
            // Both abilities are legal, stage the corresponding program before changing types.
            g.push_to_stack(ability(c, s, true, c.id == 25164));
            if c.id == 25170 {
                change(&mut g, s, Modification::SetSubtypes(vec![Subtype::Warrior]));
            }
            pop(&mut g, &mut dm);
            if c.id == 25166 {
                ironsmith::turn::execute_cleanup_step(&mut g);
                refresh(&mut g);
            }
            assert!(g.current_has_subtype(
                s,
                match c.id {
                    25164 => Subtype::Rogue,
                    25166 => Subtype::Scout,
                    _ => Subtype::Warrior,
                }
            ));
            assert_eq!(
                g.current_has_static_ability_id(s, K::Lifelink),
                c.id == 25166
            );
        }
        25238 => {
            let x = g.create_object_from_definition(&plain(), A, Zone::Graveyard);
            let key = g.object(x).unwrap().stable_id;
            stock(&mut g, 4);
            cast(&mut g, d, A, 0, vec![Target::Object(x)]);
            let v = g.find_object_by_stable_id(key).unwrap();
            assert!(g.battlefield.contains(&v));
            let corpse = CounterType::Corpse;
            assert_eq!(g.counter_count(v, corpse.clone()), 1);
            g.remove_counters(v, corpse, 1, None, None).unwrap();
            act(&mut g, A, vec![Effect::destroy(ChooseSpec::SpecificObject(v))]);
            let z = g.find_object_by_stable_id(key).unwrap();
            assert!(g.exile.contains(&z));
        }
        25247 | 25250 => {
            let s = put(&mut g, d, A);
            let x = put(&mut g, &plain(), B);
            g.remove_summoning_sickness(s);
            if c.id == 25250 {
                attack(&mut g, &[(s, B)]);
                assert!(!g.is_tapped(s));
            }
            fund(&mut g, "1");
            dm.to = Some(Target::Object(x));
            activate(&mut g, s, &mut dm);
            assert!(g.is_tapped(s));
            pop(&mut g, &mut dm);
            assert!(g.is_tapped(x));
        }
        25273 => {
            let s = put(&mut g, d, A);
            let x = put(&mut g, &plain(), A);
            let y = put(&mut g, &plain(), A);
            let q = from(attack(&mut g, &[(s, B), (x, B), (y, B)]), s);
            run_queue(&mut g, q, 1, None);
            let z = put(&mut g, &plain(), A);
            refresh(&mut g);
            for v in [s, x, y, z] {
                assert_eq!(
                    g.current_has_static_ability_id(v, K::Indestructible),
                    v != z
                );
            }
        }
        25277 => {
            let s = put(&mut g, d, A);
            let x = typed(&mut g, A, Subtype::Soldier);
            let y = unit(&mut g, A, 3, 3);
            resolve(&mut g, ability(c, s, false, false));
            change(&mut g, x, Modification::SetSubtypes(vec![Subtype::Warrior]));
            change(&mut g, y, Modification::SetSubtypes(vec![Subtype::Soldier]));
            together(&mut g, x, y, B);
            assert_eq!(life(&g, B), 17);
        }
        25321 => {
            let s = put(&mut g, d, A);
            resolve(&mut g, ability(c, s, true, true));
            let x = unit(&mut g, B, 1, 4);
            g.tap(x);
            let q = from(damage_step(&mut g, blocked(s, x)), s);
            assert_eq!(g.damage_on(x), 2);
            run_queue(&mut g, q, 1, None);
            gone(&mut g, s);
            untap(&mut g, B);
            assert!(g.is_tapped(x));
            g.turn.turn_number += 2;
            untap(&mut g, B);
            assert!(!g.is_tapped(x));
        }
        25329 | 25330 => {
            put(&mut g, d, A);
            if c.id == 25330 {
                put(&mut g, &named("Freyalise's Winds", "freyalise-s-winds"), A);
            }
            refresh(&mut g);
            // A token can't start in a hand. Create one through a real
            // copy effect and put ordinary cards onto the battlefield
            // through a resolving effect controlled by the opponent.
            for def in [plain(), card(Artifact), card(Land), card(Enchantment)] {
                let x = g.create_object_from_definition(&def, B, Zone::Hand);
                let key = g.object(x).unwrap().stable_id;
                act(&mut g, B, vec![Effect::put_onto_battlefield(
                    ChooseSpec::SpecificObject(x), false, ironsmith::PlayerFilter::You,
                )]);
                let y = g.find_object_by_stable_id(key).unwrap();
                assert!(g.battlefield.contains(&y));
                assert_eq!(g.is_tapped(y), !g.current_has_card_type(y, Enchantment),
                    "card entering by effect: {:?}", def.card.card_types);
            }
            let model = put(&mut g, &plain(), A);
            let before = g.battlefield.clone();
            act(&mut g, B, vec![Effect::create_token_copy(ChooseSpec::SpecificObject(model))]);
            let token = g.battlefield.iter().copied().find(|x| !before.contains(x)).unwrap();
            assert_eq!(g.current_controller(token), Some(B));
            assert!(g.is_tapped(token), "opponent's creature token enters tapped");
            let spell = g.create_object_from_definition(&plain(), B, Zone::Stack);
            let key = g.object(spell).unwrap().stable_id;
            resolve(&mut g, StackEntry::new(spell, B));
            let resolved = g.find_object_by_stable_id(key).unwrap();
            assert!(g.battlefield.contains(&resolved) && g.is_tapped(resolved));
            if c.id == 25330 {
                assert!(pending(&mut g).entries.is_empty());
                let t = unit(&mut g, A, 2, 2);
                act(&mut g, A, vec![Effect::tap(ChooseSpec::SpecificObject(t))]);
                assert_eq!(pending(&mut g).entries.len(), 1);
            }
        }
        25338 => {
            let x = unit(&mut g, B, 1, 4);
            let s = put(&mut g, d, A);
            attach(&mut g, s, x);
            stock(&mut g, 6);
            g.move_object_by_effect(x, Zone::Graveyard).unwrap();
            let q = drain(&mut g, s);
            run_queue(&mut g, q, 1, None);
            assert_eq!(
                (life(&g, A), hand(&g, A), life(&g, B), hand(&g, B)),
                (24, 4, 20, 0)
            );
        }
        25369 | 25372 => {
            // Each successive Soul Warden sees only the entrants after it. A batch
            // of two entering together would trigger both copies on each other.
            let mut w = named("Soul Warden", "soul-warden");
            w.card.is_token = true;
            let s = put(&mut g, &w, A);
            let n = if c.id == 25369 { 3 } else { 2 };
            cast(&mut g, d, A, n, vec![]);
            assert_eq!(count(&g, A), 1 + n as usize);
            assert_eq!(life(&g, A), 20);
            assert!(g.stack.is_empty());
            let q = pending(&mut g);
            assert_eq!(
                q.entries.iter().filter(|t| t.source == s).count(),
                n as usize
            );
            let total = (n * (n + 1) / 2) as usize;
            run_queue(&mut g, q, total, None);
            assert_eq!(life(&g, A), 20 + total as i32);
        }
        25379 => {
            let s = put(&mut g, d, A);
            let x = typed(&mut g, A, Subtype::Werewolf);
            let b = unit(&mut g, B, 7, 4);
            refresh(&mut g);
            assert_eq!(g.current_power(x), Some(3));
            assert!(g.current_has_static_ability_id(x, K::Trample));
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareBlockers);
            g.combat = Some(blocked(x, b));
            activate(&mut g, s, &mut dm);
            pop(&mut g, &mut dm);
            refresh(&mut g);
            assert_eq!(g.current_power(x), Some(2));
            assert!(!g.current_has_static_ability_id(x, K::Trample));
            damage_step(&mut g, blocked(x, b));
            sba(&mut g);
            assert_eq!(g.damage_on(b), 2);
            assert!(g.battlefield.contains(&x) && g.is_tapped(x));
            assert_eq!(g.damage_on(x), 0);
        }
        25393 => {
            for remove in [false, true] {
                let mut g = game();
                let s = put(&mut g, d, A);
                let x = put(&mut g, &plain(), A);
                let b = unit(&mut g, B, 2, 4);
                attack(&mut g, &[(x, B), (s, B)]);
                let q = from(block(&mut g, s, b), s);
                stack(&mut g, q, 1, None);
                if remove {
                    gone(&mut g, x);
                }
                pop(&mut g, &mut dm);
                assert_eq!(g.current_power(s), Some(if remove { 4 } else { 5 }));
            }
        }
        25396 => {
            let s = put(&mut g, d, A);
            act(
                &mut g,
                A,
                vec![Effect::sacrifice(ObjectFilter::creature(), 1)],
            );
            assert!(!g.battlefield.contains(&s));
            let q = drain(&mut g, s);
            run_queue(&mut g, q, 1, None);
            assert_eq!(g.battlefield.len(), 1);
            assert!(g.current_has_subtype(g.battlefield[0], Subtype::Insect));
        }
        25402 => {
            cast(&mut g, &c.faces[0], A, 0, vec![]);
            let s = g.battlefield[0];
            put(&mut g, &plain(), A);
            put(&mut g, &plain(), A);
            put(&mut g, &plain(), B);
            act(
                &mut g,
                A,
                vec![Effect::destroy_all(ObjectFilter::permanent())],
            );
            assert!(g.battlefield.is_empty());
            let q = drain(&mut g, s);
            run_queue(&mut g, q, 2, None);
            assert_eq!((life(&g, A), life(&g, B)), (22, 18));
        }
        25435 => {
            let x = put(&mut g, &named("Soul Warden", "soul-warden"), B);
            cast(&mut g, d, A, 0, vec![Target::Object(x)]);
            let q = drain(&mut g, x);
            assert!(
                g.battlefield
                    .iter()
                    .any(|&v| g.current_has_subtype(v, Subtype::Saproling))
            );
            sba(&mut g);
            assert!(!g.battlefield.contains(&x));
            run_queue(&mut g, q, 1, None);
            assert_eq!(life(&g, B), 21);
        }
        25442 | 25443 => {
            let s = put(&mut g, d, A);
            let x = if c.id == 25442 {
                typed(&mut g, A, Subtype::Sliver)
            } else {
                s
            };
            g.add_counters(x, P, 2).unwrap();
            let q = from(multi(&mut g, x, 2, false), x);
            assert_eq!(g.damage_on(x), 2);
            run_queue(&mut g, q, 1, None);
            assert_eq!(g.counter_count(x, P), 3);
        }
        25445 => {
            let v = put(&mut g, &plain(), B);
            g.move_object_by_effect(v, Zone::Graveyard).unwrap();
            let s = enter(&mut g, d);
            let q = drain(&mut g, s);
            run_queue(&mut g, q, 1, None);
            let x = g.battlefield[1];
            assert!(
                g.current_has_card_type(x, Artifact) && g.current_has_subtype(x, Subtype::Clue)
            );
            stock(&mut g, 1);
            fund(&mut g, "2");
            activate(&mut g, x, &mut dm);
            assert!(!g.battlefield.contains(&x));
            pop(&mut g, &mut dm);
            assert_eq!(hand(&g, A), 1);
        }
        25447 => {
            let s = put(&mut g, d, A);
            for p in [B, A] {
                fund(&mut g, "2g");
                dm.to = Some(Target::Player(p));
                play(&mut g, &named("Grizzly Bears", "grizzly-bears"), &mut dm);
                let mut q = drain(&mut g, s);
                dm.to = Some(Target::Player(p));
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
                assert_eq!(g.stack.len(), 2);
                assert_eq!(g.stack.last().unwrap().targets, vec![Target::Player(p)]);
                pop(&mut g, &mut dm);
                assert_eq!(life(&g, p), 19);
                pop(&mut g, &mut dm);
            }
        }
        25458 => {
            let s = put(&mut g, d, A);
            put(&mut g, &plain(), A);
            act(
                &mut g,
                A,
                vec![Effect::sacrifice(ObjectFilter::creature(), 1)],
            );
            fund(&mut g, "4");
            let q = drain(&mut g, s);
            run_queue(&mut g, q, 1, Some(Target::Player(B)));
            assert_eq!(
                (life(&g, B), g.player(A).unwrap().mana_pool.total()),
                (18, 2)
            );
        }
        25466 => {
            put(&mut g, d, A);
            let x = unit(&mut g, A, 5, 5);
            grant(&mut g, x, StaticAbility::trample());
            let b = unit(&mut g, B, 1, 3);
            let t = blocked(x, b);
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::CombatDamage);
            g.combat = Some(t.clone());
            let prompt =
                ironsmith::game_loop::next_combat_damage_assignment_prompt(&g, &t, false, None)
                    .unwrap();
            assert_eq!(prompt.total, 5);
            prompt.record(&mut g, &[(Target::Object(b), 3), (Target::Player(B), 2)]);
            damage_step(&mut g, t);
            assert_eq!((g.damage_on(b), life(&g, B)), (6, 16));
        }
        25467 => {
            let mut outcomes = vec![];
            for choice in [0, 1] {
                let mut g = game();
                put(&mut g, d, A);
                let x = unit(&mut g, A, 1, 1);
                cast(
                    &mut g,
                    &named("Mending Hands", "mending-hands"),
                    B,
                    0,
                    vec![Target::Player(B)],
                );
                g.push_to_stack(StackEntry::ability(
                    x,
                    A,
                    vec![Effect::deal_damage(5, ChooseSpec::SpecificPlayer(B))],
                ));
                let mut picker = Order(choice, vec![]);
                resolve_stack_entry_with(&mut g, &mut picker)
                    .unwrap()
                    .expect_complete();
                assert_eq!(picker.1, vec![B]);
                outcomes.push(life(&g, B));
            }
            outcomes.sort();
            assert_eq!(outcomes, vec![14, 18]);
        }
        25469 => {
            let x = put(&mut g, d, A);
            let y = unit(&mut g, B, 1, 7);
            let art = put(&mut g, &card(Artifact), A);
            stock(&mut g, 1);
            let q = from(attack(&mut g, &[(x, B)]), x);
            run_queue(&mut g, q, 1, None);
            block(&mut g, x, y);
            act(
                &mut g,
                A,
                vec![Effect::sacrifice(ObjectFilter::artifact(), 1)],
            );
            assert!(!g.battlefield.contains(&art));
            let t = g.combat.clone().unwrap();
            assert!(t.blocked_attackers.contains(&x));
            damage_step(&mut g, t);
            assert!(g.damage_on(y) > 0);
            assert_eq!(life(&g, B), 20);
        }
        25493 => {
            for main in [false, true] {
                let mut g = game();
                let x = put(&mut g, &plain(), A);
                attack(&mut g, &[(x, B)]);
                assert!(g.is_tapped(x));
                if main {
                    g.turn.phase = Phase::NextMain;
                    g.turn.step = None;
                    g.combat = None;
                }
                cast(&mut g, d, A, 0, vec![]);
                assert!(!g.is_tapped(x));
                assert_eq!(
                    g.turn_store.additional_phases.len(),
                    if main { 2 } else { 0 }
                );
            }
        }
        _ => unreachable!(),
    }
}
fn block(g: &mut GameState, x: ObjectId, b: ObjectId) -> TriggerQueue {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut cs = g.combat.take().unwrap();
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::apply_blocker_declarations(
        g,
        &mut cs,
        &mut q,
        &[ironsmith::decision::BlockerDeclaration {
            blocker: b,
            blocking: x,
        }],
        B,
    )
    .unwrap();
    g.combat = Some(cs);
    q
}
struct Order(usize, Vec<PlayerId>);
impl DecisionMaker for Order {
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if c.options.len() == 2 {
            self.1.push(c.player);
            vec![c.options[self.0].index]
        } else {
            SelectFirstDecisionMaker.decide_options(g, c)
        }
    }
}
