//! Cast costs are paid through the priority loop. Only the duplicate-payment
//! probes start in a pending cast, to submit otherwise invalid UI choices.
use super::*;
use ironsmith::{
    ChooseSpec, ColorSet, Effect, EffectContext, EffectExecutor, GiftGivenEvent, LegalAction,
    ManaSymbol, ObjectKind, OptionalCostsPaid, PriorityLoopState, PriorityResponse, StackEntry,
    Subtype, Target, TriggerQueue,
    alternative_cast::CastingMethod,
    compute_legal_actions,
    decision::{GameProgress, SelectFirstDecisionMaker},
    effects::{CopySpellEffect, CreateTokenCopyEffect},
    game_loop::{
        CastStage, GameLoopError, PendingCast, apply_decision_context_with_dm,
        apply_priority_response_with_dm, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
};
use ironsmith_core::OptionalCostKind::{Casualty, Gift};

fn price(d: &CardDefinition, casualty: bool) -> usize {
    d.optional_costs
        .iter()
        .position(|o| o.kind == if casualty { Casualty } else { Gift })
        .expect("printed optional cost")
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
}
fn gather(g: &mut GameState, q: &mut TriggerQueue) {
    try_drain_pending_trigger_events(g, q).unwrap();
    put_triggers_on_stack_with_dm(g, q, &mut SelectFirstDecisionMaker).unwrap();
}
fn cannot_repeat(def: &CardDefinition, i: usize) {
    // Try both an inflated count and duplicate announcements of one price.
    for request in [vec![(i, 2)], vec![(i, 1), (i, 1)]] {
        let mut g = game();
        let id = g.create_object_from_definition(def, A, Zone::Stack);
        let mut state = PriorityLoopState::new(g.players_in_game());
        state.pending_cast = Some(PendingCast::new(
            id,
            Zone::Hand,
            A,
            Default::default(),
            CastStage::ChoosingOptionalCosts,
            None,
            vec![],
            CastingMethod::Normal,
            OptionalCostsPaid::from_costs(&def.optional_costs),
            None,
            id,
        ));
        let result = apply_priority_response_with_dm(
            &mut g,
            &mut TriggerQueue::new(),
            &mut state,
            &PriorityResponse::OptionalCosts(request),
            &mut SelectFirstDecisionMaker,
        );
        assert!(
            matches!(&result,Err(GameLoopError::ActionCancelled(message))
                if message.contains("nonrepeatable optional cost")),
            "duplicate optional response: {result:?}"
        );
        assert!(g.stack.is_empty());
    }
}
fn offer(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A).unwrap().into_iter().find(
        |a| matches!(a,LegalAction::CastSpell{spell_id,from_zone:Zone::Hand,..} if *spell_id==id),
    )
}
fn cast(
    g: &mut GameState,
    id: ObjectId,
    cost: Option<usize>,
    queue: &mut TriggerQueue,
) -> ObjectId {
    let stable = g.object(id).unwrap().stable_id;
    let action = offer(g, id).expect("cast from hand");
    let mut state = PriorityLoopState::new(g.players_in_game());
    let dm = &mut SelectFirstDecisionMaker;
    let mut progress = apply_priority_response_with_dm(
        g,
        queue,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        dm,
    )
    .unwrap();
    for _ in 0..24 {
        if state.pending_cast.is_none() && state.pending_method_selection.is_none() {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("cast interrupted")
        };
        progress = if state
            .pending_cast
            .as_ref()
            .is_some_and(|p| p.stage == CastStage::ChoosingOptionalCosts)
        {
            let selected = cost.map(|i| vec![(i, 1)]).unwrap_or_default();
            apply_priority_response_with_dm(
                g,
                queue,
                &mut state,
                &PriorityResponse::OptionalCosts(selected),
                dm,
            )
        } else {
            apply_decision_context_with_dm(g, queue, &mut state, &ctx, dm)
        }
        .unwrap();
    }
    assert!(state.pending_cast.is_none() && state.pending_method_selection.is_none());
    let spell = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(spell).unwrap().zone, Zone::Stack);
    assert!(g.stack.iter().any(|s| s.object_id == spell));
    if let Some(i) = cost {
        assert_eq!(
            g.object(spell).unwrap().optional_costs_paid.times_paid(i),
            1
        );
    }
    spell
}

