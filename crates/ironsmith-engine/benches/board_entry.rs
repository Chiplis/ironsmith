//! Run with `cargo bench -p ironsmith-engine --bench board_entry`.
//! Entry may eagerly apply layers. Measure entry plus the first board read
//! as well as isolated reads on the same board. Exclude setup and teardown.
use ironsmith::ability::Ability;
use ironsmith::cards::builders::CardDefinitionBuilder;
use ironsmith::filter::ObjectFilter;
use ironsmith::static_abilities::StaticAbility;
use ironsmith::{
    CardId, CardType, ColorSet, GameState, ObjectId, PlayerId, PowerToughness, Subtype, Zone,
};
use std::{hint::black_box, time::Instant};

fn read_board(game: &GameState, ids: &[ObjectId]) {
    for &id in ids {
        black_box(game.calculated_characteristics_arc(black_box(id)).unwrap());
    }
}

fn measure(anthem: bool) {
    let mut root = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    let player = PlayerId::from_index(0);
    let bear = CardDefinitionBuilder::new(CardId::new(), "Bear")
        .card_types(vec![CardType::Creature])
        .subtypes(vec![Subtype::Bear])
        .color_indicator(ColorSet::GREEN)
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    let mut ids = Vec::with_capacity(13);
    for _ in 0..12 {
        ids.push(root.create_object_from_definition(&bear, player, Zone::Battlefield));
    }
    if anthem {
        let buff = CardDefinitionBuilder::new(CardId::new(), "Anthem")
            .card_types(vec![CardType::Enchantment])
            .with_ability(Ability::static_ability(StaticAbility::anthem(
                ObjectFilter::creature().you_control(),
                1,
                1,
            )))
            .build();
        root.create_object_from_definition(&buff, player, Zone::Battlefield);
    }
    root.refresh_continuous_state().unwrap();
    read_board(&root, &ids);

    const SAMPLES: usize = 5_000;
    let mut combined = Vec::with_capacity(SAMPLES);
    let mut first = Vec::with_capacity(SAMPLES);
    let mut warm = Vec::with_capacity(SAMPLES);
    for _ in 0..SAMPLES {
        let mut game = root.clone();
        read_board(&game, &ids);
        let start = Instant::now();
        ids.push(game.create_object_from_definition(&bear, player, Zone::Battlefield));
        let read = Instant::now();
        read_board(&game, &ids);
        let end = Instant::now();
        combined.push((end - start).as_nanos());
        first.push((end - read).as_nanos());

        let start = Instant::now();
        for _ in 0..10 {
            read_board(&game, &ids);
        }
        warm.push(start.elapsed().as_nanos() / 10);
        let expected = Some(if anthem { 3 } else { 2 });
        for &id in &ids {
            let chars = game.calculated_characteristics_arc(id).unwrap();
            assert_eq!((chars.power, chars.toughness), (expected, expected));
        }
        ids.pop();
    }
    for (name, mut times) in [
        ("entry + read", combined),
        ("first read", first),
        ("warm read", warm),
    ] {
        times.sort_unstable();
        println!(
            "anthem={anthem}  {name:<12}  median {} ns  p10 {} ns  p90 {} ns",
            times[SAMPLES / 2],
            times[SAMPLES / 10],
            times[SAMPLES * 9 / 10]
        );
    }
}

fn main() {
    // This standalone benchmark has no libtest cases for nextest to discover.
    if std::env::args_os().any(|arg| arg == "--list") {
        return;
    }

    measure(false);
    measure(true);
}
