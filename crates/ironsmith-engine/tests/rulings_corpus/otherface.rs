//! Distinguish a spell with an Adventure from an Adventure spell and test
//! the cast permissions and characteristics of linked faces.
use super::*;
use ironsmith::{
    CastingMethod, ChooseSpec, DecisionMaker, Effect, EffectContext, LegalAction, ManaCost,
    ManaSymbol, ObjectFilter, PlayerFilter, PriorityLoopState, PriorityResponse, StackEntry,
    Subtype, TriggerQueue, Value,
    card::LinkedFaceLayout,
    check_triggers, compute_legal_actions,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    decisions::context::{BooleanContext, SelectOptionsContext},
    effects::{MoveToZoneEffect, TransformEffect, resolve_value},
    events::SpellCastEvent,
    execute_effect,
    game_loop::{
        apply_decision_context_with_dm, apply_priority_response_with_dm, resolve_stack_entry,
    },
    grant::Grantable,
    triggers::TriggerEvent,
};
use std::sync::OnceLock;

fn pair(layout: LinkedFaceLayout, a: CardType, b: CardType) -> [CardDefinition; 2] {
    let make = |name: &str, ty, n| {
        CardDefinitionBuilder::new(CardId::new(), name)
            .card_types(vec![ty])
            .mana_cost(ManaCost::from_generic(n))
            .build()
    };
    let mut x = make("First", a, 2);
    let mut y = make("Second", b, 5);
    x.card.other_face = Some(y.card.id);
    y.card.other_face = Some(x.card.id);
    x.card.other_face_name = Some(y.card.name.clone());
    y.card.other_face_name = Some(x.card.name.clone());
    x.card.linked_face_layout = layout;
    y.card.linked_face_layout = layout;
    [x, y]
}
fn adventure(g: &mut GameState, faces: &[CardDefinition]) {
    static OBSERVER: OnceLock<CardDefinition> = OnceLock::new();
    // Use authored text so a subtype filter cannot be mistaken for the
    // relative clause "has an Adventure" by the fixture.
    let def = OBSERVER.get_or_init(|| {
        ironsmith_compiler_runtime::compile_to_runtime_definition(
            "Adventure witness",
            "Type: Enchantment\nWhenever you cast a spell that has an Adventure, you gain 1 life.",
            false,
        )
        .unwrap()
    });
    let src = g.create_object_from_definition(def, A, Zone::Battlefield);
    let check = |g: &mut GameState, d: &CardDefinition, alternate: bool| {
        let id = g.create_object_from_definition(d, A, Zone::Stack);
        let mut entry = StackEntry::new(id, A);
        if alternate {
            g.object_mut(id).unwrap().apply_definition_face(&faces[1]);
            entry = entry.with_casting_method(CastingMethod::SplitOtherHalf);
            assert!(
                g.current_characteristics(id)
                    .unwrap()
                    .subtypes
                    .contains(&Subtype::Adventure)
            );
        }
        g.push_to_stack(entry);
        let e = TriggerEvent::new(
            SpellCastEvent::from_completed_cast(id, A, Zone::Hand, g),
            Default::default(),
        );
        check_triggers(g, &e)
            .into_iter()
            .filter(|t| t.source == src)
            .count()
    };
    let plain = CardDefinitionBuilder::new(CardId::new(), "Plain spell")
        .card_types(vec![CardType::Sorcery])
        .build();
    assert_eq!(check(g, &plain, false), 0, "plain sorcery");
    if !faces[0].card.card_types.contains(&CardType::Land) {
        assert_eq!(
            check(g, &faces[0], false),
            1,
            "front spell has an Adventure"
        );
    }
    assert_eq!(
        check(g, &faces[0], true),
        0,
        "the Adventure is not a spell that has an Adventure"
    );
}

