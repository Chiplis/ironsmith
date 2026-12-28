//! Use real prior spells, discards and returns to test alternative prices.
use super::*;
use ironsmith::{
    CastingMethod, ChooseSpec, Effect, EffectContext, EffectExecutor, LegalAction, ManaCost,
    ManaSymbol, PriorityLoopState, PriorityResponse, StackEntry, Subtype, Supertype, TotalCost,
    TriggerQueue, UnifiedObjectSnapshot,
    decision::{GameProgress, SelectFirstDecisionMaker},
    decisions::context::DecisionContext,
    effects::CopySpellEffect,
    game_loop::{
        apply_decision_context_with_dm as answer, apply_priority_response_with_dm as respond,
        resolve_stack_entry,
    },
    grant::Grantable,
    grant_registry::GrantSource,
};
fn offers(g: &GameState, id: ObjectId) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        .collect()
}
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
fn shared(name: &str, route: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn alternative(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    offers(g, id).into_iter().find(|a| {
        matches!(
            a,
            LegalAction::CastSpell {
                casting_method: CastingMethod::Alternative(_),
                ..
            }
        )
    })
}
fn action(g: &mut GameState, a: LegalAction) {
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
            respond(g, &mut q, &mut state, &PriorityResponse::XValue(1), &mut dm)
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
fn pay(g: &mut GameState, id: ObjectId, name: &str) -> ObjectId {
    let stable = g.object(id).unwrap().stable_id;
    let a = alternative(g, id).expect("alternative price");
    action(g, a);
    let spell = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.stack.last().unwrap().object_id, spell);
    if !name.is_empty() {
        let method = g
            .object(spell)
            .unwrap()
            .cast_alternative_method_owned()
            .expect("alternative casting method");
        assert_eq!(method.name(), name);
    }
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    spell
}
fn free_price(g: &mut GameState, id: ObjectId, zone: Zone, source_id: ObjectId) {
    g.effect_store.grant_registry.grant_to_card(
        id,
        zone,
        A,
        Grantable::AlternativePrice {
            costs: vec![],
            origin: Some(zone),
        },
        GrantSource::Effect {
            source_id,
            expires_end_of_turn: 2,
        },
    );
}
fn cheap() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Prior instant")
        .card_types(vec![CardType::Instant])
        .mana_cost(ManaCost::new())
        .with_spell_effect(vec![Effect::gain_life(1)])
        .build()
}
fn target(g: &mut GameState, name: &str) {
    creature(g, "Subject", 2, 2);
    if matches!(name, "Overwhelming Denial" | "Spider-Sense") {
        let target = g.create_object_from_definition(&cheap(), B, Zone::Stack);
        g.stack.push(StackEntry::new(target, B));
    }
}
fn prior(g: &mut GameState, player: PlayerId, how: &str) {
    let id = g.create_object_from_definition(&cheap(), player, Zone::Hand);
    g.turn.priority_player = Some(player);
    let spell = ironsmith::compute_legal_actions(g, player)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        .unwrap();
    action(g, spell);
    let pending = g.stack.last().unwrap().object_id;
    match how {
        "countered" => {
            let source = g.new_object_id();
            g.push_to_stack(StackEntry::ability(
                source,
                B,
                vec![Effect::counter(ChooseSpec::SpecificObject(pending))],
            ));
            resolve_stack_entry(g).unwrap();
            assert_eq!(g.player(player).unwrap().life, 20);
            assert!(!g.stack.iter().any(|e| e.object_id == pending));
        }
        "pending" => assert!(g.stack.iter().any(|e| e.object_id == pending)),
        _ => {
            resolve_stack_entry(g).unwrap();
            assert_eq!(g.player(player).unwrap().life, 21);
        }
    }
    g.turn.priority_player = Some(A);
}
fn surge(c: &Case, rule: &str, price: &str, instant: bool) {
    let def = if c.scenario.starts_with("shared:") {
        shared("Crush of Tentacles", "crush-of-tentacles")
    } else {
        c.def.clone()
    };
    let mut g = game();
    target(&mut g, &def.card.name);
    let id = g.create_object_from_definition(&def, A, Zone::Hand);
    fund(&mut g, price);
    assert!(alternative(&g, id).is_none());
    if rule == "prior" {
        let mut foe = g.clone();
        prior(&mut foe, B, "resolved");
        assert!(alternative(&foe, id).is_none());
        let mut team = GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
        let (p, q) = (PlayerId(2), PlayerId(3));
        team.restore_team_vs_team(vec![vec![A, B], vec![p, q]], vec![A, B, p, q], 0, A)
            .unwrap();
        team.turn.active_player = A;
        team.turn.priority_player = Some(A);
        team.turn.phase = Phase::FirstMain;
        team.turn.step = None;
        target(&mut team, &def.card.name);
        let card = team.create_object_from_definition(&def, A, Zone::Hand);
        fund(&mut team, price);
        prior(&mut team, B, "resolved");
        assert!(alternative(&team, card).is_some(), "teammate's spell");
    }
    for how in if rule == "prior" {
        vec!["resolved", "countered", "pending"]
    } else {
        vec!["resolved"]
    } {
        let mut branch = g.clone();
        prior(&mut branch, A, how);
        if how == "pending" && !instant {
            assert!(alternative(&branch, id).is_none());
            continue;
        }
        let spell = pay(&mut branch, id, "Surge");
        let printed = def.card.mana_cost.as_ref().unwrap();
        assert_eq!(
            branch.object(spell).unwrap().mana_cost.as_deref().unwrap(),
            printed
        );
        assert_eq!(
            UnifiedObjectSnapshot::from_object_id(&branch, spell)
                .unwrap()
                .mana_value(),
            printed.mana_value_with_x(1)
        );
        assert_eq!(
            branch.object(spell).unwrap().mana_spent_to_cast.total(),
            price.len() as u32
        );
        if rule == "copy" {
            let mut ctx = EffectContext::new_default(branch.new_object_id(), A);
            CopySpellEffect::single(ChooseSpec::SpecificObject(spell))
                .execute(&mut branch, &mut ctx)
                .unwrap();
            let copy = branch.stack.last().unwrap().object_id;
            assert_ne!(copy, spell);
            assert_eq!(
                branch
                    .object(copy)
                    .unwrap()
                    .cast_alternative_method_owned()
                    .unwrap()
                    .name(),
                "Surge"
            );
            assert_eq!(branch.object(copy).unwrap().mana_spent_to_cast.total(), 0);
            if def.card.name == "Crush of Tentacles" {
                resolve_stack_entry(&mut branch).unwrap();
                assert!(
                    branch
                        .battlefield
                        .iter()
                        .any(|id| branch.current_has_subtype(*id, Subtype::Octopus))
                );
                assert_eq!(branch.stack.last().unwrap().object_id, spell);
            }
        }
    }
}
fn mayhem(c: &Case, price: &str, instant: bool) {
    let mut g = game();
    let land = c.scenario == "land";
    let source = creature(&mut g, "Discard source", 2, 2);
    let mut def = c.def.clone();
    if !land {
        def.additional_cost = TotalCost::from_cost(ironsmith::costs::Cost::life(3));
    }
    g.create_object_from_definition(&c.def, A, Zone::Graveyard);
    let witness = CardDefinitionBuilder::new(CardId::new(), "Dead creature")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    g.create_object_from_definition(&witness, A, Zone::Graveyard);
    let never = g.create_object_from_definition(&def, A, Zone::Graveyard);
    let hand = g.create_object_from_definition(&def, A, Zone::Hand);
    let key = g.object(hand).unwrap().stable_id;
    g.push_to_stack(StackEntry::ability(source, A, vec![Effect::discard(1)]));
    resolve_stack_entry(&mut g).unwrap();
    let id = g.find_object_by_stable_id(key).unwrap();
    assert_eq!(g.object(id).unwrap().zone, Zone::Graveyard);
    fund(&mut g, price);
    let play = |g: &GameState, id| {
        ironsmith::compute_legal_actions(g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::PlayLand{land_id} if *land_id==id))
    };
    let valid = |g: &GameState, id| {
        if land {
            play(g, id).is_some()
        } else {
            alternative(g, id).is_some()
        }
    };
    assert!(!valid(&g, never), "another copy was not discarded");
    assert!(valid(&g, id));
    let mut later = g.clone();
    later.next_turn();
    later.turn.active_player = A;
    later.turn.priority_player = Some(A);
    later.turn.phase = Phase::FirstMain;
    later.turn.step = None;
    fund(&mut later, price);
    assert!(!valid(&later, id), "discard expires with turn");
    let mut off = g.clone();
    off.turn.active_player = B;
    assert_eq!(valid(&off, id), instant);
    let mut busy = g.clone();
    busy.push_to_stack(StackEntry::ability(source, B, vec![Effect::gain_life(1)]));
    assert_eq!(valid(&busy, id), instant);
    if land {
        let mut spent = g.clone();
        spent.player_mut(A).unwrap().record_land_play();
        assert!(!valid(&spent, id));
        let a = play(&g, id).unwrap();
        action(&mut g, a);
        let perm = g.find_object_by_stable_id(key).unwrap();
        assert!(g.battlefield.contains(&perm) && g.is_tapped(perm));
    } else {
        let mut broke = g.clone();
        broke.player_mut(A).unwrap().life = 2;
        assert!(!valid(&broke, id));
        pay(&mut g, id, "Mayhem");
        assert_eq!(g.player(A).unwrap().life, 17);
    }
}
fn returned(c: &Case, rule: &str, price: &str, instant: bool) {
    let border = rule == "border";
    let mut g = game();
    target(&mut g, &c.name);
    let mut def = c.def.clone();
    if rule == "price" {
        def.additional_cost = TotalCost::from_cost(ironsmith::costs::Cost::life(3));
    }
    let id = g.create_object_from_definition(&def, A, Zone::Hand);
    let make = |mana: Option<ManaSymbol>| {
        if border {
            CardDefinitionBuilder::new(CardId::new(), "Basic")
                .card_types(vec![CardType::Land])
                .supertypes(vec![Supertype::Basic])
                .subtypes(vec![Subtype::Forest])
                .build()
        } else {
            let mut d = CardDefinitionBuilder::new(CardId::new(), "Helper")
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(1, 2));
            if let Some(pip) = mana {
                d = d.taps_for(pip);
            }
            d.build()
        }
    };
    let foe = g.create_object_from_definition(&make(None), B, Zone::Battlefield);
    g.tap(foe);
    let mut ready = g.clone();
    fund(&mut ready, price);
    assert!(alternative(&ready, id).is_none(), "opponent's permanent");
    let src = ready.create_object_from_definition(&make(None), A, Zone::Battlefield);
    let key = ready.object(src).unwrap().stable_id;
    assert_eq!(
        alternative(&ready, id).is_some(),
        border,
        "untapped permanent"
    );
    ready.tap(src);
    assert!(alternative(&ready, id).is_some());
    let mut off = ready.clone();
    off.turn.active_player = B;
    assert_eq!(alternative(&off, id).is_some(), instant);
    let mut busy = ready.clone();
    busy.push_to_stack(StackEntry::ability(foe, B, vec![Effect::gain_life(1)]));
    assert_eq!(alternative(&busy, id).is_some(), instant);
    let method = if border { "" } else { "Web-slinging" };
    if rule == "price" {
        let mut free = ready.clone();
        free_price(&mut free, id, Zone::Hand, src);
        let action_free = offers(&free, id)
            .into_iter()
            .find(|a| {
                matches!(
                    a,
                    LegalAction::CastSpell {
                        casting_method: CastingMethod::AlternativePrice { .. },
                        ..
                    }
                )
            })
            .expect("free alternative");
        action(&mut free, action_free);
        assert!(free.battlefield.contains(&src));
        assert_eq!(free.player(A).unwrap().life, 17);
        assert_eq!(
            free.player(A).unwrap().mana_pool.total(),
            price.len() as u32
        );
    }
    let spell = pay(&mut ready, id, method);
    let returned = ready.find_object_by_stable_id(key).unwrap();
    assert!(ready.player(A).unwrap().hand.contains(&returned));
    assert!(ready.battlefield.contains(&foe));
    if rule == "price" {
        assert_eq!(ready.player(A).unwrap().life, 17);
    }
    assert_eq!(
        UnifiedObjectSnapshot::from_object_id(&ready, spell)
            .unwrap()
            .mana_value(),
        def.card.mana_cost.as_ref().unwrap().mana_value()
    );
    if rule == "tap" || border {
        // The only source of the final mana is also the only eligible return.
        let (rest, last) = price.split_at(price.len() - 1);
        fund(&mut g, rest);
        let symbol = match last {
            "U" => ManaSymbol::Blue,
            "G" => ManaSymbol::Green,
            "R" => ManaSymbol::Red,
            "W" => ManaSymbol::White,
            "C" => ManaSymbol::Green,
            _ => unreachable!(),
        };
        let helper = g.create_object_from_definition(&make(Some(symbol)), A, Zone::Battlefield);
        let stable = g.object(helper).unwrap().stable_id;
        g.remove_summoning_sickness(helper);
        if !border {
            let mut pre = g.clone();
            ironsmith::special_actions::perform_activate_mana_ability(
                &mut pre,
                A,
                helper,
                0,
                &mut SelectFirstDecisionMaker,
            )
            .unwrap();
            assert!(
                pre.is_tapped(helper) && alternative(&pre, id).is_some(),
                "same mana helper tapped before casting"
            );
        }
        pay(&mut g, id, method);
        assert!(
            g.player(A)
                .unwrap()
                .hand
                .contains(&g.find_object_by_stable_id(stable).unwrap())
        );
    }
}
fn jump(c: &Case) {
    let mut g = game();
    let src = creature(&mut g, "Source", 1, 3);
    let def = if c.name == "Niv-Mizzet, Supreme" {
        g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        CardDefinitionBuilder::new(CardId::new(), "Two colors")
            .card_types(vec![CardType::Instant])
            .mana_cost(ManaCost::from_symbols(vec![
                ManaSymbol::Blue,
                ManaSymbol::Red,
            ]))
            .with_spell_effect(vec![Effect::gain_life(2)])
            .build()
    } else {
        c.def.clone()
    };
    let id = g.create_object_from_definition(&def, A, Zone::Graveyard);
    let key = g.object(id).unwrap().stable_id;
    let hand = g.create_object_from_definition(&cheap(), A, Zone::Hand);
    let discarded = g.object(hand).unwrap().stable_id;
    assert!(offers(&g, id).is_empty(), "no mana and no free price");
    free_price(&mut g, id, Zone::Graveyard, src);
    let mut none = g.clone();
    none.move_object_by_effect(hand, Zone::Exile).unwrap();
    assert!(offers(&none, id).is_empty(), "no discard available");
    let a = offers(&g, id)
        .into_iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::CastSpell {
                    casting_method: CastingMethod::AlternativePrice { .. },
                    ..
                }
            )
        })
        .expect("jump-start with an alternative price");
    action(&mut g, a);
    let spell = g.find_object_by_stable_id(key).unwrap();
    assert_eq!(g.stack.last().unwrap().object_id, spell);
    assert_eq!(g.object(spell).unwrap().mana_spent_to_cast.total(), 0);
    assert!(
        g.player(A)
            .unwrap()
            .graveyard
            .contains(&g.find_object_by_stable_id(discarded).unwrap())
    );
    g.push_to_stack(StackEntry::ability(
        src,
        B,
        vec![Effect::counter(ChooseSpec::SpecificObject(spell))],
    ));
    resolve_stack_entry(&mut g).unwrap();
    assert!(g.exile.contains(&g.find_object_by_stable_id(key).unwrap()));
}
fn renew(c: &Case) {
    let mut g = game();
    let body = creature(&mut g, "Target", 2, 2);
    let id = g.create_object_from_definition(&c.def, A, Zone::Graveyard);
    let land = CardDefinitionBuilder::new(CardId::new(), "Land")
        .card_types(vec![CardType::Land])
        .build();
    g.create_object_from_definition(&land, A, Zone::Graveyard);
    fund(&mut g, "CG");
    let a = ironsmith::compute_legal_actions(&g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id))
        .unwrap();
    action(&mut g, a);
    g.create_object_from_definition(&land, A, Zone::Graveyard);
    resolve_stack_entry(&mut g).unwrap();
    assert_eq!(g.counter_count(body, CounterType::PlusOnePlusOne), 2);
    g.create_object_from_definition(&land, A, Zone::Graveyard);
    assert_eq!(g.counter_count(body, CounterType::PlusOnePlusOne), 2);
}

