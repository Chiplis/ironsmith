//! Reproduce transformation timing with the linked physical card and its printed abilities.
use super::*;
use ironsmith::{
    AttackTarget, AttackerDeclaration, AttackerInfo, ChooseSpec, CombatState, Effect,
    EffectContext, EffectExecutor, LegalAction, ManaCost, ManaSymbol, PriorityLoopState,
    PriorityResponse, StackEntry, Step, Subtype, TriggerEvent, TriggerQueue, Until,
    decision::{GameProgress, SelectFirstDecisionMaker},
    decisions::context::DecisionContext,
    effects::{CreateTokenCopyEffect, MoveToZoneEffect},
    game_loop::{
        apply_decision_context_with_dm as answer, apply_priority_response_with_dm as respond,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
fn fund(g: &mut GameState, cost: &str) {
    use ManaSymbol::*;
    for pip in cost.bytes() {
        let mana = match pip {
            b'W' => White,
            b'U' => Blue,
            b'B' => Black,
            b'R' => Red,
            b'G' => Green,
            b'C' => Colorless,
            _ => panic!("unexpected mana"),
        };
        g.player_mut(A).unwrap().mana_pool.add(mana, 1);
    }
}
fn action(g: &mut GameState, a: LegalAction, x: u32) {
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let mut dm = SelectFirstDecisionMaker;
    let mut p = respond(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(a),
        &mut dm,
    )
    .unwrap();
    for _ in 0..36 {
        if state.pending_cast.is_none()
            && state.pending_method_selection.is_none()
            && state.pending_activation.is_none()
        {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = p else {
            panic!("action interrupted")
        };
        p = if matches!(&ctx,DecisionContext::Number(n) if n.is_x_value) {
            respond(g, &mut q, &mut state, &PriorityResponse::XValue(x), &mut dm)
        } else {
            answer(g, &mut q, &mut state, &ctx, &mut dm)
        }
        .unwrap();
    }
    assert!(
        state.pending_cast.is_none()
            && state.pending_method_selection.is_none()
            && state.pending_activation.is_none()
    );
}
const C: PlayerId = PlayerId(2);
const D: PlayerId = PlayerId(3);

fn table() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
    g.set_random_seed(810);
    g.enable_two_headed_giant(vec![vec![A, B], vec![C, D]])
        .unwrap();
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    assert_eq!(pools(&g), [30; 4]);
    assert!(g.are_opponents(A, C) && g.are_opponents(A, D) && !g.are_opponents(A, B));
    g
}
fn pools(g: &GameState) -> [i32; 4] {
    [A, B, C, D].map(|p| g.player(p).unwrap().life)
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
}
fn make(c: &Case, g: &mut GameState, z: Zone) -> ObjectId {
    for d in &c.faces {
        g.register_linked_face_definition(d);
    }
    g.create_object_from_definition(&c.def, A, z)
}
fn start(c: &Case) -> (GameState, ObjectId) {
    let mut g = game();
    let id = make(c, &mut g, Zone::Battlefield);
    (g, id)
}
fn face(c: &Case, g: &GameState, id: ObjectId, back: bool) {
    assert_eq!(
        g.current_name(id).as_deref(),
        Some(c.faces[usize::from(back)].card.name.as_str())
    );
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, id: ObjectId, mut q: TriggerQueue, n: usize) {
    q.entries.retain(|x| x.source == id);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(g, &mut q, &mut SelectFirstDecisionMaker).unwrap();
}
fn step(g: &mut GameState, s: Option<Step>) -> TriggerQueue {
    g.turn.phase = match s {
        Some(Step::End) => Phase::Ending,
        Some(Step::Upkeep) => Phase::Beginning,
        _ => Phase::FirstMain,
    };
    g.turn.step = s;
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn abilities(g: &GameState, id: ObjectId) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id))
        .collect()
}
fn activate(g: &mut GameState, id: ObjectId, x: u32) {
    let a = abilities(g, id).pop().expect("missing activation");
    action(g, a, x);
}
fn probe(name: &str, cost: u32, ty: CardType) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![ty])
        .mana_cost(ManaCost::from_generic(cost))
        .power_toughness(PowerToughness::fixed(3, 4))
        .build()
}
fn loyalty(c: &Case, zero: bool) {
    let (mut g, id) = start(c);
    let key = g.object(id).unwrap().stable_id;
    if zero {
        assert!(g.transform_permanent(id).unwrap());
        face(c, &g, id, true);
        assert_eq!(g.counter_count(id, CounterType::Loyalty), 0);
        ironsmith::apply_state_based_actions(&mut g).unwrap();
        let now = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(g.object(now).unwrap().zone, Zone::Graveyard);
    } else {
        g.add_counters(id, CounterType::Loyalty, 3).unwrap();
        let count = g.counter_count(id, CounterType::Loyalty);
        assert!(!abilities(&g, id).is_empty());
        let mut control = g.clone();
        assert!(control.transform_permanent(id).unwrap());
        assert!(!abilities(&control, id).is_empty());
        if c.id == 3446 {
            let zero = abilities(&g, id).pop().unwrap();
            action(&mut g, zero, 0);
            let paid = g.counter_count(id, CounterType::Loyalty);
            resolve(&mut g);
            face(c, &g, id, true);
            assert_eq!(g.counter_count(id, CounterType::Loyalty), paid);
        } else {
            g.record_loyalty_ability_activation(id);
            assert!(g.transform_permanent(id).unwrap());
            face(c, &g, id, true);
            assert_eq!(g.counter_count(id, CounterType::Loyalty), count);
        }
        assert!(abilities(&g, id).is_empty());
    }
}
fn main_trigger(c: &Case, pip: &str) {
    let (mut g, id) = start(c);
    fund(&mut g, &pip.repeat(2));
    let mut q = step(&mut g, None);
    q.entries.retain(|x| x.source == id);
    assert_eq!(q.entries.len(), 1);
    let copy = q.entries[0].clone();
    q.entries.push(copy);
    stack(&mut g, id, q, 2);
    for left in [1, 0] {
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), left);
        face(c, &g, id, true);
    }
}
fn death(c: &Case) {
    let (mut g, id) = start(c);
    let body = CardDefinitionBuilder::new(CardId::new(), "Victim")
        .card_types(vec![CardType::Creature])
        .subtypes(vec![Subtype::Frog])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    for _ in 0..2 {
        g.create_object_from_definition(&body, A, Zone::Battlefield);
    }
    g.push_to_stack(StackEntry::ability(
        id,
        A,
        vec![Effect::destroy_all(
            ironsmith::ObjectFilter::creature().with_subtype(Subtype::Frog),
        )],
    ));
    resolve(&mut g);
    let q = pending(&mut g);
    stack(&mut g, id, q, 2);
    if matches!(c.id, 40 | 3082) {
        resolve(&mut g);
        resolve(&mut g);
        face(c, &g, id, false);
        g.next_turn();
        let q = step(&mut g, Some(Step::Upkeep));
        stack(&mut g, id, q, 2);
    }
    resolve(&mut g);
    face(c, &g, id, true);
    resolve(&mut g);
    face(c, &g, id, true);
}
fn stale(c: &Case) {
    let (mut g, id) = start(c);
    if c.id == 20145 {
        for _ in 0..2 {
            g.create_object_from_definition(&probe("Discard", 1, CardType::Instant), A, Zone::Hand);
        }
        fund(&mut g, "CC");
    } else {
        for t in [
            CardType::Artifact,
            CardType::Creature,
            CardType::Instant,
            CardType::Enchantment,
        ] {
            g.create_object_from_definition(&probe("Delirium", 1, t), A, Zone::Graveyard);
        }
        fund(&mut g, "CCBCCB");
    }
    activate(&mut g, id, 0);
    activate(&mut g, id, 0);
    assert_eq!(g.stack.len(), 2);
    assert!(g.player(A).unwrap().hand.is_empty());
    face(c, &g, id, false);
    for _ in 0..2 {
        resolve(&mut g);
        face(c, &g, id, true);
    }
}
fn retained(c: &Case) {
    let (mut g, id) = start(c);
    let kind = if c.id == 28345 {
        CounterType::Named("dread".into())
    } else {
        CounterType::PlusOnePlusOne
    };
    g.add_counters(id, kind.clone(), 2).unwrap();
    let gear = if c.id == 4460 {
        let d = CardDefinitionBuilder::new(CardId::new(), "Blade")
            .card_types(vec![CardType::Artifact])
            .subtypes(vec![Subtype::Equipment])
            .build();
        let gear = g.create_object_from_definition(&d, A, Zone::Battlefield);
        assert!(g.attach_object_to_target(gear, AttachmentTarget::Object(id)));
        Some(gear)
    } else {
        None
    };
    g.tap(id);
    assert!(g.transform_permanent(id).unwrap());
    face(c, &g, id, true);
    assert!(g.is_tapped(id));
    assert_eq!(g.counter_count(id, kind), 2);
    if let Some(gear) = gear {
        assert_eq!(
            g.object(gear).unwrap().attached_to,
            Some(AttachmentTarget::Object(id))
        );
    }
    if c.id == 60926 {
        let victim = g.create_object_from_definition(
            &probe("Host", 1, CardType::Creature),
            B,
            Zone::Battlefield,
        );
        assert!(g.attach_object_to_target(id, AttachmentTarget::Object(victim)));
        assert_eq!(g.current_power(victim), Some(3));
        assert_eq!(g.current_toughness(victim), Some(4));
    }
}
fn wolf(c: &Case) {
    for back in [false, true] {
        let (mut g, id) = start(c);
        if back {
            assert!(g.transform_permanent(id).unwrap());
        }
        face(c, &g, id, back);
        fund(&mut g, "CGCCCGCCCG");
        assert_eq!(abilities(&g, id).len(), 1, "first face available");
        // In the absence of an activation, either face can be activated.
        let mut unused = g.clone();
        assert!(unused.transform_permanent(id).unwrap());
        assert_eq!(
            abilities(&unused, id).len(),
            1,
            "other face available at baseline"
        );
        activate(&mut g, id, 0);
        resolve(&mut g);
        g.turn.priority_player = Some(A);
        assert!(abilities(&g, id).is_empty());
        assert!(g.transform_permanent(id).unwrap());
        face(c, &g, id, !back);
        if c.id == 75798 {
            assert_eq!(
                abilities(&g, id).len(),
                1,
                "other face unavailable after first activation"
            );
            activate(&mut g, id, 0);
            resolve(&mut g);
            assert_eq!(g.current_power(id), Some(if back { 7 } else { 8 }));
        }
        // 75797 specifically asks what happens without using the other face.
        assert!(g.transform_permanent(id).unwrap());
        face(c, &g, id, back);
        assert!(abilities(&g, id).is_empty());
    }
}
fn attacks(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    let ds = ids
        .iter()
        .map(|&id| {
            g.remove_summoning_sickness(id);
            AttackerDeclaration {
                creature: id,
                target: AttackTarget::Player(B),
            }
        })
        .collect::<Vec<_>>();
    ironsmith::apply_attacker_declarations(g, &mut combat, &mut q, &ds).unwrap();
    g.combat = Some(combat);
    q
}
fn attack(c: &Case) {
    let (mut g, id) = start(c);
    if c.id == 38371 {
        let ids: Vec<_> = (0..3).map(|_| creature(&mut g, "Attacker", 1, 1)).collect();
        let q = attacks(&mut g, &ids);
        stack(&mut g, id, q, 1);
        for x in ids {
            g.move_object_by_effect(x, Zone::Graveyard).unwrap();
        }
        resolve(&mut g);
        face(c, &g, id, true);
        return;
    }
    if c.id != 11573 {
        let q = attacks(&mut g, &[id]);
        stack(&mut g, id, q, 0);
    } else {
        g.set_summoning_sick(id);
    }
    assert!(g.transform_permanent(id).unwrap());
    face(c, &g, id, true);
    if matches!(c.id, 11571 | 11573) {
        g.combat = None;
        let q = step(&mut g, Some(Step::End));
        stack(&mut g, id, q, usize::from(c.id == 11573));
        if c.id == 11573 {
            resolve(&mut g);
            face(c, &g, id, false);
            assert!(g.is_tapped(id));
        }
    } else {
        assert!(g.is_tapped(id));
        assert!(
            g.combat
                .as_ref()
                .unwrap()
                .attackers
                .iter()
                .any(|a| a.creature == id)
        );
        let q = pending(&mut g);
        stack(&mut g, id, q, 0);
        if c.id == 60334 {
            let (mut control, x) = start(c);
            control.push_to_stack(StackEntry::ability(
                x,
                A,
                vec![Effect::transform(ChooseSpec::Source)],
            ));
            resolve(&mut control);
            let q = attacks(&mut control, &[x]);
            stack(&mut control, x, q, 1);
        }
    }
}
fn path(c: &Case) {
    if c.id == 48171 {
        let mut g = table();
        let id = make(c, &mut g, Zone::Battlefield);
        assert!(g.transform_permanent(id).unwrap());
        fund(&mut g, "CR");
        activate(&mut g, id, 0);
        resolve(&mut g);
        assert_eq!(pools(&g), [30, 30, 26, 26]);
        return;
    }
    let (mut g, id) = start(c);
    let mut helpers = vec![];
    for n in 0..=6 {
        let b = CardDefinitionBuilder::new(CardId::new(), "Combatant")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 3));
        let d = match n {
            1 => b.first_strike(),
            2 => b.double_strike(),
            3 => b.vigilance(),
            4 => b.haste(),
            5 => b.hexproof(),
            6 => b.indestructible(),
            _ => b,
        }
        .build();
        helpers.push(g.create_object_from_definition(&d, A, Zone::Battlefield));
    }
    if c.id == 48174 {
        // Ordinary ETB matching uses the normalized zone change.
        let card = g.move_object_by_effect(id, Zone::Hand).unwrap();
        let id = g.move_object_by_effect(card, Zone::Battlefield).unwrap();
        let q = pending(&mut g);
        stack(&mut g, id, q, 1);
        resolve(&mut g);
        for (i, x) in helpers.into_iter().enumerate() {
            assert_eq!(g.damage_on(x), u32::from(!(1..=4).contains(&i)));
        }
        return;
    }
    if c.id == 48170 {
        for list in [[0, 1], [1, 2], [3, 4], [0, 5]] {
            let mut fork = g.clone();
            let q = attacks(&mut fork, &list.map(|i| helpers[i]));
            let yes = list[0] != 0;
            stack(&mut fork, id, q, usize::from(yes));
            if yes {
                resolve(&mut fork);
                face(c, &fork, id, true);
            }
        }
        return;
    }
    assert!(g.transform_permanent(id).unwrap());
    face(c, &g, id, true);
    let victim = helpers[match c.id {
        48168 => 5,
        48169 => 6,
        _ => 0,
    }];
    let q = attacks(&mut g, &[victim]);
    stack(&mut g, id, q, 0);
    match c.id {
        48166 => g.combat.as_mut().unwrap().attackers.clear(),
        48167 => g.combat.as_mut().unwrap().attackers.push(AttackerInfo {
            creature: helpers[1],
            target: AttackTarget::Player(B),
        }),
        48172 => {
            let combat = g.combat.clone().unwrap();
            g.turn.step = Some(Step::CombatDamage);
            ironsmith::execute_combat_damage_step(&mut g, &combat, false);
            assert_eq!(g.player(B).unwrap().life, 18);
        }
        _ => {}
    }
    fund(&mut g, "CCW");
    activate(&mut g, id, 0);
    assert!(g.stack.last().unwrap().targets.is_empty());
    assert!(g.battlefield.contains(&victim));
    resolve(&mut g);
    assert_eq!(g.battlefield.contains(&victim), c.id == 48169);
    assert!(g.battlefield.contains(&helpers[1]));
}
fn valki(c: &Case) {
    let (mut g, id) = start(c);
    g.set_summoning_sick(id);
    let donor = |g: &mut GameState, name: &str, n: u32| {
        let d = CardDefinitionBuilder::new(CardId::new(), name)
            .card_types(vec![CardType::Creature])
            .subtypes(vec![Subtype::Bear])
            .power_toughness(PowerToughness::fixed(4, 5))
            .taps_for(ManaSymbol::Green)
            .mana_cost(ManaCost::from_generic(n))
            .build();
        let obj = g.create_object_from_definition(&d, B, Zone::Exile);
        g.add_exiled_with_source_link(id, obj);
        obj
    };
    let first = donor(&mut g, "First", 1);
    donor(&mut g, "Second", if c.id == 72028 { 1 } else { 2 });
    if c.id == 72012 {
        g.push_to_stack(StackEntry::ability(
            id,
            A,
            vec![Effect::pump(
                2,
                1,
                ChooseSpec::SpecificObject(id),
                Until::EndOfTurn,
            )],
        ));
        resolve(&mut g);
    }
    fund(&mut g, "CCC");
    activate(&mut g, id, if c.id == 72016 { 3 } else { 1 });
    assert!(g.stack.last().unwrap().targets.is_empty());
    if c.id == 72028 {
        g.move_object_by_effect(first, Zone::Graveyard).unwrap();
    }
    if c.id == 72027 {
        activate(&mut g, id, 2);
        assert_eq!(g.stack.len(), 2);
        let mut state = PriorityLoopState::new(g.players_in_game());
        let mut q = TriggerQueue::new();
        for player in [A, B] {
            assert_eq!(g.turn.priority_player, Some(player));
            respond(
                &mut g,
                &mut q,
                &mut state,
                &PriorityResponse::PriorityAction(LegalAction::PassPriority),
                &mut SelectFirstDecisionMaker,
            )
            .unwrap();
        }
        assert_eq!(g.turn.priority_player, Some(A));
        assert_eq!(g.current_name(id).as_deref(), Some("Second"));
        assert_eq!(g.stack.len(), 1);
        let response = CardDefinitionBuilder::new(CardId::new(), "Response")
            .card_types(vec![CardType::Instant])
            .mana_cost(ManaCost::from_generic(0))
            .with_spell_effect(vec![Effect::gain_life(1)])
            .build();
        let card = g.create_object_from_definition(&response, A, Zone::Hand);
        let spell = ironsmith::compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==card))
            .unwrap();
        action(&mut g, spell, 0);
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().life, 21);
        assert_eq!(g.stack.len(), 1);
    }
    resolve(&mut g);
    if c.id == 72016 {
        face(c, &g, id, false);
        return;
    }
    let expected = if c.id == 72028 { "Second" } else { "First" };
    assert_eq!(g.current_name(id).as_deref(), Some(expected));
    assert_eq!(g.current_power(id), Some(if c.id == 72012 { 6 } else { 4 }));
    assert_eq!(
        g.current_toughness(id),
        Some(if c.id == 72012 { 6 } else { 5 })
    );
    assert!(g.current_has_subtype(id, Subtype::Bear));
    assert!(abilities(&g, id).is_empty());
    if c.id == 72008 {
        let can_tap = |g: &GameState| {
            ironsmith::compute_legal_actions(g, A)
                .unwrap()
                .iter()
                .any(|a| matches!(a,LegalAction::ActivateManaAbility{source,..} if *source==id))
        };
        assert!(!ironsmith::can_attack(g.object(id).unwrap(), &g) && !can_tap(&g));
        g.remove_summoning_sickness(id);
        assert!(ironsmith::can_attack(g.object(id).unwrap(), &g) && can_tap(&g));
    }
    if c.id == 72015 {
        let copy = CreateTokenCopyEffect::one(ChooseSpec::SpecificObject(id))
            .execute(&mut g, &mut EffectContext::new_default(id, A))
            .unwrap()
            .first_output_object()
            .unwrap();
        g.move_object_by_effect(id, Zone::Graveyard).unwrap();
        assert_eq!(g.current_name(copy).as_deref(), Some(expected));
        assert_eq!(g.current_power(copy), Some(4));
    }
}
fn tibalt(c: &Case) {
    let mut g = game();
    for d in &c.faces {
        g.register_linked_face_definition(d);
    }
    let id = g.create_object_from_definition(&c.faces[1], A, Zone::Battlefield);
    g.add_counters(id, CounterType::Loyalty, 9).unwrap();
    if c.id == 72026 {
        activate(&mut g, id, 0);
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().mana_pool.red, 3);
        return;
    }
    let mut keys = vec![];
    for who in [A, B] {
        let x = g.create_object_from_definition(
            &probe("Library", 1, CardType::Instant),
            who,
            Zone::Library,
        );
        keys.push(g.object(x).unwrap().stable_id);
    }
    let a = abilities(&g, id).remove(0);
    action(&mut g, a, 0);
    resolve(&mut g);
    for key in keys {
        let x = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(g.object(x).unwrap().zone, Zone::Exile);
        assert!(!g.is_face_down(x));
    }
}
fn entry(c: &Case) {
    let mut g = game();
    let id = make(c, &mut g, Zone::Exile);
    let key = g.object(id).unwrap().stable_id;
    let source = creature(&mut g, "Source", 2, 2);
    g.create_object_from_definition(&probe("Enemy", 1, CardType::Creature), B, Zone::Battlefield);
    let effect = MoveToZoneEffect::new(ChooseSpec::SpecificObject(id), Zone::Battlefield, false)
        .transformed();
    g.push_to_stack(StackEntry::ability(source, A, vec![Effect::new(effect)]));
    resolve(&mut g);
    let now = g.find_object_by_stable_id(key).unwrap();
    face(c, &g, now, true);
    let q = pending(&mut g);
    stack(&mut g, now, q, 0);
    assert!(g.command_zone.is_empty());
    assert_eq!(g.chosen_player(now), None);
    let (mut control, x) = start(c);
    control.create_object_from_definition(
        &probe("Enemy", 1, CardType::Creature),
        B,
        Zone::Battlefield,
    );
    control.push_to_stack(StackEntry::ability(
        x,
        A,
        vec![Effect::transform(ChooseSpec::Source)],
    ));
    resolve(&mut control);
    face(c, &control, x, true);
    // "As this creature transforms" takes effect during the transform.
    // The positive control therefore expects a result, not a stacked trigger.
    if c.id == 57687 {
        assert_eq!(control.command_zone.len(), 1);
    } else if c.id == 76723 {
        assert_eq!(control.chosen_player(x), Some(B));
    }
    let q = pending(&mut control);
    // Black Chocobo uses "when" and does put an ability on the stack.
    stack(&mut control, x, q, usize::from(c.id == 58939));
}
fn step_check(c: &Case) {
    for yes in [false, true] {
        let (mut g, id) = start(c);
        match c.id {
            10641 => {
                g.write_life_total(A, if yes { 18 } else { 30 });
                activate(&mut g, id, 0);
                g.write_life_total(A, if yes { 29 } else { 28 });
                resolve(&mut g);
                face(c, &g, id, yes);
                assert_eq!(g.player(A).unwrap().life, if yes { 30 } else { 29 });
            }
            114 => {
                let d = probe(
                    "Milled",
                    1,
                    if yes {
                        CardType::Instant
                    } else {
                        CardType::Creature
                    },
                );
                g.create_object_from_definition(&d, A, Zone::Library);
                let q = step(&mut g, Some(Step::Upkeep));
                stack(&mut g, id, q, 1);
                assert!(g.player(A).unwrap().graveyard.is_empty());
                resolve(&mut g);
                face(c, &g, id, yes);
                assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            }
            29817 | 29818 => {
                let xs: Vec<_> = (0..3).map(|_| creature(&mut g, "Helper", 1, 1)).collect();
                let q = step(&mut g, Some(Step::Upkeep));
                stack(&mut g, id, q, 1);
                if !yes {
                    g.move_object_by_effect(xs[0], Zone::Exile).unwrap();
                }
                resolve(&mut g);
                face(c, &g, id, yes);
                if yes {
                    for x in xs {
                        g.move_object_by_effect(x, Zone::Exile).unwrap();
                    }
                    ironsmith::apply_state_based_actions(&mut g).unwrap();
                    let q = pending(&mut g);
                    stack(&mut g, id, q, 0);
                    face(c, &g, id, true);
                }
            }
            35146 => {
                fund(&mut g, "CCCCBB");
                let mut control = g.clone();
                control.write_life_total(A, 14);
                let q = step(&mut control, Some(Step::End));
                stack(&mut control, id, q, 0);
                g.write_life_total(A, 13);
                let q = step(&mut g, Some(Step::End));
                stack(&mut g, id, q, 1);
                if !yes {
                    g.write_life_total(A, 12);
                }
                resolve(&mut g);
                face(c, &g, id, yes);
                assert_eq!(
                    g.player(A).unwrap().mana_pool.total(),
                    if yes { 0 } else { 6 }
                );
            }
            57092 => {
                for _ in 0..if yes { 7 } else { 6 } {
                    g.create_object_from_definition(
                        &probe("History", 1, CardType::Creature),
                        A,
                        Zone::Graveyard,
                    );
                }
                let q = pending(&mut g);
                stack(&mut g, id, q, 0);
                face(c, &g, id, false);
                let q = step(&mut g, Some(Step::Upkeep));
                stack(&mut g, id, q, 1);
                resolve(&mut g);
                face(c, &g, id, yes);
            }
            74751 | 74752 => {
                let counter = CounterType::Named("invitation".into());
                let start = if yes {
                    if c.id == 74752 { 2 } else { 3 }
                } else {
                    1
                };
                g.add_counters(id, counter.clone(), start).unwrap();
                let q = pending(&mut g);
                stack(&mut g, id, q, 0);
                face(c, &g, id, false);
                let q = step(&mut g, Some(Step::End));
                stack(&mut g, id, q, 1);
                resolve(&mut g);
                face(c, &g, id, yes);
                assert_eq!(g.counter_count(id, counter), start + 1);
            }
            _ => panic!(),
        }
    }
}
fn cast_check(c: &Case) {
    let (mut g, id) = start(c);
    match c.id {
        50063 => {
            g.add_counters(id, CounterType::Charge, 4).unwrap();
        }
        67825 => {
            let n = g.counter_count(id, CounterType::Ice);
            if n == 0 {
                g.add_counters(id, CounterType::Ice, 4).unwrap();
            }
            g.remove_counters(id, CounterType::Ice, 4, None, None)
                .unwrap();
            assert_eq!(g.counter_count(id, CounterType::Ice), 0);
        }
        _ => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Wizard")
                .card_types(vec![CardType::Creature])
                .subtypes(vec![Subtype::Wizard])
                .power_toughness(PowerToughness::fixed(2, 1))
                .build();
            for _ in 0..3 {
                g.create_object_from_definition(&d, A, Zone::Battlefield);
            }
        }
    }
    let q = pending(&mut g);
    stack(&mut g, id, q, 0);
    face(c, &g, id, false);
    let spell =
        g.create_object_from_definition(&probe("Spell", 1, CardType::Instant), A, Zone::Stack);
    g.push_to_stack(StackEntry::new(spell, A));
    let ev = TriggerEvent::new(
        ironsmith::events::SpellCastEvent::from_completed_cast(spell, A, Zone::Hand, &g),
        Default::default(),
    );
    let mut q = TriggerQueue::new();
    q.entries.extend(ironsmith::check_triggers(&g, &ev));
    stack(&mut g, id, q, 1);
    resolve(&mut g);
    face(c, &g, id, true);
    if c.id == 50063 {
        assert_eq!(g.counter_count(id, CounterType::Charge), 0);
    }
    if matches!(c.id, 17689 | 17690) {
        assert_eq!(g.battlefield.len(), 5);
        let q = pending(&mut g);
        stack(&mut g, id, q, 0);
        assert_eq!(g.stack.len(), 1);
    }
}
fn tap_check(c: &Case) {
    let (mut g, id) = start(c);
    g.remove_summoning_sickness(id);
    match c.id {
        69650 => {
            g.add_counters(id, CounterType::Named("landmark".into()), 3)
                .unwrap();
            fund(&mut g, "C");
        }
        28951 => {
            g.create_object_from_definition(
                &probe("History", 1, CardType::Creature),
                A,
                Zone::Graveyard,
            );
        }
        11572 => {
            g.create_object_from_definition(
                &probe("Discard", 1, CardType::Creature),
                A,
                Zone::Library,
            );
        }
        _ => panic!(),
    }
    let q = pending(&mut g);
    stack(&mut g, id, q, 0);
    face(c, &g, id, false);
    assert_eq!(g.battlefield.len(), 1);
    activate(&mut g, id, 0);
    assert!(g.is_tapped(id));
    face(c, &g, id, false);
    resolve(&mut g);
    face(c, &g, id, true);
    if c.id == 69650 {
        assert_eq!(
            g.counter_count(id, CounterType::Named("landmark".into())),
            0
        );
        assert_eq!(
            g.battlefield
                .iter()
                .filter(|&&x| g.current_has_subtype(x, Subtype::Treasure))
                .count(),
            3
        );
    }
    if c.id == 11572 {
        assert!(!g.is_tapped(id));
        assert!(abilities(&g, id).is_empty());
    }
}
pub(super) fn run(c: &Case) {
    let (k, p) = c.scenario.split_once(':').unwrap_or((&c.scenario, ""));
    match k {
        "loyalty" | "zero" => loyalty(c, k == "zero"),
        "main" => main_trigger(c, p),
        "path" => path(c),
        "death" => death(c),
        "stale" => stale(c),
        "retained" => retained(c),
        "wolf" => wolf(c),
        "attack" => attack(c),
        "valki" => valki(c),
        "tibalt" => tibalt(c),
        "step" => step_check(c),
        "cast" => cast_check(c),
        "tap" => tap_check(c),
        "enter" => entry(c),
        _ => panic!(),
    }
}
