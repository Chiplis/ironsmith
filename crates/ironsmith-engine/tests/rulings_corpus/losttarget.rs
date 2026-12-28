//! Exercise CR 608.2b against a real, single-target printed program. Start
//! after costs and trigger detection. Compare a legal binding with the exact
//! same one after a zone change. Observe the skipped resolution and riders.
use super::*;
use ironsmith::{
    Ability, AbilityKind, ManaCost, StackEntry, StaticAbility, Subtype, Target,
    UnifiedObjectSnapshot,
    decision::SelectFirstDecisionMaker,
    events::EventKind,
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        resolve_stack_entry_with, validate_stack_entry_targets,
    },
};
fn sample(
    g: &mut GameState,
    player: PlayerId,
    zone: Zone,
    types: Vec<CardType>,
    power: i32,
) -> ObjectId {
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Test permanent")
        .card_types(types.clone())
        .mana_cost(ManaCost::from_pips(vec![vec![if power == 5 {
            ironsmith::ManaSymbol::White
        } else {
            ironsmith::ManaSymbol::Red
        }]]));
    if types.contains(&CardType::Creature) {
        b = b
            .power_toughness(PowerToughness::fixed(power, 3))
            .subtypes(vec![Subtype::Human]);
    }
    if types.contains(&CardType::Creature) && power == 5 {
        b = b.with_ability(Ability::static_ability(StaticAbility::flying()));
    }
    if types.contains(&CardType::Creature) && power == 1 {
        b = b.with_ability(Ability::static_ability(StaticAbility::defender()));
    }
    if types == [CardType::Land] {
        b = b.subtypes(vec![Subtype::Mountain]);
    }
    if types == [CardType::Artifact] {
        b = b.subtypes(vec![Subtype::Treasure]);
    }
    g.create_object_from_definition(&b.build(), player, zone)
}
pub(super) fn run(c: &Case) {
    use CardType::*;
    match c.scenario.as_str() {
        "paid" => return paid(c),
        "plague" => return plague(c),
        _ => {}
    }
    let has_x = c.scenario == "x" || c.name == "Mindswipe";
    let mut g = game();
    for p in [B, A] {
        for types in [
            vec![Creature],
            vec![Artifact, Creature],
            vec![Enchantment],
            vec![Land],
            vec![Artifact],
            vec![Planeswalker],
        ] {
            sample(&mut g, p, Zone::Battlefield, types.clone(), 2);
            let big = sample(&mut g, p, Zone::Battlefield, types.clone(), 5);
            g.tap(big);
            sample(&mut g, p, Zone::Graveyard, types, 1);
        }
        for _ in 0..5 {
            sample(&mut g, p, Zone::Library, vec![Creature], 2);
        }
    }
    sample(&mut g, B, Zone::Battlefield, vec![Creature], 1);
    sample(&mut g, A, Zone::Graveyard, vec![Instant], 1);
    let attacker = sample(&mut g, B, Zone::Battlefield, vec![Creature], 2);
    g.turn.active_player = B;
    g.turn.phase = Phase::Combat;
    let mut combat = ironsmith::CombatState::default();
    combat
        .attackers
        .push(ironsmith::combat_state::AttackerInfo {
            creature: attacker,
            target: ironsmith::AttackTarget::Player(A),
        });
    g.combat = Some(combat);
    let stack_target = match c.scenario.as_str() {
        "counter" | "counter_creature" => {
            let ty = if c.scenario == "counter" {
                Instant
            } else {
                Creature
            };
            let t = sample(&mut g, B, Zone::Stack, vec![ty], 2);
            g.push_to_stack(StackEntry::new(t, B));
            Some(t)
        }
        _ => None,
    };
    if c.name == "Ravaging Blaze" {
        sample(&mut g, A, Zone::Graveyard, vec![Sorcery], 1);
    }
    let spell = c.def.spell_effect.is_some();
    let src = g.create_object_from_definition(
        &c.def,
        A,
        if spell {
            Zone::Stack
        } else {
            Zone::Battlefield
        },
    );
    if has_x {
        g.object_mut(src).unwrap().x_value = Some(2);
    }
    let mut programs = vec![];
    if let Some(prog) = &c.def.spell_effect {
        programs.push((StackEntry::new(src, A), prog));
    } else {
        for (i, a) in c.def.abilities.iter().enumerate() {
            let prog = match &a.kind {
                AbilityKind::Activated(a) => &a.effects,
                AbilityKind::Triggered(a) => &a.effects,
                _ => continue,
            };
            let o = g.object(src).unwrap();
            programs.push((
                StackEntry::ability(src, A, prog.clone())
                    .with_ability_index(i)
                    .with_source_info(o.stable_id, o.name.to_string())
                    .with_source_snapshot(UnifiedObjectSnapshot::from_object(o, &g)),
                prog,
            ));
        }
    }
    let mut bindings = programs
        .into_iter()
        .filter_map(|(e, p)| {
            let r = requirements(&g, p, A, Some(src), None);
            (!r.is_empty()).then_some((e, r))
        })
        .collect::<Vec<_>>();
    assert_eq!(bindings.len(), 1, "targeted program count");
    let (mut entry, req) = bindings.pop().unwrap();
    assert_eq!(req.len(), 1, "target requirements");
    let target = req[0]
        .legal_targets
        .iter()
        .find_map(|t| match t {
            Target::Object(x) if *x != src => Some(*x),
            _ => None,
        })
        .expect("no eligible object");
    entry.targets = vec![Target::Object(target)];
    entry.target_assignments =
        build_target_assignments(&req, &entry.targets, 0).expect("single legal assignment");
    if has_x {
        entry.x_value = Some(2);
    }
    if let Some(t) = stack_target {
        assert_eq!(target, t);
    }
    g.push_to_stack(entry);
    let check = |g: &GameState| {
        let (v, _, bad) = validate_stack_entry_targets(g, g.stack.last().unwrap()).unwrap();
        (v.len(), bad)
    };
    assert_eq!(check(&g), (1, false));
    let saved = if stack_target.is_some() {
        let e = g.pop_from_stack().unwrap();
        assert_eq!(g.pop_from_stack().unwrap().object_id, target);
        Some(e)
    } else {
        None
    };
    g.move_object_by_effect(target, Zone::Exile).unwrap();
    if let Some(e) = saved {
        g.push_to_stack(e);
    }
    assert_eq!(check(&g), (0, true));
    g.take_pending_trigger_events();
    let observable = |g: &GameState| {
        (
            g.battlefield.clone(),
            [A, B].map(|p| {
                let s = g.player(p).unwrap();
                (s.life, s.hand.len(), s.library.len())
            }),
        )
    };
    let before = observable(&g);
    resolve_stack_entry_with(&mut g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
    assert!(g.stack.is_empty());
    assert!(
        !g.take_pending_trigger_events()
            .iter()
            .any(|e| e.kind() == EventKind::SpellResolved)
    );
    assert_eq!(observable(&g), before);
    if spell {
        assert!(g.object(src).is_none());
    }
}

use ironsmith::{
    LegalAction, ManaSymbol, PriorityLoopState, PriorityResponse, TriggerQueue,
    decision::GameProgress,
    decisions::context::DecisionContext,
    game_loop::{
        CastStage, apply_decision_context_with_dm as answer,
        apply_priority_response_with_dm as respond, put_triggers_on_stack_with_dm,
        try_drain_pending_trigger_events,
    },
};
// Use announcement for variable mana value, multiple targets, paid optional costs
// and adamant. Each legal branch should actually produce the relevant rider.
fn paid(c: &Case) {
    let mut g = game();
    let (mana, x, optional) = match c.name.as_str() {
        "Blue Sun's Twilight" | "Stolen by the Fae" => ("CCCCCUU", 5, false),
        "Repeal" => ("CCCCCU", 5, false),
        "Release the Gremlins" => ("CCCCR", 2, false),
        "Searing Barrage" => ("CCRRR", 0, false),
        "Turn into a Pumpkin" => ("CUUU", 0, false),
        "Blink of an Eye" | "Into the Roil" => ("CCUU", 0, true),
        "Dismantling Blow" => ("CCCCWU", 0, true),
        "Elvish Fury" => ("CCCCG", 0, true),
        "Requiting Hex" => ("B", 0, true),
        _ => unreachable!(),
    };
    let artifact = matches!(c.id, 52960 | 17345);
    let mut card = CardDefinitionBuilder::new(CardId::new(), "Payoff subject")
        .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Generic(
            if x == 5 { 5 } else { 1 },
        )]]))
        .card_types(vec![if artifact {
            CardType::Artifact
        } else {
            CardType::Creature
        }]);
    if !artifact {
        card = card.power_toughness(PowerToughness::fixed(2, 3));
    }
    if c.id == 17345 {
        card = card.indestructible();
    }
    let d = card.build();
    let victims = (0..if c.id == 52960 { 2 } else { 1 })
        .map(|_| g.create_object_from_definition(&d, B, Zone::Battlefield))
        .collect::<Vec<_>>();
    let targets = victims
        .iter()
        .copied()
        .map(Target::Object)
        .collect::<Vec<_>>();
    if c.id == 53292 {
        creature(&mut g, "Blight payment", 3, 3);
    }
    for _ in 0..3 {
        g.create_object_from_definition(&d, A, Zone::Library);
    }
    for m in mana.bytes() {
        g.player_mut(A).unwrap().mana_pool.add(
            match m {
                b'W' => ManaSymbol::White,
                b'R' => ManaSymbol::Red,
                b'U' => ManaSymbol::Blue,
                b'G' => ManaSymbol::Green,
                b'B' => ManaSymbol::Black,
                _ => ManaSymbol::Colorless,
            },
            1,
        );
    }
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let key = g.object(id).unwrap().stable_id;
    let action = ironsmith::compute_legal_actions(&g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        .expect("castable");
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let dm = &mut SelectFirstDecisionMaker;
    let mut progress = respond(
        &mut g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        dm,
    )
    .unwrap();
    for _ in 0..36 {
        if state.pending_cast.is_none() && state.pending_method_selection.is_none() {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("incomplete announcement")
        };
        let request = if state
            .pending_cast
            .as_ref()
            .is_some_and(|p| p.stage == CastStage::ChoosingOptionalCosts)
        {
            Some(PriorityResponse::OptionalCosts(if optional {
                vec![(0, 1)]
            } else {
                vec![]
            }))
        } else {
            match &ctx {
                DecisionContext::Number(n) if n.is_x_value => Some(PriorityResponse::XValue(x)),
                DecisionContext::Targets(_) => Some(PriorityResponse::Targets(targets.clone())),
                _ => None,
            }
        };
        progress = if let Some(r) = request {
            respond(&mut g, &mut q, &mut state, &r, dm)
        } else {
            answer(&mut g, &mut q, &mut state, &ctx, dm)
        }
        .unwrap();
    }
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.stack[0].targets, targets);
    if x > 0 {
        assert_eq!(g.stack[0].x_value, Some(x));
    }
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    let all = (1usize << victims.len()) - 1;
    for mask in 0..=all {
        let mut tr = g.clone();
        for (i, id) in victims.iter().enumerate() {
            if mask & (1 << i) != 0 {
                tr.move_object_by_effect(*id, Zone::Exile).unwrap();
            }
        }
        let lost = mask == all;
        assert_eq!(
            validate_stack_entry_targets(&tr, &tr.stack[0]).unwrap().2,
            lost
        );
        tr.take_pending_trigger_events();
        let count = tr.battlefield.len();
        resolve_stack_entry_with(&mut tr, &mut SelectFirstDecisionMaker)
            .unwrap()
            .expect_complete();
        assert!(tr.stack.is_empty());
        let spell = tr.find_object_by_stable_id(key).unwrap();
        assert_eq!(
            tr.object(spell).unwrap().zone,
            if !lost && c.id == 20182 {
                Zone::Hand
            } else {
                Zone::Graveyard
            }
        );
        if lost {
            assert!(
                !tr.take_pending_trigger_events()
                    .iter()
                    .any(|e| e.kind() == EventKind::SpellResolved)
            );
            assert_eq!(tr.battlefield.len(), count);
            assert_eq!(tr.player(A).unwrap().hand.len(), 0);
            assert_eq!([A, B].map(|p| tr.player(p).unwrap().life), [20, 20]);
        } else {
            let target = victims[0];
            match c.id {
                7448 => {
                    assert_eq!(tr.current_controller(target), Some(A));
                    assert_eq!(tr.battlefield.len(), 2);
                }
                62864 | 70147 | 53191 | 6938 | 33479 | 33480 => {
                    assert_eq!(tr.player(B).unwrap().hand.len(), 1);
                    assert_eq!(tr.player(A).unwrap().hand.len(), usize::from(c.id != 62864));
                    assert_eq!(
                        tr.battlefield.len(),
                        match c.id {
                            62864 => 5,
                            70147 => 1,
                            _ => 0,
                        }
                    );
                    if c.id == 62864 {
                        assert!(
                            tr.battlefield
                                .iter()
                                .all(|&t| tr.current_has_subtype(t, Subtype::Faerie))
                        );
                    }
                }
                52960 => {
                    assert_eq!(tr.battlefield.len(), 2);
                    assert!(
                        tr.battlefield
                            .iter()
                            .all(|&t| tr.current_has_subtype(t, Subtype::Gremlin))
                    );
                }
                57122 => assert_eq!(tr.player(B).unwrap().life, 17),
                53292 => assert_eq!(tr.player(A).unwrap().life, 22),
                17345 => {
                    assert!(tr.battlefield.contains(&target));
                    assert_eq!(tr.player(A).unwrap().hand.len(), 2);
                }
                20182 => assert_eq!(tr.calculated_power(target), Some(4)),
                _ => unreachable!(),
            }
        }
    }
}

