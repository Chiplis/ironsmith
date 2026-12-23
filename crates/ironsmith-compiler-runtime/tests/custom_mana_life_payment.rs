//! K'rrik's "for each {B} in a cost, you may pay 2 life rather than pay that
//! mana" for any colored or colorless symbol and any life price.
use ironsmith::mana::{ManaCost, ManaSymbol};
use ironsmith::mana_payment::{ManaPaymentRequest, mana_payment_life_options, plan_first_mana_payment};
use ironsmith::{GameState, PlayerId, Zone};
use ironsmith_compiled_artifact::CompiledCardArtifact;

const A: PlayerId = PlayerId(0);
const B: PlayerId = PlayerId(1);
const RED_LINE: &str = "For each {R} in a cost, you may pay 3 life rather than pay that mana.";

fn strict_artifact(name: &str, text: &str) -> (CompiledCardArtifact, ironsmith::CardDefinition) {
    let (result, loss) = ironsmith_compiler::parse_loss::capture(|| {
        ironsmith_compiler::word_claims::with_enforcement_options(true, true, || {
            ironsmith_compiler_runtime::compile_to_artifact(name, text, false)
        })
    });
    assert!(!loss.is_lossy(), "{}", loss.reasons_text());
    result.unwrap()
}

fn request(game: &GameState, source: ironsmith::ObjectId, cost: ManaCost) -> ManaPaymentRequest {
    let reason = ironsmith::costs::PaymentReason::CastSpell;
    let mut request = ManaPaymentRequest::new(A, source, reason, cost);
    request.life_payments = game.player_mana_life_payments_for_cost(A, Some(source), reason, &request.cost);
    request
}

#[ignore = "custom mechanic"]
#[test]
fn red_life_payment_compiles_renders_and_pays_only_red_pips() {
    let text = format!("Type: Creature\nPower/Toughness: 2/2\n{RED_LINE}");
    let (artifact, direct) = strict_artifact("Red K'rrik", &text);
    let restored = CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();
    for definition in [
        direct,
        ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&restored).unwrap(),
    ] {
        let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
        let source = game.create_object_from_definition(&definition, A, Zone::Battlefield);
        let rendered = game
            .calculated_characteristics(source)
            .unwrap()
            .static_abilities
            .iter()
            .map(|ability| ability.display())
            .collect::<Vec<_>>();
        assert!(
            rendered.iter().any(|line| format!("{line}.") == RED_LINE),
            "{rendered:?}"
        );
        assert_eq!(
            game.player_mana_life_payments(A, Some(source)),
            ironsmith::mana::ManaLifePayments::single(ManaSymbol::Red, 3)
        );
        assert!(game.player_mana_life_payments(B, Some(source)).is_empty());

        // {1}{R}{R}{B}: both red pips may be paid with 3 life each; black and
        // generic still need mana.
        let cost = ManaCost::from_symbols(vec![
            ManaSymbol::Generic(1),
            ManaSymbol::Red,
            ManaSymbol::Red,
            ManaSymbol::Black,
        ]);
        let request = request(&game, source, cost);
        let life_options = mana_payment_life_options(&game, &request);
        assert_eq!(life_options.iter().map(|(_, life)| *life).collect::<Vec<_>>(), vec![3, 3]);
        assert!(plan_first_mana_payment(&game, &request).is_err(), "no mana for {{1}}{{B}}");
        game.player_mut(A).unwrap().mana_pool.add(ManaSymbol::Black, 2);
        let plan = plan_first_mana_payment(&game, &request).unwrap();
        assert_eq!(plan.life_to_pay, 6);

        // A black-only cost gets no life alternative from a red permission.
        let black = request_for_black(&game, source);
        assert!(black.life_payments.is_empty());
        assert!(mana_payment_life_options(&game, &black).is_empty());
    }
}

fn request_for_black(game: &GameState, source: ironsmith::ObjectId) -> ManaPaymentRequest {
    request(game, source, ManaCost::from_symbols(vec![ManaSymbol::Black]))
}

#[ignore = "custom mechanic"]
#[test]
fn two_permissions_combine_by_symbol_and_keep_the_cheaper_price() {
    let red = ironsmith_compiler_runtime::compile_to_runtime_definition(
        "Red",
        &format!("Type: Artifact\n{RED_LINE}"),
        false,
    )
    .unwrap();
    let cheap_red = ironsmith_compiler_runtime::compile_to_runtime_definition(
        "Cheap red",
        "Type: Artifact\nFor each {R} in a cost, you may pay 1 life rather than pay that mana.",
        false,
    )
    .unwrap();
    let krrik = ironsmith_compiler_runtime::compile_to_runtime_definition(
        "Black",
        "Type: Artifact\nFor each {B} in a cost, you may pay 2 life rather than pay that mana.",
        false,
    )
    .unwrap();
    let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
    let source = game.create_object_from_definition(&red, A, Zone::Battlefield);
    game.create_object_from_definition(&krrik, A, Zone::Battlefield);
    let both = request(
        &game,
        source,
        ManaCost::from_pips(vec![vec![ManaSymbol::Red], vec![ManaSymbol::White, ManaSymbol::Black]]),
    );
    let lives = mana_payment_life_options(&game, &both)
        .into_iter()
        .map(|(_, life)| life)
        .collect::<Vec<_>>();
    assert_eq!(lives, vec![3, 2], "red pip at 3 life, {{W/B}} hybrid at 2 life");
    assert_eq!(plan_first_mana_payment(&game, &both).unwrap().life_to_pay, 5);

    game.create_object_from_definition(&cheap_red, A, Zone::Battlefield);
    let red_only = request(&game, source, ManaCost::from_symbols(vec![ManaSymbol::Red]));
    assert_eq!(plan_first_mana_payment(&game, &red_only).unwrap().life_to_pay, 1);
}
