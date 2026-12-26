//! Every exact physical source and real intrinsic hand→exile→delayed-recast lifecycle.
#[path = "custom_final_next_wave_support.rs"]
mod source;
use ironsmith::decision::{
    DecisionMaker, LegalAction, SelectFirstDecisionMaker, compute_legal_actions,
};
use ironsmith::decisions::context::{BooleanContext, TargetsContext};
use ironsmith::ids::StableId;
use ironsmith::{CardDefinition, GameProgress, GameState, ObjectId, PlayerId, Target, Zone};
const A: PlayerId = PlayerId(0);
const B: PlayerId = PlayerId(1);
fn fixture() -> serde_json::Value {
    serde_json::from_str(include_str!(
        "../../../fixtures/custom_mechanics/msem-leitmotif-complete.json"
    ))
    .unwrap()
}
fn definitions(card: &serde_json::Value) -> [CardDefinition; 2] {
    assert!(
        card["executable_text"].is_string(),
        "unmaterialized exact source {}",
        card["source_card_key"]
    );
    source::definitions(card).unwrap_or_else(|error| panic!("{}: {error}", card["source_card_key"]))
}
struct Choices {
    accept: bool,
    preferred: Vec<StableId>,
}
impl DecisionMaker for Choices {
    fn decide_objects(
        &mut self,
        game: &GameState,
        context: &ironsmith::decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        SelectFirstDecisionMaker.decide_objects(game, context)
    }
    fn decide_options(
        &mut self,
        game: &GameState,
        context: &ironsmith::decisions::context::SelectOptionsContext,
    ) -> Vec<usize> {
        SelectFirstDecisionMaker.decide_options(game, context)
    }
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        self.accept
    }
    fn decide_targets(&mut self, game: &GameState, context: &TargetsContext) -> Vec<Target> {
        let mut all = Vec::new();
        for requirement in &context.requirements {
            let mut legal = Vec::new();
            if requirement.legal_targets.contains(&Target::Player(B)) {
                legal.push(Target::Player(B));
            }
            for stable in &self.preferred {
                if let Some(id) = game.find_object_by_stable_id(*stable) {
                    let target = Target::Object(id);
                    if requirement.legal_targets.contains(&target) && !legal.contains(&target) {
                        legal.push(target);
                    }
                }
            }
            for target in &requirement.legal_targets {
                if !legal.contains(target) {
                    legal.push(*target);
                }
            }
            let count = requirement
                .max_targets
                .unwrap_or(requirement.min_targets.max(1))
                .min(legal.len());
            all.extend(legal.into_iter().take(count));
        }
        all
    }
}
fn game() -> GameState {
    let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
    game.turn.active_player = A;
    game.turn.priority_player = Some(A);
    game.turn.phase = ironsmith::game_state::Phase::FirstMain;
    game.turn.step = None;
    game
}
fn compile(name: &str, text: &str) -> CardDefinition {
    ironsmith_compiler_runtime::compile_to_runtime_definition(name, text, false).unwrap()
}
fn add(game: &mut GameState, name: &str, text: &str, owner: PlayerId, zone: Zone) -> StableId {
    let id = game.create_object_from_definition(&compile(name, text), owner, zone);
    game.object(id).unwrap().stable_id
}
fn current(game: &GameState, id: StableId) -> ObjectId {
    game.find_object_by_stable_id(id).unwrap()
}
fn flush(game: &mut GameState, dm: &mut Choices) {
    let mut queue = ironsmith::triggers::TriggerQueue::new();
    ironsmith::game_loop::drain_pending_trigger_events_with_dm(game, &mut queue, dm).unwrap();
    ironsmith::game_loop::put_triggers_on_stack_with_dm(game, &mut queue, dm).unwrap();
}
fn announce(game: &mut GameState, spell: ObjectId, dm: &mut Choices) {
    use ironsmith::game_loop::{
        PriorityLoopState, PriorityResponse, apply_decision_context_with_dm,
        apply_priority_response_with_dm,
    };
    game.turn.priority_player = Some(A);
    let action = compute_legal_actions(game, A)
        .unwrap()
        .into_iter()
        .find(|action| matches!(action,LegalAction::CastSpell{spell_id,..}if *spell_id==spell))
        .expect("complete actual spell must be castable");
    let mut state = PriorityLoopState::new(2);
    let mut queue = ironsmith::triggers::TriggerQueue::new();
    let mut progress = apply_priority_response_with_dm(
        game,
        &mut queue,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        dm,
    )
    .unwrap();
    for _ in 0..96 {
        if !state.has_pending_action() {
            ironsmith::game_loop::put_triggers_on_stack_with_dm(game, &mut queue, dm).unwrap();
            return;
        }
        let GameProgress::NeedsDecisionCtx(context) = progress else {
            panic!("{progress:?}")
        };
        progress =
            apply_decision_context_with_dm(game, &mut queue, &mut state, &context, dm).unwrap();
    }
    panic!("cast announcement stalled");
}
fn resolve(game: &mut GameState, dm: &mut Choices) {
    ironsmith::game_loop::resolve_stack_entry_with(game, dm).unwrap().expect_complete();
    flush(game, dm);
}
fn prepare(game: &mut GameState, dm: &mut Choices) -> (StableId, StableId, StableId) {
    let anchor = add(
        game,
        "Target witness",
        "Mana cost: {W}\nType: Legendary Creature — Human\nPower/Toughness: 2/8",
        A,
        Zone::Battlefield,
    );
    let enemy = add(
        game,
        "Opponent witness",
        "Type: Creature — Human\nPower/Toughness: 3/8",
        B,
        Zone::Battlefield,
    );
    let grave = add(
        game,
        "Grave permanent",
        "Mana cost: {2}\nType: Creature — Human\nPower/Toughness: 1/8",
        A,
        Zone::Graveyard,
    );
    let spell = add(
        game,
        "Grave spell",
        "Mana cost: {U}\nType: Instant\nYou gain 1 life.",
        A,
        Zone::Graveyard,
    );
    dm.preferred.extend([anchor, grave, spell, enemy]);
    for owner in [A, B] {
        for index in 0..20 {
            add(
                game,
                &format!("Library witness {index}"),
                "Type: Land",
                owner,
                Zone::Library,
            );
        }
    }
    add(game, "Discard witness", "Type: Land", A, Zone::Hand);
    for symbol in [
        ironsmith::mana::ManaSymbol::White,
        ironsmith::mana::ManaSymbol::Blue,
        ironsmith::mana::ManaSymbol::Black,
        ironsmith::mana::ManaSymbol::Red,
        ironsmith::mana::ManaSymbol::Green,
    ] {
        game.player_mut(A).unwrap().mana_pool.add(symbol, 100);
    }
    (anchor, grave, spell)
}
fn token_count(game: &GameState) -> usize {
    game.battlefield
        .iter()
        .filter(|id| game.object(**id).unwrap().kind == ironsmith::object::ObjectKind::Token)
        .count()
}
fn enemy_creatures(game: &GameState) -> usize {
    game.battlefield
        .iter()
        .filter(|id| {
            game.object(**id).is_some_and(|object| {
                game.controller_of(object) == B
                    && object.card_types.contains(&ironsmith::CardType::Creature)
            })
        })
        .count()
}
struct Before {
    hand: usize,
    grave_b: usize,
    life_a: i32,
    life_b: i32,
    power: i32,
    damage: u32,
    tokens: usize,
    enemies: usize,
    anchor: ObjectId,
}
fn before(game: &GameState, anchor: StableId) -> Before {
    let id = current(game, anchor);
    Before {
        hand: game.player(A).unwrap().hand.len(),
        grave_b: game.player(B).unwrap().graveyard.len(),
        life_a: game.player(A).unwrap().life,
        life_b: game.player(B).unwrap().life,
        power: game.calculated_power(id).unwrap(),
        damage: game.damage_on(id),
        tokens: token_count(game),
        enemies: enemy_creatures(game),
        anchor: id,
    }
}
fn assert_source_effect(
    game: &GameState,
    key: &str,
    before: &Before,
    anchor: StableId,
    grave: StableId,
    spell: StableId,
) {
    let id = current(game, anchor);
    match key {
        "A Planet Far, Far Away_LVS" | "Turning of the Cosmos_HQZ" => {
            assert_eq!(game.player(A).unwrap().hand.len(), before.hand + 1)
        }
        "Start the Fire_OTH" => assert_eq!(
            game.player(A).unwrap().hand.len(),
            before.hand + 1,
            "discard1 then draw2"
        ),
        "Dead on Arrival_LVS" => assert_eq!(enemy_creatures(game), before.enemies - 1),
        "Find Happiness in Misery_LVS" => {
            assert_eq!(game.player(A).unwrap().hand.len(), before.hand + 1);
            assert_eq!(game.player(A).unwrap().life, before.life_a - 1);
            assert_eq!(game.player(B).unwrap().graveyard.len(), before.grave_b + 2);
        }
        "Ground Bound_LVS" => assert!(game.is_tapped(id)),
        "Growing Up_LVS" => {
            assert_eq!(game.calculated_power(id), Some(before.power + 3));
            assert!(
                game.current_has_static_ability_id(id, ironsmith_core::StaticAbilityId::Trample)
            );
        }
        "Head on Collision_LVS" => assert_eq!(game.player(B).unwrap().life, before.life_b - 2),
        "Hostile Habitat_LVS" => assert_eq!(game.damage_on(id), before.damage + 2),
        "Lead the Nation_LVS" => assert_eq!(game.calculated_power(id), Some(before.power + 2)),
        "No Rest_LVS" => assert_eq!(
            game.object(current(game, grave)).unwrap().zone,
            Zone::Battlefield
        ),
        "Ready to Go_LVS" => assert_eq!(token_count(game), before.tokens + 2),
        "Remember for Centuries_LVS" => {
            assert_eq!(game.object(current(game, spell)).unwrap().zone, Zone::Hand)
        }
        "Take a Walk_LVS" => {
            assert_ne!(id, before.anchor);
            assert_eq!(game.object(id).unwrap().zone, Zone::Battlefield);
            assert_eq!(game.controller_of(game.object(id).unwrap()), A);
        }
        "Picture Perfect_MSC" => {
            assert_eq!(token_count(game), before.tokens + 1);
            assert!(
                game.battlefield
                    .iter()
                    .filter_map(|id| game.object(*id))
                    .filter(|object| object.kind == ironsmith::object::ObjectKind::Token)
                    .all(|object| !object.supertypes.contains(&ironsmith::Supertype::Legendary))
            );
        }
        _ => panic!("missing complete source behavior assertion for {key}"),
    }
}
fn witness(game: &mut GameState, source: ObjectId, type_variant: bool, matching: bool) -> ObjectId {
    let (mana, kind) = if type_variant {
        if matching {
            ("U", "Sorcery")
        } else {
            ("R", "Instant")
        }
    } else if !matching {
        ("0", "Instant")
    } else {
        let colors = game.object(source).unwrap().colors();
        let pip = [
            (ironsmith::Color::White, "W"),
            (ironsmith::Color::Blue, "U"),
            (ironsmith::Color::Black, "B"),
            (ironsmith::Color::Red, "R"),
            (ironsmith::Color::Green, "G"),
        ]
        .into_iter()
        .find(|(color, _)| colors.contains(*color))
        .unwrap()
        .1;
        (pip, "Instant")
    };
    if matching {
        game.player_mut(A).unwrap().mana_pool.empty();
        let symbol = match mana {
            "W" => ironsmith::mana::ManaSymbol::White,
            "U" => ironsmith::mana::ManaSymbol::Blue,
            "B" => ironsmith::mana::ManaSymbol::Black,
            "R" => ironsmith::mana::ManaSymbol::Red,
            "G" => ironsmith::mana::ManaSymbol::Green,
            _ => unreachable!(),
        };
        game.player_mut(A).unwrap().mana_pool.add(symbol, 1);
    }
    game.create_object_from_definition(
        &compile(
            "Cast witness",
            &format!("Mana cost: {{{mana}}}\nType: {kind}\nYou gain 1 life."),
        ),
        A,
        Zone::Hand,
    )
}
fn source_card(data: &serde_json::Value, key: &str) -> serde_json::Value {
    data["mechanics"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|row| row["representative_cards"].as_array().unwrap())
        .find(|card| card["source_card_key"] == key)
        .unwrap()
        .clone()
}
fn move_object(game: &mut GameState, id: ObjectId, zone: Zone) -> ObjectId {
    let stable = game.object(id).unwrap().stable_id;
    ironsmith::effects::execute_effect(
        game,
        &ironsmith::Effect::new(ironsmith::effects::MoveToZoneEffect::new(
            ironsmith::target::ChooseSpec::SpecificObject(id),
            zone,
            false,
        )),
        &mut ironsmith::effects::EffectContext::new_default(id, A),
    )
    .unwrap();
    current(game, stable)
}
