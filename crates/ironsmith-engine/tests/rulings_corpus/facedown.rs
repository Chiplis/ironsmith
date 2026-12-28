//! A repeated rules reminder is tested at the engine boundary it describes.
//! When the printed subject is a manifest enabler, use a separate creature
//! to distinguish its printed mana cost from its turn-face-up cost.
use super::*;
use ironsmith::{
    Ability, CastingMethod, EffectContext, EffectExecutor, LegalAction, ManaCost, ManaSymbol,
    ObjectFilter, StackEntry, StaticAbility, Subtype, Target, TriggerQueue, UnifiedObjectSnapshot,
    Until,
    continuous::{EffectTarget, Modification},
    cost::TotalCost,
    decision::SelectFirstDecisionMaker as First,
    effects::{ApplyContinuousEffect, ManifestDreadEffect},
    events::{KeywordActionEvent, KeywordActionKind},
    game_loop::{resolve_stack_entry_with, try_drain_pending_trigger_events},
    object::AttachmentTarget,
    special_actions::{SpecialAction, TurnFaceUpMethod as Method, can_perform, perform},
    triggers::Trigger,
};

fn sample(disguise: bool) -> CardDefinition {
    let cost = TotalCost::mana(ManaCost::from_symbols(vec![ManaSymbol::Red]));
    CardDefinitionBuilder::new(CardId::new(), "Sample")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(3, 4))
        .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Generic(4)]))
        .with_ability(Ability::static_ability(if disguise {
            StaticAbility::disguise(cost)
        } else {
            StaticAbility::morph(cost)
        }))
        .build()
}

fn hidden(g: &mut GameState, d: &CardDefinition, z: Zone) -> ObjectId {
    let id = g.create_object_from_definition(d, A, z);
    assert!(g.set_face_down(id));
    id
}
fn reveal(g: &GameState, id: ObjectId) -> bool {
    let stable = g.object(id).unwrap().stable_id;
    g.public_card_reveals().any(|r| r.stable_id == stable)
}
fn form(g: &GameState, id: ObjectId) {
    assert_eq!(
        (g.current_power(id), g.current_toughness(id)),
        (Some(2), Some(2))
    );
    assert!(g.current_colors(id).unwrap().is_empty());
    assert!(g.current_subtypes(id).unwrap().is_empty());
    assert!(g.object(id).unwrap().mana_cost.is_none());
    assert_eq!(
        UnifiedObjectSnapshot::from_object(g.object(id).unwrap(), g).mana_value(),
        0
    );
    let name = g.current_name(id).unwrap();
    assert!(name.is_empty() || name == ironsmith::object::FACE_DOWN_DISPLAY_NAME);
}
fn dread(c: &Case) {
    let sizes: &[usize] = match c.scenario.as_str() {
        "dread" => &[2, 3],
        "dread_event" => &[0, 2],
        _ => &[0, 1],
    };
    for &size in sizes {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let mut ids = Vec::new();
        for _ in 0..size {
            let id = g.create_object_from_definition(&sample(false), A, Zone::Library);
            ids.push(g.object(id).unwrap().stable_id);
        }
        let outcome = ManifestDreadEffect::new()
            .execute(
                &mut g,
                &mut EffectContext::new_default(src, A).with_decision_maker(&mut First),
            )
            .unwrap();
        assert_eq!(
            outcome
                .events
                .iter()
                .filter_map(|e| e.downcast::<KeywordActionEvent>())
                .filter(|a| a.action == KeywordActionKind::ManifestDread)
                .count(),
            1
        );
        assert_eq!(g.players[0].library.len(), size.saturating_sub(2));
        assert_eq!(g.players[0].graveyard.len(), usize::from(size >= 2));
        assert_eq!(g.battlefield.len(), usize::from(size > 0));
        if size > 0 {
            let id = *g.battlefield.iter().next().unwrap();
            assert!(g.is_face_down(id) && g.is_manifested(id));
            form(&g, id);
            assert!(g.current_abilities(id).unwrap().is_empty());
            if size == 3 {
                assert_eq!(g.object(g.players[0].library[0]).unwrap().stable_id, ids[0]);
            }
        }
    }
}
fn cast_action(g: &GameState, card: ObjectId, method: &CastingMethod) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A).unwrap().into_iter().find(|action|
        matches!(action, LegalAction::CastSpell { spell_id, casting_method, .. } if *spell_id == card && casting_method == method))
}

