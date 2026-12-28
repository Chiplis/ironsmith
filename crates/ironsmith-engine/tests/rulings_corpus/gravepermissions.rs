//! Resolve the named card's permission, then use real priority actions to pay,
//! cast and counter spells. Follow stable identity across changes of zone.
use super::myriad::{act, fund};
use super::*;
use Zone::{Battlefield as F, Exile as X, Graveyard as G, Hand as H, Library as L};
use ironsmith::{
    AbilityKind, ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, ObjectKind,
    PlayerFilter, StackEntry, StaticAbility, Step, Subtype, Supertype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::SelectOptionsContext,
    effects::{ApplyContinuousEffect, RuntimeModification},
    game_loop::{
        check_and_apply_sbas, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    grant_registry::{GrantSource, PlayFromConstraints},
    ids::StableId,
    object::AttachmentTarget::Object,
    special_actions::{SpecialAction, perform},
};
fn add(g: &mut GameState, d: &CardDefinition, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, A, z)
}
fn named(n: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":n.to_lowercase().replace(' ',"-"),"faces":[n]}))
        .remove(0)
}
fn body() -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .mana_cost(ManaCost::from_generic(2))
        .power_toughness(PowerToughness::fixed(2, 3))
}
fn spell() -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Trial")
        .card_types(vec![CardType::Instant])
        .mana_cost(ManaCost::from_generic(2))
        .with_spell_effect(vec![Effect::gain_life(1)])
}
fn key(g: &GameState, x: ObjectId) -> StableId {
    g.object(x).unwrap().stable_id
}
fn at(g: &GameState, k: StableId, z: Zone) -> ObjectId {
    let id = g.find_object_by_stable_id(k).unwrap();
    assert_eq!(g.object(id).unwrap().zone, z);
    id
}
fn pop(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn drain(g: &mut GameState) -> usize {
    let mut q = TriggerQueue::new();
    check_and_apply_sbas(g, &mut q).unwrap();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    let n = q.entries.len();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    n
}
fn end(g: &mut GameState) {
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::End);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn permit(g: &mut GameState, x: ObjectId) {
    let src = g.new_object_id();
    let z = g.object(x).unwrap().zone;
    g.effect_store.grant_registry.grant_play_from_to_card(
        x,
        z,
        A,
        PlayFromConstraints::default(),
        GrantSource::Effect {
            source_id: src,
            expires_end_of_turn: g.turn.turn_number,
        },
    );
}
fn offer(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
}
fn land(g: &GameState, x: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .contains(&LegalAction::PlayLand { land_id: x })
}
fn cast(g: &mut GameState, x: ObjectId) -> ObjectId {
    let k = key(g, x);
    let a = offer(g, x).expect("permitted and payable spell");
    act(g, A, a, &mut First).unwrap();
    let s = at(g, k, Zone::Stack);
    assert!(g.stack.iter().any(|e| e.object_id == s && !e.is_ability));
    s
}
// Their Number Is Legion has an unrestricted X prompt. Do not let the
// generic decision maker expand the largest representable value.
fn cast_one(g: &mut GameState, x: ObjectId) -> ObjectId {
    use ironsmith::{
        PriorityLoopState, PriorityResponse,
        decision::GameProgress,
        decisions::context::DecisionContext,
        game_loop::{
            apply_decision_context_with_dm as answer, apply_priority_response_with_dm as respond,
        },
    };
    let k = key(g, x);
    let a = offer(g, x).expect("normal graveyard permission");
    let mut q = TriggerQueue::new();
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut p = respond(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(a),
        &mut First,
    )
    .unwrap();
    for _ in 0..20 {
        if state.pending_cast.is_none() && state.pending_method_selection.is_none() {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = p else {
            panic!("cast stalled")
        };
        p = if matches!(&ctx,DecisionContext::Number(n) if n.is_x_value) {
            respond(
                g,
                &mut q,
                &mut state,
                &PriorityResponse::XValue(1),
                &mut First,
            )
        } else {
            answer(g, &mut q, &mut state, &ctx, &mut First)
        }
        .unwrap();
    }
    assert!(state.pending_cast.is_none() && state.pending_method_selection.is_none());
    let s = at(g, k, Zone::Stack);
    assert_eq!(g.object(s).unwrap().x_value, Some(1));
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    s
}
fn timing(g: &GameState, x: ObjectId) {
    assert!(offer(g, x).is_some(), "main phase with permission");
    let mut other = g.clone();
    other.turn.phase = Phase::Combat;
    other.turn.step = Some(Step::DeclareAttackers);
    assert!(offer(&other, x).is_none(), "sorcery timing");
    let mut busy = g.clone();
    let s = busy.new_object_id();
    busy.push_to_stack(StackEntry::ability(s, A, vec![Effect::gain_life(1)]));
    assert!(offer(&busy, x).is_none(), "stack occupied");
}
fn ability(
    g: &mut GameState,
    d: &CardDefinition,
    s: ObjectId,
    trigger: bool,
    i: usize,
    t: Option<ObjectId>,
) {
    let effects = d
        .abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Triggered(t) if trigger => Some(t.effects.clone()),
            AbilityKind::Activated(t) if !trigger => Some(t.effects.clone()),
            _ => None,
        })
        .nth(i)
        .unwrap();
    g.push_to_stack(
        StackEntry::ability(s, A, effects)
            .with_targets(t.into_iter().map(Target::Object).collect()),
    );
    pop(g);
}
fn counter(g: &mut GameState, x: ObjectId) {
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        src,
        B,
        vec![Effect::counter(ChooseSpec::SpecificObject(x))],
    ));
    pop(g);
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn copy_as(g: &mut GameState, id: ObjectId, other: ObjectId) {
    let e = Effect::new(ApplyContinuousEffect::new_runtime(
        EffectTarget::Specific(id),
        RuntimeModification::CopyOf {
            source: ChooseSpec::SpecificObject(other),
            preserve_source_abilities: false,
            name_override: None,
            name_override_surface: None,
            add_supertypes: vec![],
            copy_exception_surface: None,
        },
        Until::EndOfTurn,
    ));
    g.push_to_stack(StackEntry::ability(id, A, vec![e]));
    pop(g);
    assert_eq!(g.current_name(id), g.current_name(other));
}
fn mana(g: &mut GameState, d: &CardDefinition) {
    for p in d.card.mana_cost.as_ref().unwrap().pips() {
        let pool = &mut g.player_mut(A).unwrap().mana_pool;
        match p[0] {
            ManaSymbol::Generic(n) => pool.add(ManaSymbol::Colorless, n as u32),
            ManaSymbol::X => {}
            s => pool.add(s, 1),
        }
    }
}
fn setup(c: &Case, g: &mut GameState, t: Option<ObjectId>) -> ObjectId {
    let d = if matches!(c.id, 74013 | 74030 | 34821) {
        c.faces.last().unwrap()
    } else {
        &c.def
    };
    let s = add(g, d, F);
    if matches!(c.id, 59106..=59117) {
        use ironsmith::{
            TriggerEvent,
            events::{DamageEvent, DamageTarget, EventCause},
        };
        let e = TriggerEvent::new_with_provenance(
            DamageEvent::with_cause(
                s,
                DamageTarget::Player(B),
                2,
                true,
                EventCause::combat_damage(s),
            ),
            Default::default(),
        );
        let mut q = TriggerQueue::new();
        q.entries.extend(
            ironsmith::check_triggers(g, &e)
                .into_iter()
                .filter(|t| t.source == s),
        );
        assert_eq!(q.entries.len(), 1);
        put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
        assert_eq!(
            g.stack.last().unwrap().targets,
            vec![Target::Object(t.unwrap())]
        );
        pop(g);
        return s;
    }
    let trigger = matches!(c.id, 30395 | 74013 | 74030);
    let index = match c.id {
        34821 => 1,
        35045 | 39016 | 39018 | 76084 | 76085 => 2,
        _ => 0,
    };
    if (40405..=40410).contains(&c.id) {
        g.move_object_by_effect(s, X).unwrap();
    }
    ability(g, d, s, trigger, index, t);
    s
}
fn grant(c: &Case) {
    let mut g = game();
    let artifact = matches!(c.id, 20635 | 30395 | 59106..=59117);
    let lich = matches!(c.id, 30082..=30086);
    let d = match c.id {
        59106 => named("Darksteel Citadel"),
        47328 => named("Dryad Arbor"),
        35045 => named("Renewed Faith"),
        30082..=30086 => named("Llanowar Elves"),
        39016 | 39018 => body().subtypes(vec![Subtype::Zombie]).build(),
        36613 | 36614 => body().supertypes(vec![Supertype::Legendary]).build(),
        40409 => named("Forest"),
        40410 => spell().overload(ManaCost::from_generic(1)).build(),
        59117 => named("Phyrexian Fleshgorger"),
        _ if artifact => body().card_types(vec![CardType::Artifact]).build(),
        _ => body().build(),
    };
    let x = add(&mut g, &d, G);
    let k = key(&g, x);
    let s = setup(c, &mut g, (artifact || lich).then_some(x));
    if c.id == 59116 {
        g.move_object_by_effect(s, X).unwrap();
    }
    if matches!(c.id, 47328 | 47332) {
        for _ in 0..3 {
            add(&mut g, &named("Forest"), G);
        }
    }
    if matches!(c.id, 59106 | 47328) {
        assert!(!land(&g, x) && offer(&g, x).is_none());
        return;
    }
    if matches!(c.id, 40409 | 76084) {
        let y = if c.id == 40409 {
            x
        } else {
            add(&mut g, &named("Forest"), G)
        };
        assert!(land(&g, y));
        let mut h = g.clone();
        h.player_mut(A).unwrap().lands_played_this_turn = 1;
        assert!(!land(&h, y));
        let mut h = g.clone();
        h.turn.phase = Phase::Ending;
        h.turn.step = Some(Step::End);
        assert!(!land(&h, y));
        perform(
            SpecialAction::PlayLand { card_id: y },
            &mut g,
            A,
            &mut First,
        )
        .unwrap();
        assert_eq!(g.player(A).unwrap().lands_played_this_turn, 1);
        if c.id == 40409 {
            at(&g, k, F);
            return;
        }
    }
    assert!(offer(&g, x).is_none(), "must still pay");
    if matches!(c.id, 40410 | 59117) {
        fund(&mut g, if c.id == 59117 { "1bb" } else { "1" });
        cast(&mut g, x);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        return;
    }
    mana(&mut g, &d);
    if c.id == 35045 {
        assert!(offer(&g, x).is_some());
        assert!(
            !ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .iter()
                .any(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
        );
        return;
    }
    timing(&g, x);
    if c.id == 59110 {
        end(&mut g);
        at(&g, k, G);
        return;
    }
    if matches!(c.id, 10602 | 36613 | 39018) {
        let y = add(&mut g, &d, G);
        assert_eq!(offer(&g, y).is_some(), c.id != 36613, "late arrival");
        if c.id != 36613 {
            cast(&mut g, y);
            return;
        }
    }
    if c.id == 10601 {
        g.move_object_by_effect(s, X).unwrap();
        setup(c, &mut g, None);
    }

    let activated = |g: &GameState| {
        g.current_abilities(s)
            .unwrap()
            .iter()
            .filter(|a| matches!(&a.kind, AbilityKind::Activated(_)))
            .count()
    };
    let before = if lich { activated(&g) } else { 0 };
    if c.id == 30083 {
        end(&mut g);
        at(&g, k, G);
        assert_eq!(activated(&g), before);
        return;
    }
    let id = cast(&mut g, x);
    drain(&mut g);
    if lich {
        assert_eq!(g.stack.len(), 2);
        assert_eq!(g.stack[0].object_id, id);
        assert_eq!(activated(&g), before);
        pop(&mut g);
        assert_eq!(activated(&g), before + 1);
        at(&g, k, Zone::Stack);
    }
    pop(&mut g);
    let z = at(&g, k, F);
    if c.id == 47332 {
        assert_eq!(g.counter_count(z, CounterType::Finality), 1);
    }
    if c.id == 10601 {
        drain(&mut g);
        for _ in 0..g.stack.len() {
            pop(&mut g);
        }
    }
    if matches!(c.id, 59108 | 20635 | 10601) {
        let y = g.move_object_by_effect(z, G).unwrap();
        mana(&mut g, &d);
        if c.id == 10601 {
            cast(&mut g, y);
            pop(&mut g);
            drain(&mut g);
            for _ in 0..g.stack.len() {
                pop(&mut g);
            }
            let z = at(&g, k, F);
            let y = g.move_object_by_effect(z, G).unwrap();
            mana(&mut g, &d);
            assert!(offer(&g, y).is_none());
        } else {
            assert!(offer(&g, y).is_none());
        }
    }
}
fn buyback(c: &Case) {
    struct Select(bool);
    impl DecisionMaker for Select {
        fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
            let mut options = c
                .options
                .iter()
                .filter(|o| o.legal)
                .map(|o| o.index)
                .collect::<Vec<_>>();
            if self.0 {
                options.reverse();
            }
            options.truncate(c.min);
            options
        }
    }
    let mut zones = vec![];
    for reverse in [true, false] {
        let mut g = game();
        setup(c, &mut g, None);
        let d = CardDefinitionBuilder::new(CardId::new(), "Returning loan")
            .card_types(vec![CardType::Instant])
            .mana_cost(ManaCost::new())
            .buyback_mana(ManaCost::from_generic(1))
            .with_spell_effect(vec![Effect::gain_life(1)])
            .build();
        let id = g.create_object_from_definition(&d, A, Zone::Stack);
        let key = g.object(id).unwrap().stable_id;
        let mut paid = ironsmith::OptionalCostsPaid::from_costs(&d.optional_costs);
        paid.pay_times(0, 1);
        g.object_mut(id).unwrap().optional_costs_paid = paid.clone();
        g.push_to_stack(StackEntry::new(id, A).with_optional_costs_paid(paid));
        resolve_stack_entry_with(&mut g, &mut Select(reverse))
            .unwrap()
            .expect_complete();
        let zone = g
            .object(g.find_object_by_stable_id(key).unwrap())
            .unwrap()
            .zone;
        zones.push(zone);
    }
    assert!(zones.contains(&Zone::Hand) && zones.contains(&Zone::Exile));
}
// Resolve actual effects so replacement and trigger processing runs.
fn apply(g: &mut GameState, effect: Effect) {
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(src, A, vec![effect]));
    pop(g);
}
fn replace(c: &Case) {
    if c.id == 40406 {
        return buyback(c);
    }
    for token in [false, true] {
        let mut g = game();
        let d = if c.id == 70 {
            named("Street Wraith")
        } else {
            body().build()
        };
        let x = add(&mut g, &d, F);
        let k = key(&g, x);
        if token {
            g.object_mut(x).unwrap().kind = ObjectKind::Token;
        }
        if c.id == 70 {
            add(&mut g, &c.def, F);
            let y = add(&mut g, &d, F);
            let yk = key(&g, y);
            apply(&mut g, Effect::destroy(ChooseSpec::SpecificObject(y)));
            at(&g, yk, X);
            if !token {
                change(&mut g, x, Modification::RemoveAllAbilities);
            }
        } else {
            setup(c, &mut g, None);
        }
        add(&mut g, &named("Blood Artist"), F);
        apply(&mut g, Effect::destroy(ChooseSpec::SpecificObject(x)));
        let dies = token || c.id == 70;
        at(&g, k, if dies { G } else { X });
        assert_eq!(drain(&mut g), usize::from(dies));
        if token {
            assert!(g.find_object_by_stable_id(k).is_none());
        }
    }
}
fn rivaz(c: &Case) {
    let mut g = game();
    add(&mut g, &c.def, F);
    let d = body().subtypes(vec![Subtype::Dragon]).build();
    let x = add(&mut g, &d, G);
    let k = key(&g, x);
    fund(&mut g, "2");
    timing(&g, x);
    let y = add(&mut g, &body().build(), G);
    assert!(offer(&g, y).is_none());
    let id = cast(&mut g, x);
    drain(&mut g);
    assert_eq!(g.stack.len(), 2);
    pop(&mut g);
    if c.id == 54334 {
        counter(&mut g, id);
        assert_eq!(drain(&mut g), 0);
        at(&g, k, G);
        return;
    }
    pop(&mut g);
    let z = at(&g, k, F);
    if c.id == 54333 {
        change(
            &mut g,
            z,
            Modification::SetCardTypes(vec![CardType::Artifact]),
        );
        assert!(
            !g.current_card_types(z)
                .unwrap()
                .contains(&CardType::Creature)
        );
    }
    g.move_object_by_effect(z, G).unwrap();
    assert_eq!(drain(&mut g), 1);
    pop(&mut g);
    at(&g, k, X);
}
fn native(c: &Case) {
    let mut g = game();
    if matches!(c.id, 46149 | 46150) {
        apply(&mut g, Effect::gain_life(1));
        apply(&mut g, Effect::lose_life(3));
        assert_eq!(g.player(A).unwrap().life, 18);
        assert_eq!(
            g.turn_store
                .turn_history
                .total_life_gained_for_players(&[A]),
            1
        );
    }
    if c.id == 16495 {
        let v = creature(&mut g, "Host", 2, 2);
        let s = add(&mut g, &c.def, F);
        let k = key(&g, s);
        assert!(g.attach_object_to_target(s, Object(v)));
        creature(&mut g, "Other", 2, 2);
        add(&mut g, &body().build(), H);
        g.move_object_by_effect(v, G).unwrap();
        drain(&mut g);
        assert_eq!(g.turn.priority_player, Some(A));
        let x = at(&g, k, G);
        mana(&mut g, &c.def);
        cast(&mut g, x);
        assert_eq!(g.player(A).unwrap().life, 17);
        return;
    }
    let x = add(&mut g, &c.def, G);
    let k = key(&g, x);
    if matches!(c.id, 59521 | 59522) {
        mana(&mut g, &c.def);
        for _ in 0..2 {
            add(&mut g, &body().build(), G);
        }
        let short = offer(&g, x);
        add(&mut g, &body().build(), G);
        if c.id == 59522 {
            let mut h = g.clone();
            let y = h.move_object_by_effect(x, H).unwrap();
            cast(&mut h, y);
            assert_eq!(h.exile.len(), 3);
        }
        cast(&mut g, x);
        assert_eq!(g.exile.len(), 3);
        at(&g, k, Zone::Stack);
        assert!(
            short.is_none(),
            "Skaab Ruinator offered with only two other creature cards: {short:?}"
        );
        return;
    }
    if c.id == 19338 {
        mana(&mut g, &c.def);
        let s = g.create_object_from_definition(&c.def, B, F);
        let y = add(&mut g, &body().build(), F);
        let mut h = g.clone();
        h.move_object_by_effect(y, G).unwrap();
        assert!(offer(&h, x).is_some());
        copy_as(&mut g, y, s);
        g.move_object_by_effect(y, G).unwrap();
        assert!(offer(&g, x).is_none());
        return;
    }
    if c.id == 19534 || c.id == 19536 {
        for sides in [6, 20] {
            let mut h = g.clone();
            let source = h.new_object_id();
            h.force_next_die_roll(6);
            h.push_to_stack(StackEntry::ability(
                source,
                A,
                vec![Effect::roll_die(sides, PlayerFilter::You)],
            ));
            pop(&mut h);
            assert!(offer(&h, x).is_none());
            mana(&mut h, &c.def);
            cast(&mut h, x);
            pop(&mut h);
            at(&h, k, X);
        }
        return;
    }
    if matches!(c.id, 16494 | 8739 | 19535) {
        if c.id == 16494 {
            creature(&mut g, "Host", 2, 2);
        }
        permit(&mut g, x);
        mana(&mut g, &c.def);
        cast(&mut g, x);
        assert_eq!(g.player(A).unwrap().life, 20);
        pop(&mut g);
        at(&g, k, if c.id == 19535 { G } else { F });
        return;
    }
    if c.id == 59803 {
        let l = add(&mut g, &named("Forest"), H);
        g.move_object_by_effect(l, F).unwrap();
        assert_eq!(drain(&mut g), 1);
        pop(&mut g);
    }
    assert!(offer(&g, x).is_none());
    if matches!(c.id, 75974 | 75975) {
        fund(&mut g, "wubrg");
    } else {
        mana(&mut g, &c.def);
    }
    if c.id == 29530 {
        let h = add(&mut g, &c.def, H);
        let e = add(&mut g, &c.def, X);
        permit(&mut g, e);
        assert!(offer(&g, h).is_none() && offer(&g, e).is_none());
    }
    if c.id == 67691 {
        g.player_mut(A)
            .unwrap()
            .mana_pool
            .add(ManaSymbol::Colorless, 1);
    }
    timing(&g, x);
    let s = if c.id == 67691 {
        cast_one(&mut g, x)
    } else {
        cast(&mut g, x)
    };
    assert!(!g.player(A).unwrap().graveyard.contains(&x));
    assert_eq!(at(&g, k, Zone::Stack), s);
    if c.id == 59803 {
        counter(&mut g, s);
        let y = at(&g, k, G);
        mana(&mut g, &c.def);
        assert!(offer(&g, y).is_none());
    }
    if matches!(c.id, 75974 | 75975) {
        pop(&mut g);
        let y = at(&g, k, F);
        assert_eq!(g.counter_count(y, CounterType::PlusOnePlusOne), 2);
    }
}
fn observe(c: &Case) {
    let mut g = game();
    if c.id == 10599 {
        let x = add(&mut g, &c.def, G);
        let y = g.move_object_by_effect(x, F).unwrap();
        assert_eq!(drain(&mut g), 1);
        pop(&mut g);
        assert!(g.object_has_ability(y, &StaticAbility::haste()));
        return;
    }
    if c.id == 54353 {
        let x = add(&mut g, &c.def, G);
        permit(&mut g, x);
        mana(&mut g, &c.def);
        cast(&mut g, x);
        assert_eq!(drain(&mut g), 0);
        assert_eq!(g.stack.len(), 1);
        pop(&mut g);
        assert_eq!(drain(&mut g), 0);
        return;
    }
    let s = add(&mut g, &c.def, F);
    let x = add(&mut g, &body().build(), G);
    let k = key(&g, x);
    match c.id {
        37731 | 74722 | 61066 => {
            fund(&mut g, "2");
            permit(&mut g, x);
            assert_eq!(offer(&g, x).is_some(), c.id == 61066);
            let y = g.move_object_by_effect(x, X).unwrap();
            permit(&mut g, y);
            cast(&mut g, y);
            pop(&mut g);
            at(&g, k, F);
        }
        37733 => {
            let t = add(&mut g, &named("Forest"), G);
            permit(&mut g, t);
            assert!(land(&g, t));
            perform(
                SpecialAction::PlayLand { card_id: t },
                &mut g,
                A,
                &mut First,
            )
            .unwrap();
            assert_eq!(g.player(A).unwrap().lands_played_this_turn, 1);
        }
        37812 | 37813 => {
            let t = add(&mut g, &spell().build(), G);
            let tk = key(&g, t);
            permit(&mut g, t);
            fund(&mut g, "2");
            add(&mut g, &body().build(), L);
            let mut h = g.clone();
            end(&mut h);
            assert_eq!(h.stack.len(), 1);
            pop(&mut h);
            assert!(h.player(A).unwrap().hand.is_empty());
            if c.id == 37813 {
                end(&mut g);
                assert_eq!(g.stack.len(), 1);
            }
            cast(&mut g, t);
            pop(&mut g);
            let z = at(&g, tk, G);
            g.move_object_by_effect(z, X).unwrap();
            if c.id == 37812 {
                end(&mut g);
            }
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        76442 => {
            let t = add(&mut g, &named("Tarmogoyf"), G);
            add(&mut g, &named("Forest"), G);
            assert_eq!(g.current_power(t), Some(0));
            assert_eq!(g.current_toughness(t), Some(1));
            g.move_object_by_effect(s, X).unwrap();
            assert_eq!(g.current_power(t), Some(2));
        }
        76444 => {
            let t = add(&mut g, &named("Think Twice"), G);
            fund(&mut g, "2u");
            assert!(offer(&g, t).is_none());
            let mut h = g.clone();
            h.move_object_by_effect(s, X).unwrap();
            assert!(offer(&h, t).is_some());
            let z = add(
                &mut g,
                &spell()
                    .mana_cost(ManaCost::from_generic(5))
                    .overload(ManaCost::from_generic(1))
                    .build(),
                G,
            );
            permit(&mut g, z);
            cast(&mut g, z);
        }
        _ => {
            let lamia = c.id == 28442;
            fund(&mut g, if lamia { "1" } else { "2" });
            assert!(offer(&g, x).is_none());
            permit(&mut g, x);
            add(&mut g, &body().build(), L);
            let kelpie = matches!(c.id, 54354 | 54356);
            if c.id == 24324 {
                let mut h = g.clone();
                apply(
                    &mut h,
                    Effect::put_onto_battlefield(
                        ChooseSpec::SpecificObject(x),
                        false,
                        PlayerFilter::You,
                    ),
                );
                at(&h, k, F);
                assert_eq!(drain(&mut h), 1);
            }
            cast(&mut g, x);
            drain(&mut g);
            assert_eq!(g.stack.len(), if kelpie { 2 } else { 1 });
            if kelpie {
                pop(&mut g);
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
            }
            pop(&mut g);
            at(&g, k, F);
            assert_eq!(drain(&mut g), 0);
        }
    }
}
fn again(c: &Case) {
    let mut g = game();
    if c.id == 34821 {
        let x = add(&mut g, &spell().build(), G);
        let k = key(&g, x);
        setup(c, &mut g, Some(x));
        fund(&mut g, "2");
        let mut h = g.clone();
        let t = h.move_object_by_effect(x, H).unwrap();
        let z = h.move_object_by_effect(t, G).unwrap();
        assert!(offer(&h, z).is_none());
        let s = cast(&mut g, x);
        let mut h = g.clone();
        counter(&mut h, s);
        at(&h, k, X);
        pop(&mut g);
        at(&g, k, X);
        return;
    }
    if matches!(c.id, 35749 | 35750 | 35752) {
        let s = add(&mut g, &c.def, F);
        let d = body().build();
        let mut cards = vec![];
        for _ in 0..2 {
            let x = add(&mut g, &d, L);
            cards.push(g.move_object_by_effect(x, G).unwrap());
        }
        fund(&mut g, "4");
        timing(&g, cards[0]);
        let held = add(&mut g, &d, G);
        assert!(offer(&g, held).is_none());
        if c.id == 35749 {
            permit(&mut g, held);
            cast(&mut g, held);
            pop(&mut g);
            assert!(offer(&g, cards[0]).is_some());
            return;
        }
        cast(&mut g, cards[0]);
        pop(&mut g);
        assert!(offer(&g, cards[1]).is_none());
        if c.id == 35750 {
            g.move_object_by_effect(s, X).unwrap();
            add(&mut g, &c.def, F);
            cast(&mut g, cards[1]);
        }
        return;
    }
    if c.id == 59506 {
        add(&mut g, &c.def, F);
    } else {
        setup(c, &mut g, None);
    }
    let d = if c.id == 59506 {
        body().build()
    } else {
        spell().build()
    };
    let x = add(&mut g, &d, G);
    let k = key(&g, x);
    fund(&mut g, "4");
    assert!(offer(&g, x).is_none());
    for _ in 0..2 {
        add(&mut g, &named("Forest"), H);
    }
    let s = cast(&mut g, x);
    if c.id == 76085 {
        let mut h = g.clone();
        pop(&mut h);
        let y = at(&h, k, G);
        cast(&mut h, y);
    }
    counter(&mut g, s);
    let y = at(&g, k, G);
    cast(&mut g, y);
    assert!(g.player(A).unwrap().hand.is_empty());
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "grant" => grant(c),
        "replace" => replace(c),
        "rivaz" => rivaz(c),
        "native" => native(c),
        "observe" => observe(c),
        "again" => again(c),
        _ => unreachable!(),
    }
}
