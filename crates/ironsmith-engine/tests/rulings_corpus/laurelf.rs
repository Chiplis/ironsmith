//! Nethroi through Not Forgotten.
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
use ironsmith::ChooseSpec;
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
use Target::{Object as O, Player as P};
use ironsmith::{Color, ColorSet, ManaSymbol};
fn choose(g: &mut GameState, mut q: TriggerQueue, x: ObjectId, ts: Vec<Target>) {
    q.entries.retain(|a| a.source == x);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut Choose {
            targets: ts.clone(),
            yes: true,
        },
    )
    .unwrap();
    assert_eq!(g.stack.last().unwrap().targets, ts);
}
fn nethroi(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let mut ids = vec![];
    let d = CardDefinitionBuilder::new(CardId::new(), "Five")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(5, 5))
        .build();
    for _ in 0..2 {
        ids.push(g.create_object_from_definition(&d, A, GY));
    }
    if c.id == 44988 {
        ids.pop();
        let y = g.create_object_from_definition(&fixture("Mortivore"), A, GY);
        ids.push(y);
        g.create_object_from_definition(&d, B, GY);
        g.create_object_from_definition(&d, B, GY);
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.current_power(y), Some(5));
    } else {
        let zero = fixture(if c.id == 44990 {
            "Arcbound Fiend"
        } else {
            "Stonecoil Serpent"
        });
        for _ in 0..5 {
            ids.push(g.create_object_from_definition(&zero, A, GY));
        }
    }
    let ks: Vec<_> = ids.iter().map(|&i| key(&g, i)).collect();
    use_ability(&mut g, c, x, 0, ids.iter().copied().map(O).collect());
    if c.id == 44988 {
        g.create_object_from_definition(&d, B, GY);
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.current_power(ids[1]), Some(6));
    }
    resolve(&mut g);
    for k in ks {
        assert_eq!(zone(&g, k), if c.id == 44988 { GY } else { BF });
    }
}
fn cyst(c: &Case) {
    let mut g = game();
    let x = enter(&mut g, &c.def);
    trigger(&mut g);
    resolve(&mut g);
    let t = tokens(&g)[0];
    assert!(has(&g, t, Subtype::Phyrexian) && has(&g, t, Subtype::Germ));
    assert_eq!(g.object(x).unwrap().attached_to, Some(Object(t)));
}
fn imp(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let y = body(&mut g, B);
    let k = key(&g, y);
    g.next_turn();
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.priority_player = Some(A);
    g.remove_summoning_sickness(x);
    g.remove_summoning_sickness(y);
    g.tap(y);
    let a = compute_legal_actions(&g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
        .last()
        .unwrap();
    act(
        &mut g,
        A,
        a,
        &mut Choose {
            targets: vec![O(y)],
            yes: true,
        },
    )
    .unwrap();
    resolve(&mut g);
    let mut q = end(&mut g);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    resolve(&mut g);
    assert_eq!(zone(&g, k), GY);
}
fn neurok(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let y = put(&mut g, &fixture("The Reality Chip"));
    assert!(has(&g, y, Subtype::Equipment));
    use_on(&mut g, c, x, 1, y);
    assert!(!g.object_has_card_type(y, Artifact));
    assert!(!has(&g, y, Subtype::Equipment));
}
fn nev(c: &Case) {
    // Keep the earlier X spell out of the creature-counter/anthem subsystem.
    let d = CardDefinitionBuilder::new(CardId::new(), "Variable life")
        .card_types(vec![Instant])
        .mana_cost(ManaCost::from_symbols(vec![ironsmith::ManaSymbol::X]))
        .with_spell_effect(vec![Effect::gain_life(1)])
        .build();
    struct One;
    impl DecisionMaker for One {
        fn decide_number(
            &mut self,
            _: &GameState,
            c: &ironsmith::decisions::context::NumberContext,
        ) -> u32 {
            1u32.clamp(c.min, c.max)
        }
    }
    for first in [false, true] {
        let mut g = game();
        if !first {
            let s = g.create_object_from_definition(&d, A, H);
            fund(&mut g, "1");
            let action = cast_action(&g, s).unwrap();
            act(&mut g, A, action, &mut One).unwrap();
            assert_eq!(g.stack[0].x_value, Some(1));
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().life, 21);
        }
        let nev = put(&mut g, &c.def);
        let s = g.create_object_from_definition(&d, A, H);
        fund(&mut g, "1");
        let action = cast_action(&g, s).unwrap();
        act(&mut g, A, action, &mut One).unwrap();
        assert_eq!(g.stack[0].x_value, Some(1));
        assert_eq!(g.stack.len(), 1 + first as usize);
        if first {
            assert_eq!(g.stack[1].object_id, nev);
        }
    }
}
fn neva(c: &Case) {
    for all in [false, true] {
        let mut g = game();
        let x = put(&mut g, &c.def);
        let y = put(&mut g, &fixture("Holy Strength"));
        assert!(g.attach_object_to_target(y, Object(x)));
        if all {
            move_all(&mut g, BF, GY);
        } else {
            g.move_object_by_effect(x, GY).unwrap();
        }
        let mut q = pending(&mut g);
        ironsmith::game_loop::check_and_apply_sbas_with(&mut g, &mut q, &mut First).unwrap();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        from(&mut g, q, x, usize::from(all));
    }
}
fn tyrant(c: &Case) {
    let mut g = game();
    let y = g.create_object_from_definition(&c.def, B, BF);
    let s = g.create_object_from_definition(&fixture("Pacifism"), A, H);
    let z = g.create_object_from_definition(&fixture("Murder"), A, H);
    fund(&mut g, "1w1bb");
    assert!(cast_action(&g, s).is_none());
    assert!(cast_action(&g, z).is_some());
    body(&mut g, A);
    assert!(cast_action(&g, s).is_some());
    play(&mut g, s);
    assert_ne!(g.stack[0].targets, vec![O(y)]);
}
fn forward(c: &Case) {
    let mut totals = vec![];
    for rev in [false, true] {
        let mut g = game();
        stock(&mut g, 8);
        let x = body(&mut g, B);
        let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
        assert!(
            requirements(&g, c.def.spell_effect.as_ref().unwrap(), A, Some(s), None).is_empty()
        );
        g.push_to_stack(StackEntry::new(s, A));
        resolve(&mut g);
        if c.id == 45083 {
            effect(
                &mut g,
                Effect::prevent_damage(1, ChooseSpec::SpecificPlayer(A), Until::EndOfTurn),
            );
        }
        g.push_to_stack(StackEntry::ability(
            x,
            B,
            vec![Effect::deal_damage(3, ChooseSpec::SpecificPlayer(A))],
        ));
        if rev {
            last(&mut g);
        } else {
            resolve(&mut g);
        }
        trigger(&mut g);
        assert_eq!(g.player(A).unwrap().life, 20);
        resolve(&mut g);
        let n = g.player(A).unwrap().hand.len();
        assert_eq!(g.player(B).unwrap().life, 20 - n as i32);
        totals.push(n);
    }
    totals.sort();
    assert_eq!(totals, if c.id == 45083 { [2, 3] } else { [3, 3] });
}
fn mentality(c: &Case) {
    for n in 1..=2 {
        let mut g = game();
        let mut ids = vec![];
        for name in ["Captain", "Partner"].into_iter().take(n) {
            let x = put(&mut g, &make(name, &[Creature], &[], true));
            g.set_as_commander(x, A);
            ids.push(x);
        }
        let a = unit(&mut g, &[]);
        let b = unit(&mut g, &[]);
        g.add_counters(a, PLUS, 1).unwrap();
        stock(&mut g, 3);
        let s = g.create_object_from_definition(&c.def, A, H);
        fund(&mut g, "3u");
        let action = cast_action(&g, s).unwrap();
        act(
            &mut g,
            A,
            action,
            &mut Choose {
                targets: vec![O(a), O(b), O(b)],
                yes: true,
            },
        )
        .unwrap();
        assert_eq!(g.stack[0].chosen_modes.as_deref(), Some(&[0usize, 1][..]));
        for x in ids {
            g.move_object_by_effect(x, GY).unwrap();
        }
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
    }
}
fn nexus(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    g.create_object_from_definition(&fixture("Vampire Nighthawk"), A, L);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::BeginCombat);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
    from(&mut g, q, x, 1);
    resolve(&mut g);
    let y = tokens(&g)[0];
    assert!(g.object_has_card_type(y, Artifact));
    assert!(has(&g, y, Subtype::Golem) && has(&g, y, Subtype::Vampire));
    assert!(g.object_has_ability(y, &StaticAbility::deathtouch()));
    assert_eq!(
        (g.current_power(y), g.current_toughness(y)),
        (Some(3), Some(3))
    );
}
fn fate(c: &Case) {
    let mut g = game();
    let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let k = key(&g, s);
    g.push_to_stack(StackEntry::new(s, A));
    spell(&mut g, &fixture("Counterspell"), vec![O(s)]);
    assert_eq!(zone(&g, k), L);
    let s = g.move_object_by_effect(now(&g, k), H).unwrap();
    effect(&mut g, Effect::discard(1));
    assert_eq!(zone(&g, k), L);
    assert!(!g.player(A).unwrap().hand.contains(&s));
}
fn neyali(c: &Case) {
    let mut g = three();
    let x = put(&mut g, &c.def);
    let mut ds = vec![];
    for p in [B, B, C] {
        let y = g.create_token_object_from_definition(&card(&[]), A, BF);
        g.remove_summoning_sickness(y);
        ds.push(AttackerDeclaration {
            creature: y,
            target: AttackTarget::Player(p),
        });
    }
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut co = CombatState::default();
    let mut q = TriggerQueue::new();
    apply_attacker_declarations(&mut g, &mut co, &mut q, &ds).unwrap();
    g.combat = Some(co);
    from(&mut g, q, x, 2);
}
fn nicanzil(c: &Case) {
    for land in [true, false] {
        let mut g = game();
        let x = put(&mut g, &c.def);
        let y = unit(&mut g, &[]);
        let d = inert(&[if land { Land } else { Artifact }]);
        let z = g.create_object_from_definition(&d, A, L);
        let k = key(&g, z);
        effect(&mut g, Effect::explore(ChooseSpec::SpecificObject(y)));
        let q = pending(&mut g);
        from(&mut g, q, x, 1);
        if land {
            assert_eq!(zone(&g, k), H);
        } else {
            let t = now(&g, k);
            g.move_object_by_effect(t, EX).unwrap();
        }
        resolve(&mut g);
        if land {
            assert_eq!(zone(&g, k), BF);
            assert!(g.is_tapped(now(&g, k)));
        } else {
            assert_eq!(g.counter_count(x, PLUS), 1);
        }
    }
}
fn dragon(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    put(&mut g, &fixture("Ashiok, Nightmare Weaver"));
    let y = g.create_object_from_definition(&fixture("Runeclaw Bear"), B, H);
    let other = key(&g, y);
    let t = g.create_object_from_definition(&fixture("Grizzly Bears"), B, L);
    let k = key(&g, t);
    for _ in 0..2 {
        g.create_object_from_definition(&simple_spell(), B, L);
    }
    stock(&mut g, 2);
    // Real activations preserve the linked ability pair's identity on the stack.
    struct Loyalty;
    impl DecisionMaker for Loyalty {
        fn decide_number(
            &mut self,
            _: &GameState,
            c: &ironsmith::decisions::context::NumberContext,
        ) -> u32 {
            2u32.clamp(c.min, c.max)
        }
        fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
            assert!(c.requirements[0].legal_targets.contains(&P(B)));
            vec![P(B)]
        }
    }
    g.add_counters(x, CounterType::Loyalty, 4).unwrap();
    for n in [0, 3, 4] {
        if n != 0 {
            g.next_turn();
            g.next_turn();
            g.turn.active_player = A;
            g.turn.phase = Phase::FirstMain;
            g.turn.step = None;
            g.turn.priority_player = Some(A);
        }
        g.refresh_continuous_state().unwrap();
        let slots: Vec<_> = g
            .current_abilities(x)
            .unwrap()
            .iter()
            .enumerate()
            .filter_map(|(i, a)| matches!(a.kind, AbilityKind::Activated(_)).then_some(i))
            .collect();
        assert_eq!(slots.len(), 6);
        let a=compute_legal_actions(&g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::ActivateAbility{source,ability_index}if *source==x && *ability_index==slots[n])).expect("copied loyalty ability");
        act(&mut g, A, a, &mut Loyalty).unwrap();
        if n == 4 {
            assert_eq!(g.stack.last().unwrap().x_value, Some(2));
        }
        resolve(&mut g);
        if n == 0 {
            assert_eq!(zone(&g, other), EX);
        }
        if n == 3 {
            assert_eq!(zone(&g, k), EX);
        }
    }
    assert_eq!(zone(&g, k), BF);
    assert!(has(&g, now(&g, k), Subtype::Nightmare));
    assert_eq!(zone(&g, other), EX);
}
fn pharaoh(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    for _ in 0..2 {
        g.create_object_from_definition(&simple_spell(), B, H);
    }
    g.create_object_from_definition(&simple_spell(), B, L);
    use_ability(&mut g, c, x, 0, vec![P(B)]);
    resolve(&mut g);
    use_ability(&mut g, c, x, 1, vec![]);
    resolve(&mut g);
    assert_eq!(g.exile.len(), 3);
    assert!(g.exile.iter().all(|&y| !g.is_face_down(y)));
}
fn deceiver(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let y = unit(&mut g, &[]);
    stock(&mut g, 2);
    use_ability(&mut g, c, x, 1, vec![O(y)]);
    g.move_object_by_effect(y, GY).unwrap();
    resolve(&mut g);
    assert!(g.player(A).unwrap().hand.is_empty());
}
fn ravager(c: &Case) {
    let mut g = game();
    for d in &c.faces {
        g.register_linked_face_definition(d);
    }
    let x = put(&mut g, &c.def);
    let y = if c.id == 45179 {
        let y = put(&mut g, &fixture("Mirror Image"));
        super::prepare::copy_as(&mut g, y, x);
        g.move_object_by_effect(x, GY).unwrap();
        y
    } else {
        x
    };
    let k = key(&g, y);
    fund(&mut g, "4ubr");
    use_now(&mut g, y);
    resolve(&mut g);
    if c.id == 45179 {
        assert_eq!(zone(&g, k), EX);
    } else {
        assert_eq!(zone(&g, k), BF);
        let y = now(&g, k);
        let set = g.current_colors(y).unwrap();
        assert!(
            set.contains(Color::Blue) && set.contains(Color::Red) && set.contains(Color::Black)
        );
        assert_eq!(
            g.current_name(y).as_deref(),
            Some("Nicol Bolas, the Arisen")
        );
    }
}
fn shift(c: &Case) {
    let mut g = game();
    put(&mut g, &c.def);
    if c.id == 45210 {
        use ironsmith::PlanarCardKind;
        let deck = |p: &str| {
            (0..10)
                .map(|i| {
                    (
                        CardDefinitionBuilder::new(CardId::new(), format!("{p} Plane {i}"))
                            .card_types(vec![CardType::Sorcery])
                            .build(),
                        PlanarCardKind::Plane,
                    )
                })
                .collect::<Vec<_>>()
        };
        g.enable_planechase(vec![(A, deck("A")), (B, deck("B"))])
            .unwrap();
        g.reveal_starting_plane().unwrap();
        g.force_next_die_roll(4);
        let face = g
            .roll_planar_die_with_decision_maker(
                A,
                false,
                &mut Choose {
                    targets: vec![],
                    yes: true,
                },
            )
            .unwrap();
        assert_eq!(face, Some(ironsmith::PlanarDieFace::Blank));
    } else {
        for _ in 0..3 {
            g.force_next_die_roll(5);
        }
        effect(
            &mut g,
            Effect::new(ironsmith::effects::RollDiceChooseResultEffect::new(
                ironsmith::PlayerFilter::You,
                3,
                6,
            )),
        );
    }
    assert_eq!(g.player(A).unwrap().life, 19);
    effect(&mut g, Effect::roll_die(6, ironsmith::PlayerFilter::You));
    assert_eq!(g.player(A).unwrap().life, 19);
}
fn pursuer(c: &Case) {
    for power in [3, 4] {
        let mut g = game();
        let x = put(&mut g, &c.def);
        let y = creature(&mut g, "Enabler", power, 4);
        let p = g.current_power(x).unwrap();
        let q = attack(&mut g, &[x]);
        from(&mut g, q, x, usize::from(power == 4));
        g.move_object_by_effect(y, GY).unwrap();
        if power == 4 {
            resolve(&mut g);
            assert_eq!(g.current_power(x), Some(p + 2));
        }
    }
}
fn howl(c: &Case) {
    let mut g = game();
    g.create_object_from_definition(&card(&[]), B, GY);
    for z in [H, EX, L, Zone::Stack, GY, BF] {
        let x = g.create_object_from_definition(&c.def, A, z);
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.current_power(x), Some(if z == BF { 2 } else { 0 }));
    }
}
fn incursion(c: &Case) {
    let mut g = game();
    for _ in 0..2 {
        put(&mut g, &fixture("Swamp"));
        g.create_object_from_definition(&simple_spell(), B, L);
    }
    spell(&mut g, &c.def, vec![P(B)]);
    assert_eq!(g.exile.len(), 2);
    assert!(g.exile.iter().all(|&t| !g.is_face_down(t)));
}
fn snare(c: &Case) {
    struct Decl(Vec<PlayerId>);
    impl DecisionMaker for Decl {
        fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
            false
        }
        fn decide_objects(
            &mut self,
            g: &GameState,
            c: &ironsmith::decisions::context::SelectObjectsContext,
        ) -> Vec<ObjectId> {
            if c.player == A {
                vec![]
            } else {
                self.0.push(c.player);
                First.decide_objects(g, c)
            }
        }
    }
    let mut g = game();
    for _ in 0..3 {
        g.create_object_from_definition(&simple_spell(), B, H);
    }
    let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
    aim(
        &mut g,
        StackEntry::new(s, A),
        c.def.spell_effect.as_ref().unwrap(),
        vec![P(B)],
    );
    let mut dm = Decl(vec![]);
    resolve_stack_entry_with(&mut g, &mut dm)
        .unwrap()
        .expect_complete();
    assert!(dm.0.contains(&B));
    assert_eq!(g.player(B).unwrap().graveyard.len(), 2);
}
fn commando(c: &Case) {
    let mut g = game();
    let a = unit(&mut g, &[]);
    let b = unit(&mut g, &[]);
    attack(&mut g, &[a, b]);
    g.turn.phase = Phase::NextMain;
    g.turn.step = None;
    let x = enter(&mut g, &c.def);
    let q = pending(&mut g);
    from(&mut g, q, x, 1);
    resolve(&mut g);
    assert_eq!(tokens(&g).len(), 1);
}
fn nihilith(c: &Case) {
    let mut g = game();
    let x = g.create_object_from_definition(&c.def, A, EX);
    g.add_counters(x, CounterType::Time, 4).unwrap();
    for real in [false, true] {
        let y = if real {
            body(&mut g, B)
        } else {
            g.create_token_object_from_definition(&card(&[]), B, BF)
        };
        g.move_object_by_effect(y, GY).unwrap();
        let q = pending(&mut g);
        from(&mut g, q, x, usize::from(real));
    }
    resolve(&mut g);
    assert_eq!(g.counter_count(x, CounterType::Time), 3);
}
fn niko(c: &Case) {
    let mut g = game();
    stock(&mut g, 6);
    if matches!(c.id, 45370 | 45372) {
        let n = if c.id == 45370 { 0 } else { 2 };
        let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.object_mut(x).unwrap().x_value = Some(n);
        g.push_to_stack(StackEntry::new(x, A).with_x(n));
        resolve(&mut g);
        trigger(&mut g);
        resolve(&mut g);
        assert_eq!(tokens(&g).len(), n as usize);
        if n > 0 {
            let y = tokens(&g)[0];
            assert!(has(&g, y, Subtype::Shard));
            assert!(g.object_has_card_type(y, Enchantment));
            assert_eq!(g.current_colors(y), Some(ColorSet::COLORLESS));
            fund(&mut g, "2");
            use_now(&mut g, y);
            resolve(&mut g);
            assert_eq!(tokens(&g).len(), 1);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
    } else {
        let x = put(&mut g, &c.def);
        let y = unit(&mut g, &[]);
        if c.id == 45371 {
            effect(&mut g, Effect::draw(2));
            g.tap(y);
            let z = put(&mut g, &fixture("Rite of Passage"));
            use_on(&mut g, c, x, 2, y);
            assert_eq!(g.damage_on(y), 4);
            let q = pending(&mut g);
            from(&mut g, q, z, 1);
        } else {
            let k = key(&g, y);
            use_on(&mut g, c, x, 1, y);
            damage(&mut g, y, P(B), 1);
            trigger(&mut g);
            resolve(&mut g);
            assert_eq!(zone(&g, k), H);
        }
    }
}
fn nikya(c: &Case) {
    let mut g = game();
    put(&mut g, &c.def);
    let y = put(&mut g, &fixture("Ancient Ziggurat"));
    fund(&mut g, "3");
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
    ironsmith::special_actions::perform_activate_mana_ability(&mut g, A, y, i, &mut First).unwrap();
    trigger(&mut g);
    if !g.stack.is_empty() {
        resolve(&mut g);
    }
    let t = put(&mut g, &fixture("Jayemdae Tome"));
    assert!(activate(&g, t).is_some());
    use_now(&mut g, t);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
}
fn nils(c: &Case) {
    if c.id == 45391 {
        for n in [2, 3] {
            let mut g = game();
            g.create_object_from_definition(&c.def, B, BF);
            let y = unit(&mut g, &[]);
            g.add_counters(y, PLUS, 1).unwrap();
            g.add_counters(y, CounterType::Charge, 2).unwrap();
            g.remove_summoning_sickness(y);
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            g.player_mut(A)
                .unwrap()
                .mana_pool
                .add(ManaSymbol::Colorless, n);
            let r = apply_attacker_declarations(
                &mut g,
                &mut CombatState::default(),
                &mut TriggerQueue::new(),
                &[AttackerDeclaration {
                    creature: y,
                    target: AttackTarget::Player(B),
                }],
            );
            assert_eq!(r.is_ok(), n == 3);
        }
    } else {
        let mut g = game();
        let x = put(&mut g, &c.def);
        let y = body(&mut g, B);
        let q = end(&mut g);
        choose(&mut g, q, x, vec![O(y)]);
        resolve(&mut g);
        assert_eq!(g.counter_count(x, PLUS), 0);
        assert_eq!(g.counter_count(y, PLUS), 1);
    }
}
fn larceny(c: &Case) {
    let mut g = game();
    let y = g.create_object_from_definition(&simple_spell(), B, H);
    let k = key(&g, y);
    g.create_object_from_definition(&inert(&[Land]), B, H);
    let x = enter(&mut g, &c.def);
    let q = pending(&mut g);
    choose(&mut g, q, x, vec![P(B)]);
    decline(&mut g);
    assert_eq!(zone(&g, k), EX);
    assert_eq!(g.player(B).unwrap().hand.len(), 1);
}
fn obstruction(c: &Case) {
    let mut g = game();
    if c.id == 45418 {
        let z = g.create_object_from_definition(&fixture("Triskelion"), B, Zone::Stack);
        let k = key(&g, z);
        g.push_to_stack(StackEntry::new(z, B));
        resolve(&mut g);
        assert_eq!(g.counter_count(now(&g, k), PLUS), 3);
    } else {
        let y = g.create_object_from_definition(&fixture("Forest"), B, BF);
        g.turn.priority_player = Some(B);
        let i = compute_legal_actions(&g, B)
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
        ironsmith::special_actions::perform_activate_mana_ability(&mut g, B, y, i, &mut First)
            .unwrap();
        assert_eq!(g.player(B).unwrap().mana_pool.green, 1);
        g.turn.priority_player = Some(A);
    }
    assert!(g.stack.is_empty());
    let s = g.create_object_from_definition(&c.def, A, H);
    stock(&mut g, 2);
    fund(&mut g, "2u");
    use_now(&mut g, s);
    trigger(&mut g);
    assert_eq!(g.stack.len(), 1);
    resolve(&mut g);
    assert_eq!(g.player(A).unwrap().hand.len(), 1);
}
fn trapfinder(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    for st in [Subtype::Cleric, Subtype::Warrior, Subtype::Wizard] {
        unit(&mut g, &[st]);
    }
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::BeginCombat);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
    from(&mut g, q, x, 1);
    resolve(&mut g);
    let y = unit(&mut g, &[]);
    let q = combat_damage(&mut g, &[x, y]);
    assert_eq!(q.entries.iter().filter(|e| e.source == x).count(), 1);
    assert!(!q.entries.iter().any(|e| e.source == y));
}
fn nimbus(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let y = body(&mut g, B);
    let k = key(&g, y);
    let q = attack(&mut g, &[x]);
    target(&mut g, q, x, y);
    for _ in 0..2 {
        unit(&mut g, &[Subtype::Warrior]);
    }
    resolve(&mut g);
    assert_eq!(zone(&g, k), H);
}
fn nin(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let y = body(&mut g, B);
    let k = key(&g, y);
    for _ in 0..6 {
        g.create_object_from_definition(&simple_spell(), B, L);
    }
    let p = ability(&c.def, 0);
    let e = StackEntry::ability(x, A, p.clone()).with_x(5);
    aim(&mut g, e, &p, vec![O(y)]);
    decline(&mut g);
    assert_eq!(g.player(B).unwrap().hand.len(), 5);
    assert_eq!(zone(&g, k), BF);
    assert_eq!(g.damage_on(y), 5);
    sba(&mut g);
    assert_eq!(zone(&g, k), GY);
}
fn keene(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    for _ in 0..9 {
        put(&mut g, &make("Gate", &[Land], &[Subtype::Gate], false));
    }
    stock(&mut g, 11);
    let q = combat_damage(&mut g, &[x]);
    from(&mut g, q, x, 1);
    resolve(&mut g);
    assert_eq!(g.player(A).unwrap().hand.len(), 9);
}
fn teen(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    g.set_class_level(x, 3);
    let y = body(&mut g, A);
    let z = g.create_object_from_definition(&fixture("Donatello, Gadget Master"), A, GY);
    g.refresh_continuous_state().unwrap();
    attack(&mut g, &[y]);
    g.turn.step = Some(Step::DeclareBlockers);
    g.combat.as_mut().unwrap().block_declaration_complete = true;
    fund(&mut g, "3bu");
    let choices: Vec<_> = compute_legal_actions(&g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==z))
        .collect();
    assert_eq!(choices.len(), 2);
    for a in choices {
        let mut h = g.clone();
        act(&mut h, A, a, &mut First).unwrap();
        // Returning the unblocked attacker also triggers the level-one ability.
        assert_eq!(h.stack.len(), 2);
        assert_eq!(h.stack[1].object_id, x);
        assert_eq!(
            h.current_name(h.stack[0].object_id).as_deref(),
            Some("Donatello, Gadget Master")
        );
        assert!(!h.battlefield.contains(&y));
        resolve(&mut h);
        assert_eq!(h.player(B).unwrap().life, 19);
    }
}
fn shadow(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    for _ in 0..4 {
        put(&mut g, &inert(&[Land]));
    }
    put(&mut g, &fixture("Craw Wurm"));
    let t = g.create_object_from_definition(&fixture("Clone"), A, GY);
    let k = key(&g, t);
    use_ability(&mut g, c, x, 2, vec![]);
    last(&mut g);
    assert_eq!(zone(&g, k), BF);
    assert_eq!(g.current_name(now(&g, k)).as_deref(), Some("Craw Wurm"));
}
fn triumph(c: &Case) {
    for n in 0..=2 {
        let mut g = game();
        for _ in 0..4 {
            g.create_object_from_definition(&fixture("Island"), A, L);
        }
        let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(s, A));
        for i in 0..n {
            put(
                &mut g,
                &make(
                    if i == 0 { "One" } else { "Two" },
                    &[Planeswalker],
                    &[Subtype::Nissa],
                    false,
                ),
            );
        }
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().hand.len(), if n == 0 { 0 } else { 3 });
    }
}
fn through_priority(g: &mut GameState) {
    use ironsmith::{PriorityLoopState, PriorityResponse};
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    for _ in 0..2 {
        ironsmith::game_loop::apply_priority_response_with_dm(
            g,
            &mut q,
            &mut state,
            &PriorityResponse::PriorityAction(LegalAction::PassPriority),
            &mut First,
        )
        .unwrap();
    }
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn genesis(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    stock(&mut g, 8);
    let mut ks = vec![];
    for _ in 0..2 {
        let y = g.create_object_from_definition(&fixture("Soul Warden"), A, L);
        ks.push(key(&g, y));
    }
    g.add_counters(x, CounterType::Loyalty, 10).unwrap();
    use_ability(&mut g, c, x, 2, vec![]);
    through_priority(&mut g);
    for k in ks {
        assert_eq!(zone(&g, k), BF);
        assert_eq!(
            g.stack.iter().filter(|e| e.object_id == now(&g, k)).count(),
            1
        );
    }
    resolve(&mut g);
    resolve(&mut g);
    assert_eq!(g.player(A).unwrap().life, 22);
}
fn resurgent(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    stock(&mut g, 5);
    for _ in 0..2 {
        let t = g.create_object_from_definition(&inert(&[Land]), A, H);
        g.move_object_by_effect(t, BF).unwrap();
        let q = pending(&mut g);
        from(&mut g, q, x, 1);
        resolve(&mut g);
    }
    assert_eq!(g.player(A).unwrap().library.len(), 5);
    assert!(g.player(A).unwrap().hand.is_empty());
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 2);
}
fn steward(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    if c.id == 45555 {
        let y = put(&mut g, &inert(&[Land]));
        g.add_counters(y, PLUS, 2).unwrap();
        use_on(&mut g, c, x, 2, y);
        assert_eq!(g.current_power(y), Some(7));
        assert!(g.object_has_ability(y, &StaticAbility::flying()));
    } else {
        g.add_counters(x, CounterType::Loyalty, 3).unwrap();
        let y = g.create_object_from_definition(&fixture("Grizzly Bears"), A, L);
        let k = key(&g, y);
        use_ability(&mut g, c, x, 1, vec![]);
        resolve(&mut g);
        assert_eq!(zone(&g, k), BF);
        assert!(g.stack.is_empty());
    }
}
fn sage(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.faces[1]);
    let p = c.faces[1]
        .abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Activated(o) => Some(o.effects.clone()),
            _ => None,
        })
        .nth(1)
        .unwrap();
    for n in 1..=2 {
        g.push_to_stack(StackEntry::ability(x, A, p.clone()));
        resolve(&mut g);
        assert_eq!(tokens(&g).len(), n);
    }
    sba(&mut g);
    assert_eq!(tokens(&g).len(), 1);
}
fn world(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let y = put(&mut g, &fixture("Forest"));
    use_on(&mut g, c, x, 0, y);
    ironsmith::turn::execute_cleanup_step(&mut g);
    assert_eq!(g.current_power(y), Some(4));
    assert!(g.object_has_card_type(y, Land));
    assert!(g.object_has_ability(y, &StaticAbility::trample()));
}
fn ghost(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let a = unit(&mut g, &[]);
    let b = unit(&mut g, &[]);
    for t in [a, b] {
        change(
            &mut g,
            t,
            Modification::AddAbility(StaticAbility::lifelink()),
        );
    }
    let q = combat_damage(&mut g, &[a, b]);
    assert_eq!(g.player(A).unwrap().life, 24);
    from(&mut g, q, x, 2);
}
fn guild(c: &Case) {
    let mut g = game();
    stock(&mut g, 5);
    let x = put(&mut g, &c.def);
    for _ in 0..2 {
        put(&mut g, &fixture("Watchwolf"));
    }
    let y = body(&mut g, B);
    let q = combat_damage(&mut g, &[x]);
    choose(&mut g, q, x, vec![O(y), P(A)]);
    put(&mut g, &fixture("Baleful Strix"));
    resolve(&mut g);
    assert_eq!(g.damage_on(y), 2);
    assert_eq!(g.player(A).unwrap().hand.len(), 2);
    assert_eq!(g.player(A).unwrap().life, 22);
}
fn parun(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    stock(&mut g, 4);
    effect(&mut g, Effect::draw(3));
    let q = pending(&mut g);
    from(&mut g, q, x, 3);
    assert_eq!(g.stack.len(), 3);
}
fn supreme(c: &Case) {
    let mut g = game();
    put(&mut g, &c.def);
    let y = body(&mut g, B);
    let x = g.create_object_from_definition(&fixture("Mortify"), A, H);
    let k = key(&g, x);
    g.create_object_from_definition(&simple_spell(), A, H);
    fund(&mut g, "1wb");
    effect(&mut g, Effect::discard(1));
    assert_eq!(zone(&g, k), GY);
    assert_eq!(g.turn.priority_player, Some(A));
    let a = cast_action(&g, now(&g, k)).unwrap();
    act(
        &mut g,
        A,
        a,
        &mut Choose {
            targets: vec![O(y)],
            yes: true,
        },
    )
    .unwrap();
    assert!(g.player(A).unwrap().hand.is_empty());
    resolve(&mut g);
    assert_eq!(zone(&g, k), EX);
}
fn firemind(c: &Case) {
    if c.id == 45600 {
        parun(c);
    } else {
        let mut g = game();
        let x = put(&mut g, &c.def);
        let aura = put(&mut g, &fixture("Curiosity"));
        assert!(g.attach_object_to_target(aura, Object(x)));
        stock(&mut g, 6);
        effect(&mut g, Effect::draw(1));
        for n in 1..=3 {
            let q = pending(&mut g);
            choose(&mut g, q, x, vec![P(B)]);
            resolve(&mut g);
            assert_eq!(g.player(B).unwrap().life, 20 - n);
            let q = pending(&mut g);
            from(&mut g, q, aura, 1);
            if n == 3 {
                decline(&mut g);
            } else {
                resolve(&mut g);
            }
        }
        assert!(pending(&mut g).entries.is_empty());
        assert_eq!(g.player(A).unwrap().hand.len(), 3);
    }
}
fn cyclops(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    g.remove_summoning_sickness(x);
    stock(&mut g, 3);
    let s = g.create_object_from_definition(&fixture("Opt"), A, H);
    fund(&mut g, "u");
    play(&mut g, s);
    resolve(&mut g);
    resolve(&mut g);
    assert!(g.object_has_ability(x, &StaticAbility::defender()));
    attack(&mut g, &[x]);
    assert_eq!(g.combat.as_ref().unwrap().attackers.len(), 1);
}
fn benefactor(c: &Case) {
    struct Order(Vec<PlayerId>);
    impl DecisionMaker for Order {
        fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
            c.can_accept
        }
        fn decide_objects(
            &mut self,
            g: &GameState,
            c: &ironsmith::decisions::context::SelectObjectsContext,
        ) -> Vec<ObjectId> {
            self.0.push(c.player);
            First.decide_objects(g, c)
        }
    }
    let mut g = three();
    g.turn.active_player = B;
    let x = put(&mut g, &c.def);
    for p in [A, B, C] {
        for _ in 0..3 {
            g.create_object_from_definition(&inert(&[Land]), p, L);
        }
    }
    g.move_object_by_effect(x, GY).unwrap();
    let q = pending(&mut g);
    from(&mut g, q, x, 1);
    let mut dm = Order(vec![]);
    resolve_stack_entry_with(&mut g, &mut dm)
        .unwrap()
        .expect_complete();
    assert_eq!(dm.0, [B, C, A]);
    for p in [A, B, C] {
        assert_eq!(g.player(p).unwrap().hand.len(), 1);
    }
}
fn heritage(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &make("Leader", &[Creature], &[], true));
    g.set_as_commander(x, A);
    put(&mut g, &c.def);
    let y = body(&mut g, B);
    g.refresh_continuous_state().unwrap();
    let q = upkeep(&mut g, A);
    from(&mut g, q, x, 1);
    resolve(&mut g);
    assert_eq!(g.counter_count(y, PLUS), 2);
    if c.id == 45651 {
        g.turn.active_player = B;
        g.turn.priority_player = Some(B);
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        g.remove_summoning_sickness(y);
        let mut co = CombatState::default();
        apply_attacker_declarations(
            &mut g,
            &mut co,
            &mut TriggerQueue::new(),
            &[AttackerDeclaration {
                creature: y,
                target: AttackTarget::Player(A),
            }],
        )
        .unwrap();
        g.combat = Some(co.clone());
        execute_combat_damage_step(&mut g, &co, false);
    } else {
        damage(&mut g, y, P(A), 2);
        damage(&mut g, y, O(x), 2);
        assert_eq!(g.damage_on(x), 2);
    }
    assert_eq!(g.player(A).unwrap().life, 20);
}
fn nobody(c: &Case) {
    struct Scry(bool);
    impl DecisionMaker for Scry {
        fn decide_partition(
            &mut self,
            _: &GameState,
            _: &ironsmith::decisions::context::PartitionContext,
        ) -> Vec<ObjectId> {
            self.0 = true;
            vec![]
        }
    }
    for pick in [true, false] {
        let mut g = game();
        stock(&mut g, 3);
        let y = put(&mut g, &simple_spell());
        let x = enter(&mut g, &c.def);
        let q = pending(&mut g);
        choose(&mut g, q, x, if pick { vec![O(y)] } else { vec![] });
        g.move_object_by_effect(y, GY).unwrap();
        let mut dm = Scry(false);
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        assert_eq!(dm.0, !pick);
    }
}
fn heir(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let k = key(&g, x);
    fund(&mut g, "3");
    use_now(&mut g, x);
    through_priority(&mut g);
    assert_eq!(zone(&g, k), EX);
    g.mark_combat_phase_started();
    let mut q = attack(&mut g, &[]);
    ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    assert_eq!(g.stack.len(), 1);
    resolve(&mut g);
    assert_eq!(zone(&g, k), BF);
    let y = now(&g, k);
    assert!(g.is_tapped(y));
    assert!(
        g.combat
            .as_ref()
            .unwrap()
            .attackers
            .iter()
            .any(|a| a.creature == y)
    );
}
fn prince(c: &Case) {
    let mut g = game();
    put(&mut g, &c.def);
    let x = g.create_object_from_definition(&simple_spell(), A, GY);
    assert!(cast_action(&g, x).is_none());
    fund(&mut g, "1");
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::BeginCombat);
    assert!(cast_action(&g, x).is_none());
    g.turn.phase = Phase::NextMain;
    g.turn.step = None;
    play(&mut g, x);
    assert_eq!(g.player(A).unwrap().life, 17);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
}
fn scales(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let y = body(&mut g, A);
    let q = upkeep(&mut g, A);
    from(&mut g, q, x, 1);
    for _ in 0..2 {
        g.create_object_from_definition(&simple_spell(), A, H);
    }
    resolve(&mut g);
    assert!(g.battlefield.contains(&y));
}
fn nog(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    fund(&mut g, "4");
    let actions: Vec<_> = compute_legal_actions(&g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
        .collect();
    assert_eq!(actions.len(), 2);
    if c.id == 45692 {
        change(&mut g, x, Modification::AddSubtypes(vec![Subtype::Scout]));
        act(&mut g, A, actions[1].clone(), &mut First).unwrap();
        resolve(&mut g);
    } else if c.id == 45696 {
        act(&mut g, A, actions[1].clone(), &mut First).unwrap();
        assert!(!has(&g, x, Subtype::Scout));
        change(&mut g, x, Modification::AddSubtypes(vec![Subtype::Scout]));
        resolve(&mut g);
    } else {
        for a in actions {
            act(&mut g, A, a, &mut First).unwrap();
            resolve(&mut g);
        }
        ironsmith::turn::execute_cleanup_step(&mut g);
        assert_eq!(g.current_power(x), Some(3));
    }
    assert!(has(&g, x, Subtype::Officer));
}
fn mythmaker(c: &Case) {
    for owner in [A, B] {
        let mut g = game();
        let x = put(&mut g, &c.def);
        g.remove_summoning_sickness(x);
        let y = g.create_object_from_definition(&fixture("Holy Strength"), owner, GY);
        let k = key(&g, y);
        fund(&mut g, "w");
        let a = activate(&g, x).unwrap();
        act(
            &mut g,
            A,
            a,
            &mut Choose {
                targets: vec![O(y)],
                yes: true,
            },
        )
        .unwrap();
        assert_eq!(g.stack[0].targets, vec![O(y)]);
        resolve(&mut g);
        assert_eq!(zone(&g, k), BF, "Aura owner {owner:?}");
        let t = now(&g, k);
        assert_eq!(g.current_controller(t), Some(A));
        assert_eq!(g.object(t).unwrap().attached_to, Some(Object(x)));
    }
}
fn cannonball(c: &Case) {
    struct Down;
    impl DecisionMaker for Down {
        fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
            if let Some(o) = c.options.iter().find(|o| o.description == "Decrease") {
                vec![o.index]
            } else {
                First.decide_options(g, c)
            }
        }
        fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
            c.can_accept
        }
    }
    let mut g = game();
    let d = fixture("Night Shift of the Living Dead");
    put(&mut g, &d);
    put(&mut g, &d);
    let x = put(&mut g, &c.def);
    g.move_object_by_effect(x, GY).unwrap();
    let q = pending(&mut g);
    from(&mut g, q, x, 1);
    g.force_next_die_roll(1);
    resolve_stack_entry_with(&mut g, &mut Down)
        .unwrap()
        .expect_complete();
    assert_eq!(
        g.player(A).unwrap().life,
        18,
        "two life paid to reduce 1 by 2, zero damage"
    );
}
fn norika(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let y = g.create_object_from_definition(&fixture("Holy Strength"), A, GY);
    let q = attack(&mut g, &[x]);
    target(&mut g, q, x, y);
    resolve(&mut g);
    fund(&mut g, "w");
    assert!(cast_action(&g, y).is_none());
    g.turn.phase = Phase::NextMain;
    g.turn.step = None;
    play(&mut g, y);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
}
fn norin(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let k = key(&g, x);
    let q = attack(&mut g, &[x]);
    from(&mut g, q, x, 1);
    resolve(&mut g);
    assert_eq!(zone(&g, k), EX);
    assert!(
        g.combat
            .as_ref()
            .unwrap()
            .attackers
            .iter()
            .all(|a| a.creature != x)
    );
}
fn notdead(c: &Case) {
    let mut g = game();
    let x = unit(&mut g, &[]);
    spell(&mut g, &c.def, vec![O(x)]);
    let z = g.move_object_by_effect(x, GY).unwrap();
    trigger(&mut g);
    assert_eq!(g.stack.len(), 1);
    g.move_object_by_effect(z, EX).unwrap();
    resolve(&mut g);
    assert!(tokens(&g).is_empty());
}
fn forgotten(c: &Case) {
    let mut at = vec![];
    for rev in [false, true] {
        let mut g = game();
        let y = g.create_object_from_definition(&simple_spell(), B, GY);
        let k = key(&g, y);
        g.create_object_from_definition(&inert(&[Land]), B, L);
        let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
        aim(
            &mut g,
            StackEntry::new(x, A),
            c.def.spell_effect.as_ref().unwrap(),
            vec![O(y)],
        );
        if rev {
            last(&mut g);
        } else {
            resolve(&mut g);
        }
        assert_eq!(zone(&g, k), L);
        at.push(g.player(B).unwrap().library[0] == now(&g, k));
        let t = tokens(&g)[0];
        assert!(has(&g, t, Subtype::Spirit));
        assert_eq!(g.current_controller(t), Some(A));
    }
    at.sort();
    assert_eq!(at, [false, true]);
}

pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "nethroi" => nethroi(c),
        "cyst" => cyst(c),
        "imp" => imp(c),
        "neurok" => neurok(c),
        "nev" => nev(c),
        "neva" => neva(c),
        "tyrant" => tyrant(c),
        "forward" => forward(c),
        "mentality" => mentality(c),
        "nexus" => nexus(c),
        "fate" => fate(c),
        "neyali" => neyali(c),
        "nicanzil" => nicanzil(c),
        "dragon" => dragon(c),
        "pharaoh" => pharaoh(c),
        "deceiver" => deceiver(c),
        "ravager" => ravager(c),
        "shift" => shift(c),
        "pursuer" => pursuer(c),
        "howl" => howl(c),
        "incursion" => incursion(c),
        "snare" => snare(c),
        "commando" => commando(c),
        "nihilith" => nihilith(c),
        "niko" => niko(c),
        "nikya" => nikya(c),
        "nils" => nils(c),
        "larceny" => larceny(c),
        "obstruction" => obstruction(c),
        "trapfinder" => trapfinder(c),
        "nimbus" => nimbus(c),
        "nin" => nin(c),
        "keene" => keene(c),
        "teen" => teen(c),
        "shadow" => shadow(c),
        "triumph" => triumph(c),
        "genesis" => genesis(c),
        "resurgent" => resurgent(c),
        "steward" => steward(c),
        "sage" => sage(c),
        "world" => world(c),
        "ghost" => ghost(c),
        "guild" => guild(c),
        "parun" => parun(c),
        "supreme" => supreme(c),
        "firemind" => firemind(c),
        "cyclops" => cyclops(c),
        "benefactor" => benefactor(c),
        "heritage" => heritage(c),
        "nobody" => nobody(c),
        "heir" => heir(c),
        "prince" => prince(c),
        "scales" => scales(c),
        "nog" => nog(c),
        "mythmaker" => mythmaker(c),
        "cannonball" => cannonball(c),
        "norika" => norika(c),
        "norin" => norin(c),
        "notdead" => notdead(c),
        "forgotten" => forgotten(c),
        _ => unreachable!(),
    }
}
