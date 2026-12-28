//! Check the mana that reaches the pool, its spending permissions, and expiry.
use super::*;
use ironsmith::{
    AbilityKind, AttackEventTarget, Color, ColorSet, DecisionMaker, ManaCost,
    ManaSymbol::{Black, Blue, Colorless, Green, Red, White},
    StackEntry, Step, Subtype, Target, TriggerEvent, TriggerQueue,
    ability::ActivatedAbilityRuntimeExt,
    check_triggers,
    costs::PaymentReason::{ActivateAbility, CastSpell},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::ColorsContext,
    events::{
        BeginningOfPostcombatMainPhaseEvent, BeginningOfPrecombatMainPhaseEvent,
        CreatureAttackedEvent, SpellCastEvent,
    },
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::{AttachmentTarget, ObjectKind},
    special_actions::perform_activate_mana_ability,
};
fn named(n: &str) -> CardDefinition {
    super::subject(&json!({"route":n.to_lowercase().replace(' ',"-"),"faces":[n]})).remove(0)
}
fn body(t: CardType) -> CardDefinition {
    let b = CardDefinitionBuilder::new(CardId::new(), "Probe")
        .card_types(vec![t])
        .mana_cost(ManaCost::from_generic(1));
    if t == CardType::Creature {
        b.power_toughness(PowerToughness::fixed(2, 2)).build()
    } else {
        b.build()
    }
}
fn place(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, A, Zone::Battlefield)
}
struct Choice(Color);
impl DecisionMaker for Choice {
    fn decide_colors(&mut self, _: &GameState, c: &ColorsContext) -> Vec<Color> {
        if let Some(cs) = &c.available_colors {
            assert!(cs.contains(&self.0));
        }
        vec![self.0; c.count as usize]
    }
}
fn tap(g: &mut GameState, id: ObjectId, which: usize, dm: &mut dyn DecisionMaker) {
    g.remove_summoning_sickness(id);
    assert!(!g.is_tapped(id));
    let idx = g
        .current_abilities(id)
        .unwrap()
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(a) if a.is_runtime_mana_ability(g, id, A) => Some(i),
            _ => None,
        })
        .nth(which)
        .expect("mana ability");
    let before = g.stack.len();
    perform_activate_mana_ability(g, A, id, idx, dm).unwrap();
    assert_eq!(g.stack.len(), before);
    if g.battlefield.contains(&id) {
        assert!(g.is_tapped(id));
    }
}
fn spend(g: &mut GameState, d: &CardDefinition, z: Zone, amount: u32) -> bool {
    let obj = g.create_object_from_definition(d, A, z);
    let reason = if z == Zone::Stack {
        CastSpell
    } else {
        ActivateAbility
    };
    let before = g.players[0].mana_pool.total();
    let ok = g
        .try_pay_mana_cost_with_reason(A, Some(obj), &ManaCost::from_generic(amount), 0, reason)
        .unwrap();
    assert_eq!(
        g.players[0].mana_pool.total(),
        before - if ok { amount } else { 0 }
    );
    ok
}
fn keep(c: &Case, k: &str, rider: bool) {
    let mut g = game();
    let id = place(&mut g, &c.def);
    if rider {
        let zig = place(&mut g, &named("Ancient Ziggurat"));
        tap(
            &mut g,
            zig,
            0,
            &mut Choice(if k == "red" { Color::Red } else { Color::Green }),
        );
    } else {
        for sym in [Blue, Green, Red, Colorless] {
            g.player_mut(A).unwrap().mana_pool.add(sym, 1);
        }
        g.player_mut(B).unwrap().mana_pool.add(White, 2);
    }
    let n = if rider || matches!(k, "red" | "green") {
        1
    } else {
        4
    };
    for _ in 0..2 {
        g.empty_mana_pools().unwrap();
        let p = &g.players[0].mana_pool;
        assert_eq!(p.total(), n);
        match k {
            "red" | "convert-red" => assert_eq!(p.red, n as u64),
            "green" => assert_eq!(p.green, n as u64),
            "colorless" => assert_eq!(p.colorless, n as u64),
            "black" => assert_eq!(p.black, n as u64),
            "both" => assert_eq!((p.red, p.green, p.blue, p.colorless), (1, 1, 1, 1)),
            _ => panic!(),
        }
        assert_eq!(
            g.players[1].mana_pool.white,
            if k == "both" { 2 } else { 0 }
        );
        g.turn.turn_number += 1;
    }
    g.move_object_by_effect(id, Zone::Exile).unwrap();
    assert_eq!(g.players[0].mana_pool.total(), n);
    if rider {
        assert!(!spend(&mut g, &body(CardType::Sorcery), Zone::Stack, 1));
    }
    assert!(spend(
        &mut g.clone(),
        &body(CardType::Creature),
        Zone::Stack,
        1
    ));
    g.empty_mana_pools().unwrap();
    for p in g.players.iter() {
        assert_eq!(p.mana_pool.total(), 0);
        assert_eq!(p.life, 20);
    }
}
fn burn(c: &Case) {
    for count in 0..=2 {
        let mut g = game();
        for who in [A, B].into_iter().take(count) {
            g.create_object_from_definition(&c.def, who, Zone::Battlefield);
        }
        g.player_mut(A).unwrap().mana_pool.add(Blue, 3);
        g.player_mut(B).unwrap().mana_pool.add(Colorless, 1);
        g.empty_mana_pools().unwrap();
        assert!(g.stack.is_empty());
        assert_eq!(
            (g.players[0].life, g.players[1].life),
            if count == 0 { (20, 20) } else { (17, 19) }
        );
        assert_eq!(g.players[0].mana_pool.total(), 0);
    }
}
fn trigger(g: &mut GameState, id: ObjectId, ev: Option<TriggerEvent>) {
    let mut q = TriggerQueue::new();
    if let Some(e) = ev {
        for t in check_triggers(g, &e) {
            q.add(t);
        }
    } else {
        try_drain_pending_trigger_events(g, &mut q).unwrap();
    }
    q.entries.retain(|t| t.source == id);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    assert_eq!(g.stack.last().unwrap().object_id, id);
}
fn resolve(g: &mut GameState, dm: &mut impl DecisionMaker) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn entry(g: &mut GameState, d: &CardDefinition) {
    let id = g.create_object_from_definition(d, A, Zone::Hand);
    let x = g.move_object_by_effect(id, Zone::Battlefield).unwrap();
    trigger(g, x, None);
}
fn mandatory(c: &Case) {
    let mut g = game();
    let (symbol, n) = match c.name.as_str() {
        "Black Market" | "Elemental Resonance" => {
            let x = place(&mut g, &c.def);
            let pair = if c.name == "Black Market" {
                g.add_counters(x, CounterType::Charge, 3).unwrap();
                (Black, 3)
            } else {
                let d = CardDefinitionBuilder::new(CardId::new(), "Enchanted")
                    .card_types(vec![CardType::Artifact])
                    .mana_cost(ManaCost::from_symbols(vec![Blue, Blue]))
                    .build();
                let target = place(&mut g, &d);
                assert!(g.attach_object_to_target(x, AttachmentTarget::Object(target)));
                (Blue, 2)
            };
            let other = TriggerEvent::new_with_provenance(
                BeginningOfPostcombatMainPhaseEvent::new(A),
                Default::default(),
            );
            assert!(!check_triggers(&g, &other).iter().any(|t| t.source == x));
            trigger(
                &mut g,
                x,
                Some(TriggerEvent::new_with_provenance(
                    BeginningOfPrecombatMainPhaseEvent::new(A),
                    Default::default(),
                )),
            );
            pair
        }
        "Tangleroot" => {
            let x = place(&mut g, &c.def);
            let obj = g.create_object_from_definition(&body(CardType::Creature), B, Zone::Stack);
            g.push_to_stack(StackEntry::new(obj, B));
            let ev = TriggerEvent::new_with_provenance(
                SpellCastEvent::from_completed_cast(obj, B, Zone::Hand, &g),
                Default::default(),
            );
            trigger(&mut g, x, Some(ev));
            (Green, 1)
        }
        "Myr Moonvessel" | "Cathodion" | "Su-Chi" => {
            let id = place(&mut g, &c.def);
            g.move_object_by_effect(id, Zone::Graveyard).unwrap();
            trigger(&mut g, id, None);
            (
                Colorless,
                match c.name.as_str() {
                    "Cathodion" => 3,
                    "Su-Chi" => 4,
                    _ => 1,
                },
            )
        }
        _ => {
            entry(&mut g, &c.def);
            match c.name.as_str() {
                "Akki Rockspeaker" => (Red, 1),
                "Priest of Gix" => (Black, 3),
                "Priest of Urabrask" => (Red, 3),
                "Quirion Sentinel" => (Green, 1),
                _ => panic!(),
            }
        }
    };
    let i = usize::from(c.name == "Tangleroot");
    assert_eq!(g.players[i].mana_pool.total(), 0);
    // Default boolean response declines all "may" choices.
    resolve(&mut g, &mut Choice(Color::Green));
    let p = &g.players[i].mana_pool;
    assert_eq!(p.total(), n);
    assert_eq!(
        match symbol {
            Red => p.red,
            Black => p.black,
            Blue => p.blue,
            Green => p.green,
            Colorless => p.colorless,
            _ => panic!(),
        },
        n as u64
    );
    assert_eq!(g.players[1 - i].mana_pool.total(), 0);
    g.empty_mana_pools().unwrap();
    assert_eq!(g.players[i].mana_pool.total(), 0);
}
fn heartwood(c: &Case) {
    let mut g = game();
    let two = c.name == "Tenured Tethermage";
    if two {
        place(&mut g, &body(CardType::Land));
    }
    if c.name.contains("//") {
        let d = c
            .faces
            .iter()
            .find(|d| d.card.name == "Soul Tether")
            .unwrap();
        let x = g.create_object_from_definition(d, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(x, A));
    } else {
        entry(&mut g, &c.def);
    }
    resolve(&mut g, &mut First);
    let tokens: Vec<_> = g
        .battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ObjectKind::Token)
        .collect();
    assert_eq!(tokens.len(), if two { 2 } else { 1 });
    for x in tokens {
        assert!(
            g.current_has_card_type(x, CardType::Artifact)
                && g.current_has_subtype(x, Subtype::Heartwood)
        );
        assert_eq!(
            g.current_colors(x),
            Some(ColorSet::RED.union(ColorSet::GREEN))
        );
        assert_eq!(g.is_tapped(x), two);
        g.untap(x);
        for col in [Color::Red, Color::Green] {
            let mut test = g.clone();
            tap(&mut test, x, 0, &mut Choice(col));
            let p = &test.players[0].mana_pool;
            assert_eq!(p.total(), 1);
            assert_eq!(
                (p.red, p.green),
                if col == Color::Red { (1, 0) } else { (0, 1) }
            );
        }
    }
}
fn attack(c: &Case) {
    let mut g = game();
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let src = place(&mut g, &c.def);
    trigger(
        &mut g,
        src,
        Some(TriggerEvent::new_with_provenance(
            CreatureAttackedEvent::new(src, AttackEventTarget::Player(B)),
            Default::default(),
        )),
    );
    resolve(&mut g, &mut First);
    if c.scenario == "treasure" {
        let token = *g
            .battlefield
            .iter()
            .find(|&&x| g.current_has_subtype(x, Subtype::Treasure))
            .unwrap();
        assert!(g.players[0].hand.is_empty());
        tap(&mut g, token, 0, &mut First);
        assert!(!g.battlefield.contains(&token));
        assert_eq!(g.players[0].mana_pool.total(), 1);
        trigger(&mut g, src, None);
        resolve(&mut g, &mut First);
        assert_eq!(g.current_power(src), Some(3));
    } else {
        let vent = c.name == "Savage Ventmaw";
        let p = &g.players[0].mana_pool;
        assert_eq!((p.red, p.green), if vent { (3, 3) } else { (2, 0) });
        g.move_object_by_effect(src, Zone::Exile).unwrap();
        g.player_mut(A).unwrap().mana_pool.add(Blue, 1);
        g.empty_mana_pools().unwrap();
        g.turn.step = Some(Step::DeclareBlockers);
        assert_eq!(g.players[0].mana_pool.total(), if vent { 6 } else { 0 });
    }
}
fn exact(c: &Case) {
    for n in [1, 2, 3] {
        let mut g = game();
        let id = place(&mut g, &c.def);
        let artifact = CardDefinitionBuilder::new(CardId::new(), "Two")
            .card_types(vec![CardType::Artifact])
            .mana_cost(ManaCost::from_generic(2))
            .build();
        let target = place(&mut g, &artifact);
        let forest = place(&mut g, &named("Forest"));
        let program = c
            .def
            .abilities
            .iter()
            .find_map(|a| {
                if let AbilityKind::Activated(a) = &a.kind {
                    Some(a.effects.clone())
                } else {
                    None
                }
            })
            .unwrap();
        g.push_to_stack(
            StackEntry::ability(id, A, program).with_targets(vec![Target::Object(target)]),
        );
        g.player_mut(A).unwrap().mana_pool.add(Blue, n);
        resolve(&mut g, &mut First);
        assert_eq!(g.battlefield.contains(&target), n != 2);
        assert!(!g.is_tapped(forest));
        assert_eq!(g.players[0].mana_pool.total(), n);
    }
}
fn producers(c: &Case) {
    let mut g = game();
    let id = place(&mut g, &c.def);
    if c.scenario == "battery" {
        assert_eq!(g.counter_count(id, CounterType::Charge), 0);
        tap(&mut g, id, 0, &mut First);
        let p = &g.players[0].mana_pool;
        assert_eq!(p.total(), 1);
        assert_eq!(
            match c.name.split_whitespace().next().unwrap() {
                "White" => p.white,
                "Blue" => p.blue,
                "Black" => p.black,
                "Red" => p.red,
                "Green" => p.green,
                _ => panic!(),
            },
            1
        );
    } else if c.scenario == "nissa" {
        for walker in [false, true] {
            let mut t = g.clone();
            if walker {
                let d = CardDefinitionBuilder::new(CardId::new(), "Walker")
                    .card_types(vec![CardType::Planeswalker])
                    .subtypes(vec![Subtype::Nissa])
                    .build();
                place(&mut t, &d);
            }
            tap(&mut t, id, 0, &mut First);
            assert_eq!(t.players[0].mana_pool.total(), 1);
            assert_eq!(t.players[0].life, if walker { 22 } else { 20 });
        }
    } else {
        place(&mut g, &body(CardType::Artifact));
        let wb = ColorSet::WHITE.union(ColorSet::BLACK);
        for (ind, n) in [
            (ColorSet::COLORLESS, 1),
            (wb, 3),
            (
                wb.union(ColorSet::BLUE)
                    .union(ColorSet::RED)
                    .union(ColorSet::GREEN),
                5,
            ),
        ] {
            let mut t = g.clone();
            let other = CardDefinitionBuilder::new(CardId::new(), "Multicolor")
                .card_types(vec![CardType::Enchantment])
                .color_indicator(ind)
                .build();
            for _ in 0..2 {
                place(&mut t, &other);
            }
            tap(&mut t, id, 0, &mut First);
            let p = &t.players[0].mana_pool;
            assert_eq!(p.total(), n);
            assert_eq!((p.green, p.colorless), (1, 0));
            assert_eq!((p.black, p.white), if n >= 3 { (1, 1) } else { (0, 0) });
            assert_eq!((p.red, p.blue), if n == 5 { (1, 1) } else { (0, 0) });
        }
    }
}
fn typed(ty: CardType, sub: Subtype) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Typed")
        .card_types(vec![ty])
        .subtypes(vec![sub])
        .build()
}
fn restricted(c: &Case) {
    let mut g = game();
    let name = c.name.as_str();
    if name == "Boommobile" {
        entry(&mut g, &c.def);
        resolve(&mut g, &mut First);
    } else {
        let mut src = place(&mut g, &c.def);
        if name == "Ambulatory Reactor" {
            let artifact = CardDefinitionBuilder::new(CardId::new(), "Machine")
                .card_types(vec![CardType::Creature, CardType::Artifact])
                .power_toughness(PowerToughness::fixed(2, 2))
                .build();
            src = place(&mut g, &artifact);
        }
        if name == "Sunken Citadel" {
            g.set_chosen_color(src, Color::Blue);
        }
        g.untap(src);
        let second = !matches!(
            name,
            "Cargo Ship"
                | "Ambulatory Reactor"
                | "Ancient Ziggurat"
                | "Somberwald Sage"
                | "Beastcaller Savant"
        );
        tap(&mut g, src, usize::from(second), &mut First);
    }
    let count = match name {
        "Boommobile" => 4,
        "Sunken Citadel" | "Steelswarm Operator" => 2,
        "Somberwald Sage" => 3,
        _ => 1,
    };
    assert_eq!(g.players[0].mana_pool.total(), count);
    match c.scenario.as_str() {
        "source" => {
            let valid = match name {
                "Sunken Citadel" => body(CardType::Land),
                "Brotherhood Headquarters" => typed(CardType::Creature, Subtype::Assassin),
                _ => body(CardType::Artifact),
            };
            for z in [Zone::Hand, Zone::Graveyard, Zone::Battlefield] {
                assert!(!spend(&mut g.clone(), &body(CardType::Enchantment), z, 1));
                assert_eq!(
                    spend(&mut g.clone(), &valid, z, 1),
                    name != "Power Depot" || z == Zone::Battlefield,
                    "source {z:?}"
                );
            }
            if name == "Brotherhood Headquarters" {
                assert!(spend(
                    &mut g,
                    &named("Universal Automaton"),
                    Zone::Battlefield,
                    1
                ));
            }
        }
        "divide" => {
            let land = body(CardType::Land);
            assert!(!spend(
                &mut g.clone(),
                &body(CardType::Sorcery),
                Zone::Stack,
                1
            ));
            assert!(spend(&mut g.clone(), &land, Zone::Battlefield, count));
            for _ in 0..count {
                assert!(spend(&mut g, &land, Zone::Battlefield, 1));
            }
        }
        "subtype" => {
            let allowed = match name {
                "Tournament Grounds" => vec![
                    typed(CardType::Artifact, Subtype::Equipment),
                    typed(CardType::Creature, Subtype::Knight),
                ],
                "White Lotus Hideout" => vec![
                    typed(CardType::Enchantment, Subtype::Shrine),
                    typed(CardType::Sorcery, Subtype::Lesson),
                ],
                "Ally Encampment" => vec![typed(CardType::Creature, Subtype::Ally)],
                "Corrupted Crossroads" => vec![named("Vile Aggregate")],
                _ => panic!(),
            };
            assert!(!spend(
                &mut g.clone(),
                &body(CardType::Artifact),
                Zone::Stack,
                1
            ));
            for d in allowed {
                if !d.card.card_types.contains(&CardType::Sorcery) {
                    assert!(!spend(&mut g.clone(), &d, Zone::Battlefield, 1));
                }
                assert!(spend(&mut g.clone(), &d, Zone::Stack, 1));
            }
        }
        "creature" => {
            assert!(!spend(
                &mut g.clone(),
                &named("Dragon Fodder"),
                Zone::Stack,
                1
            ));
            assert!(!spend(
                &mut g.clone(),
                &named("Hellspark Elemental"),
                Zone::Graveyard,
                1
            ));
            assert!(!spend(
                &mut g.clone(),
                &named("Moonblade Shinobi"),
                Zone::Hand,
                1
            ));
            assert!(spend(&mut g, &body(CardType::Creature), Zone::Stack, count));
        }
        _ => panic!(),
    }
}
fn double(c: &Case) {
    let mut g = game();
    let zig = place(&mut g, &named("Ancient Ziggurat"));
    tap(&mut g, zig, 0, &mut First);
    let cube = place(&mut g, &c.def);
    g.player_mut(A).unwrap().mana_pool.add(Colorless, 3);
    tap(&mut g, cube, 0, &mut First);
    assert_eq!(g.players[0].mana_pool.total(), 2);
    assert!(spend(&mut g, &body(CardType::Sorcery), Zone::Stack, 1));
    assert!(!spend(&mut g, &body(CardType::Sorcery), Zone::Stack, 1));
    assert!(spend(&mut g, &body(CardType::Creature), Zone::Stack, 1));
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "heartwood" => heartwood(c),
        "mandatory" => mandatory(c),
        "burn" => burn(c),
        "battery" | "nissa" | "vivid" => producers(c),
        "exact" => exact(c),
        "attack" | "treasure" => attack(c),
        "source" | "divide" | "creature" | "subtype" => restricted(c),
        "double" => double(c),
        s => {
            let (mode, k) = s.split_once(':').unwrap();
            keep(c, k, mode == "rider");
        }
    }
}
