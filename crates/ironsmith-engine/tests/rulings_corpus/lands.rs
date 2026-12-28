use super::*;
use ironsmith::{
    AbilityKind, ChooseSpec, DecisionMaker, Effect, EffectContext, LegalAction, ObjectFilter,
    StackEntry, StaticAbility, Subtype, Supertype, Target, TriggerQueue, compute_legal_actions,
    decisions::context::{BooleanContext, SelectObjectsContext},
    effects::MoveToZoneEffect,
    game_loop::resolve_stack_entry_with,
    resolve_stack_entry,
};

fn fixture(route: &str, name: &str) -> CardDefinition {
    super::subject(&json!({"route":route,"faces":[name]})).remove(0)
}

fn land(g: &mut GameState, ty: Subtype, zone: Zone) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Test land")
        .card_types(vec![CardType::Land])
        .subtypes(vec![ty])
        .build();
    g.create_object_from_definition(&d, A, zone)
}

fn playable(g: &GameState, id: ObjectId) -> bool {
    compute_legal_actions(g, A)
        .unwrap()
        .contains(&LegalAction::PlayLand { land_id: id })
}

fn earth(mode: &str) {
    let d = fixture("earthbending-lesson", "Earthbending Lesson");
    let destinations = match mode {
        "other" => vec![Zone::Library, Zone::Hand],
        "earth" => vec![Zone::Graveyard, Zone::Exile],
        _ => vec![Zone::Battlefield],
    };
    for dest in destinations {
        let mut g = game();
        let id = if mode == "again" {
            let def = CardDefinitionBuilder::new(CardId::new(), "Awakened land")
                .card_types(vec![CardType::Land, CardType::Creature])
                .power_toughness(PowerToughness::fixed(2, 5))
                .build();
            let id = g.create_object_from_definition(&def, A, Zone::Battlefield);
            g.object_mut(id)
                .unwrap()
                .add_counters(CounterType::PlusOnePlusOne, 1);
            id
        } else {
            land(&mut g, Subtype::Forest, Zone::Battlefield)
        };
        let key = g.object(id).unwrap().stable_id;
        for n in 1..=if mode == "again" { 2 } else { 1 } {
            let spell = g.create_object_from_definition(&d, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(spell, A).with_targets(vec![Target::Object(id)]));
            resolve_stack_entry(&mut g).unwrap();
            let props = g.current_characteristics(id).unwrap();
            assert_eq!((props.base_power, props.base_toughness), (Some(0), Some(0)));
            assert!(g.current_has_card_type(id, CardType::Creature));
            assert!(g.current_has_card_type(id, CardType::Land));
            assert!(g.object_has_ability(id, &StaticAbility::haste()));
            let expected = 4 * n + u32::from(mode == "again");
            assert_eq!(g.counter_count(id, CounterType::PlusOnePlusOne), expected);
            assert_eq!(g.current_power(id), Some(expected as i32));
        }
        if mode != "again" {
            let returns = mode == "earth";
            g.move_object_by_effect(id, dest).unwrap();
            let mut q = TriggerQueue::new();
            for event in g.take_pending_trigger_events() {
                for t in ironsmith::triggers::check_delayed_triggers(&mut g, &event) {
                    q.add(t);
                }
            }
            assert_eq!(q.entries.len(), usize::from(returns));
            if returns {
                ironsmith::put_triggers_on_stack(&mut g, &mut q).unwrap();
                resolve_stack_entry(&mut g).unwrap();
            }
            let back = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(
                g.object(back).unwrap().zone,
                if returns { Zone::Battlefield } else { dest }
            );
            if returns {
                assert!(g.is_tapped(back));
                assert_eq!(g.current_controller(back), Some(A));
            }
        }
    }
}

struct Yes;
impl DecisionMaker for Yes {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        true
    }
    fn decide_objects(&mut self, _: &GameState, ctx: &SelectObjectsContext) -> Vec<ObjectId> {
        ctx.candidates
            .iter()
            .filter(|x| x.legal)
            .take(1)
            .map(|x| x.id)
            .collect()
    }
}