fn spend(g: &mut GameState, card: ObjectId, method: CastingMethod) -> u32 {
    spend_with(
        g,
        card,
        method,
        &mut ironsmith::decision::SelectFirstDecisionMaker,
    )
}

fn spend_with(
    g: &mut GameState,
    card: ObjectId,
    method: CastingMethod,
    dm: &mut impl ironsmith::DecisionMaker,
) -> u32 {
    let stable = g.object(card).unwrap().stable_id;
    let before = g.player(A).unwrap().mana_pool.total();
    let action = cast_action(g, card, &method).expect("offered cast");
    let mut state = ironsmith::PriorityLoopState::new(g.players_in_game());
    let mut queue = ironsmith::TriggerQueue::new();
    let mut progress = ironsmith::game_loop::apply_priority_response_with_dm(
        g,
        &mut queue,
        &mut state,
        &ironsmith::PriorityResponse::PriorityAction(action),
        dm,
    )
    .unwrap();
    for _ in 0..16 {
        let paid = state.pending_cast.is_none() && state.pending_method_selection.is_none();
        if paid
            && g.find_object_by_stable_id(stable).is_some_and(|id| {
                g.stack
                    .iter()
                    .any(|entry| entry.object_id == id && !entry.is_ability)
            })
        {
            break;
        }
        let ironsmith::decision::GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("cast stopped before payment");
        };
        progress = if let Some(choice) = &state.pending_method_selection {
            let index = choice
                .available_methods
                .iter()
                .position(|c| c.method == method)
                .unwrap();
            ironsmith::game_loop::apply_priority_response_with_dm(
                g,
                &mut queue,
                &mut state,
                &ironsmith::PriorityResponse::CastingMethodChoice(index),
                dm,
            )
        } else {
            ironsmith::game_loop::apply_decision_context_with_dm(
                g, &mut queue, &mut state, &ctx, dm,
            )
        }
        .unwrap();
    }
    before - g.player(A).unwrap().mana_pool.total()
}

