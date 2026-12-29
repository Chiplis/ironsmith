use ironsmith::{
    cards::CardDefinition,
    decision::{DecisionMaker, LegalAction},
    decisions::context::BooleanContext,
    game_state::StackEntry,
    grant_registry::GrantSource,
    *,
};

const A: PlayerId = PlayerId(0);
const B: PlayerId = PlayerId(1);

fn def(name: &str, text: &str) -> CardDefinition {
    ironsmith_compiler_runtime::compile_to_runtime_definition(name, text, false).unwrap()
}

fn put(g: &mut GameState, owner: PlayerId, zone: Zone, name: &str, text: &str) -> ObjectId {
    g.create_object_from_definition(&def(name, text), owner, zone)
}

fn game() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
    g.turn.active_player = A;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.priority_player = Some(A);
    g
}

fn offers(g: &mut GameState, id: ObjectId) -> bool {
    g.refresh_continuous_state().unwrap();
    compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .any(|action| matches!(action, LegalAction::CastSpell { spell_id, .. } if *spell_id == id))
}

fn bear() -> CardDefinition {
    def(
        "Grizzly Bears",
        "Mana cost: {1}{G}\nType: Creature — Bear\nPower/Toughness: 2/2",
    )
}

#[test]
fn granted_exile_land_play_appears_once() {
    let mut g = game();
    let land = g.create_object_from_definition(
        &def("Island", "Type: Basic Land — Island\n({T}: Add {U}.)"),
        B,
        Zone::Exile,
    );
    let source_id = g.create_object_from_definition(&bear(), A, Zone::Battlefield);
    g.effect_store.grant_registry.grant_play_from_to_card(
        land,
        Zone::Exile,
        A,
        Default::default(),
        GrantSource::Effect {
            source_id,
            expires_end_of_turn: 2,
        },
    );
    g.refresh_continuous_state().unwrap();
    assert_eq!(
        compute_legal_actions(&g, A)
            .unwrap()
            .iter()
            .filter(|a| matches!(a, LegalAction::PlayLand { land_id } if *land_id == land))
            .count(),
        1
    );
}

#[test]
fn graveyard_permission_keeps_sacrifice_with_printed_alternative() {
    let mut g = game();
    put(
        &mut g,
        A,
        Zone::Battlefield,
        "Maestros Ascendancy",
        "Mana cost: {U}{B}{R}\nType: Enchantment\nOnce during each of your turns, you may cast an instant or sorcery spell from your graveyard by sacrificing a creature in addition to paying its other costs. If a spell cast this way would be put into your graveyard, exile it instead.",
    );
    let blue = def(
        "Brainstorm",
        "Mana cost: {U}\nType: Instant\nDraw three cards, then put two cards from your hand on top of your library in any order.",
    );
    g.create_object_from_definition(&blue, A, Zone::Hand);
    let target = g.create_object_from_definition(&blue, B, Zone::Stack);
    g.push_to_stack(StackEntry::new(target, B));
    let force = put(
        &mut g,
        A,
        Zone::Graveyard,
        "Force of Will",
        "Mana cost: {3}{U}{U}\nType: Instant\nYou may pay 1 life and exile a blue card from your hand rather than pay this spell's mana cost.\nCounter target spell.",
    );
    assert!(!offers(&mut g, force));
    g.create_object_from_definition(&bear(), A, Zone::Battlefield);
    assert!(offers(&mut g, force));
    cast(&mut g, force, &mut CastChoices::default());
    assert_eq!(g.players[0].life, 19);
    assert!(g.players[0].hand.is_empty());
    assert!(
        g.players[0]
            .graveyard
            .iter()
            .any(|id| g.object(*id).unwrap().name == "Grizzly Bears")
    );
    game_loop::resolve_stack_entry(&mut g).unwrap();
    assert!(
        g.exile
            .iter()
            .any(|id| g.object(*id).unwrap().name == "Force of Will")
    );
}

