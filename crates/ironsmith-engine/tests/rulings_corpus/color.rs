//! Check colors and color identity independently of the mana actually spent.
//! Devotion cases test the shared symbol counter, not resolution of each payoff.
use super::*;
use ironsmith::continuous::{ContinuousEffect, EffectTarget, Modification};
use ironsmith::object::AttachmentTarget;
use ironsmith::{
    AbilityKind, Color, ColorSet, Effect, ManaCost, ManaSymbol, StackEntry, TotalCost, Until,
};

fn color(ch: char) -> Color {
    match ch {
        'W' => Color::White,
        'U' => Color::Blue,
        'B' => Color::Black,
        'R' => Color::Red,
        'G' => Color::Green,
        _ => panic!("bad color {ch}"),
    }
}

fn place(g: &mut GameState, c: &Case, z: Zone) -> ObjectId {
    let id = g.create_object_from_definition(&c.def, A, z);
    if z == Zone::Stack {
        g.push_to_stack(StackEntry::new(id, A));
    }
    id
}

fn permanent(c: &Case) -> bool {
    !c.def.card.is_sorcery() && !c.def.card.is_instant()
}

fn zones(c: &Case, kind: &str, expected: ColorSet) {
    let mut mismatches = Vec::new();
    for z in [
        Zone::Hand,
        Zone::Library,
        Zone::Graveyard,
        Zone::Exile,
        Zone::Command,
        Zone::Ante,
        Zone::OutsideGame,
        Zone::Stack,
        Zone::Battlefield,
    ] {
        if z == Zone::Battlefield && !permanent(c) {
            continue;
        }
        let mut g = game();
        let id = place(&mut g, c, z);
        let actual = g.current_colors(id).unwrap();
        if kind == "artifact" {
            assert_eq!(actual, expected, "{z:?}");
            assert!(g.current_has_card_type(id, CardType::Artifact));
        } else if kind == "god" {
            assert_eq!(
                g.current_has_card_type(id, CardType::Creature),
                z != Zone::Battlefield,
                "{z:?}"
            );
            if z == Zone::Battlefield {
                let pip = ManaSymbol::from_color(
                    Color::ALL
                        .into_iter()
                        .find(|c| expected.contains(*c))
                        .unwrap(),
                );
                let d = CardDefinitionBuilder::new(CardId::new(), "Devotion source")
                    .card_types(vec![CardType::Enchantment])
                    .mana_cost(ManaCost::from_symbols(vec![pip; 7]))
                    .build();
                g.create_object_from_definition(&d, A, Zone::Battlefield);
                assert!(g.current_has_card_type(id, CardType::Creature));
            }
        } else {
            if actual != ColorSet::COLORLESS {
                mismatches.push((z, actual));
            }
            assert!(!expected.is_empty());
            assert_eq!(
                g.object(id)
                    .unwrap()
                    .mana_cost
                    .as_ref()
                    .unwrap()
                    .pips()
                    .iter()
                    .flatten()
                    .filter_map(|s| s.unit_color())
                    .collect::<ColorSet>(),
                expected
            );
        }
    }
    assert!(
        mismatches.is_empty(),
        "Expected colorless in every zone, got {mismatches:?}"
    );
}

fn devoid(c: &Case, kind: &str) {
    let mut g = game();
    let id = place(&mut g, c, Zone::Battlefield);
    let has = |g: &GameState| {
        g.current_abilities(id)
            .unwrap()
            .iter()
            .any(|a| matches!(&a.kind,AbilityKind::Static(s) if s.is_devoid()))
    };
    assert!(has(&g));
    assert_eq!(g.current_colors(id), Some(ColorSet::COLORLESS));
    let change = if kind == "paint" {
        Modification::SetColors(ColorSet::RED)
    } else {
        Modification::RemoveAllAbilities
    };
    let effect = ContinuousEffect::new(g.new_object_id(), B, EffectTarget::Specific(id), change)
        .until(Until::EndOfTurn);
    g.effect_store.continuous_effects.add_effect(effect);
    assert_eq!(has(&g), kind == "paint");
    assert_eq!(
        g.current_colors(id),
        Some(if kind == "paint" {
            ColorSet::RED
        } else {
            ColorSet::COLORLESS
        })
    );
}

