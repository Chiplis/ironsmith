//! Strict canonical spells whose later effects read targets, costs, or earlier outcomes.
use ironsmith::cards::builders::CardDefinitionBuilder;
use ironsmith::decision::{
    DecisionMaker, GameProgress, LegalAction, SelectFirstDecisionMaker, compute_legal_actions,
};
use ironsmith::decisions::context::{
    BooleanContext, NumberContext, SelectObjectsContext, TargetsContext,
};
use ironsmith::game_loop::{
    PriorityLoopState, PriorityResponse, advance_priority_with_dm, apply_decision_context_with_dm,
    apply_priority_response_with_dm, resolve_stack_entry_with,
};
use ironsmith::game_state::Target;
use ironsmith::mana::{ManaCost, ManaSymbol};
use ironsmith::triggers::TriggerQueue;
use ironsmith::{CardDefinition, CardId, CardType, GameState, ObjectId, PlayerId, Subtype, Zone};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;

#[derive(Default)]
struct Choices {
    targets: Vec<Target>,
    sacrifice: usize,
    accept_optional: bool,
    prefer_alternate: bool,
    x: u32,
    trace: Vec<Value>,
}
impl DecisionMaker for Choices {
    fn decide_number(&mut self, _: &GameState, ctx: &NumberContext) -> u32 {
        let selected = if ctx.is_x_value {
            self.x.clamp(ctx.min, ctx.max)
        } else {
            ctx.min
        };
        self.trace.push(json!({"choice":"number","description":ctx.description,"min":ctx.min,"max":ctx.max,"selected":selected,"is_x":ctx.is_x_value}));
        selected
    }
    fn decide_boolean(&mut self, _: &GameState, ctx: &BooleanContext) -> bool {
        let selected = self.sacrifice > 0 || self.accept_optional;
        self.trace
            .push(json!({"choice":"boolean","description":ctx.description,"selected":selected}));
        selected
    }
    fn decide_targets(&mut self, game: &GameState, ctx: &TargetsContext) -> Vec<Target> {
        let mut result = Vec::new();
        for requirement in &ctx.requirements {
            let chosen: Vec<_> = self
                .targets
                .iter()
                .copied()
                .filter(|t| requirement.legal_targets.contains(t))
                .take(requirement.max_targets.unwrap_or(self.targets.len()))
                .collect();
            if chosen.len() < requirement.min_targets {
                return SelectFirstDecisionMaker.decide_targets(game, ctx);
            }
            result.extend(chosen);
        }
        self.trace.push(json!({"choice":"targets","requirements":format!("{:?}",ctx.requirements),"selected":format!("{result:?}")}));
        result
    }
    fn decide_objects(&mut self, _: &GameState, ctx: &SelectObjectsContext) -> Vec<ObjectId> {
        let result: Vec<_> = ctx
            .candidates
            .iter()
            .filter(|c| c.legal)
            .take(
                self.sacrifice
                    .max(ctx.min)
                    .min(ctx.max.unwrap_or(usize::MAX)),
            )
            .map(|c| c.id)
            .collect();
        self.trace.push(json!({"choice":"objects","description":ctx.description,"minimum":ctx.min,"maximum":ctx.max,"selected":result.iter().map(|id|format!("{id:?}")).collect::<Vec<_>>()}));
        result
    }
}
fn setup() -> GameState {
    setup_players(2)
}
fn setup_players(players: usize) -> GameState {
    let mut game = GameState::new(
        ["Alice", "Bob", "Cara"][..players]
            .iter()
            .map(|s| s.to_string())
            .collect(),
        20,
    );
    game.set_random_seed(71757432704846);
    game.turn.turn_number = 3;
    game.turn.phase = ironsmith::Phase::FirstMain;
    game.turn.step = None;
    game.turn.active_player = PlayerId(0);
    game.turn.priority_player = Some(PlayerId(0));
    for symbol in [
        ManaSymbol::White,
        ManaSymbol::Blue,
        ManaSymbol::Black,
        ManaSymbol::Red,
        ManaSymbol::Green,
        ManaSymbol::Colorless,
    ] {
        game.player_mut(PlayerId(0))
            .unwrap()
            .mana_pool
            .add(symbol, 12);
    }
    game
}
fn creature(power: i32, spirit: bool) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Reference creature")
        .card_types(vec![CardType::Creature])
        .subtypes(if spirit {
            vec![Subtype::Spirit]
        } else {
            vec![]
        })
        .power_toughness(ironsmith::PowerToughness::fixed(power, 6))
        .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Generic(2)]))
        .build()
}
fn announce(
    game: &mut GameState,
    source: ObjectId,
    activate: bool,
    dm: &mut Choices,
) -> Result<Value, String> {
    let action = compute_legal_actions(game, PlayerId(0)).expect("fixture has complete replacement state")
        .into_iter()
        .find(|a| {
            if activate {
                matches!(a,LegalAction::ActivateAbility{source:id,..} if *id==source)
            } else {
                matches!(a,LegalAction::CastSpell{spell_id,casting_method,..} if *spell_id==source && (!dm.prefer_alternate || casting_method.is_alternative()))
            }
        })
        .ok_or("no legal requested action")?;
    let selected = format!("{action:?}");
    let mut queue = TriggerQueue::new();
    let mut state = PriorityLoopState::new(game.players_in_game());
    let mut progress = apply_priority_response_with_dm(
        game,
        &mut queue,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        dm,
    )
    .map_err(|e| e.to_string())?;
    for _ in 0..32 {
        if state.pending_cast.is_none()
            && state.pending_activation.is_none()
            && !game.stack.is_empty()
        {
            return Ok(
                json!({"action":selected,"mana_spent":72-game.player(PlayerId(0)).unwrap().mana_pool.total(),"stack_targets":format!("{:?}",game.stack.last().unwrap().targets),"choices":dm.trace}),
            );
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            return Err(format!("announcement stalled:{progress:?}"));
        };
        progress = apply_decision_context_with_dm(game, &mut queue, &mut state, &ctx, dm)
            .map_err(|e| e.to_string())?;
    }
    Err("announcement budget".into())
}
fn finish(game: &mut GameState, dm: &mut Choices) -> Result<(), String> {
    let mut queue = TriggerQueue::new();
    for _ in 0..32 {
        advance_priority_with_dm(game, &mut queue, dm).map_err(|e| e.to_string())?;
        if game.stack.is_empty() {
            return Ok(());
        }
        resolve_stack_entry_with(game, dm).map_err(|e| e.to_string())?.expect_complete();
    }
    Err("resolution budget".into())
}
fn power(def: &CardDefinition, p: i32) -> Result<(Value, Value), String> {
    let mut game = setup();
    let target =
        game.create_object_from_definition(&creature(p, false), PlayerId(0), Zone::Battlefield);
    let activated = def.name() == "Wine of Blood and Iron";
    let source = game.create_object_from_definition(
        def,
        PlayerId(0),
        if activated {
            Zone::Battlefield
        } else {
            Zone::Hand
        },
    );
    let mut dm = Choices {
        targets: vec![Target::Object(target)],
        ..Default::default()
    };
    let evidence = announce(&mut game, source, activated, &mut dm)?;
    let error = finish(&mut game, &mut dm).err();
    Ok((
        json!({"resolution_error":error,"target_power":game.calculated_power(target),"target_toughness":game.calculated_toughness(target)}),
        evidence,
    ))
}
fn greed(def: &CardDefinition, sacrificed: usize) -> Result<(Value, Value), String> {
    let mut game = setup();
    let spirit = creature(2, true);
    for _ in 0..3 {
        game.create_object_from_definition(&spirit, PlayerId(0), Zone::Battlefield);
    }
    let source = game.create_object_from_definition(def, PlayerId(0), Zone::Hand);
    let mut dm = Choices {
        targets: vec![Target::Player(PlayerId(1))],
        sacrifice: sacrificed,
        ..Default::default()
    };
    let mut evidence = announce(&mut game, source, false, &mut dm)?;
    let paid = 3 - game
        .battlefield
        .iter()
        .filter(|id| {
            game.object(**id)
                .is_some_and(|o| o.name == "Reference creature")
        })
        .count();
    evidence["spirits_sacrificed_during_announcement"] = json!(paid);
    if paid != sacrificed {
        return Err(format!(
            "requested sacrifice{sacrificed}, paid{paid};{evidence}"
        ));
    }
    let error = finish(&mut game, &mut dm).err();
    Ok((
        json!({"resolution_error":error,"alice_life":game.player(PlayerId(0)).unwrap().life,"bob_life":game.player(PlayerId(1)).unwrap().life}),
        evidence,
    ))
}
fn rebirth(def: &CardDefinition, n: usize) -> Result<(Value, Value), String> {
    let mut game = setup();
    let token = creature(2, false);
    for i in 0..n {
        game.create_object_from_definition(&token, PlayerId((i % 2) as u8), Zone::Battlefield);
    }
    let source = game.create_object_from_definition(def, PlayerId(0), Zone::Hand);
    let mut dm = Choices::default();
    let evidence = announce(&mut game, source, false, &mut dm)?;
    let error = finish(&mut game, &mut dm).err();
    let horrors:Vec<_>=game.battlefield.iter().filter(|id|game.object(**id).is_some_and(|o|o.kind==ironsmith::object::ObjectKind::Token&&o.subtypes.contains(&Subtype::Horror))).map(|id|json!({"power":game.calculated_power(*id),"toughness":game.calculated_toughness(*id)})).collect();
    let remaining = game
        .battlefield
        .iter()
        .filter(|id| {
            game.object(**id)
                .is_some_and(|o| o.name == "Reference creature")
        })
        .count();
    Ok((
        json!({"resolution_error":error,"original_creatures_remaining":remaining,"living_horrors":horrors}),
        evidence,
    ))
}
fn record(
    rows: &mut Vec<Value>,
    card: &str,
    scenario: Value,
    expected: Value,
    result: Result<(Value, Value), String>,
) {
    let (status, actual, evidence) = match result {
        Ok((actual, evidence)) => (
            if actual == expected {
                "expected_result_observed"
            } else if !actual["resolution_error"].is_null() {
                "resolution_failed"
            } else {
                "semantic_mismatch"
            },
            actual,
            evidence,
        ),
        Err(error) => (
            "fixture_or_announcement_error",
            json!({"error":error}),
            Value::Null,
        ),
    };
    rows.push(json!({"card":card,"scenario":scenario,"status":status,"expected":expected,"actual":actual,"fixture_evidence":evidence}));
}
fn hash(path: &std::path::Path) -> String {
    Sha256::digest(std::fs::read(path).unwrap())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn rite(def: &CardDefinition, counters: u32) -> Result<(Value, Value), String> {
    let mut game = setup();
    let target =
        game.create_object_from_definition(&creature(2, false), PlayerId(1), Zone::Battlefield);
    game.add_counters(target, ironsmith::CounterType::PlusOnePlusOne, counters);
    let stable = game.object(target).unwrap().stable_id;
    let source = game.create_object_from_definition(def, PlayerId(0), Zone::Hand);
    let mut dm = Choices {
        targets: vec![Target::Object(target)],
        ..Default::default()
    };
    let evidence = announce(&mut game, source, false, &mut dm)?;
    let error = finish(&mut game, &mut dm).err();
    let zone = game
        .find_object_by_stable_id(stable)
        .and_then(|id| game.object(id))
        .map(|o| format!("{:?}", o.zone));
    let snakes = game
        .battlefield
        .iter()
        .filter(|id| {
            game.object(**id).is_some_and(|o| {
                o.kind == ironsmith::object::ObjectKind::Token
                    && o.subtypes.contains(&Subtype::Snake)
            })
        })
        .count();
    Ok((
        json!({"resolution_error":error,"target_zone":zone,"snake_tokens":snakes}),
        evidence,
    ))
}
fn lisette(
    def: &CardDefinition,
    revitalize: &CardDefinition,
    accept: bool,
) -> Result<(Value, Value), String> {
    let mut game = setup();
    let source = game.create_object_from_definition(def, PlayerId(0), Zone::Battlefield);
    let friend =
        game.create_object_from_definition(&creature(2, false), PlayerId(0), Zone::Battlefield);
    let filler = CardDefinitionBuilder::new(CardId::new(), "Life trigger library")
        .card_types(vec![CardType::Land])
        .build();
    for _ in 0..8 {
        game.create_object_from_definition(&filler, PlayerId(0), Zone::Library);
    }
    let spell = game.create_object_from_definition(revitalize, PlayerId(0), Zone::Hand);
    let mut dm = Choices {
        accept_optional: accept,
        ..Default::default()
    };
    let mut evidence = announce(&mut game, spell, false, &mut dm)?;
    let error = finish(&mut game, &mut dm).err();
    evidence["resolution_choices"] = json!(dm.trace);
    evidence["total_mana_spent"] = json!(72 - game.player(PlayerId(0)).unwrap().mana_pool.total());
    let counters =
        [source, friend].map(|id| game.counter_count(id, ironsmith::CounterType::PlusOnePlusOne));
    let trample = [source, friend].map(|id| {
        game.object_has_static_ability_id(id, ironsmith::static_abilities::StaticAbilityId::Trample)
    });
    Ok((
        json!({"resolution_error":error,"life":game.player(PlayerId(0)).unwrap().life,"cards_drawn":game.player(PlayerId(0)).unwrap().hand.len(),"creature_counters":counters,"creatures_have_trample":trample}),
        evidence,
    ))
}
fn ebony(def: &CardDefinition, roll: u32, accept: bool) -> Result<(Value, Value), String> {
    let mut game = setup();
    game.force_next_die_roll(roll);
    let source = game.create_object_from_definition(def, PlayerId(0), Zone::Battlefield);
    let mut dm = Choices {
        accept_optional: accept,
        ..Default::default()
    };
    let mut evidence = announce(&mut game, source, true, &mut dm)?;
    let error = finish(&mut game, &mut dm).err();
    evidence["resolution_choices"] = json!(dm.trace);
    evidence["recorded_die_rolls"] = json!(
        game.turn_store
            .turn_history
            .die_rolls_this_turn
            .get(&PlayerId(0))
    );
    Ok((
        json!({"resolution_error":error,"power":game.calculated_power(source),"toughness":game.calculated_toughness(source),"flying":game.object_has_static_ability_id(source,ironsmith::static_abilities::StaticAbilityId::Flying)}),
        evidence,
    ))
}
fn prairie(def: &CardDefinition, n: u32, activate: bool) -> Result<(Value, Value), String> {
    let mut game = setup();
    let source = game.create_object_from_definition(def, PlayerId(0), Zone::Battlefield);
    let target =
        game.create_object_from_definition(&creature(2, false), PlayerId(0), Zone::Battlefield);
    let mut dm = Choices::default();
    let evidence = if activate {
        announce(&mut game, source, true, &mut dm)?
    } else {
        json!({"control":"no replacement activation"})
    };
    let mut error = finish(&mut game, &mut dm).err();
    let followed = error.is_none();
    if followed {
        game.push_to_stack(ironsmith::game_state::StackEntry::ability(
            source,
            PlayerId(0),
            vec![ironsmith::Effect::put_counters(
                ironsmith::CounterType::PlusOnePlusOne,
                n as i32,
                ironsmith::target::ChooseSpec::SpecificObject(target),
            )],
        ));
        error = finish(&mut game, &mut dm).err();
    }
    Ok((
        json!({"resolution_error":error,"counter_effect_executed":followed,"target_counters":game.counter_count(target,ironsmith::CounterType::PlusOnePlusOne)}),
        evidence,
    ))
}
fn opportunity(def: &CardDefinition, foods: usize, accept: bool) -> Result<(Value, Value), String> {
    let mut game = setup();
    let food = CardDefinitionBuilder::new(CardId::new(), "Sacrificable Food fixture")
        .card_types(vec![CardType::Artifact])
        .subtypes(vec![Subtype::Food])
        .build();
    for _ in 0..foods {
        game.create_object_from_definition(&food, PlayerId(0), Zone::Battlefield);
    }
    let source = game.create_object_from_definition(def, PlayerId(0), Zone::Hand);
    let mut dm = Choices {
        sacrifice: if accept { 2 } else { 0 },
        accept_optional: accept,
        ..Default::default()
    };
    let mut evidence = announce(&mut game, source, false, &mut dm)?;
    let error = finish(&mut game, &mut dm).err();
    evidence["resolution_choices"] = json!(dm.trace);
    let subtype_count = |subtype| {
        game.battlefield
            .iter()
            .filter(|id| {
                game.object(**id).is_some_and(|o| {
                    o.kind == ironsmith::object::ObjectKind::Token && o.subtypes.contains(&subtype)
                })
            })
            .count()
    };
    let remaining = game
        .battlefield
        .iter()
        .filter(|id| {
            game.object(**id)
                .is_some_and(|o| o.name == "Sacrificable Food fixture")
        })
        .count();
    Ok((
        json!({"resolution_error":error,"initial_foods_remaining":remaining,"food_tokens_created":subtype_count(Subtype::Food),"giant_tokens_created":subtype_count(Subtype::Giant)}),
        evidence,
    ))
}
fn evershrike(
    def: &CardDefinition,
    aura: &CardDefinition,
    x: u32,
    accept: bool,
    has_aura: bool,
) -> Result<(Value, Value), String> {
    let mut game = setup();
    let source = game.create_object_from_definition(def, PlayerId(0), Zone::Graveyard);
    let stable = game.object(source).unwrap().stable_id;
    let aura_stable = if has_aura {
        let id = game.create_object_from_definition(aura, PlayerId(0), Zone::Hand);
        Some(game.object(id).unwrap().stable_id)
    } else {
        None
    };
    let mut dm = Choices {
        x,
        accept_optional: accept,
        sacrifice: usize::from(accept),
        ..Default::default()
    };
    let mut evidence = announce(&mut game, source, true, &mut dm)?;
    if evidence["mana_spent"] != json!(x + 2) {
        return Err(format!("wrong X payment:{evidence}"));
    }
    let error = finish(&mut game, &mut dm).err();
    evidence["resolution_choices"] = json!(dm.trace);
    let current = game
        .find_object_by_stable_id(stable)
        .ok_or("missing source")?;
    let attachment = aura_stable
        .and_then(|s| game.find_object_by_stable_id(s))
        .and_then(|id| game.object(id))
        .is_some_and(|o| {
            o.zone == Zone::Battlefield
                && o.attached_to == Some(ironsmith::object::AttachmentTarget::Object(current))
        });
    Ok((
        json!({"resolution_error":error,"source_zone":format!("{:?}",game.object(current).unwrap().zone),"aura_attached":attachment}),
        evidence,
    ))
}
fn fill_player_zones(game: &mut GameState, player: PlayerId) {
    let filler = CardDefinitionBuilder::new(CardId::new(), "Followup zone filler")
        .card_types(vec![CardType::Land])
        .build();
    for _ in 0..4 {
        game.create_object_from_definition(&filler, player, Zone::Hand);
    }
    for _ in 0..16 {
        game.create_object_from_definition(&filler, player, Zone::Library);
    }
}
fn mastery(
    def: &CardDefinition,
    alternate: bool,
    players: usize,
) -> Result<(Value, Value), String> {
    let mut game = setup_players(players);
    for player in (0..players).map(|i| PlayerId(i as u8)) {
        fill_player_zones(&mut game, player);
    }
    let source = game.create_object_from_definition(def, PlayerId(0), Zone::Hand);
    let mut dm = Choices {
        prefer_alternate: alternate,
        sacrifice: 3,
        ..Default::default()
    };
    let mut evidence = announce(&mut game, source, false, &mut dm)?;
    if evidence["mana_spent"] != json!(if alternate { 4 } else { 5 }) {
        return Err(format!("wrong casting cost:{evidence}"));
    }
    let error = finish(&mut game, &mut dm).err();
    evidence["resolution_choices"] = json!(dm.trace);
    Ok((
        json!({"resolution_error":error,"alice_hand":game.player(PlayerId(0)).unwrap().hand.len(),"alice_library":game.player(PlayerId(0)).unwrap().library.len(),"bob_hand":game.player(PlayerId(1)).unwrap().hand.len()}),
        evidence,
    ))
}
fn intimations(def: &CardDefinition) -> Result<(Value, Value), String> {
    let mut game = setup();
    for player in [PlayerId(0), PlayerId(1)] {
        fill_player_zones(&mut game, player);
    }
    game.create_object_from_definition(&creature(2, false), PlayerId(1), Zone::Battlefield);
    game.create_object_from_definition(&creature(2, false), PlayerId(0), Zone::Graveyard);
    let source = game.create_object_from_definition(def, PlayerId(0), Zone::Hand);
    let mut dm = Choices::default();
    let mut evidence = announce(&mut game, source, false, &mut dm)?;
    let error = finish(&mut game, &mut dm).err();
    evidence["resolution_choices"] = json!(dm.trace);
    let bob_creatures = game
        .battlefield
        .iter()
        .filter(|id| {
            game.object(**id).is_some_and(|o| {
                game.controller_of(o) == PlayerId(1) && o.card_types.contains(&CardType::Creature)
            })
        })
        .count();
    Ok((
        json!({"resolution_error":error,"alice_hand":game.player(PlayerId(0)).unwrap().hand.len(),"bob_hand":game.player(PlayerId(1)).unwrap().hand.len(),"bob_creatures":bob_creatures}),
        evidence,
    ))
}
fn ritual(def: &CardDefinition) -> Result<(Value, Value), String> {
    let mut game = setup();
    let artifact = CardDefinitionBuilder::new(CardId::new(), "Ritual nontoken permanent")
        .card_types(vec![CardType::Artifact])
        .build();
    game.create_object_from_definition(&artifact, PlayerId(0), Zone::Battlefield);
    game.create_object_from_definition(&creature(2, false), PlayerId(1), Zone::Battlefield);
    game.create_object_from_definition(&artifact, PlayerId(1), Zone::Hand);
    let source = game.create_object_from_definition(def, PlayerId(0), Zone::Hand);
    let mut dm = Choices {
        targets: vec![Target::Player(PlayerId(1))],
        ..Default::default()
    };
    let mut evidence = announce(&mut game, source, false, &mut dm)?;
    let error = finish(&mut game, &mut dm).err();
    evidence["resolution_choices"] = json!(dm.trace);
    evidence["bob_life_after_attempt"] = json!(game.player(PlayerId(1)).unwrap().life);
    evidence["alice_permanents_after_attempt"] = json!(
        game.battlefield
            .iter()
            .filter(|id| game
                .object(**id)
                .is_some_and(|o| game.controller_of(o) == PlayerId(0)))
            .count()
    );
    Ok((json!({"resolution_error":error}), evidence))
}
fn ravnica_color_gate(
    def: &CardDefinition,
    colors: usize,
    own: bool,
    land: bool,
) -> Result<(Value, Value), String> {
    use ironsmith::color::ColorSet;
    let mut game = setup();
    let color_set = match colors {
        0 => ColorSet::COLORLESS,
        1 => ColorSet::WHITE,
        2 => ColorSet::WHITE.union(ColorSet::BLUE),
        _ => ColorSet::WHITE.union(ColorSet::BLUE).union(ColorSet::BLACK),
    };
    let mut builder = CardDefinitionBuilder::new(CardId::new(), "Ravnica color boundary target")
        .card_types(vec![if land {
            CardType::Land
        } else {
            CardType::Creature
        }])
        .color_indicator(color_set);
    if !land {
        builder = builder.power_toughness(ironsmith::PowerToughness::fixed(2, 6));
    }
    let target = game.create_object_from_definition(
        &builder.build(),
        PlayerId(if own { 0 } else { 1 }),
        Zone::Battlefield,
    );
    let stable = game.object(target).unwrap().stable_id;
    let source = game.create_object_from_definition(def, PlayerId(0), Zone::Hand);
    let mut dm = Choices {
        targets: vec![Target::Object(target)],
        ..Default::default()
    };
    let mut evidence = announce(&mut game, source, false, &mut dm)?;
    let error = finish(&mut game, &mut dm).err();
    evidence["resolution_choices"] = json!(dm.trace);
    let current = game
        .find_object_by_stable_id(stable)
        .ok_or("boundary permanent disappeared")?;
    Ok((
        json!({"resolution_error":error,"target_zone":format!("{:?}",game.object(current).unwrap().zone)}),
        evidence,
    ))
}
