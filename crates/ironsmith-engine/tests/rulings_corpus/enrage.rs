//! Marked damage, combat trigger timing, legal damage assignment and excess.
use super::*;
use ironsmith::{
    Ability, AttackTarget, AttackerInfo, ColorSet, CombatState, ManaCost, ManaSymbol, StackEntry,
    StaticAbility, Subtype, Supertype, Target, TriggerQueue,
    ability::ProtectionFrom,
    decision::SelectFirstDecisionMaker as First,
    game_loop::{
        build_target_assignments, check_and_apply_sbas, execute_combat_damage_step,
        extract_target_requirements_from_program_with_modes, next_combat_damage_assignment_prompt,
        put_triggers_on_stack_with_dm, queue_combat_damage_triggers, resolve_stack_entry,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
};

fn body(name: &str, p: i32, t: i32) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(p, t))
}
fn attacker(combat: &mut CombatState, id: ObjectId, defender: PlayerId) {
    combat.attackers.push(AttackerInfo {
        creature: id,
        target: AttackTarget::Player(defender),
    });
}
fn damage(g: &mut GameState, combat: &CombatState) -> TriggerQueue {
    let events = execute_combat_damage_step(g, combat, false);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(g, &events, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn timing(c: &Case) {
    let mut g = game();
    let s = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    if c.name == "Stuffy Doll" {
        g.set_chosen_player(s, B);
    }
    let mut combat = CombatState::default();
    let mut victim = s;
    let loss = c.scenario == "loss";
    let gain = c.scenario == "gain";
    let batch = c.scenario == "batch";
    if loss {
        g.player_mut(A).unwrap().life = 1;
        g.turn.active_player = B;
        for i in 0..2 {
            let a = g.create_object_from_definition(
                &body("Attacker", 1, 10).build(),
                B,
                Zone::Battlefield,
            );
            attacker(&mut combat, a, A);
            if i == 0 {
                combat.blockers.insert(a, vec![s]);
            }
        }
    } else {
        if gain {
            if matches!(
                c.name.as_str(),
                "Heliod, Sun-Crowned"
                    | "The Destined White Mage"
                    | "Nykthos Paragon"
                    | "Archangel of Thune"
            ) {
                victim = creature(&mut g, "Lethally hit", 2, 2);
            }
            let healer = body("Healer", 1, 5)
                .with_ability(Ability::static_ability(StaticAbility::lifelink()))
                .build();
            let id = g.create_object_from_definition(&healer, A, Zone::Battlefield);
            attacker(&mut combat, id, B);
        }
        attacker(&mut combat, victim, B);
        let power = if batch {
            1
        } else {
            g.current_toughness(victim).unwrap()
        };
        for _ in 0..if batch { 2 } else { 1 } {
            let b = g.create_object_from_definition(
                &body("Blocker", power, 25).build(),
                B,
                Zone::Battlefield,
            );
            combat.blockers.entry(victim).or_default().push(b);
        }
    }
    let mut q = damage(&mut g, &combat);
    if gain {
        assert!(g.player(A).unwrap().life > 20);
    }
    if loss {
        assert_eq!(g.player(A).unwrap().life, 0);
    }
    if batch {
        assert_eq!(g.damage_on(victim), 2);
    }
    let triggers = q.entries.iter().filter(|e| e.source == s).count();
    if gain {
        assert!(triggers > 0, "expected life-gain trigger");
    } else {
        assert_eq!(
            triggers,
            if c.name == "Nested Ghoul" { 2 } else { 1 },
            "trigger count"
        );
    }
    if batch {
        return;
    }
    check_and_apply_sbas(&mut g, &mut q).unwrap();
    assert!(g.stack.is_empty());
    if loss {
        assert!(g.player(A).unwrap().has_lost);
        return;
    }
    assert!(
        !g.battlefield.contains(&victim),
        "lethal before trigger resolution"
    );
    if !gain {
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        assert_eq!(g.stack.len(), 1, "enrage trigger survives source");
        if c.name == "Strong, the Brutish Thespian" {
            resolve_stack_entry_with(&mut g, &mut First)
                .unwrap()
                .expect_complete();
            assert_eq!(g.player(A).unwrap().counter_count(CounterType::Rad), 3);
        }
    }
}
fn assignment(c: &Case) {
    let mut g = game();
    let bypass = c.scenario == "bypass";
    let (a, b) = if bypass {
        let blocker = body("Protected", 1, 12)
            .with_ability(Ability::static_ability(StaticAbility::protection(
                ProtectionFrom::Color(ColorSet::GREEN),
            )))
            .build();
        (
            g.create_object_from_definition(&c.def, A, Zone::Battlefield),
            g.create_object_from_definition(&blocker, B, Zone::Battlefield),
        )
    } else {
        let attacker = body("Trampler", 10, 15)
            .with_ability(Ability::static_ability(StaticAbility::trample()))
            .build();
        (
            g.create_object_from_definition(&attacker, A, Zone::Battlefield),
            g.create_object_from_definition(&c.def, B, Zone::Battlefield),
        )
    };
    let mut combat = CombatState::default();
    attacker(&mut combat, a, B);
    combat.blockers.insert(a, vec![b]);
    combat.blocked_attackers.insert(a);
    combat.block_declaration_complete = true;
    let p = g.current_power(a).unwrap();
    let t = g.current_toughness(b).unwrap();
    if bypass {
        for yes in [false, true] {
            let mut trial = g.clone();
            // Division is announced before executing the damage step.
            // Its decision maker only handles replacement/prevention choices.
            let prompt = next_combat_damage_assignment_prompt(&trial, &combat, false, None)
                .expect("optional unblocked assignment");
            assert_eq!(prompt.source, a);
            let chosen = if yes {
                Target::Player(B)
            } else {
                Target::Object(b)
            };
            let assignment: Vec<_> = prompt
                .division
                .targets()
                .into_iter()
                .map(|target| (target, if target == chosen { p as u32 } else { 0 }))
                .collect();
            prompt.validate(&trial, &assignment).unwrap();
            prompt.record(&mut trial, &assignment);
            execute_combat_damage_step(&mut trial, &combat, false);
            assert_eq!(trial.player(B).unwrap().life, if yes { 20 - p } else { 20 });
            assert_eq!(trial.damage_on(b), 0);
        }
    } else {
        let _ = execute_combat_damage_step(&mut g, &combat, false);
        assert_eq!(g.player(B).unwrap().life, 20 - (p - t));
        assert_eq!(g.damage_on(b), t as u32);
    }
}
fn peer(g: &mut GameState, name: &str) -> ObjectId {
    let d = body(name, 2, 2)
        .card_types(vec![CardType::Artifact, CardType::Creature])
        .supertypes(vec![Supertype::Legendary])
        .color_indicator(ColorSet::WHITE.union(ColorSet::BLUE))
        .subtypes(vec![Subtype::Shapeshifter])
        .with_ability(Ability::static_ability(StaticAbility::changeling()))
        .with_ability(Ability::static_ability(StaticAbility::flying()))
        .build();
    g.create_object_from_definition(&d, A, Zone::Battlefield)
}
fn marked(c: &Case) {
    let mut g = game();
    let s = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let mut victim = s;
    let n = c.def.card.name.as_str();
    let mut remove = None;
    let mut spawn = 0;
    match c.scenario.as_str() {
        "lord" => {
            // The usual changeling peer is itself an Archon and cannot
            // receive Harmonious Archon's non-Archon base 3/3 effect.
            victim = if n == "Harmonious Archon" {
                creature(&mut g, "Companion", 2, 2)
            } else {
                peer(&mut g, "Companion")
            };
            g.tap(victim);
            if n == "Anara, Wolvid Familiar" {
                g.set_as_commander(victim, A);
                assert!(g.is_commander(victim));
            }
            g.set_chosen_creature_type(s, Subtype::Elf);
            g.player_mut(A).unwrap().life = 27;
            if n == "Tendershoot Dryad" {
                g.grant_citys_blessing(A);
            }
            remove = Some(s);
        }
        "life" => g.player_mut(A).unwrap().life = 25,
        "hand" => {
            for _ in 0..3 {
                remove = Some(g.create_object_from_definition(
                    &body("Hand", 1, 1).build(),
                    A,
                    Zone::Hand,
                ));
            }
        }
        "draw" => spawn = if n == "Thresher Lizard" { 2 } else { 1 },
        "land" => {
            let count = match n {
                "Fecund Greenshell" => 10,
                "Gigantoad" => 7,
                "Sylvan Advocate" => 6,
                "Ashaya, Soul of the Wild" => 3,
                _ => 8,
            };
            if n == "Fecund Greenshell" {
                victim = peer(&mut g, "Ally");
            }
            for _ in 0..count {
                let land = CardDefinitionBuilder::new(CardId::new(), "Land")
                    .card_types(vec![CardType::Land])
                    .build();
                remove = Some(g.create_object_from_definition(&land, A, Zone::Battlefield));
            }
        }
        "grave" => {
            let count = if n == "Dragon's Rage Channeler" { 4 } else { 7 };
            if n == "Nut Collector" {
                victim = peer(&mut g, "Squirrel");
            }
            for i in 0..count {
                let ty = match i {
                    0 => CardType::Land,
                    1 => CardType::Artifact,
                    2 => CardType::Instant,
                    _ => CardType::Creature,
                };
                let old = CardDefinitionBuilder::new(CardId::new(), "Old card")
                    .card_types(vec![ty])
                    .build();
                remove = Some(g.create_object_from_definition(&old, A, Zone::Graveyard));
            }
        }
        "devotion" => {
            let pip = if n.starts_with("Daxos") {
                ManaSymbol::White
            } else {
                ManaSymbol::Black
            };
            let devotee = body("Devotee", 1, 1)
                .mana_cost(ManaCost::from_pips(vec![vec![pip]]))
                .build();
            remove = Some(g.create_object_from_definition(&devotee, A, Zone::Battlefield));
        }
        "walker" => {
            let sub = match n {
                "Celestial Messenger" => Subtype::Yanling,
                "Charging War Boar" => Subtype::Domri,
                "Court Cleric" => Subtype::Ajani,
                "Dovin's Automaton" => Subtype::Dovin,
                "Predatory Wurm" => Subtype::Garruk,
                _ => Subtype::Vivien,
            };
            let d = CardDefinitionBuilder::new(CardId::new(), "Walker")
                .card_types(vec![CardType::Planeswalker])
                .subtypes(vec![sub])
                .build();
            let walker = g.create_object_from_definition(&d, A, Zone::Battlefield);
            g.add_counters(walker, CounterType::Loyalty, 3).unwrap();
            remove = Some(walker);
        }
        "duplicate" => remove = Some(g.create_object_from_definition(&c.def, A, Zone::Battlefield)),
        "ally" => {
            if n == "Kolvori, God of Kinship" {
                peer(&mut g, "One");
            }
            remove = Some(peer(&mut g, "Two"));
        }
        _ => unreachable!(),
    }
    g.refresh_continuous_state().unwrap();
    let before = g.current_toughness(victim).unwrap();
    let change = |g: &mut GameState| {
        if let Some(id) = remove {
            g.move_object_by_effect(id, Zone::Exile).unwrap();
        } else if spawn > 0 {
            for _ in 0..spawn {
                g.create_object_from_definition(&body("New card", 1, 1).build(), A, Zone::Hand);
            }
        } else {
            g.player_mut(A).unwrap().life = 24;
        }
        g.refresh_continuous_state().unwrap();
    };
    let mut probe = g.clone();
    change(&mut probe);
    let after = probe.current_toughness(victim).unwrap();
    assert!(after > 0);
    if before == after {
        assert!(g.object_has_ability(victim, &StaticAbility::indestructible()));
        assert!(!probe.object_has_ability(victim, &StaticAbility::indestructible()));
    } else {
        assert!(before > after);
    }
    g.mark_damage(victim, after as u32);
    ironsmith::apply_state_based_actions(&mut g).unwrap();
    assert!(g.battlefield.contains(&victim), "survives with bonus");
    let mut late = g.clone();
    ironsmith::turn::execute_cleanup_step(&mut late);
    assert_eq!(late.damage_on(victim), 0);
    change(&mut late);
    ironsmith::apply_state_based_actions(&mut late).unwrap();
    assert!(late.battlefield.contains(&victim), "safe after cleanup");
    change(&mut g);
    assert_eq!(g.damage_on(victim), after as u32);
    ironsmith::apply_state_based_actions(&mut g).unwrap();
    assert!(!g.battlefield.contains(&victim), "lethal after bonus lost");
}

fn excess(c: &Case) {
    let n = c.name.as_str();
    let amount = match n {
        "Bottle-Cap Blast" | "Overwhelming Victory" | "Pigment Storm" => 5,
        "Orbital Plunge" => 6,
        _ => 4,
    };
    let bite = matches!(n, "Windswift Slice" | "Ram Through");
    for marked in [0u32, 2] {
        let mut g = game();
        let a = g.create_object_from_definition(
            &body("Damage source", amount, 6)
                .with_ability(Ability::static_ability(StaticAbility::trample()))
                .build(),
            A,
            Zone::Battlefield,
        );
        let b = g.create_object_from_definition(
            &body("Damaged", 1, amount).build(),
            B,
            Zone::Battlefield,
        );
        let deathtouch = c.comment.contains("deathtouch");
        if deathtouch {
            let spirit = subject(&json!({"route":"pestilent-spirit","faces":["Pestilent Spirit"]}))
                .remove(0);
            g.create_object_from_definition(&spirit, A, Zone::Battlefield);
        }
        g.mark_damage(b, marked);
        let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let req = extract_target_requirements_from_program_with_modes(
            &g,
            c.def.spell_effect.as_ref().unwrap(),
            A,
            Some(spell),
            None,
        );
        let mut entry = StackEntry::new(spell, A);
        if matches!(n, "Hell to Pay" | "Goblin Negotiation") {
            entry.x_value = Some(amount as _);
        }
        if bite {
            entry.targets.push(Target::Object(a));
        }
        entry.targets.push(Target::Object(b));
        entry.target_assignments = build_target_assignments(&req, &entry.targets, 0).unwrap();
        g.push_to_stack(entry);
        let before = g.battlefield.clone();
        resolve_stack_entry(&mut g).unwrap();
        let extra = if deathtouch {
            amount - 1
        } else {
            marked as i32
        };
        match n {
            "Pigment Storm" | "Flame Spill" | "Ram Through" => {
                assert_eq!(g.player(B).unwrap().life, 20 - extra);
                assert_eq!(g.damage_on(b), amount as u32);
            }
            "Overwhelming Victory" => assert_eq!(g.current_power(a), Some(amount + extra)),
            _ => {
                assert_eq!(g.damage_on(b), amount as u32 + marked);
                let added: Vec<_> = g
                    .battlefield
                    .iter()
                    .filter(|id| !before.contains(id))
                    .copied()
                    .collect();
                assert_eq!(
                    added.len(),
                    if n == "Orbital Plunge" {
                        usize::from(extra > 0)
                    } else {
                        extra as usize
                    }
                );
                for id in added {
                    let name = match n {
                        "Orbital Plunge" => "Lander",
                        "Goblin Negotiation" => "Goblin",
                        "Windswift Slice" => "Elf Warrior",
                        "Lacerate Flesh" => "Blood",
                        _ => "Treasure",
                    };
                    assert!(g.object(id).unwrap().name.contains(name));
                    if name == "Treasure" {
                        assert!(g.is_tapped(id));
                    }
                }
            }
        }
    }
}

pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "batch" | "lethal" | "gain" | "loss" => timing(c),
        "bypass" | "trample" => assignment(c),
        "excess" => excess(c),
        _ => marked(c),
    }
}