fn naga(c: &Case, decline: bool) {
    struct Decline;
    impl ironsmith::DecisionMaker for Decline {}
    // Optional copy replacement offers the no-copy choice first.
    struct CopyTemplate;
    impl ironsmith::DecisionMaker for CopyTemplate {
        fn decide_options(
            &mut self,
            _: &GameState,
            ctx: &ironsmith::decisions::context::SelectOptionsContext,
        ) -> Vec<usize> {
            let option = ctx
                .options
                .iter()
                .find(|o| o.legal && o.description.contains("Template"))
                .expect("copy Template option");
            vec![option.index]
        }
    }
    let mut g = game();
    let orig = creature(&mut g, "Template", 3, 4);
    g.tap(orig);
    g.add_counters(orig, CounterType::PlusOnePlusOne, 2);
    let enter = |g: &mut GameState, reject: bool| {
        let in_hand = g.create_object_from_definition(&c.def, A, Zone::Hand);
        let stable = g.object(in_hand).unwrap().stable_id;
        let result = if reject {
            g.move_object_with_etb_processing_with_dm(in_hand, Zone::Battlefield, &mut Decline)
        } else {
            g.move_object_with_etb_processing_with_dm(in_hand, Zone::Battlefield, &mut CopyTemplate)
        }
        .unwrap();
        assert!(!result.pending && result.programs.is_empty());
        g.find_object_by_stable_id(stable).unwrap()
    };
    let source = enter(&mut g, decline);
    if decline {
        assert_eq!(g.current_toughness(source), Some(0));
        let stable = g.object(source).unwrap().stable_id;
        ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut TriggerQueue::new()).unwrap();
        assert!(
            g.player(A)
                .unwrap()
                .graveyard
                .contains(&g.find_object_by_stable_id(stable).unwrap())
        );
        return;
    }
    let check = |g: &GameState, id| {
        assert_eq!(g.current_name(id).as_deref(), Some("Template"));
        assert_eq!(g.current_power(id), Some(3));
        assert_eq!(g.current_toughness(id), Some(4));
        assert_eq!(g.counter_count(id, CounterType::PlusOnePlusOne), 0);
        assert!(!g.is_tapped(id));
    };
    check(&g, source);
    g.move_object_by_effect(orig, Zone::Exile).unwrap();
    g.tap(source);
    g.add_counters(source, CounterType::PlusOnePlusOne, 1);
    let next = enter(&mut g, false);
    check(&g, next);
    g.move_object_by_effect(next, Zone::Exile).unwrap();
    // A legendary companion can be changed by renew, but can't be its target.
    let d = CardDefinitionBuilder::new(CardId::new(), "Bystander")
        .card_types(vec![CardType::Creature])
        .supertypes(vec![Supertype::Legendary])
        .power_toughness(PowerToughness::fixed(1, 2))
        .build();
    let other = g.create_object_from_definition(&d, A, Zone::Battlefield);
    let id = g.create_object_from_definition(&c.def, A, Zone::Graveyard);
    fund(&mut g, "CCU");
    let a = ironsmith::compute_legal_actions(&g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id))
        .unwrap();
    action(&mut g, a);
    resolve_stack_entry(&mut g).unwrap();
    assert_eq!(g.counter_count(source, CounterType::PlusOnePlusOne), 2);
    check(&g, other);
}
pub(super) fn run(c: &Case) {
    let p: Vec<_> = c
        .scenario
        .trim_start_matches("shared:")
        .split(':')
        .collect();
    match p.as_slice() {
        ["Surge", rule, price, speed] => surge(c, rule, price, *speed == "i"),
        ["Web-slinging", rule, price, speed] => returned(c, rule, price, *speed == "i"),
        ["Mayhem", _, price, speed] => mayhem(c, price, *speed == "i"),
        ["land"] => mayhem(c, "", false),
        ["border"] => returned(c, "border", "C", false),
        ["jump"] => jump(c),
        ["renew"] => renew(c),
        ["naga"] => naga(c, false),
        ["decline"] => naga(c, true),
        _ => panic!("unexpected surge scenario"),
    }
}
