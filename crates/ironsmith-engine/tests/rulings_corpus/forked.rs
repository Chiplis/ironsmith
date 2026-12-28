//! Distinguish a spell, its cast triggers, and independently resolving copies.
use super::*;
use ironsmith::{
    Ability, AbilityKind, ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol,
    ObjectFilter, ObjectKind, PlayerFilter, PriorityLoopState, PriorityResponse, StackEntry,
    StaticAbility, Subtype, Target, TotalCost, TriggerQueue, Value,
    costs::Cost,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    decisions::context::{BooleanContext, DecisionContext, SelectOptionsContext, TargetsContext},
    game_loop::{
        CastStage, apply_decision_context_with_dm as auto,
        apply_priority_response_with_dm as answer, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    grant_registry::{GrantSource, PlayFromConstraints},
    triggers::Trigger,
};
use ironsmith_core::CoinFace::{Heads, Tails};
const GANDALF: &str = "Gandalf, Westward Voyager";
const KRARK: &str = "Krark, the Thumbless";
const TOMB: &str = "Tomb of Horrors Adventurer";
const VERAZOL: &str = "Verazol, the Split Current";
const STAFF: &str = "Twinning Staff";
const WILD: &str = "Wild-Magic Sorcerer";
struct Decide(bool);
impl DecisionMaker for Decide {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 && c.can_accept
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        c.options
            .iter()
            .filter(|o| o.legal)
            .take(c.min.max(1))
            .map(|o| o.index)
            .collect()
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        First.decide_targets(g, c)
    }
}
fn resolve(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(g, &mut Decide(yes))
        .unwrap()
        .expect_complete();
}
fn drain(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn grant(g: &mut GameState, id: ObjectId, p: PlayerId, zone: Zone) {
    let src = creature(g, "Permission", 1, 2);
    g.effect_store.grant_registry.grant_play_from_to_card(
        id,
        zone,
        p,
        PlayFromConstraints::default(),
        GrantSource::Effect {
            source_id: src,
            expires_end_of_turn: 2,
        },
    );
}
fn fund(g: &mut GameState, p: PlayerId, d: &CardDefinition) {
    for pip in d.card.mana_cost.as_ref().unwrap().pips() {
        let (mana, n) = match pip[0] {
            ManaSymbol::Generic(x) => (ManaSymbol::Colorless, u32::from(x)),
            other => (other, 1),
        };
        g.player_mut(p).unwrap().mana_pool.add(mana, n);
    }
}
fn perform(g: &mut GameState, a: LegalAction, x: u32, kick: bool) {
    let mut q = TriggerQueue::new();
    let mut s = PriorityLoopState::new(g.players_in_game());
    let mut out = answer(
        g,
        &mut q,
        &mut s,
        &PriorityResponse::PriorityAction(a),
        &mut First,
    )
    .unwrap();
    for _ in 0..30 {
        if s.pending_activation.is_none()
            && s.pending_cast.is_none()
            && s.pending_method_selection.is_none()
        {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = out else {
            panic!("payment interrupted")
        };
        let response = if matches!(&ctx,DecisionContext::Number(n) if n.is_x_value) {
            Some(PriorityResponse::XValue(x))
        } else if s
            .pending_cast
            .as_ref()
            .is_some_and(|p| p.stage == CastStage::ChoosingOptionalCosts)
        {
            Some(PriorityResponse::OptionalCosts(if kick {
                vec![(0, 1)]
            } else {
                vec![]
            }))
        } else {
            None
        };
        out = if let Some(r) = response {
            answer(g, &mut q, &mut s, &r, &mut First)
        } else {
            auto(g, &mut q, &mut s, &ctx, &mut First)
        }
        .unwrap();
    }
    assert!(
        s.pending_activation.is_none()
            && s.pending_cast.is_none()
            && s.pending_method_selection.is_none()
    );
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn cast(g: &mut GameState, p: PlayerId, d: &CardDefinition, x: u32, kick: bool) -> ObjectId {
    let id = g.create_object_from_definition(d, p, Zone::Hand);
    let stable = g.object(id).unwrap().stable_id;
    g.turn.priority_player = Some(p);
    let action = ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        .expect("payable spell");
    perform(g, action, x, kick);
    let id = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(id).unwrap().zone, Zone::Stack);
    id
}
fn cancel(g: &mut GameState, id: ObjectId) {
    let who = creature(g, "Intervention", 1, 2);
    g.push_to_stack(StackEntry::ability(
        who,
        B,
        vec![Effect::counter(ChooseSpec::SpecificObject(id))],
    ));
    resolve(g, false);
    // The countered spell and its surviving on-cast trigger share a source.
    assert!(!g.stack.iter().any(|e| !e.is_ability && e.object_id == id));
}
fn paid(g: &mut GameState, d: &CardDefinition, exile: bool) -> ObjectId {
    let zone = if exile { Zone::Exile } else { Zone::Hand };
    let id = g.create_object_from_definition(d, A, zone);
    if exile {
        grant(g, id, A, zone);
    }
    let key = g.object(id).unwrap().stable_id;
    fund(g, A, d);
    g.turn.priority_player = Some(A);
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        .expect("payable spell");
    perform(g, a, 0, false);
    g.find_object_by_stable_id(key).unwrap()
}
fn boon(name: &str, n: u32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Instant])
        .mana_cost(ManaCost::from_generic(n))
        .with_spell_effect(vec![Effect::gain_life(1)])
        .build()
}
fn body(name: &str) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Artifact, CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 3))
        .mana_cost(ManaCost::from_generic(1))
        .build()
}
fn prior(g: &mut GameState, exile: bool) {
    let id = paid(g, &boon("Previous", 1), exile);
    cancel(g, id);
    assert!(g.stack.is_empty());
}
fn flip(c: &Case) {
    let flips: &[bool] = match c.id {
        37544 => &[false],
        37545 => &[true],
        _ => &[false, true],
    };
    for &win in flips {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let mut d = CardDefinitionBuilder::new(CardId::new(), "Coin witness")
            .mana_cost(ManaCost::new())
            .card_types(vec![CardType::Instant])
            .with_spell_effect(vec![Effect::gain_life(2)]);
        if c.scenario == "flip" {
            d = d.with_ability(
                Ability::static_ability(StaticAbility::uncounterable()).in_zones(vec![Zone::Stack]),
            );
        }
        if c.scenario == "order" {
            let mut ability =
                Ability::triggered(Trigger::you_cast_this_spell(), vec![Effect::gain_life(1)]);
            ability.functional_zones = vec![Zone::Stack];
            d = d.with_ability(ability);
        }
        let d = d.build();
        let id = if c.scenario == "cast-copy" {
            let ex = g.create_object_from_definition(&d, A, Zone::Exile);
            g.push_to_stack(StackEntry::ability(
                src,
                A,
                vec![Effect::cast_encoded_card_copy(ex)],
            ));
            let mut q = TriggerQueue::new();
            let mut s = PriorityLoopState::new(g.players_in_game());
            for _ in 0..2 {
                answer(
                    &mut g,
                    &mut q,
                    &mut s,
                    &PriorityResponse::PriorityAction(LegalAction::PassPriority),
                    &mut Decide(true),
                )
                .unwrap();
            }
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            assert!(g.exile.contains(&ex));
            g.stack[0].object_id
        } else {
            cast(&mut g, A, &d, 0, false)
        };
        let key = g.object(id).unwrap().stable_id;
        if c.scenario == "order" {
            assert_eq!(g.stack.len(), 3);
            if (g.stack.last().unwrap().object_id == src) != win {
                g.stack.swap(1, 2);
            }
            g.force_next_coin_flip(Tails);
            resolve(&mut g, false);
            resolve(&mut g, false);
            assert!(g.stack.is_empty());
            assert_eq!(g.player(A).unwrap().life, 21);
            continue;
        }
        assert_eq!(g.stack.len(), 2);
        let gone = c.scenario == "gone";
        if gone {
            cancel(&mut g, id);
            assert_eq!(
                g.object(g.find_object_by_stable_id(key).unwrap())
                    .unwrap()
                    .zone,
                Zone::Graveyard,
                "counter control"
            );
        } else if c.scenario == "flip" {
            // The cant-effects tracker alone omits the spell's own static
            // ability. Resolve a counter attempt against the same spell.
            let mut control = g.clone();
            let who = creature(&mut control, "Intervention", 1, 2);
            control.push_to_stack(StackEntry::ability(
                who,
                B,
                vec![Effect::counter(ChooseSpec::SpecificObject(id))],
            ));
            resolve(&mut control, false);
            assert!(
                control
                    .stack
                    .iter()
                    .any(|e| !e.is_ability && e.object_id == id)
            );
        }
        g.force_next_coin_flip(if win { Heads } else { Tails });
        resolve(&mut g, false);
        assert_eq!(g.turn_store.turn_history.completed_coin_flip_count(A), 1);
        if win {
            assert_eq!(g.stack.len(), if gone { 1 } else { 2 });
            assert_ne!(g.stack.last().unwrap().object_id, id);
            assert_eq!(g.turn_store.turn_history.spells_cast_by_player(A), 1);
            resolve(&mut g, false);
            assert_eq!(g.player(A).unwrap().life, 22);
            if !gone {
                assert_eq!(g.stack[0].object_id, id);
                resolve(&mut g, false);
                assert_eq!(g.player(A).unwrap().life, 24);
            }
        } else {
            assert!(g.stack.is_empty());
            assert_eq!(g.player(A).unwrap().life, 20);
            if c.scenario == "cast-copy" {
                ironsmith::apply_state_based_actions(&mut g).unwrap();
                assert!(g.find_object_by_stable_id(key).is_none());
            } else {
                assert_eq!(
                    g.object(g.find_object_by_stable_id(key).unwrap())
                        .unwrap()
                        .zone,
                    if gone { Zone::Graveyard } else { Zone::Hand }
                );
            }
        }
    }
}
fn program(g: &mut GameState, src: ObjectId, i: usize, t: Option<ObjectId>) {
    let o = g.object(src).unwrap();
    let effects = match &o.abilities[i].kind {
        AbilityKind::Activated(a) => a.effects.clone(),
        AbilityKind::Triggered(a) => a.effects.clone(),
        _ => unreachable!(),
    };
    let mut e = StackEntry::ability(src, A, effects)
        .with_ability_index(i)
        .with_source_info(o.stable_id, o.name.to_string());
    if let Some(t) = t {
        e.targets.push(Target::Object(t));
    }
    g.push_to_stack(e);
}
fn triple() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g
}
fn reveal(c: &Case) {
    for (x, hits) in [(4, 2), (5, 0), (5, 1), (5, 2)] {
        let mut g = triple();
        g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let mut pending = vec![];
        for (i, p) in [B, PlayerId(2), A].into_iter().enumerate() {
            let d = if i < hits {
                body("Shared type")
            } else {
                boon("Other type", 2)
            };
            let id = g.create_object_from_definition(&d, p, Zone::Library);
            pending.push((p, g.object(id).unwrap().stable_id));
        }
        let d = CardDefinitionBuilder::new(CardId::new(), "Original artifact creature")
            .card_types(vec![CardType::Artifact, CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 4))
            .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::X]))
            .build();
        g.player_mut(A)
            .unwrap()
            .mana_pool
            .add(ManaSymbol::Colorless, x);
        let id = cast(&mut g, A, &d, x, false);
        assert_eq!(g.stack.len(), if x < 5 { 1 } else { 2 });
        if x < 5 {
            continue;
        }
        resolve(&mut g, false);
        for (p, key) in pending {
            let now = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(
                g.object(now).unwrap().zone,
                if (p == A) == (hits == 0) {
                    Zone::Hand
                } else {
                    Zone::Library
                }
            );
        }
        assert_eq!(g.stack.len(), if hits == 0 { 1 } else { 2 });
        if hits > 0 {
            let copy = g.stack[1].object_id;
            assert_ne!(copy, id);
            assert_eq!(g.object(copy).unwrap().name, d.card.name);
            assert_eq!(g.stack[1].x_value, Some(x));
            resolve(&mut g, false);
        }
        assert_eq!(g.stack[0].object_id, id);
    }
}
fn token(c: &Case) {
    let mut g = game();
    let name = c.name.as_str();
    let self_copy = matches!(name, "Combadge" | "Brass Knuckles");
    let direct = name == "Double Major";
    let src = if self_copy || direct {
        None
    } else {
        Some(g.create_object_from_definition(&c.def, A, Zone::Battlefield))
    };
    let subtype = match name {
        "Thurid, Mare of Destiny" => Subtype::Horse,
        "Double Down" => Subtype::Rogue,
        _ => Subtype::Wizard,
    };
    match name {
        TOMB => prior(&mut g, false),
        GANDALF => {
            g.create_object_from_definition(&body("Other"), B, Zone::Library);
        }
        VERAZOL => {
            g.add_counters(src.unwrap(), CounterType::PlusOnePlusOne, 4)
                .unwrap();
        }
        "Reflections of Littjara" => g.set_chosen_creature_type(src.unwrap(), subtype),
        _ => {}
    }
    let observer = CardDefinitionBuilder::new(CardId::new(), "Token observer")
        .card_types(vec![CardType::Enchantment])
        .with_trigger(
            Trigger::tokens_created(PlayerFilter::You, ObjectFilter::default(), false),
            vec![Effect::gain_life(1)],
        )
        .build();
    let watch = g.create_object_from_definition(&observer, A, Zone::Battlefield);
    let kindred = c.scenario == "kindred";
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Variable witness")
        .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::X]))
        .kicker(TotalCost::from_cost(Cost::life(2)))
        .subtypes(vec![subtype]);
    b = if kindred {
        b.card_types(vec![CardType::Kindred, CardType::Instant])
            .with_spell_effect(vec![Effect::gain_life(1)])
    } else {
        b.card_types(vec![CardType::Creature, CardType::Artifact])
            .power_toughness(PowerToughness::fixed(2, 3))
            .flying()
    };
    let d = if self_copy { c.def.clone() } else { b.build() };
    if c.scenario == "put" {
        let hand = g.create_object_from_definition(&d, A, Zone::Hand);
        let moved = g.move_object_by_effect(hand, Zone::Battlefield).unwrap();
        drain(&mut g);
        assert!(g.battlefield.contains(&moved));
        assert!(g.stack.is_empty());
    }
    let id = if self_copy {
        paid(&mut g, &d, false)
    } else {
        g.player_mut(A).unwrap().mana_pool.colorless = 5;
        cast(&mut g, A, &d, 5, true)
    };
    if kindred && name == "Thurid, Mare of Destiny" {
        assert_eq!(g.stack.len(), 1);
        return;
    }
    if direct {
        let id2 = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(id2, A).with_targets(vec![Target::Object(id)]));
    }
    if name == "Drafna, Founder of Lat-Nam" || name == "Lithoform Engine" {
        program(
            &mut g,
            src.unwrap(),
            if name == "Lithoform Engine" { 2 } else { 1 },
            Some(id),
        );
    }
    assert_eq!(g.stack.len(), 2);
    let cancel_first = c.scenario == "cancel-token";
    if cancel_first {
        cancel(&mut g, id);
    }
    resolve(&mut g, true);
    assert_eq!(g.stack.len(), if cancel_first { 1 } else { 2 });
    let copy = g.stack.last().unwrap();
    assert_ne!(copy.object_id, id);
    assert_eq!(copy.controller, A);
    if !self_copy {
        assert_eq!(copy.x_value, Some(5));
        assert!(copy.optional_costs_paid.was_kicked());
        assert_eq!(g.player(A).unwrap().life, 18);
    }
    resolve(&mut g, false);
    drain(&mut g);
    assert!(!g.stack.iter().any(|e| e.object_id == watch));
    if kindred {
        assert_eq!(g.player(A).unwrap().life, 19);
        return;
    }
    let tokens = g
        .battlefield
        .iter()
        .filter(|&&id| {
            g.object(id).unwrap().kind == ObjectKind::Token
                && g.object(id).unwrap().name == d.card.name
        })
        .count();
    assert_eq!(tokens, 1);
    if !cancel_first {
        assert_eq!(g.stack[0].object_id, id);
    }
    g.push_to_stack(StackEntry::ability(
        watch,
        A,
        vec![Effect::create_tokens(body("Control"), 1)],
    ));
    resolve(&mut g, false);
    drain(&mut g);
    assert!(g.stack.iter().any(|e| e.object_id == watch));
}
fn fork(c: &Case) {
    let name = c.name.as_str();
    let k = c.scenario.as_str();
    for kick in [false, true] {
        let mut g = game();
        let fork = name == "Fork";
        let source = if fork {
            None
        } else if name == "Storm King's Thunder" {
            let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.object_mut(id).unwrap().x_value = Some(3);
            g.push_to_stack(StackEntry::new(id, A).with_x(3));
            resolve(&mut g, false);
            None
        } else {
            Some(g.create_object_from_definition(&c.def, A, Zone::Battlefield))
        };
        if name == TOMB {
            prior(&mut g, false);
        }
        if name == VERAZOL {
            g.add_counters(source.unwrap(), CounterType::PlusOnePlusOne, 4)
                .unwrap();
        }
        let mut b = CardDefinitionBuilder::new(CardId::new(), "Copied witness")
            .card_types(vec![CardType::Instant])
            .mana_cost(ManaCost::from_symbols(vec![
                ManaSymbol::X,
                ManaSymbol::Blue,
                ManaSymbol::White,
            ]));
        b = if k == "buyback" {
            b.buyback(TotalCost::from_cost(Cost::life(2)))
        } else {
            b.kicker(TotalCost::from_cost(Cost::life(2)))
        };
        let action = match k {
            "mode" => Effect::choose_one(vec![
                ironsmith_core::EffectMode::new("One", vec![Effect::gain_life(1)]),
                ironsmith_core::EffectMode::new("Two", vec![Effect::gain_life(2)]),
            ]),
            "resolve-cost" => Effect::pay_life(2),
            _ => Effect::gain_life(Value::X),
        };
        let d = b.with_spell_effect(vec![action]).build();
        let p = if fork { B } else { A };
        let pool = &mut g.player_mut(p).unwrap().mana_pool;
        pool.blue = 1;
        pool.white = 1;
        pool.colorless = 3;
        let paid = kick || name == VERAZOL;
        let id = cast(&mut g, p, &d, 3, paid);
        assert_eq!(g.player(p).unwrap().life, if paid { 18 } else { 20 });
        let before = g.turn_store.turn_history.spells_cast_by_player(p);
        let mode = g.stack[0].chosen_modes.clone();
        if k == "mode" {
            assert_eq!(mode.as_ref().unwrap().len(), 1);
        }
        match name {
            "Fork" => {
                let f = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.push_to_stack(StackEntry::new(f, A).with_targets(vec![Target::Object(id)]));
            }
            "Mirrorpool" => program(&mut g, source.unwrap(), 2, Some(id)),
            STAFF | "Lithoform Engine" => program(&mut g, source.unwrap(), 1, Some(id)),
            "Cloven Casting" => g.player_mut(A).unwrap().mana_pool.colorless = 2,
            _ => {}
        }
        assert_eq!(g.stack.len(), 2);
        if k == "counter" {
            cancel(&mut g, id);
        }
        resolve(&mut g, true);
        let count = match name {
            "Storm King's Thunder" => 3,
            STAFF => 2,
            _ => 1,
        };
        assert_eq!(g.stack.len(), count + usize::from(k != "counter"));
        assert_eq!(g.turn_store.turn_history.spells_cast_by_player(p), before);
        if name == "Cloven Casting" {
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
        }
        if name == VERAZOL {
            assert_eq!(
                g.counter_count(source.unwrap(), CounterType::PlusOnePlusOne),
                2
            );
        }
        for _ in 0..count {
            let copy = g.stack.last().unwrap();
            assert_ne!(copy.object_id, id);
            assert_eq!(copy.controller, A);
            assert_eq!(copy.x_value, Some(3));
            assert_eq!(copy.chosen_modes, mode);
            if k != "buyback" {
                assert_eq!(copy.optional_costs_paid.was_kicked(), paid);
            }
            let before = g.player(A).unwrap().life;
            resolve(&mut g, false);
            let delta = match k {
                "mode" => mode.as_ref().unwrap()[0] as i32 + 1,
                "resolve-cost" => -2,
                _ => 3,
            };
            assert_eq!(g.player(A).unwrap().life, before + delta);
        }
        if k == "buyback" {
            ironsmith::apply_state_based_actions(&mut g).unwrap();
            assert!(g.player(A).unwrap().hand.is_empty());
            assert!(g.player(B).unwrap().hand.is_empty());
            resolve(&mut g, false);
            assert_eq!(g.player(B).unwrap().hand.len(), usize::from(kick));
        }
    }
}
fn flash(c: &Case) {
    let mut g = game();
    static EQUIP: std::sync::OnceLock<CardDefinition> = std::sync::OnceLock::new();
    let equipment = EQUIP.get_or_init(|| {
        subject(&json!({"route":"bonesplitter","faces":["Bonesplitter"]})).remove(0)
    });
    let src = g.create_object_from_definition(equipment, A, Zone::Battlefield);
    creature(&mut g, "Recipient", 1, 1);
    let mut test = boon("Sorcery", 1);
    test.card.card_types = vec![CardType::Sorcery];
    let id = g.create_object_from_definition(
        if c.name == "Gandalf the White" {
            equipment
        } else {
            &test
        },
        A,
        Zone::Hand,
    );
    g.player_mut(A).unwrap().mana_pool.colorless = 2;
    let offers = |g: &GameState| {
        let actions = ironsmith::compute_legal_actions(g, A).unwrap();
        (
            actions
                .iter()
                .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id)),
            actions
                .iter()
                .any(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==src)),
        )
    };
    assert_eq!(offers(&g), (true, true));
    g.turn.active_player = B;
    assert_eq!(offers(&g), (false, false));
    g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    assert_eq!(offers(&g), (true, false));
}
fn gandalf(c: &Case) {
    for variant in [false, true] {
        let mut g = game();
        if c.scenario == "death" {
            g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            let observer = CardDefinitionBuilder::new(CardId::new(), "Mortality")
                .card_types(vec![CardType::Enchantment])
                .with_trigger(
                    Trigger::dies(ObjectFilter::default().with_type(CardType::Creature)),
                    vec![Effect::gain_life(1)],
                )
                .build();
            let own = g.create_object_from_definition(&observer, A, Zone::Battlefield);
            let opp = g.create_object_from_definition(&observer, B, Zone::Battlefield);
            let mut d = body("Dying creature");
            if !variant {
                d.card.card_types = vec![CardType::Creature];
            }
            let id = g.create_object_from_definition(&d, B, Zone::Battlefield);
            g.move_object_by_effect(id, Zone::Graveyard).unwrap();
            drain(&mut g);
            assert_eq!(
                g.stack.iter().filter(|e| e.object_id == own).count(),
                if variant { 2 } else { 1 }
            );
            assert_eq!(g.stack.iter().filter(|e| e.object_id == opp).count(), 1);
        } else if c.scenario == "bottom" {
            for _ in 0..3 {
                g.create_object_from_definition(&body("Library"), A, Zone::Library);
            }
            let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            let key = g.object(id).unwrap().stable_id;
            g.move_object_by_effect(id, Zone::Graveyard).unwrap();
            drain(&mut g);
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g, variant);
            let new = g.find_object_by_stable_id(key).unwrap();
            if variant {
                assert_eq!(g.player(A).unwrap().library.first(), Some(&new));
            } else {
                assert!(g.player(A).unwrap().graveyard.contains(&new));
            }
        } else {
            let mut d = CardDefinitionBuilder::new(CardId::new(), "Victim")
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(1, 4));
            if variant {
                d = d.with_ability(Ability::static_ability(StaticAbility::indestructible()));
            }
            let victim = g.create_object_from_definition(&d.build(), B, Zone::Battlefield);
            if variant {
                g.mark_damage(victim, 2);
            }
            for _ in 0..5 {
                g.create_object_from_definition(&boon("Fuel", 1), A, Zone::Graveyard);
            }
            g.create_object_from_definition(&body("Other"), A, Zone::Graveyard);
            let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(id, A).with_targets(vec![Target::Object(victim)]));
            resolve(&mut g, false);
            assert_eq!(g.damage_on(victim), 4);
            assert_eq!(g.player(B).unwrap().life, if variant { 17 } else { 19 });
        }
    }
}
fn limited(c: &Case) {
    for n in [0, 1, 4] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        g.add_counters(src, CounterType::PlusOnePlusOne, if n == 0 { 4 } else { n })
            .unwrap();
        let d = CardDefinitionBuilder::new(CardId::new(), "Kicked")
            .card_types(vec![CardType::Instant])
            .mana_cost(ManaCost::new())
            .kicker(TotalCost::from_cost(Cost::life(2)))
            .with_spell_effect(vec![Effect::gain_life(3)])
            .build();
        cast(&mut g, A, &d, 0, true);
        assert_eq!(g.stack.len(), 2);
        if n == 0 {
            g.move_object_by_effect(src, Zone::Graveyard).unwrap();
        }
        resolve(&mut g, true);
        assert_eq!(g.stack.len(), if n == 4 { 2 } else { 1 });
        if n > 0 {
            assert_eq!(
                g.counter_count(src, CounterType::PlusOnePlusOne),
                if n == 4 { 2 } else { 1 }
            );
        }
    }
}
fn self_target(c: &Case) {
    struct Select(ObjectId);
    impl DecisionMaker for Select {
        fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
            c.can_accept
        }
        fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
            let chosen = Target::Object(self.0);
            assert!(
                c.requirements[0].legal_targets.contains(&chosen),
                "resolving Fork {chosen:?} absent from {:?}",
                c.requirements[0].legal_targets
            );
            vec![chosen]
        }
    }
    let mut g = game();
    let first = g.create_object_from_definition(&boon("Pending", 1), B, Zone::Stack);
    g.push_to_stack(StackEntry::new(first, B));
    let d = subject(&json!({"route":"counterspell","faces":["Counterspell"]})).remove(0);
    let id = g.create_object_from_definition(&d, B, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, B).with_targets(vec![Target::Object(first)]));
    let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(src, A).with_targets(vec![Target::Object(id)]));
    resolve_stack_entry_with(&mut g, &mut Select(src))
        .unwrap()
        .expect_complete();
    assert_eq!(g.stack[2].targets, vec![Target::Object(src)]);
    resolve(&mut g, false);
    assert_eq!(g.stack.len(), 2);
    assert_eq!(g.stack[1].object_id, id);
}
fn mastery(c: &Case) {
    for blocked in [true, false] {
        let mut g = game();
        let mut b = CardDefinitionBuilder::new(CardId::new(), "Life transfer")
            .card_types(vec![CardType::Instant])
            .mana_cost(ManaCost::new())
            .kicker(TotalCost::from_cost(Cost::life(2)))
            .with_spell_effect(vec![Effect::lose_life_target(1), Effect::gain_life(3)]);
        if blocked {
            b = b.with_ability(
                Ability::static_ability(StaticAbility::uncounterable()).in_zones(vec![Zone::Stack]),
            );
        }
        for _ in 0..2 {
            g.create_object_from_definition(&boon("Fuel", 0), A, Zone::Graveyard);
        }
        let id = cast(&mut g, B, &b.build(), 0, true);
        assert_eq!(g.stack[0].targets, vec![Target::Player(A)]);
        let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(src, A).with_targets(vec![Target::Object(id)]));
        resolve(&mut g, true);
        assert_eq!(g.stack.len(), 1);
        if blocked {
            assert_eq!(g.stack[0].object_id, id);
        } else {
            let copy = &g.stack[0];
            assert_ne!(copy.object_id, id);
            assert_eq!(copy.controller, A);
            assert!(copy.optional_costs_paid.was_kicked());
            assert_eq!(g.player(A).unwrap().life, 20);
            let target = copy.targets[0];
            resolve(&mut g, false);
            assert_eq!(
                g.player(A).unwrap().life,
                23 - i32::from(target == Target::Player(A))
            );
            assert_eq!(g.turn_store.turn_history.spells_cast_by_player(A), 0);
        }
    }
}
fn division(c: &Case) {
    use ironsmith::{
        TriggerEvent,
        effect::ChoiceCount,
        effects::DealDistributedDamageEffect,
        events::SpellCastEvent,
        game_state::{TargetAssignment, TargetDistribution},
    };
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    if c.name == GANDALF {
        g.create_object_from_definition(&boon("Instant", 2), B, Zone::Library);
    }
    if c.name == KRARK {
        g.force_next_coin_flip(Heads);
    }
    let spec = ChooseSpec::WithCount(Box::new(ChooseSpec::AnyTarget), ChoiceCount::exactly(2));
    let d = CardDefinitionBuilder::new(CardId::new(), "Divided variable spell")
        .card_types(vec![CardType::Instant])
        .mana_cost(ManaCost::from_generic(5))
        .with_spell_effect(vec![Effect::new(DealDistributedDamageEffect::new(
            3,
            spec.clone(),
        ))])
        .build();
    let id = g.create_object_from_definition(&d, A, Zone::Stack);
    g.object_mut(id).unwrap().x_value = Some(3);
    let mut e = StackEntry::new(id, A)
        .with_x(3)
        .with_targets(vec![Target::Player(A), Target::Player(B)]);
    e.target_assignments = vec![TargetAssignment {
        spec: spec.clone(),
        range: 0..2,
    }];
    e.target_distributions = vec![TargetDistribution {
        spec,
        range: 0..2,
        allocations: vec![(Target::Player(A), 1), (Target::Player(B), 2)],
    }];
    g.push_to_stack(e);
    let event = TriggerEvent::new(
        SpellCastEvent::from_completed_cast(id, A, Zone::Hand, &g),
        Default::default(),
    );
    g.queue_trigger_event(event.provenance(), event);
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    if c.name == STAFF {
        program(&mut g, src, 1, Some(id));
    }
    assert_eq!(g.stack.len(), 2);
    resolve(&mut g, true);
    assert_eq!(g.stack.len(), if c.name == STAFF { 3 } else { 2 });
    assert_ne!(g.stack[1].object_id, id);
    assert_eq!(
        g.stack[1].target_distributions[0].allocations,
        g.stack[0].target_distributions[0].allocations
    );
    resolve(&mut g, false);
    assert_eq!(
        (g.player(A).unwrap().life, g.player(B).unwrap().life),
        (19, 18)
    );
}
fn storm(c: &Case) {
    let mut g = game();
    if c.scenario == "haze" {
        let old = creature(&mut g, "Early", 1, 2);
        let mut card = g.create_object_from_definition(&c.def, A, Zone::Hand);
        let key = g.object(card).unwrap().stable_id;
        for earlier in 0..3 {
            let pool = &mut g.player_mut(A).unwrap().mana_pool;
            pool.red = 1;
            pool.colorless = 3;
            let a = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==card))
                .unwrap();
            perform(&mut g, a, 0, true);
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g, false);
            assert_eq!(g.stack.len(), 1 + earlier);
            while !g.stack.is_empty() {
                resolve(&mut g, false);
            }
            card = g.find_object_by_stable_id(key).unwrap();
            assert!(g.player(A).unwrap().hand.contains(&card));
            g.turn.priority_player = Some(A);
        }
        let late = creature(&mut g, "Late", 1, 2);
        assert_eq!(g.calculated_power(old), Some(7));
        assert_eq!(g.calculated_power(late), Some(1));
        return;
    }
    prior(&mut g, true);
    prior(&mut g, false);
    if c.scenario == "shards" {
        let id = paid(&mut g, &c.def, false);
        assert_eq!(g.stack.len(), 2);
        let extra = paid(&mut g, &boon("Response", 1), false);
        assert_eq!(g.stack.last().unwrap().object_id, extra);
        resolve(&mut g, false);
        cancel(&mut g, id);
        resolve(&mut g, false);
        assert_eq!(g.stack.len(), 2);
        for _ in 0..2 {
            assert!(!g.stack.last().unwrap().is_ability);
            resolve(&mut g, false);
        }
        assert!(g.stack.is_empty());
        return;
    }
    if c.name == "Crackling Spellslinger" {
        if c.scenario == "cast" {
            let hand = g.create_object_from_definition(&c.def, A, Zone::Hand);
            g.move_object_by_effect(hand, Zone::Battlefield).unwrap();
            drain(&mut g);
            assert!(g.stack.is_empty());
        }
        paid(&mut g, &c.def, true);
        resolve(&mut g, false);
        drain(&mut g);
        assert_eq!(g.stack.len(), 1);
        resolve(&mut g, false);
    } else {
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        if c.name == "Ral, Crackling Wit" {
            for _ in 0..4 {
                g.create_object_from_definition(&body("Draw"), A, Zone::Library);
            }
            program(&mut g, id, 3, None);
            resolve(&mut g, false);
            g.move_object_by_effect(id, Zone::Graveyard).unwrap();
        }
    }
    let n = if c.name == "Crackling Spellslinger" {
        3
    } else {
        2
    };
    let twice = c.scenario == "double";
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Storm witness")
        .card_types(vec![CardType::Instant])
        .mana_cost(ManaCost::new())
        .with_spell_effect(vec![Effect::gain_life(1)]);
    if twice {
        b = b.storm();
    }
    let id = cast(&mut g, A, &b.build(), 0, false);
    assert_eq!(g.stack.len(), if twice { 3 } else { 2 });
    assert_eq!(g.turn_store.turn_history.spells_cast_by_player(A), n + 1);
    cancel(&mut g, id);
    for _ in 0..if twice { 2 } else { 1 } {
        let before = g.stack.len();
        resolve(&mut g, false);
        assert_eq!(g.stack.len(), before - 1 + n as usize);
        let copy = g.stack.last().unwrap().object_id;
        cancel(&mut g, copy);
        for _ in 1..n {
            assert!(!g.stack.last().unwrap().is_ability);
            resolve(&mut g, false);
        }
    }
    assert_eq!(
        g.player(A).unwrap().life,
        20 + (n as i32 - 1) * if twice { 2 } else { 1 }
    );
    assert_eq!(g.turn_store.turn_history.spells_cast_by_player(A), n + 1);
    if !twice {
        let next = CardDefinitionBuilder::new(CardId::new(), "Next storm")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(1, 1))
            .mana_cost(ManaCost::new())
            .storm()
            .build();
        cast(&mut g, A, &next, 0, false);
        assert_eq!(g.stack.len(), 2);
        resolve(&mut g, false);
        assert_eq!(g.stack.len(), 2 + n as usize);
    }
}
fn cascade(c: &Case) {
    let mut g = game();
    let name = c.name.as_str();
    let k = c.scenario.as_str();
    if k == "prior" {
        prior(&mut g, name == WILD);
    } else if name == WILD {
        prior(&mut g, false);
    }
    let src = match name {
        "Maelstrom Wanderer" => None,
        "Aurora Phoenix" => Some(g.create_object_from_definition(&c.def, A, Zone::Graveyard)),
        _ => Some(g.create_object_from_definition(&c.def, A, Zone::Battlefield)),
    };
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Cascade witness")
        .mana_cost(ManaCost::from_generic(7));
    if matches!(name, "Aurora Phoenix" | "Maelstrom Nexus") && k != "prior" {
        b = b.cascade();
    }
    if matches!(name, "Sloppity Bilepiper" | "Flamekin Herald") {
        b = b
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 3))
            .supertypes(vec![ironsmith::Supertype::Legendary]);
    } else if name == "Wildsear, Scouring Maw" {
        b = b.card_types(vec![CardType::Enchantment]);
    } else {
        b = b
            .card_types(vec![CardType::Instant])
            .with_spell_effect(vec![Effect::gain_life(4)]);
    }
    if k == "sac" {
        b = b.additional_cost(TotalCost::from_cost(Cost::sacrifice(
            ObjectFilter::specific(src.unwrap()).in_zone(Zone::Battlefield),
        )));
    }
    let d = if matches!(name, "Maelstrom Wanderer" | "The First Sliver") {
        c.def.clone()
    } else {
        b.build()
    };
    if matches!(
        name,
        "Sloppity Bilepiper" | "Dark Apostle" | "Yidris, Maelstrom Wielder"
    ) {
        for _ in 0..if c.id == 76431 { 1 } else { 2 } {
            if name.starts_with("Yidris") {
                use ironsmith::{
                    TriggerEvent, check_triggers,
                    events::{DamageEvent, DamageTarget, EventCause},
                };
                let id = src.unwrap();
                let event = TriggerEvent::new_with_provenance(
                    DamageEvent::with_cause(
                        id,
                        DamageTarget::Player(B),
                        5,
                        true,
                        EventCause::combat_damage(id),
                    ),
                    Default::default(),
                );
                let mut q = TriggerQueue::new();
                for t in check_triggers(&g, &event) {
                    if t.source == id {
                        q.add(t);
                    }
                }
                assert_eq!(q.entries.len(), 1);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            } else {
                program(&mut g, src.unwrap(), 0, None);
            }
            resolve(&mut g, false);
        }
        if c.id != 76430 {
            g.move_object_by_effect(src.unwrap(), Zone::Graveyard)
                .unwrap();
        }
    }
    if name == WILD && k == "cascade" {
        g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    }
    let id = if name == "Flamekin Herald" {
        let id = g.create_object_from_definition(&d, A, Zone::Hand);
        g.set_as_commander(id, A);
        fund(&mut g, A, &d);
        let a = ironsmith::compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
            .unwrap();
        perform(&mut g, a, 0, false);
        g.stack[0].object_id
    } else {
        paid(&mut g, &d, name == WILD)
    };
    if k == "sac" || k == "prior" {
        if k == "sac" {
            assert!(!g.battlefield.contains(&src.unwrap()));
        }
        assert_eq!(g.stack.len(), 1);
        return;
    }
    if k == "remove" {
        g.move_object_by_effect(src.unwrap(), Zone::Graveyard)
            .unwrap();
    }
    if k == "phoenix" {
        assert_eq!(g.stack.len(), 3);
        let phoenix = src.unwrap();
        let key = g.object(phoenix).unwrap().stable_id;
        for top in [true, false] {
            let mut h = g.clone();
            if (h.stack[2].object_id == phoenix) != top {
                h.stack.swap(1, 2);
            }
            h.create_object_from_definition(&body("Hit"), A, Zone::Library);
            resolve(&mut h, true);
            let zone = |g: &GameState| {
                g.object(g.find_object_by_stable_id(key).unwrap())
                    .unwrap()
                    .zone
            };
            assert_eq!(zone(&h), if top { Zone::Hand } else { Zone::Graveyard });
            if !top {
                resolve(&mut h, false);
                resolve(&mut h, true);
                assert_eq!(zone(&h), Zone::Hand);
            }
        }
        return;
    }
    let count = if matches!(k, "remove" | "second") || c.id == 76431 {
        1
    } else {
        2
    };
    assert_eq!(g.stack.len(), count + 1, "independent cascade triggers");
    for step in 0..count {
        let test = if k == "second" {
            c.def.clone()
        } else {
            boon(
                "Hit",
                if step == 0 {
                    1
                } else {
                    d.card.mana_value() - 1
                },
            )
        };
        let hit = g.create_object_from_definition(&test, A, Zone::Library);
        let key = g.object(hit).unwrap().stable_id;
        resolve(&mut g, true);
        drain(&mut g);
        assert_eq!(g.stack.len(), 1 + count - step);
        assert_eq!(
            g.stack.last().unwrap().object_id,
            g.find_object_by_stable_id(key).unwrap()
        );
        resolve(&mut g, false);
    }
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.stack[0].object_id, id);
}
fn staff(c: &Case) {
    for n in 1..=3 {
        let mut g = game();
        let mut src = None;
        for _ in 0..n {
            src = Some(g.create_object_from_definition(&c.def, A, Zone::Battlefield));
        }
        let id = paid(&mut g, &boon("Original", 0), false);
        g.push_to_stack(StackEntry::ability(
            src.unwrap(),
            A,
            vec![Effect::copy_spell_n(ChooseSpec::SpecificObject(id), 2)],
        ));
        resolve(&mut g, false);
        assert_eq!(g.stack.len(), 3 + n);
        assert_eq!(g.turn_store.turn_history.spells_cast_by_player(A), 1);
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "cast-copy" | "flip" | "gone" | "order" => flip(c),
        "counter" | "cost" | "mode" | "buyback" | "resolve-cost" => fork(c),
        "token" | "cancel-token" | "kindred" | "put" => token(c),
        "flash" => flash(c),
        "reveal" => reveal(c),
        "excess" | "death" | "bottom" => gandalf(c),
        "limited" => limited(c),
        "mastery" => mastery(c),
        "self" => self_target(c),
        "storm" | "double" | "haze" | "shards" | "cast" => storm(c),
        "divide" => division(c),
        "staff" => staff(c),
        "cascade" | "sac" | "remove" | "prior" | "second" | "phoenix" => cascade(c),
        _ => unreachable!(),
    }
}
