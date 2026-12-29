//! Self-contained 4-player Commander hot-path microbenchmarks.
//! Run with `cargo bench -p ironsmith-engine --bench multiplayer_hotpaths`.
//! Excludes setup/teardown and reports median + p95 latency per scenario.

use ironsmith::ability::Ability;
use ironsmith::cards::builders::CardDefinitionBuilder;
use ironsmith::costs::{Cost, PaymentReason};
use ironsmith::decision::compute_legal_actions;
use ironsmith::filter::ObjectFilter;
use ironsmith::grant::{GrantSpec, Grantable};
use ironsmith::mana::{ManaCost, ManaSymbol};
use ironsmith::mana_payment::{ManaPaymentRequest, plan_first_mana_payment};
use ironsmith::static_abilities::StaticAbility;
use ironsmith::{
    CardId, CardType, ColorSet, GameState, ObjectId, PlayerId, PowerToughness, Subtype, TotalCost,
    Zone,
};
use std::{hint::black_box, time::Instant};

fn report(name: &str, mut samples_ns: Vec<u128>) {
    samples_ns.sort_unstable();
    let n = samples_ns.len();
    let median = samples_ns[n / 2];
    let p95 = samples_ns[(n * 95) / 100];
    println!(
        "{name:<28}  median {:>8.2} µs  p95 {:>8.2} µs  (samples={n})",
        median as f64 / 1_000.0,
        p95 as f64 / 1_000.0
    );
}

fn bear_def(id: CardId, name: &str) -> ironsmith::cards::CardDefinition {
    CardDefinitionBuilder::new(id, name)
        .card_types(vec![CardType::Creature])
        .subtypes(vec![Subtype::Bear])
        .color_indicator(ColorSet::GREEN)
        .power_toughness(PowerToughness::fixed(2, 2))
        .build()
}

fn bench_replacement_generation() {
    let mut game = GameState::new(vec!["P0".into(), "P1".into(), "P2".into(), "P3".into()], 40);
    let token = bear_def(CardId::new(), "Food Bear");
    for p in 0..4 {
        let player = PlayerId::from_index(p);
        for _ in 0..35 {
            game.create_object_from_definition(&token, player, Zone::Battlefield);
        }
    }

    let rep_abilities = [
        StaticAbility::umbra_armor(),
        StaticAbility::enters_tapped_ability(),
        StaticAbility::prevent_all_combat_damage_to_self(),
        StaticAbility::prevent_all_combat_damage_to_permanents_matching(
            ObjectFilter::creature().you_control(),
        ),
        StaticAbility::bloodthirst(1),
    ];
    for (idx, ability) in rep_abilities.into_iter().enumerate() {
        let def = CardDefinitionBuilder::new(CardId::new(), format!("RepSource{idx}"))
            .card_types(vec![CardType::Enchantment])
            .with_ability(Ability::static_ability(ability))
            .build();
        game.create_object_from_definition(
            &def,
            PlayerId::from_index((idx % 4) as u8),
            Zone::Battlefield,
        );
    }

    game.refresh_continuous_state().unwrap();
    game.update_replacement_effects().unwrap();

    const SAMPLES: usize = 200;
    let mut times = Vec::with_capacity(SAMPLES);
    for _ in 0..SAMPLES {
        let mut cloned = game.clone();
        cloned.create_object_from_definition(&token, PlayerId::from_index(0), Zone::Battlefield);
        let start = Instant::now();
        cloned.update_replacement_effects().unwrap();
        black_box(&cloned.effect_store.replacement_effects);
        times.push(start.elapsed().as_nanos());
    }
    report("replacement_generation", times);
}

fn bench_continuous_wide_board() {
    let mut game = GameState::new(vec!["P0".into(), "P1".into(), "P2".into(), "P3".into()], 40);
    let bear = bear_def(CardId::new(), "Wide Bear");
    let mut ids: Vec<ObjectId> = Vec::with_capacity(120);
    for p in 0..4 {
        let player = PlayerId::from_index(p);
        for _ in 0..30 {
            ids.push(game.create_object_from_definition(&bear, player, Zone::Battlefield));
        }
    }

    for i in 0..10 {
        let filter = match i % 3 {
            0 => ObjectFilter::creature().you_control(),
            1 => ObjectFilter::creature().opponent_controls(),
            _ => ObjectFilter::creature(),
        };
        let anthem = CardDefinitionBuilder::new(CardId::new(), format!("Anthem{i}"))
            .card_types(vec![CardType::Enchantment])
            .with_ability(Ability::static_ability(StaticAbility::anthem(filter, 1, 1)))
            .build();
        game.create_object_from_definition(
            &anthem,
            PlayerId::from_index((i % 4) as u8),
            Zone::Battlefield,
        );
    }

    game.refresh_continuous_state().unwrap();
    for &id in &ids {
        black_box(game.calculated_characteristics_arc(id).unwrap());
    }

    const SAMPLES: usize = 150;
    let mut times = Vec::with_capacity(SAMPLES);
    for _ in 0..SAMPLES {
        let mut cloned = game.clone();
        cloned.create_object_from_definition(&bear, PlayerId::from_index(0), Zone::Battlefield);
        let start = Instant::now();
        cloned.refresh_continuous_state().unwrap();
        for &id in &ids {
            black_box(cloned.calculated_characteristics_arc(id).unwrap());
        }
        times.push(start.elapsed().as_nanos());
    }
    report("continuous_wide_board", times);
}