fn limits(c: &Case, mode: &str) {
    let mut g = game();
    if mode == "druid" {
        for count in 1..=2 {
            let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            g.set_class_level(id, 2);
            let test = land(&mut g, Subtype::Forest, Zone::Hand);
            for used in [count, count + 1] {
                g.player_mut(A).unwrap().lands_played_this_turn = used;
                assert_eq!(playable(&g, test), used == count);
            }
        }
    } else if mode == "put" {
        let d = fixture("growth-spiral", "Growth Spiral");
        for used in 0..=1 {
            let mut g = game();
            g.player_mut(A).unwrap().lands_played_this_turn = used;
            let id = land(&mut g, Subtype::Forest, Zone::Library);
            let key = g.object(id).unwrap().stable_id;
            let spell = g.create_object_from_definition(&d, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(spell, A));
            resolve_stack_entry_with(&mut g, &mut Yes)
                .unwrap()
                .expect_complete();
            let put = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(g.object(put).unwrap().zone, Zone::Battlefield);
            assert_eq!(g.player(A).unwrap().lands_played_this_turn, used);
            let next = land(&mut g, Subtype::Forest, Zone::Hand);
            assert_eq!(playable(&g, next), used == 0);
        }
    } else {
        let d = fixture("wrenn-s-resolve", "Wrenn's Resolve");
        let id = land(&mut g, Subtype::Forest, Zone::Library);
        let key = g.object(id).unwrap().stable_id;
        land(&mut g, Subtype::Island, Zone::Library);
        let spell = g.create_object_from_definition(&d, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(spell, A));
        resolve_stack_entry(&mut g).unwrap();
        let id = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(g.object(id).unwrap().zone, Zone::Exile);
        assert!(playable(&g, id));
        g.player_mut(A).unwrap().lands_played_this_turn = 1;
        assert!(!playable(&g, id));
        g.player_mut(A).unwrap().lands_played_this_turn = 0;
        g.turn.phase = Phase::Combat;
        assert!(!playable(&g, id));
        g.turn.phase = Phase::FirstMain;
        let spell = g.create_object_from_definition(&d, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(spell, A));
        assert!(!playable(&g, id));
    }
}

fn entry(g: &mut GameState, c: &Case, batch: bool) -> ObjectId {
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let key = g.object(id).unwrap().stable_id;
    let src = creature(g, "Source", 1, 1);
    let spec = if batch {
        for _ in 0..3 {
            g.create_object_from_definition(&basic_forest(), A, Zone::Hand);
        }
        ChooseSpec::All(ObjectFilter::land().in_zone(Zone::Hand))
    } else {
        ChooseSpec::SpecificObject(id)
    };
    let m = MoveToZoneEffect::new(spec, Zone::Battlefield, false);
    let before = g.battlefield.len();
    g.push_to_stack(StackEntry::ability(src, A, vec![Effect::new(m)]));
    resolve_stack_entry(g).unwrap();
    let after = g.find_object_by_stable_id(key).unwrap();
    assert_eq!(g.object(after).unwrap().zone, Zone::Battlefield);
    assert_eq!(g.battlefield.len() - before, if batch { 4 } else { 1 });
    after
}

fn desert(c: &Case) {
    for (field, grave) in [(0, 0), (1, 0), (0, 1), (5, 0), (1, 1)] {
        let mut g = game();
        let mut lands = vec![];
        for _ in 0..field {
            lands.push(land(&mut g, Subtype::Desert, Zone::Battlefield));
        }
        for _ in 0..grave {
            land(&mut g, Subtype::Desert, Zone::Graveyard);
        }
        let active = field + grave > 0;
        if c.scenario == "desert-cost" {
            let spell = g.create_object_from_definition(&c.def, A, Zone::Hand);
            let obj = g.object(spell).unwrap();
            let m = obj.mana_cost.as_ref().unwrap();
            let quote = ironsmith::decision::calculate_effective_mana_cost(&g, A, obj, m);
            assert_eq!(quote.mana_value() + u32::from(field != 0), m.mana_value());
            continue;
        }
        let source = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        match c.name.as_str() {
            "Solitary Camel" => assert_eq!(
                g.object_has_ability(source, &StaticAbility::lifelink()),
                active
            ),
            "Sidewinder Naga" => {
                assert_eq!(
                    g.object_has_ability(source, &StaticAbility::trample()),
                    active
                );
                assert_eq!(g.current_power(source), Some(3 + i32::from(active)));
            }
            "Wall of Forgotten Pharaohs" => {
                g.remove_summoning_sickness(source);
                assert_eq!(
                    compute_legal_actions(&g, A).unwrap().iter().any(
                        |a| matches!(a,LegalAction::ActivateAbility{source:id,..} if *id==source)
                    ),
                    active
                );
            }
            _ => {
                let cond = c
                    .def
                    .abilities
                    .iter()
                    .find_map(|a| match &a.kind {
                        AbilityKind::Triggered(t) => t.intervening_if.as_ref(),
                        _ => None,
                    })
                    .unwrap();
                assert_eq!(
                    ironsmith::condition_eval::evaluate_condition_cast_time_checked(
                        &g, cond, A, source
                    )
                    .unwrap(),
                    active
                );
                let resolves = |g: &GameState| {
                    ironsmith::condition_eval::evaluate_condition_resolution(
                        g,
                        cond,
                        &EffectContext::new_default(source, A),
                    )
                    .unwrap()
                };
                assert_eq!(resolves(&g), active);
                if field == 1 && grave == 0 {
                    let moved = g.move_object_by_effect(lands[0], Zone::Graveyard).unwrap();
                    assert!(resolves(&g));
                    g.move_object_by_effect(moved, Zone::Exile).unwrap();
                    assert!(!resolves(&g));
                }
            }
        }
    }
}

