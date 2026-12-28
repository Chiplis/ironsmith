//! Casting from other zones, using actual permission sources and payment actions.
use super::*;
use ironsmith::{
    AbilityKind, CastingMethod, ChooseSpec, DecisionMaker, Effect, EffectContext, LegalAction,
    ManaCost, ManaSymbol, ObjectFilter, PlayerFilter, PriorityLoopState, PriorityResponse,
    StackEntry, Step, Subtype, Target, TotalCost, TriggerQueue, UnifiedObjectSnapshot,
    check_triggers, compute_legal_actions,
    costs::Cost,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    execute_effect,
    game_loop::{
        apply_decision_context_with_dm, apply_priority_response_with_dm,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    generate_step_trigger_events,
    grant::Grantable,
    grant_registry::GrantSource,
    triggers::Trigger,
};
fn probe(ty: CardType, n: u32) -> CardDefinition {
    let b = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![ty])
        .mana_cost(ManaCost::from_generic(n));
    match ty {
        CardType::Creature => b.power_toughness(PowerToughness::fixed(2, 3)),
        CardType::Instant | CardType::Sorcery => b.with_spell_effect(vec![Effect::gain_life(1)]),
        _ => b,
    }
    .build()
}
fn add(g: &mut GameState, d: &CardDefinition, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, A, z)
}
fn fund(g: &mut GameState, n: u32) {
    g.player_mut(A)
        .unwrap()
        .mana_pool
        .add(ManaSymbol::Colorless, n)
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn offers(g: &GameState, id: ObjectId) -> Vec<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        .collect()
}
fn action(g: &mut GameState, a: LegalAction) -> TriggerQueue {
    let method = match &a {
        LegalAction::CastSpell { casting_method, .. } => Some(casting_method.clone()),
        _ => None,
    };
    let mut q = TriggerQueue::new();
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut result = apply_priority_response_with_dm(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(a),
        &mut First,
    )
    .unwrap();
    for _ in 0..32 {
        if state.pending_cast.is_none()
            && state.pending_activation.is_none()
            && state.pending_method_selection.is_none()
        {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = result else {
            panic!("unfinished announcement")
        };
        result = if matches!(&ctx,ironsmith::decisions::context::DecisionContext::Number(n) if n.is_x_value)
        {
            apply_priority_response_with_dm(
                g,
                &mut q,
                &mut state,
                &PriorityResponse::XValue(2),
                &mut First,
            )
            .unwrap()
        } else if let Some(options) = &state.pending_method_selection {
            let index = options
                .available_methods
                .iter()
                .position(|opt| Some(&opt.method) == method.as_ref())
                .expect("requested method");
            apply_priority_response_with_dm(
                g,
                &mut q,
                &mut state,
                &PriorityResponse::CastingMethodChoice(index),
                &mut First,
            )
            .unwrap()
        } else if state
            .pending_cast
            .as_ref()
            .is_some_and(|p| p.stage == ironsmith::game_loop::CastStage::ChoosingOptionalCosts)
        {
            apply_priority_response_with_dm(
                g,
                &mut q,
                &mut state,
                &PriorityResponse::OptionalCosts(vec![(0, 1)]),
                &mut First,
            )
            .unwrap()
        } else {
            apply_decision_context_with_dm(g, &mut q, &mut state, &ctx, &mut First).unwrap()
        };
    }
    assert!(
        state.pending_cast.is_none()
            && state.pending_activation.is_none()
            && state.pending_method_selection.is_none()
    );
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn cast(g: &mut GameState, id: ObjectId) -> ObjectId {
    let key = g.object(id).unwrap().stable_id;
    let a = offers(g, id).into_iter().next().expect("cast offer");
    let q = action(g, a);
    stack(g, q);
    let spell = g.find_object_by_stable_id(key).unwrap();
    assert!(
        g.stack
            .iter()
            .any(|e| e.object_id == spell && !e.is_ability)
    );
    spell
}
// Begin at resolution of the permission-granting ability. Activation or
// triggering conditions are outside the cost and timing rulings.
fn instruction(g: &mut GameState, c: &Case, src: ObjectId, activated: bool, targets: Vec<Target>) {
    let effects = c
        .def
        .abilities
        .iter()
        .find_map(|a| match &a.kind {
            AbilityKind::Activated(x) if activated && !x.is_mana_ability() => {
                Some(x.effects.clone())
            }
            AbilityKind::Triggered(x) if !activated => Some(x.effects.clone()),
            _ => None,
        })
        .expect("permission instruction");
    g.push_to_stack(StackEntry::ability(src, A, effects).with_targets(targets));
    resolve(g);
}
fn cast_cost(c: &Case) {
    let mut g = game();
    let id = add(&mut g, &c.def, Zone::Hand);
    if c.scenario == "pitch" {
        if c.name == "Commandeer" {
            let s = g.create_object_from_definition(&probe(CardType::Instant, 1), B, Zone::Stack);
            g.push_to_stack(StackEntry::new(s, B));
        }
        let payment = add(&mut g, &c.def, Zone::Hand);
        assert!(offers(&g, id).is_empty(), "cannot pitch the spell itself");
        let second = add(&mut g, &c.def, Zone::Hand);
        cast(&mut g, id);
        assert_eq!(g.exile.len(), 2);
        assert!(g.player(A).unwrap().hand.is_empty());
        assert!(g.object(payment).is_none() && g.object(second).is_none());
    } else {
        for pip in c.def.card.mana_cost.as_ref().unwrap().pips() {
            match pip[0] {
                ManaSymbol::Generic(n) => fund(&mut g, n as u32),
                s => g.player_mut(A).unwrap().mana_pool.add(s, 1),
            }
        }
        creature(&mut g, "Target", 2, 4);
        let decoy = add(&mut g, &probe(CardType::Artifact, 1), Zone::Graveyard);
        assert!(offers(&g, id).is_empty(), "must exile a creature");
        for _ in 0..2 {
            add(&mut g, &probe(CardType::Creature, 1), Zone::Graveyard);
        }
        let spell = cast(&mut g, id);
        assert_eq!(g.stack.last().unwrap().object_id, spell);
        assert_eq!(g.exile.len(), 1);
        assert!(g.player(A).unwrap().graveyard.contains(&decoy));
        assert_eq!(g.player(A).unwrap().graveyard.len(), 2);
    }
}
fn source(g: &mut GameState, c: &Case) -> ObjectId {
    let src = add(g, &c.def, Zone::Battlefield);
    if c.name == "Arcade Gannon" {
        g.add_counters(src, CounterType::Quest, 2);
    }
    src
}
// Use a real overloaded spell so both its normal target and the
// targetless alternative program are present, including on the hand control.
fn kess_prices(c: &Case) {
    let mortars =
        super::subject(&serde_json::json!({"route":"mizzium-mortars","faces":["Mizzium Mortars"]}))
            .remove(0);
    for zone in [Zone::Hand, Zone::Graveyard] {
        let mut g = game();
        source(&mut g, c);
        let target =
            g.create_object_from_definition(&probe(CardType::Creature, 2), B, Zone::Battlefield);
        let card = add(&mut g, &mortars, zone);
        assert!(offers(&g, card).is_empty());
        g.player_mut(A).unwrap().mana_pool.red = 2;
        assert_eq!(offers(&g, card).len(), 1, "ordinary price for {zone:?}");
        g.player_mut(A).unwrap().mana_pool.red = 6;
        let options = offers(&g, card);
        assert!(
            options.len() >= 2,
            "normal and overload for {zone:?}: {options:?}"
        );
        let alt=options.into_iter().find(|a|matches!(a,LegalAction::CastSpell{casting_method,..}
            if matches!(casting_method.origin_method(),CastingMethod::Alternative(_)|CastingMethod::PlayFrom{use_alternative:Some(_),..}))).expect("overload");
        action(&mut g, alt);
        assert!(g.stack.last().unwrap().targets.is_empty());
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        resolve(&mut g);
        assert_eq!(g.damage_on(target), 4);
    }
}
fn access(c: &Case) {
    let mut g = game();
    let src = source(&mut g, c);
    let name = c.name.as_str();
    let k = c.scenario.as_str();
    let mut b =
        CardDefinitionBuilder::new(CardId::new(), "Eligible").mana_cost(ManaCost::from_generic(2));
    b = match name {
        "Kess, Dissident Mage" => b
            .card_types(vec![CardType::Sorcery])
            .with_spell_effect(vec![Effect::gain_life(1)]),
        "Danitha, New Benalia's Light" => b
            .card_types(vec![CardType::Artifact])
            .subtypes(vec![Subtype::Equipment]),
        "Gisa and Geralf" | "Karador, Ghost Chieftain" => b
            .card_types(vec![CardType::Creature])
            .subtypes(vec![Subtype::Zombie])
            .power_toughness(PowerToughness::fixed(2, 2)),
        _ => b.card_types(vec![CardType::Artifact]),
    };
    if k == "access" {
        b = b.blitz(ManaCost::from_generic(1));
    }
    let mut d = b.build();
    if k == "access" {
        d.additional_cost = TotalCost::from_cost(Cost::life(3));
    }
    let library = matches!(
        name,
        "Bell Borca, Spectral Sergeant"
            | "Grotag Night-Runner"
            | "Laelia, the Blade Reforged"
            | "Rona, Disciple of Gix"
            | "Valakut Exploration"
            | "Magmatic Channeler"
            | "Chandra, Heart of Fire"
            | "Locke, Treasure Hunter"
            | "Raul, Trouble Shooter"
    );
    let zone = if library {
        Zone::Library
    } else {
        Zone::Graveyard
    };
    let mut ids = Vec::new();
    for _ in 0..if k == "renew" || k == "other" || name == "Magmatic Channeler" {
        2
    } else {
        1
    } {
        let id = add(&mut g, &d, zone);
        ids.push(g.object(id).unwrap().stable_id);
    }
    let first = ids[0];
    let mut initial = g.find_object_by_stable_id(first).unwrap();
    if library || name == "Emry, Lurker of the Loch" {
        if name == "Rona, Disciple of Gix" && k == "top" {
            let spare = add(&mut g, &probe(CardType::Instant, 1), Zone::Library);
            let response = add(&mut g, &d, Zone::Hand);
            let key = g.object(response).unwrap().stable_id;
            let p = c
                .def
                .abilities
                .iter()
                .find_map(|a| match &a.kind {
                    AbilityKind::Activated(x) => Some(x.effects.clone()),
                    _ => None,
                })
                .unwrap();
            g.push_to_stack(StackEntry::ability(src, A, p));
            g.move_object_by_effect(response, Zone::Library).unwrap();
            resolve(&mut g);
            assert!(g.exile.contains(&g.find_object_by_stable_id(key).unwrap()));
            assert!(g.player(A).unwrap().library.contains(&spare));
            return;
        }
        if name == "Raul, Trouble Shooter" {
            g.push_to_stack(StackEntry::ability(
                src,
                A,
                vec![Effect::mill(ids.len() as u32)],
            ));
            resolve(&mut g);
        } else {
            let act = matches!(
                name,
                "Emry, Lurker of the Loch"
                    | "Rona, Disciple of Gix"
                    | "Magmatic Channeler"
                    | "Chandra, Heart of Fire"
            );
            let ts = if name == "Emry, Lurker of the Loch" {
                vec![Target::Object(initial)]
            } else {
                vec![]
            };
            instruction(&mut g, c, src, act, ts);
        }
        initial = g.find_object_by_stable_id(first).unwrap();
        if name == "Magmatic Channeler" {
            let mut funded = g.clone();
            fund(&mut funded, 2);
            let available = g
                .exile
                .iter()
                .filter(|&&x| !offers(&funded, x).is_empty())
                .copied()
                .collect::<Vec<_>>();
            assert_eq!(available.len(), 1);
            initial = available[0];
        }
        if library && !matches!(name, "Raul, Trouble Shooter" | "Locke, Treasure Hunter") {
            assert!(g.exile.contains(&initial));
        }
    }
    if k == "access" {
        assert!(offers(&g, initial).is_empty());
        fund(&mut g, 1);
        let mut poor = g.clone();
        poor.player_mut(A).unwrap().life = 2;
        assert!(
            offers(&poor, initial).is_empty(),
            "mandatory additional cost"
        );
        let mut printed = g.clone();
        fund(&mut printed, 1);
        let options = offers(&printed, initial);
        assert!(
            options.len() >= 2,
            "normal and alternative costs: {options:?}"
        );
        let spell = cast(&mut g, initial);
        assert_eq!(g.player(A).unwrap().life, 17);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        assert_eq!(
            UnifiedObjectSnapshot::from_object_id(&g, spell)
                .unwrap()
                .mana_value(),
            2
        );
        return;
    }
    fund(&mut g, 4);
    assert!(g.turn.priority_player == Some(A) && !offers(&g, initial).is_empty());
    match k {
        "face" => assert!(!g.is_face_down(initial)),
        "land" => {
            let land = add(&mut g, &probe(CardType::Land, 0), Zone::Graveyard);
            assert!(
                !compute_legal_actions(&g, A)
                    .unwrap()
                    .contains(&LegalAction::PlayLand { land_id: land })
            );
        }
        "unlink" => {
            let old = g.move_object_by_effect(src, Zone::Exile).unwrap();
            assert!(offers(&g, initial).is_empty());
            g.move_object_by_effect(old, Zone::Battlefield).unwrap();
            assert!(offers(&g, initial).is_empty() && g.exile.contains(&initial));
        }
        "other" => {
            let alt = creature(&mut g, "Independent permission", 1, 2);
            g.effect_store.grant_registry.grant_to_card(
                initial,
                Zone::Graveyard,
                A,
                Grantable::play_from(),
                GrantSource::Effect {
                    source_id: alt,
                    expires_end_of_turn: g.turn.turn_number,
                },
            );
            let choices = offers(&g, initial);
            assert!(choices.len() >= 2, "both permissions offered");
            let a=choices.into_iter().find(|a|matches!(a,LegalAction::CastSpell{casting_method,..} if matches!(casting_method.without_exact_permission(),CastingMethod::PlayFrom{source,..} if *source==alt))).expect("independent permission");
            let q = action(&mut g, a);
            stack(&mut g, q);
            resolve(&mut g);
            let next = g.find_object_by_stable_id(ids[1]).unwrap();
            cast(&mut g, next);
        }
        "renew" => {
            cast(&mut g, initial);
            resolve(&mut g);
            let next = g.find_object_by_stable_id(ids[1]).unwrap();
            assert!(offers(&g, next).is_empty(), "once per turn");
            g.move_object_by_effect(src, Zone::Exile).unwrap();
            source(&mut g, c);
            cast(&mut g, next);
        }
        "lose" | "priority" => {
            let spell = cast(&mut g, initial);
            assert_eq!(g.object(spell).unwrap().zone, Zone::Stack);
            if k == "lose" {
                g.move_object_by_effect(src, Zone::Exile).unwrap();
                resolve(&mut g);
                let id = g.find_object_by_stable_id(first).unwrap();
                assert_eq!(
                    g.object(id).unwrap().zone,
                    if name == "Kess, Dissident Mage" {
                        Zone::Exile
                    } else {
                        Zone::Battlefield
                    }
                );
            }
        }
        _ => unreachable!(),
    }
}
fn flash(c: &Case) {
    let mut g = game();
    let d = CardDefinitionBuilder::new(CardId::new(), "Scalable")
        .card_types(vec![CardType::Instant])
        .mana_cost(ManaCost::from_pips(vec![
            vec![ManaSymbol::X],
            vec![ManaSymbol::Blue],
        ]))
        .with_spell_effect(vec![Effect::gain_life(1)])
        .build();
    let id = add(&mut g, &d, Zone::Graveyard);
    let key = g.object(id).unwrap().stable_id;
    g.player_mut(A).unwrap().mana_pool.blue = 3;
    assert!(offers(&g, id).is_empty());
    let target = vec![Target::Object(id)];
    match c.name.as_str() {
        "Past in Flames" | "Flashback" => {
            let x = add(&mut g, &c.def, Zone::Stack);
            g.push_to_stack(
                StackEntry::new(x, A).with_targets(if c.name == "Flashback" {
                    target
                } else {
                    vec![]
                }),
            );
            resolve(&mut g);
        }
        "Return the Past" | "Lier, Disciple of the Drowned" => {
            source(&mut g, c);
        }
        _ => {
            let src = source(&mut g, c);
            instruction(
                &mut g,
                c,
                src,
                c.name == "Dralnu, Lich Lord",
                if c.name == "Backdraft Hellkite" {
                    vec![]
                } else {
                    target
                },
            );
        }
    }
    let spell = cast(&mut g, id);
    assert_eq!(g.stack.last().unwrap().x_value, Some(2));
    assert_eq!(g.object(spell).unwrap().mana_spent_to_cast.total(), 3);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    resolve(&mut g);
    assert!(g.exile.contains(&g.find_object_by_stable_id(key).unwrap()));
}
fn gorger(c: &Case) {
    struct No;
    impl DecisionMaker for No {}
    let mut g = game();
    let k = c.scenario.as_str();
    let src = if k == "self" {
        None
    } else {
        Some(source(&mut g, c))
    };
    let d = CardDefinitionBuilder::new(CardId::new(), "Vampire witness")
        .card_types(vec![CardType::Creature])
        .subtypes(vec![Subtype::Vampire])
        .mana_cost(ManaCost::from_generic(1))
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    let outlet = CardDefinitionBuilder::new(CardId::new(), "Discard outlet")
        .card_types(vec![CardType::Artifact])
        .with_activated(
            TotalCost::from_cost(Cost::discard(1, None)),
            vec![Effect::gain_life(3)],
        )
        .build();
    let outlet = add(&mut g, &outlet, Zone::Battlefield);
    if k == "timing" {
        g.turn.active_player = B;
    }
    let watch = if matches!(k, "watch" | "mill") {
        Some(add(
            &mut g,
            &CardDefinitionBuilder::new(CardId::new(), "Watch")
                .card_types(vec![CardType::Enchantment])
                .with_trigger(Trigger::you_discard_card(), vec![Effect::gain_life(1)])
                .build(),
            Zone::Battlefield,
        ))
    } else {
        None
    };
    if k == "mill" {
        let x = add(&mut g, &d, Zone::Library);
        let key = g.object(x).unwrap().stable_id;
        g.push_to_stack(StackEntry::ability(outlet, A, vec![Effect::mill(1)]));
        resolve(&mut g);
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert!(q.entries.is_empty());
        assert!(
            g.player(A)
                .unwrap()
                .graveyard
                .contains(&g.find_object_by_stable_id(key).unwrap())
        );
    }
    let hand = add(&mut g, if k == "self" { &c.def } else { &d }, Zone::Hand);
    let key = g.object(hand).unwrap().stable_id;
    fund(&mut g, 1);
    let q = if matches!(k, "watch" | "outlet") {
        let a = compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==outlet))
            .unwrap();
        action(&mut g, a)
    } else {
        g.push_to_stack(StackEntry::ability(
            outlet,
            A,
            vec![Effect::discard(1), Effect::gain_life(2)],
        ));
        resolve(&mut g);
        assert!(g.stack.is_empty());
        assert_eq!(g.player(A).unwrap().life, 22);
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        q
    };
    stack(&mut g, q);
    let exile = g.find_object_by_stable_id(key).unwrap();
    if k == "self" {
        assert!(g.stack.is_empty() && g.player(A).unwrap().graveyard.contains(&exile));
        return;
    }
    assert!(g.exile.contains(&exile) && g.is_madness_exiled(exile));
    assert_eq!(
        g.stack
            .iter()
            .filter(|e| e.is_ability && e.object_id == exile)
            .count(),
        1
    );
    if let Some(w) = watch {
        assert_eq!(g.stack.iter().filter(|e| e.object_id == w).count(), 1);
        if k == "watch" {
            assert_eq!(g.stack[0].object_id, outlet);
        }
        return;
    }
    if k == "leave" {
        g.move_object_by_effect(src.unwrap(), Zone::Exile).unwrap();
    }
    if k == "decline" {
        resolve_stack_entry_with(&mut g, &mut No)
            .unwrap()
            .expect_complete();
        let x = g.find_object_by_stable_id(key).unwrap();
        assert!(g.player(A).unwrap().graveyard.contains(&x) && offers(&g, x).is_empty());
        return;
    }
    resolve(&mut g);
    let spell = g.find_object_by_stable_id(key).unwrap();
    assert_eq!(
        g.object(spell).unwrap().zone,
        Zone::Stack,
        "madness cast must survive loss of the granting permanent"
    );
    assert_eq!(g.stack.last().unwrap().object_id, spell);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    if k == "stack" {
        let mut counter = g.clone();
        counter_spell(&mut counter, spell);
        assert!(
            counter
                .player(A)
                .unwrap()
                .graveyard
                .contains(&counter.find_object_by_stable_id(key).unwrap())
        );
    }
    resolve(&mut g);
    assert!(
        g.battlefield
            .contains(&g.find_object_by_stable_id(key).unwrap())
    );
    if k == "outlet" {
        assert_eq!(g.stack[0].object_id, outlet);
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().life, 23);
    }
}
fn counter_spell(g: &mut GameState, id: ObjectId) {
    let x = g.new_object_id();
    execute_effect(
        g,
        &Effect::counter(ChooseSpec::SpecificObject(id)),
        &mut EffectContext::new_default(x, B),
    )
    .unwrap();
}
fn codie(c: &Case) {
    let mut g = game();
    let src = source(&mut g, c);
    if c.scenario == "codie" {
        fund(&mut g, 2);
        for ty in [
            CardType::Artifact,
            CardType::Creature,
            CardType::Planeswalker,
            CardType::Enchantment,
            CardType::Instant,
            CardType::Sorcery,
        ] {
            let id = add(&mut g, &probe(ty, 1), Zone::Hand);
            assert_eq!(
                !offers(&g, id).is_empty(),
                matches!(ty, CardType::Instant | CardType::Sorcery)
            );
            if ty == CardType::Creature {
                g.push_to_stack(StackEntry::ability(
                    src,
                    A,
                    vec![Effect::new(ironsmith::effects::MoveToZoneEffect::new(
                        ChooseSpec::SpecificObject(id),
                        Zone::Battlefield,
                        false,
                    ))],
                ));
                resolve(&mut g);
                assert_eq!(g.battlefield.len(), 2);
            }
        }
        let land = add(&mut g, &probe(CardType::Land, 0), Zone::Hand);
        assert!(
            compute_legal_actions(&g, A)
                .unwrap()
                .contains(&LegalAction::PlayLand { land_id: land })
        );
        return;
    }
    let miss = c.scenario == "miss";
    let low = add(
        &mut g,
        &probe(
            if miss {
                CardType::Artifact
            } else {
                CardType::Instant
            },
            2,
        ),
        Zone::Library,
    );
    let key = g.object(low).unwrap().stable_id;
    add(&mut g, &probe(CardType::Sorcery, 3), Zone::Library);
    add(&mut g, &probe(CardType::Artifact, 1), Zone::Library);
    fund(&mut g, 4);
    g.remove_summoning_sickness(src);
    let index = c
        .def
        .abilities
        .iter()
        .position(|a| matches!(&a.kind, AbilityKind::Activated(_)))
        .unwrap();
    ironsmith::special_actions::perform_activate_mana_ability(&mut g, A, src, index, &mut First)
        .unwrap();
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 5);
    let mut d = probe(CardType::Instant, 3);
    if c.scenario == "value" {
        d.alternative_casts = CardDefinitionBuilder::new(CardId::new(), "Alternative")
            .overload(ManaCost::from_generic(1))
            .build()
            .alternative_casts;
    }
    let id = add(&mut g, &d, Zone::Hand);
    let a=offers(&g,id).into_iter().find(|a|matches!(a,LegalAction::CastSpell{casting_method,..} if casting_method.is_alternative()==(c.scenario=="value"))).unwrap();
    let q = action(&mut g, a);
    stack(&mut g, q);
    assert_eq!(g.stack.len(), 2);
    let original = g.stack[0].object_id;
    assert!(g.stack[1].is_ability);
    if c.scenario == "countered" {
        counter_spell(&mut g, original);
    }
    resolve(&mut g);
    if miss {
        assert_eq!(g.player(A).unwrap().library.len(), 3);
        assert!(g.exile.is_empty());
    } else {
        let found = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(g.exile.len(), 1);
        assert!(g.exile.contains(&found));
        assert_eq!(g.player(A).unwrap().library.len(), 2);
    }
}
fn meddling(c: &Case) {
    let mut g = game();
    let orig = add(&mut g, &probe(CardType::Instant, 1), Zone::Stack);
    g.push_to_stack(StackEntry::new(orig, A));
    if c.scenario == "nonzero" {
        let id = add(&mut g, &c.def, Zone::Exile);
        let src = creature(&mut g, "Permission", 2, 2);
        if c.name == "Mind Grind" {
            resolve(&mut g);
        }
        execute_effect(
            &mut g,
            &Effect::may_cast_matching_spell_without_paying_mana_cost(
                PlayerFilter::You,
                ObjectFilter::nonland(),
                Zone::Exile,
            ),
            &mut EffectContext::new(src, A, &mut First),
        )
        .unwrap();
        assert!(g.exile.contains(&id));
        let hand = g.move_object_by_effect(id, Zone::Hand).unwrap();
        g.player_mut(A).unwrap().mana_pool.blue = 1;
        if c.name == "Mind Grind" {
            g.player_mut(A).unwrap().mana_pool.black = 1;
        }
        let mut enough = g.clone();
        fund(&mut enough, 2);
        let paid = cast(&mut enough, hand);
        assert_eq!(enough.stack.last().unwrap().object_id, paid);
        assert_eq!(enough.stack.last().unwrap().x_value, Some(2));
        assert!(
            offers(&g, hand).is_empty(),
            "a normal cast cannot pay for positive X with only the fixed colored pips"
        );
        return;
    }
    let target = if c.scenario == "copy" {
        g.push_to_stack(StackEntry::ability(
            orig,
            A,
            vec![Effect::copy_spell_n(ChooseSpec::SpecificObject(orig), 1)],
        ));
        resolve(&mut g);
        let copy = g.stack.last().unwrap().object_id;
        assert_ne!(copy, orig);
        copy
    } else {
        orig
    };
    let key = g.object(target).unwrap().stable_id;
    let x = add(&mut g, &c.def, Zone::Stack);
    g.push_to_stack(
        StackEntry::new(x, A)
            .with_targets(vec![Target::Object(target)])
            .with_x(1),
    );
    resolve(&mut g);
    if c.scenario == "copy" {
        ironsmith::apply_state_based_actions(&mut g).unwrap();
        assert!(g.find_object_by_stable_id(key).is_none());
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].object_id, orig);
        return;
    }
    let ex = g.find_object_by_stable_id(key).unwrap();
    assert!(g.exile.contains(&ex) && g.stack.is_empty());
    assert_eq!(g.counter_count(ex, CounterType::Named("delay".into())), 1);
    if c.scenario == "delay" {
        return;
    }
    g.turn.turn_number += 1;
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    let event = generate_step_trigger_events(&mut g).unwrap();
    let mut q = TriggerQueue::new();
    q.entries
        .extend(ironsmith::triggers::check_delayed_triggers(&mut g, &event));
    for e in check_triggers(&g, &event) {
        q.add(e);
    }
    stack(&mut g, q);
    assert_eq!(g.stack.len(), 1);
    resolve(&mut g);
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.turn_store.turn_history.total_spells_cast_this_turn(), 0);
    let restored = g.stack[0].object_id;
    assert_ne!(restored, orig);
    if c.scenario == "again" {
        counter_spell(&mut g, restored);
        assert!(g.stack.is_empty());
    } else {
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().life, 21);
    }
}
fn foretell(c: &Case) {
    let mut g = game();
    let mut d = c.def.clone();
    d.additional_cost = TotalCost::from_cost(Cost::life(3));
    d.optional_costs
        .push(ironsmith::OptionalCost::kicker(TotalCost::from_cost(
            Cost::life(2),
        )));
    d.alternative_casts.extend(
        CardDefinitionBuilder::new(CardId::new(), "Alternative")
            .overload(ManaCost::new())
            .build()
            .alternative_casts,
    );
    let hand = add(&mut g, &d, Zone::Hand);
    fund(&mut g, 2);
    ironsmith::special_actions::perform(
        ironsmith::SpecialAction::Foretell { card_id: hand },
        &mut g,
        A,
        &mut First,
    )
    .unwrap();
    g.turn.turn_number += 1;
    let id = g.exile[0];
    match c.name.as_str() {
        "Iron Verdict" => {
            let x = creature(&mut g, "Tapped target", 2, 6);
            g.tap(x);
            g.player_mut(A).unwrap().mana_pool.white = 1;
        }
        "Saw It Coming" => {
            let x = g.create_object_from_definition(&probe(CardType::Instant, 1), B, Zone::Stack);
            g.push_to_stack(StackEntry::new(x, B));
            g.player_mut(A).unwrap().mana_pool.blue = 1;
            fund(&mut g, 1);
        }
        _ => unreachable!(),
    }
    g.player_mut(A).unwrap().life = 2;
    assert!(offers(&g, id).is_empty());
    g.player_mut(A).unwrap().life = 20;
    assert_eq!(offers(&g, id).len(), 1, "only the foretell price");
    let spell = cast(&mut g, id);
    assert!(g.stack.last().unwrap().optional_costs_paid.was_kicked());
    assert_eq!(g.player(A).unwrap().life, 15);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    assert!(!matches!(
        g.object(spell).unwrap().cast_alternative_method_owned(),
        Some(ironsmith::AlternativeCastingMethod::Overload { .. })
    ));
}
// This ruling is about the middle ability, which permits casting from
// the library for a printed or alternative price. Select a paid route
// explicitly so the once-per-turn free spell cannot satisfy the probe.
fn paid_top(c: &Case) {
    let mut g = game();
    source(&mut g, c);
    let mut d = CardDefinitionBuilder::new(CardId::new(), "Runner")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .mana_cost(ManaCost::from_generic(3))
        .blitz(ManaCost::from_generic(1))
        .kicker(TotalCost::from_cost(Cost::life(2)))
        .build();
    d.additional_cost = TotalCost::from_cost(Cost::life(3));
    let id = add(&mut g, &d, Zone::Library);
    let key = g.object(id).unwrap().stable_id;
    let paid = |g: &GameState| {
        offers(g,id).into_iter().find(|a| matches!(a,LegalAction::CastSpell{casting_method,..}
            if matches!(casting_method.origin_method(),CastingMethod::PlayFrom{use_alternative:Some(0),..})))
    };
    assert!(paid(&g).is_none());
    fund(&mut g, 1);
    let mut late = g.clone();
    late.turn.active_player = B;
    assert!(paid(&late).is_none());
    let mut poor = g.clone();
    poor.player_mut(A).unwrap().life = 2;
    assert!(paid(&poor).is_none());
    let a = paid(&g).expect("paid alternative available on top");
    action(&mut g, a);
    let spell = g.find_object_by_stable_id(key).unwrap();
    let entry = g
        .stack
        .iter()
        .find(|e| !e.is_ability && e.object_id == spell)
        .unwrap();
    assert!(entry.optional_costs_paid.was_kicked());
    assert_eq!(g.player(A).unwrap().life, 15);
    assert_eq!(g.object(spell).unwrap().mana_spent_to_cast.total(), 1);
}

pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "top-paid" => paid_top(c),
        "access" if c.id == 36578 => kess_prices(c),
        "shared:x" | "shared:prices" | "named-x" => {
            super::grants::run(c);
            if c.id == 44403 {
                // Nahiri also allows choosing to pay the printed cost.
                let mut g = game();
                let mut d = probe(CardType::Sorcery, 1);
                d.card.mana_cost = Some(ManaCost::from_symbols(vec![
                    ManaSymbol::X,
                    ManaSymbol::Blue,
                ]));
                let hand = add(&mut g, &d, Zone::Hand);
                g.player_mut(A).unwrap().mana_pool.blue = 1;
                fund(&mut g, 2);
                cast(&mut g, hand);
                assert_eq!(g.stack.last().unwrap().x_value, Some(2));
            }
        }
        k if k.starts_with("foretell:") => {
            if c.name == "Jarl of the Forsaken" {
                super::foretold::run(c)
            } else {
                foretell(c)
            }
        }
        "pitch" | "skaab" => cast_cost(c),
        "flash" => flash(c),
        "self" | "leave" | "watch" | "stack" | "mill" | "timing" | "decline" | "outlet"
        | "discard" => gorger(c),
        "codie" | "miss" | "countered" | "value" => codie(c),
        "nonzero" | "copy" | "again" | "delay" | "uncast" => meddling(c),
        _ => access(c),
    }
}
