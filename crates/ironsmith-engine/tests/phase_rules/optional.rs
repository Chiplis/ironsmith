use ironsmith::{
    decision::DecisionMaker,
    decisions::context::{
        BooleanContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        generate_and_queue_step_triggers, put_triggers_on_stack, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    game_state::StackEntry,
    *,
};
use ironsmith_compiler_runtime::compile_to_runtime_definition;

const A: PlayerId = PlayerId(0);

#[derive(Default)]
struct Choices {
    offers: usize,
    skip_discard: bool,
    prefer_library: bool,
    graveyard_only: bool,
}
impl DecisionMaker for Choices {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.offers += usize::from(c.can_accept);
        c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if self.skip_discard && c.description.to_lowercase().contains("discard") {
            return vec![];
        }
        c.candidates
            .iter()
            .filter(|x| x.legal)
            .take(c.max.unwrap_or(c.min))
            .map(|x| x.id)
            .collect()
    }
    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
        vec![]
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if self.graveyard_only
            && let Some(option) = c
                .options
                .iter()
                .find(|option| option.legal && option.description.eq_ignore_ascii_case("graveyard"))
        {
            return vec![option.index];
        }
        if self.prefer_library
            && let Some(option) = c.options.iter().find(|option| {
                option.legal && option.description.to_lowercase().contains("library")
            })
        {
            return vec![option.index];
        }
        c.options
            .iter()
            .filter(|x| x.legal)
            .take(c.min.max(1))
            .map(|x| x.index)
            .collect()
    }
}

fn put(g: &mut GameState, zone: Zone, name: &str, text: &str) -> ObjectId {
    let def = compile_to_runtime_definition(name, text, false).unwrap();
    g.create_object_from_definition(&def, A, zone)
}

fn game() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
    g.turn.active_player = A;
    let forest =
        compile_to_runtime_definition("Forest", "Type: Basic Land — Forest", false).unwrap();
    for _ in 0..10 {
        g.create_object_from_definition(&forest, A, Zone::Library);
    }
    g
}
fn resolve(g: &mut GameState, choices: &mut Choices) {
    resolve_stack_entry_with(g, choices)
        .unwrap()
        .expect_complete();
}
fn step(g: &mut GameState) -> Choices {
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    put_triggers_on_stack(g, &mut q).unwrap();
    assert_eq!(g.stack.len(), 1);
    let mut choices = Choices::default();
    resolve(g, &mut choices);
    choices
}

#[test]
fn phase_rules_optional_mana_and_life_are_one_payment() {
    let card = compile_to_runtime_definition("Ripples of Undeath",
            "Mana cost: {1}{B}\nType: Enchantment\nAt the beginning of your first main phase, mill three cards. Then you may pay {1} and 3 life. If you do, put a card from among those cards into your hand.", false).unwrap();
    for funded in [true, false] {
        let mut g = game();
        g.create_object_from_definition(&card, A, Zone::Battlefield);
        if funded {
            g.players[0].mana_pool.add(ManaSymbol::Green, 1);
        }
        g.turn.phase = Phase::FirstMain;
        g.turn.step = None;
        let choices = step(&mut g);
        assert_eq!(g.players[0].life, if funded { 17 } else { 20 });
        assert_eq!(g.players[0].hand.len(), usize::from(funded));
        assert_eq!(choices.offers, usize::from(funded));
    }
}

#[test]
fn phase_rules_optional_sacrifice_before_mana_requires_funding() {
    let card = compile_to_runtime_definition("Preferred Selection",
            "Mana cost: {2}{G}{G}\nType: Enchantment\nAt the beginning of your upkeep, look at the top two cards of your library. You may sacrifice this enchantment and pay {2}{G}{G}. If you do, put one of those cards into your hand. If you don't, put one of those cards on the bottom of your library.", false).unwrap();
    for funded in [true, false] {
        let mut g = game();
        let source = g.create_object_from_definition(&card, A, Zone::Battlefield);
        if funded {
            g.players[0].mana_pool.add(ManaSymbol::Green, 4);
        }
        g.turn.phase = Phase::Beginning;
        g.turn.step = Some(Step::Upkeep);
        let choices = step(&mut g);
        assert_eq!(g.battlefield.contains(&source), !funded);
        assert_eq!(g.players[0].hand.len(), usize::from(funded));
        assert_eq!(choices.offers, usize::from(funded));
    }
}