fn cast(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let stable = g.object(id).unwrap().stable_id;
    g.player_mut(A)
        .unwrap()
        .mana_pool
        .add(ManaSymbol::Colorless, 2);
    assert!(cast_action(&g, id, &CastingMethod::FaceDown).is_none());
    g.player_mut(A)
        .unwrap()
        .mana_pool
        .add(ManaSymbol::Colorless, 1);
    assert_eq!(spend(&mut g, id, CastingMethod::FaceDown), 3);
    let spell = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.stack.last().unwrap().object_id, spell);
    assert!(g.is_face_down(spell));
    form(&g, spell);
    assert!(!g.physical_card_viewable_by(spell, B));
    resolve_stack_entry_with(&mut g, &mut First)
        .unwrap()
        .expect_complete();
    let perm = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(perm).unwrap().zone, Zone::Battlefield);
    assert!(g.is_face_down(perm));
    if c.scenario != "cast" {
        let method = match c.scenario.as_str() {
            "morph" => Method::TurnFaceUpAbility,
            "disguise" => Method::DisguiseAbility,
            "megamorph" => Method::MegamorphAbility,
            _ => Method::PrintedManaCost,
        };
        if c.scenario == "mega_printed" {
            g.set_manifested(perm);
        }
        assert_eq!(g.counter_count(perm, CounterType::PlusOnePlusOne), 0);
        g.turn.priority_player = Some(A);
        for color in [
            ManaSymbol::White,
            ManaSymbol::Blue,
            ManaSymbol::Black,
            ManaSymbol::Red,
            ManaSymbol::Green,
        ] {
            g.player_mut(A).unwrap().mana_pool.add(color, 10);
        }
        perform(
            SpecialAction::TurnFaceUp {
                permanent_id: perm,
                method,
            },
            &mut g,
            A,
            &mut First,
        )
        .unwrap();
        assert!(!g.is_face_down(perm));
        assert!(g.stack.is_empty());
        // These two cards modify the turn-face-up action itself. Ordinary
        // "when turned face up" triggers have not resolved at this point.
        let counters = match c.name.as_str() {
            "Bubble Smuggler" => 4,
            "Hooded Hydra" => 5,
            _ => u32::from(c.scenario == "megamorph"),
        };
        assert_eq!(g.counter_count(perm, CounterType::PlusOnePlusOne), counters);
    }
}
fn permission(c: &Case) {
    for disguise in [false, true] {
        let mut g = game();
        let id = hidden(&mut g, &sample(disguise), Zone::Battlefield);
        let key = c.scenario.as_str();
        if key == "alternate_cloak" || c.comment.contains("a cloaked creature") {
            g.set_cloaked(id);
        } else if !matches!(key, "lost" | "split_second") {
            g.set_manifested(id);
        }
        if key == "split_second" {
            let spell = g.create_object_from_definition(&c.def, B, Zone::Stack);
            g.push_to_stack(StackEntry::new(spell, B));
        }
        let method = if key.starts_with("printed") {
            Method::PrintedManaCost
        } else if disguise {
            Method::DisguiseAbility
        } else {
            Method::TurnFaceUpAbility
        };
        let action = SpecialAction::TurnFaceUp {
            permanent_id: id,
            method,
        };
        assert!(can_perform(&action, &g, A, &mut First).is_err());
        g.player_mut(A).unwrap().mana_pool.add(ManaSymbol::Red, 5);
        assert!(can_perform(&action, &g, A, &mut First).is_ok());
        if matches!(key, "printed_lost" | "lost") {
            ApplyContinuousEffect::new(
                EffectTarget::Specific(id),
                Modification::RemoveAllAbilities,
                Until::Forever,
            )
            .execute(&mut g, &mut EffectContext::new_default(id, A))
            .unwrap();
            g.refresh_continuous_state().unwrap();
        }
        if key == "lost" {
            assert!(can_perform(&action, &g, A, &mut First).is_err());
            assert!(g.is_face_down(id));
        } else {
            perform(action, &mut g, A, &mut First).unwrap();
            assert!(!g.is_face_down(id));
            assert_eq!(
                g.players[0].mana_pool.total(),
                if key.starts_with("printed") { 1 } else { 4 }
            );
            assert_eq!(g.stack.len(), usize::from(key == "split_second"));
        }
    }
}
fn visibility(c: &Case) {
    for zone in [Zone::Battlefield, Zone::Stack] {
        let mut g = game();
        let id = hidden(&mut g, &c.def, zone);
        let stable = g.object(id).unwrap().stable_id;
        if zone == Zone::Stack {
            g.push_to_stack(StackEntry::new(id, A));
        }
        assert!(g.physical_card_viewable_by(id, A));
        assert!(!g.physical_card_viewable_by(id, B));
        assert!(!reveal(&g, id));
        if c.scenario != "privacy" {
            for dest in [Zone::Hand, Zone::Graveyard] {
                let mut moved = g.clone();
                moved.move_object_by_effect(id, dest).unwrap();
                assert!(moved.public_card_reveals().any(|r| r.stable_id == stable));
            }
            let mut left = g.clone();
            assert!(left.leave_game(A).unwrap());
            assert!(left.public_card_reveals().any(|r| r.stable_id == stable));
            g.player_mut(B).unwrap().has_won = true;
            ironsmith::game_loop::advance_priority(&mut g, &mut TriggerQueue::new()).unwrap();
            assert!(g.public_card_reveals().any(|r| r.stable_id == stable));
        }
    }
}
fn no_entry(d: &CardDefinition) {
    let mut g = game();
    let watch = CardDefinitionBuilder::new(CardId::new(), "Observer")
        .card_types(vec![CardType::Enchantment])
        .with_trigger(
            Trigger::enters_battlefield(ObjectFilter::creature(), None),
            vec![],
        )
        .build();
    let observer = g.create_object_from_definition(&watch, A, Zone::Battlefield);
    let id = hidden(&mut g, d, Zone::Battlefield);
    assert!(g.set_face_up(id).unwrap());
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    assert!(!q.entries.iter().any(|e| e.source == observer));
    let card = g.create_object_from_definition(&sample(false), A, Zone::Hand);
    g.move_object_by_effect(card, Zone::Battlefield).unwrap();
    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    assert!(q.entries.iter().any(|e| e.source == observer));
}
fn identity(d: &CardDefinition) {
    let mut g = game();
    let id = hidden(&mut g, d, Zone::Battlefield);
    let stable = g.object(id).unwrap().stable_id;
    let equipment = CardDefinitionBuilder::new(CardId::new(), "Sword")
        .card_types(vec![CardType::Artifact])
        .subtypes(vec![Subtype::Equipment])
        .build();
    let eq = g.create_object_from_definition(&equipment, A, Zone::Battlefield);
    assert!(g.attach_object_to_target(eq, AttachmentTarget::Object(id)));
    let growth = ironsmith_compiler_runtime::compile_to_runtime_definition(
        "Giant Growth",
        "Mana cost: {G}\nType: Instant\nTarget creature gets +3/+3 until end of turn.",
        false,
    )
    .unwrap();
    let spell = g.create_object_from_definition(&growth, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(spell, A).with_targets(vec![Target::Object(id)]));
    // Track a counter unaffected by turn-face-up replacement effects.
    g.add_counters(id, CounterType::Charge, 1);
    assert!(g.set_face_up(id).unwrap());
    assert_eq!(g.object(id).unwrap().stable_id, stable);
    assert_eq!(g.counter_count(id, CounterType::Charge), 1);
    assert_eq!(
        g.object(eq).unwrap().attached_to,
        Some(AttachmentTarget::Object(id))
    );
    assert_eq!(g.stack.last().unwrap().targets, [Target::Object(id)]);
}
fn names(d: &CardDefinition) {
    let mut g = game();
    let x = hidden(&mut g, d, Zone::Battlefield);
    let y = hidden(&mut g, d, Zone::Battlefield);
    assert!(g.current_subtypes(x).unwrap().is_empty());
    assert!(g.current_subtypes(y).unwrap().is_empty());
    // Echoing Decay must not affect the other nameless creature.
    let spell=ironsmith_compiler_runtime::compile_to_runtime_definition("Echoing Decay","Mana cost: {1}{B}\nType: Instant\nTarget creature and all other creatures with the same name as that creature get -2/-2 until end of turn.",false).unwrap();
    let id = g.create_object_from_definition(&spell, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A).with_targets(vec![Target::Object(x)]));
    resolve_stack_entry_with(&mut g, &mut First)
        .unwrap()
        .expect_complete();
    assert_eq!(g.calculated_power(x), Some(0));
    assert_eq!(g.calculated_power(y), Some(2));
}
pub(super) fn run(c: &Case) {
    let fallback = sample(false);
    let subject = if c.def.card.card_types.contains(&CardType::Creature) {
        &c.def
    } else {
        &fallback
    };
    let mut g = game();
    match c.scenario.as_str() {
        "no_entry" => no_entry(subject),
        "tap" => {
            for tapped in [true, false] {
                let id = g.create_object_from_definition(subject, A, Zone::Battlefield);
                if tapped {
                    g.tap(id);
                }
                assert!(g.set_face_down(id));
                assert_eq!(g.is_tapped(id), tapped);
                assert!(g.set_face_up(id).unwrap());
                assert_eq!(g.is_tapped(id), tapped);
            }
        }
        "identity" => identity(subject),
        "privacy" | "reveal_stack" | "reveal" => visibility(c),
        "nameless" => names(subject),
        "instant" => {
            for kind in [CardType::Instant, CardType::Sorcery] {
                let card = CardDefinitionBuilder::new(CardId::new(), "Test spell")
                    .card_types(vec![kind])
                    .build();
                let id = hidden(&mut g, &card, Zone::Battlefield);
                g.set_manifested(id);
                assert!(!reveal(&g, id));
                assert!(!g.set_face_up(id).unwrap());
                assert!(g.is_face_down(id) && g.battlefield.contains(&id) && reveal(&g, id));
            }
        }
        "form" => {
            let id = hidden(&mut g, &c.def, Zone::Battlefield);
            g.set_manifested(id);
            form(&g, id);
            assert!(g.current_abilities(id).unwrap().is_empty());
        }
        "dread" | "dread_short" | "dread_event" => dread(c),
        "alternate" | "alternate_cloak" | "lost" | "printed_lost" | "printed" | "split_second" => {
            permission(c)
        }
        "cast" | "morph" | "disguise" | "megamorph" | "mega_printed" => cast(c),
        _ => unreachable!(),
    }
}
