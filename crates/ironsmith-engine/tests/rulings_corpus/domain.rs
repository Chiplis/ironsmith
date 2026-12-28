//! Generic rulings exercise the shared rules subsystem with the printed card
//! as source. The devotion probe is a synthetic effect resolved on the stack.
use super::*;
use Subtype::{Forest, Island, Mountain, Plains, Swamp};
use ironsmith::{
    Ability, AbilityKind, ChooseSpec, Color, ColorSet, Effect, EffectContext, EffectExecutor,
    ManaCost, ManaSymbol, ObjectFilter, PlayerFilter, StackEntry, StaticAbility, Subtype,
    Supertype, TotalCost, TriggerQueue, Until, Value,
    ability::ActivatedAbilityRuntimeExt,
    costs::PaymentReason,
    decision::SelectFirstDecisionMaker,
    effect::ManaSpendPermission,
    effects::{
        EarthbendEffect, MoveToZoneEffect, RegisterManaSpendPermissionEffect, ResolvedTarget,
        helpers::resolve_value,
    },
    game_loop::{resolve_stack_entry_with, try_drain_pending_trigger_events},
    special_actions::perform_activate_mana_ability,
    triggers::Trigger,
};
use ironsmith_core::value_model::ManaSpendMode;

fn subject(g: &mut GameState, c: &Case) -> ObjectId {
    if c.def.card.is_sorcery() || c.def.card.is_instant() {
        let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(id, A));
        id
    } else {
        g.create_object_from_definition(&c.def, A, Zone::Battlefield)
    }
}

fn land(g: &mut GameState, p: PlayerId, types: &[Subtype]) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Test land")
        .card_types(vec![CardType::Land])
        .subtypes(types.to_vec())
        .build();
    g.create_object_from_definition(&d, p, Zone::Battlefield)
}

fn domain(c: &Case, kind: &str) {
    let mut g = game();
    let source = subject(&mut g, c);
    let ctx = EffectContext::new_default(source, A);
    let count = |g: &GameState| {
        resolve_value(
            g,
            &Value::BasicLandTypesAmong(ObjectFilter::land().you_control()),
            &ctx,
        )
        .unwrap()
    };
    land(&mut g, B, &[Island, Mountain]);
    assert_eq!(count(&g), 0);
    if kind == "domain" {
        let dual = land(&mut g, A, &[Plains, Island]);
        assert_eq!(count(&g), 2);
        land(&mut g, A, &[Plains, Island]);
        land(&mut g, A, &[Plains]);
        assert_eq!(count(&g), 2);
        land(&mut g, A, &[Forest, Swamp, Mountain]);
        assert_eq!(count(&g), 5);
        g.move_object_by_effect(dual, Zone::Graveyard).unwrap();
        assert_eq!(count(&g), 5);
    } else {
        for ty in [Subtype::Gate, Subtype::Desert, Subtype::Town] {
            land(&mut g, A, &[ty]);
            assert_eq!(count(&g), 0);
        }
        for (i, ty) in [Plains, Island, Swamp, Mountain, Forest]
            .into_iter()
            .enumerate()
        {
            land(&mut g, A, &[ty]);
            assert_eq!(count(&g), i as i32 + 1);
        }
    }
}

fn mana_indices(g: &GameState, id: ObjectId) -> Vec<usize> {
    g.current_abilities(id)
        .unwrap()
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(act) if act.is_runtime_mana_ability(g, id, A) => Some(i),
            _ => None,
        })
        .collect()
}

fn produce(g: &mut GameState, id: ObjectId, i: usize) {
    perform_activate_mana_ability(g, A, id, i, &mut SelectFirstDecisionMaker).unwrap();
}

