// Batched Verified-mode consultations (engine `effects::verified_consult`).
// Included into `live_action_rollback_tests`, so its dispatch helpers apply.
use ironsmith::decisions::context::VerifiedConsultHint;

/// Library top to bottom. The first creature (Grizzly Bears) is fourth.
const CONSULT_LIBRARY: [&str; 6] = ["Swamp", "Island", "Swamp", "Grizzly Bears", "Island", "Swamp"];

struct ConsultFixture {
    wasm: WasmGame,
    alice: PlayerId,
    /// Placeholder ids, top to bottom.
    library: Vec<ObjectId>,
}

fn consult_commitment(slot: usize) -> String {
    format!("alice-consult-slot-{slot}")
}

/// Alice casts "reveal until a creature" over a fully hidden library and both
/// players pass, so the consultation starts resolving.
fn start_hidden_consult(library_names: &[&str]) -> ConsultFixture {
    start_hidden_consult_with(
        library_names,
        "Reveal cards from the top of your library until you reveal a creature card. Put that card into your hand and the rest into your graveyard.",
    )
}

fn start_hidden_consult_with(library_names: &[&str], text: &str) -> ConsultFixture {
    start_hidden_consult_configured(library_names, text, |_| {})
}

fn start_hidden_consult_configured(
    library_names: &[&str],
    text: &str,
    configure: impl FnOnce(&mut WasmGame),
) -> ConsultFixture {
    let mut wasm = WasmGame::new();
    wasm.initialize_empty_match(vec!["Alice".to_string(), "Bob".to_string()], 20, 1);
    configure(&mut wasm);
    let alice = PlayerId::from_index(0);
    wasm.game.turn.active_player = alice;
    wasm.game.turn.priority_player = Some(alice);
    wasm.game.turn.phase = Phase::FirstMain;
    wasm.game.turn.step = None;
    wasm.runner_awaiting_priority = true;

    let consult = CardDefinitionBuilder::new(CardId::new(), "Consultation Probe")
        .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Black]]))
        .card_types(vec![CardType::Sorcery])
        .parse_text(text)
        .expect("consultation probe should parse");
    let debug = format!("{:?}", consult.spell_effect);
    assert!(debug.contains("ConsultTopOfLibraryEffect") && debug.contains("Reveal"),
        "probe must compile to a reveal-mode consultation: {debug}");
    let spell = wasm.game.create_object_from_definition(&consult, alice, Zone::Hand);
    wasm.game.player_mut(alice).unwrap().mana_pool.add(ManaSymbol::Black, 1);

    // Created bottom first: the last placeholder is the top card.
    let mut library = Vec::new();
    for slot in (0..library_names.len()).rev() {
        library.push(wasm.game.create_hidden_card_placeholder(
            alice,
            Zone::Library,
            slot as u16,
            consult_commitment(slot),
        ));
    }
    library.reverse();

    wasm.priority_epoch_checkpoint = Some(wasm.capture_replay_checkpoint());
    wasm.pending_decision = Some(DecisionContext::Priority(PriorityContext::new(&wasm.game,
        alice,
        compute_legal_actions(&wasm.game, alice).expect("fixture has complete replacement state"),
    ).expect("fixture has complete replacement state")));
    dispatch_priority_action_matching(
        &mut wasm,
        |action| matches!(action, LegalAction::CastSpell { spell_id, .. } if *spell_id == spell),
    );
    dispatch_select_options_until_priority(&mut wasm);
    dispatch_pass_priority(&mut wasm);
    dispatch_pass_priority(&mut wasm);
    ConsultFixture { wasm, alice, library }
}

/// Supply a card identity the way the transport does before an answer is
/// applied (a private opening for the peek, a public one for the reveal).
/// `index` counts from the top; the fixture gave the top card slot 0.
fn open_consult_card(fixture: &mut ConsultFixture, index: usize, library_names: &[&str]) {
    let slot = index;
    fixture
        .wasm
        .reveal_hidden_slot_input(RevealHiddenSlotInput {
            owner: 0,
            slot: slot as u16,
            card_name: library_names[index].to_string(),
            commitment: Some(consult_commitment(slot)),
            recompute_decision: false,
        })
        .expect("consulted card opening should apply");
}

fn consult_hint(wasm: &WasmGame) -> Option<VerifiedConsultHint> {
    match wasm.pending_decision.as_ref()? {
        DecisionContext::Boolean(boolean) => boolean.ui_hints.verified_consult,
        DecisionContext::SelectObjects(objects) => objects.ui_hints.verified_consult,
        _ => None,
    }
}