#[test]
fn phase_rules_optional_exile_checks_the_entire_group() {
    let text = "Mana cost: {2}{R}\nType: Sorcery\nDragon's Approach deals 3 damage to each opponent. You may exile this spell and four cards named Dragon's Approach from your graveyard. If you do, search your library for a Dragon creature card, put it onto the battlefield, then shuffle.\nA deck can have any number of cards named Dragon's Approach.";
    let card = compile_to_runtime_definition("Dragon's Approach", text, false).unwrap();
    for n in [4, 3, 0] {
        let mut g = game();
        for _ in 0..n {
            g.create_object_from_definition(&card, A, Zone::Graveyard);
        }
        let source = g.create_object_from_definition(&card, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(source, A));
        let mut choices = Choices::default();
        resolve(&mut g, &mut choices);
        assert_eq!(g.exile.len(), if n == 4 { 5 } else { 0 });
        assert_eq!(choices.offers, usize::from(n == 4));
    }
}

#[test]
fn phase_rules_optional_zero_discards_no_reflexive() {
    let card = compile_to_runtime_definition("Miasma Demon",
            "Mana cost: {4}{B}{B}\nType: Creature — Demon\nPower/Toughness: 5/4\nFlying\nWhen this creature enters, you may discard any number of cards. When you do, up to that many target creatures each get -2/-2 until end of turn.", false).unwrap();
    for skip_discard in [false, true] {
        let mut g = game();
        put(&mut g, Zone::Hand, "Forest", "Type: Basic Land — Forest");
        let source = g.create_object_from_definition(&card, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(source, A));
        let mut choices = Choices {
            skip_discard,
            ..Default::default()
        };
        resolve(&mut g, &mut choices);
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        put_triggers_on_stack(&mut g, &mut q).unwrap();
        resolve(&mut g, &mut choices);
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert_eq!(g.players[0].hand.len(), usize::from(skip_discard));
        assert_eq!(q.entries.len(), usize::from(!skip_discard));
    }
}

#[test]
fn phase_rules_optional_prohibited_search_cannot_shuffle() {
    let mut g = game();
    put(
        &mut g,
        Zone::Battlefield,
        "Mindlock Orb",
        "Type: Artifact\nPlayers can't search libraries.",
    );
    let creature = put(
        &mut g,
        Zone::Battlefield,
        "Bear",
        "Type: Creature — Bear\nPower/Toughness: 2/2",
    );
    let source = put(
        &mut g,
        Zone::Stack,
        "Path to Exile",
        "Mana cost: {W}\nType: Instant\nExile target creature. Its controller may search their library for a basic land card, put that card onto the battlefield tapped, then shuffle.",
    );
    g.push_to_stack(StackEntry::new(source, A).with_targets(vec![Target::Object(creature)]));
    let library = g.players[0].library.clone();
    let mut choices = Choices::default();
    resolve(&mut g, &mut choices);
    assert_eq!(g.exile.len(), 1);
    assert_eq!(choices.offers, 0);
    assert_eq!(g.players[0].library, library);
}

#[test]
fn phase_rules_optional_kicked_search_shuffles_only_if_library_searched() {
    let card = compile_to_runtime_definition("The Five Doctors",
            "Mana cost: {5}{G}\nType: Sorcery\nKicker {5} (You may pay an additional {5} as you cast this spell.)\nSearch your library and/or graveyard for up to five Doctor cards, reveal them, and put them into your hand. If you search your library this way, shuffle. If this spell was kicked, put those cards onto the battlefield instead of putting them into your hand.", false).unwrap();
    for (kicked, blocked, graveyard_only, matching_card) in [
        (false, false, false, true),
        (true, false, false, false),
        (true, false, true, true),
        (false, true, false, true),
        (true, true, false, true),
    ] {
        let mut g = game();
        let searches_library = !blocked && !graveyard_only;
        if blocked {
            put(
                &mut g,
                Zone::Battlefield,
                "Mindlock Orb",
                "Type: Artifact\nPlayers can't search libraries.",
            );
        }
        if matching_card {
            put(
                &mut g,
                if searches_library {
                    Zone::Library
                } else {
                    Zone::Graveyard
                },
                "Doctor",
                "Type: Creature — Doctor\nPower/Toughness: 2/2",
            );
        }
        let source = g.create_object_from_definition(&card, A, Zone::Stack);
        let mut paid = cost::OptionalCostsPaid::default();
        if kicked {
            paid.mark_label_paid("Kicker");
        }
        g.object_mut(source).unwrap().optional_costs_paid = paid.clone();
        g.push_to_stack(StackEntry::new(source, A).with_optional_costs_paid(paid));
        resolve(
            &mut g,
            &mut Choices {
                graveyard_only,
                ..Default::default()
            },
        );
        assert_eq!(
            g.battlefield.len(),
            usize::from(blocked) + usize::from(kicked && matching_card)
        );
        assert_eq!(
            g.players[0].hand.len(),
            usize::from(!kicked && matching_card)
        );
        assert_eq!(
            g.turn_store
                .turn_history
                .event_kind_count(events::EventKind::ShuffleLibrary),
            u32::from(searches_library)
        );
    }
}

