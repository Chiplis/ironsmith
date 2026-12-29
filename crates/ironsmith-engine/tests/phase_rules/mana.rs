use ironsmith::{
    costs::PaymentReason,
    decision::{DecisionMaker, GameProgress, LegalAction},
    decisions::context::{DecisionContext, NumberContext},
    game_loop::*,
    game_state::StackEntry,
    mana::ManaCost,
    mana_payment::{ManaPaymentRequest, plan_first_mana_payment},
    *,
};
const A: PlayerId = PlayerId(0);
fn game() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
    g.turn.active_player = A;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.priority_player = Some(A);
    g
}
fn put(g: &mut GameState, name: &str, text: &str, zone: Zone) -> ObjectId {
    let def = ironsmith_compiler_runtime::compile_to_runtime_definition(name, text, false).unwrap();
    g.create_object_from_definition(&def, A, zone)
}
#[derive(Default)]
struct Offers(Vec<u32>);
impl DecisionMaker for Offers {
    fn decide_boolean(&mut self, _: &GameState, c: &decisions::context::BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        if c.player == A {
            self.0.push(c.max);
        }
        c.min
    }
}
#[test]
fn phase_rules_payment_includes_triggered_mana() {
    let mut g = game();
    let forest = put(
        &mut g,
        "Forest",
        "Type: Basic Land — Forest\n({T}: Add {G}.)",
        Zone::Battlefield,
    );
    let aura = put(
        &mut g,
        "Overgrowth",
        "Mana cost: {2}{G}\nType: Enchantment — Aura\nEnchant land\nWhenever enchanted land is tapped for mana, its controller adds an additional {G}{G}.",
        Zone::Battlefield,
    );
    assert!(g.attach_object_to_target(aura, object::AttachmentTarget::Object(forest)));
    let spell = put(
        &mut g,
        "Collective Voyage",
        "Mana cost: {G}\nType: Sorcery\nJoin forces — Starting with you, each player may pay any amount of mana. Each player searches their library for up to X basic land cards, where X is the total amount of mana paid this way, puts them onto the battlefield tapped, then shuffles.",
        Zone::Stack,
    );
    g.refresh_continuous_state().unwrap();
    g.push_to_stack(StackEntry::new(spell, A));
    let mut offers = Offers::default();
    resolve_stack_entry_with(&mut g, &mut offers)
        .unwrap()
        .expect_complete();
    assert_eq!(offers.0, [3]);
    assert!(!g.is_tapped(forest));
}
#[test]
fn phase_rules_payment_avoids_lethal_life_cost() {
    let mut g = game();
    let source = put(
        &mut g,
        "Aggravated Assault",
        "Mana cost: {2}{R}\nType: Enchantment\n{3}{R}{R}: Untap all creatures you control.",
        Zone::Battlefield,
    );
    for _ in 0..4 {
        put(
            &mut g,
            "Mountain",
            "Type: Basic Land — Mountain\n({T}: Add {R}.)",
            Zone::Battlefield,
        );
    }
    let confluence = put(
        &mut g,
        "Mana Confluence",
        "Type: Land\n{T}, Pay 1 life: Add one mana of any color.",
        Zone::Battlefield,
    );
    let treasure = put(
        &mut g,
        "Treasure",
        "Type: Artifact — Treasure\n{T}, Sacrifice this artifact: Add one mana of any color.",
        Zone::Battlefield,
    );
    g.players[0].life = 1;
    g.refresh_continuous_state().unwrap();
    let mut req = ManaPaymentRequest::new(
        A,
        source,
        PaymentReason::Effect,
        ManaCost::from_symbols(vec![
            ManaSymbol::Generic(3),
            ManaSymbol::Red,
            ManaSymbol::Red,
        ]),
    );
    let plan = plan_first_mana_payment(&g, &req).unwrap();
    assert!(plan.mana_ability_steps.iter().any(|s| s.source == treasure));
    assert!(
        !plan
            .mana_ability_steps
            .iter()
            .any(|s| s.source == confluence)
    );
    req.preferences.required_sources.push(confluence);
    assert!(
        plan_first_mana_payment(&g, &req)
            .unwrap()
            .mana_ability_steps
            .iter()
            .any(|s| s.source == confluence)
    );
}
#[test]
fn phase_rules_adamant_payment_prefers_matching_mana() {
    let mut g = game();
    let spell = put(
        &mut g,
        "Slaying Fire",
        "Mana cost: {2}{R}\nType: Instant\nSlaying Fire deals 3 damage to any target.\nAdamant — If at least three red mana was spent to cast this spell, it deals 4 damage instead.",
        Zone::Hand,
    );
    g.players[0].mana_pool.add(ManaSymbol::Colorless, 2);
    g.players[0].mana_pool.add(ManaSymbol::Red, 3);
    let mut req = ManaPaymentRequest::new(
        A,
        spell,
        PaymentReason::CastSpell,
        ManaCost::from_symbols(vec![ManaSymbol::Generic(2), ManaSymbol::Red]),
    );
    let plan = plan_first_mana_payment(&g, &req).unwrap();
    assert_eq!(plan.expected_pool_after_payment.colorless, 2);
    req.preferences.actual_mana_allocation = ironsmith::mana::ActualManaAllocation::from_symbols([
        ManaSymbol::Colorless,
        ManaSymbol::Colorless,
        ManaSymbol::Red,
    ]);
    let manual = plan_first_mana_payment(&g, &req).unwrap();
    assert_eq!(manual.expected_pool_after_payment.red, 2);
}
#[test]
fn phase_rules_mana_ability_announces_hybrid_before_payment() {
    let mut g = game();
    let land = put(
        &mut g,
        "Sunken Ruins",
        "Type: Land\n{T}: Add {C}.\n{U/B}, {T}: Add {U}{U}, {U}{B}, or {B}{B}.",
        Zone::Battlefield,
    );
    g.players[0].mana_pool.add(ManaSymbol::Blue, 1);
    g.players[0].mana_pool.add(ManaSymbol::Black, 1);
    g.refresh_continuous_state().unwrap();
    let action = compute_legal_actions(&g, A)
        .unwrap()
        .into_iter()
        .rev()
        .find(|a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==land))
        .unwrap();
    let mut q = TriggerQueue::new();
    let mut state = PriorityLoopState::new(2);
    let mut dm = Offers::default();
    let first = apply_priority_response_with_dm(
        &mut g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        &mut dm,
    )
    .unwrap();
    let GameProgress::NeedsDecisionCtx(DecisionContext::HybridChoice(choice)) = first else {
        panic!("expected hybrid declaration")
    };
    let black = choice
        .options
        .iter()
        .find(|o| o.symbol == ManaSymbol::Black)
        .unwrap()
        .index;
    let second = apply_priority_response_with_dm(
        &mut g,
        &mut q,
        &mut state,
        &PriorityResponse::HybridChoice(black),
        &mut dm,
    )
    .unwrap();
    assert!(matches!(
        second,
        GameProgress::NeedsDecisionCtx(DecisionContext::ManaPayment(_))
    ));
    let pending = state.pending_mana_ability.as_ref().unwrap();
    assert_eq!(pending.mana_cost.pips(), [vec![ManaSymbol::Black]]);
    let plan = &pending.pending_mana_payment.as_ref().unwrap().plan;
    assert_eq!(plan.expected_pool_after_payment.blue, 1);
    let confirm = PriorityResponse::ManaPaymentPlan(mana_payment::ManaPaymentResponse::Confirm {
        plan_id: plan.id,
        request_hash: plan.request_hash,
    });
    apply_priority_response_with_dm(&mut g, &mut q, &mut state, &confirm, &mut dm).unwrap();
    assert!(state.pending_mana_ability.is_none());
    assert!(g.is_tapped(land));
    assert_eq!(g.players[0].mana_pool.total(), 3);
}