fn prepare(g: &mut GameState, d: &CardDefinition, mana: &str) -> ObjectId {
    for pip in mana.chars() {
        let color = match pip {
            'W' => ManaSymbol::White,
            'U' => ManaSymbol::Blue,
            'B' => ManaSymbol::Black,
            'R' => ManaSymbol::Red,
            'G' => ManaSymbol::Green,
            'C' => ManaSymbol::Colorless,
            _ => panic!(),
        };
        g.player_mut(A).unwrap().mana_pool.add(color, 1);
    }
    g.create_object_from_definition(d, A, Zone::Hand)
}

fn vanilla() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Volunteer")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(3, 4))
        .build()
}
fn support(g: &mut GameState, d: &CardDefinition) {
    let vanilla = vanilla();
    g.create_object_from_definition(&vanilla, B, Zone::Battlefield);
    for p in [A, B] {
        for _ in 0..6 {
            g.create_object_from_definition(&vanilla, p, Zone::Library);
        }
    }
    if matches!(
        d.card.name.as_str(),
        "Long River's Pull" | "Make Disappear" | "Bilbo's Gambit"
    ) {
        let id = g.create_object_from_definition(&vanilla, B, Zone::Stack);
        g.push_to_stack(StackEntry::new(id, B));
    }
    if d.card.name == "Flawless Forgery" {
        let instant = CardDefinitionBuilder::new(CardId::new(), "Cantrip")
            .card_types(vec![CardType::Instant])
            .build();
        g.create_object_from_definition(&instant, B, Zone::Graveyard);
    }
}
fn sacrifice(d: &CardDefinition, rule: &str, mana: &str, n: i32) {
    let mandatory = rule == "sac";
    let idx = (!mandatory).then(|| price(d, true));
    if rule == "payment" {
        cannot_repeat(d, idx.unwrap());
    }
    for pay in [false, true] {
        let mut g = game();
        support(&mut g, d);
        let id = prepare(&mut g, d, mana);
        if mandatory && !pay {
            assert!(
                offer(&g, id).is_none(),
                "cannot sacrifice an opponent's creature"
            );
            continue;
        }
        let small = (!mandatory).then(|| creature(&mut g, "Below threshold", n - 1, 4));
        let mut donor = vanilla();
        if mandatory {
            donor.card.card_types.push(CardType::Artifact);
        }
        donor.card.power_toughness = Some(PowerToughness::fixed(n, 4));
        let victim = g.create_object_from_definition(&donor, A, Zone::Battlefield);
        let stable = g.object(victim).unwrap().stable_id;
        let depth = g.stack.len();
        let mut q = TriggerQueue::new();
        let spell = cast(&mut g, id, if pay { idx } else { None }, &mut q);
        let remnant = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(
            g.object(remnant).unwrap().zone,
            if pay {
                Zone::Graveyard
            } else {
                Zone::Battlefield
            }
        );
        if let Some(other) = small {
            assert!(g.battlefield.contains(&other));
        }
        assert_eq!(g.stack[depth].object_id, spell);
        if mandatory {
            continue;
        }
        gather(&mut g, &mut q);
        assert_eq!(g.stack.len(), depth + 1 + usize::from(pay));
        if pay {
            assert!(g.stack.last().unwrap().is_ability);
            resolve(&mut g);
            assert_eq!(g.stack.len(), depth + 2);
            let copy = g.stack.last().unwrap();
            assert_ne!(copy.object_id, spell);
            assert_eq!(
                g.object(copy.object_id).unwrap().kind,
                ObjectKind::SpellCopy
            );
            assert_eq!(g.stack[depth].object_id, spell);
            if rule == "order" {
                let copy_id = copy.object_id;
                let counters_original = d.card.name == "Make Disappear"
                    && copy.targets.contains(&Target::Object(spell));
                resolve(&mut g);
                // Flawless Forgery and Audacious Swap may cast another
                // spell. Make Disappear may counter a spell underneath the
                // original, shifting its index, or be retargeted at it.
                assert!(!g.stack.iter().any(|entry| entry.object_id == copy_id));
                assert_eq!(
                    g.stack.iter().any(|e| e.object_id == spell),
                    !counters_original
                );
            }
        }
    }
}

