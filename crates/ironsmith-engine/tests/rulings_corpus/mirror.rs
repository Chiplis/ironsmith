//! Check loss replacements at a single state-based checkpoint, then check again
//! to distinguish a past draw failure from a persistent poison or life condition.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo, ChooseSpec, CombatState, Effect, ObjectFilter,
    PlayerFilter, StackEntry, Step, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    game_loop::{
        execute_combat_damage_step, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    rules::state_based::apply_state_based_actions_with,
    triggers::Trigger,
};
fn sba(g: &mut GameState) {
    apply_state_based_actions_with(g, &mut First).unwrap();
}
fn alive(g: &GameState, p: PlayerId) -> bool {
    g.player(p).unwrap().is_in_game()
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn play(g: &mut GameState, e: StackEntry) {
    g.push_to_stack(e);
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn filler() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Reserve")
        .card_types(vec![CardType::Artifact])
        .build()
}
fn stock(g: &mut GameState, n: usize, z: Zone) {
    let d = filler();
    for _ in 0..n {
        g.create_object_from_definition(&d, A, z);
    }
}
fn act(g: &mut GameState, p: PlayerId, effects: Vec<Effect>) {
    let id = g.create_object_from_definition(&filler(), p, Zone::Exile);
    play(g, StackEntry::ability(id, p, effects));
}
fn named(g: &mut GameState, name: &str, route: &str, p: PlayerId, z: Zone) -> ObjectId {
    let d = super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0);
    g.create_object_from_definition(&d, p, z)
}
fn permanent(g: &mut GameState, c: &Case) -> ObjectId {
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    if matches!(
        c.name.as_str(),
        "Gideon of the Trials" | "Serra the Benevolent" | "Jace, Wielder of Mysteries"
    ) && g.counter_count(id, CounterType::Loyalty) == 0
    {
        g.add_counters(id, CounterType::Loyalty, 6);
    }
    id
}
fn cast(g: &mut GameState, c: &Case) {
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    play(g, StackEntry::new(id, A));
}
fn setup(g: &mut GameState, c: &Case) {
    match c.name.as_str() {
        "Angel's Grace" => cast(g, c),
        "Courageous Resolve" => {
            g.write_life_total(A, 5);
            stock(g, 1, Zone::Library);
            cast(g, c);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        "Cloudsteel Kirin" => {
            let host = creature(g, "Bearer", 2, 4);
            let id = permanent(g, c);
            assert!(g.attach_object_to_target(id, AttachmentTarget::Object(host)));
        }
        "Gideon of the Trials"
        | "Serra the Benevolent"
        | "Angel of Grace"
        | "Archon of Coronation" => {
            let id = permanent(g, c);
            let emblem = matches!(
                c.name.as_str(),
                "Gideon of the Trials" | "Serra the Benevolent"
            );
            if c.name == "Serra the Benevolent" {
                creature(g, "Serra witness", 1, 1);
            }
            let effects = c
                .def
                .abilities
                .iter()
                .filter_map(|a| match &a.kind {
                    AbilityKind::Activated(x) if emblem => Some(x.effects.clone()),
                    AbilityKind::Triggered(x) if !emblem => Some(x.effects.clone()),
                    _ => None,
                })
                .last()
                .unwrap();
            play(g, StackEntry::ability(id, A, effects));
        }
        _ => {
            permanent(g, c);
        }
    }
    g.refresh_continuous_state().unwrap();
}
fn poison(g: &mut GameState, p: PlayerId) {
    g.add_player_counters_with_source(p, CounterType::Poison, 10, None, None)
        .unwrap();
    assert_eq!(g.player(p).unwrap().poison_counters, 10);
}
fn locks(c: &Case, k: &str) {
    let mut g = game();
    let (p, opp) = if c.name == "Abyssal Persecutor" {
        (B, A)
    } else {
        (A, B)
    };
    assert!(g.can_lose_game(p) && g.can_win_game(opp));
    setup(&mut g, c);
    if k == "draw" {
        act(&mut g, A, vec![Effect::draw_the_game()]);
        for pl in [A, B] {
            let x = g.player(pl).unwrap();
            assert!(x.has_left_game && !x.has_lost && !x.has_won);
        }
        return;
    }
    if c.name != "Lich's Mirror" {
        assert!(!g.can_lose_game(p));
        assert!(!g.can_win_game(opp));
    }
    match k {
        "concede" => {
            assert!(g.concede_game(p).unwrap());
            assert!(g.player(p).unwrap().has_lost);
        }
        "emblem" => {
            let id = g.battlefield[0];
            g.move_object_by_effect(id, Zone::Exile).unwrap();
            g.refresh_continuous_state().unwrap();
            assert!(g.can_lose_game(A) && g.can_win_game(B));
            permanent(&mut g, c);
            g.refresh_continuous_state().unwrap();
            assert!(!g.can_lose_game(A) && !g.can_win_game(B));
        }
        "lock" => {
            for cause in ["life", "draw", "poison", "loss", "win"] {
                let mut h = g.clone();
                match cause {
                    "life" => {
                        h.write_life_total(p, 0);
                    }
                    "draw" => {
                        assert!(h.player(p).unwrap().library.is_empty());
                        act(&mut h, p, vec![Effect::draw(1)]);
                    }
                    "poison" => poison(&mut h, p),
                    "loss" => act(&mut h, p, vec![Effect::lose_the_game()]),
                    _ => act(&mut h, opp, vec![Effect::win_the_game()]),
                }
                sba(&mut h);
                assert!(alive(&h, p) && alive(&h, opp), "game ended on {cause}");
            }
        }
        _ => unreachable!(),
    }
}
fn low(c: &Case) {
    let mut g = game();
    let id = permanent(&mut g, c);
    let p = if c.name == "Abyssal Persecutor" { B } else { A };
    act(&mut g, p, vec![Effect::lose_life(21)]);
    assert_eq!(life(&g, p), -1);
    sba(&mut g);
    assert!(alive(&g, p));
    if p == A {
        assert!(g.pay_life(A, 0).unwrap());
        assert!(!g.can_pay_life(A, 1));
        act(&mut g, p, vec![Effect::lose_life(2)]);
        assert_eq!(life(&g, p), -3);
        if c.name.starts_with("Georgiou") {
            act(
                &mut g,
                p,
                vec![Effect::deal_damage(2, ChooseSpec::SpecificPlayer(A))],
            );
            assert_eq!(life(&g, A), -5);
        }
        for draw in [false, true] {
            let mut h = g.clone();
            if draw {
                act(&mut h, A, vec![Effect::draw(1)]);
            } else {
                poison(&mut h, A);
            }
            sba(&mut h);
            assert!(h.player(A).unwrap().has_lost);
        }
    }
    g.move_object_by_effect(id, Zone::Exile).unwrap();
    sba(&mut g);
    assert!(g.player(p).unwrap().has_lost);
}
fn payment(c: &Case) {
    let mut g = game();
    setup(&mut g, c);
    g.write_life_total(A, 3);
    assert!(!g.can_pay_life(A, 4));
    assert!(g.can_pay_life(A, 3));
    act(&mut g, A, vec![Effect::lose_life(4)]);
    assert_eq!(life(&g, A), -1);
    sba(&mut g);
    let safe = matches!(c.name.as_str(), "Angel's Grace" | "Herald of Eternal Dawn");
    assert_eq!(alive(&g, A), safe);
    if c.name == "Fortune Thief" {
        let mut h = game();
        setup(&mut h, c);
        act(&mut h, A, vec![Effect::lose_the_game()]);
        assert!(h.player(A).unwrap().has_lost);
    }
}
fn commander(c: &Case) {
    let mut g = game();
    g.turn.active_player = B;
    setup(&mut g, c);
    let base = match c.name.as_str() {
        "Elderscale Wurm" => 7,
        "Courageous Resolve" => 5,
        _ => 1,
    };
    g.write_life_total(A, base);
    let d = CardDefinitionBuilder::new(CardId::new(), "Commander")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(8, 8))
        .lifelink()
        .build();
    let attacker = g.create_object_from_definition(&d, B, Zone::Battlefield);
    g.set_commander_damage_loss_enabled(true);
    g.set_as_commander(attacker, B);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    g.remove_summoning_sickness(attacker);
    let mut t = CombatState::default();
    t.attackers.push(AttackerInfo {
        creature: attacker,
        target: AttackTarget::Player(A),
    });
    execute_combat_damage_step(&mut g, &t, false);
    assert_eq!(life(&g, B), 28);
    assert_eq!(life(&g, A), base);
    assert_eq!(g.player(A).unwrap().commander_damage_from(attacker), 8);
}
fn empty(c: &Case) {
    for blocked in [false, true] {
        let mut g = game();
        permanent(&mut g, c);
        if blocked {
            named(
                &mut g,
                "Platinum Angel",
                "platinum-angel",
                B,
                Zone::Battlefield,
            );
        }
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.can_win_game(A), !blocked);
        act(&mut g, A, vec![Effect::draw(1)]);
        sba(&mut g);
        assert!(!g.player(A).unwrap().has_lost);
        assert_eq!(g.player(B).unwrap().has_lost, !blocked);
    }
}
fn replacement(c: &Case, k: &str) {
    let mut g = game();
    let id = permanent(&mut g, c);
    let mirror = c.name == "Lich's Mirror";
    let throne = c.name == "The Golden Throne";
    let goal = if throne { 1 } else { 20 };
    if mirror {
        stock(&mut g, 8, Zone::Hand);
    }
    match k {
        "victory" => {
            g.refresh_continuous_state().unwrap();
            assert!(g.can_win_game(B));
            if c.name == "Lich's Mastery" {
                assert!(!g.can_lose_game(A));
            }
            act(&mut g, B, vec![Effect::win_the_game()]);
            assert!(g.player(A).unwrap().has_lost);
        }
        "mastery" => {
            act(&mut g, A, vec![Effect::gain_life(4)]);
            assert_eq!(life(&g, A), 24);
            act(&mut g, A, vec![Effect::lose_life(26)]);
            sba(&mut g);
            assert_eq!(life(&g, A), -2);
            assert!(alive(&g, A));
        }
        "blocked" => {
            let angel = named(
                &mut g,
                "Platinum Angel",
                "platinum-angel",
                A,
                Zone::Battlefield,
            );
            g.write_life_total(A, 0);
            sba(&mut g);
            assert!(alive(&g, A) && g.battlefield.contains(&id));
            assert_eq!(life(&g, A), 0);
            g.move_object_by_effect(angel, Zone::Exile).unwrap();
            sba(&mut g);
            assert_eq!(life(&g, A), goal);
            assert!(!g.battlefield.contains(&id));
        }
        "reset" => {
            for start in [-4, if throne { 20 } else { 40 }] {
                let mut h = g.clone();
                h.write_life_total(A, start);
                if start < 0 {
                    sba(&mut h);
                } else {
                    act(&mut h, A, vec![Effect::lose_the_game()]);
                }
                assert_eq!(life(&h, A), goal);
                assert!(alive(&h, A));
                let history = &h.turn_store.turn_history;
                assert_eq!(
                    history.total_life_gained_for_players(&[A]),
                    (goal - start).max(0) as u32
                );
                assert_eq!(
                    history.total_life_lost_for_players(&[A]),
                    (start - goal).max(0) as u32
                );
            }
            if throne {
                named(
                    &mut g,
                    "Sulfuric Vortex",
                    "sulfuric-vortex",
                    B,
                    Zone::Battlefield,
                );
                g.write_life_total(A, 0);
                sba(&mut g);
                assert_eq!(life(&g, A), 0);
                sba(&mut g);
                assert!(g.player(A).unwrap().has_lost);
            }
        }
        "retry" => {
            for draw in [true, false] {
                let mut h = g.clone();
                let stable = h.object(id).unwrap().stable_id;
                if draw {
                    act(&mut h, A, vec![Effect::draw(1)]);
                } else {
                    poison(&mut h, A);
                }
                sba(&mut h);
                assert!(alive(&h, A));
                assert_eq!(life(&h, A), goal);
                let new = h.find_object_by_stable_id(stable).unwrap();
                assert_eq!(h.object(new).unwrap().zone, Zone::Exile);
                sba(&mut h);
                if draw {
                    assert!(alive(&h, A));
                    act(&mut h, A, vec![Effect::draw(1)]);
                    sba(&mut h);
                }
                assert!(h.player(A).unwrap().has_lost);
            }
        }
        "twice" => {
            let second = permanent(&mut g, c);
            for remain in [1, 0] {
                g.write_life_total(A, -1);
                sba(&mut g);
                assert_eq!(life(&g, A), 20);
                assert_eq!(
                    [id, second]
                        .iter()
                        .filter(|i| g.battlefield.contains(i))
                        .count(),
                    remain
                );
            }
            g.write_life_total(A, -1);
            sba(&mut g);
            assert!(g.player(A).unwrap().has_lost);
        }
        "destroy" => {
            let src = g.create_object_from_definition(&filler(), B, Zone::Exile);
            play(
                &mut g,
                StackEntry::ability(
                    src,
                    B,
                    vec![
                        Effect::deal_damage(21, ChooseSpec::SpecificPlayer(A)),
                        Effect::destroy(ChooseSpec::SpecificObject(id)),
                    ],
                ),
            );
            assert!(!g.battlefield.contains(&id));
            assert_eq!(life(&g, A), -1);
            sba(&mut g);
            assert!(g.player(A).unwrap().has_lost);
        }
        _ => unreachable!(),
    }
}
fn borrow(g: &mut GameState, id: ObjectId, p: PlayerId) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(
            src,
            p,
            EffectTarget::Specific(id),
            Modification::ChangeController(p),
        )
        .until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
    assert_eq!(g.current_controller(id), Some(p));
}
fn mirror(c: &Case) {
    let reasons: &[&str] = if c.id == 38657 {
        &["life", "draw", "poison", "ability"]
    } else {
        &["life"]
    };
    for &reason in reasons {
        let mut g = game();
        let m = permanent(&mut g, c);
        stock(&mut g, 6, Zone::Hand);
        let mut expected = 7;
        let mut keep = None;
        let mut token = None;
        let mut owned = m;
        match c.id {
            38648 => {
                g.write_life_total(A, 2);
                let bolt = named(&mut g, "Lightning Bolt", "lightning-bolt", A, Zone::Stack);
                let stable = g.object(bolt).unwrap().stable_id;
                play(
                    &mut g,
                    StackEntry::new(bolt, A).with_targets(vec![Target::Player(A)]),
                );
                assert_eq!(life(&g, A), -1);
                owned = g.find_object_by_stable_id(stable).unwrap();
                assert_eq!(g.object(owned).unwrap().zone, Zone::Graveyard);
                expected += 1;
            }
            38649 => {
                let mut ctrl = game();
                for p in [A, B] {
                    ctrl.write_life_total(p, 0);
                }
                sba(&mut ctrl);
                assert!(ctrl.player(A).unwrap().has_lost && ctrl.player(B).unwrap().has_lost);
                g.write_life_total(B, 0);
                g.write_life_total(A, 0);
            }
            38653 => {
                g.write_life_total(A, 1);
                stock(&mut g, 1, Zone::Library);
                let whisper = named(&mut g, "Night's Whisper", "night-s-whisper", A, Zone::Stack);
                play(&mut g, StackEntry::new(whisper, A));
                expected += 2;
                assert_eq!(life(&g, A), -1);
                assert_eq!(g.player(A).unwrap().hand.len(), 7);
            }
            38654 => {
                let b = g.create_object_from_definition(&filler(), B, Zone::Battlefield);
                borrow(&mut g, b, A);
                let exile = g.create_object_from_definition(&filler(), A, Zone::Exile);
                let bolt = named(&mut g, "Lightning Bolt", "lightning-bolt", A, Zone::Stack);
                g.push_to_stack(StackEntry::new(bolt, A).with_targets(vec![Target::Player(B)]));
                keep = Some((b, exile, bolt));
                g.write_life_total(A, 0);
            }
            38658 => {
                owned = creature(&mut g, "Owned elsewhere", 1, 1);
                borrow(&mut g, owned, B);
                expected += 1;
                g.write_life_total(A, 0);
            }
            38659 => {
                let t = g.create_token_object_from_definition(&filler(), A, Zone::Battlefield);
                token = Some(g.object(t).unwrap().stable_id);
                g.write_life_total(A, 0);
            }
            _ => {}
        }
        let stable = g.object(owned).unwrap().stable_id;
        if matches!(c.id, 38644 | 38657) {
            match reason {
                "ability" => act(&mut g, A, vec![Effect::lose_the_game()]),
                "draw" => act(&mut g, A, vec![Effect::draw(1)]),
                "poison" => poison(&mut g, A),
                _ => {
                    g.write_life_total(A, 0);
                }
            }
        }
        if reason != "ability" {
            sba(&mut g);
        }
        assert!(alive(&g, A));
        assert!(!g.battlefield.contains(&m));
        assert_eq!(life(&g, A), 20);
        if let Some(token_id) = token {
            // The first SBA pass replaced the loss. The token changed zones
            // but wasn't drawn and ceases to exist only on the next pass.
            let moved = g.find_object_by_stable_id(token_id).unwrap();
            assert!(g.player(A).unwrap().library.contains(&moved));
            assert_eq!(g.player(A).unwrap().hand.len(), 7);
            sba(&mut g);
            assert!(g.find_object_by_stable_id(token_id).is_none());
        }
        let p = g.player(A).unwrap();
        assert_eq!(p.hand.len(), 7);
        assert_eq!(p.library.len() + p.hand.len(), expected);
        assert!(p.graveyard.is_empty());
        let after = g.find_object_by_stable_id(stable).unwrap();
        assert!(p.hand.contains(&after) || p.library.contains(&after));
        assert_eq!(g.turn.turn_number, 2);
        if let Some((b, x, bolt)) = keep {
            assert!(g.battlefield.contains(&b));
            assert_eq!(g.current_controller(b), Some(A));
            assert_eq!(g.object(x).unwrap().zone, Zone::Exile);
            assert_eq!(g.stack.last().unwrap().object_id, bolt);
            resolve_stack_entry_with(&mut g, &mut First)
                .unwrap()
                .expect_complete();
            assert_eq!(life(&g, B), 17);
        }
        if c.id == 38649 {
            assert!(g.player(B).unwrap().has_lost);
        }
        sba(&mut g);
        if let Some(t) = token {
            assert!(g.find_object_by_stable_id(t).is_none());
        }
        assert_eq!(alive(&g, A), reason != "poison");
    }
}
fn courageous(c: &Case, k: &str) {
    for active in [false, true] {
        let mut g = game();
        // Cross the threshold in response to the spell before resolving it.
        g.write_life_total(A, if active { 6 } else { 5 });
        stock(&mut g, 3, Zone::Library);
        let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let mut e = StackEntry::new(id, A);
        if k == "target" && !active {
            let v = creature(&mut g, "Gone", 1, 1);
            e = e.with_targets(vec![Target::Object(v)]);
            g.move_object_by_effect(v, Zone::Exile).unwrap();
        }
        let start = if active || k == "target" { 5 } else { 6 };
        g.write_life_total(A, start);
        play(&mut g, e);
        g.refresh_continuous_state().unwrap();
        let hand = usize::from(k != "target" || active);
        assert_eq!(g.player(A).unwrap().hand.len(), hand);
        assert_eq!(g.can_lose_game(A), !active);
        assert_eq!(g.can_win_game(B), !active);
        match k {
            "threshold" => {
                act(&mut g, A, vec![Effect::gain_life(4), Effect::lose_life(3)]);
                assert_eq!(life(&g, A), if active { 9 } else { 7 });
                assert_eq!(g.can_lose_game(A), !active);
                assert_eq!(g.can_win_game(B), !active);
                ironsmith::turn::execute_cleanup_step(&mut g);
                g.refresh_continuous_state().unwrap();
                assert!(g.can_lose_game(A) && g.can_win_game(B) && g.can_lose_life(A));
            }
            "target" | "resolve" => {
                act(&mut g, A, vec![Effect::lose_life(2), Effect::draw(1)]);
                assert_eq!(life(&g, A), if active { start } else { start - 2 });
                assert_eq!(g.player(A).unwrap().hand.len(), hand + 1);
            }
            "remedy" => {
                named(
                    &mut g,
                    "Tainted Remedy",
                    "tainted-remedy",
                    B,
                    Zone::Battlefield,
                );
                act(&mut g, A, vec![Effect::gain_life(2)]);
                assert_eq!(life(&g, A), if active { start } else { start - 2 });
            }
            "set" => {
                act(&mut g, A, vec![Effect::set_life_total(3)]);
                assert_eq!(life(&g, A), if active { start } else { 3 });
                act(&mut g, A, vec![Effect::set_life_total(9)]);
                assert_eq!(life(&g, A), 9);
            }
            "exchange" => {
                g.write_life_total(B, 3);
                act(
                    &mut g,
                    A,
                    vec![Effect::exchange_life_totals(
                        PlayerFilter::Specific(A),
                        PlayerFilter::Specific(B),
                    )],
                );
                assert_eq!(
                    (life(&g, A), life(&g, B)),
                    if active { (start, 3) } else { (3, start) }
                );
            }
            "pay" | "damage" => {
                assert!(g.pay_life(A, 0).unwrap());
                assert_eq!(g.can_pay_life(A, 1), !active);
                let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
                    .card_types(vec![CardType::Enchantment])
                    .with_trigger(
                        Trigger::deals_damage_to_player(
                            ObjectFilter::creature(),
                            PlayerFilter::Specific(A),
                        ),
                        vec![Effect::gain_life(1)],
                    )
                    .build();
                let witness = g.create_object_from_definition(&d, B, Zone::Battlefield);
                for infect in [false, true] {
                    let mut h = g.clone();
                    let d = CardDefinitionBuilder::new(CardId::new(), "Source")
                        .card_types(vec![CardType::Creature])
                        .power_toughness(PowerToughness::fixed(3, 3))
                        .lifelink();
                    let d = if infect { d.infect() } else { d }.build();
                    let src = h.create_object_from_definition(&d, B, Zone::Battlefield);
                    play(
                        &mut h,
                        StackEntry::ability(
                            src,
                            B,
                            vec![Effect::deal_damage(3, ChooseSpec::SpecificPlayer(A))],
                        ),
                    );
                    let mut q = TriggerQueue::new();
                    try_drain_pending_trigger_events(&mut h, &mut q).unwrap();
                    assert_eq!(q.entries.iter().filter(|e| e.source == witness).count(), 1);
                    assert_eq!(life(&h, B), 23);
                    assert_eq!(
                        life(&h, A),
                        if active || infect { start } else { start - 3 }
                    );
                    assert_eq!(
                        h.player(A).unwrap().poison_counters,
                        if infect { 3 } else { 0 }
                    );
                }
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    let k = c.scenario.as_str();
    match k {
        "lock" | "draw" | "concede" | "emblem" => locks(c, k),
        "unlife" => low(c),
        "payment" => payment(c),
        "commander" => commander(c),
        "empty" => empty(c),
        "victory" | "mastery" | "blocked" | "reset" | "retry" | "twice" | "destroy" => {
            replacement(c, k)
        }
        "mirror" => mirror(c),
        "threshold" | "target" | "resolve" | "exchange" | "damage" | "pay" | "set" | "remedy" => {
            courageous(c, k)
        }
        _ => panic!("unknown loss scenario"),
    }
}