fn dispatch_consult_reveal(wasm: &mut WasmGame, ids: &[ObjectId]) -> Result<(), String> {
    let decision = wasm.pending_decision.take().expect("expected a consultation reveal");
    let command = UiCommand::SelectObjects {
        object_ids: ids.iter().map(|id| id.0).collect(),
        object_stable_ids: Vec::new(),
        object_hidden_refs: Vec::new(),
    };
    let result = if wasm.pending_live_continuation.is_some() {
        wasm.dispatch_live_priority_continuation(decision, command)
    } else {
        wasm.dispatch_live_priority_response(decision, command)
    };
    result.map(|_| ()).map_err(|error| format!("{error:?}"))?;
    // Verified mode opens the owner's hand-reveal window after every event;
    // a long consultation has many (see `decline_hand_reveal_windows`).
    for _ in 0..512 {
        let open = matches!(wasm.pending_decision.as_ref(), Some(DecisionContext::SelectObjects(objects))
            if objects.description == "You may reveal cards with a casting permission for this event");
        if !open {
            break;
        }
        disclosure_command(wasm, UiCommand::SelectObjects {
            object_ids: Vec::new(), object_stable_ids: Vec::new(), object_hidden_refs: Vec::new(),
        }).map_err(|_| "declining the hand reveal window was rejected".to_string())?;
        HAND_WINDOWS.with(|count| count.set(count.get() + 1));
    }
    Ok(())
}

thread_local! {
    static HAND_WINDOWS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A rejected dispatch builds a `JsValue` error, which panics off wasm32.
/// Either way the answer did not apply.
fn consult_reveal_is_rejected(wasm: &mut WasmGame, ids: &[ObjectId]) -> bool {
    let previous_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        dispatch_consult_reveal(wasm, ids)
    }));
    std::panic::set_hook(previous_hook);
    !matches!(outcome, Ok(Ok(())))
}

fn library_shuffles(wasm: &WasmGame, player: PlayerId) -> usize {
    wasm.game
        .crypto_audit_operations_since(0)
        .iter()
        .filter(|operation| matches!(operation,
            ironsmith::game_state::HiddenInfoOperation::LibraryShuffle { player: owner, .. }
                if *owner == player))
        .count()
}

fn hand_names(wasm: &WasmGame, player: PlayerId) -> Vec<String> {
    object_names(&wasm.game, &wasm.game.player(player).unwrap().hand.to_vec())
}

#[test]
fn verified_consult_peek_reveals_the_whole_run_in_one_answer_then_rerandomizes() {
    let _id_counter_guard = crate::test_id_counter_guard();
    let mut fixture = start_hidden_consult(&CONSULT_LIBRARY);
    let alice = fixture.alice;
    assert_eq!(
        consult_hint(&fixture.wasm),
        Some(VerifiedConsultHint::PeekOffer { cards: CONSULT_LIBRARY.len() }),
        "the owner should be offered a private look at the unseen library",
    );

    // The yes answer's private view must ask for exactly the owner-only
    // openings peers will authorize: viewer = owner = Alice, every card.
    for index in 0..CONSULT_LIBRARY.len() {
        open_consult_card(&mut fixture, index, &CONSULT_LIBRARY);
    }
    let before = fixture.wasm.capture_crypto_audit_state();
    dispatch_decision_select_option(&mut fixture.wasm, 1);
    fixture.wasm.update_crypto_requirements_from(before);
    let private_opens = fixture.wasm.last_crypto_requirements.iter().filter(|requirement| {
        requirement.requirement_type == "private_open"
            && requirement.owner == 0
            && requirement.viewer == Some(0)
            && requirement.zone == "library"
    }).count();
    assert_eq!(private_opens, CONSULT_LIBRARY.len(), "{:?}", fixture.wasm.last_crypto_requirements);
    assert!(fixture.wasm.active_viewed_cards.is_none(), "the peek is not presented as a viewed-cards panel");

    // The owner's engine now knows the hit, fourth from the top.
    assert_eq!(
        consult_hint(&fixture.wasm),
        Some(VerifiedConsultHint::RevealPrefix { suggested_count: 4, peeked: true }),
    );
    let shuffles_before = library_shuffles(&fixture.wasm, alice);
    dispatch_consult_reveal(&mut fixture.wasm, &fixture.library[..4]).expect("the run should apply");

    assert_eq!(hand_names(&fixture.wasm, alice), vec!["Grizzly Bears".to_string()]);
    let graveyard = object_names(&fixture.wasm.game, &fixture.wasm.game.player(alice).unwrap().graveyard.to_vec());
    assert_eq!(graveyard.iter().filter(|name| name.as_str() != "Consultation Probe").count(), 3);
    assert_eq!(fixture.wasm.game.player(alice).unwrap().library.len(), 2);
    assert_eq!(
        library_shuffles(&fixture.wasm, alice),
        shuffles_before + 1,
        "the two peeked cards left in the library must be re-randomized",
    );
}