pub(super) fn run(c: &Case) {
    let mode = c.scenario.strip_prefix("shared:").unwrap_or(&c.scenario);
    match mode {
        "earth" | "other" | "again" => earth(mode),
        "put" | "exiled" | "druid" => limits(c, mode),
        "desert" | "desert-cost" => desert(c),
        "arbor" => {
            for is_land in [false, true] {
                let mut g = game();
                g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                let mut types = vec![CardType::Creature, CardType::Artifact];
                if is_land {
                    types.push(CardType::Land);
                }
                let def = CardDefinitionBuilder::new(CardId::new(), "Library card")
                    .card_types(types)
                    .mana_cost(ironsmith::ManaCost::new())
                    .power_toughness(PowerToughness::fixed(1, 1))
                    .build();
                let id = g.create_object_from_definition(&def, A, Zone::Library);
                assert!(!playable(&g, id));
                assert_eq!(
                    compute_legal_actions(&g, A)
                        .unwrap()
                        .iter()
                        .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id)),
                    !is_land
                );
            }
        }
        "fast" | "slow" | "basic-one" | "basic-two" => {
            for n in 0..=3 {
                let mut g = game();
                for _ in 0..n {
                    g.create_object_from_definition(&basic_forest(), A, Zone::Battlefield);
                }
                let id = entry(&mut g, c, true);
                let tapped = match mode {
                    "fast" => n > 2,
                    "basic-one" => n == 0,
                    _ => n < 2,
                };
                assert_eq!(g.is_tapped(id), tapped, "{n} prior lands");
            }
        }
        "opponents" => {
            for left in [true, false] {
                let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
                if left {
                    g.leave_game(PlayerId(2)).unwrap();
                }
                let id = entry(&mut g, c, false);
                assert_eq!(g.is_tapped(id), left);
            }
        }
        "castle" => {
            let ty = match c.name.as_str() {
                "Castle Ardenvale" => Subtype::Plains,
                "Castle Embereth" => Subtype::Mountain,
                "Castle Garenbrig" => Subtype::Forest,
                "Castle Locthwain" => Subtype::Swamp,
                "Castle Vantress" => Subtype::Island,
                _ => unreachable!(),
            };
            for matching in [false, true] {
                let mut g = game();
                land(
                    &mut g,
                    if matching { ty } else { Subtype::Desert },
                    Zone::Battlefield,
                );
                let id = entry(&mut g, c, false);
                assert!(!g.current_has_subtype(id, ty));
                assert_eq!(g.is_tapped(id), !matching);
            }
        }
        "snarl" => {
            let mut g = game();
            g.create_object_from_definition(&c.def, A, Zone::Hand);
            let id = entry(&mut g, c, false);
            assert!(g.current_subtypes(id).unwrap().is_empty());
            assert!(g.is_tapped(id));
        }
        "planet" => {
            let mut g = game();
            let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            assert!(g.current_has_subtype(id, Subtype::Planet));
            for (ty, n) in [(Subtype::Planet, 0), (Subtype::Forest, 1)] {
                let probe = land(&mut g, ty, Zone::Battlefield);
                assert_eq!(
                    g.current_abilities(probe)
                        .unwrap()
                        .iter()
                        .filter(
                            |a| matches!(&a.kind,AbilityKind::Activated(t) if t.is_mana_ability())
                        )
                        .count(),
                    n
                );
            }
        }
        "dual" => {
            let mut g = game();
            let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            let basic = [
                Subtype::Plains,
                Subtype::Island,
                Subtype::Swamp,
                Subtype::Mountain,
                Subtype::Forest,
            ];
            let types = g.current_subtypes(id).unwrap();
            assert_eq!(types.len(), 2);
            for ty in types {
                assert!(basic.contains(&ty));
                let filter = ObjectFilter::land().with_subtype(ty);
                let choose = |f| {
                    ironsmith::effects::helpers::resolve_objects_from_spec(
                        &g,
                        &ChooseSpec::All(f),
                        &EffectContext::new_default(id, A),
                    )
                    .unwrap()
                };
                assert_eq!(choose(filter.clone()), vec![id]);
                assert!(choose(filter.with_supertype(Supertype::Basic)).is_empty());
            }
        }
        _ => unreachable!(),
    }
}

fn basic_forest() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Forest")
        .card_types(vec![CardType::Land])
        .supertypes(vec![Supertype::Basic])
        .subtypes(vec![Subtype::Forest])
        .build()
}