fn identity(c: &Case, kind: &str, expected: ColorSet) {
    let mut g = game();
    for face in &c.faces {
        g.register_linked_face_definition(face);
    }
    if kind == "both" {
        assert_eq!(c.faces.len(), 2);
    }
    for def in &c.faces {
        let id = g.create_object_from_definition(def, A, Zone::Library);
        assert_eq!(
            g.object_color_identity(g.object(id).unwrap()),
            expected,
            "{}",
            def.card.name
        );
    }
    if kind == "identity" {
        let id = place(&mut g, c, Zone::Hand);
        assert_eq!(g.current_colors(id), Some(ColorSet::COLORLESS));
        assert!(!expected.is_empty());
    }
}

fn devotion(c: &Case, kind: &str, symbols: &str) {
    let mut g = game();
    let in_play = permanent(c);
    place(
        &mut g,
        c,
        if in_play {
            Zone::Battlefield
        } else {
            Zone::Stack
        },
    );
    let a = symbols.chars().next().map(color).unwrap_or(Color::Blue);
    let b = if kind == "pair" {
        Color::Black
    } else {
        Color::ALL.into_iter().find(|x| *x != a).unwrap()
    };
    let b = symbols.chars().map(color).find(|x| *x != a).unwrap_or(b);
    assert_ne!(a, b);
    let pair = ColorSet::from(a).with(b);
    let own = |color| {
        if in_play {
            symbols
                .chars()
                .map(self::color)
                .filter(|v| *v == color)
                .count()
        } else {
            0
        }
    };
    let check = |g: &GameState, first: usize, second: usize, both: usize| {
        assert_eq!(g.devotion_to_color(A, a), own(a) + first);
        assert_eq!(g.devotion_to_color(A, b), own(b) + second);
        assert_eq!(g.devotion_to_colors(A, pair), own(a) + own(b) + both);
    };
    check(&g, 0, 0, 0);
    let x = ManaSymbol::from_color(a);
    let y = ManaSymbol::from_color(b);
    let mut builder = CardDefinitionBuilder::new(CardId::new(), "Contribution")
        .card_types(vec![CardType::Enchantment]);
    let (pips, delta) = match kind {
        "hybrid" | "pair" => (
            vec![
                vec![x, y],
                vec![ManaSymbol::Generic(2), x],
                vec![x, ManaSymbol::Life(2)],
            ],
            (3, 1, 3),
        ),
        "text" => {
            builder = builder.with_activated(
                TotalCost::mana(ManaCost::from_symbols(vec![x, x])),
                vec![Effect::gain_life(1)],
            );
            (vec![vec![y]], (0, 1, 1))
        }
        "aura" => {
            builder = builder.subtypes(vec![ironsmith::Subtype::Aura]);
            (vec![vec![x], vec![x]], (2, 0, 2))
        }
        "generic" => (
            vec![
                vec![ManaSymbol::Generic(4)],
                vec![ManaSymbol::Colorless],
                vec![ManaSymbol::X],
                vec![x],
            ],
            (1, 0, 1),
        ),
        _ => unreachable!(),
    };
    let d = builder.mana_cost(ManaCost::from_pips(pips)).build();
    let obj = g.create_object_from_definition(&d, A, Zone::Battlefield);
    if kind == "aura" {
        let opponent = CardDefinitionBuilder::new(CardId::new(), "Opponent")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(3, 3))
            .build();
        let other = g.create_object_from_definition(&opponent, B, Zone::Battlefield);
        assert!(g.attach_object_to_target(obj, AttachmentTarget::Object(other)));
        assert_eq!(g.controller_of_id(obj), Some(A));
        assert_eq!(g.devotion_to_color(B, a), 0);
    }
    check(&g, delta.0, delta.1, delta.2);
    g.move_object_by_effect(obj, Zone::Graveyard).unwrap();
    check(&g, 0, 0, 0);
}