#[test]
fn verified_consult_rejects_a_run_past_the_stopping_point() {
    let _id_counter_guard = crate::test_id_counter_guard();
    let mut fixture = start_hidden_consult(&CONSULT_LIBRARY);
    for index in 0..CONSULT_LIBRARY.len() {
        open_consult_card(&mut fixture, index, &CONSULT_LIBRARY);
    }
    dispatch_decision_select_option(&mut fixture.wasm, 1);
    // Five cards: one past Grizzly Bears.
    assert!(
        consult_reveal_is_rejected(&mut fixture.wasm, &fixture.library[..5]),
        "revealing past the hit must be rejected",
    );
}

#[test]
fn verified_consult_rejects_a_run_that_skips_the_top_card() {
    let _id_counter_guard = crate::test_id_counter_guard();
    let mut fixture = start_hidden_consult(&CONSULT_LIBRARY);
    for index in 0..CONSULT_LIBRARY.len() {
        open_consult_card(&mut fixture, index, &CONSULT_LIBRARY);
    }
    dispatch_decision_select_option(&mut fixture.wasm, 1);
    assert!(
        consult_reveal_is_rejected(&mut fixture.wasm, &fixture.library[1..4]),
        "a run must start at the top",
    );
}

#[test]
fn verified_consult_without_peek_reveals_one_card_per_answer_and_never_shuffles() {
    let _id_counter_guard = crate::test_id_counter_guard();
    let mut fixture = start_hidden_consult(&CONSULT_LIBRARY);
    let alice = fixture.alice;
    dispatch_decision_select_option(&mut fixture.wasm, 0);
    let shuffles_before = library_shuffles(&fixture.wasm, alice);
    let mut answers = 0;
    for index in 0..4 {
        assert_eq!(
            consult_hint(&fixture.wasm),
            Some(VerifiedConsultHint::RevealPrefix { suggested_count: 1, peeked: false }),
            "card {index}: without a peek only the next card is certain",
        );
        open_consult_card(&mut fixture, index, &CONSULT_LIBRARY);
        dispatch_consult_reveal(&mut fixture.wasm, &fixture.library[index..=index]).expect("reveal");
        answers += 1;
    }
    assert_eq!(answers, 4);
    assert_eq!(hand_names(&fixture.wasm, alice), vec!["Grizzly Bears".to_string()]);
    assert_eq!(library_shuffles(&fixture.wasm, alice), shuffles_before);
}

#[test]
fn verified_consult_offers_no_peek_when_a_known_card_sits_below_unknown_ones() {
    let _id_counter_guard = crate::test_id_counter_guard();
    let mut wasm = WasmGame::new();
    wasm.initialize_empty_match(vec!["Alice".to_string(), "Bob".to_string()], 20, 1);
    let alice = PlayerId::from_index(0);
    let bob = PlayerId::from_index(1);
    let mut library = Vec::new();
    for slot in 0..4u16 {
        library.push(wasm.game.create_hidden_card_placeholder(
            alice, Zone::Library, slot, consult_commitment(slot as usize)));
    }
    assert!(wasm.game.verified_consult_peek_candidates(alice).is_some());
    // Bob knows the bottom card (say he put it there): re-randomizing around
    // it would need a non-top kept card, so no peek is offered.
    wasm.game.remember_library_group(bob, alice, &library[..1], false);
    assert!(wasm.game.verified_consult_peek_candidates(alice).is_none());
}