fn bench_mana_planner_priority_loop() {
    let mut game = GameState::new(vec!["P0".into(), "P1".into(), "P2".into(), "P3".into()], 40);
    let payer = PlayerId::from_index(0);
    let land = CardDefinitionBuilder::new(CardId::new(), "Forest Source")
        .card_types(vec![CardType::Land])
        .with_ability(Ability::mana(
            TotalCost::from_cost(Cost::tap()),
            vec![ManaSymbol::Green],
        ))
        .build();
    for _ in 0..24 {
        game.create_object_from_definition(&land, payer, Zone::Battlefield);
    }
    for p in 1..4 {
        let filler = bear_def(CardId::new(), "Opp Bear");
        for _ in 0..12 {
            game.create_object_from_definition(&filler, PlayerId::from_index(p), Zone::Battlefield);
        }
    }
    for i in 0..4 {
        let anthem = CardDefinitionBuilder::new(CardId::new(), format!("ManaAnthem{i}"))
            .card_types(vec![CardType::Enchantment])
            .with_ability(Ability::static_ability(StaticAbility::anthem(
                ObjectFilter::creature().you_control(),
                1,
                1,
            )))
            .build();
        game.create_object_from_definition(&anthem, payer, Zone::Battlefield);
    }

    game.refresh_continuous_state().unwrap();
    let request = ManaPaymentRequest::new(
        payer,
        game.new_object_id(),
        PaymentReason::CastSpell,
        ManaCost::from_pips(vec![
            vec![ManaSymbol::Generic(4)],
            vec![ManaSymbol::Green],
            vec![ManaSymbol::Green],
        ]),
    );

    const SAMPLES: usize = 300;
    let mut times = Vec::with_capacity(SAMPLES);
    for _ in 0..SAMPLES {
        let start = Instant::now();
        let plan = black_box(plan_first_mana_payment(&game, &request).unwrap());
        assert!(plan.payable);
        times.push(start.elapsed().as_nanos());
    }
    report("mana_planner_priority_loop", times);
}

fn bench_grant_and_legal_actions() {
    let mut game = GameState::new(vec!["P0".into(), "P1".into(), "P2".into(), "P3".into()], 40);
    let p0 = PlayerId::from_index(0);

    let gy_grant = CardDefinitionBuilder::new(CardId::new(), "Graveyard Grant")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 4))
        .with_ability(Ability::static_ability(StaticAbility::grants(
            GrantSpec::new(
                Grantable::play_from(),
                ObjectFilter::creature(),
                Zone::Graveyard,
            ),
        )))
        .build();
    game.create_object_from_definition(&gy_grant, p0, Zone::Battlefield);

    let land_grant = CardDefinitionBuilder::new(CardId::new(), "Land Grant")
        .card_types(vec![CardType::Enchantment])
        .with_ability(Ability::static_ability(StaticAbility::grants(
            GrantSpec::play_lands_from_graveyard(),
        )))
        .build();
    game.create_object_from_definition(&land_grant, p0, Zone::Battlefield);

    let gy_creature = bear_def(CardId::new(), "Graveyard Bear");
    for _ in 0..20 {
        game.create_object_from_definition(&gy_creature, p0, Zone::Graveyard);
    }
    let land = CardDefinitionBuilder::new(CardId::new(), "Mana Land")
        .card_types(vec![CardType::Land])
        .with_ability(Ability::mana(
            TotalCost::from_cost(Cost::tap()),
            vec![ManaSymbol::Green],
        ))
        .build();
    for _ in 0..8 {
        game.create_object_from_definition(&land, p0, Zone::Battlefield);
    }
    for p in 1..4 {
        let opp = bear_def(CardId::new(), "Opp Creature");
        for _ in 0..10 {
            game.create_object_from_definition(&opp, PlayerId::from_index(p), Zone::Battlefield);
        }
    }

    game.turn.active_player = p0;
    game.turn.priority_player = Some(p0);
    game.refresh_continuous_state().unwrap();
    game.update_replacement_effects().unwrap();

    const SAMPLES: usize = 200;
    let mut times = Vec::with_capacity(SAMPLES);
    for _ in 0..SAMPLES {
        let start = Instant::now();
        let actions = black_box(compute_legal_actions(&game, p0).unwrap());
        assert!(!actions.is_empty());
        times.push(start.elapsed().as_nanos());
    }
    report("grant_and_legal_actions", times);
}

fn main() {
    if std::env::args_os().any(|arg| arg == "--list") {
        return;
    }

    bench_replacement_generation();
    bench_continuous_wide_board();
    bench_mana_planner_priority_loop();
    bench_grant_and_legal_actions();
}