fn land_type(c: &Case, kind: &str) {
    let mut g = game();
    let source = subject(&mut g, c);
    assert!(g.current_has_card_type(source, CardType::Land));
    assert!(!g.current_has_supertype(source, Supertype::Basic));
    let types = g.current_subtypes(source).unwrap();
    if let Some(dual) = kind.strip_prefix("dual:") {
        let mut colors = ColorSet::COLORLESS;
        for ty in types.iter().filter(|t| t.is_basic_land_type()) {
            colors = colors.with(match ty {
                Plains => Color::White,
                Island => Color::Blue,
                Swamp => Color::Black,
                Mountain => Color::Red,
                Forest => Color::Green,
                _ => unreachable!(),
            });
        }
        assert_eq!(colors, pips(dual).into_iter().collect::<ColorSet>());
        let mut produced = ColorSet::COLORLESS;
        for i in mana_indices(&g, source) {
            let mut branch = g.clone();
            produce(&mut branch, source, i);
            let pool = &branch.player(A).unwrap().mana_pool;
            assert_eq!(pool.total(), 1);
            for (n, color) in [pool.white, pool.blue, pool.black, pool.red, pool.green]
                .into_iter()
                .zip(Color::ALL)
            {
                if n != 0 {
                    produced = produced.with(color)
                }
            }
        }
        assert_eq!(produced, colors);
    } else {
        let ty = match kind {
            "Gate" => Subtype::Gate,
            "Desert" => Subtype::Desert,
            "Town" => Subtype::Town,
            _ => unreachable!(),
        };
        assert!(types.contains(&ty));
        assert!(!ty.is_basic_land_type());
        let bare = land(&mut g, A, &[ty]);
        assert!(mana_indices(&g, bare).is_empty());
        let forest = land(&mut g, A, &[ty, Forest]);
        let indices = mana_indices(&g, forest);
        assert_eq!(indices.len(), 1);
        produce(&mut g, forest, indices[0]);
        assert_eq!(g.player(A).unwrap().mana_pool.green, 1);
    }
}

fn snow(c: &Case, kind: &str) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    if matches!(kind, "snow" | "ordinary") {
        assert_eq!(g.current_has_supertype(id, Supertype::Snow), kind == "snow");
        assert_eq!(g.current_card_types(id).unwrap(), c.def.card.card_types);
        let plain = land(&mut g, A, &[Island]);
        assert!(!g.current_has_supertype(plain, Supertype::Snow));
        return;
    }
    let mut permission = ManaSpendPermission::any_color(PlayerFilter::You);
    permission.mode = ManaSpendMode::AnyType;
    if kind == "as-though" {
        RegisterManaSpendPermissionEffect {
            permission,
            until: Until::EndOfTurn,
            display: "Any type".into(),
        }
        .execute(&mut g, &mut EffectContext::new_default(id, A))
        .unwrap();
    }
    for symbol in Color::ALL
        .map(ManaSymbol::from_color)
        .into_iter()
        .chain([ManaSymbol::Colorless])
    {
        for snowy in [false, true] {
            let mut branch = g.clone();
            let mut b = CardDefinitionBuilder::new(CardId::new(), "Source")
                .card_types(vec![CardType::Artifact])
                .with_ability(Ability::mana(TotalCost::free(), vec![symbol]));
            if snowy {
                b = b.supertypes(vec![Supertype::Snow]);
            }
            let source = branch.create_object_from_definition(&b.build(), A, Zone::Battlefield);
            produce(&mut branch, source, 0);
            let can_pay = |sym| {
                branch.can_pay_mana_cost_with_reason(
                    A,
                    Some(id),
                    &ManaCost::from_symbols(vec![sym]),
                    0,
                    PaymentReason::ActivateAbility,
                )
            };
            assert!(can_pay(symbol));
            assert_eq!(can_pay(ManaSymbol::Snow), snowy, "{symbol:?}");
            if kind == "as-though" {
                assert!(can_pay(ManaSymbol::White));
            }
        }
    }
}

fn pips(raw: &str) -> Vec<Color> {
    raw.chars()
        .map(|ch| Color::from_mana_code_or_name(&ch.to_ascii_lowercase().to_string()).unwrap())
        .collect()
}

fn add_devotion(g: &mut GameState, color: Color, n: usize) {
    let d = CardDefinitionBuilder::new(CardId::new(), "Support")
        .card_types(vec![CardType::Enchantment])
        .mana_cost(ManaCost::from_symbols(vec![
            ManaSymbol::from_color(color);
            n
        ]))
        .build();
    g.create_object_from_definition(&d, A, Zone::Battlefield);
}

fn devotion(c: &Case, symbols: &str) {
    let mut g = game();
    let source = subject(&mut g, c);
    let colors = pips(symbols);
    let hue = colors.first().copied().unwrap_or(Color::Blue);
    let own = if g.object(source).unwrap().zone == Zone::Battlefield {
        colors.iter().filter(|x| **x == hue).count() as i32
    } else {
        0
    };
    let value = Value::Devotion {
        player: PlayerFilter::You,
        color: hue,
    };
    g.push_to_stack(StackEntry::ability(
        source,
        A,
        vec![Effect::gain_life(value)],
    ));
    for (support, gone) in [(0, false), (3, false), (3, true)] {
        let mut branch = g.clone();
        if support > 0 {
            add_devotion(&mut branch, hue, support);
        }
        if gone {
            branch.move_object_by_effect(source, Zone::Exile).unwrap();
        }
        resolve_stack_entry_with(&mut branch, &mut SelectFirstDecisionMaker)
            .unwrap()
            .expect_complete();
        assert_eq!(
            branch.player(A).unwrap().life,
            20 + support as i32 + if gone { 0 } else { own }
        );
    }
}