fn check_gift(g: &GameState, kind: &str, expected: bool) {
    let n = usize::from(expected);
    match kind {
        "card" => assert_eq!(
            g.player(B).unwrap().library.len(),
            6 - n,
            "gift draws from opponent's library"
        ),
        "extra turn" => assert_eq!(
            g.turn_store.extra_turns,
            if expected { vec![B] } else { vec![] }
        ),
        _ => {
            let sub = match kind {
                "Food" => Subtype::Food,
                "Treasure" => Subtype::Treasure,
                "Octopus" => Subtype::Octopus,
                "tapped Fish" => Subtype::Fish,
                _ => panic!(),
            };
            let gifts: Vec<_> = g
                .battlefield
                .iter()
                .copied()
                .filter(|id| {
                    let o = g.object(*id).unwrap();
                    o.kind == ObjectKind::Token
                        && g.current_controller(*id) == Some(B)
                        && o.subtypes.contains(&sub)
                })
                .collect();
            assert_eq!(gifts.len(), n);
            if expected && matches!(kind, "tapped Fish" | "Octopus") {
                let id = gifts[0];
                let size = if kind == "tapped Fish" { 1 } else { 8 };
                assert_eq!(g.current_power(id), Some(size));
                assert_eq!(g.current_toughness(id), Some(size));
                assert_eq!(g.is_tapped(id), size == 1);
                assert_eq!(g.current_colors(id), Some(ColorSet::BLUE));
            }
        }
    }
    let recipients: Vec<_> = g
        .turn_store
        .turn_history
        .event_records
        .iter()
        .filter_map(|r| r.event.downcast::<GiftGivenEvent>())
        .map(|e| (e.player, e.recipient))
        .collect();
    assert_eq!(recipients, if expected { vec![(A, B)] } else { vec![] });
}

fn gift(d: &CardDefinition, rule: &str, mana: &str, kind: &str) {
    let mut g = game();
    let i = price(d, false);
    support(&mut g, d);
    let v = vanilla();
    if !matches!(d.card.name.as_str(), "Starforged Sword" | "Scrapshooter") {
        creature(&mut g, "Friendly", 3, 5);
    }
    if d.card.name == "Wear Down" {
        for _ in 0..2 {
            let art = CardDefinitionBuilder::new(CardId::new(), "Relic")
                .card_types(vec![CardType::Artifact])
                .build();
            g.create_object_from_definition(&art, B, Zone::Battlefield);
        }
    }
    for _ in 0..3 {
        g.create_object_from_definition(&v, A, Zone::Graveyard);
    }
    g.create_object_from_definition(&v, A, Zone::Hand);
    let id = prepare(&mut g, d, mana);
    let stable = g.object(id).unwrap().stable_id;
    let mut q = TriggerQueue::new();
    let spell = cast(&mut g, id, Some(i), &mut q);
    let entry = g.stack.last().unwrap();
    assert_eq!(entry.object_id, spell);
    assert_eq!(
        entry.chosen_player.or_else(|| g.chosen_player(spell)),
        Some(B)
    );
    check_gift(&g, kind, false);
    match rule {
        "announce" => {}
        "counter" => {
            let enemy = g.create_object_from_definition(&v, B, Zone::Battlefield);
            g.push_to_stack(StackEntry::ability(
                enemy,
                B,
                vec![Effect::counter(ChooseSpec::SpecificObject(spell))],
            ));
            resolve(&mut g);
            assert_eq!(
                g.object(g.find_object_by_stable_id(stable).unwrap())
                    .unwrap()
                    .zone,
                Zone::Graveyard
            );
            gather(&mut g, &mut q);
            assert!(!g.stack.iter().any(|s| s.object_id == spell));
            check_gift(&g, kind, false);
        }
        "copy" | "copyperm" => {
            let mut ctx = EffectContext::new_default(g.new_object_id(), A);
            CopySpellEffect::single(ChooseSpec::SpecificObject(spell))
                .execute(&mut g, &mut ctx)
                .unwrap();
            let copy = g.stack.last().unwrap();
            assert_ne!(copy.object_id, spell);
            assert_eq!(copy.optional_costs_paid.times_paid(i), 1);
            assert_eq!(
                copy.chosen_player
                    .or_else(|| g.chosen_player(copy.object_id)),
                Some(B)
            );
            if rule == "copyperm" {
                resolve(&mut g);
                resolve(&mut g);
                let original = g.find_object_by_stable_id(stable).unwrap();
                assert!(g.battlefield.contains(&original));
                assert_eq!(
                    g.object(original)
                        .unwrap()
                        .optional_costs_paid
                        .times_paid(i),
                    1
                );
                let prior = g.battlefield.clone();
                CreateTokenCopyEffect::one(ChooseSpec::SpecificObject(original))
                    .execute(&mut g, &mut ctx)
                    .unwrap();
                let token = *g
                    .battlefield
                    .iter()
                    .find(|x| !prior.contains(x))
                    .expect("new permanent copy");
                assert_eq!(
                    g.object(token).unwrap().optional_costs_paid.times_paid(i),
                    0
                );
            }
        }
        "permanent" => {
            resolve(&mut g);
            assert!(
                g.battlefield
                    .contains(&g.find_object_by_stable_id(stable).unwrap())
            );
            gather(&mut g, &mut q);
            assert!(!g.stack.is_empty());
            check_gift(&g, kind, false);
            for _ in 0..3 {
                if g.stack.is_empty() {
                    break;
                }
                assert!(g.stack.last().unwrap().is_ability);
                resolve(&mut g);
            }
            check_gift(&g, kind, true);
        }
        "resolve" => {
            assert!(g.player(B).unwrap().hand.is_empty());
            resolve(&mut g);
            check_gift(&g, kind, true);
            if d.card.name == "Cruelclaw's Heist" {
                // An empty-handed opponent must draw before we choose a card.
                assert!(g.player(B).unwrap().hand.is_empty());
                assert!(g.exile.iter().any(|x| g.object(*x).unwrap().owner == B));
            }
        }
        _ => panic!(),
    }
}