#[test]
fn delve_cannot_reuse_mandatory_graveyard_payment() {
    let mut g = game();
    put(
        &mut g,
        A,
        Zone::Battlefield,
        "Teval, Arbiter of Virtue",
        "Mana cost: {2}{B}{G}{U}\nType: Legendary Creature — Spirit Dragon\nPower/Toughness: 6/6\nFlying, lifelink\nSpells you cast have delve.\nWhenever you cast a spell, you lose life equal to its mana value.",
    );
    let skaab = put(
        &mut g,
        A,
        Zone::Hand,
        "Skaab Ruinator",
        "Mana cost: {1}{U}{U}\nType: Creature — Zombie Horror\nPower/Toughness: 5/6\nAs an additional cost to cast this spell, exile three creature cards from your graveyard.\nFlying\nYou may cast this card from your graveyard.",
    );
    g.players[0].mana_pool.add(ManaSymbol::Blue, 2);
    let creature = bear();
    for _ in 0..3 {
        g.create_object_from_definition(&creature, A, Zone::Graveyard);
    }
    assert!(!offers(&mut g, skaab));
    g.create_object_from_definition(&creature, A, Zone::Graveyard);
    assert!(offers(&mut g, skaab));
}

#[test]
fn without_paying_mana_cost_targets_zero_mana_value() {
    let mut g = game();
    put(
        &mut g,
        A,
        Zone::Battlefield,
        "Omniscience",
        "Mana cost: {7}{U}{U}{U}\nType: Enchantment\nYou may cast spells from your hand without paying their mana costs.",
    );
    let march = put(
        &mut g,
        A,
        Zone::Hand,
        "March of Otherworldly Light",
        "Mana cost: {X}{W}\nType: Instant\nAs an additional cost to cast this spell, you may exile any number of white cards from your hand. This spell costs {2} less to cast for each card exiled this way.\nExile target artifact, creature, or enchantment with mana value X or less.",
    );
    g.create_object_from_definition(&bear(), B, Zone::Battlefield);
    assert!(!offers(&mut g, march));
    g.create_object_from_definition(
        &def(
            "Ornithopter",
            "Mana cost: {0}\nType: Artifact Creature — Thopter\nPower/Toughness: 0/2\nFlying",
        ),
        B,
        Zone::Battlefield,
    );
    assert!(offers(&mut g, march));
    cast(&mut g, march, &mut CastChoices::default());
    assert_eq!(g.stack.last().unwrap().x_value, Some(0));
}

#[test]
fn sorcery_timing_prohibition_removes_mid_resolution_cast_offer() {
    #[derive(Default)]
    struct Record(bool);
    impl DecisionMaker for Record {
        fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
            self.0 |= c.can_accept;
            false
        }
    }
    for restricted in [false, true] {
        let mut g = game();
        if restricted {
            put(
                &mut g,
                B,
                Zone::Battlefield,
                "Teferi, Time Raveler",
                "Mana cost: {1}{W}{U}\nType: Legendary Planeswalker — Teferi\nLoyalty: 4\nEach opponent can cast spells only any time they could cast a sorcery.",
            );
        }
        g.refresh_continuous_state().unwrap();
        g.create_object_from_definition(
            &def(
                "Revitalize",
                "Mana cost: {1}{W}\nType: Instant\nYou gain 3 life.\nDraw a card.",
            ),
            A,
            Zone::Graveyard,
        );
        let storm = put(
            &mut g,
            A,
            Zone::Stack,
            "Storm of Memories",
            "Mana cost: {2}{R}{R}{R}\nType: Sorcery\nStorm\nExile an instant or sorcery card with mana value 3 or less from your graveyard at random. You may cast it without paying its mana cost. If that spell would be put into a graveyard, exile it instead.",
        );
        g.push_to_stack(StackEntry::new(storm, A));
        let mut record = Record::default();
        game_loop::resolve_stack_entry_with(&mut g, &mut record)
            .unwrap()
            .expect_complete();
        assert_eq!(record.0, !restricted);
    }
}

