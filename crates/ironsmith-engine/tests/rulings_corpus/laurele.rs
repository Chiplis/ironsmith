//! Narci through Netherese Puzzle-Ward.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    CombatState, DecisionMaker, Effect, LegalAction, ManaCost, StackEntry, StaticAbility, Step,
    Subtype, Supertype, Target, TriggerQueue, Until, apply_attacker_declarations,
    compute_legal_actions,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
        validate_stack_entry_targets,
    },
    ids::StableId,
    object::AttachmentTarget::Object,
    resolution::ResolutionProgram as Program,
};
fn fixture(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace(',',"").replace('\'',"-").replace(' ',"-"),"faces":[n]}))
        .remove(0)
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn trigger(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn ability(d: &CardDefinition, index: usize) -> Program {
    d.abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Triggered(t) => Some(t.effects.clone()),
            AbilityKind::Activated(t) => Some(t.effects.clone()),
            _ => None,
        })
        .nth(index)
        .unwrap()
}
fn aim(g: &mut GameState, mut entry: StackEntry, p: &Program, targets: Vec<Target>) {
    let req = requirements(
        g,
        p,
        entry.controller,
        Some(entry.object_id),
        entry.chosen_modes.as_deref(),
    );
    entry.target_assignments = build_target_assignments(&req, &targets, 0).unwrap();
    entry.targets = targets;
    g.push_to_stack(entry);
    assert!(
        !validate_stack_entry_targets(g, g.stack.last().unwrap())
            .unwrap()
            .2
    );
}
fn attack(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    let list: Vec<_> = ids
        .iter()
        .map(|&creature| {
            g.remove_summoning_sickness(creature);
            AttackerDeclaration {
                creature,
                target: AttackTarget::Player(B),
            }
        })
        .collect();
    apply_attacker_declarations(g, &mut combat, &mut q, &list).unwrap();
    g.combat = Some(combat);
    q
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn key(g: &GameState, id: ObjectId) -> StableId {
    g.object(id).unwrap().stable_id
}
fn now(g: &GameState, s: StableId) -> ObjectId {
    g.find_object_by_stable_id(s).unwrap()
}
fn put(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, A, Zone::Battlefield)
}
fn spell(g: &mut GameState, d: &CardDefinition, ts: Vec<Target>) {
    let x = g.create_object_from_definition(d, A, Zone::Stack);
    let e = StackEntry::new(x, A);
    if ts.is_empty() {
        g.push_to_stack(e)
    } else {
        aim(g, e, d.spell_effect.as_ref().unwrap(), ts)
    }
    resolve(g)
}
fn use_ability(g: &mut GameState, c: &Case, x: ObjectId, i: usize, ts: Vec<Target>) {
    let p = ability(&c.def, i);
    let e = StackEntry::ability(x, A, p.clone());
    if ts.is_empty() {
        g.push_to_stack(e)
    } else {
        aim(g, e, &p, ts)
    }
}
fn card(types: &[Subtype]) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Artifact, Creature])
        .subtypes(types.to_vec())
        .power_toughness(PowerToughness::fixed(2, 6))
        .build()
}
fn unit(g: &mut GameState, types: &[Subtype]) -> ObjectId {
    put(g, &card(types))
}
fn has(g: &GameState, x: ObjectId, t: Subtype) -> bool {
    g.current_has_subtype(x, t)
}
fn enter(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let x = g.create_object_from_definition(d, A, Zone::Stack);
    let k = key(g, x);
    g.push_to_stack(StackEntry::new(x, A));
    resolve(g);
    g.refresh_continuous_state().unwrap();
    let x = now(g, k);
    assert!(g.battlefield.contains(&x));
    x
}
fn sba(g: &mut GameState) {
    ironsmith::game_loop::check_and_apply_sbas_with(g, &mut TriggerQueue::new(), &mut First)
        .unwrap();
    g.refresh_continuous_state().unwrap();
}
fn make(n: &str, types: &[CardType], ts: &[Subtype], legend: bool) -> CardDefinition {
    let mut b = CardDefinitionBuilder::new(CardId::new(), n)
        .card_types(types.to_vec())
        .subtypes(ts.to_vec());
    if legend {
        b = b.supertypes(vec![Supertype::Legendary]);
    }
    if types.contains(&Creature) {
        b = b.power_toughness(PowerToughness::fixed(2, 3));
    }
    if types.contains(&Planeswalker) {
        b = b.loyalty(4);
    }
    b.build()
}
fn upkeep(g: &mut GameState, p: PlayerId) -> TriggerQueue {
    g.turn.active_player = p;
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn from(g: &mut GameState, mut q: TriggerQueue, x: ObjectId, n: usize) {
    q.entries.retain(|e| e.source == x);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn cast_action(g: &GameState, s: ObjectId) -> Option<LegalAction> {
    let menu = if g.object(s).unwrap().zone == Zone::Command {
        ironsmith::decision::compute_commander_actions(g, A)
    } else {
        compute_legal_actions(g, A)
    };
    menu.unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==s))
}
const BF: Zone = Zone::Battlefield;
const GY: Zone = Zone::Graveyard;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn use_on(g: &mut GameState, c: &Case, x: ObjectId, i: usize, y: ObjectId) {
    use_ability(g, c, x, i, vec![Target::Object(y)]);
    resolve(g);
    g.refresh_continuous_state().unwrap();
}
fn inert(ts: &[CardType]) -> CardDefinition {
    make("Typed", ts, &[], false)
}
fn stock(g: &mut GameState, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&inert(&[Land]), A, Zone::Library);
    }
}
fn activate(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
}
fn zone(g: &GameState, k: StableId) -> Zone {
    g.object(now(g, k)).unwrap().zone
}
struct Decline;
impl DecisionMaker for Decline {
    fn decide_boolean(
        &mut self,
        _: &GameState,
        _: &ironsmith::decisions::context::BooleanContext,
    ) -> bool {
        false
    }
}
fn decline(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Decline)
        .unwrap()
        .expect_complete();
}
const EX: Zone = Zone::Exile;
const L: Zone = Zone::Library;
const H: Zone = Zone::Hand;
const C: PlayerId = PlayerId(2);
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.turn_number = 2;
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g
}
fn play(g: &mut GameState, id: ObjectId) {
    let a = cast_action(&*g, id).unwrap();
    act(g, A, a, &mut First).unwrap();
}
fn use_now(g: &mut GameState, x: ObjectId) {
    let a = activate(g, x).unwrap();
    act(g, A, a, &mut First).unwrap();
}
fn end(g: &mut GameState) -> TriggerQueue {
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::End);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ironsmith::ObjectKind::Token)
        .collect()
}
fn effect(g: &mut GameState, e: Effect) {
    let s = g.new_object_id();
    g.push_to_stack(StackEntry::ability(s, A, vec![e]));
    resolve(g);
}
fn simple_spell() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Metal")
        .card_types(vec![Artifact])
        .mana_cost(ManaCost::from_generic(1))
        .build()
}
fn combat_damage(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    let mut co = CombatState::default();
    for &x in ids {
        co.attackers.push(AttackerInfo {
            creature: x,
            target: AttackTarget::Player(B),
        });
    }
    g.combat = Some(co.clone());
    let ev = execute_combat_damage_step(g, &co, false);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(g, &ev, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
use ironsmith::{
    AttackerInfo,
    decisions::context::{BooleanContext, SelectOptionsContext, TargetsContext},
    game_loop::{execute_combat_damage_step, queue_combat_damage_triggers},
};
struct Choose {
    targets: Vec<Target>,
    yes: bool,
}
impl DecisionMaker for Choose {
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        for t in &self.targets {
            assert!(c.requirements.iter().any(|r| r.legal_targets.contains(t)));
        }
        self.targets.clone()
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.yes && c.can_accept
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        First.decide_options(g, c)
    }
    fn decide_objects(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        if !self.yes && c.min == 0 {
            vec![]
        } else {
            First.decide_objects(g, c)
        }
    }
}
fn target(g: &mut GameState, mut q: TriggerQueue, x: ObjectId, y: ObjectId) {
    q.entries.retain(|e| e.source == x);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut Choose {
            targets: vec![Target::Object(y)],
            yes: true,
        },
    )
    .unwrap();
    assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(y)]);
}
fn attach(g: &mut GameState, c: &Case, y: ObjectId) -> ObjectId {
    let x = put(g, &c.def);
    assert!(g.attach_object_to_target(x, Object(y)));
    g.refresh_continuous_state().unwrap();
    x
}
struct Last;
impl DecisionMaker for Last {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        vec![c.options.iter().filter(|o| o.legal).last().unwrap().index]
    }
}
fn last(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Last)
        .unwrap()
        .expect_complete();
}
fn animate(g: &mut GameState, x: ObjectId) {
    for m in [
        Modification::AddCardTypes(vec![CardType::Creature]),
        Modification::SetPowerToughness {
            power: 3.into(),
            toughness: 3.into(),
            sublayer: ironsmith::continuous::PtSublayer::Setting,
        },
    ] {
        let src = g.new_object_id();
        g.effect_store.continuous_effects.add_effect(
            ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
        );
    }
    g.refresh_continuous_state().unwrap();
    assert!(g.object_has_card_type(x, CardType::Creature));
}
use ironsmith::{ChooseSpec, decision::BlockerDeclaration};
fn body(g: &mut GameState, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(&inert(&[Creature]), p, BF)
}
fn damage(g: &mut GameState, x: ObjectId, to: Target, n: i32) {
    let t = match to {
        Target::Player(p) => ChooseSpec::SpecificPlayer(p),
        Target::Object(y) => ChooseSpec::SpecificObject(y),
    };
    let p = g.current_controller(x).unwrap();
    g.push_to_stack(StackEntry::ability(x, p, vec![Effect::deal_damage(n, t)]));
    resolve(g);
}
fn narci(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let y = put(&mut g, &fixture("The Birth of Meletis"));
    let card = g.create_object_from_definition(&simple_spell(), A, L);
    let drawn = key(&g, card);
    for i in 1..=3 {
        effect(
            &mut g,
            Effect::put_counters(CounterType::Lore, 1, ChooseSpec::SpecificObject(y)),
        );
        let q = pending(&mut g);
        assert_eq!(
            q.entries.iter().filter(|v| v.source == y).count(),
            1,
            "chapter {i}"
        );
        from(&mut g, q, y, 1);
        resolve(&mut g);
        let q = pending(&mut g);
        assert_eq!(
            q.entries.iter().filter(|v| v.source == x).count(),
            usize::from(i == 3),
            "Narci after chapter {i}"
        );
        if i == 3 {
            let trigger = q.entries.iter().find(|v| v.source == x).unwrap();
            assert_eq!(trigger.triggering_event.object_id(), Some(y));
            assert_eq!(trigger.controller, A);
            assert_eq!(trigger.triggering_event.source_snapshot().map(|s| s.mana_value()), Some(2));
            assert_eq!(g.player(A).unwrap().life, 22, "chapter III");
        }
        from(&mut g, q, x, usize::from(i == 3));
    }
    // Stacking the chapter trigger also checks state-based actions. The
    // Saga is sacrificed and Narci's independent draw goes on top.
    assert_eq!(g.stack.len(), 2);
    let draw = g.stack.last().unwrap();
    assert_eq!(draw.object_id, x);
    assert_eq!(
        draw.triggering_event.as_ref().unwrap().kind(),
        ironsmith::events::EventKind::Sacrifice
    );
    resolve(&mut g);
    assert!(g.player(A).unwrap().hand.contains(&now(&g, drawn)));
    assert_eq!((g.player(B).unwrap().life, g.player(A).unwrap().life), (20, 22));

    let entry = g.stack.last().expect("final chapter trigger on stack");
    assert_eq!(entry.object_id, x);
    assert_eq!(
        entry.triggering_event.as_ref().unwrap().kind(),
        ironsmith::events::EventKind::ChapterAbilityResolved
    );
    resolve(&mut g);
    assert_eq!(
        (g.player(B).unwrap().life, g.player(A).unwrap().life),
        (18, 24),
        "opponent loses the Saga's mana value and controller gains it"
    );
}
fn rebound(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    g.add_counters(x, CounterType::Loyalty, 4).unwrap();
    let a = compute_legal_actions(&g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
        .nth(1)
        .unwrap();
    act(&mut g, A, a, &mut First).unwrap();
    resolve(&mut g);
    g.create_object_from_definition(&fixture("Opt"), A, GY);
    let s = g.create_object_from_definition(&fixture("Volcanic Vision"), A, H);
    let k = key(&g, s);
    fund(&mut g, "5rr");
    play(&mut g, s);
    if g.stack.len() == 2 {
        resolve(&mut g);
    }
    assert_eq!(g.stack.len(), 1);
    resolve(&mut g);
    assert_eq!(zone(&g, k), EX);
    g.next_turn();
    g.next_turn();
    let q = upkeep(&mut g, A);
    assert!(q.entries.is_empty());
}
fn ancient(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let y = unit(&mut g, &[]);
    g.create_object_from_definition(&simple_spell(), A, L);
    use_ability(&mut g, c, x, 1, vec![]);
    g.move_object_by_effect(x, GY).unwrap();
    resolve(&mut g);
    assert_eq!(g.player(A).unwrap().graveyard.len(), 2);
    let mut q = pending(&mut g);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(
        &mut g,
        &mut q,
        &mut Choose {
            targets: vec![Target::Object(y)],
            yes: true,
        },
    )
    .unwrap();
    resolve(&mut g);
    assert_eq!(g.damage_on(y), 1);
}
fn prowess(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let y = if c.id == 44541 {
        put(&mut g, &fixture("Monastery Swiftspear"))
    } else if c.id == 44546 {
        x
    } else {
        unit(&mut g, &[])
    };
    g.refresh_continuous_state().unwrap();
    let p = g.current_power(y).unwrap();
    let s = g.create_object_from_definition(&simple_spell(), A, H);
    fund(&mut g, "1");
    play(&mut g, s);
    let n = if c.id == 44541 { 2 } else { 1 };
    assert_eq!(g.stack.iter().filter(|e| e.object_id == y).count(), n);
    if c.id == 44547 {
        g.move_object_by_effect(x, GY).unwrap();
    }
    while g.stack.len() > 1 {
        resolve(&mut g);
    }
    assert_eq!(g.current_power(y), Some(p + n as i32));
}
fn metamorph(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let d = fixture("Nightveil Specter");
    let t = g.create_object_from_definition(&simple_spell(), B, L);
    let k = key(&g, t);
    for i in 0..2 {
        g.create_object_from_definition(&d, B, L);
        g.untap(x);
        let q = attack(&mut g, &[x]);
        from(&mut g, q, x, 1);
        resolve(&mut g);
        assert_eq!(g.current_name(x).as_deref(), Some("Nightveil Specter"));
        if i == 0 {
            let q = combat_damage(&mut g, &[x]);
            from(&mut g, q, x, 1);
            resolve(&mut g);
            assert_eq!(zone(&g, k), EX);
        }
        g.turn.phase = Phase::NextMain;
        g.turn.step = None;
        fund(&mut g, "1");
        assert_eq!(cast_action(&g, now(&g, k)).is_some(), i == 0);
        ironsmith::turn::execute_cleanup_step(&mut g);
        g.next_turn();
        g.next_turn();
        assert_eq!(g.current_name(x).as_deref(), Some("Nascent Metamorph"));
    }
}
fn scion(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let d = if c.id == 44576 {
        fixture("Stonecoil Serpent")
    } else {
        fixture("Craw Wurm")
    };
    let y = g.create_object_from_definition(&d, A, L);
    let k = key(&g, y);
    g.create_object_from_definition(&simple_spell(), B, L);
    let q = combat_damage(&mut g, &[x]);
    from(&mut g, q, x, 1);
    resolve(&mut g);
    assert_eq!(zone(&g, k), EX);
    g.turn.phase = Phase::NextMain;
    g.turn.step = None;
    fund(&mut g, "4gg");
    let t = now(&g, k);
    play(&mut g, t);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 6);
    assert_eq!(
        g.player(A).unwrap().life,
        if c.id == 44576 { 20 } else { 14 }
    );
    assert_eq!(g.stack[0].x_value.unwrap_or(0), 0);
}
fn legacy(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let mut d = fixture("Stonecoil Serpent");
    d.card.supertypes.push(Supertype::Legendary);
    let y = g.create_object_from_definition(&d, A, GY);
    let q = attack(&mut g, &[x]);
    target(&mut g, q, x, y);
    fund(&mut g, "3");
    struct Pay(usize);
    impl Pay {
        fn tick(&mut self) {
            self.0 += 1;
            assert!(self.0 <= 30, "Nashi payment did not complete")
        }
    }
    impl DecisionMaker for Pay {
        fn decide_number(
            &mut self,
            _: &GameState,
            c: &ironsmith::decisions::context::NumberContext,
        ) -> u32 {
            self.tick();
            3u32.clamp(c.min, c.max)
        }
        fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
            self.tick();
            c.can_accept
        }
        fn decide_objects(
            &mut self,
            g: &GameState,
            c: &ironsmith::decisions::context::SelectObjectsContext,
        ) -> Vec<ObjectId> {
            self.tick();
            First.decide_objects(g, c)
        }
        fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
            self.tick();
            if let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.description == "Confirm payment")
            {
                return vec![o.index];
            }
            First.decide_options(g, c)
        }
    }
    resolve_stack_entry_with(&mut g, &mut Pay(0))
        .unwrap()
        .expect_complete();
    assert_eq!(g.stack.last().unwrap().x_value, Some(3));
    resolve(&mut g);
    assert_eq!(g.counter_count(tokens(&g)[0], PLUS), 3);
}
fn rabbit(c: &Case) {
    for n in 0..3 {
        let mut g = game();
        let x = put(&mut g, &c.def);
        let y = creature(&mut g, "Control", if n == 0 { 3 } else { 4 }, 4);
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::BeginCombat);
        let mut q = TriggerQueue::new();
        ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
        from(&mut g, q, x, usize::from(n != 0));
        if n == 1 {
            g.move_object_by_effect(y, GY).unwrap();
        }
        if n > 0 {
            resolve(&mut g);
        }
        assert_eq!(g.counter_count(x, PLUS), u32::from(n == 2));
    }
}
fn emerge(c: &Case) {
    let mut g = game();
    let x = enter(&mut g, &c.def);
    trigger(&mut g);
    assert!(g.stack.last().unwrap().targets.is_empty());
    let y = put(&mut g, &fixture("Fires of Yavimaya"));
    let k = key(&g, y);
    change(&mut g, y, Modification::AddAbility(StaticAbility::shroud()));
    g.move_object_by_effect(x, GY).unwrap();
    resolve(&mut g);
    assert_eq!(zone(&g, k), H);
}
fn selection(c: &Case) {
    let mut g = game();
    for _ in 0..3 {
        g.create_object_from_definition(&simple_spell(), B, L);
    }
    let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
    aim(
        &mut g,
        StackEntry::new(s, A),
        c.def.spell_effect.as_ref().unwrap(),
        vec![Target::Player(B)],
    );
    assert_eq!(g.stack[0].target_assignments.len(), 1);
    resolve(&mut g);
}
fn blessing(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let y = unit(&mut g, &[]);
    use_ability(&mut g, c, x, 0, vec![Target::Object(y)]);
    last(&mut g);
    ironsmith::turn::execute_cleanup_step(&mut g);
    assert!(g.object_has_ability(y, &StaticAbility::trample()));
}
fn chosen(c: &Case) {
    let mut g = game();
    let y = unit(&mut g, &[]);
    let x = attach(&mut g, c, y);
    let k = key(&g, x);
    sba(&mut g);
    assert!(g.battlefield.contains(&x));
    change(&mut g, y, Modification::ChangeController(B));
    sba(&mut g);
    assert_eq!(zone(&g, k), GY);
}
fn way(c: &Case) {
    let mut g = game();
    let x = creature(&mut g, "Large", 6, 6);
    let y = body(&mut g, B);
    spell(&mut g, &c.def, vec![Target::Object(x), Target::Object(y)]);
    assert!(g.object_has_ability(x, &StaticAbility::trample()));
    assert_eq!(g.damage_on(y), 6);
    assert_eq!(g.player(B).unwrap().life, 20);
}
fn wrath(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    if c.id == 44626 {
        enter(&mut g, &fixture("Underground Sea"));
        let q = pending(&mut g);
        from(&mut g, q, x, 2);
    } else {
        let y = put(&mut g, &fixture("Swamp"));
        let z = g.create_object_from_definition(&fixture("Xantcha, Sleeper Agent"), A, H);
        let k = key(&g, z);
        let a = put(&mut g, &fixture("Quicksilver Amulet"));
        fund(&mut g, "4");
        use_now(&mut g, a);
        resolve(&mut g);
        assert_eq!(g.current_controller(now(&g, k)), Some(B));
        let q = pending(&mut g);
        from(&mut g, q, x, 1);
        resolve(&mut g);
        assert!(!g.battlefield.contains(&y));
        assert_eq!(zone(&g, k), BF);
    }
}
fn ship(c: &Case) {
    let mut g = game();
    let y = g.create_object_from_definition(&card(&[]), B, GY);
    let k = key(&g, y);
    let x = enter(&mut g, &c.def);
    let mut q = pending(&mut g);
    put_triggers_on_stack_with_dm(
        &mut g,
        &mut q,
        &mut Choose {
            targets: vec![Target::Player(B)],
            yes: true,
        },
    )
    .unwrap();
    resolve(&mut g);
    assert_eq!(zone(&g, k), EX);
    let z = g.move_object_by_effect(x, EX).unwrap();
    let x = g.move_object_by_effect(z, BF).unwrap();
    trigger(&mut g);
    resolve(&mut g);
    animate(&mut g, x);
    let q = combat_damage(&mut g, &[x]);
    from(&mut g, q, x, 1);
    resolve(&mut g);
    assert_eq!(zone(&g, k), EX);
}
fn beast(c: &Case) {
    let mut g = game();
    for p in [A, B] {
        g.create_object_from_definition(&simple_spell(), p, L);
    }
    let s = g.create_object_from_definition(&c.def, A, H);
    fund(&mut g, "6gg");
    play(&mut g, s);
    assert_eq!(g.stack.len(), 2);
    resolve(&mut g);
    assert_eq!(g.stack.len(), 1);
    let reply = g.create_object_from_definition(&fixture("Opt"), A, H);
    fund(&mut g, "u");
    assert!(cast_action(&g, reply).is_some());
    resolve(&mut g);
    assert_eq!(g.counter_count(g.battlefield[0], PLUS), 2);
}
fn nazar(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    stock(&mut g, 4);
    for _ in 0..3 {
        effect(&mut g, Effect::gain_life(1));
        trigger(&mut g);
        resolve(&mut g);
    }
    let q = attack(&mut g, &[x]);
    from(&mut g, q, x, 1);
    g.move_object_by_effect(x, GY).unwrap();
    resolve(&mut g);
    assert!(g.player(A).unwrap().hand.is_empty());
    assert_eq!(g.player(A).unwrap().life, 23);
}
fn mace(c: &Case) {
    let mut g = game();
    let y = unit(&mut g, &[]);
    attach(&mut g, c, y);
    let z = body(&mut g, B);
    let k = key(&g, z);
    g.push_to_stack(StackEntry::ability(z, B, vec![Effect::sacrifice_source()]));
    resolve(&mut g);
    let q = pending(&mut g);
    from(&mut g, q, y, 1);
    decline(&mut g);
    assert_eq!(zone(&g, k), BF);
    assert_eq!(g.current_controller(now(&g, k)), Some(A));
}
fn sanctuary(c: &Case) {
    for n in [0, 1, 3] {
        let mut g = game();
        let x = put(&mut g, &c.def);
        if n != 0 {
            put(
                &mut g,
                &fixture(if n == 1 {
                    "Llanowar Elves"
                } else {
                    "Watchwolf"
                }),
            );
        }
        let mut q = upkeep(&mut g, A);
        q.entries.retain(|e| e.source == x);
        assert_eq!(q.entries.len(), usize::from(n != 0));
        if n != 0 {
            put_triggers_on_stack_with_dm(
                &mut g,
                &mut q,
                &mut Choose {
                    targets: vec![Target::Player(B)],
                    yes: true,
                },
            )
            .unwrap();
            resolve(&mut g);
        }
        assert_eq!(g.player(B).unwrap().life, 20 - n);
    }
}
fn dominance(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let k = key(&g, x);
    spell(&mut g, &fixture("Disenchant"), vec![Target::Object(x)]);
    assert_eq!(zone(&g, k), EX);
    assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
}
fn covenant(c: &Case) {
    let mut g = game();
    let y = unit(&mut g, &[Subtype::Zombie]);
    for _ in 0..2 {
        g.create_object_from_definition(&inert(&[Creature]), B, GY);
    }
    let x = enter(&mut g, &c.def);
    let mut q = pending(&mut g);
    put_triggers_on_stack_with_dm(
        &mut g,
        &mut q,
        &mut Choose {
            targets: vec![Target::Player(B)],
            yes: true,
        },
    )
    .unwrap();
    assert_eq!(g.stack.last().unwrap().object_id, x);
    resolve(&mut g);
    g.refresh_continuous_state().unwrap();
    let ts = tokens(&g);
    assert_eq!(ts.len(), 2);
    for t in ts.into_iter().chain([y]) {
        assert!(has(&g, t, Subtype::Zombie));
        assert_eq!(g.current_controller(t), Some(A));
        assert!(g.object_has_ability(t, &StaticAbility::lifelink()));
    }
}
fn magemark(c: &Case) {
    let mut g = game();
    let y = put(&mut g, &fixture("Doomed Traveler"));
    let k = key(&g, y);
    let x = attach(&mut g, c, y);
    let a = key(&g, x);
    let z = put(&mut g, &fixture("Holy Strength"));
    let b = key(&g, z);
    assert!(g.attach_object_to_target(z, Object(y)));
    spell(&mut g, &fixture("Murder"), vec![Target::Object(y)]);
    sba(&mut g);
    assert_eq!(zone(&g, k), H);
    assert_eq!(zone(&g, a), GY);
    assert_eq!(zone(&g, b), GY);
    let q = pending(&mut g);
    from(&mut g, q, y, 0);
}
fn necromancy(c: &Case) {
    let mut g = game();
    let d = fixture(match c.id {
        44733 => "Clone",
        44735 => "White Knight",
        _ => "Craw Wurm",
    });
    let donor = if c.id == 44733 {
        Some(put(&mut g, &fixture("Craw Wurm")))
    } else {
        None
    };
    let y = g.create_object_from_definition(&d, A, GY);
    let k = key(&g, y);
    let x = enter(&mut g, &c.def);
    let a = key(&g, x);
    let q = pending(&mut g);
    target(&mut g, q, x, y);
    assert_eq!(zone(&g, k), GY);
    if let Some(i) = donor {
        struct Copy(ObjectId);
        impl DecisionMaker for Copy {
            fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
                if let Some(o) = c
                    .options
                    .iter()
                    .find(|o| o.legal && o.object_id == Some(self.0))
                {
                    return vec![o.index];
                }
                First.decide_options(g, c)
            }
            fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                c.can_accept
            }
            fn decide_objects(
                &mut self,
                g: &GameState,
                c: &ironsmith::decisions::context::SelectObjectsContext,
            ) -> Vec<ObjectId> {
                First.decide_objects(g, c)
            }
        }
        resolve_stack_entry_with(&mut g, &mut Copy(i))
            .unwrap()
            .expect_complete();
        g.refresh_continuous_state().unwrap()
    } else {
        resolve(&mut g)
    }
    assert_eq!(zone(&g, k), BF);
    let z = now(&g, k);
    if c.id == 44735 {
        assert_eq!(g.object(x).unwrap().attached_to, None);
        let mut q = TriggerQueue::new();
        ironsmith::game_loop::check_and_apply_sbas_with(&mut g, &mut q, &mut First).unwrap();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert_eq!(zone(&g, a), GY);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        resolve(&mut g);
        assert_eq!(zone(&g, k), GY);
    } else {
        assert_eq!(g.object(x).unwrap().attached_to, Some(Object(z)));
        assert_eq!(g.current_name(z).as_deref(), Some("Craw Wurm"));
        assert!(g.stack.is_empty());
    }
}
fn dragon(c: &Case) {
    let mut g = three();
    let x = put(&mut g, &c.def);
    for p in [B, C] {
        for _ in 0..4 {
            g.create_object_from_definition(&simple_spell(), p, L);
        }
    }
    let q = combat_damage(&mut g, &[x]);
    from(&mut g, q, x, 1);
    fund(&mut g, "6");
    resolve(&mut g);
    assert_eq!(tokens(&g).len(), 1);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 4);
    for p in [B, C] {
        assert_eq!(g.player(p).unwrap().graveyard.len(), 2);
    }
}
fn blocked(g: &mut GameState, x: ObjectId, b: ObjectId) -> TriggerQueue {
    let mut co = CombatState::default();
    co.attackers.push(AttackerInfo {
        creature: x,
        target: AttackTarget::Player(B),
    });
    co.blockers.insert(x, vec![b]);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    g.combat = Some(co.clone());
    let events = execute_combat_damage_step(g, &co, false);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(g, &events, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn regent(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let y = creature(&mut g, "Attacker", 4, 2);
    let k = key(&g, y);
    change(
        &mut g,
        y,
        Modification::AddAbility(StaticAbility::trample()),
    );
    let b = g.create_object_from_definition(&fixture("Grizzly Bears"), B, BF);
    let mut q = blocked(&mut g, y, b);
    assert_eq!(g.player(B).unwrap().life, 18);
    ironsmith::game_loop::check_and_apply_sbas_with(&mut g, &mut q, &mut First).unwrap();
    assert_eq!(zone(&g, k), GY);
    from(&mut g, q, x, 1);
    resolve(&mut g);
    assert_eq!(g.counter_count(now(&g, k), PLUS), 0);
}
fn potency(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    if c.id == 44759 {
        let y = g.create_object_from_definition(&simple_spell(), A, H);
        let k = key(&g, y);
        effect(&mut g, Effect::discard(1));
        let q = pending(&mut g);
        from(&mut g, q, x, 1);
        let y = now(&g, k);
        g.move_object_by_effect(y, H).unwrap();
        resolve(&mut g);
        assert_eq!(zone(&g, k), H);
        assert!(g.exile.is_empty());
    } else {
        stock(&mut g, 2);
        use_now(&mut g, x);
        resolve(&mut g);
        let y = g.exile[0];
        let k = key(&g, y);
        assert!(g.is_face_down(y));
        for p in [A, B] {
            assert!(!g.can_player_look_at_face_down_exiled_card(y, p));
        }
        let mut q = end(&mut g);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        resolve(&mut g);
        assert_eq!(zone(&g, k), H);
    }
}
const MINUS: CounterType = CounterType::MinusOneMinusOne;
fn skitter(c: &Case) {
    for p in [A, B] {
        let mut g = game();
        let x = put(&mut g, &c.def);
        let y = body(&mut g, p);
        if p == A {
            change(&mut g, y, Modification::ChangeController(B));
        }
        let k = key(&g, y);
        g.add_counters(y, MINUS, 1).unwrap();
        g.move_object_by_effect(y, GY).unwrap();
        assert!(g.player(p).unwrap().graveyard.contains(&now(&g, k)));
        let q = pending(&mut g);
        from(&mut g, q, x, 1);
        resolve(&mut g);
        assert_eq!(zone(&g, k), BF);
        let t = now(&g, k);
        assert_eq!(g.current_controller(t), Some(A));
        assert_eq!(g.counter_count(t, MINUS), 0);
    }
}
#[derive(Default)]
struct Look(Vec<usize>);
impl DecisionMaker for Look {
    fn view_cards(
        &mut self,
        _: &GameState,
        _: PlayerId,
        ids: &[ObjectId],
        c: &ironsmith::decisions::context::ViewCardsContext,
    ) {
        if !c.public {
            self.0.push(ids.len());
        }
    }
    fn decide_objects(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        First.decide_objects(g, c)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
}
fn synthesis(c: &Case) {
    let mut g = game();
    stock(&mut g, 8);
    let y = unit(&mut g, &[]);
    let x = attach(&mut g, c, y);
    g.add_counters(y, PLUS, 3).unwrap();
    g.move_object_by_effect(y, GY).unwrap();
    let q = pending(&mut g);
    from(&mut g, q, x, 1);
    let mut dm = Look::default();
    resolve_stack_entry_with(&mut g, &mut dm)
        .unwrap()
        .expect_complete();
    assert!(dm.0.contains(&5));
    assert_eq!(g.player(A).unwrap().hand.len(), 1);
}
fn hex(c: &Case) {
    for n in [0, 2, 7] {
        let mut g = game();
        for _ in 0..n {
            body(&mut g, A);
        }
        spell(&mut g, &c.def, vec![]);
        assert_eq!(tokens(&g).len(), 6);
        for t in tokens(&g) {
            assert!(has(&g, t, Subtype::Zombie) && g.is_tapped(t));
        }
        assert_eq!(g.battlefield.len(), 6 + usize::from(n == 7));
    }
}
fn nectar(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let y = g.create_object_from_definition(&card(&[Subtype::Elf]), B, BF);
    use_on(&mut g, c, x, 0, y);
    damage(&mut g, y, Target::Player(A), 2);
    assert_eq!(g.player(A).unwrap().life, 18);
    assert_eq!(g.player(B).unwrap().life, 22);
}
fn needlebite(c: &Case) {
    let mut g = game();
    let s = g.create_object_from_definition(&c.def, A, H);
    fund(&mut g, "b");
    assert!(cast_action(&g, s).is_none());
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        src,
        B,
        vec![Effect::gain_life(4), Effect::lose_life(6)],
    ));
    resolve(&mut g);
    assert_eq!(g.player(B).unwrap().life, 18);
    let a = cast_action(&g, s).unwrap();
    act(
        &mut g,
        A,
        a,
        &mut Choose {
            targets: vec![Target::Player(B)],
            yes: true,
        },
    )
    .unwrap();
    resolve(&mut g);
    assert_eq!(g.player(B).unwrap().life, 13);
}
fn neera(c: &Case) {
    let mut g = game();
    put(&mut g, &c.def);
    if c.id == 44817 {
        let s = g.create_object_from_definition(&fixture("Disenchant"), A, H);
        fund(&mut g, "1w");
        assert!(cast_action(&g, s).is_none());
        put(&mut g, &simple_spell());
        assert!(cast_action(&g, s).is_some());
    } else {
        let s = g.create_object_from_definition(&simple_spell(), A, H);
        let k = key(&g, s);
        let y = g.create_object_from_definition(&fixture("Opt"), A, L);
        let t = key(&g, y);
        stock(&mut g, 2);
        fund(&mut g, "1");
        play(&mut g, s);
        struct YesNo(bool);
        impl DecisionMaker for YesNo {
            fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                let a = !self.0;
                self.0 = true;
                a && c.can_accept
            }
            fn decide_objects(
                &mut self,
                _: &GameState,
                _: &ironsmith::decisions::context::SelectObjectsContext,
            ) -> Vec<ObjectId> {
                vec![]
            }
        }
        resolve_stack_entry_with(&mut g, &mut YesNo(false))
            .unwrap()
            .expect_complete();
        assert!(g.stack.is_empty());
        assert_eq!(g.player(A).unwrap().library.len(), 4);
        assert_eq!(g.player(A).unwrap().library.last(), Some(&now(&g, k)));
        assert_eq!(zone(&g, t), L);
    }
}
fn nefarox(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let b = body(&mut g, B);
    let mut q = attack(&mut g, &[x]);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    assert_eq!(g.stack.len(), 2);
    resolve(&mut g);
    resolve(&mut g);
    assert_eq!(g.turn.step, Some(Step::DeclareAttackers));
    assert!(!g.battlefield.contains(&b));
}
fn champion(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    put(&mut g, &fixture("Thought Reflection"));
    stock(&mut g, 8);
    for _ in 0..2 {
        g.create_object_from_definition(&simple_spell(), A, H);
    }
    let q = combat_damage(&mut g, &[x]);
    from(&mut g, q, x, 1);
    resolve(&mut g);
    assert_eq!(g.player(A).unwrap().hand.len(), 4);
    assert_eq!(g.player(A).unwrap().mana_pool.red, 2);
}
fn worthy(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    for i in 0..=2 {
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.current_power(x), Some(if i <= 1 { 4 } else { 2 }));
        g.create_object_from_definition(&simple_spell(), A, H);
    }
}
fn nekrataal(c: &Case) {
    for own in [false, true] {
        let mut g = game();
        let y = own.then(|| body(&mut g, A));
        let x = enter(&mut g, &c.def);
        let q = pending(&mut g);
        from(&mut g, q, x, 1);
        if let Some(y) = y {
            assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(y)]);
            resolve(&mut g);
            assert!(!g.battlefield.contains(&y));
        } else {
            assert!(g.stack.is_empty());
        }
    }
}
fn nelly(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let y = body(&mut g, B);
    assert!(g.set_suspected(y));
    let q = attack(&mut g, &[x]);
    target(&mut g, q, x, y);
    resolve(&mut g);
    assert!(g.is_suspected(y));
}
fn nemesis(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &fixture("Savannah Lions"));
    let y = body(&mut g, A);
    attack(&mut g, &[x, y]);
    let s = g.create_object_from_definition(&c.def, A, H);
    fund(&mut g, "bb");
    let a = cast_action(&g, s).unwrap();
    act(
        &mut g,
        A,
        a,
        &mut Choose {
            targets: vec![Target::Object(y)],
            yes: true,
        },
    )
    .unwrap();
    resolve(&mut g);
    assert!(g.battlefield.contains(&x) && !g.battlefield.contains(&y));
    assert_eq!(tokens(&g).len(), 1);
}
fn neoform(c: &Case) {
    let mut g = game();
    let y = put(&mut g, &fixture("Llanowar Elves"));
    let z = g.create_object_from_definition(&fixture("Grizzly Bears"), A, L);
    let k = key(&g, z);
    let s = g.create_object_from_definition(&c.def, A, H);
    fund(&mut g, "gu");
    play(&mut g, s);
    assert!(!g.battlefield.contains(&y));
    resolve(&mut g);
    assert_eq!(zone(&g, k), BF);
    assert_eq!(g.counter_count(now(&g, k), PLUS), 1);
}
fn academy(c: &Case) {
    let mut g = game();
    put(&mut g, &c.def);
    let y = g.create_object_from_definition(&simple_spell(), A, H);
    let k = key(&g, y);
    g.create_object_from_definition(&inert(&[Land]), A, H);
    let x = body(&mut g, B);
    g.push_to_stack(StackEntry::ability(
        x,
        B,
        vec![Effect::discard_player(
            1,
            ironsmith::PlayerFilter::Specific(A),
            false,
        )],
    ));
    #[derive(Default)]
    struct Reveal { chose_top: bool }
    impl DecisionMaker for Reveal {
        fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
            c.can_accept
        }
        fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
            // The replacement description mentions revealing the card.
            // Its separate destination options are Graveyard and Top of library.
            if let Some(top) = c.options.iter().find(|o| o.legal && o.description == "Top of library") {
                self.chose_top = true;
                return vec![top.index];
            }
            if let Some(o) = c.options.iter().find(|o| {
                o.legal
                    && (o.description.contains("Nephalia Academy")
                        || o.description.contains("Reveal"))
            }) {
                return vec![o.index];
            }
            First.decide_options(g, c)
        }
        fn decide_objects(
            &mut self,
            g: &GameState,
            c: &ironsmith::decisions::context::SelectObjectsContext,
        ) -> Vec<ObjectId> {
            First.decide_objects(g, c)
        }
    }
    let mut reveal = Reveal::default();
    resolve_stack_entry_with(&mut g, &mut reveal)
        .unwrap()
        .expect_complete();
    assert!(reveal.chose_top, "discard replacement must offer the library destination");
    assert_eq!(zone(&g, k), L);
    assert_eq!(g.player(A).unwrap().library.last(), Some(&now(&g, k)));
    assert!(g.player(A).unwrap().graveyard.is_empty());
}
fn neriv(c: &Case) {
    let mut results = vec![];
    for rev in [false, true] {
        let mut g = game();
        put(&mut g, &c.def);
        let x = enter(&mut g, &fixture("Stampeding Rhino"));
        match c.id {
            44881 => {
                effect(
                    &mut g,
                    Effect::prevent_damage(1, ChooseSpec::SpecificPlayer(B), Until::EndOfTurn),
                );
                struct Order(bool, Vec<PlayerId>);
                impl DecisionMaker for Order {
                    fn decide_options(
                        &mut self,
                        g: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        if c.options.len() == 2 {
                            self.1.push(c.player);
                            vec![c.options[self.0 as usize].index]
                        } else {
                            First.decide_options(g, c)
                        }
                    }
                }
                let mut dm = Order(rev, vec![]);
                g.push_to_stack(StackEntry::ability(
                    x,
                    A,
                    vec![Effect::deal_damage(3, ChooseSpec::SpecificPlayer(B))],
                ));
                resolve_stack_entry_with(&mut g, &mut dm)
                    .unwrap()
                    .expect_complete();
                assert_eq!(dm.1, [B]);
                results.push(g.player(B).unwrap().life);
            }
            44882 => {
                g.remove_summoning_sickness(x);
                let y = g.create_object_from_definition(&fixture("Grizzly Bears"), B, BF);
                blocked(&mut g, x, y);
                assert_eq!(g.damage_on(y), 4);
                assert_eq!(g.player(B).unwrap().life, 16);
            }
            _ => {
                change(
                    &mut g,
                    x,
                    Modification::AddAbility(StaticAbility::lifelink()),
                );
                damage(&mut g, x, Target::Player(B), 3);
                assert_eq!(g.player(B).unwrap().life, 14);
                assert_eq!(g.player(A).unwrap().life, 26);
            }
        }
    }
    if c.id == 44881 {
        results.sort();
        assert_eq!(results, [15, 16]);
    }
}
fn boar(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let a = body(&mut g, B);
    let b = body(&mut g, B);
    for _ in 0..2 {
        g.create_object_from_definition(&fixture("Opt"), B, L);
    }
    let mut q = attack(&mut g, &[x]);
    let mut co = g.combat.take().unwrap();
    g.turn.step = Some(Step::DeclareBlockers);
    ironsmith::game_loop::apply_blocker_declarations(
        &mut g,
        &mut co,
        &mut q,
        &[a, b].map(|blocker| BlockerDeclaration {
            blocker,
            blocking: x,
        }),
        B,
    )
    .unwrap();
    g.combat = Some(co);
    from(&mut g, q, x, 2);
    for n in [1, 2] {
        resolve(&mut g);
        assert_eq!(g.player(B).unwrap().hand.len(), n);
    }
    assert_eq!(g.damage_on(a), 0);
    g.turn.priority_player = Some(B);
    g.player_mut(B)
        .unwrap()
        .mana_pool
        .add(ironsmith::ManaSymbol::Blue, 1);
    assert!(
        compute_legal_actions(&g, B)
            .unwrap()
            .iter()
            .any(|a| matches!(a, LegalAction::CastSpell { .. }))
    );
}
fn warden(c: &Case) {
    let mut g = game();
    stock(&mut g, 7);
    let d = fixture("Forest");
    put(&mut g, &d);
    let x = enter(&mut g, &c.def);
    let q = pending(&mut g);
    from(&mut g, q, x, 1);
    put(&mut g, &d);
    put(&mut g, &d);
    let mut dm = Look::default();
    resolve_stack_entry_with(&mut g, &mut dm)
        .unwrap()
        .expect_complete();
    assert!(dm.0.contains(&3));
}
fn nest(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let y = body(&mut g, B);
    effect(
        &mut g,
        Effect::put_counters(MINUS, 5, ChooseSpec::SpecificObject(y)),
    );
    let mut q = pending(&mut g);
    ironsmith::game_loop::check_and_apply_sbas_with(&mut g, &mut q, &mut First).unwrap();
    assert!(!g.battlefield.contains(&y));
    from(&mut g, q, x, 1);
    resolve(&mut g);
    assert_eq!(tokens(&g).len(), 5);
}
fn void(c: &Case) {
    for p in [A, B] {
        for d in [simple_spell(), fixture("Ornithopter")] {
            let mut g = game();
            let x = put(&mut g, &c.def);
            g.turn.active_player = p;
            g.turn.priority_player = Some(p);
            let y = g.create_object_from_definition(&d, p, H);
            let k = key(&g, y);
            if d.card.name == "Metal" {
                g.player_mut(p)
                    .unwrap()
                    .mana_pool
                    .add(ironsmith::ManaSymbol::Colorless, 1);
            }
            let a = compute_legal_actions(&g, p)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==y))
                .unwrap();
            act(&mut g, p, a, &mut First).unwrap();
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack.last().unwrap().object_id, x);
            resolve(&mut g);
            assert!(g.stack.is_empty());
            assert_eq!(zone(&g, k), GY);
        }
    }
}
fn puzzle(c: &Case) {
    struct Scry(bool);
    impl DecisionMaker for Scry {
        fn decide_partition(
            &mut self,
            g: &GameState,
            c: &ironsmith::decisions::context::PartitionContext,
        ) -> Vec<ObjectId> {
            assert!(g.player(A).unwrap().hand.is_empty());
            assert_eq!(c.cards.len(), 4);
            self.0 = true;
            vec![]
        }
    }
    let mut g = game();
    stock(&mut g, 6);
    let x = put(&mut g, &c.def);
    let q = upkeep(&mut g, A);
    from(&mut g, q, x, 1);
    g.force_next_die_roll(4);
    let mut dm = Scry(false);
    resolve_stack_entry_with(&mut g, &mut dm)
        .unwrap()
        .expect_complete();
    assert!(dm.0);
    assert!(g.player(A).unwrap().hand.is_empty());
    let q = pending(&mut g);
    from(&mut g, q, x, 1);
    resolve(&mut g);
    assert_eq!(g.player(A).unwrap().hand.len(), 1);
}

pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "narci" => narci(c),
        "rebound" => rebound(c),
        "ancient" => ancient(c),
        "prowess" => prowess(c),
        "metamorph" => metamorph(c),
        "scion" => scion(c),
        "legacy" => legacy(c),
        "rabbit" => rabbit(c),
        "emerge" => emerge(c),
        "selection" => selection(c),
        "blessing" => blessing(c),
        "chosen" => chosen(c),
        "way" => way(c),
        "wrath" => wrath(c),
        "ship" => ship(c),
        "beast" => beast(c),
        "nazar" => nazar(c),
        "mace" => mace(c),
        "sanctuary" => sanctuary(c),
        "dominance" => dominance(c),
        "covenant" => covenant(c),
        "magemark" => magemark(c),
        "necromancy" => necromancy(c),
        "dragon" => dragon(c),
        "regent" => regent(c),
        "potency" => potency(c),
        "skitter" => skitter(c),
        "synthesis" => synthesis(c),
        "hex" => hex(c),
        "nectar" => nectar(c),
        "needlebite" => needlebite(c),
        "neera" => neera(c),
        "nefarox" => nefarox(c),
        "champion" => champion(c),
        "worthy" => worthy(c),
        "nekrataal" => nekrataal(c),
        "nelly" => nelly(c),
        "nemesis" => nemesis(c),
        "neoform" => neoform(c),
        "academy" => academy(c),
        "neriv" => neriv(c),
        "boar" => boar(c),
        "warden" => warden(c),
        "nest" => nest(c),
        "void" => void(c),
        "puzzle" => puzzle(c),
        _ => unreachable!(),
    }
}
