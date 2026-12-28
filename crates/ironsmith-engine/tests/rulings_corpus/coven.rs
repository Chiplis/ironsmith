//! Intervening conditions, simultaneous entry, trigger ordering and Rooms.
use super::*;
use ironsmith::{
    ChooseSpec, DecisionMaker, Effect, ManaCost, ObjectFilter, PlayerFilter, StackEntry,
    StaticAbility, Step, Subtype, Target, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{OrderContext, TargetsContext},
    effects::MoveToZoneEffect,
    game_loop::{
        generate_and_queue_step_triggers, put_triggers_on_stack_with_dm, resolve_stack_entry,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    special_actions::{RoomDoor, SpecialAction, perform, unlocked_room_doors},
    triggers::Trigger,
};
fn fixture(route: &str, name: &str) -> CardDefinition {
    subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn unit(types: Vec<CardType>, subs: Vec<Subtype>) -> CardDefinition {
    let mut d = CardDefinitionBuilder::new(CardId::new(), "Visitor")
        .subtypes(subs)
        .mana_cost(ManaCost::new().add_generic(1));
    if types.contains(&CardType::Creature) {
        d = d.power_toughness(PowerToughness::fixed(5, 5));
    }
    d.card_types(types).build()
}
fn drain(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn number(q: &TriggerQueue, id: ObjectId) -> usize {
    q.entries.iter().filter(|x| x.source == id).count()
}
fn movement(g: &mut GameState, src: ObjectId, spec: ChooseSpec, dest: Zone) {
    g.push_to_stack(StackEntry::ability(
        src,
        A,
        vec![Effect::new(MoveToZoneEffect::new(spec, dest, false))],
    ));
    resolve_stack_entry(g).unwrap();
}
fn put(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let id = g.create_object_from_definition(d, A, Zone::Hand);
    let key = g.object(id).unwrap().stable_id;
    movement(g, id, ChooseSpec::SpecificObject(id), Zone::Battlefield);
    let x = g.find_object_by_stable_id(key).unwrap();
    assert!(g.battlefield.contains(&x));
    x
}
fn spell(g: &mut GameState, d: &CardDefinition, target: Option<ObjectId>) {
    let id = g.create_object_from_definition(d, A, Zone::Stack);
    g.push_to_stack(
        StackEntry::new(id, A).with_targets(target.into_iter().map(Target::Object).collect()),
    );
    resolve_stack_entry(g).unwrap();
}
fn batch(c: &Case, key: &str) {
    let d = if c.scenario.starts_with("shared:") {
        fixture("balemurk-leech", "Balemurk Leech")
    } else {
        c.def.clone()
    };
    let entrant = match key {
        "allies" => unit(vec![CardType::Creature], vec![Subtype::Ally]),
        "thrull" => fixture("kalastria-healer", "Kalastria Healer"),
        _ => unit(vec![CardType::Enchantment], vec![]),
    };
    for count in [0, 2] {
        let mut g = game();
        let source = g.create_object_from_definition(&d, A, Zone::Hand);
        let stable = g.object(source).unwrap().stable_id;
        for _ in 0..count {
            g.create_object_from_definition(&entrant, A, Zone::Hand);
        }
        let off = unit(vec![CardType::Artifact], vec![]);
        g.create_object_from_definition(&off, A, Zone::Hand);
        movement(
            &mut g,
            source,
            ChooseSpec::All(ObjectFilter::default().in_zone(Zone::Hand)),
            Zone::Battlefield,
        );
        let id = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(g.battlefield.len(), count + 2);
        let q = drain(&mut g);
        if key == "thrull" {
            assert!(q.entries.is_empty());
            g.move_object_by_effect(id, Zone::Exile).unwrap();
            let ally = put(&mut g, &entrant);
            assert_eq!(number(&drain(&mut g), ally), 1);
        } else {
            let own =
                usize::from(key == "allies" || d.card.card_types.contains(&CardType::Enchantment));
            // A trigger acquired on entry has its own identity. The eerie
            // program creates Spirit tokens, whereas the other ETB is modal.
            let hits = q
                .entries
                .iter()
                .filter(|x| {
                    x.source == id
                        && (d.card.name != "Ghostly Dancers"
                            || x.ability
                                .effects
                                .flattened_default_effects()
                                .iter()
                                .any(|e| {
                                    e.downcast_ref::<ironsmith::effects::CreateTokenEffect>()
                                        .is_some()
                                }))
                })
                .count();
            assert_eq!(hits, count + own);
        }
    }
}
struct Choose(ObjectId);
impl DecisionMaker for Choose {
    fn decide_order(&mut self, _: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        assert_eq!(c.items.len(), 2);
        let i = c
            .item_sources
            .iter()
            .position(|s| *s == Some(self.0))
            .unwrap();
        vec![c.items[i].0, c.items[1 - i].0]
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        c.requirements
            .iter()
            .flat_map(|r| r.legal_targets.iter().take(r.min_targets).copied())
            .collect()
    }
}
fn order(c: &Case, ally: bool) {
    let mut g = game();
    let observer = if ally {
        fixture("kalastria-healer", "Kalastria Healer")
    } else {
        fixture("underworld-coinsmith", "Underworld Coinsmith")
    };
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let other = g.create_object_from_definition(&observer, A, Zone::Battlefield);
    let body = unit(vec![CardType::Creature], vec![]);
    g.create_object_from_definition(&body, B, Zone::Battlefield);
    let entering = if ally {
        unit(vec![CardType::Creature], vec![Subtype::Ally])
    } else {
        unit(vec![CardType::Enchantment], vec![])
    };
    put(&mut g, &entering);
    for (top, bottom) in [(src, other), (other, src)] {
        let mut trial = g.clone();
        let mut dm = Choose(top);
        put_triggers_on_stack_with_dm(&mut trial, &mut TriggerQueue::new(), &mut dm).unwrap();
        assert_eq!(
            trial.stack.iter().map(|x| x.object_id).collect::<Vec<_>>(),
            vec![bottom, top]
        );
        if top == other {
            resolve_stack_entry_with(&mut trial, &mut dm)
                .unwrap()
                .expect_complete();
            assert_eq!(trial.player(A).unwrap().life, 21);
            assert_eq!(trial.stack.len(), 1);
            assert_eq!(trial.stack[0].object_id, src);
        }
    }
}
fn aura(c: &Case) {
    let pacifism = fixture("pacifism", "Pacifism");
    for legal in [true, false] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let target = creature(&mut g, "Target", 1, 1);
        let id = g.create_object_from_definition(&pacifism, A, Zone::Stack);
        let key = g.object(id).unwrap().stable_id;
        g.push_to_stack(StackEntry::new(id, A).with_targets(vec![Target::Object(target)]));
        if !legal {
            g.move_object_by_effect(target, Zone::Exile).unwrap();
        }
        resolve_stack_entry(&mut g).unwrap();
        let aura = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(
            g.object(aura).unwrap().zone,
            if legal {
                Zone::Battlefield
            } else {
                Zone::Graveyard
            }
        );
        assert_eq!(number(&drain(&mut g), src), usize::from(legal));
    }
}
fn coven(c: &Case, key: &str) {
    let d = if c.scenario.starts_with("shared:") {
        fixture("dawnhart-wardens", "Dawnhart Wardens")
    } else {
        c.def.clone()
    };
    for mode in ["duplicate", "lost", "replaced", "held"] {
        let mut g = game();
        let choir = key == "choir";
        let troupe = d.card.name == "Contortionist Troupe";
        let witness = creature(&mut g, "Large", 8, 8);
        let third = creature(&mut g, "Third", if mode == "duplicate" { 8 } else { 9 }, 9);
        let reward = g.create_object_from_definition(
            &unit(vec![CardType::Artifact], vec![]),
            A,
            Zone::Graveyard,
        );
        let stable = g.object(reward).unwrap().stable_id;
        let src = if choir {
            put(&mut g, &d)
        } else {
            g.create_object_from_definition(&d, A, Zone::Battlefield)
        };
        if troupe {
            g.add_counters(src, CounterType::PlusOnePlusOne, 2).unwrap();
        }
        let mut q = drain(&mut g);
        if !choir {
            g.turn.phase = if troupe { Phase::Ending } else { Phase::Combat };
            g.turn.step = Some(if troupe { Step::End } else { Step::BeginCombat });
            generate_and_queue_step_triggers(&mut g, &mut q);
        }
        assert_eq!(number(&q, src), usize::from(mode != "duplicate"));
        if mode == "duplicate" {
            continue;
        }
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        assert_eq!(g.stack.len(), 1);
        let target = if troupe {
            match g.stack[0].targets[0] {
                Target::Object(x) => x,
                _ => unreachable!(),
            }
        } else {
            witness
        };
        if mode != "held" {
            g.move_object_by_effect(if target == third { witness } else { third }, Zone::Exile)
                .unwrap();
            if mode == "replaced" {
                creature(&mut g, "Replacement", 10, 10);
            }
        }
        let before = g.counter_count(target, CounterType::PlusOnePlusOne);
        resolve_stack_entry(&mut g).unwrap();
        let ok = mode != "lost";
        match d.card.name.as_str() {
            "Dawnhart Wardens" => assert_eq!(g.current_power(witness), Some(8 + i32::from(ok))),
            "Candlegrove Witch" => {
                assert_eq!(g.object_has_ability(src, &StaticAbility::flying()), ok)
            }
            "Stalwart Pathlighter" => assert_eq!(
                g.object_has_ability(witness, &StaticAbility::indestructible()),
                ok
            ),
            "Ritual Guardian" => {
                assert_eq!(g.object_has_ability(src, &StaticAbility::lifelink()), ok)
            }
            "Contortionist Troupe" => assert_eq!(
                g.counter_count(target, CounterType::PlusOnePlusOne),
                before + u32::from(ok)
            ),
            "Redemption Choir" => assert_eq!(
                g.battlefield
                    .contains(&g.find_object_by_stable_id(stable).unwrap()),
                ok
            ),
            _ => unreachable!(),
        }
    }
}
fn rooms(c: &Case, key: &str) {
    // Rulings occur on both the observer and the Room. Supply the
    // complementary permanent for the named card.
    let named_room =
        key == "fully" && c.faces.len() == 2 && c.def.card.subtypes.contains(&Subtype::Room);
    let faces = if (key == "fully" && !named_room) || c.scenario.starts_with("shared:") {
        subject(&json!({"route":"glassworks","faces":["Glassworks","Shattered Yard"]}))
    } else {
        c.faces.clone()
    };
    let name = faces[0].card.name.as_str();
    for control in [false, true] {
        let mut g = game();
        for d in &faces {
            g.register_linked_face_definition(d);
        }
        let room = put(&mut g, &faces[0]);
        assert!(g.room_has_no_unlocked_door(room));
        drain(&mut g);
        let unlock = |g: &mut GameState, door| {
            let before = unlocked_room_doors(g, room).len();
            // Fund each door separately so generic payments for the first
            // door cannot consume colored mana intended for the next.
            let right = ironsmith::special_actions::room_door_is_right(g, room, door);
            let cost = faces[usize::from(right)].card.mana_cost.as_ref().unwrap();
            for p in cost.pips() {
                use ironsmith::ManaSymbol::{Colorless, Generic};
                let pool = &mut g.player_mut(A).unwrap().mana_pool;
                match p[0] {
                    Generic(n) => pool.add(Colorless, n as u32),
                    symbol => pool.add(symbol, 1),
                }
            }
            perform(
                SpecialAction::UnlockRoomDoor {
                    room_id: room,
                    door,
                },
                g,
                A,
                &mut First,
            )
            .unwrap();
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            assert_eq!(unlocked_room_doors(g, room).len(), before + 1);
            drain(g)
        };
        if key == "fully" {
            let observer = if named_room {
                fixture("balemurk-leech", "Balemurk Leech")
            } else {
                c.def.clone()
            };
            let source = g.create_object_from_definition(
                &observer,
                A,
                if c.name == "Fear of Infinity" {
                    Zone::Graveyard
                } else {
                    Zone::Battlefield
                },
            );
            let doors = if control {
                [RoomDoor::Current, RoomDoor::Linked]
            } else {
                [RoomDoor::Linked, RoomDoor::Current]
            };
            let q = unlock(&mut g, doors[0]);
            assert!(!g.is_room_fully_unlocked(room));
            assert_eq!(number(&q, source), 0);
            // The original door changes how the linked door is addressed.
            let next = ironsmith::special_actions::locked_room_doors(&g, room)[0];
            let q = unlock(&mut g, next);
            assert!(g.is_room_fully_unlocked(room));
            // Fractured Realm is active when the Room becomes fully
            // unlocked, so Balemurk Leech triggers an additional time.
            assert_eq!(
                number(&q, source),
                if name == "Mirror Room" { 2 } else { 1 }
            );
        } else {
            if control {
                let d = unit(vec![CardType::Creature], vec![]);
                let (who, zone) = match name {
                    "Defiled Crypt" | "Surgical Suite" => (A, Zone::Graveyard),
                    "Mirror Room" => (A, Zone::Battlefield),
                    _ => (B, Zone::Battlefield),
                };
                g.create_object_from_definition(&d, who, zone);
            }
            let mut q = unlock(
                &mut g,
                if name == "Defiled Crypt" {
                    RoomDoor::Linked
                } else {
                    RoomDoor::Current
                },
            );
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            assert_eq!(g.stack.len(), usize::from(control));
            assert_eq!(unlocked_room_doors(&g, room).len(), 1);
        }
    }
}
fn outlaw(c: &Case) {
    let d = if c.scenario.starts_with("shared:") {
        fixture("mine-raider", "Mine Raider")
    } else {
        c.def.clone()
    };
    use Subtype::*;
    for types in [
        vec![Human],
        vec![Assassin],
        vec![Mercenary],
        vec![Pirate],
        vec![Rogue],
        vec![Warlock],
        vec![Human, Assassin, Rogue],
    ] {
        let mut g = game();
        let yes = types != [Human];
        let visitor = unit(vec![CardType::Creature], types);
        let decoy = unit(vec![CardType::Creature], vec![Mercenary]);
        for z in [Zone::Hand, Zone::Library] {
            g.create_object_from_definition(&decoy, A, z);
        }
        g.create_object_from_definition(&decoy, B, Zone::Battlefield);
        let name = d.card.name.as_str();
        if name == "Charred Graverobber" {
            let id = g.create_object_from_definition(&visitor, A, Zone::Graveyard);
            let src = put(&mut g, &d);
            let mut q = drain(&mut g);
            assert_eq!(number(&q, src), 1);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            assert_eq!(g.stack.len(), usize::from(yes));
            if yes {
                assert_eq!(g.stack[0].targets, vec![Target::Object(id)]);
            }
            continue;
        }
        g.create_object_from_definition(&decoy, A, Zone::Graveyard);
        if name == "Vial Smasher, Gleeful Grenadier" {
            let id = g.create_object_from_definition(&d, A, Zone::Battlefield);
            put(&mut g, &visitor);
            assert_eq!(number(&drain(&mut g), id), usize::from(yes));
            continue;
        }
        let x = g.create_object_from_definition(&visitor, A, Zone::Battlefield);
        match name {
            "Shoot the Sheriff" => {
                let spell = g.create_object_from_definition(&d, A, Zone::Stack);
                let requirements =
                    ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                        &g,
                        d.spell_effect.as_ref().unwrap(),
                        A,
                        Some(spell),
                        None,
                    );
                assert_eq!(requirements.len(), 1);
                assert_eq!(
                    requirements[0].legal_targets.contains(&Target::Object(x)),
                    !yes
                );
            }
            "Mine Raider" => {
                let id = put(&mut g, &d);
                let mut q = drain(&mut g);
                assert_eq!(number(&q, id), usize::from(yes));
                if yes {
                    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                    resolve_stack_entry(&mut g).unwrap();
                    assert_eq!(
                        g.battlefield
                            .iter()
                            .filter(|&&i| g.current_has_subtype(i, Treasure))
                            .count(),
                        1
                    );
                }
            }
            "Rakish Crew" => {
                let src = g.create_object_from_definition(&d, A, Zone::Battlefield);
                g.move_object_by_effect(x, Zone::Graveyard).unwrap();
                assert_eq!(number(&drain(&mut g), src), usize::from(yes));
            }
            "At Knifepoint" | "Hellspur Posse Boss" | "Vihaan, Goldwaker" => {
                g.create_object_from_definition(&d, A, Zone::Battlefield);
                let ability = if name == "At Knifepoint" {
                    StaticAbility::first_strike()
                } else {
                    StaticAbility::haste()
                };
                assert_eq!(g.object_has_ability(x, &ability), yes);
                if name == "Vihaan, Goldwaker" {
                    assert_eq!(g.object_has_ability(x, &StaticAbility::vigilance()), yes);
                }
            }
            "Hellspur Brute" => {
                let id = g.create_object_from_definition(&d, A, Zone::Hand);
                let obj = g.object(id).unwrap();
                let cost = obj.mana_cost.as_ref().unwrap();
                let quote = ironsmith::decision::calculate_effective_mana_cost(&g, A, obj, cost);
                assert_eq!(quote.mana_value() + u32::from(yes), cost.mana_value());
            }
            "Dead Before Sunrise" => {
                spell(&mut g, &d, None);
                assert_eq!(g.current_power(x), Some(5 + i32::from(yes)));
            }
            "Take the Fall" => {
                spell(&mut g, &d, Some(x));
                assert_eq!(g.current_power(x), Some(if yes { 1 } else { 4 }));
            }
            "Outlaws' Fury" => {
                spell(&mut g, &d, None);
                assert_eq!(g.current_power(x), Some(7));
                assert_eq!(g.player(A).unwrap().library.len(), usize::from(!yes));
                let late = creature(&mut g, "Later", 2, 2);
                assert_eq!(g.current_power(late), Some(2));
            }
            _ => unreachable!(),
        }
    }
}
fn unique(c: &Case, key: &str) {
    let mut g = game();
    match key {
        "calix" => {
            let src = put(&mut g, &c.def);
            let mut q = drain(&mut g);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            assert_eq!(g.stack[0].targets, vec![Target::Object(src)]);
            resolve_stack_entry(&mut g).unwrap();
            assert_eq!(g.counter_count(src, CounterType::PlusOnePlusOne), 1);
        }
        "crew" => {
            let source = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            for ty in [Subtype::Rogue, Subtype::Pirate, Subtype::Human] {
                g.create_object_from_definition(
                    &unit(vec![CardType::Creature], vec![ty]),
                    A,
                    Zone::Battlefield,
                );
            }
            movement(
                &mut g,
                source,
                ChooseSpec::All(ObjectFilter::default().in_zone(Zone::Battlefield)),
                Zone::Graveyard,
            );
            assert!(g.battlefield.is_empty());
            assert_eq!(number(&drain(&mut g), source), 2);
        }
        "no_cast" => {
            let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            let d = unit(vec![CardType::Creature], vec![Subtype::Rogue]);
            let id = put(&mut g, &d);
            assert!(g.battlefield.contains(&id));
            assert_eq!(number(&drain(&mut g), src), 0);
        }
        "artifact_land" => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Observer")
                .card_types(vec![CardType::Enchantment])
                .with_trigger(
                    Trigger::enters_battlefield(
                        ObjectFilter::land().controlled_by(PlayerFilter::You),
                        None,
                    ),
                    vec![Effect::gain_life(1)],
                )
                .build();
            let id = g.create_object_from_definition(&d, A, Zone::Battlefield);
            g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            for ty in [
                vec![CardType::Land],
                vec![CardType::Artifact, CardType::Land],
                vec![CardType::Creature, CardType::Land],
            ] {
                let expected = usize::from(ty.len() == 1);
                put(&mut g, &unit(ty, vec![]));
                assert_eq!(number(&drain(&mut g), id), expected);
            }
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    let key = c.scenario.trim_start_matches("shared:");
    match key {
        "rally" | "constellation" => order(c, key == "rally"),
        "coven" | "choir" => coven(c, key),
        "aura" => aura(c),
        "eerie" | "allies" | "thrull" => batch(c, key),
        "door" | "fully" => rooms(c, key),
        "outlaw" | "fury" => outlaw(c),
        _ => unique(c, key),
    }
}
