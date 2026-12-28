//! Mutinous Massacre to Naomi, including source mismatches.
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
fn step(g: &mut GameState, x: ObjectId) {
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    from(g, q, x, 1);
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
fn attach(g: &mut GameState, c: &Case, y: ObjectId) -> ObjectId {
    let x = put(g, &c.def);
    assert!(g.attach_object_to_target(x, Object(y)));
    g.refresh_continuous_state().unwrap();
    x
}
fn mana(g: &GameState, x: ObjectId) -> bool {
    compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::ActivateManaAbility{source,..} if *source==x))
}
fn attack_at(g: &mut GameState, x: ObjectId, t: AttackTarget) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.remove_summoning_sickness(x);
    let mut q = TriggerQueue::new();
    let mut co = CombatState::default();
    apply_attacker_declarations(
        g,
        &mut co,
        &mut q,
        &[AttackerDeclaration {
            creature: x,
            target: t,
        }],
    )
    .unwrap();
    g.combat = Some(co);
    q
}
fn move_all(g: &mut GameState, from: Zone, to: Zone) {
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        src,
        A,
        vec![Effect::move_to_zone(
            ironsmith::ChooseSpec::All(ironsmith::ObjectFilter::default().in_zone(from)),
            to,
            false,
        )],
    ));
    resolve(g);
}
use ironsmith::{ManaSymbol, decision::BlockerDeclaration};
fn fixture_spell(n: &str, v: u32, ts: Vec<CardType>) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), n)
        .card_types(ts)
        .mana_cost(ManaCost::from_generic(v))
        .power_toughness(PowerToughness::fixed(2, 6))
        .build()
}
fn moria(c: &Case) {
    // Snapshot places the Marauder ruling on Mount Doom. Test only on the named card.
    assert_eq!(c.def.card.name.as_str(), "Mount Doom");
    assert!(c.comment.contains("Moria Marauder"));
    let mut g = game();
    let x = put(&mut g, &fixture("Moria Marauder"));
    let y = g.create_object_from_definition(&simple_spell(), A, L);
    let k = key(&g, y);
    let q = combat_damage(&mut g, &[x]);
    from(&mut g, q, x, 1);
    resolve(&mut g);
    let y = now(&g, k);
    assert_eq!(zone(&g, k), EX);
    fund(&mut g, "1");
    assert!(cast_action(&g, y).is_none());
    g.turn.phase = Phase::NextMain;
    g.turn.step = None;
    play(&mut g, y);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
}
fn massacre(c: &Case) {
    let mut g = game();
    let mut sets = vec![];
    for n in [1, 2] {
        let d = fixture_spell("Unit", n, vec![Creature]);
        let a = put(&mut g, &d);
        g.tap(a);
        let b = put(&mut g, &d);
        let z = g.create_object_from_definition(&d, B, BF);
        g.tap(z);
        sets.push([a, b, z]);
    }
    spell(&mut g, &c.def, vec![]);
    assert_eq!(g.battlefield.len(), 3);
    for x in sets
        .into_iter()
        .flatten()
        .filter(|x| g.battlefield.contains(x))
    {
        assert!(!g.is_tapped(x));
        assert_eq!(g.current_controller(x), Some(A));
        assert!(g.object_has_ability(x, &StaticAbility::haste()));
    }
}
fn mutual(c: &Case) {
    let mut g = game();
    g.turn.active_player = B;
    let x = put(&mut g, &fixture("Plumeveil"));
    let y = g.create_object_from_definition(&card(&[]), B, BF);
    let s = g.create_object_from_definition(&c.def, A, H);
    fund(&mut g, "b");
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
    assert!(!g.battlefield.contains(&x));
    assert_eq!(g.stack.len(), 1);
    resolve(&mut g);
    assert!(!g.battlefield.contains(&y));
}
fn muzzio(c: &Case) {
    for gone in [true, false] {
        let mut g = game();
        let x = put(&mut g, &c.def);
        let y = put(&mut g, &simple_spell());
        let z = g.create_object_from_definition(&simple_spell(), A, L);
        let k = key(&g, z);
        use_ability(&mut g, c, x, 0, vec![]);
        if gone {
            g.move_object_by_effect(y, GY).unwrap();
        }
        resolve(&mut g);
        assert_eq!(zone(&g, k), if gone { L } else { BF });
    }
}
fn tracker(c: &Case) {
    let mut g = game();
    for name in ["Prized Elephant", "Vampire Nighthawk", "Prized Elephant"] {
        g.create_object_from_definition(&fixture(name), A, L);
    }
    let x = enter(&mut g, &c.def);
    let q = pending(&mut g);
    from(&mut g, q, x, 1);
    resolve(&mut g);
    assert_eq!(
        g.current_name(*g.player(A).unwrap().library.last().unwrap())
            .as_deref(),
        Some("Vampire Nighthawk")
    );
}
fn golem(c: &Case) {
    let mut g = game();
    put(&mut g, &c.def);
    let d = fixture_spell("Unit", 2, vec![Artifact, Creature]);
    let s = g.create_object_from_definition(&d, A, H);
    assert!(g.current_abilities(s).unwrap().is_empty());
    fund(&mut g, "1");
    play(&mut g, s);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    assert!(
        !g.current_abilities(g.stack[0].object_id)
            .unwrap()
            .is_empty()
    );
}
fn lattice(c: &Case) {
    let mut g = game();
    let d = fixture("Llanowar Elves");
    let x = put(&mut g, &d);
    put(&mut g, &c.def);
    if c.id == 44105 {
        g.refresh_continuous_state().unwrap();
        assert!(g.object_has_card_type(x, Artifact));
        for z in [L, H, GY, EX, Zone::Stack] {
            let y = g.create_object_from_definition(&d, A, z);
            g.refresh_continuous_state().unwrap();
            assert!(!g.object_has_card_type(y, Artifact));
            assert_eq!(g.current_colors(y), Some(ironsmith::ColorSet::COLORLESS));
        }
    } else {
        let y = put(&mut g, &fixture("Holy Strength"));
        let k = key(&g, y);
        assert!(g.attach_object_to_target(y, Object(x)));
        put(&mut g, &fixture("March of the Machines"));
        g.refresh_continuous_state().unwrap();
        assert!(g.object_has_card_type(y, Creature));
        sba(&mut g);
        assert_eq!(zone(&g, k), GY);
    }
}
fn sphere(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let y = unit(&mut g, &[Subtype::Myr]);
    let z = unit(&mut g, &[Subtype::Myr]);
    let q = attack(&mut g, &[x]);
    from(&mut g, q, x, 1);
    assert!(!g.is_tapped(y));
    if c.id == 44117 {
        g.move_object_by_effect(x, GY).unwrap();
    }
    if c.id == 44119 {
        g.tap(z);
    }
    resolve(&mut g);
    assert!(g.is_tapped(y) && g.is_tapped(z));
    let n = if c.id == 44119 { 1 } else { 2 };
    assert_eq!(g.player(B).unwrap().life, 20 - n);
    if c.id != 44117 {
        assert_eq!(g.current_power(x), Some(4 + n));
    }
}
fn propagator(c: &Case) {
    let mut g = game();
    let mut x = put(&mut g, &c.def);
    fund(&mut g, "6");
    for i in 1..=2 {
        g.remove_summoning_sickness(x);
        use_now(&mut g, x);
        resolve(&mut g);
        assert_eq!(tokens(&g).len(), i);
        x = *tokens(&g).last().unwrap();
        assert_eq!(g.current_name(x).as_deref(), Some("Myr Propagator"));
    }
}
fn reservoir(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    fund(&mut g, "3");
    g.create_object_from_definition(&c.def, A, GY);
    assert!(!has(&g, x, Subtype::Myr));
    assert!(activate(&g, x).is_none());
    let y = g.create_object_from_definition(&card(&[Subtype::Myr]), A, GY);
    let k = key(&g, y);
    use_now(&mut g, x);
    resolve(&mut g);
    assert_eq!(zone(&g, k), H);
}
fn myra(c: &Case) {
    use ironsmith::{
        events::{KeywordActionEvent, KeywordActionKind},
        triggers::TriggerEvent,
    };
    let mut g = game();
    let x = put(&mut g, &c.def);
    let y = g.create_object_from_definition(&fixture("Opt"), A, GY);
    let k = key(&g, y);
    let d = make("Ride", &[Artifact], &[Subtype::Attraction], false);
    let z = put(&mut g, &d);
    let p = ability(&c.def, 1);
    g.object_mut(x).unwrap().x_value = Some(1);
    let e = StackEntry::ability(x, A, p.clone()).with_x(1);
    aim(&mut g, e, &p, vec![Target::Object(y)]);
    assert_eq!(g.stack.last().unwrap().targets.len(), 1);
    let a = if c.id == 44150 {
        g.move_object_by_effect(z, EX).unwrap();
        put(&mut g, &d)
    } else {
        z
    };
    resolve(&mut g);
    assert_eq!(zone(&g, k), EX);
    let counter = CounterType::Named("midway".into());
    assert_eq!(g.counter_count(a, counter.clone()), 1);
    if c.id == 44149 {
        stock(&mut g, 6);
        g.remove_counters(a, counter, 1, None, None).unwrap();
        g.move_object_by_effect(x, GY).unwrap();
        for _ in 0..2 {
            let e = TriggerEvent::new_with_provenance(
                KeywordActionEvent::new(KeywordActionKind::VisitAttraction, A, a, 1),
                Default::default(),
            );
            g.queue_trigger_event(Default::default(), e);
            trigger(&mut g);
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g);
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g);
            assert_eq!(zone(&g, k), EX);
        }
    }
}
fn smith(c: &Case) {
    let mut g = game();
    put(&mut g, &c.def);
    let s = g.create_object_from_definition(&simple_spell(), A, H);
    fund(&mut g, "5");
    play(&mut g, s);
    assert_eq!(g.stack.len(), 2);
    resolve(&mut g);
    assert_eq!(tokens(&g).len(), 1);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 3);
}
fn mysterio(c: &Case) {
    let mut g = game();
    unit(&mut g, &[Subtype::Villain]);
    let x = enter(&mut g, &c.def);
    let q = pending(&mut g);
    from(&mut g, q, x, 1);
    g.move_object_by_effect(x, GY).unwrap();
    trigger(&mut g);
    while !g.stack.is_empty() {
        resolve(&mut g);
    }
    trigger(&mut g);
    assert!(g.stack.is_empty());
    assert_eq!(tokens(&g).len(), 1);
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
fn barrier(c: &Case) {
    let d = PlayerId(3);
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
    g.turn = game().turn;
    if c.id == 44182 {
        g.set_teams(vec![vec![A, B], vec![C, d]]).unwrap();
    }
    let y = unit(&mut g, &[Subtype::Goblin]);
    g.remove_summoning_sickness(y);
    for i in 0..if c.id == 44181 { 2 } else { 1 } {
        let x = enter(&mut g, &c.def);
        let q = pending(&mut g);
        from(&mut g, q, x, 1);
        if i == 0 {
            resolve(&mut g);
        } else {
            last(&mut g);
        }
    }
    g.refresh_continuous_state().unwrap();
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let allowed: Vec<_> = [B, C, d]
        .into_iter()
        .filter(|&p| super::myriad::attacks(&g, &[(y, p)]))
        .collect();
    if c.id == 44181 {
        assert!(allowed.is_empty());
    } else {
        assert_eq!(allowed.len(), 1);
        if c.id == 44182 {
            assert_ne!(allowed[0], B);
        } else if c.id == 44183 {
            spell(&mut g, &fixture("Lightning Bolt"), vec![Target::Player(C)]);
            assert_eq!(g.player(C).unwrap().life, 17);
        } else {
            let x = put(&mut g, &fixture("Mordor Trebuchet"));
            let q = attack_at(&mut g, y, AttackTarget::Player(allowed[0]));
            from(&mut g, q, x, 1);
            struct SelectC;
            impl DecisionMaker for SelectC {
                fn decide_options(
                    &mut self,
                    _: &GameState,
                    c: &SelectOptionsContext,
                ) -> Vec<usize> {
                    vec![
                        c.options
                            .iter()
                            .find(|o| o.description == "C")
                            .unwrap()
                            .index,
                    ]
                }
            }
            resolve_stack_entry_with(&mut g, &mut SelectC)
                .unwrap()
                .expect_complete();
            assert!(
                g.combat
                    .as_ref()
                    .unwrap()
                    .attackers
                    .iter()
                    .any(|a| a.target == AttackTarget::Player(C))
            );
        }
    }
}
fn confluence(c: &Case) {
    let mut g = game();
    stock(&mut g, 7);
    let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let mut e = StackEntry::new(x, A);
    e.chosen_modes = Some(vec![2, 2, 2]);
    g.push_to_stack(e);
    spell(&mut g, &fixture("Twincast"), vec![Target::Object(x)]);
    assert_eq!(g.stack.len(), 2);
    assert_eq!(
        g.stack.last().unwrap().chosen_modes.as_deref(),
        Some(&[2usize, 2, 2][..])
    );
    resolve(&mut g);
    assert_eq!(g.player(A).unwrap().hand.len(), 3);
}
fn meditation(c: &Case) {
    let mut g = game();
    let t = g.create_object_from_definition(&inert(&[Creature]), A, L);
    let tk = key(&g, t);
    stock(&mut g, 2);
    let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(x, A));
    struct Two(StableId);
    impl DecisionMaker for Two {
        fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
            false
        }
        fn decide_objects(
            &mut self,
            g: &GameState,
            c: &ironsmith::decisions::context::SelectObjectsContext,
        ) -> Vec<ObjectId> {
            let mut ids: Vec<_> = c
                .candidates
                .iter()
                .filter(|o| o.legal)
                .map(|o| o.id)
                .collect();
            ids.sort_by_key(|&i| key(g, i) != self.0);
            ids.truncate(2);
            ids
        }
    }
    resolve_stack_entry_with(&mut g, &mut Two(tk))
        .unwrap()
        .expect_complete();
    assert_eq!(zone(&g, tk), GY);
    assert_eq!(g.player(A).unwrap().graveyard.len(), 3);
    assert_eq!(g.player(A).unwrap().hand.len(), 1);
}
fn goyf(c: &Case) {
    assert_eq!(c.def.card.name.as_str(), "Mystic Redaction");
    assert!(c.comment.contains("Necrogoyf"));
    let mut g = game();
    let x = g.create_object_from_definition(&fixture("Necrogoyf"), A, GY);
    g.create_object_from_definition(&card(&[]), B, GY);
    g.refresh_continuous_state().unwrap();
    assert_eq!(g.current_power(x), Some(2));
}
fn reflection(c: &Case) {
    let mut seen = vec![];
    for rev in [true, false] {
        let mut g = game();
        for n in ["One", "Two"] {
            let x = put(&mut g, &make(n, &[Creature], &[], false));
            spell(&mut g, &c.def, vec![Target::Object(x)]);
        }
        let x = g.create_object_from_definition(&inert(&[Creature]), A, Zone::Stack);
        let k = key(&g, x);
        g.push_to_stack(StackEntry::new(x, A));
        if rev {
            last(&mut g);
        } else {
            resolve(&mut g);
        }
        assert_eq!(zone(&g, k), BF);
        seen.push(g.current_name(now(&g, k)).unwrap().to_string());
    }
    seen.sort();
    assert_eq!(seen, ["One", "Two"]);
}
fn veil(c: &Case) {
    let mut g = game();
    let y = unit(&mut g, &[]);
    let a = put(&mut g, &fixture("Holy Strength"));
    assert!(g.attach_object_to_target(a, Object(y)));
    attach(&mut g, c, y);
    sba(&mut g);
    assert!(g.object_has_ability(y, &StaticAbility::shroud()));
    assert_eq!(g.object(a).unwrap().attached_to, Some(Object(y)));
}
fn maze(c: &Case) {
    let mut g = three();
    let x = put(&mut g, &c.def);
    let y = g.create_object_from_definition(&card(&[]), B, BF);
    let k = key(&g, y);
    g.turn.active_player = B;
    let mut co = CombatState::default();
    co.attackers.push(AttackerInfo {
        creature: y,
        target: AttackTarget::Player(C),
    });
    g.combat = Some(co);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    use_on(&mut g, c, x, 1, y);
    assert_eq!(zone(&g, k), EX);
    let mut q = end(&mut g);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    resolve(&mut g);
    assert_eq!(zone(&g, k), BF);
    assert!(g.is_tapped(now(&g, k)));
}
fn unbound(c: &Case) {
    for together in [false, true] {
        let mut g = game();
        let x = put(&mut g, &c.def);
        let y = put(&mut g, &make("Leader", &[Creature], &[], true));
        g.set_as_commander(y, A);
        let k = key(&g, y);
        if together {
            move_all(&mut g, BF, Zone::Command);
            assert!(!g.battlefield.contains(&x));
        } else {
            g.move_object_by_effect(y, Zone::Command).unwrap();
        }
        assert_eq!(zone(&g, k), Zone::Command);
        let q = pending(&mut g);
        from(&mut g, q, x, usize::from(!together));
    }
}
fn paid(g: &mut GameState, c: &Case, colors: &[ManaSymbol], ts: Vec<Target>) {
    let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let o = g.object_mut(x).unwrap();
    for s in colors.iter().cloned() {
        o.mana_spent_to_cast.add(s, 1);
    }
    o.caster_mana_spent_to_cast = Some(colors.len() as u32);
    let e = StackEntry::new(x, A);
    if ts.is_empty() {
        g.push_to_stack(e);
    } else {
        aim(g, e, c.def.spell_effect.as_ref().unwrap(), ts);
    }
}
fn mythos(c: &Case) {
    use ManaSymbol::*;
    for bonus in [false, true] {
        let mut g = game();
        put(&mut g, &fixture("Mycosynth Lattice"));
        g.refresh_continuous_state().unwrap();
        let bland = [Colorless; 4];
        match c.id {
            44264 | 44265 => {
                let y = g.create_object_from_definition(&fixture("Opt"), A, L);
                let k = key(&g, y);
                paid(
                    &mut g,
                    c,
                    if bonus {
                        &[Blue, Black, Green, Green]
                    } else {
                        &bland
                    },
                    vec![],
                );
                resolve(&mut g);
                assert_eq!(zone(&g, k), if bonus { GY } else { L });
            }
            44277 => {
                let x = unit(&mut g, &[]);
                let y = g.create_object_from_definition(&card(&[]), B, BF);
                paid(
                    &mut g,
                    c,
                    if bonus {
                        &[Red, Green, Blue, Blue]
                    } else {
                        &bland
                    },
                    vec![Target::Object(x)],
                );
                resolve(&mut g);
                let z = tokens(&g)[0];
                let q = pending(&mut g);
                from(&mut g, q, z, usize::from(bonus));
                if bonus {
                    resolve(&mut g);
                }
                assert_eq!(g.damage_on(y), if bonus { 2 } else { 0 });
            }
            44290 | 44291 => {
                // Lattice adds artifact to every permanent. Use three enemy creatures to force a choice of survivors.
                struct Watch(Vec<PlayerId>);
                impl DecisionMaker for Watch {
                    fn decide_objects(
                        &mut self,
                        g: &GameState,
                        c: &ironsmith::decisions::context::SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        self.0.push(c.player);
                        First.decide_objects(g, c)
                    }
                }
                for _ in 0..3 {
                    g.create_object_from_definition(&inert(&[Creature]), B, BF);
                }
                paid(
                    &mut g,
                    c,
                    if bonus {
                        &[Red, Black, White, White]
                    } else {
                        &bland
                    },
                    vec![],
                );
                let mut dm = Watch(vec![]);
                resolve_stack_entry_with(&mut g, &mut dm)
                    .unwrap()
                    .expect_complete();
                assert!(!dm.0.is_empty());
                assert_eq!(dm.0.contains(&B), !bonus);
            }
            44298 => {
                struct Five;
                impl DecisionMaker for Five {
                    fn decide_distribute(
                        &mut self,
                        _: &GameState,
                        c: &ironsmith::decisions::context::DistributeContext,
                    ) -> Vec<(Target, u32)> {
                        vec![(c.targets[0].target, c.total)]
                    }
                }
                let x = unit(&mut g, &[]);
                paid(
                    &mut g,
                    c,
                    if bonus {
                        &[White, Blue, Red, Red]
                    } else {
                        &bland
                    },
                    vec![Target::Object(x)],
                );
                resolve_stack_entry_with(&mut g, &mut Five)
                    .unwrap()
                    .expect_complete();
                assert_eq!(g.damage_on(x), 5);
                g.refresh_continuous_state().unwrap();
                g.update_cant_effects();
                g.remove_summoning_sickness(x);
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                assert_eq!(super::myriad::attacks(&g, &[(x, B)]), !bonus);
            }
            _ => unreachable!(),
        }
    }
}
fn aura(c: &Case) {
    let mut g = game();
    let x = g.create_object_from_definition(&card(&[]), B, BF);
    change(
        &mut g,
        x,
        Modification::AddAbility(StaticAbility::hexproof()),
    );
    let a = put(&mut g, &fixture("Holy Strength"));
    assert!(g.attach_object_to_target(a, Object(x)));
    spell(&mut g, &c.def, vec![Target::Object(a)]);
    assert_eq!(tokens(&g).len(), 1);
    assert_eq!(
        g.object(tokens(&g)[0]).unwrap().attached_to,
        Some(Object(x))
    );
}
fn nacatl(c: &Case) {
    let mut g = three();
    let x = put(&mut g, &c.def);
    let y = g.create_object_from_definition(&card(&[]), B, BF);
    let z = g.create_object_from_definition(&card(&[]), B, BF);
    let q = attack(&mut g, &[x]);
    from(&mut g, q, x, 1);
    if c.id == 44313 {
        super::prepare::copy_as(&mut g, x, y);
        resolve(&mut g);
        assert_eq!(tokens(&g).len(), 2);
        for t in tokens(&g) {
            assert_eq!(g.current_name(t), g.current_name(y));
        }
    } else if c.id == 44315 {
        resolve(&mut g);
        // Remove the copies so their own mandatory blocking requirements do not compete.
        for token in tokens(&g) {
            g.move_object_by_effect(token, GY).unwrap();
        }
        change(&mut g, x, Modification::AddAbility(StaticAbility::menace()));
        g.turn.step = Some(Step::DeclareBlockers);
        for bs in [vec![], vec![y], vec![y, z]] {
            let mut h = g.clone();
            let mut co = h.combat.take().unwrap();
            let ds = bs
                .iter()
                .map(|&blocker| BlockerDeclaration {
                    blocker,
                    blocking: x,
                })
                .collect::<Vec<_>>();
            let r = ironsmith::game_loop::apply_blocker_declarations(
                &mut h,
                &mut co,
                &mut TriggerQueue::new(),
                &ds,
                B,
            );
            assert_eq!(r.is_ok(), bs.len() != 1);
        }
    } else {
        last(&mut g);
        assert_eq!(tokens(&g).len(), 2);
        for t in tokens(&g) {
            assert!(
                g.combat
                    .as_ref()
                    .unwrap()
                    .attackers
                    .iter()
                    .any(|a| a.creature == t && a.target == AttackTarget::Player(C))
            );
        }
    }
}
fn asp(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let p = if c.id == 44350 { A } else { B };
    if p == A {
        let d = fixture("Harm's Way");
        let y = g.create_object_from_definition(&d, B, Zone::Stack);
        let e = StackEntry::new(y, B);
        aim(
            &mut g,
            e,
            d.spell_effect.as_ref().unwrap(),
            vec![Target::Player(A)],
        );
        resolve(&mut g);
    }
    let q = combat_damage(&mut g, &[x]);
    assert_eq!(g.player(p).unwrap().life, 19);
    from(&mut g, q, x, 1);
    resolve(&mut g);
    g.next_turn();
    if p == A {
        g.next_turn();
    }
    let mut q = upkeep(&mut g, p);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    if c.id == 44352 {
        g.player_mut(p)
            .unwrap()
            .mana_pool
            .add(ManaSymbol::Colorless, 1);
        g.turn.priority_player = Some(p);
        let a = compute_legal_actions(&g, p)
            .unwrap()
            .into_iter()
            .find(|a| {
                matches!(
                    a,
                    LegalAction::SpecialAction(ironsmith::SpecialAction::PayDelayedTrigger { .. })
                )
            })
            .expect("pay during upkeep");
        act(&mut g, p, a, &mut First).unwrap();
        if !g.stack.is_empty() {
            resolve(&mut g);
        }
    }
    g.turn.step = Some(Step::Draw);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    if !g.stack.is_empty() {
        resolve(&mut g);
    }
    assert_eq!(
        g.player(p).unwrap().life,
        if c.id == 44352 { 19 } else { 18 }
    );
    trigger(&mut g);
    assert!(g.stack.is_empty());
}
fn binding(c: &Case) {
    let mut g = game();
    if c.id == 44375 {
        let x = g.create_object_from_definition(&inert(&[Planeswalker]), B, BF);
        attach(&mut g, c, x);
        let y = unit(&mut g, &[]);
        attack_at(&mut g, y, AttackTarget::Planeswalker(x));
        assert_eq!(g.combat.as_ref().unwrap().attackers.len(), 1);
    } else {
        let x = put(&mut g, &fixture("Llanowar Elves"));
        g.remove_summoning_sickness(x);
        assert!(mana(&g, x));
        attach(&mut g, c, x);
        g.update_cant_effects();
        assert!(!mana(&g, x));
    }
}
fn machinations(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let y = unit(&mut g, &[]);
    if c.id == 44383 {
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::BeginCombat);
        step(&mut g, x);
        g.move_object_by_effect(y, GY).unwrap();
        resolve(&mut g);
        assert!(!g.battlefield.contains(&y));
        assert!(g.stack.is_empty());
    } else {
        let b = g.create_object_from_definition(&fixture("Llanowar Elves"), B, BF);
        let mut q = attack(&mut g, &[y]);
        let mut co = g.combat.take().unwrap();
        g.turn.step = Some(Step::DeclareBlockers);
        ironsmith::game_loop::apply_blocker_declarations(
            &mut g,
            &mut co,
            &mut q,
            &[BlockerDeclaration {
                blocker: b,
                blocking: y,
            }],
            B,
        )
        .unwrap();
        g.combat = Some(co);
        use_on(&mut g, c, x, 1, b);
        sba(&mut g);
        assert!(!g.battlefield.contains(&b));
        let co = g.combat.clone().unwrap();
        execute_combat_damage_step(&mut g, &co, false);
        assert_eq!(g.player(B).unwrap().life, 20);
    }
}
fn tutor(c: &Case) {
    let mut g = game();
    put(&mut g, &fixture("Future Sight"));
    let y = g.create_object_from_definition(&fixture("Opt"), A, L);
    let k = key(&g, y);
    stock(&mut g, 5);
    g.refresh_continuous_state().unwrap();
    let start = g.turn_store.turn_history.event_records.len();
    spell(&mut g, &c.def, vec![]);
    assert_eq!(g.player(A).unwrap().library.last(), Some(&now(&g, k)));
    // Internal revisions include removal and shuffle, not just public reveals.
    let reveals: Vec<_> = g
        .turn_store
        .turn_history
        .event_records
        .iter()
        .skip(start)
        .filter_map(|r| r.event.downcast::<ironsmith::events::CardRevealedEvent>())
        .collect();
    assert!(!reveals.is_empty());
    for event in reveals {
        assert!(
            event.card == y
                || event.card == now(&g, k)
                || event.snapshot.as_ref().is_some_and(|s| s.name == "Opt"),
            "unexpected intermediate reveal"
        );
    }
}
fn division(c: &Case) {
    struct Divide {
        targets: Vec<Target>,
        sac: bool,
        asked: bool,
    }
    impl DecisionMaker for Divide {
        fn decide_number(
            &mut self,
            _: &GameState,
            c: &ironsmith::decisions::context::NumberContext,
        ) -> u32 {
            2u32.clamp(c.min, c.max)
        }
        fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
            for t in &self.targets {
                assert!(c.requirements.iter().any(|r| r.legal_targets.contains(t)));
            }
            self.targets.clone()
        }
        fn decide_distribute(
            &mut self,
            _: &GameState,
            c: &ironsmith::decisions::context::DistributeContext,
        ) -> Vec<(Target, u32)> {
            assert!(self.sac);
            assert_eq!(c.total, 2);
            assert_eq!(c.min_per_target, 1);
            self.asked = true;
            self.targets.iter().map(|&t| (t, 1)).collect()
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
    let mut g = game();
    let sac = c.id <= 44386;
    let a = g.create_object_from_definition(&card(&[]), B, BF);
    let b = g.create_object_from_definition(&card(&[]), B, BF);
    let third = g.create_object_from_definition(&card(&[]), B, BF);
    let d = fixture_spell("Two", 2, vec![Artifact]);
    if sac {
        put(&mut g, &d);
    } else {
        g.create_object_from_definition(&d, A, H);
        g.create_object_from_definition(&simple_spell(), A, H);
    }
    let s = g.create_object_from_definition(&c.def, A, H);
    fund(&mut g, if sac { "1r" } else { "2r" });
    let action = cast_action(&g, s).unwrap();
    let mut dm = Divide {
        targets: vec![Target::Object(a), Target::Object(b)],
        sac,
        asked: false,
    };
    if c.id == 44385 {
        let mut copy = g.clone();
        let mut excess = Divide {
            targets: vec![Target::Object(a), Target::Object(b), Target::Object(third)],
            sac,
            asked: false,
        };
        assert!(
            act(&mut copy, A, action.clone(), &mut excess).is_err(),
            "three targets should fail with X=2"
        );
    }
    act(&mut g, A, action, &mut dm).unwrap();
    let e = g.stack.last().unwrap();
    assert_eq!(e.targets, dm.targets);
    assert_eq!(dm.asked, sac);
    if sac {
        assert_eq!(
            e.target_distributions[0].allocations,
            vec![(Target::Object(a), 1), (Target::Object(b), 1)]
        );
    }
    if c.id == 44398 {
        let h = g.clone();
        let e = h.stack.last().unwrap();
        let req = requirements(
            &h,
            c.def.spell_effect.as_ref().unwrap(),
            A,
            Some(e.object_id),
            None,
        );
        assert!(
            build_target_assignments(&req, &[Target::Object(a), Target::Object(a)], 0).is_err()
        );
    }
    resolve(&mut g);
    for x in [a, b] {
        assert_eq!(g.damage_on(x), if sac { 1 } else { 3 });
    }
}
fn forged(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let y = unit(&mut g, &[]);
    let e = put(&mut g, &fixture("Bonesplitter"));
    assert!(g.attach_object_to_target(e, Object(y)));
    let z = g.create_object_from_definition(&fixture("Bonesplitter"), A, L);
    let k = key(&g, z);
    let q = attack(&mut g, &[y]);
    from(&mut g, q, x, 1);
    resolve(&mut g);
    assert_eq!(zone(&g, k), EX);
    g.turn.phase = Phase::NextMain;
    g.turn.step = None;
    let s = now(&g, k);
    assert!(cast_action(&g, s).is_some());
    fund(&mut g, "1");
    // PlayFrom with an indexed alternative is not considered an
    // is_alternative() method. Require the actual normal-price origin.
    let a = compute_legal_actions(&g, A).unwrap().into_iter().find(|a| {
        matches!(a, LegalAction::CastSpell { spell_id, casting_method, .. }
            if *spell_id == s && matches!(casting_method.without_exact_permission(),
                ironsmith::CastingMethod::PlayFrom { use_alternative: None, .. }
                    | ironsmith::CastingMethod::Normal))
    }).expect("normal paid option");
    act(&mut g, A, a, &mut First).unwrap();
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
}
fn harbinger(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let y = g.create_object_from_definition(&simple_spell(), A, L);
    let k = key(&g, y);
    use_ability(&mut g, c, x, 2, vec![]);
    resolve(&mut g);
    let t = now(&g, k);
    assert_eq!(zone(&g, k), BF);
    assert!(g.object_has_ability(t, &StaticAbility::haste()));
    assert!(!g.object_has_card_type(t, Creature));
}
fn unforgiving(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    if c.id == 44412 {
        let y = unit(&mut g, &[]);
        use_on(&mut g, c, x, 0, y);
        g.remove_summoning_sickness(y);
        g.tap(y);
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        assert!(super::myriad::attacks(&g, &[]));
        assert!(!super::myriad::attacks(&g, &[(y, B)]));
    } else {
        let d = fixture_spell("Four", 4, vec![Creature]);
        let y = g.create_object_from_definition(&d, A, GY);
        use_ability(&mut g, c, x, 2, vec![Target::Object(y)]);
        g.remove_counters(x, CounterType::Loyalty, 1, None, None)
            .unwrap();
        assert_eq!(g.counter_count(x, CounterType::Loyalty), 4);
        resolve(&mut g);
        assert!(g.player(A).unwrap().graveyard.contains(&y));
        assert!(tokens(&g).is_empty());
    }
}
fn najal(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let m = put(&mut g, &fixture("Monastery Swiftspear"));
    let q = attack(&mut g, &[x]);
    from(&mut g, q, x, 1);
    fund(&mut g, "2");
    resolve(&mut g);
    g.turn.phase = Phase::NextMain;
    g.turn.step = None;
    let s = if c.id == 44419 {
        stock(&mut g, 4);
        g.create_object_from_definition(&fixture("Opt"), A, H)
    } else {
        for _ in 0..5 {
            g.create_object_from_definition(&fixture("Forest"), A, L);
        }
        g.create_object_from_definition(&fixture("Grow from the Ashes"), A, H)
    };
    fund(&mut g, if c.id == 44419 { "u" } else { "4g" });
    play(&mut g, s);
    assert_eq!(g.stack.len(), 3);
    let kicked = g.stack[0].optional_costs_paid.was_kicked();
    assert_eq!(kicked, c.id == 44420);
    let mut copies = 0;
    let mut prowess = 0;
    for _ in 0..3 {
        let e = g.stack.last().unwrap();
        if e.is_ability {
            if e.object_id == m {
                prowess += 1;
            }
        } else {
            assert!(g.stack.len() > 1);
            copies += 1;
            assert_eq!(e.optional_costs_paid.was_kicked(), kicked);
        }
        resolve(&mut g);
        trigger(&mut g);
    }
    assert_eq!((copies, prowess), (1, 1));
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.current_power(m), Some(2));
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    if kicked {
        assert_eq!(g.player(A).unwrap().library.len(), 3);
    }
}
fn shade(c: &Case) {
    struct Pay(Vec<PlayerId>);
    impl DecisionMaker for Pay {
        fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
            self.0.push(c.player);
            false
        }
    }
    let mut g = three();
    let x = put(&mut g, &c.def);
    let p = g.current_power(x).unwrap();
    for pl in [A, B, C] {
        g.player_mut(pl)
            .unwrap()
            .mana_pool
            .add(ManaSymbol::Colorless, 2);
    }
    use_ability(&mut g, c, x, 0, vec![]);
    let mut dm = Pay(vec![]);
    resolve_stack_entry_with(&mut g, &mut dm)
        .unwrap()
        .expect_complete();
    assert_eq!(dm.0, [A, B, C]);
    assert_eq!(g.current_power(x), Some(p + 1));
}
fn singularity(c: &Case) {
    let mut results = vec![];
    for reverse in [false, true] {
        let mut g = game();
        let x = put(&mut g, &c.def);
        if c.id == 44426 {
            change(
                &mut g,
                x,
                Modification::RewriteText(
                    ironsmith_core::TextChange::basic_land_type(Subtype::Island, Subtype::Plains)
                        .unwrap(),
                ),
            );
        }
        let d = if c.id == 44428 {
            fixture("Tundra")
        } else {
            fixture("Plains")
        };
        let y = put(&mut g, &d);
        g.refresh_continuous_state().unwrap();
        let i = compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .find_map(|a| match a {
                LegalAction::ActivateManaAbility {
                    source,
                    ability_index,
                } if source == y => Some(ability_index),
                _ => None,
            })
            .unwrap();
        use ironsmith::special_actions::perform_activate_mana_ability;
        if reverse {
            perform_activate_mana_ability(&mut g, A, y, i, &mut Last).unwrap();
        } else {
            perform_activate_mana_ability(&mut g, A, y, i, &mut First).unwrap();
        }
        let m = &g.player(A).unwrap().mana_pool;
        assert_eq!(m.red + m.green, 1);
        results.push(m.red);
    }
    if c.id == 44427 {
        assert_eq!(results, [1, 1]);
    } else {
        results.sort();
        assert_eq!(results, [0, 1]);
    }
}
fn cultivator(c: &Case) {
    let mut g = game();
    put(&mut g, &fixture("Doubling Season"));
    stock(&mut g, 6);
    for _ in 0..2 {
        g.create_object_from_definition(&inert(&[Land]), A, H);
    }
    let x = enter(&mut g, &c.def);
    let q = pending(&mut g);
    from(&mut g, q, x, 1);
    resolve(&mut g);
    assert_eq!(g.counter_count(x, PLUS), 4);
    assert_eq!(g.player(A).unwrap().hand.len(), 2);
    assert_eq!(g.player(A).unwrap().library.len(), 4);
}
fn naomi(c: &Case) {
    for when in [0, 1, 2] {
        let mut g = game();
        let d = inert(&[Artifact, Enchantment]);
        let y = if when != 0 {
            Some(put(&mut g, &d))
        } else {
            None
        };
        let x = enter(&mut g, &c.def);
        let q = pending(&mut g);
        from(&mut g, q, x, usize::from(when != 0));
        if let Some(y) = y {
            if when == 1 {
                g.move_object_by_effect(y, GY).unwrap();
            }
            resolve(&mut g);
        }
        assert_eq!(tokens(&g).len(), usize::from(when == 2));
    }
}

pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "moria" => moria(c),
        "massacre" => massacre(c),
        "mutual" => mutual(c),
        "muzzio" => muzzio(c),
        "tracker" => tracker(c),
        "golem" => golem(c),
        "lattice" => lattice(c),
        "sphere" => sphere(c),
        "propagator" => propagator(c),
        "reservoir" => reservoir(c),
        "myra" => myra(c),
        "smith" => smith(c),
        "mysterio" => mysterio(c),
        "barrier" => barrier(c),
        "confluence" => confluence(c),
        "meditation" => meditation(c),
        "goyf" => goyf(c),
        "reflection" => reflection(c),
        "veil" => veil(c),
        "tutor" => tutor(c),
        "maze" => maze(c),
        "unbound" => unbound(c),
        "mythos" => mythos(c),
        "nacatl" => nacatl(c),
        "asp" => asp(c),
        "binding" => binding(c),
        "machinations" => machinations(c),
        "division" => division(c),
        "forged" => forged(c),
        "harbinger" => harbinger(c),
        "unforgiving" => unforgiving(c),
        "najal" => najal(c),
        "shade" => shade(c),
        "singularity" => singularity(c),
        "cultivator" => cultivator(c),
        "naomi" => naomi(c),
        "aura" => aura(c),
        _ => unreachable!(),
    }
}