fn god(c: &Case, kind: &str, raw: &str) {
    let colors = pips(raw);
    let threshold = if colors.len() == 2 { 7 } else { 5 };
    for before in [
        threshold - colors.len() - 1,
        threshold - colors.len(),
        threshold,
    ] {
        let mut g = game();
        add_devotion(&mut g, colors[0], before);
        let observer = CardDefinitionBuilder::new(CardId::new(), "Observer")
            .card_types(vec![CardType::Artifact])
            .with_trigger(
                Trigger::enters_battlefield(ObjectFilter::creature(), None),
                vec![Effect::gain_life(1)],
            )
            .with_ability(Ability::static_ability(
                StaticAbility::enters_tapped_for_filter(ObjectFilter::creature()),
            ))
            .build();
        let source = g.create_object_from_definition(&observer, A, Zone::Battlefield);
        let hand = g.create_object_from_definition(&c.def, A, Zone::Hand);
        let stable = g.object(hand).unwrap().stable_id;
        let effect =
            MoveToZoneEffect::new(ChooseSpec::SpecificObject(hand), Zone::Battlefield, false);
        g.push_to_stack(StackEntry::ability(source, A, vec![Effect::new(effect)]));
        resolve_stack_entry_with(&mut g, &mut SelectFirstDecisionMaker)
            .unwrap()
            .expect_complete();
        let id = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(g.object(id).unwrap().zone, Zone::Battlefield);
        let creature = before + colors.len() >= threshold;
        assert_eq!(g.current_has_card_type(id, CardType::Creature), creature);
        if kind == "trigger" {
            let mut queue = TriggerQueue::new();
            try_drain_pending_trigger_events(&mut g, &mut queue).unwrap();
            assert_eq!(
                queue.entries.iter().filter(|t| t.source == source).count(),
                usize::from(creature),
                "devotion before entry {before}"
            );
        } else {
            assert_eq!(
                g.is_tapped(id),
                before >= threshold,
                "devotion before entry {before}"
            );
        }
    }
}

fn earth(c: &Case, kind: &str) {
    for colors in [ColorSet::COLORLESS, ColorSet::BLUE] {
        let mut g = game();
        let source = subject(&mut g, c);
        let d = CardDefinitionBuilder::new(CardId::new(), "Land")
            .card_types(vec![CardType::Land])
            .subtypes(vec![Forest])
            .supertypes(vec![Supertype::Snow])
            .color_indicator(colors)
            .build();
        let id = g.create_object_from_definition(&d, A, Zone::Battlefield);
        assert!(!g.current_has_card_type(id, CardType::Creature));
        assert_eq!(g.current_colors(id), Some(colors));
        let mut ctx =
            EffectContext::new_default(source, A).with_targets(vec![ResolvedTarget::Object(id)]);
        let target = ChooseSpec::target(ChooseSpec::Object(ObjectFilter::land().you_control()));
        EarthbendEffect::new(target, 2)
            .execute(&mut g, &mut ctx)
            .unwrap();
        assert!(g.current_has_card_type(id, CardType::Creature));
        // The shared earthbend-2 action resolves with the subject already
        // in play. Solid Ground adds one counter to every placement.
        let counters = if c.name == "Solid Ground" { 3 } else { 2 };
        assert_eq!(g.counter_count(id, CounterType::PlusOnePlusOne), counters);
        if kind == "earthcolor" {
            assert_eq!(g.current_colors(id), Some(colors));
        } else {
            assert!(g.current_has_card_type(id, CardType::Land));
            assert!(g.current_has_subtype(id, Forest));
            assert!(g.current_has_supertype(id, Supertype::Snow));
            let index = mana_indices(&g, id)[0];
            produce(&mut g, id, index);
            assert_eq!(g.player(A).unwrap().mana_pool.green, 1);
        }
    }
}

pub(super) fn run(c: &Case) {
    let scenario = c.scenario.as_str();
    let (kind, data) = scenario.split_once(':').unwrap_or((scenario, ""));
    match kind {
        "domain" | "types" => domain(c, kind),
        "dual" | "Town" | "Gate" | "Desert" => land_type(c, scenario),
        "payment" | "as-though" | "snow" | "ordinary" => snow(c, kind),
        "devotion" => devotion(c, data),
        "trigger" | "replacement" => god(c, kind, data),
        "earthbend" | "earthcolor" => earth(c, kind),
        _ => panic!("unknown family {scenario}"),
    }
}