/// Engine side of the comparison benchmark (the crypto and network side is
/// `ironsmith-verifier-ziffle`'s `consult_batch_benchmark` example). Run with
/// `cargo test -p ironsmith-web-session --lib verified_consult_engine_replay_benchmark -- --ignored --nocapture`.
///
/// Each answer replays the resolution from its checkpoint, so card by card
/// is quadratic in the number of revealed cards. Every seat pays this about
/// three times per answer (token authorization, quorum dry run, apply).
#[test]
#[ignore]
fn verified_consult_engine_replay_benchmark() {
    let _id_counter_guard = crate::test_id_counter_guard();
    for size in [20usize, 40, 60] {
        // The only creature is at the bottom: the whole library is revealed.
        let mut names = vec!["Swamp"; size];
        names[size - 1] = "Grizzly Bears";
        for peek in [false, true] {
            // No "rest into your graveyard": each card moved there is its own
            // event with its own hand-reveal window, which would swamp the
            // consultation's cost identically in both flows.
            let mut fixture = start_hidden_consult_with(
                &names,
                "Reveal cards from the top of your library until you reveal a creature card. Put that card into your hand.",
            );
            HAND_WINDOWS.with(|count| count.set(0));
            let started = std::time::Instant::now();
            let mut answers = 1;
            if peek {
                for index in 0..size {
                    open_consult_card(&mut fixture, index, &names);
                }
            }
            dispatch_decision_select_option(&mut fixture.wasm, usize::from(peek));
            let mut next = 0;
            while next < size {
                let Some(VerifiedConsultHint::RevealPrefix { suggested_count, .. }) = consult_hint(&fixture.wasm) else {
                    panic!("expected a reveal prompt at card {next}");
                };
                for index in next..next + suggested_count {
                    if !peek {
                        open_consult_card(&mut fixture, index, &names);
                    }
                }
                let run = fixture.library[next..next + suggested_count].to_vec();
                dispatch_consult_reveal(&mut fixture.wasm, &run).expect("reveal run");
                next += suggested_count;
                answers += 1;
            }
            if hand_names(&fixture.wasm, fixture.alice).is_empty() {
                let pending = format!("{:?}", fixture.wasm.pending_decision);
                panic!("size {size} peek {peek}: unfinished, pending {}", &pending[..pending.len().min(1500)]);
            }
            println!(
                "library {size:>3} {:<12} consult answers {answers:>3}  hand windows {:>3}  engine {:>8.1} ms",
                if peek { "batched" } else { "card by card" },
                HAND_WINDOWS.with(|count| count.get()),
                started.elapsed().as_secs_f64() * 1000.0,
            );
        }
    }
}


/// Peek-batched consultation of ten cards, then "the rest into your
/// graveyard": nine graveyard events while the hit sits privately in hand.
/// Returns how many hand-reveal windows the owner had to answer.
fn consult_rest_to_graveyard_hand_windows(decklist_gate: bool) -> usize {
    let mut names = vec!["Swamp"; 10];
    names[9] = "Grizzly Bears";
    let mut fixture = start_hidden_consult_configured(
        &names,
        "Reveal cards from the top of your library until you reveal a creature card. Put that card into your hand and the rest into your graveyard.",
        |wasm| if decklist_gate {
            // Match setup found no event-linked hand-reveal cast in any decklist.
            wasm.game.set_hidden_hand_event_reveal_players([]);
        },
    );
    for index in 0..names.len() {
        open_consult_card(&mut fixture, index, &names);
    }
    dispatch_decision_select_option(&mut fixture.wasm, 1);
    HAND_WINDOWS.with(|count| count.set(0));
    let Some(VerifiedConsultHint::RevealPrefix { suggested_count, .. }) = consult_hint(&fixture.wasm) else {
        panic!("expected a reveal prompt");
    };
    assert_eq!(suggested_count, names.len());
    let run = fixture.library.clone();
    dispatch_consult_reveal(&mut fixture.wasm, &run).expect("reveal run");
    assert_eq!(hand_names(&fixture.wasm, fixture.alice), vec!["Grizzly Bears".to_string()]);
    assert_eq!(fixture.wasm.game.player(fixture.alice).unwrap().graveyard.len(), 10,
        "nine Swamps and the consultation itself");
    HAND_WINDOWS.with(|count| count.get())
}

#[test]
fn verified_consult_rest_to_graveyard_opens_no_hand_window_without_hand_reveal_casts() {
    let _id_counter_guard = crate::test_id_counter_guard();
    assert_eq!(consult_rest_to_graveyard_hand_windows(true), 0);
}

#[test]
fn verified_consult_rest_to_graveyard_keeps_hand_windows_without_a_decklist() {
    let _id_counter_guard = crate::test_id_counter_guard();
    // Unknown decklists may hold an event-linked hand-reveal cast: one
    // window per event (the hand-move and each graveyard move).
    assert!(consult_rest_to_graveyard_hand_windows(false) >= 9);
}
