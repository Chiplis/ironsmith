//! Changes affect distinct layers. Verify word choices, characteristics,
//! legal targets, controllers, and attachments separately.
use super::*;
use ironsmith::{
    Ability, AbilityKind, ChooseSpec, Color, ColorSet, DecisionMaker, Effect, LegalAction,
    ObjectFilter, ObjectKind, StackEntry, StaticAbility, Subtype, Target, TriggerQueue, Until,
    ability::{ActivatedAbilityRuntimeExt, ProtectionFrom},
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::SelectOptionsContext,
    game_loop::{
        extract_target_requirements_from_program_with_modes, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    game_state::TargetAssignment,
    object::AttachmentTarget,
    special_actions::perform_activate_mana_ability,
};
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    g.turn.priority_player = Some(A);
    g.refresh_continuous_state().unwrap();
}
fn ability(g: &GameState, id: ObjectId, trigger: bool, n: usize) -> StackEntry {
    let o = g.object(id).unwrap();
    let (i, effects) = o
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Triggered(t) if trigger => Some((i, t.effects.clone())),
            AbilityKind::Activated(t) if !trigger => Some((i, t.effects.clone())),
            _ => None,
        })
        .nth(n)
        .expect("printed instruction");
    StackEntry::ability(id, A, effects)
        .with_ability_index(i)
        .with_source_info(o.stable_id, o.name.to_string())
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
fn actual(route: &str, name: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn body() -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Bearer")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 3))
}
fn cast(g: &mut GameState, d: &CardDefinition, targets: Vec<Target>) {
    let id = g.create_object_from_definition(d, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A).with_targets(targets));
    resolve(g);
}
fn triggers(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
struct Words<'a> {
    from: &'a str,
    to: &'a str,
    land: bool,
    step: usize,
}
impl DecisionMaker for Words<'_> {
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        let has = |word: &str| {
            c.options
                .iter()
                .find(|o| o.legal && o.description.eq_ignore_ascii_case(word))
                .map(|o| o.index)
        };
        if has("Color word").is_some() {
            return vec![
                has(if self.land {
                    "Basic land type"
                } else {
                    "Color word"
                })
                .unwrap(),
            ];
        }
        let chosen = match self.step {
            0 => has(self.from).expect("source word missing"),
            1 => {
                assert!(has(self.from).is_none(), "can't choose same word");
                has(self.to).unwrap()
            }
            _ => return vec![c.options.iter().find(|o| o.legal).unwrap().index],
        };
        self.step += 1;
        vec![chosen]
    }
}
fn edit(g: &mut GameState, d: &CardDefinition, id: ObjectId, from: &str, to: &str) {
    g.create_object_from_definition(&body().build(), A, Zone::Library);
    let spell = g.create_object_from_definition(d, A, Zone::Stack);
    let req = extract_target_requirements_from_program_with_modes(
        g,
        g.object(spell).unwrap().spell_effect.as_ref().unwrap(),
        A,
        Some(spell),
        None,
    );
    assert!(
        req.iter()
            .any(|r| r.legal_targets.contains(&Target::Object(id))),
        "not a legal target"
    );
    g.push_to_stack(StackEntry::new(spell, A).with_targets(vec![Target::Object(id)]));
    let mut dm = Words {
        from,
        to,
        land: from == "Forest",
        step: 0,
    };
    resolve_stack_entry_with(g, &mut dm)
        .unwrap()
        .expect_complete();
    assert_eq!(dm.step, 2);
    g.refresh_continuous_state().unwrap();
}
fn indicator(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(
        &c.def,
        A,
        if c.def.card.is_land() {
            Zone::Battlefield
        } else {
            Zone::Stack
        },
    );
    if !c.def.card.is_land() {
        g.push_to_stack(StackEntry::new(id, A));
    }
    let colors = c.def.card.color_indicator.unwrap();
    assert_eq!(g.current_colors(id), Some(colors));
    let from = Color::ALL
        .into_iter()
        .find(|&color| ColorSet::COLORLESS.with(color) == colors)
        .unwrap();
    let to = if from == Color::Blue {
        Color::Red
    } else {
        Color::Blue
    };
    edit(
        &mut g,
        &actual("crystal-spray", "Crystal Spray"),
        id,
        from.name(),
        to.name(),
    );
    assert_eq!(g.current_colors(id), Some(colors));
    let replacement = ColorSet::COLORLESS.with(to);
    change(&mut g, id, Modification::SetColors(replacement));
    assert_eq!(g.current_colors(id), Some(replacement));
}
fn wisp(c: &Case) {
    let mut g = game();
    let liege = actual("wilt-leaf-liege", "Wilt-Leaf Liege");
    let id = g.create_object_from_definition(&liege, A, Zone::Battlefield);
    let mut allies = vec![];
    for color in [
        ColorSet::GREEN,
        ColorSet::WHITE,
        ColorSet::BLUE,
        ColorSet::RED,
    ] {
        let ally = g.create_object_from_definition(
            &body().color_indicator(color).build(),
            A,
            Zone::Battlefield,
        );
        allies.push((ally, g.current_power(ally)));
    }
    assert_eq!(
        allies.iter().map(|x| x.1).collect::<Vec<_>>(),
        vec![Some(3), Some(3), Some(2), Some(2)]
    );
    let old = g.current_colors(id);
    g.create_object_from_definition(&liege, A, Zone::Library);
    cast(&mut g, &c.def, vec![Target::Object(id)]);
    assert_ne!(old, g.current_colors(id));
    for (ally, p) in allies {
        assert_eq!(g.current_power(ally), p);
    }
}
fn retarget(g: &mut GameState, d: &CardDefinition, kind: &str, from: &str, to: &str) {
    let mut filter = ObjectFilter::creature();
    let mut first = body().color_indicator(ColorSet::GREEN).build();
    let mut second = body().color_indicator(ColorSet::BLUE).build();
    if kind == "color" {
        filter.colors = Some(ColorSet::GREEN);
    } else {
        let (a, b) = if kind == "land" {
            first.card.card_types.push(CardType::Land);
            second.card.card_types.push(CardType::Land);
            (Subtype::Forest, Subtype::Island)
        } else {
            (Subtype::Goblin, Subtype::Elf)
        };
        filter = filter.with_subtype(a);
        first.card.subtypes.push(a);
        second.card.subtypes.push(b);
    }
    let original = g.create_object_from_definition(&first, B, Zone::Battlefield);
    let alternate = g.create_object_from_definition(&second, B, Zone::Battlefield);
    let spec = ChooseSpec::target(ChooseSpec::Object(filter));
    let victim = CardDefinitionBuilder::new(CardId::new(), "Selective burn")
        .card_types(vec![CardType::Instant])
        .with_spell_effect(vec![Effect::deal_damage(2, spec.clone())])
        .build();
    let id = g.create_object_from_definition(&victim, B, Zone::Stack);
    g.push_to_stack(
        StackEntry::new(id, B)
            .with_targets(vec![Target::Object(original)])
            .with_target_assignments(vec![TargetAssignment { spec, range: 0..1 }]),
    );
    edit(g, d, id, from, to);
    assert_eq!(
        g.stack.last().unwrap().targets,
        vec![Target::Object(original)]
    );
    resolve(g);
    assert_eq!((g.damage_on(original), g.damage_on(alternate)), (0, 0));
}
fn words(c: &Case, kind: &str, key: &str) {
    let mut g = game();
    let (from, to) = match kind {
        "land" => ("Forest", "Island"),
        "creature" => ("Goblin", "Elf"),
        _ => ("Green", "Blue"),
    };
    if key == "retarget" {
        retarget(&mut g, &c.def, kind, from, to);
        return;
    }
    if key == "blank" {
        let id = creature(&mut g, "Blank", 1, 2);
        edit(&mut g, &c.def, id, from, to);
        assert_eq!(g.current_power(id), Some(1));
        return;
    }
    let d = match kind {
        "land" => CardDefinitionBuilder::new(CardId::new(), "Forest")
            .card_types(vec![CardType::Land])
            .subtypes(vec![Subtype::Forest])
            .build(),
        "creature" => CardDefinitionBuilder::new(CardId::new(), "Goblin Guide")
            .card_types(vec![CardType::Creature])
            .subtypes(vec![Subtype::Goblin])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build(),
        _ => CardDefinitionBuilder::new(CardId::new(), "Green Knight")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .protection_from(ColorSet::GREEN)
            .fear()
            .build(),
    };
    let mut d = d;
    if key == "permanent" && kind == "land" {
        d = body()
            .with_ability(Ability::static_ability(StaticAbility::landwalk(
                Subtype::Forest,
            )))
            .build();
    }
    let mut id = g.create_object_from_definition(
        &d,
        A,
        if key == "permanent" {
            Zone::Stack
        } else {
            Zone::Battlefield
        },
    );
    let stable = g.object(id).unwrap().stable_id;
    if key == "permanent" {
        g.push_to_stack(StackEntry::new(id, A));
    }
    let protection = |color| StaticAbility::protection(ProtectionFrom::Color(color));
    if key == "granted" {
        let m = match kind {
            "creature" => Modification::SetSubtypes(vec![Subtype::Goblin]),
            "land" => Modification::SetSubtypes(vec![Subtype::Forest]),
            _ => Modification::AddAbility(protection(ColorSet::GREEN)),
        };
        change(&mut g, id, m);
    }
    edit(&mut g, &c.def, id, from, to);
    if key == "permanent" {
        resolve(&mut g);
        id = g.find_object_by_stable_id(stable).unwrap();
        assert!(g.battlefield.contains(&id));
    }
    assert_eq!(g.object(id).unwrap().name, d.card.name);
    if key == "duration" {
        g.effect_store.continuous_effects.cleanup_end_of_turn();
        g.refresh_continuous_state().unwrap();
    }
    if kind == "land" && key == "permanent" {
        assert!(g.object_has_ability(id, &StaticAbility::landwalk(Subtype::Island)));
        assert!(!g.object_has_ability(id, &StaticAbility::landwalk(Subtype::Forest)));
    } else if kind == "color" {
        assert!(g.object_has_ability(id, &protection(ColorSet::BLUE)));
        assert_eq!(
            g.object_has_ability(id, &protection(ColorSet::GREEN)),
            key == "granted"
        );
        assert!(g.object_has_ability(id, &StaticAbility::fear()));
    } else {
        let (old, new) = if kind == "land" {
            (Subtype::Forest, Subtype::Island)
        } else {
            (Subtype::Goblin, Subtype::Elf)
        };
        assert_eq!(g.current_has_subtype(id, old), key == "granted");
        assert_eq!(g.current_has_subtype(id, new), key != "granted");
        if key == "mana" {
            let indices = mana_indices(&g, id);
            assert_eq!(indices.len(), 1);
            perform_activate_mana_ability(&mut g, A, id, indices[0], &mut First).unwrap();
            assert_eq!(g.player(A).unwrap().mana_pool.blue, 1);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
        }
    }
}
fn boxes(c: &Case) {
    for early in [true, false] {
        let mut g = game();
        let a = g.create_object_from_definition(&body().trample().build(), A, Zone::Battlefield);
        let b = g.create_object_from_definition(&body().flying().build(), B, Zone::Battlefield);
        change(&mut g, a, Modification::AddAbility(StaticAbility::haste()));
        let source = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let entry =
            ability(&g, source, true, 0).with_targets(vec![Target::Object(a), Target::Object(b)]);
        g.push_to_stack(entry);
        if early {
            g.move_object_by_effect(source, Zone::Exile).unwrap();
        }
        resolve(&mut g);
        assert_eq!(g.object_has_ability(a, &StaticAbility::flying()), !early);
        assert_eq!(g.object_has_ability(b, &StaticAbility::trample()), !early);
        assert_eq!(g.object_has_ability(a, &StaticAbility::trample()), early);
        assert_eq!(g.object_has_ability(b, &StaticAbility::flying()), early);
        assert!(g.object_has_ability(a, &StaticAbility::haste()));
        assert!(!g.object_has_ability(b, &StaticAbility::haste()));
        if !early {
            change(&mut g, source, Modification::RemoveAllAbilities);
            assert!(g.object_has_ability(b, &StaticAbility::trample()));
            g.move_object_by_effect(a, Zone::Exile).unwrap();
            assert!(g.object_has_ability(b, &StaticAbility::trample()));
            g.move_object_by_effect(source, Zone::Exile).unwrap();
            assert!(!g.object_has_ability(b, &StaticAbility::trample()));
            assert!(g.object_has_ability(b, &StaticAbility::flying()));
        }
    }
}
fn enchant(g: &mut GameState, p: PlayerId, ab: StaticAbility) {
    let d = CardDefinitionBuilder::new(CardId::new(), "Modifier")
        .card_types(vec![CardType::Enchantment])
        .with_ability(Ability::static_ability(ab))
        .build();
    g.create_object_from_definition(&d, p, Zone::Battlefield);
}
fn lives(c: &Case, locked: bool) {
    for (a, b) in [(13, 17), (17, 13)] {
        for mode in 0..=if locked {
            2
        } else if c.id == 50320 {
            1
        } else {
            0
        } {
            let mut g = game();
            g.player_mut(A).unwrap().life = a;
            g.player_mut(B).unwrap().life = b;
            let low = if a < b { A } else { B };
            let high = if a < b { B } else { A };
            if locked {
                match mode {
                    1 => enchant(&mut g, high, StaticAbility::your_life_total_cant_change()),
                    2 => enchant(&mut g, low, StaticAbility::players_cant_gain_life()),
                    _ => {}
                }
            } else if mode == 1 {
                enchant(
                    &mut g,
                    low,
                    StaticAbility::double_life_change_replacement(
                        ironsmith::PlayerFilter::You,
                        false,
                        "Double gain",
                    ),
                );
            }
            for _ in 0..6 {
                g.create_object_from_definition(&body().build(), A, Zone::Library);
            }
            let targets = if matches!(
                c.name.as_str(),
                "Profane Transfusion" | "Soul Conduit" | "Axis of Mortality"
            ) {
                vec![Target::Player(A), Target::Player(B)]
            } else {
                vec![Target::Player(B)]
            };
            if matches!(c.name.as_str(), "Profane Transfusion" | "Psychic Transfer") {
                cast(&mut g, &c.def, targets);
            } else {
                let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                g.push_to_stack(
                    ability(
                        &g,
                        id,
                        matches!(c.name.as_str(), "Mister Negative" | "Axis of Mortality"),
                        0,
                    )
                    .with_targets(targets),
                );
                if matches!(c.name.as_str(), "Magus of the Mirror" | "Mirror Universe") {
                    g.move_object_by_effect(id, Zone::Graveyard).unwrap();
                }
                resolve(&mut g);
            }
            let (gain, loss) = if mode == 0 {
                (4, 4)
            } else if locked {
                (0, 0)
            } else {
                (8, 4)
            };
            assert_eq!(g.player(low).unwrap().life, 13 + gain);
            assert_eq!(g.player(high).unwrap().life, 17 - loss);
            assert_eq!(
                g.turn_store
                    .turn_history
                    .total_life_gained_for_players(&[low]),
                gain as u32
            );
            assert_eq!(
                g.turn_store
                    .turn_history
                    .total_life_lost_for_players(&[high]),
                loss as u32
            );
            if c.name == "Profane Transfusion" {
                let token = *g
                    .battlefield
                    .iter()
                    .find(|x| g.object(**x).unwrap().kind == ObjectKind::Token)
                    .unwrap();
                let size = (13 + gain - 17 + loss).abs();
                assert_eq!(
                    (g.current_power(token), g.current_toughness(token)),
                    (Some(size), Some(size))
                );
            }
        }
    }
}
fn tree(c: &Case) {
    let evra = c.name == "Evra, Halcyon Witness";
    if c.id == 21812 {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        change(
            &mut g,
            id,
            Modification::ModifyPowerToughness {
                power: -4,
                toughness: 0,
            },
        );
        assert_eq!(g.current_power(id), Some(0));
        g.push_to_stack(ability(&g, id, false, 0));
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().life, 0);
        assert_eq!(g.current_power(id), Some(16));
        ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut TriggerQueue::new()).unwrap();
        assert!(g.player(A).unwrap().has_lost);
    }
    let p = if c.name == "Tree of Perdition" { B } else { A };
    for gone in [true, false] {
        for life in [3, 22] {
            let mut g = game();
            g.player_mut(p).unwrap().life = life;
            let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            g.add_counters(id, CounterType::PlusOnePlusOne, 2);
            let read = |g: &GameState| {
                if evra {
                    g.current_power(id).unwrap()
                } else {
                    g.current_toughness(id).unwrap()
                }
            };
            let old = read(&g);
            let mut entry = ability(&g, id, false, 0);
            if p == B {
                entry.targets.push(Target::Player(p));
            }
            g.push_to_stack(entry);
            if gone {
                g.move_object_by_effect(id, Zone::Hand).unwrap();
            }
            resolve(&mut g);
            assert_eq!(g.player(p).unwrap().life, if gone { life } else { old });
            if !gone {
                assert_eq!(read(&g), life + 2);
                let history = &g.turn_store.turn_history;
                assert_eq!(
                    history.total_life_gained_for_players(&[p]),
                    (old - life).max(0) as u32
                );
                assert_eq!(
                    history.total_life_lost_for_players(&[p]),
                    (life - old).max(0) as u32
                );
            }
        }
    }
}
fn loyalty(c: &Case) {
    // Both casts cost two life. Only one used that payment for the
    // Phyrexian mana symbol, as recorded by the cast completion receipt.
    for (mult, phyrexian) in [(1, false), (1, true), (2, false)] {
        let mut g = game();
        if mult == 2 {
            enchant(
                &mut g,
                A,
                StaticAbility::double_counters_replacement(
                    ObjectFilter::permanent(),
                    Some(CounterType::Loyalty),
                    "Double loyalty".into(),
                ),
            );
        }
        let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let stable = g.object(spell).unwrap().stable_id;
        assert!(g.pay_life(A, 2).unwrap());
        let mut paid = ironsmith::OptionalCostsPaid::from_costs(&c.def.optional_costs);
        if phyrexian {
            paid.mark_label_paid("CompleatedLifePaid");
        }
        g.object_mut(spell).unwrap().optional_costs_paid = paid.clone();
        g.push_to_stack(StackEntry::new(spell, A).with_optional_costs_paid(paid));
        resolve(&mut g);
        let id = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(
            g.counter_count(id, CounterType::Loyalty),
            mult * (c.def.card.loyalty.unwrap() as u32 - 2 * u32::from(phyrexian))
        );
    }
}
fn attached(g: &mut GameState, host: ObjectId, p: PlayerId, aura: bool) -> ObjectId {
    let d = if aura {
        actual("pacifism", "Pacifism")
    } else {
        actual("bonesplitter", "Bonesplitter")
    };
    let id = g.create_object_from_definition(&d, p, Zone::Battlefield);
    assert!(g.attach_object_to_target(id, AttachmentTarget::Object(host)));
    id
}
fn check(g: &GameState, id: ObjectId, owner: PlayerId, host: Option<ObjectId>) {
    assert_eq!(g.current_controller(id), Some(owner));
    assert_eq!(
        g.object(id).unwrap().attached_to,
        host.map(AttachmentTarget::Object)
    );
}
fn exchange(c: &Case, key: &str) {
    for k in 0..=if key == "invalid" {
        3
    } else if key == "gear" && c.name == "Shifting Loyalties" {
        1
    } else {
        0
    } {
        let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
        g.turn.active_player = A;
        g.turn.turn_number = 2;
        g.turn.phase = Phase::FirstMain;
        g.turn.priority_player = Some(A);
        let p = if key == "neither" { PlayerId(2) } else { A };
        let host = g.create_object_from_definition(&body().build(), B, Zone::Battlefield);
        let (x, y) = if key == "gear" {
            let first = g.create_object_from_definition(&body().build(), A, Zone::Battlefield);
            (
                attached(&mut g, first, A, k == 1),
                attached(&mut g, host, B, k == 1),
            )
        } else {
            let mut x = body().build();
            if key == "lasting" || c.name == "Shrewd Negotiation" {
                x.card.card_types.push(CardType::Artifact);
            }
            (
                g.create_object_from_definition(&x, p, Zone::Battlefield),
                host,
            )
        };
        let mut extras = vec![];
        if key == "host" {
            for aura in [true, false] {
                extras.push(attached(&mut g, host, B, aura));
            }
        }
        let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(
            StackEntry::new(spell, A).with_targets(vec![Target::Object(x), Target::Object(y)]),
        );
        if key == "invalid" {
            if k & 1 != 0 {
                g.move_object_by_effect(x, Zone::Hand).unwrap();
            }
            if k & 2 != 0 {
                g.move_object_by_effect(y, Zone::Hand).unwrap();
            }
        }
        resolve(&mut g);
        if key == "invalid" && k > 0 {
            if k & 1 == 0 {
                assert_eq!(g.current_controller(x), Some(p));
            }
            if k & 2 == 0 {
                assert_eq!(g.current_controller(y), Some(B));
            }
            continue;
        }
        assert_eq!(g.current_controller(x), Some(B));
        assert_eq!(g.current_controller(y), Some(p));
        if key == "lasting" {
            change(
                &mut g,
                x,
                Modification::SetCardTypes(vec![CardType::Artifact]),
            );
            assert_eq!(g.current_controller(x), Some(B));
            g.effect_store.continuous_effects.cleanup_end_of_turn();
            g.refresh_continuous_state().unwrap();
            assert_eq!(g.current_controller(y), Some(p));
            assert_eq!(g.current_controller(x), Some(B));
        }
        if key == "gear" {
            check(&g, y, A, Some(host));
            if k == 0 {
                g.player_mut(A).unwrap().mana_pool.colorless = 1;
                let act = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==y))
                    .expect("new controller can equip");
                super::myriad::act(&mut g, A, act, &mut First).unwrap();
                resolve(&mut g);
                assert_ne!(
                    g.object(y).unwrap().attached_to,
                    Some(AttachmentTarget::Object(host))
                );
                assert!(g.object(y).unwrap().attached_to.is_some());
            }
        }
        for e in extras {
            check(&g, e, B, Some(host));
        }
    }
}
fn juxtapose(c: &Case) {
    for pair in [true, false] {
        let mut g = game();
        let mut d = body().build();
        d.card.card_types.push(CardType::Artifact);
        let x = g.create_object_from_definition(&d, A, Zone::Battlefield);
        let mut opposite = body().build();
        if !pair {
            opposite.card.card_types = vec![CardType::Artifact];
        }
        let y = g.create_object_from_definition(&opposite, B, Zone::Battlefield);
        let z = if pair {
            Some(g.create_object_from_definition(&opposite, A, Zone::Battlefield))
        } else {
            None
        };
        // For the double exchange A needs an artifact remaining after
        // the artifact creature goes to B. Make it a noncreature artifact.
        if let Some(z) = z {
            change(
                &mut g,
                z,
                Modification::SetCardTypes(vec![CardType::Artifact]),
            );
        }
        for id in [x, y] {
            change(
                &mut g,
                id,
                Modification::AddAbility(StaticAbility::shroud()),
            );
        }
        cast(&mut g, &c.def, vec![Target::Player(B)]);
        assert_eq!(g.current_controller(y), Some(A));
        assert_eq!(g.current_controller(x), Some(if pair { A } else { B }));
        if let Some(z) = z {
            assert_eq!(g.current_controller(z), Some(B));
        }
    }
}
fn gear(c: &Case) {
    let mut g = game();
    let host = g.create_object_from_definition(&body().build(), B, Zone::Battlefield);
    let eq = attached(&mut g, host, B, false);
    let aura = attached(&mut g, host, B, true);
    match c.name.as_str() {
        "Confiscate" => {
            for id in [eq, aura] {
                cast(&mut g, &c.def, vec![Target::Object(id)]);
                check(&g, id, A, Some(host));
            }
            assert_eq!(g.current_controller(host), Some(B));
        }
        "Carry Away" => {
            cast(&mut g, &c.def, vec![Target::Object(eq)]);
            check(&g, eq, A, Some(host));
            triggers(&mut g);
            resolve(&mut g);
            check(&g, eq, A, None);
        }
        "Wrong Turn" => {
            let other = creature(&mut g, "Ally", 3, 3);
            let own = [
                attached(&mut g, other, A, true),
                attached(&mut g, other, A, false),
            ];
            let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let req = extract_target_requirements_from_program_with_modes(
                &g,
                c.def.spell_effect.as_ref().unwrap(),
                A,
                Some(id),
                None,
            );
            let targets = vec![Target::Player(B), Target::Object(other)];
            assert_eq!(req.len(), targets.len());
            for (r, t) in req.iter().zip(&targets) {
                assert!(r.legal_targets.contains(t));
            }
            let mut e = StackEntry::new(id, A).with_targets(targets);
            e.target_assignments =
                ironsmith::game_loop::build_target_assignments(&req, &e.targets, 0).unwrap();
            g.push_to_stack(e);
            resolve(&mut g);
            assert_eq!(g.current_controller(other), Some(B));
            for id in own {
                check(&g, id, A, Some(other));
            }
        }
        "Vulshok Battlemaster" => {
            let other = attached(&mut g, host, A, false);
            cast(&mut g, &c.def, vec![]);
            triggers(&mut g);
            let id = g.stack.last().unwrap().object_id;
            resolve(&mut g);
            check(&g, eq, B, Some(id));
            check(&g, other, A, Some(id));
        }
        "Stolen Uniform" => {
            let other = creature(&mut g, "Ally", 3, 3);
            let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(
                StackEntry::new(id, A)
                    .with_targets(vec![Target::Object(other), Target::Object(eq)]),
            );
            g.move_object_by_effect(other, Zone::Hand).unwrap();
            resolve(&mut g);
            check(&g, eq, A, Some(host));
            g.effect_store.continuous_effects.cleanup_end_of_turn();
            g.refresh_continuous_state().unwrap();
            check(&g, eq, B, Some(host));
        }
        "Giant's Grasp" => {
            let giant = g.create_object_from_definition(
                &body().subtypes(vec![Subtype::Giant]).build(),
                A,
                Zone::Battlefield,
            );
            let src = attached_grasp(&mut g, c, giant);
            g.push_to_stack(ability(&g, src, true, 0).with_targets(vec![Target::Object(host)]));
            resolve(&mut g);
            assert_eq!(g.current_controller(host), Some(A));
            for id in [aura, eq] {
                check(&g, id, B, Some(host));
            }
        }
        _ => panic!(),
    }
}
fn attached_grasp(g: &mut GameState, c: &Case, giant: ObjectId) -> ObjectId {
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    assert!(g.attach_object_to_target(id, AttachmentTarget::Object(giant)));
    id
}
pub(super) fn run(c: &Case) {
    let p: Vec<_> = c.scenario.split(':').collect();
    match p.as_slice() {
        ["words", "both", key] => {
            if *key != "mana" {
                words(c, "color", key);
            }
            words(c, "land", key);
        }
        ["words", kind, key] => words(c, kind, key),
        ["order", kind] => counter_order(c, kind),
        ["indicator"] => indicator(c),
        ["wisp"] => wisp(c),
        ["boxes"] => boxes(c),
        ["life"] | ["locked"] => lives(c, c.scenario == "locked"),
        ["tree"] => tree(c),
        ["loyalty"] => loyalty(c),
        ["juxtapose"] => juxtapose(c),
        ["attached"] => gear(c),
        [key] => exchange(c, key),
        _ => panic!(),
    }
}
struct Sequence {
    reverse: bool,
    choices: usize,
}
impl DecisionMaker for Sequence {
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        let legal: Vec<_> = c
            .options
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.index)
            .collect();
        if legal.len() > 1 {
            self.choices += 1;
            assert_eq!(c.player, A, "affected controller chooses the order");
        }
        vec![if self.reverse {
            *legal.last().unwrap()
        } else {
            legal[0]
        }]
    }
}
fn counter_order(c: &Case, key: &str) {
    let marker = if key == "charge" {
        CounterType::Charge
    } else {
        CounterType::PlusOnePlusOne
    };
    let doubles = key == "double" || c.name == "Lt. Cmdr. Geordi La Forge";
    let mut outcomes = vec![];
    for reverse in [false, true] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        if c.name == "Prairie Dog" {
            g.push_to_stack(ability(&g, src, false, 0));
            resolve(&mut g);
        }
        let companion = if doubles {
            StaticAbility::add_counters_placement_replacement(
                ObjectFilter::creature(),
                Some(marker),
                1,
                "Extra counter".into(),
            )
        } else {
            StaticAbility::double_counters_replacement(
                ObjectFilter::creature(),
                Some(marker),
                "Twice as many counters".into(),
            )
        };
        enchant(&mut g, B, companion);
        let victim = g.create_object_from_definition(
            &body()
                .card_types(vec![CardType::Creature, CardType::Artifact])
                .build(),
            A,
            Zone::Battlefield,
        );
        assert_eq!(g.counter_count(victim, marker), 0);
        g.push_to_stack(StackEntry::ability(
            src,
            A,
            vec![Effect::put_counters(
                marker,
                2,
                ChooseSpec::SpecificObject(victim),
            )],
        ));
        let mut dm = Sequence {
            reverse,
            choices: 0,
        };
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        assert_eq!(dm.choices, 1);
        outcomes.push(g.counter_count(victim, marker));
    }
    outcomes.sort();
    assert_eq!(outcomes, [5, 6], "add then double vs double then add");
}