#[test]
fn phase_rules_restricted_x_ignores_large_wrong_color_pool() {
    const LEYLINE_TYRANT: &str = "Mana cost: {2}{R}{R}\nType: Creature — Dragon\nPower/Toughness: 4/4\nFlying\nYou don't lose unspent red mana as steps and phases end.\nWhen this creature dies, you may pay any amount of {R}. When you do, it deals that much damage to any target.";
    let mut g = game();
    let dragon = put(&mut g, "Leyline Tyrant", LEYLINE_TYRANT, Zone::Battlefield);
    let AbilityKind::Triggered(trigger) = g.current_ability(dragon, 2).unwrap().kind else {
        panic!("death trigger expected")
    };
    g.push_to_stack(StackEntry::ability(dragon, A, trigger.effects));
    // Each affordability probe clones the game. Compare work on identical
    // positions so a regression is detectable without timing the machine.
    let probes = |blue| {
        let mut position = g.clone();
        position.players[0].mana_pool.add(ManaSymbol::Blue, blue);
        let mut offers = Offers::default();
        take_work_counts();
        resolve_stack_entry_with(&mut position, &mut offers)
            .unwrap()
            .expect_complete();
        assert_eq!(offers.0, [0]);
        assert_eq!(position.players[0].mana_pool.blue, u64::from(blue));
        take_work_counts()
    };
    let counts = [20, 2000].map(probes);
    if cfg!(feature = "perf-counters") {
        let [small, large] = counts.map(|work| {
            work.into_iter()
                .find(|(name, _)| *name == "game clones")
                .expect("game clone counter")
                .1
        });
        assert!(large <= small, "game clones grew from {small} to {large}");
    }
}

