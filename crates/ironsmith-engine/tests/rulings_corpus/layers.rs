//! Test layer application on the stack, land animation and recent control.
use super::*;
use ironsmith::ability::ActivatedAbilityRuntimeExt;
use ironsmith::{
    AbilityKind, Color, ColorSet, Effect, EffectContext, LegalAction, ManaCost, ManaSymbol,
    ObjectFilter, StackEntry, StaticAbility, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer},
    decision::SelectFirstDecisionMaker,
    effects::{EarthbendEffect, ResolvedTarget, execute_effect},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    triggers::Trigger,
    types::Supertype,
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;

fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
    g.turn.priority_player = Some(A);
    g.refresh_continuous_state().unwrap();
}
fn pt(g: &GameState, x: ObjectId) -> (i32, i32) {
    (
        g.calculated_power(x).unwrap(),
        g.calculated_toughness(x).unwrap(),
    )
}
fn mana(g: &GameState, id: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .any(|a| matches!(a, LegalAction::ActivateManaAbility{source,..} if *source==id))
}
fn holder(g: &mut GameState, name: &str) -> ObjectId {
    if name == "Animate Artifact" {
        // A mana rock has both a real mana value and a printed tap
        // ability. A Forest artifact land with an invented cost does not.
        let rock = super::subject(&json!({"route":"manalith","faces":["Manalith"]})).remove(0);
        return g.create_object_from_definition(&rock, A, Zone::Battlefield);
    }
    let kind = match name {
        "Genju of the Fields" => Subtype::Plains,
        "Genju of the Fens" | "Fendeep Summoner" => Subtype::Swamp,
        "Genju of the Falls" | "Living Terrain" => Subtype::Island,
        "Genju of the Spires" | "Awaken the Ancient" | "Siege of Towers" => Subtype::Mountain,
        _ => Subtype::Forest,
    };
    let d = CardDefinitionBuilder::new(CardId::new(), "Grove")
        .card_types(vec![CardType::Artifact, CardType::Land])
        .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Generic(3)]))
        .supertypes(vec![Supertype::Snow])
        .subtypes(vec![kind])
        .build();
    g.create_object_from_definition(&d, A, Zone::Battlefield)
}
fn stack_color(c: &Case, mode: &str) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A));
    let has = |g: &GameState| {
        g.current_abilities(id)
            .unwrap()
            .iter()
            .any(|a| matches!(&a.kind,AbilityKind::Static(s) if s.is_devoid()))
    };
    assert!(has(&g));
    assert_eq!(g.current_colors(id), Some(ColorSet::COLORLESS));
    if mode == "paint" {
        change(&mut g, id, Modification::SetColors(ColorSet::GREEN));
        assert_eq!(g.current_colors(id), Some(ColorSet::GREEN));
        assert!(has(&g));
    } else {
        change(&mut g, id, Modification::RemoveAllAbilities);
        assert!(!has(&g));
        assert_eq!(g.current_colors(id), Some(ColorSet::COLORLESS));
    }
}
fn awaken(c: &Case, n: i32) {
    let mut g = game();
    let id = holder(&mut g, "");
    g.set_summoning_sick(id);
    assert!(mana(&g, id));
    let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
    // The main spell effect has its own targets. Exercise only the printed awaken action.
    let e = c
        .def
        .alternative_casts
        .iter()
        .find_map(|a| a.awaken_effects())
        .unwrap()
        .iter()
        .find(|e| e.downcast_ref::<EarthbendEffect>().is_some())
        .unwrap();
    let mut ctx = EffectContext::new_default(src, A).with_targets(vec![ResolvedTarget::Object(id)]);
    execute_effect(&mut g, e, &mut ctx).unwrap();
    assert!(g.current_is_creature(id));
    assert!(g.current_has_card_type(id, CardType::Artifact));
    assert!(g.current_has_card_type(id, CardType::Land));
    assert!(g.current_has_supertype(id, Supertype::Snow));
    assert!(g.current_has_subtype(id, Subtype::Forest));
    assert!(g.current_has_subtype(id, Subtype::Elemental));
    assert_eq!(g.current_colors(id), Some(ColorSet::COLORLESS));
    assert_eq!(g.counter_count(id, PLUS), n as u32);
    assert_eq!(pt(&g, id), (n, n));
    assert!(g.object_has_ability(id, &StaticAbility::haste()));
    assert!(mana(&g, id));
}
fn program(g: &GameState, id: ObjectId, last: bool, trigger: bool) -> StackEntry {
    let mut abilities = g
        .current_abilities(id)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| {
            let p = match a.kind {
                AbilityKind::Activated(a) if !trigger && !a.is_runtime_mana_ability(g, id, A) => {
                    a.effects
                }
                AbilityKind::Triggered(a) if trigger => a.effects,
                _ => return None,
            };
            let obj = g.object(id).unwrap();
            Some(
                StackEntry::ability(id, A, p)
                    .with_ability_index(i)
                    .with_source_info(obj.stable_id, obj.name.to_string()),
            )
        });
    if last {
        abilities.last()
    } else {
        abilities.next()
    }
    .unwrap()
}
fn sick(c: &Case, mode: &str) {
    for fresh in [true, false] {
        let mut g = game();
        let id = holder(&mut g, &c.name);
        if fresh {
            g.set_summoning_sick(id)
        } else {
            g.remove_summoning_sickness(id)
        }
        assert!(mana(&g, id));
        let spell = matches!(mode, "spell" | "global");
        let src = g.create_object_from_definition(
            &c.def,
            A,
            if spell {
                Zone::Stack
            } else {
                Zone::Battlefield
            },
        );
        if mode == "aura" {
            assert!(g.attach_object_to_target(src, AttachmentTarget::Object(id)));
        } else if mode != "static" {
            let entry = if spell {
                StackEntry::new(src, A)
            } else {
                program(&g, src, mode == "last", mode == "trigger")
            };
            let targets = match mode {
                "player" => vec![Target::Player(A)],
                "global" | "all" => vec![],
                _ => vec![Target::Object(id)],
            };
            g.push_to_stack(entry.with_targets(targets));
            resolve(&mut g);
        }
        g.refresh_continuous_state().unwrap();
        assert!(g.current_is_creature(id));
        assert_eq!(ironsmith::can_attack(g.object(id).unwrap(), &g), !fresh);
        assert_eq!(mana(&g, id), !fresh);
        if c.name == "Living Terrain" {
            assert!(g.current_has_subtype(id, Subtype::Treefolk));
            assert!(g.current_has_subtype(id, Subtype::Island));
            assert_eq!(g.current_colors(id), Some(ColorSet::GREEN));
        }
    }
}
fn animate(c: &Case, mode: &str, p: i32, t: i32, colors: &str) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let genju = c.name.starts_with("Genju");
    let id = if genju {
        let x = holder(&mut g, &c.name);
        assert!(g.attach_object_to_target(src, AttachmentTarget::Object(x)));
        x
    } else {
        src
    };
    g.untap(id);
    g.set_summoning_sick(id);
    let entry = program(&g, src, false, false);
    assert!(!g.current_is_creature(id));
    let tap = mode == "sick" && c.name != "Glint Hawk Idol";
    if tap {
        assert!(mana(&g, id));
    }
    g.push_to_stack(entry.clone());
    assert_eq!(g.current_colors(id), Some(ColorSet::COLORLESS));
    resolve(&mut g);
    assert!(g.current_is_creature(id));
    assert_eq!(pt(&g, id), (p, t));
    if mode == "color" {
        let want: ColorSet = colors
            .chars()
            .map(|x| match x {
                'W' => Color::White,
                'U' => Color::Blue,
                'B' => Color::Black,
                'R' => Color::Red,
                'G' => Color::Green,
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(g.current_colors(id), Some(want));
        g.effect_store.continuous_effects.cleanup_end_of_turn();
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.current_colors(id), Some(ColorSet::COLORLESS));
        assert!(!g.current_is_creature(id));
    } else if mode == "sick" {
        assert!(!ironsmith::can_attack(g.object(id).unwrap(), &g));
        if tap {
            assert!(!mana(&g, id));
        }
        g.remove_summoning_sickness(id);
        assert!(ironsmith::can_attack(g.object(id).unwrap(), &g));
        if tap {
            assert!(mana(&g, id));
        }
    } else if mode == "bird" {
        assert!(g.current_has_subtype(id, Subtype::Bird));
    } else if mode == "counters" {
        g.add_counters(id, PLUS, 2).unwrap();
        assert_eq!(pt(&g, id), (p + 2, t + 2));
        g.effect_store.continuous_effects.cleanup_end_of_turn();
        g.refresh_continuous_state().unwrap();
        assert!(!g.current_is_creature(id));
        assert_eq!(g.counter_count(id, PLUS), 2);
        g.push_to_stack(entry);
        resolve(&mut g);
        assert_eq!(pt(&g, id), (p + 2, t + 2));
    } else {
        change(
            &mut g,
            id,
            Modification::ModifyPowerToughness {
                power: 3,
                toughness: 3,
            },
        );
        assert_eq!(pt(&g, id), (p + 3, t + 3));
        change(
            &mut g,
            id,
            Modification::SetPowerToughness {
                power: 1.into(),
                toughness: 1.into(),
                sublayer: PtSublayer::Setting,
            },
        );
        assert_eq!(pt(&g, id), (4, 4));
        g.push_to_stack(entry);
        resolve(&mut g);
        assert_eq!(pt(&g, id), (p + 3, t + 3));
    }
}
fn aura(c: &Case, mode: &str) {
    let mut g = game();
    let id = holder(&mut g, &c.name);
    let watcher = CardDefinitionBuilder::new(CardId::new(), "Watcher")
        .card_types(vec![CardType::Enchantment])
        .with_trigger(
            Trigger::enters_battlefield(ObjectFilter::creature(), None),
            vec![Effect::gain_life(1)],
        )
        .build();
    let obs = g.create_object_from_definition(&watcher, A, Zone::Battlefield);
    if mode == "pump" {
        change(
            &mut g,
            id,
            Modification::AddCardTypes(vec![CardType::Creature]),
        );
        change(
            &mut g,
            id,
            Modification::SetPowerToughness {
                power: 10.into(),
                toughness: 11.into(),
                sublayer: PtSublayer::Setting,
            },
        );
        change(
            &mut g,
            id,
            Modification::ModifyPowerToughness {
                power: 2,
                toughness: 1,
            },
        );
        g.add_counters(id, PLUS, 1).unwrap();
        assert_eq!(pt(&g, id), (13, 13));
    }
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    assert!(g.attach_object_to_target(src, AttachmentTarget::Object(id)));
    g.refresh_continuous_state().unwrap();
    assert!(g.current_is_creature(id));
    assert!(g.current_has_card_type(id, CardType::Land));
    if mode == "pump" {
        let (p, t) = match c.name.as_str() {
            "Wind Zendikon" => (2, 2),
            "Vastwood Zendikon" => (6, 4),
            "Corrupted Zendikon" => (3, 3),
            "Guardian Zendikon" => (2, 6),
            "Crusher Zendikon" => (4, 2),
            _ => unreachable!(),
        };
        assert_eq!(pt(&g, id), (p + 3, t + 2));
    } else if mode == "types" {
        g.remove_summoning_sickness(id);
        assert!(mana(&g, id));
        assert!(g.current_has_subtype(
            id,
            if c.name == "Awaken the Ancient" {
                Subtype::Mountain
            } else {
                Subtype::Forest
            }
        ));
    } else if mode == "entry" {
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert!(!q.entries.iter().any(|e| e.source == obs));
        let d = CardDefinitionBuilder::new(CardId::new(), "Arrival")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(1, 1))
            .build();
        let hand = g.create_object_from_definition(&d, A, Zone::Hand);
        g.move_object_by_effect(hand, Zone::Battlefield).unwrap();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert_eq!(q.entries.iter().filter(|e| e.source == obs).count(), 1);
    } else {
        let source = g.new_object_id();
        g.push_to_stack(StackEntry::ability(
            source,
            A,
            vec![Effect::destroy_all(ObjectFilter::permanent())],
        ));
        resolve(&mut g);
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut SelectFirstDecisionMaker).unwrap();
        assert_eq!(g.stack.len(), 1);
        let gy = &g.player(A).unwrap().graveyard;
        assert_eq!(gy.len(), 3);
        let land = *gy
            .iter()
            .find(|&&x| g.object(x).unwrap().name.as_str() == "Grove")
            .unwrap();
        if mode == "gone" {
            g.move_object_by_effect(land, Zone::Exile).unwrap();
        }
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().hand.len(), usize::from(mode == "both"));
        if mode == "both" {
            assert_eq!(
                g.object(g.player(A).unwrap().hand[0])
                    .unwrap()
                    .name
                    .as_str(),
                "Grove"
            );
        }
    }
}
fn tap(c: &Case, n: usize) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let d = CardDefinitionBuilder::new(CardId::new(), "Fresh construct")
        .card_types(vec![CardType::Artifact, CardType::Creature])
        .power_toughness(PowerToughness::fixed(1, 1))
        .build();
    let mut ids = vec![src];
    for _ in 0..2 {
        ids.push(g.create_object_from_definition(&d, A, Zone::Battlefield));
    }
    for &x in &ids {
        g.set_summoning_sick(x);
    }
    let legal = |g: &GameState| {
        ironsmith::compute_legal_actions(g, A)
            .unwrap()
            .iter()
            .any(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==src))
    };
    assert_eq!(n, if c.id == 12255 { 3 } else { 2 });
    assert!(legal(&g));
    g.tap(ids[1]);
    assert!(!legal(&g));
}
pub(super) fn run(c: &Case) {
    let s: Vec<_> = c.scenario.split(':').collect();
    match s.as_slice() {
        ["stack", m] => stack_color(c, m),
        ["awaken", n] => awaken(c, n.parse().unwrap()),
        ["sick", m] => sick(c, m),
        ["animate", m, p, t, colors] => {
            animate(c, m, p.parse().unwrap(), t.parse().unwrap(), colors)
        }
        ["aura", m] => aura(c, m),
        ["tap", n] => tap(c, n.parse().unwrap()),
        _ => unreachable!(),
    }
}