// This trigger belongs to the Aura that followed the dying creature to
// the graveyard. Its zone and the prior attachment matter for resolution.
fn plague(c: &Case) {
    for available in [false, true] {
        let mut g = game();
        let host = creature(&mut g, "Dying host", 2, 3);
        let other =
            available.then(|| sample(&mut g, B, Zone::Battlefield, vec![CardType::Creature], 2));
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let key = g.object(src).unwrap().stable_id;
        assert!(g.attach_object_to_target(src, ironsmith::object::AttachmentTarget::Object(host)));
        g.move_object_by_effect(host, Zone::Graveyard).unwrap();
        assert!(
            ironsmith::rules::state_based::apply_state_based_actions_with(
                &mut g,
                &mut SelectFirstDecisionMaker
            )
            .unwrap()
        );
        let grave = g.find_object_by_stable_id(key).unwrap();
        assert!(g.player(A).unwrap().graveyard.contains(&grave));
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert!(q.entries.iter().any(|e| e.source_stable_id == key));
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut SelectFirstDecisionMaker).unwrap();
        assert_eq!(g.stack.len(), usize::from(available));
        if let Some(x) = other {
            assert_eq!(g.stack[0].targets, vec![Target::Object(x)]);
            let mut ok = g.clone();
            assert!(!validate_stack_entry_targets(&ok, &ok.stack[0]).unwrap().2);
            g.move_object_by_effect(x, Zone::Exile).unwrap();
            assert!(validate_stack_entry_targets(&g, &g.stack[0]).unwrap().2);
            resolve_stack_entry_with(&mut g, &mut SelectFirstDecisionMaker)
                .unwrap()
                .expect_complete();
            assert!(g.player(A).unwrap().graveyard.contains(&grave));
            resolve_stack_entry_with(&mut ok, &mut SelectFirstDecisionMaker)
                .unwrap()
                .expect_complete();
            let returned = ok.find_object_by_stable_id(key).unwrap();
            assert!(ok.battlefield.contains(&returned));
            assert_eq!(
                ok.object(returned).unwrap().attached_to,
                Some(ironsmith::object::AttachmentTarget::Object(x))
            );
        }
        assert!(g.player(A).unwrap().graveyard.contains(&grave));
    }
}
