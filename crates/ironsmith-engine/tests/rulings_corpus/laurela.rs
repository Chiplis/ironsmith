//! Card-specific regressions from Mirkwood Trapper to Mob Rule.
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
fn legend_body() -> CardDefinition {
    make("Legend", &[Creature], &[], true)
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
fn trap(c: &Case) {
    for face in [true, false] {
        let mut g = game();
        let s = g.create_object_from_definition(&c.def, B, BF);
        let w = g.create_object_from_definition(&inert(&[Planeswalker]), B, BF);
        let x = unit(&mut g, &[]);
        let q = attack_at(
            &mut g,
            x,
            if face {
                AttackTarget::Player(B)
            } else {
                AttackTarget::Planeswalker(w)
            },
        );
        from(&mut g, q, s, 1);
        resolve(&mut g);
        assert_eq!(g.current_power(x), Some(if face { 0 } else { 4 }));
    }
}
struct Phyrexia;
impl DecisionMaker for Phyrexia {
    fn decide_options(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectOptionsContext,
    ) -> Vec<usize> {
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.description.to_ascii_lowercase().contains("phyrexian"))
        {
            vec![o.index]
        } else {
            First.decide_options(g, c)
        }
    }
}
fn faction(c: &Case) {
    for n in [13, 14] {
        let mut g = game();
        stock(&mut g, 2);
        if c.id == 42524 {
            let x = put(&mut g, &c.def);
            let s = g.create_object_from_definition(&simple_spell(), A, H);
            fund(&mut g, "1");
            play(&mut g, s);
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g);
            let q = end(&mut g);
            from(&mut g, q, x, 0);
            assert!(tokens(&g).is_empty());
        } else {
            for _ in 0..n {
                g.create_object_from_definition(&inert(&[Artifact]), A, GY);
            }
            g.create_object_from_definition(&inert(&[Artifact]), A, L);
            let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let k = key(&g, s);
            g.push_to_stack(StackEntry::new(s, A));
            resolve_stack_entry_with(&mut g, &mut Phyrexia)
                .unwrap()
                .expect_complete();
            let x = now(&g, k);
            let q = end(&mut g);
            from(&mut g, q, x, 1);
            assert_eq!(g.stack[0].targets, vec![Target::Player(B)]);
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().graveyard.len(), n + 1);
            assert_eq!(g.player(B).unwrap().has_lost, n == 14);
        }
    }
}
fn mirror_entity(c: &Case) {
    let mut g = game();
    let s = put(&mut g, &c.def);
    let y = unit(&mut g, &[]);
    let t = unit(&mut g, &[]);
    g.add_counters(t, PLUS, 1).unwrap();
    let p = ability(&c.def, 0);
    g.push_to_stack(StackEntry::ability(s, A, p).with_x(0));
    resolve(&mut g);
    assert_eq!(g.current_toughness(y), Some(0));
    assert_eq!(g.current_toughness(t), Some(1));
    sba(&mut g);
    assert!(
        g.battlefield.contains(&t) && !g.battlefield.contains(&s) && !g.battlefield.contains(&y)
    );
}
fn verify_copy(g: &GameState, t: ObjectId) {
    assert_eq!(
        (g.current_power(t), g.current_toughness(t)),
        (Some(2), Some(6))
    );
    assert_eq!(g.counter_count(t, PLUS), 0);
    assert!(has(g, t, Subtype::Elf));
    assert!(!has(g, t, Subtype::Zombie));
}
fn modify(g: &mut GameState, y: ObjectId) {
    g.add_counters(y, PLUS, 2).unwrap();
    change(g, y, Modification::AddSubtypes(vec![Subtype::Zombie]));
    g.tap(y);
    assert_eq!(
        g.current_power(y),
        Some(if g.current_has_card_type(y, Land) {
            5
        } else {
            4
        })
    );
}
fn copy(c: &Case) {
    let mut g = game();
    let x = if c.id == 42703 {
        g.new_object_id()
    } else {
        put(&mut g, &c.def)
    };
    match c.id {
        42686 | 42688 | 42689 => {
            let y = if c.id == 42689 {
                let t = put(&mut g, &fixture("Plains"));
                animate(&mut g, t);
                t
            } else {
                unit(&mut g, &[Subtype::Elf])
            };
            modify(&mut g, y);
            if c.id == 42686 {
                assert!(g.attach_object_to_target(x, Object(y)));
                g.refresh_continuous_state().unwrap();
                effect(
                    &mut g,
                    Effect::new(ironsmith::effects::CreateTokenEffect::you(
                        inert(&[Artifact]),
                        1,
                    )),
                );
            } else {
                use_on(&mut g, c, x, 2, y);
            }
            let ts = tokens(&g);
            assert_eq!(ts.len(), 1);
            let t = ts[0];
            assert!(!g.is_tapped(t));
            if c.id == 42689 {
                assert!(g.current_has_card_type(t, Land) && !g.current_is_creature(t));
                assert!(has(&g, t, Subtype::Plains));
            } else {
                verify_copy(&g, t);
            }
        }
        42703 => {
            let t = g.create_token_object_from_definition(&card(&[Subtype::Elf]), A, BF);
            modify(&mut g, t);
            let a = unit(&mut g, &[]);
            let b = g.create_object_from_definition(&card(&[Subtype::Wizard]), B, BF);
            spell(&mut g, &c.def, vec![Target::Object(t)]);
            for y in [a, b] {
                verify_copy(&g, y);
            }
            assert_eq!(tokens(&g), vec![t]);
        }
        42645 | 42646 | 42649 => {
            let a = unit(&mut g, &[Subtype::Elf]);
            let b = unit(&mut g, &[Subtype::Elf]);
            for y in [a, b] {
                g.add_counters(y, PLUS, 2).unwrap();
                change(&mut g, y, Modification::AddSubtypes(vec![Subtype::Zombie]));
            }
            let w = observer(&mut g);
            let q = attack(&mut g, &[x, a, b]);
            from(&mut g, q, x, 1);
            resolve(&mut g);
            let ts = tokens(&g);
            assert_eq!(ts.len(), 2);
            for t in ts {
                verify_copy(&g, t);
                assert!(ironsmith::combat_state::is_attacking(
                    g.combat.as_ref().unwrap(),
                    t
                ));
            }
            assert!(
                tokens(&g)
                    .iter()
                    .all(|&t| !g.creature_attacked_this_turn(t))
            );
            assert_eq!(
                pending(&mut g)
                    .entries
                    .iter()
                    .filter(|e| e.source == w)
                    .count(),
                1
            );
        }
        _ => unreachable!(),
    }
}
fn march(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let y = enter(&mut g, &card(&[Subtype::Elf]));
    let q = pending(&mut g);
    from(&mut g, q, x, 1);
    modify(&mut g, y);
    if c.id == 42548 {
        g.move_object_by_effect(y, GY).unwrap();
    }
    let mut won = false;
    let w = observer(&mut g);
    for seed in 1..=32 {
        let mut h = g.clone();
        h.set_random_seed(seed);
        resolve(&mut h);
        let ts = tokens(&h);
        if ts.len() < 2 {
            continue;
        }
        for id in ts {
            verify_copy(&h, id);
            assert!(h.object_has_ability(id, &StaticAbility::haste()));
            assert!(!h.is_tapped(id));
        }
        if c.id == 42543 {
            assert_eq!(
                pending(&mut h)
                    .entries
                    .iter()
                    .filter(|e| e.source == w)
                    .count(),
                1
            );
        }
        won = true;
        break;
    }
    assert!(won, "expected a seed winning multiple flips");
}
fn sheen(c: &Case) {
    for p in [A, B] {
        let mut g = game();
        let s = put(&mut g, &c.def);
        let x = g.create_object_from_definition(
            &fixture(if c.id == 42600 {
                "Electrolyze"
            } else {
                "Lightning Bolt"
            }),
            p,
            Zone::Stack,
        );
        let mut e = StackEntry::new(x, p).with_targets(vec![Target::Player(A)]);
        if c.id == 42600 {
            e.targets.push(Target::Player(B));
        }
        g.push_to_stack(e);
        use_on(&mut g, c, s, 0, x);
        assert_eq!(g.stack.len(), 2);
        assert_eq!(g.stack[1].controller, A);
        assert_ne!(g.stack[1].object_id, x);
    }
}
fn observer(g: &mut GameState) -> ObjectId {
    let t = ironsmith::triggers::Trigger::enters_battlefield_one_or_more(
        ironsmith::ObjectFilter::default().token(),
        None,
    );
    let d = CardDefinitionBuilder::new(CardId::new(), "Observer")
        .card_types(vec![CardType::Enchantment])
        .with_trigger(t, vec![Effect::gain_life(1)])
        .build();
    put(g, &d)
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
fn batch(g: &mut GameState, defs: &[(&CardDefinition, PlayerId)], from: Zone) -> Vec<ObjectId> {
    let keys = defs
        .iter()
        .map(|&(d, p)| {
            let id = g.create_object_from_definition(d, p, from);
            g.object(id).unwrap().stable_id
        })
        .collect::<Vec<_>>();
    move_all(g, from, BF);
    keys.iter()
        .zip(defs)
        .map(|(&key, &(_, p))| {
            let x = g.find_object_by_stable_id(key).expect("missing card");
            assert!(g.battlefield.contains(&x));
            assert_eq!(g.current_controller(x), Some(p));
            x
        })
        .collect()
}
fn phantasm(c: &Case) {
    let mut g = game();
    stock(&mut g, 5);
    fund(&mut g, "1u");
    if c.id == 42632 {
        let x = g.create_object_from_definition(&c.def, B, BF);
        assert!(activate(&g, x).is_none());
        change(&mut g, x, Modification::ChangeController(A));
        assert!(activate(&g, x).is_some());
        return;
    }
    g.create_object_from_definition(&c.def, A, GY);
    let y = put(&mut g, &fixture("Necrotic Ooze"));
    let k = key(&g, y);
    if c.id == 42630 {
        g.create_object_from_definition(&c.def, A, L);
    }
    use_now(&mut g, y);
    resolve(&mut g);
    if c.id == 42631 {
        assert_eq!(zone(&g, k), GY);
        assert_eq!(g.player(A).unwrap().graveyard.len(), 7);
        assert!(g.player(A).unwrap().library.is_empty());
    } else {
        assert!(
            g.battlefield
                .iter()
                .any(|&id| g.current_name(id).as_deref() == Some(c.name.as_str()))
        );
        assert_ne!(zone(&g, k), BF);
    }
}
struct Order {
    flip: bool,
    asked: bool,
}
impl DecisionMaker for Order {
    fn decide_order(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::OrderContext,
    ) -> Vec<ObjectId> {
        assert_eq!(c.player, A);
        self.asked = true;
        let mut ids: Vec<_> = c.items.iter().map(|i| i.0).collect();
        if self.flip {
            ids.reverse();
        }
        ids
    }
    fn decide_objects(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        First.decide_objects(g, c)
    }
    fn decide_boolean(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::BooleanContext,
    ) -> bool {
        c.can_accept
    }
}
fn order(c: &Case) {
    let mut g = game();
    let p = if c.id < 42700 { A } else { B };
    let mut ex = vec![];
    if p == A {
        stock(&mut g, 2);
        let x = put(&mut g, &c.def);
        let hidden = g.create_object_from_definition(&inert(&[Artifact]), A, EX);
        assert!(g.set_face_down(hidden));
        use_now(&mut g, x);
        for t in [Land, Artifact, Enchantment] {
            ex.push(g.create_object_from_definition(&inert(&[t]), A, EX));
        }
    } else {
        for t in [Land, Artifact, Enchantment] {
            ex.push(g.create_object_from_definition(&inert(&[t]), B, GY));
        }
        let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
        aim(
            &mut g,
            StackEntry::new(x, A),
            c.def.spell_effect.as_ref().unwrap(),
            ex.iter().copied().map(Target::Object).collect(),
        );
        assert_eq!(g.stack[0].targets.len(), 3);
    }
    let keys: Vec<_> = ex.iter().map(|&i| key(&g, i)).collect();
    let mut results = vec![];
    for flip in [true, false] {
        let mut h = g.clone();
        let mut dm = Order { flip, asked: false };
        resolve_stack_entry_with(&mut h, &mut dm)
            .unwrap()
            .expect_complete();
        let order = h
            .player(p)
            .unwrap()
            .library
            .iter()
            .map(|&i| key(&h, i))
            .collect::<Vec<_>>();
        assert_eq!(order.len(), 3);
        assert!(keys.iter().all(|i| order.contains(i)));
        if p == A {
            assert_eq!(h.exile.len(), 3);
            assert_eq!(h.exile.iter().filter(|&&i| h.is_face_down(i)).count(), 1);
        }
        results.push(order);
    }
    results[0].reverse();
    assert_eq!(results[0], results[1]);
}
fn upkeep_cases(c: &Case) {
    let mut g = three();
    let x = put(&mut g, &c.def);
    if c.id == 42743 {
        for p in [A, B, C] {
            for _ in 0..5 {
                g.create_object_from_definition(&simple_spell(), p, H);
            }
            let q = upkeep(&mut g, p);
            from(&mut g, q, x, usize::from(p != A));
            if p != A {
                resolve(&mut g);
                assert_eq!(g.player(p).unwrap().life, 18);
            }
        }
    } else if c.id == 42877 {
        let q = upkeep(&mut g, A);
        from(&mut g, q, x, 1);
        let mut h = g.clone();
        decline(&mut h);
        assert!(h.battlefield.contains(&x));
        assert_eq!(h.counter_count(x, PLUS), 0);
        let mut h = g.clone();
        resolve(&mut h);
        assert!(!h.battlefield.contains(&x));
        assert_eq!(h.player(A).unwrap().hand.len(), 1);
        let y = unit(&mut g, &[]);
        resolve(&mut g);
        assert!(!g.battlefield.contains(&y));
        assert_eq!(g.counter_count(x, PLUS), 1);
    } else {
        for (hand, pay) in [(false, false), (true, false), (true, true)] {
            let mut h = g.clone();
            if hand {
                h.create_object_from_definition(&simple_spell(), A, H);
            }
            let q = upkeep(&mut h, A);
            from(&mut h, q, x, 1);
            if pay {
                resolve(&mut h);
            } else {
                decline(&mut h);
            }
            assert_eq!(h.player(A).unwrap().life, if pay { 20 } else { 17 });
            assert_eq!(h.player(A).unwrap().graveyard.len(), usize::from(pay));
        }
    }
}
fn casts(c: &Case) {
    let mut g = game();
    if c.id == 42833 {
        let s = g.create_object_from_definition(&c.def, A, H);
        fund(&mut g, "2u");
        play(&mut g, s);
        resolve(&mut g);
        assert_eq!(g.battlefield.len(), 1);
        assert!(pending(&mut g).entries.is_empty());
        return;
    }
    let x = put(&mut g, &c.def);
    match c.id {
        42774 => {
            put(&mut g, &c.def);
            let s = g.create_object_from_definition(&simple_spell(), A, H);
            fund(&mut g, "5");
            play(&mut g, s);
            assert_eq!(g.stack.len(), 3);
            resolve(&mut g);
            assert_eq!(tokens(&g).len(), 1);
            resolve(&mut g);
            assert_eq!(tokens(&g).len(), 2);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 2);
        }
        42805 => {
            g.create_object_from_definition(&simple_spell(), A, H);
            effect(&mut g, Effect::discard(1));
            let q = pending(&mut g);
            from(&mut g, q, x, 1);
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().mana_pool.red, 2);
        }
        42991 => {
            fund(&mut g, "2");
            for i in 1..=2 {
                let s = g.create_object_from_definition(&simple_spell(), A, H);
                play(&mut g, s);
                assert_eq!(g.stack.len(), 2);
                resolve(&mut g);
                assert!(g.current_is_creature(x));
                assert_eq!(g.current_power(x), Some(3 + i));
                resolve(&mut g);
            }
        }
        _ => unreachable!(),
    }
}
fn caller(c: &Case) {
    let mut g = game();
    let d = card(&[]);
    let ids = batch(&mut g, &[(&c.def, A), (&d, A)], H);
    let (x, y) = (ids[0], ids[1]);
    assert!(g.battlefield.contains(&y));
    use_now(&mut g, x);
    resolve(&mut g);
    let t = g.create_object_from_definition(&d, A, H);
    let k = key(&g, t);
    effect(
        &mut g,
        Effect::move_to_zone(ironsmith::ChooseSpec::SpecificObject(t), BF, false),
    );
    assert_eq!(zone(&g, k), EX);
    assert!(g.battlefield.contains(&y));
    effect(
        &mut g,
        Effect::new(ironsmith::effects::CreateTokenEffect::you(d, 1)),
    );
    assert_eq!(tokens(&g).len(), 1);
    let z = g.create_object_from_definition(&fixture("Gravecrawler"), A, GY);
    let kz = key(&g, z);
    unit(&mut g, &[Subtype::Zombie]);
    fund(&mut g, "b");
    play(&mut g, z);
    resolve(&mut g);
    assert_eq!(zone(&g, kz), BF);
}
fn mob(c: &Case) {
    let mut g = game();
    match c.id {
        43051 => {
            unit(&mut g, &[]);
            let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(x, A).with_targets(vec![Target::Player(B)]));
            unit(&mut g, &[]);
            resolve(&mut g);
            assert_eq!(g.player(B).unwrap().life, 18);
        }
        43058 => {
            let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let y = g.create_object_from_definition(&card(&[]), B, BF);
            g.push_to_stack(StackEntry::new(x, A).with_chosen_modes(Some(vec![0])));
            let mut h = g.clone();
            resolve(&mut h);
            assert_eq!(h.current_controller(y), Some(B));
            g.add_counters(y, PLUS, 2).unwrap();
            resolve(&mut g);
            assert_eq!(g.current_controller(y), Some(A));
        }
        43024 => {
            let x = put(&mut g, &c.def);
            let y = put(&mut g, &legend_body());
            assert!(g.attach_object_to_target(x, Object(y)));
            let z = g.create_object_from_definition(&card(&[]), B, BF);
            let q = attack(&mut g, &[y]);
            from(&mut g, q, x, 1);
            assert_eq!(g.stack[0].targets, vec![Target::Object(z)]);
            g.move_object_by_effect(z, EX).unwrap();
            resolve(&mut g);
            assert_eq!(g.player(B).unwrap().life, 20);
        }
        42867 => {
            let x = enter(&mut g, &c.def);
            let k = key(&g, x);
            trigger(&mut g);
            assert_eq!(g.stack[0].targets, vec![Target::Object(x)]);
            resolve(&mut g);
            assert_eq!(zone(&g, k), H);
        }
        _ => unreachable!(),
    }
}
fn match_land(c: &Case) {
    let mut g = game();
    g.turn.active_player = B;
    let t = g.create_object_from_definition(&fixture("Plains"), B, BF);
    animate(&mut g, t);
    attack_at(&mut g, t, AttackTarget::Player(A));
    g.turn.step = Some(Step::DeclareBlockers);
    spell(&mut g, &c.def, vec![]);
    let ts = tokens(&g);
    assert_eq!(ts.len(), 1);
    assert!(g.current_has_card_type(ts[0], Land) && !g.current_is_creature(ts[0]));
    assert!(g.combat.as_ref().unwrap().blockers.is_empty());
}
fn workshop(c: &Case) {
    for restricted in [true, false] {
        let mut g = game();
        let s = if c.id == 42780 {
            // Echo {3} on an artifact tests the restriction independently of color.
            enter(&mut g, &fixture("Ticking Gnomes"))
        } else {
            put(&mut g, &fixture("Mishra's Self-Replicator"))
        };
        if restricted {
            let x = put(&mut g, &c.def);
            ironsmith::special_actions::perform_activate_mana_ability(&mut g, A, x, 0, &mut First)
                .unwrap();
        } else {
            fund(&mut g, "3");
        }
        if c.id == 42780 {
            g.turn.turn_number += 1;
            g.mark_upkeep_began(A);
            let q = upkeep(&mut g, A);
            from(&mut g, q, s, 1);
            resolve_stack_entry_with(&mut g, &mut Back(s))
                .unwrap()
                .expect_complete();
            assert_eq!(g.battlefield.contains(&s), !restricted);
        } else {
            let id = g.create_object_from_definition(&simple_spell(), A, H);
            play(&mut g, id);
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g);
            assert_eq!(tokens(&g).len(), usize::from(!restricted));
        }
    }
}
fn split(c: &Case) {
    use ironsmith::special_actions::{SpecialAction, TurnFaceUpMethod, perform};
    let mut g = game();
    let x = put(&mut g, &c.def);
    assert!(g.set_face_down(x));
    fund(&mut g, "1uu");
    let t = g.create_object_from_definition(&fixture("Sudden Shock"), B, Zone::Stack);
    g.push_to_stack(StackEntry::new(t, B).with_targets(vec![Target::Player(A)]));
    g.turn.priority_player = Some(A);
    perform(
        SpecialAction::TurnFaceUp {
            permanent_id: x,
            method: TurnFaceUpMethod::TurnFaceUpAbility,
        },
        &mut g,
        A,
        &mut First,
    )
    .unwrap();
    assert!(!g.is_face_down(x));
    trigger(&mut g);
    assert_eq!(g.stack.len(), 2);
    assert_eq!(g.stack[1].targets, vec![Target::Object(t)]);
}
fn meld(c: &Case) {
    let mut g = game();
    let b = fixture("Phyrexian Dragon Engine");
    let r = fixture("Mishra, Lost to Phyrexia");
    for d in [&c.def, &b, &r] {
        g.register_linked_face_definition(d);
    }
    let x = put(&mut g, &c.def);
    let y = put(&mut g, &b);
    let walker =
        g.create_object_from_definition(&make("Defender", &[Planeswalker], &[], false), B, BF);
    let q = attack(&mut g, &[x, y]);
    from(&mut g, q, x, 1);
    struct Defender(bool);
    impl DecisionMaker for Defender {
        fn decide_options(
            &mut self,
            g: &GameState,
            c: &ironsmith::decisions::context::SelectOptionsContext,
        ) -> Vec<usize> {
            if c.options.len() == 2 && c.options.iter().any(|o| o.description.contains("Defender"))
            {
                assert_eq!(c.player, A);
                return vec![
                    c.options
                        .iter()
                        .find(|o| o.description.contains("Defender") == self.0)
                        .unwrap()
                        .index,
                ];
            }
            First.decide_options(g, c)
        }
        fn decide_boolean(
            &mut self,
            _: &GameState,
            c: &ironsmith::decisions::context::BooleanContext,
        ) -> bool {
            c.can_accept
        }
    }
    resolve_stack_entry_with(&mut g, &mut Defender(c.id == 42799))
        .unwrap()
        .expect_complete();
    let defending = if c.id == 42799 {
        AttackTarget::Planeswalker(walker)
    } else {
        AttackTarget::Player(B)
    };
    let z = *g
        .battlefield
        .iter()
        .find(|&&id| g.current_name(id).as_deref() == Some("Mishra, Lost to Phyrexia"))
        .unwrap();
    assert!(g.is_tapped(z));
    assert!(!g.creature_attacked_this_turn(z));
    assert!(
        g.combat
            .as_ref()
            .unwrap()
            .attackers
            .iter()
            .any(|v| v.creature == z && v.target == defending)
    );
}
fn briefing(c: &Case) {
    let mut g = game();
    let y = g.create_object_from_definition(&fixture("Shock"), A, GY);
    let k = key(&g, y);
    let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let s = key(&g, x);
    g.push_to_stack(StackEntry::new(x, A));
    resolve(&mut g);
    fund(&mut g, "ruu");
    assert!(cast_action(&g, now(&g, s)).is_none());
    let t = now(&g, k);
    play(&mut g, t);
    resolve(&mut g);
    assert_eq!(zone(&g, k), EX);
    let t = now(&g, k);
    let z = g.move_object_by_effect(t, GY).unwrap();
    assert_eq!(zone(&g, k), GY);
    assert!(cast_action(&g, z).is_none());
}
fn betrayal(c: &Case) {
    let mut g = three();
    let s = g.create_object_from_definition(&simple_spell(), B, GY);
    let k = key(&g, s);
    let y = g.create_object_from_definition(&inert(&[Land]), B, GY);
    let land = key(&g, y);
    spell(&mut g, &c.def, vec![]);
    fund(&mut g, "2");
    let t = now(&g, land);
    assert!(
        !compute_legal_actions(&g, A)
            .unwrap()
            .contains(&LegalAction::PlayLand { land_id: t })
    );
    assert_eq!(zone(&g, land), EX);
    if c.id == 43029 {
        let ordinary = g.create_object_from_definition(&inert(&[Land]), A, H);
        assert!(
            compute_legal_actions(&g, A)
                .unwrap()
                .contains(&LegalAction::PlayLand { land_id: ordinary })
        );
        return;
    }
    let id = now(&g, k);
    play(&mut g, id);
    if c.id == 43026 {
        let mut h = g.clone();
        h.leave_game(B).unwrap();
        assert!(h.find_object_by_stable_id(k).is_none());
        g.leave_game(A).unwrap();
        assert_eq!(zone(&g, k), EX);
        return;
    }
    if c.id == 43025 {
        let id = now(&g, k);
        g.move_object_by_effect(id, EX).unwrap();
        g.stack.clear();
        assert!(cast_action(&g, now(&g, k)).is_none());
    } else {
        resolve(&mut g);
        assert_eq!(g.current_controller(now(&g, k)), Some(A));
    }
    let mut q = end(&mut g);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    resolve(&mut g);
    assert_eq!(zone(&g, k), if c.id == 43025 { EX } else { BF });
    assert_eq!(zone(&g, land), GY);
}
struct Back(ObjectId);
impl DecisionMaker for Back {
    fn decide_boolean(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::BooleanContext,
    ) -> bool {
        c.can_accept
    }
    fn decide_targets(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::TargetsContext,
    ) -> Vec<Target> {
        if c.requirements.len() == 1
            && c.requirements[0]
                .legal_targets
                .contains(&Target::Object(self.0))
        {
            vec![Target::Object(self.0)]
        } else {
            First.decide_targets(g, c)
        }
    }
}
fn backup(c: &Case) {
    let mut g = game();
    let s = put(&mut g, &c.def);
    let host = unit(&mut g, &[]);
    let src = enter(&mut g, &fixture("Bola Slinger"));
    let mut q = pending(&mut g);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Back(host)).unwrap();
    if g.stack.len() == 1 {
        trigger(&mut g);
    }
    assert_eq!(g.stack.len(), 2);
    assert_eq!(g.stack[1].object_id, s);
    let other = c.id == 42639;
    resolve_stack_entry_with(&mut g, &mut Back(if other { src } else { host }))
        .unwrap()
        .expect_complete();
    assert_eq!(g.stack.len(), 2);
    // A copied ability gets a fresh stack ID. Its source is preserved separately.
    assert_eq!(
        g.stack[1]
            .source_stable_id
            .or_else(|| g.stack[1].source_snapshot.as_ref().map(|o| o.stable_id)),
        Some(key(&g, src))
    );
    resolve(&mut g);
    resolve(&mut g);
    assert_eq!(g.counter_count(host, PLUS), if other { 1 } else { 2 });
    assert_eq!(g.counter_count(src, PLUS), u32::from(other));
    g.create_object_from_definition(&card(&[]), B, BF);
    let q = attack(&mut g, &[host, src]);
    assert_eq!(q.entries.iter().filter(|e| e.source == src).count(), 1);
    assert_eq!(
        q.entries.iter().filter(|e| e.source == host).count(),
        if other { 1 } else { 2 }
    );
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "trap" => trap(c),
        "faction" => faction(c),
        "mirror_entity" => mirror_entity(c),
        "march" => march(c),
        "match_land" => match_land(c),
        "sheen" => sheen(c),
        "order" => order(c),
        "phantasm" => phantasm(c),
        "backup" => backup(c),
        "copy" => copy(c),
        "split" => split(c),
        "upkeep_cases" => upkeep_cases(c),
        "casts" => casts(c),
        "workshop" => workshop(c),
        "meld" => meld(c),
        "briefing" => briefing(c),
        "mob" => mob(c),
        "caller" => caller(c),
        "betrayal" => betrayal(c),
        _ => unreachable!(),
    }
}
