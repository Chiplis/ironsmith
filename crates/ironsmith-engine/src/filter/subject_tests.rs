use super::*;
use crate::card::{CardBuilder, PowerToughness, PtValue};
use crate::ids::CardId;
use crate::mana::{ManaCost, ManaSymbol};

fn fixture() -> (GameState, ObjectId, ObjectId, PlayerId) {
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    let alice = PlayerId::from_index(0);
    let card = CardBuilder::new(CardId::new(), "Subject fixture")
        .card_types(vec![CardType::Creature])
        .subtypes(vec![Subtype::Elf])
        .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Green]]))
        .power_toughness(PowerToughness::fixed(2, 3))
        .build();
    let source = game.create_object_from_card(&card, alice, Zone::Battlefield);
    let candidate = game.create_object_from_card(&card, alice, Zone::Battlefield);
    (game, source, candidate, alice)
}

#[test]
fn shared_subject_preserves_captured_characteristics_and_nested_current_state() {
    let (mut game, source, candidate, alice) = fixture();
    let snapshot = ObjectSnapshot::from_object(game.object(candidate).unwrap(), &game);
    {
        let object = game.object_mut(candidate).unwrap();
        object.card_types = vec![CardType::Artifact].into();
        object.subtypes = vec![Subtype::Equipment].into();
        object.color_override = Some(ColorSet::RED);
        object.base_power = Some(PtValue::Fixed(5));
    }
    game.tap(candidate);
    let ctx = FilterContext::new(alice).with_source(source);
    let retained = ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
        card_types: vec![CardType::Creature],
        subtypes: vec![Subtype::Elf],
        colors: Some(ColorSet::GREEN),
        power: Some(Comparison::Equal(2)),
        untapped: true,
        ..Default::default()
    });
    assert!(retained.matches_snapshot(&snapshot, &ctx, &game));
    assert!(!retained.matches(game.object(candidate).unwrap(), &ctx, &game));
    let current = ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
        card_types: vec![CardType::Artifact],
        colors: Some(ColorSet::RED),
        tapped: true,
        match_current_state: true,
        ..Default::default()
    });
    // Redirection must work inside a union, not just at the outer entry point.
    let union = ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
        any_of: vec![current],
        ..Default::default()
    });
    assert!(union.matches_snapshot(&snapshot, &ctx, &game));
    game.move_object_by_effect(candidate, Zone::Graveyard);
    assert!(!union.matches_snapshot(&snapshot, &ctx, &game));
    assert!(retained.matches_snapshot(&snapshot, &ctx, &game));
}

#[test]
fn shared_subject_keeps_live_only_predicate_policy() {
    let (game, source, candidate, alice) = fixture();
    let snapshot = ObjectSnapshot::from_object(game.object(candidate).unwrap(), &game);
    let ctx = FilterContext::new(alice).with_source(source);
    // These are existing differences, not changes to rule support in this refactor.
    // `modified` is no longer live-only: CR 700.9/603.10 death triggers read
    // a last-known subject's counters and attachments.
    // `blocking` is no longer live-only either: a snapshot reads the
    // retained blocking state (last-known information, CR 506.5/608.2h), so a
    // non-blocking candidate fails both routes.
    let blocking = ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
        blocking: true,
        ..Default::default()
    });
    assert!(!blocking.matches(game.object(candidate).unwrap(), &ctx, &game));
    assert!(!blocking.matches_snapshot(&snapshot, &ctx, &game));
    let filters = [
        ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
            drawn_this_turn: true,
            ..Default::default()
        }),
        ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
            surveilled_this_turn: true,
            ..Default::default()
        }),
        ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
            dealt_damage_this_turn: true,
            ..Default::default()
        }),
    ];
    for filter in filters {
        assert!(
            !filter.matches(game.object(candidate).unwrap(), &ctx, &game),
            "{filter:?}"
        );
        assert!(
            filter.matches_snapshot(&snapshot, &ctx, &game),
            "{filter:?}"
        );
    }
    // `entered_graveyard_this_turn` is no longer live-only: a retained subject
    // needs its exact graveyard-incarnation receipt (see
    // `graveyard_snapshot_history_tests`), so a battlefield snapshot fails both.
    let graveyard_history = ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
        entered_graveyard_this_turn: true,
        ..Default::default()
    });
    assert!(!graveyard_history.matches(game.object(candidate).unwrap(), &ctx, &game));
    assert!(!graveyard_history.matches_snapshot(&snapshot, &ctx, &game));
    let union = ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
        type_or_subtype_union: true,
        card_types: vec![CardType::Artifact],
        subtypes: vec![Subtype::Elf],
        ..Default::default()
    });
    assert!(union.matches(game.object(candidate).unwrap(), &ctx, &game));
    assert!(union.matches_snapshot(&snapshot, &ctx, &game));
}