fn actual(route: &str, name: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn targets() {
    let d = actual("into-the-flood-maw", "Into the Flood Maw");
    let mut g = game();
    let art = CardDefinitionBuilder::new(CardId::new(), "Relic")
        .card_types(vec![CardType::Artifact])
        .build();
    let relic = g.create_object_from_definition(&art, B, Zone::Battlefield);
    let id = g.create_object_from_definition(&d, A, Zone::Stack);
    let i = price(&d, false);
    for promised in [false, true] {
        let mut paid = OptionalCostsPaid::from_costs(&d.optional_costs);
        if promised {
            paid.pay_times(i, 1);
        }
        g.object_mut(id).unwrap().optional_costs_paid = paid;
        let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            &g,
            g.object(id).unwrap().spell_effect.as_ref().unwrap(),
            A,
            Some(id),
            None,
        );
        assert_eq!(
            req.iter()
                .any(|r| r.legal_targets.contains(&Target::Object(relic))),
            promised
        );
    }
    // No artifact or enchantment exists on the new board for the ETB.
    gift(
        &actual("scrapshooter", "Scrapshooter"),
        "announce",
        "CGG",
        "card",
    );
}

pub(super) fn run(c: &Case) {
    let parts: Vec<_> = c.scenario.split(':').collect();
    match parts.as_slice() {
        ["shared", "targets"] => targets(),
        ["shared", "permanent"] => gift(
            &actual("octomancer", "Octomancer"),
            "permanent",
            "CCCGU",
            "Octopus",
        ),
        ["shared", "order"] => gift(
            &actual("cruelclaw-s-heist", "Cruelclaw's Heist"),
            "resolve",
            "BB",
            "card",
        ),
        ["once"] => cannot_repeat(&c.def, price(&c.def, false)),
        ["sac", mana] => sacrifice(&c.def, "sac", mana, 3),
        [rule @ ("payment" | "order"), mana, n] => {
            sacrifice(&c.def, rule, mana, n.parse().unwrap())
        }
        [rule, mana, kind] => gift(&c.def, rule, mana, kind),
        _ => panic!(),
    }
}