fn grave(g: &mut GameState, c: &Case, faces: &[CardDefinition], k: &str) {
    let src = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let ctx = EffectContext::new_default(src, A);
    let count = |g: &GameState| {
        resolve_value(g, &Value::CardTypesInGraveyard(PlayerFilter::You), &ctx).unwrap()
    };
    let active = |g: &GameState| {
        ironsmith::condition_eval::evaluate_condition_resolution(
            g,
            &ironsmith::ConditionExpr::PlayerHasCardTypesInGraveyardOrMore {
                player: PlayerFilter::You,
                count: 4,
            },
            &ctx,
        )
        .unwrap()
    };
    let id = g.create_object_from_definition(&faces[0], A, Zone::Graveyard);
    if k == "delirium" {
        let types = &faces[0].card.card_types;
        assert_eq!(count(g), types.len() as i32);
        let mut n = types.len();
        for t in [
            CardType::Instant,
            CardType::Sorcery,
            CardType::Artifact,
            CardType::Land,
        ] {
            if types.contains(&t) {
                continue;
            }
            let d = CardDefinitionBuilder::new(CardId::new(), "Type control")
                .card_types(vec![t])
                .build();
            g.create_object_from_definition(&d, A, Zone::Graveyard);
            n += 1;
            assert_eq!(count(g), n as i32);
            assert_eq!(active(g), n >= 4);
            if n == 4 {
                break;
            }
        }
    } else {
        let expected = if k == "split-value" { 7 } else { 2 };
        assert_eq!(
            resolve_value(
                g,
                &Value::ManaValueOf(Box::new(ChooseSpec::SpecificObject(id))),
                &ctx
            )
            .unwrap(),
            expected
        );
        assert_eq!(
            ironsmith::UnifiedObjectSnapshot::from_object_id(g, id)
                .unwrap()
                .mana_value(),
            expected as u32
        );
    }
}
fn permanent(g: &mut GameState, c: &Case) {
    let (a, b) = (&c.faces[0], &c.faces[1]);
    let check = |g: &GameState, id, d: &CardDefinition| {
        assert_eq!(g.current_name(id).as_deref(), Some(d.card.name.as_str()));
        assert_eq!(
            g.current_card_types(id).unwrap().as_slice(),
            d.card.card_types.as_slice()
        );
    };
    for z in [
        Zone::Graveyard,
        Zone::Library,
        Zone::Hand,
        Zone::Exile,
        Zone::Stack,
    ] {
        let id = g.create_object_from_definition(a, A, z);
        if z == Zone::Stack {
            g.push_to_stack(StackEntry::new(id, A));
        }
        check(g, id, a);
    }
    if !a
        .card
        .card_types
        .iter()
        .any(|t| matches!(t, CardType::Instant | CardType::Sorcery))
    {
        let id = g.create_object_from_definition(a, A, Zone::Battlefield);
        check(g, id, a);
        g.push_to_stack(StackEntry::ability(
            id,
            A,
            vec![Effect::new(TransformEffect::source())],
        ));
        resolve_stack_entry(g).unwrap();
        check(g, id, b);
    }
    if c.scenario == "transform" {
        let src = creature(g, "Entry source", 1, 1);
        let id = g.create_object_from_definition(a, A, Zone::Exile);
        let stable = g.object(id).unwrap().stable_id;
        let e = MoveToZoneEffect::new(ChooseSpec::SpecificObject(id), Zone::Battlefield, false)
            .transformed();
        g.push_to_stack(StackEntry::ability(src, A, vec![Effect::new(e)]));
        resolve_stack_entry(g).unwrap();
        let arrived = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(g.object(arrived).unwrap().zone, Zone::Battlefield);
        check(g, arrived, b);
    }
}
fn fund(g: &mut GameState, d: &CardDefinition) {
    for pip in d.card.mana_cost.as_ref().unwrap().pips() {
        let pool = &mut g.player_mut(A).unwrap().mana_pool;
        match pip[0] {
            ManaSymbol::Generic(n) => pool.add(ManaSymbol::Colorless, n as u32),
            ManaSymbol::X => pool.add(ManaSymbol::Colorless, 1),
            s => pool.add(s, 1),
        }
    }
}
fn offered(g: &GameState, id: ObjectId, right: bool) -> Option<LegalAction> {
    compute_legal_actions(g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method,..} if *spell_id==id &&
        matches!(casting_method.origin_method(),CastingMethod::SplitOtherHalf|CastingMethod::SplitOtherHalfPlayFrom{..})==right))
}