#[test]
fn shared_subject_retains_snapshot_cast_order_without_a_live_stack_entry() {
    let (mut game, source, candidate, alice) = fixture();
    let spell = game.move_object_by_effect(candidate, Zone::Stack).unwrap();
    let mut snapshot = ObjectSnapshot::from_object(game.object(spell).unwrap(), &game);
    snapshot.cast_order_this_turn = Some(1);
    let mut ctx = FilterContext::new(alice).with_source(source);
    ctx.caster = Some(alice);
    let filter = ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
        zone: Some(Zone::Stack),
        stack_kind: Some(StackObjectKind::Spell),
        cast_this_turn: true,
        ..Default::default()
    });
    assert!(filter.matches_snapshot(&snapshot, &ctx, &game));
    assert!(!filter.matches(game.object(spell).unwrap(), &ctx, &game));
    snapshot.cast_order_this_turn = None;
    assert!(!filter.matches_snapshot(&snapshot, &ctx, &game));
}

#[test]
fn shared_subject_other_retains_stable_identity_after_zone_change() {
    let (mut game, _, candidate, alice) = fixture();
    let snapshot = ObjectSnapshot::from_object(game.object(candidate).unwrap(), &game);
    let new_id = game
        .move_object_by_effect(candidate, Zone::Graveyard)
        .unwrap();
    let ctx = FilterContext::new(alice).with_source(new_id);
    let other = ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
        other: true,
        ..Default::default()
    });
    assert!(!other.matches_snapshot(&snapshot, &ctx, &game));
    assert!(!other.matches(game.object(new_id).unwrap(), &ctx, &game));
}

#[test]
fn prospective_spell_can_match_its_cast_origin_before_entering_the_stack() {
    let (mut game, source, candidate, alice) = fixture();
    let candidate = game
        .move_object_by_effect(candidate, Zone::Graveyard)
        .unwrap();
    let filter = ObjectFilter::spell().in_zone(Zone::Graveyard);
    let context = FilterContext::new(alice)
        .with_source(source)
        .with_caster(Some(alice));
    assert!(
        !filter.matches(game.object(candidate).unwrap(), &context, &game),
        "an ordinary graveyard card is not a spell"
    );
    let context = context.with_prospective_cast(candidate);
    assert!(
        filter.matches(game.object(candidate).unwrap(), &context, &game),
        "cost preview explicitly identifies the proposed spell"
    );
    assert!(
        !ObjectFilter::spell().in_zone(Zone::Exile).matches(
            game.object(candidate).unwrap(),
            &context,
            &game
        ),
        "the original zone constraint still applies"
    );
}


#[test]
fn group_member_snapshot_filter_keeps_exact_departed_source_relation() {
    let (mut game,source,member,player)=fixture();
    let card=CardBuilder::new(CardId::new(),"Unrelated group candidate")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(1,1)).build();
    let outsider=game.create_object_from_card(&card,player,Zone::Battlefield);
    game.link_object_group(Some(source),&[member],true);
    let mut filter=ObjectFilter::creature();
    filter.group_member_of=Some(Box::new(ChooseSpec::Source));
    let ctx=FilterContext::new(player).with_source(source);
    assert!(filter.matches(game.object(member).unwrap(),&ctx,&game));
    assert!(!filter.matches(game.object(outsider).unwrap(),&ctx,&game));
    assert!(!filter.matches(game.object(source).unwrap(),&ctx,&game));
    let retained=ObjectSnapshot::from_object_with_calculated_characteristics(game.object(member).unwrap(),&game);
    let unrelated=ObjectSnapshot::from_object_with_calculated_characteristics(game.object(outsider).unwrap(),&game);
    game.move_object_by_effect(source,Zone::Graveyard).unwrap();
    assert!(filter.matches_snapshot(&retained,&ctx,&game));
    assert!(!filter.matches_snapshot(&unrelated,&ctx,&game));
}