#[test]
fn adventure_is_offered_even_when_front_is_unaffordable() {
    let mut g = game();
    let mut front = def(
        "Smaug, the Great Calamity",
        "Mana cost: {5}{R}{R}\nType: Legendary Creature — Dragon\nPower/Toughness: 5/5\nFlying",
    );
    let mut back = def(
        "Spew Flame",
        "Mana cost: {4}{R}\nType: Sorcery — Adventure\nSpew Flame deals 5 damage to target creature. (Then exile this card. You may cast the creature later from exile.)",
    );
    front.card.linked_face_layout = card::LinkedFaceLayout::TransformLike;
    back.card.linked_face_layout = card::LinkedFaceLayout::TransformLike;
    front.card.other_face_name = Some(back.card.name.clone());
    back.card.other_face_name = Some(front.card.name.clone());
    front.card.other_face = Some(back.card.id);
    back.card.other_face = Some(front.card.id);
    g.register_linked_face_definition(&front);
    g.register_linked_face_definition(&back);
    let smaug = g.create_object_from_definition(&front, A, Zone::Hand);
    g.create_object_from_definition(&bear(), B, Zone::Battlefield);
    g.players[0].mana_pool.add(ManaSymbol::Red, 5);
    assert!(offers(&mut g, smaug));
    cast(&mut g, smaug, &mut CastChoices::default());
    assert_eq!(
        g.object(g.stack.last().unwrap().object_id).unwrap().name,
        "Spew Flame"
    );
}

#[test]
fn teamwork_can_be_announced_for_both_modes() {
    let smash = def(
        "HULK SMASH!",
        "Mana cost: {1}{R}\nType: Instant\nTeamwork 4 (As an additional cost to cast this spell, you may tap any number of creatures you control with total power 4 or more.)\nChoose one. If this spell was cast using teamwork, choose both instead.\n• Destroy target noncreature artifact.\n• Target creature you control deals damage equal to its power to target creature an opponent controls.",
    );
    let mut g = game();
    let id = g.create_object_from_definition(&smash, A, Zone::Exile);
    let source_id = g.create_object_from_definition(&bear(), A, Zone::Battlefield);
    g.create_object_from_definition(&bear(), A, Zone::Battlefield);
    g.create_object_from_definition(&bear(), B, Zone::Battlefield);
    g.create_object_from_definition(
        &def(
            "Mind Stone",
            "Mana cost: {2}\nType: Artifact\n{T}: Add {C}.",
        ),
        B,
        Zone::Battlefield,
    );
    g.players[0].mana_pool.add(ManaSymbol::Red, 2);
    g.effect_store.grant_registry.grant_play_from_to_card(
        id,
        Zone::Exile,
        A,
        Default::default(),
        GrantSource::Effect {
            source_id,
            expires_end_of_turn: 2,
        },
    );
    assert!(offers(&mut g, id));
    let mut dm = CastChoices::default();
    cast(&mut g, id, &mut dm);
    assert_eq!(dm.mode_max, Some(2));
    assert_eq!(
        g.stack.last().unwrap().chosen_modes.as_deref(),
        Some([0, 1].as_slice())
    );
}

#[derive(Default)]
struct CastChoices {
    mode_max: Option<usize>,
}
impl DecisionMaker for CastChoices {
    fn decide_options(
        &mut self,
        _: &GameState,
        c: &decisions::context::SelectOptionsContext,
    ) -> Vec<usize> {
        if c.description.starts_with("Choose mode") {
            self.mode_max = Some(c.max);
            assert_eq!(c.max, 2);
            return vec![0, 1];
        }
        c.options
            .iter()
            .filter(|o| o.legal)
            .take(c.min)
            .map(|o| o.index)
            .collect()
    }
    fn decide_targets(
        &mut self,
        _: &GameState,
        c: &decisions::context::TargetsContext,
    ) -> Vec<Target> {
        c.requirements
            .iter()
            .filter_map(|r| r.legal_targets.first().copied())
            .collect()
    }
    fn decide_objects(
        &mut self,
        _: &GameState,
        c: &decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|o| o.legal)
            .take(c.max.unwrap_or(c.min))
            .map(|o| o.id)
            .collect()
    }
}

fn cast(g: &mut GameState, id: ObjectId, dm: &mut CastChoices) {
    let mut q = TriggerQueue::new();
    let mut state = PriorityLoopState::new(g.players.len());
    let action = compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a, LegalAction::CastSpell { spell_id, .. } if *spell_id == id))
        .unwrap();
    let mut progress = game_loop::apply_priority_response_with_dm(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        dm,
    )
    .unwrap();
    for _ in 0..25 {
        if !state.has_pending_action() {
            return;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("expected further casting decisions")
        };
        progress =
            game_loop::apply_decision_context_with_dm(g, &mut q, &mut state, &ctx, dm).unwrap();
    }
    panic!("did not complete cast");
}