fn boost(c: &Case, data: &str) {
    let mut g = game();
    let both: ColorSet = data[..2].chars().map(color).collect();
    let def = CardDefinitionBuilder::new(CardId::new(), "Two colors")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 4))
        .color_indicator(both)
        .build();
    let target = g.create_object_from_definition(&def, A, Zone::Battlefield);
    let other = creature(&mut g, "Colorless", 2, 4);
    assert_eq!(g.current_power(target), Some(2));
    let source = place(&mut g, c, Zone::Battlefield);
    if c.def.card.card_types.contains(&CardType::Enchantment) {
        assert!(g.attach_object_to_target(source, AttachmentTarget::Object(target)));
    }
    assert_eq!(
        g.current_power(target),
        Some(2 + data[2..3].parse::<i32>().unwrap())
    );
    assert_eq!(
        g.current_toughness(target),
        Some(4 + data[3..].parse::<i32>().unwrap())
    );
    assert_eq!(g.current_power(other), Some(2));
}

pub(super) fn run(c: &Case) {
    let (kind, data) = c.scenario.split_once(':').unwrap();
    let colors = || data.chars().map(color).collect::<ColorSet>();
    match kind {
        "zones" | "artifact" | "god" => zones(c, kind, colors()),
        "devoid" => {
            // A spell with the same cost and no devoid is colored. Compare
            // both active and last-known characteristics of the actual spell.
            let mut g = game();
            let plain = CardDefinitionBuilder::new(CardId::new(), "Control")
                .card_types(vec![CardType::Instant])
                .mana_cost(c.def.card.mana_cost.clone().unwrap())
                .build();
            let id = g.create_object_from_definition(&plain, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(id, A));
            assert_eq!(g.current_colors(id), Some(colors()));
            let spell = place(&mut g, c, Zone::Stack);
            assert_eq!(g.current_colors(spell), Some(ColorSet::COLORLESS));
            let snapshot = ironsmith::UnifiedObjectSnapshot::from_object_id(&g, spell).unwrap();
            assert_eq!(snapshot.colors, ColorSet::COLORLESS);
        }
        "remove" | "paint" => devoid(c, kind),
        "identity" | "both" => identity(c, kind, colors()),
        "back" => {
            let mut g = game();
            let id = g.create_object_from_definition(&c.faces[1], A, Zone::Battlefield);
            assert_eq!(g.current_colors(id), Some(colors()));
            assert_eq!(c.faces[1].card.color_indicator, Some(colors()));
        }
        "phyrexian" => {
            for pay_life in [false, true] {
                let mut g = game();
                let id = place(&mut g, c, Zone::Stack);
                let pips = c.def.card.mana_cost.as_ref().unwrap().pips();
                for pip in pips {
                    match pip[0] {
                        ManaSymbol::Generic(n) => {
                            g.object_mut(id).unwrap().mana_spent_to_cast.colorless += u64::from(n)
                        }
                        ManaSymbol::X => {}
                        _ if pay_life => g.player_mut(A).unwrap().life -= 2,
                        _ => g.object_mut(id).unwrap().mana_spent_to_cast.add(
                            pip.iter()
                                .copied()
                                .find(|s| s.unit_color().is_some())
                                .unwrap(),
                            1,
                        ),
                    }
                }
                assert_eq!(g.current_colors(id), Some(colors()));
                assert_eq!(g.player(A).unwrap().life < 20, pay_life);
            }
        }
        "aura" | "text" | "generic" | "hybrid" | "pair" => devotion(c, kind, data),
        "boost" => boost(c, data),
        _ => panic!("unknown color case {kind}"),
    }
}