#[test]
fn phase_rules_pinned_mana_honors_spend_as_though_and_reserves_colorless() {
    use ManaSymbol::*;
    let mut g = game();
    put(
        &mut g,
        "Mycosynth Lattice",
        "Mana cost: {6}\nType: Artifact\nAll permanents are artifacts in addition to their other types.\nAll cards that aren't on the battlefield, spells, and permanents are colorless.\nPlayers may spend mana as though it were mana of any color.",
        Zone::Battlefield,
    );
    let agent = put(
        &mut g,
        "Agent of Stromgald",
        "Mana cost: {R}\nType: Creature — Human Knight\nPower/Toughness: 1/1\n{R}: Add {B}.",
        Zone::Battlefield,
    );
    g.refresh_continuous_state().unwrap();
    g.players[0].mana_pool.add(Red, 1);
    g.players[0].mana_pool.add(Green, 1);
    let reason = PaymentReason::ActivateManaAbility;
    let mut request = ManaPaymentRequest::new(A, agent, reason, ManaCost::from_symbols(vec![Red]))
        .with_spend_policy(g.mana_spend_policy_for_reason(A, Some(agent), reason));
    request.preferences.actual_mana_allocation = mana::ActualManaAllocation::from_symbols([Green]);
    let plan = plan_first_mana_payment(&g, &request).unwrap();
    assert_eq!(plan.expected_pool_after_payment.red, 1);
    let source = put(
        &mut g,
        "Sowing Mycospawn",
        "Mana cost: {3}{G}\nType: Creature — Eldrazi Drone\nPower/Toughness: 3/3\nKicker {1}{C}",
        Zone::Hand,
    );
    g.players[0].mana_pool.green = 0;
    g.players[0].mana_pool.add(Blue, 4);
    g.players[0].mana_pool.add(Black, 1);
    g.players[0].mana_pool.add(Colorless, 1);
    g.refresh_continuous_state().unwrap();
    let reason = PaymentReason::CastSpell;
    let mut request = ManaPaymentRequest::new(
        A,
        source,
        reason,
        ManaCost::from_symbols(vec![Generic(4), Green, Colorless]),
    )
    .with_spend_policy(g.mana_spend_policy_for_reason(A, Some(source), reason));
    request.preferences.actual_mana_allocation =
        mana::ActualManaAllocation::from_symbols([Colorless, Blue, Blue, Blue, Blue, Black]);
    let plan = plan_first_mana_payment(&g, &request).unwrap();
    assert_eq!(plan.expected_pool_after_payment.red, 1);
    assert_eq!(plan.expected_pool_after_payment.colorless, 0);
}

#[test]
fn phase_rules_ranked_payment_does_not_trade_last_life_to_save_sources() {
    let mut g = game();
    let source = put(&mut g, "Payment", "Type: Artifact", Zone::Battlefield);
    let lethal = put(
        &mut g,
        "Double producer",
        "Type: Land\n{T}, Pay 1 life: Add {R}{R}.",
        Zone::Battlefield,
    );
    for _ in 0..2 {
        put(
            &mut g,
            "Single producer",
            "Type: Artifact\n{T}, Sacrifice this artifact: Add {R}.",
            Zone::Battlefield,
        );
    }
    g.players[0].life = 1;
    g.refresh_continuous_state().unwrap();
    let req = ManaPaymentRequest::new(
        A,
        source,
        PaymentReason::Effect,
        ManaCost::from_symbols(vec![ManaSymbol::Red, ManaSymbol::Red]),
    );
    let ranked = mana_payment::plan_mana_payment(&g, &req).unwrap();
    assert!(ranked.iter().any(|plan| {
        plan.mana_ability_steps
            .iter()
            .any(|step| step.source == lethal)
    }));
    assert!(
        ranked[0]
            .mana_ability_steps
            .iter()
            .all(|step| step.source != lethal)
    );
}