#[test]
fn phase_rules_optional_replacing_search_preserves_prior_sacrifice() {
    let mut g = game();
    let land = put(
        &mut g,
        Zone::Battlefield,
        "Forest",
        "Type: Basic Land — Forest",
    );
    put(
        &mut g,
        Zone::Battlefield,
        "Dragon",
        "Type: Creature — Dragon\nPower/Toughness: 5/5",
    );
    let source = put(
        &mut g,
        Zone::Stack,
        "Entish Restoration",
        "Mana cost: {2}{G}\nType: Instant\nSacrifice a land. Search your library for up to two basic land cards, put them onto the battlefield tapped, then shuffle. If you control a creature with power 4 or greater, instead search your library for up to three basic land cards, put them onto the battlefield tapped, then shuffle.",
    );
    g.push_to_stack(StackEntry::new(source, A));
    resolve(&mut g, &mut Choices::default());
    assert!(!g.battlefield.contains(&land));
    assert_eq!(g.players[0].library.len(), 7);
}

#[test]
fn phase_rules_optional_hidden_land_cannot_pay_filtered_discard() {
    let mut g = game();
    put(
        &mut g,
        Zone::Battlefield,
        "Library of Leng",
        "Mana cost: {1}\nType: Artifact\nYou have no maximum hand size.\nIf an effect causes you to discard a card, you may put it on top of your library instead of into your graveyard.",
    );
    put(&mut g, Zone::Hand, "Forest", "Type: Basic Land — Forest");
    let source = put(
        &mut g,
        Zone::Stack,
        "Pack Guardian",
        "Mana cost: {2}{G}{G}\nType: Creature — Wolf Spirit\nPower/Toughness: 4/3\nFlash\nWhen this creature enters, you may discard a land card. If you do, create a 2/2 green Wolf creature token.",
    );
    g.push_to_stack(StackEntry::new(source, A));
    let mut choices = Choices {
        prefer_library: true,
        ..Default::default()
    };
    resolve(&mut g, &mut choices);
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    put_triggers_on_stack(&mut g, &mut q).unwrap();
    resolve(&mut g, &mut choices);
    assert_eq!(g.players[0].library.len(), 10);
    assert_eq!(g.players[0].graveyard.len(), 1);
    assert_eq!(g.battlefield.len(), 3);
}

#[test]
fn phase_rules_optional_hidden_discard_no_nonland_reflexive() {
    let mut g = game();
    put(
        &mut g,
        Zone::Battlefield,
        "Library of Leng",
        "Mana cost: {1}\nType: Artifact\nYou have no maximum hand size.\nIf an effect causes you to discard a card, you may put it on top of your library instead of into your graveyard.",
    );
    put(
        &mut g,
        Zone::Hand,
        "Bear",
        "Type: Creature — Bear\nPower/Toughness: 2/2",
    );
    let source = put(
        &mut g,
        Zone::Stack,
        "Discard Test",
        "Mana cost: {1}\nType: Sorcery\nDiscard a card. When you discard a nonland card this way, draw a card.",
    );
    g.push_to_stack(StackEntry::new(source, A));
    let mut choices = Choices {
        prefer_library: true,
        ..Default::default()
    };
    resolve(&mut g, &mut choices);
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    assert_eq!(g.players[0].library.len(), 11);
    assert_eq!(g.players[0].hand.len(), 0);
    assert_eq!(q.entries.len(), 0);
}
