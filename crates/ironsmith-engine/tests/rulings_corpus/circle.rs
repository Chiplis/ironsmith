//! Exercise source choice during resolution, separately from announcement targets.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo, ChooseSpec, CombatState, DecisionMaker, Effect,
    EffectContext, EffectExecutor, ManaCost, ManaSymbol, StackEntry, StaticAbility, Step, Target,
    TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decisions::context::{BooleanContext, SelectObjectsContext},
    effects::DealDamageEffect,
    game_loop::{
        build_target_assignments, execute_combat_damage_step,
        extract_target_requirements_from_program_with_modes, generate_and_queue_step_triggers,
        put_triggers_on_stack_with_dm, queue_combat_damage_triggers, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
};
#[derive(Default)]
struct Pick {
    source: Option<ObjectId>,
    legal: Vec<ObjectId>,
}
impl DecisionMaker for Pick {
    fn decide_objects(&mut self, _: &GameState, ctx: &SelectObjectsContext) -> Vec<ObjectId> {
        self.legal = ctx
            .candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .collect();
        let id = self.source.expect("unexpected source selection");
        assert!(self.legal.contains(&id), "source unavailable");
        vec![id]
    }
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        true
    }
}
fn play(g: &mut GameState, e: StackEntry, source: Option<ObjectId>) -> Vec<ObjectId> {
    let mut dm = Pick {
        source,
        ..Default::default()
    };
    // Quest for Pure Flame is already sacrificed as an activation cost.
    let action = g
        .object(e.object_id)
        .map(|o| o.name.to_string())
        .unwrap_or_else(|| format!("ability of departed {:?}", e.object_id));
    g.push_to_stack(e);
    resolve_stack_entry_with(g, &mut dm)
        .unwrap_or_else(|err| panic!("resolving {action}: {err:?}"))
        .expect_complete();
    dm.legal
}
fn spell(g: &mut GameState, d: &CardDefinition) -> StackEntry {
    StackEntry::new(g.create_object_from_definition(d, A, Zone::Stack), A)
}
fn ability(d: &CardDefinition, id: ObjectId, trig: bool) -> StackEntry {
    let effects = d
        .abilities
        .iter()
        .find_map(|a| match &a.kind {
            AbilityKind::Activated(x) if !trig => Some(x.effects.clone()),
            AbilityKind::Triggered(x) if trig => Some(x.effects.clone()),
            _ => None,
        })
        .unwrap();
    StackEntry::ability(id, A, effects)
}
fn name(n: &str, path: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":path,"faces":[n]})).remove(0)
}
fn body(g: &mut GameState, p: PlayerId, t: i32) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Durable")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, t))
        .build();
    g.create_object_from_definition(&d, p, Zone::Battlefield)
}
fn walker(g: &mut GameState, p: PlayerId, n: u32) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Walker")
        .card_types(vec![CardType::Planeswalker])
        .loyalty(n)
        .build();
    let id = g.create_object_from_definition(&d, p, Zone::Battlefield);
    assert_eq!(g.object(id).unwrap().loyalty(), Some(n));
    id
}
fn hit(g: &mut GameState, src: ObjectId, to: ChooseSpec, n: i32, unpreventable: bool) {
    let owner = g.current_controller(src).unwrap();
    let mut yes = Pick::default();
    DealDamageEffect::new(n, to)
        .with_unpreventable(unpreventable)
        .execute(
            g,
            &mut EffectContext::new_default(src, owner).with_decision_maker(&mut yes),
        )
        .unwrap();
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn adjust(g: &mut GameState, id: ObjectId, m: Modification) {
    let source = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(source, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn attack(t: &mut CombatState, id: ObjectId, p: PlayerId) {
    t.attackers.push(AttackerInfo {
        creature: id,
        target: AttackTarget::Player(p),
    });
}
fn circle(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let kind = c.name.split_once(": ").unwrap().1;
    let d = CardDefinitionBuilder::new(CardId::new(), "Harmless source").flash();
    let d = match kind {
        "Shadow" => d
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(1, 1))
            .shadow(),
        "Artifacts" => d.card_types(vec![CardType::Artifact]),
        "Lands" => d.card_types(vec![CardType::Land]),
        _ => {
            let color = match kind {
                "Black" => ManaSymbol::Black,
                "Blue" => ManaSymbol::Blue,
                "White" => ManaSymbol::White,
                "Green" => ManaSymbol::Green,
                "Red" => ManaSymbol::Red,
                _ => unreachable!(),
            };
            d.card_types(vec![CardType::Enchantment])
                .mana_cost(ManaCost::from_pips(vec![vec![color]]))
        }
    }
    .build();
    let chosen = g.create_object_from_definition(&d, B, Zone::Battlefield);
    let other = g.create_object_from_definition(&d, B, Zone::Battlefield);
    let referred = g.create_object_from_definition(&d, A, Zone::Graveyard);
    let unrelated = g.create_object_from_definition(&d, A, Zone::Graveyard);
    let regrowth =
        spell(&mut g, &name("Regrowth", "regrowth")).with_targets(vec![Target::Object(referred)]);
    g.push_to_stack(regrowth);
    let pending = if kind != "Lands" {
        let e = spell(&mut g, &d);
        let id = e.object_id;
        g.push_to_stack(e);
        Some(id)
    } else {
        None
    };
    let choices = play(&mut g, ability(&c.def, src, false), Some(chosen));
    assert!(choices.contains(&other));
    if kind != "Shadow" {
        assert!(choices.contains(&referred), "card referenced by Regrowth");
        assert!(!choices.contains(&unrelated));
        if let Some(pending) = pending {
            assert!(choices.contains(&pending), "permanent spell");
        }
    }
    let to = ChooseSpec::SpecificPlayer(A);
    hit(&mut g, other, to.clone(), 1, false);
    assert_eq!(life(&g, A), 19);
    hit(&mut g, chosen, to.clone(), 3, false);
    assert_eq!(life(&g, A), 19);
    hit(&mut g, chosen, to, 2, false);
    assert_eq!(life(&g, A), 17);
}
fn charge(g: &mut GameState, c: &Case) {
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    g.add_counters(id, CounterType::Quest, 4);
    let e = ability(&c.def, id, false);
    g.remove_counters(id, CounterType::Quest, 4, None, None)
        .unwrap();
    g.move_object_by_effect(id, Zone::Graveyard).unwrap();
    play(g, e, None);
}
fn quest(c: &Case) {
    if matches!(c.id, 51232 | 51238 | 51240) {
        for n in 0..=3 {
            let mut g = game();
            let before = body(&mut g, A, 40);
            for _ in 0..n {
                charge(&mut g, c);
            }
            let after = body(&mut g, A, 40);
            let foe = body(&mut g, B, 40);
            for src in [before, after] {
                hit(&mut g, src, ChooseSpec::SpecificObject(foe), 1, false);
            }
            assert_eq!(g.damage_on(foe), 2u32 << n);
            hit(&mut g, foe, ChooseSpec::SpecificObject(after), 1, false);
            assert_eq!(g.damage_on(after), 1);
            let mut t = CombatState::default();
            attack(&mut t, after, B);
            execute_combat_damage_step(&mut g, &t, false);
            assert_eq!(life(&g, B), 20 - (2 << n));
            ironsmith::turn::execute_cleanup_step(&mut g);
            hit(&mut g, before, ChooseSpec::SpecificPlayer(B), 1, false);
            assert_eq!(life(&g, B), 19 - (2 << n));
        }
        if c.id != 51232 {
            return;
        }
    }
    for mode in ["combat", "bolt", "pyromancer", "opponent"] {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let mut q = TriggerQueue::new();
        let dealer;
        let n = match mode {
            "combat" => {
                let src = creature(&mut g, "Attacker", 8, 9);
                dealer = src;
                let mut t = CombatState::default();
                attack(&mut t, src, B);
                let ev = execute_combat_damage_step(&mut g, &t, false);
                assert!(ev.iter().any(|e| e.source == src && e.amount == 8));
                queue_combat_damage_triggers(&mut g, &ev, &mut q);
                8
            }
            "bolt" => {
                let e = spell(&mut g, &name("Lightning Bolt", "lightning-bolt"));
                dealer = e.object_id;
                play(&mut g, e.with_targets(vec![Target::Player(B)]), None);
                3
            }
            "pyromancer" => {
                let d = name("Prodigal Pyromancer", "prodigal-pyromancer");
                let src = g.create_object_from_definition(&d, A, Zone::Battlefield);
                dealer = src;
                play(
                    &mut g,
                    ability(&d, src, false).with_targets(vec![Target::Player(B)]),
                    None,
                );
                1
            }
            _ => {
                let src = body(&mut g, B, 4);
                dealer = src;
                hit(&mut g, src, ChooseSpec::SpecificPlayer(B), 2, false);
                2
            }
        };
        assert_eq!(life(&g, B), 20 - n);
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        q.entries.retain(|x| x.source == id);
        let expected = usize::from(mode != "opponent");
        assert_eq!(q.entries.len(), expected, "{mode}");
        for entry in &q.entries {
            let event = entry
                .triggering_event
                .downcast::<ironsmith::events::DamageEvent>()
                .unwrap();
            assert_eq!(event.source, dealer);
            assert_eq!(event.is_combat, mode == "combat");
        }
        let mut yes = Pick::default();
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut yes).unwrap();
        if expected > 0 {
            resolve_stack_entry_with(&mut g, &mut yes)
                .unwrap()
                .expect_complete();
        }
        assert_eq!(g.counter_count(id, CounterType::Quest), expected as u32);
    }
}
fn prevent(c: &Case, k: &str) {
    let mut g = game();
    let ac = c.name == "Acolyte's Reward";
    let arch = c.name == "Vengeful Archon";
    let harm = c.name == "Harm's Way";
    let chooses = harm || c.name == "Refraction Trap";
    let src = body(&mut g, B, 12);
    let first = body(&mut g, A, 12);
    let second = body(&mut g, if k == "own" { A } else { B }, 12);
    let to = if ac {
        ChooseSpec::SpecificObject(first)
    } else {
        ChooseSpec::SpecificPlayer(A)
    };
    let result = |g: &GameState| {
        if ac {
            g.damage_on(first) as i32
        } else {
            20 - life(g, A)
        }
    };
    let player = arch || k == "timing";
    let sent = |g: &GameState| {
        if player {
            20 - life(g, B)
        } else {
            g.damage_on(second) as i32
        }
    };
    let mut e = if arch {
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        ability(&c.def, id, false)
    } else {
        spell(&mut g, &c.def)
    };
    let mut targets = vec![];
    if ac {
        targets.push(Target::Object(first));
    }
    targets.push(if player {
        Target::Player(B)
    } else {
        Target::Object(second)
    });
    if arch || c.name == "Divine Deflection" {
        e = e.with_x(3).with_activation_cost_has_x(arch);
    }
    let program = if arch {
        e.ability_effects.as_ref().unwrap()
    } else {
        c.def.spell_effect.as_ref().unwrap()
    };
    let req = extract_target_requirements_from_program_with_modes(
        &g,
        program,
        A,
        Some(e.object_id),
        None,
    );
    assert_eq!(req.len(), targets.len(), "announcement");
    if ac {
        // An any-target slot can also accept a creature. Identify the two
        // roles by whether the requirement permits targeting the opponent.
        let any: Vec<_> = req
            .iter()
            .enumerate()
            .filter_map(|(i, r)| r.legal_targets.contains(&Target::Player(B)).then_some(i))
            .collect();
        assert_eq!(
            any.len(),
            1,
            "expected creature and any-target requirements"
        );
        if any[0] == 0 {
            targets.swap(0, 1);
        }
    }
    e.target_assignments = build_target_assignments(&req, &targets, 0).unwrap();
    e.targets = targets;
    let devotion = if ac {
        let d = CardDefinitionBuilder::new(CardId::new(), "White devotion")
            .card_types(vec![CardType::Enchantment])
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::White]; 3]))
            .build();
        Some(g.create_object_from_definition(&d, A, Zone::Battlefield))
    } else {
        None
    };
    let source = chooses.then_some(src);
    let obscure = |g: &mut GameState| {
        if arch {
            g.create_object_from_definition(
                &name("Leyline of Sanctity", "leyline-of-sanctity"),
                B,
                Zone::Battlefield,
            );
            g.refresh_continuous_state().unwrap();
        } else {
            adjust(g, second, Modification::AddAbility(StaticAbility::shroud()));
        }
    };
    if k == "illegal" {
        for mask in if ac { 1..=3 } else { 2..=2 } {
            let mut h = g.clone();
            if mask & 1 != 0 {
                adjust(
                    &mut h,
                    first,
                    Modification::AddAbility(StaticAbility::shroud()),
                );
            }
            if mask & 2 != 0 {
                obscure(&mut h);
            }
            play(&mut h, e.clone(), source);
            hit(&mut h, src, to.clone(), 2, false);
            assert_eq!(
                result(&h),
                if ac && mask == 2 { 0 } else { 2 },
                "invalid target mask {mask}"
            );
            assert_eq!(sent(&h), 0);
        }
    }
    if k == "past" {
        hit(&mut g, src, to.clone(), 1, false);
    }
    let choices = play(&mut g, e, source);
    if chooses {
        assert!(choices.contains(&src));
    }
    if let Some(white) = devotion {
        g.move_object_by_effect(white, Zone::Graveyard).unwrap();
    }
    if k == "later" {
        if !arch {
            let mut gone = g.clone();
            gone.move_object_by_effect(second, Zone::Exile).unwrap();
            hit(&mut gone, src, to.clone(), 2, false);
            assert_eq!(result(&gone), if harm { 2 } else { 0 });
        }
        obscure(&mut g);
    }
    match k {
        "timing" => {
            let mut h = g.clone();
            hit(&mut h, src, to.clone(), 5, false);
            assert_eq!(result(&h), 2);
            assert_eq!(sent(&h), 3);
            assert!(h.stack.is_empty());
            // The rest of the damaging ability overwrites B's life total. A delayed
            // return hit would instead leave B at 16.
            play(
                &mut g,
                StackEntry::ability(
                    src,
                    B,
                    vec![Effect::deal_damage(5, to), Effect::set_life_total(19)],
                ),
                None,
            );
            assert_eq!(result(&g), 2);
            assert_eq!(life(&g, B), 19);
            assert!(g.stack.is_empty());
        }
        "multiple" => {
            let src2 = if harm { src } else { body(&mut g, B, 5) };
            hit(&mut g, src, to.clone(), 1, false);
            assert_eq!((result(&g), sent(&g)), (0, 1));
            hit(&mut g, src2, to, 4, false);
            assert_eq!((result(&g), sent(&g)), if harm { (3, 2) } else { (2, 3) });
        }
        "bypass" => {
            let mut h = g.clone();
            hit(&mut h, src, to.clone(), 3, true);
            assert_eq!((result(&h), sent(&h)), (3, 0));
            hit(&mut g, src, to, 3, false);
            assert_eq!((result(&g), sent(&g)), (0, 3));
        }
        "recipients" => {
            let pw = walker(&mut g, A, 4);
            let another = body(&mut g, B, 5);
            if chooses {
                hit(&mut g, another, to.clone(), 1, false);
                assert_eq!(result(&g), 1);
            }
            hit(&mut g, src, ChooseSpec::SpecificObject(first), 1, false);
            assert_eq!(g.damage_on(first), 0);
            hit(&mut g, src, ChooseSpec::SpecificObject(pw), 1, false);
            assert_eq!(g.counter_count(pw, CounterType::Loyalty), 4);
            hit(&mut g, src, to, 1, false);
            assert_eq!(result(&g), i32::from(chooses) + i32::from(harm));
            assert_eq!(sent(&g), if harm { 2 } else { 3 });
        }
        _ => {
            let start = i32::from(k == "past");
            assert_eq!(result(&g), start);
            hit(&mut g, src, to, 2, false);
            assert_eq!(result(&g), start);
            assert_eq!(sent(&g), 2);
        }
    }
}
fn passage(c: &Case) {
    let mut g = game();
    let src = body(&mut g, B, 6);
    let old = body(&mut g, A, 9);
    let pw = walker(&mut g, A, 5);
    hit(&mut g, src, ChooseSpec::SpecificObject(old), 2, false);
    hit(&mut g, src, ChooseSpec::SpecificPlayer(A), 2, false);
    let e = spell(&mut g, &c.def);
    play(&mut g, e, None);
    let new = body(&mut g, A, 9);
    for v in [old, new, pw] {
        hit(&mut g, src, ChooseSpec::SpecificObject(v), 3, false);
    }
    hit(&mut g, src, ChooseSpec::SpecificPlayer(A), 3, false);
    let mut t = CombatState::default();
    attack(&mut t, src, A);
    g.turn.active_player = B;
    execute_combat_damage_step(&mut g, &t, false);
    assert_eq!(life(&g, A), 18);
    assert_eq!(g.damage_on(old), 2);
    assert_eq!(g.damage_on(new), 0);
    assert_eq!(g.counter_count(pw, CounterType::Loyalty), 2);
}
fn frog(c: &Case) {
    for n in 0..=2 {
        let mut g = game();
        let mut t = CombatState::default();
        for _ in 0..n {
            let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            play(&mut g, ability(&c.def, id, true), None);
            attack(&mut t, id, B);
        }
        let src = creature(&mut g, "Late attacker", 5, 6);
        attack(&mut t, src, B);
        execute_combat_damage_step(&mut g, &t, false);
        assert_eq!(
            life(&g, B),
            match n {
                0 => 15,
                1 => 18,
                _ => 20,
            }
        );
    }
}
fn bypass(c: &Case) {
    for active in [false, true] {
        let mut g = game();
        let src = body(&mut g, A, 6);
        let foe = body(&mut g, B, 6);
        if active {
            let e = spell(&mut g, &c.def);
            play(&mut g, e, None);
        }
        let mut redirected = g.clone();
        let d = name("Harm's Way", "harm-s-way");
        let mut e = spell(&mut redirected, &d);
        let req = extract_target_requirements_from_program_with_modes(
            &redirected,
            d.spell_effect.as_ref().unwrap(),
            A,
            Some(e.object_id),
            None,
        );
        e.targets = vec![Target::Player(B)];
        e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
        play(&mut redirected, e, Some(foe));
        hit(
            &mut redirected,
            foe,
            ChooseSpec::SpecificPlayer(A),
            2,
            false,
        );
        assert_eq!((life(&redirected, A), life(&redirected, B)), (20, 18));
        let safe = name("Safe Passage", "safe-passage");
        let e = spell(&mut g, &safe);
        play(&mut g, e, None);
        hit(&mut g, src, ChooseSpec::SpecificPlayer(A), 2, false);
        hit(&mut g, foe, ChooseSpec::SpecificObject(src), 2, false);
        assert_eq!(life(&g, A), if active { 18 } else { 20 });
        assert_eq!(g.damage_on(src), if active { 2 } else { 0 });
    }
}
fn rith(c: &Case) {
    for (walker_case, keep) in match c.id {
        54309 => vec![(true, false)],
        54310 => vec![(false, false), (true, false)],
        54313 => vec![(false, false), (false, true)],
        _ => vec![(false, false)],
    } {
        for extra in [0, 1] {
            let mut g = game();
            let r = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            let v = if walker_case {
                walker(&mut g, B, 4)
            } else {
                body(&mut g, B, 4)
            };
            if keep {
                adjust(
                    &mut g,
                    v,
                    Modification::AddAbility(StaticAbility::indestructible()),
                );
            }
            let src = body(&mut g, if c.id == 54312 { B } else { A }, 7);
            let death = c.id == 54310;
            if death {
                adjust(
                    &mut g,
                    src,
                    Modification::AddAbility(StaticAbility::deathtouch()),
                );
            }
            let marked = if walker_case || death { 0 } else { 2 };
            if marked > 0 {
                hit(&mut g, r, ChooseSpec::SpecificObject(v), marked, false);
                assert_eq!(g.damage_on(v), 2);
            }
            let lethal = if death && !walker_case { 1 } else { 4 - marked };
            hit(
                &mut g,
                src,
                ChooseSpec::SpecificObject(v),
                lethal + extra,
                false,
            );
            ironsmith::rules::state_based::apply_state_based_actions_with(
                &mut g,
                &mut ironsmith::decision::SelectFirstDecisionMaker,
            )
            .unwrap();
            assert_eq!(g.battlefield.contains(&v), keep);
            if keep {
                adjust(&mut g, v, Modification::ChangeController(A));
                assert_eq!(g.current_controller(v), Some(A));
            }
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(Step::End);
            let mut q = TriggerQueue::new();
            generate_and_queue_step_triggers(&mut g, &mut q);
            assert_eq!(
                q.entries.iter().filter(|e| e.source == r).count(),
                extra as usize,
                "walker={walker_case}, retained={keep}"
            );
        }
    }
}
fn excess(c: &Case) {
    for extra in [0, 1] {
        let mut g = game();
        let inferno = c.name == "Unleash the Inferno";
        let fight = c.name == "The Last Agni Kai";
        let deathtouch = c.id == 67058;
        let amount = if inferno {
            7
        } else if deathtouch {
            1 + extra
        } else {
            4
        };
        let pw = c.id == 71453;
        let v = if pw {
            walker(&mut g, B, (amount - extra) as u32)
        } else {
            body(&mut g, B, if deathtouch { 7 } else { amount + 2 - extra })
        };
        if !pw && !deathtouch {
            g.mark_damage(v, 2);
        }
        let mut targets = vec![];
        if fight {
            let id = creature(&mut g, "Fighter", amount, 9);
            if deathtouch {
                adjust(
                    &mut g,
                    id,
                    Modification::AddAbility(StaticAbility::deathtouch()),
                );
            }
            targets.push(Target::Object(id));
        }
        if inferno {
            let d = CardDefinitionBuilder::new(CardId::new(), "Possible target")
                .card_types(vec![CardType::Artifact])
                .build();
            g.create_object_from_definition(&d, B, Zone::Battlefield);
        }
        targets.push(Target::Object(v));
        let mut e = spell(&mut g, &c.def);
        if !fight && !inferno {
            e.x_value = Some(2);
        }
        let req = extract_target_requirements_from_program_with_modes(
            &g,
            c.def.spell_effect.as_ref().unwrap(),
            A,
            Some(e.object_id),
            None,
        );
        e.target_assignments = build_target_assignments(&req, &targets, 0).unwrap();
        let src = e.object_id;
        let old = g.battlefield.clone();
        play(&mut g, e.with_targets(targets), None);
        if inferno {
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            assert_eq!(
                q.entries.iter().filter(|e| e.source == src).count(),
                extra as usize
            );
        } else if fight {
            assert_eq!(g.player(A).unwrap().mana_pool.red, extra as u64);
        } else {
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|id| !old.contains(id)
                        && g.current_has_subtype(**id, ironsmith::Subtype::Clue))
                    .count(),
                extra as usize
            );
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "circle" => circle(c),
        "quest" => quest(c),
        "frog" => frog(c),
        "safe" => passage(c),
        "unpreventable" => bypass(c),
        "excess" => excess(c),
        "rith" => rith(c),
        k => prevent(c, k),
    }
}