fn cast(g: &mut GameState, a: LegalAction) {
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let dm = &mut First;
    let mut p = apply_priority_response_with_dm(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(a),
        dm,
    )
    .unwrap();
    for _ in 0..28 {
        if state.pending_cast.is_none() && state.pending_method_selection.is_none() {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = p else {
            panic!("interrupted proposal")
        };
        // An X prompt can have an unbounded maximum. Choose the value
        // budgeted by fund() rather than maximizing the payment.
        p = if matches!(&ctx, ironsmith::decisions::context::DecisionContext::Number(n) if n.is_x_value) {
            apply_priority_response_with_dm(g, &mut q, &mut state, &PriorityResponse::XValue(1), dm)
        } else {
            apply_decision_context_with_dm(g, &mut q, &mut state, &ctx, dm)
        }.unwrap();
    }
    assert!(state.pending_cast.is_none() && state.pending_method_selection.is_none());
    assert_eq!(g.stack.len(), 1);
}
fn grant(g: &mut GameState, zone: Zone, src: ObjectId, filter: ObjectFilter) {
    g.effect_store
        .grant_registry
        .grant_to_filter_until_end_of_turn(
            filter,
            zone,
            A,
            Grantable::play_from(),
            src,
            g.turn.turn_number,
        );
}

#[derive(Default)]
struct Fuse(Vec<String>);
impl DecisionMaker for Fuse {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        true
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        self.0.extend(
            c.options
                .iter()
                .filter(|o| o.legal)
                .map(|o| o.description.to_string()),
        );
        if let Some(o) = c.options.iter().find(|o| {
            o.legal
                && (o.description.to_lowercase().contains("fuse") || o.description.contains(" // "))
        }) {
            vec![o.index]
        } else {
            c.options
                .iter()
                .filter(|o| o.legal)
                .take(c.min)
                .map(|o| o.index)
                .collect()
        }
    }
}
fn check_half(g: &GameState, id: ObjectId, d: &CardDefinition, expected_x: u32) {
    assert_eq!(g.current_name(id).as_deref(), Some(d.card.name.as_str()));
    assert_eq!(g.current_colors(id), Some(d.card.colors()));
    assert_eq!(
        g.current_card_types(id).unwrap().as_slice(),
        d.card.card_types.as_slice()
    );
    let cost = d.card.mana_cost.as_ref().unwrap();
    assert_eq!(
        ironsmith::UnifiedObjectSnapshot::from_object_id(g, id)
            .unwrap()
            .mana_value(),
        cost.mana_value_with_x(expected_x)
    );
}
fn permissions(g: &mut GameState, c: &Case, k: &str) {
    let (a, b) = (&c.faces[0], &c.faces[1]);
    if k == "half" {
        for (d, other) in [(a, b), (b, a)] {
            let id = g.create_object_from_definition(d, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(id, A));
            check_half(g, id, d, 0);
            assert!(!g.object(id).unwrap().has_name(&other.card.name));
        }
        return;
    }
    let src = creature(g, "Permission source", 3, 3);
    let d = CardDefinitionBuilder::new(CardId::new(), "Donor")
        .card_types(vec![CardType::Artifact, CardType::Creature])
        .mana_cost(ManaCost::from_generic(1))
        .power_toughness(PowerToughness::fixed(1, 1))
        .build();
    for p in [A, B] {
        for z in [Zone::Battlefield, Zone::Graveyard] {
            g.create_object_from_definition(&d, p, z);
        }
        for _ in 0..5 {
            g.create_object_from_definition(&d, p, Zone::Library);
        }
        let land = CardDefinitionBuilder::new(CardId::new(), "Nonbasic")
            .card_types(vec![CardType::Land])
            .build();
        g.create_object_from_definition(&land, p, Zone::Battlefield);
    }
    if k == "fuse" {
        // Wear // Tear needs an enchantment as well as an artifact.
        let enchantment = CardDefinitionBuilder::new(CardId::new(), "Enchantment")
            .card_types(vec![CardType::Enchantment])
            .build();
        g.create_object_from_definition(&enchantment, B, Zone::Battlefield);
        let id = g.create_object_from_definition(a, A, Zone::Hand);
        let stable = g.object(id).unwrap().stable_id;
        assert!(offered(g, id, false).is_none());
        if c.id == 1625 {
            // Targetless Alive // Well is a clean paid-cast control.
            let mut paid = g.clone();
            fund(&mut paid, a);
            fund(&mut paid, b);
            assert!(compute_legal_actions(&paid, A).unwrap().iter().any(|action|
                matches!(action, LegalAction::CastSpell {spell_id, casting_method: CastingMethod::Fuse, ..} if *spell_id == id)
            ), "ordinary paid fuse cast missing");
            // Alive costs four, Well one. The free fused spell must satisfy
            // the cap as a whole and can only be cast from the hand.
            for (zone, cap, expected) in [
                (Zone::Hand, 5, CastingMethod::Fuse),
                (Zone::Hand, 4, CastingMethod::Normal),
                (Zone::Hand, 1, CastingMethod::SplitOtherHalf),
                (Zone::Exile, 5, CastingMethod::PlayFrom {
                    source: src, zone: Zone::Exile, use_alternative: None,
                }),
            ] {
                let mut probe = g.clone();
                if zone == Zone::Exile {
                    probe.move_object_by_effect(id, zone).unwrap();
                }
                let offer = Effect::may_cast_matching_spell_without_paying_mana_cost(
                    PlayerFilter::You,
                    ObjectFilter::nonland().with_mana_value(ironsmith::Comparison::LessThanOrEqual(cap)),
                    zone,
                );
                let mut dm = Fuse::default();
                execute_effect(&mut probe, &offer, &mut EffectContext::new(src, A, &mut dm)).unwrap();
                let cast = probe.stack.last().expect("eligible split spell");
                assert_eq!(cast.casting_method.origin_method(), &expected, "zone {zone:?}, cap {cap}, options {:?}", dm.0);
                assert_eq!(probe.object(cast.object_id).unwrap().stable_id, stable);
            }
        }
        let offer = Effect::may_cast_matching_spell_without_paying_mana_cost(
            PlayerFilter::You,
            ObjectFilter::nonland(),
            Zone::Hand,
        );
        let mut dm = Fuse::default();
        execute_effect(g, &offer, &mut EffectContext::new(src, A, &mut dm)).unwrap();
        let entry = g.stack.last().expect("free fuse cast");
        let obj = g.object(entry.object_id).unwrap();
        assert_eq!(obj.stable_id, stable);
        assert_eq!(obj.mana_spent_to_cast.total(), 0);
        assert!(
            matches!(entry.casting_method.origin_method(), CastingMethod::Fuse),
            "fuse must be offered from hand, choices were {:?}",
            dm.0
        );
        assert!(obj.has_name(&a.card.name) && obj.has_name(&b.card.name));
        return;
    }
    if matches!(k, "group" | "choice") {
        for (right, face) in [(false, a), (true, b)] {
            let mut test = g.clone();
            let zone = if k == "choice" {
                Zone::Hand
            } else {
                Zone::Exile
            };
            let id = test.create_object_from_definition(a, A, zone);
            fund(&mut test, face);
            if zone == Zone::Exile {
                assert!(offered(&test, id, right).is_none());
                let mut miss = test.clone();
                grant(
                    &mut miss,
                    zone,
                    src,
                    ObjectFilter::default().with_type(CardType::Land),
                );
                assert!(offered(&miss, id, right).is_none());
                grant(
                    &mut test,
                    zone,
                    src,
                    ObjectFilter::default().with_type(face.card.card_types[0]),
                );
            }
            let action =
                offered(&test, id, right).expect("chosen modal face fits permission and price");
            cast(&mut test, action);
            check_half(&test, test.stack[0].object_id, face, 1);
        }
        return;
    }
    let zone = if k == "grant" {
        Zone::Graveyard
    } else {
        Zone::Hand
    };
    let id = g.create_object_from_definition(a, A, zone);
    let stable = g.object(id).unwrap().stable_id;
    fund(g, a);
    if k != "priority" {
        fund(g, b);
    }
    if k == "grant" {
        assert!(
            offered(g, id, false).is_none(),
            "no front cast without grant"
        );
        grant(g, zone, src, ObjectFilter::default());
        assert!(
            offered(g, id, false).is_some(),
            "graveyard permission includes first half"
        );
        let action = offered(g, id, true).expect("graveyard permission includes aftermath half");
        cast(g, action);
        let spell = g.stack[0].object_id;
        check_half(g, spell, b, 1);
        g.push_to_stack(StackEntry::ability(
            src,
            B,
            vec![Effect::counter(ChooseSpec::SpecificObject(spell))],
        ));
        resolve_stack_entry(g).unwrap();
        let gone = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(g.object(gone).unwrap().zone, Zone::Exile);
    } else {
        let action = offered(g, id, false).expect("first half in hand");
        assert!(
            offered(g, id, true).is_none(),
            "aftermath cannot be cast from hand"
        );
        let grave = if k == "priority" {
            cast(g, action);
            check_half(g, g.stack[0].object_id, a, 1);
            fund(g, b);
            let mut state = PriorityLoopState::new(g.players_in_game());
            let mut q = TriggerQueue::new();
            for p in [A, B] {
                assert_eq!(g.turn.priority_player, Some(p));
                apply_priority_response_with_dm(
                    g,
                    &mut q,
                    &mut state,
                    &PriorityResponse::PriorityAction(LegalAction::PassPriority),
                    &mut First,
                )
                .unwrap();
            }
            assert!(g.stack.is_empty());
            assert_eq!(
                g.turn.priority_player,
                Some(A),
                "active player gets priority"
            );
            g.find_object_by_stable_id(stable).unwrap()
        } else {
            g.move_object_by_effect(id, Zone::Graveyard).unwrap();
            g.find_object_by_stable_id(stable).unwrap()
        };
        assert_eq!(g.object(grave).unwrap().zone, Zone::Graveyard);
        assert!(offered(g, grave, false).is_none());
        assert!(
            offered(g, grave, true).is_some(),
            "aftermath available immediately"
        );
    }
}

pub(super) fn run(c: &Case) {
    use CardType::*;
    let mut g = game();
    let k = c.scenario.strip_prefix("shared:").unwrap_or(&c.scenario);
    let shared;
    let faces = if c.scenario.starts_with("shared:") {
        shared = match k {
            "adventure" => {
                let mut p = pair(LinkedFaceLayout::None, Creature, Sorcery);
                p[1].card.subtypes.push(Subtype::Adventure);
                p
            }
            "split-value" => pair(LinkedFaceLayout::Split, Instant, Sorcery),
            _ => pair(LinkedFaceLayout::TransformLike, Enchantment, Creature),
        };
        &shared[..]
    } else {
        &c.faces[..]
    };
    for d in faces {
        g.register_linked_face_definition(d);
    }
    match k {
        "adventure" | "adventure-land" => adventure(&mut g, faces),
        "delirium" | "split-value" | "dfc-value" => grave(&mut g, c, faces, k),
        "transform" | "zones" => permanent(&mut g, c),
        _ => permissions(&mut g, c, k),
    }
}
