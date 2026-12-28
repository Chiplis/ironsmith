//! Use separate gain and loss events so net totals cannot stand in for history.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo, CastingMethod, ChooseSpec, CombatState, DecisionMaker,
    Effect, LegalAction, ManaSymbol, StackEntry, StaticAbility, Step, Subtype, Target,
    TriggerQueue, Until,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::BooleanContext,
    game_loop::{
        build_target_assignments, execute_combat_damage_step,
        extract_target_requirements_from_program_with_modes, generate_and_queue_step_triggers,
        put_triggers_on_stack_with_dm, queue_combat_damage_triggers, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    rules::state_based::apply_state_based_actions_with,
    triggers::Trigger,
};
struct Answer(bool);
impl DecisionMaker for Answer {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        self.0
    }
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn yes(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Answer(true))
        .unwrap()
        .expect_complete();
}
fn play(g: &mut GameState, e: StackEntry) {
    g.push_to_stack(e);
    resolve(g);
}
fn plain() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Test vampire")
        .card_types(vec![CardType::Creature])
        .subtypes(vec![Subtype::Vampire])
        .power_toughness(PowerToughness::fixed(2, 6))
        .build()
}
fn named(n: &str, r: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":r,"faces":[n]})).remove(0)
}
fn put(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(d, p, Zone::Battlefield)
}
fn act(g: &mut GameState, p: PlayerId, effects: Vec<Effect>) {
    let src = g.create_object_from_definition(&plain(), p, Zone::Exile);
    play(g, StackEntry::ability(src, p, effects));
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn history(g: &mut GameState, p: PlayerId, gain: i32, loss: i32) {
    let before = life(g, p);
    if gain > 0 {
        act(g, p, vec![Effect::gain_life(gain)]);
    }
    if loss > 0 {
        act(g, p, vec![Effect::lose_life(loss)]);
    }
    assert_eq!(life(g, p), before + gain - loss);
}
fn deck(g: &mut GameState, p: PlayerId, n: usize) {
    let d = plain();
    for _ in 0..n {
        g.create_object_from_definition(&d, p, Zone::Library);
    }
}
fn spell(g: &mut GameState, d: &CardDefinition) -> StackEntry {
    StackEntry::new(g.create_object_from_definition(d, A, Zone::Stack), A)
}
fn enter(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let e = spell(g, d);
    let stable = g.object(e.object_id).unwrap().stable_id;
    play(g, e);
    let id = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.battlefield.contains(&id));
    id
}
fn ability(d: &CardDefinition, id: ObjectId, activated: bool, last: bool) -> StackEntry {
    let choices = d
        .abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Activated(z) if activated && !z.is_mana_ability() => {
                Some(z.effects.clone())
            }
            AbilityKind::Triggered(z) if !activated => Some(z.effects.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    StackEntry::ability(
        id,
        A,
        if last {
            choices.last().unwrap()
        } else {
            choices.first().unwrap()
        }
        .clone(),
    )
}
fn drain(g: &mut GameState, id: ObjectId) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|x| x.source == id);
    q
}
fn end(g: &mut GameState, id: ObjectId) -> TriggerQueue {
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::End);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    q.entries.retain(|e| e.source == id);
    q
}
fn stack(g: &mut GameState, q: &mut TriggerQueue) {
    put_triggers_on_stack_with_dm(g, q, &mut First).unwrap();
}
fn history_end(c: &Case, k: &str) {
    let trials = match k {
        "both" => vec![
            (0, 0, 0),
            (2, 0, 1),
            (0, 2, i32::from(c.id != 39937)),
            (2, 2, if c.id == 39937 { 2 } else { 1 }),
        ],
        "loss" => {
            let n = match c.id {
                7198 => 2,
                37211 | 76280 => 4,
                _ => 1,
            };
            vec![
                (n + 2, n - 1, i32::from(c.id == 39918)),
                (n + 2, n, i32::from(c.id != 39918)),
            ]
        }
        _ => {
            let n = k.strip_prefix("gain").unwrap().parse::<i32>().unwrap();
            vec![(n - 1, n + 1, 0), (n, n + 1, 1)]
        }
    };
    for (gain, loss, expected) in trials {
        let mut g = game();
        if c.id == 39918 {
            g.turn.active_player = B;
        }
        let p = if k == "loss" && c.id != 39918 { B } else { A };
        history(&mut g, p, gain, loss);
        if matches!(c.id, 37211 | 76280) {
            history(&mut g, A, gain, loss);
        }
        g.create_object_from_definition(&plain(), A, Zone::Graveyard);
        let zone = if c.id == 59295 {
            Zone::Graveyard
        } else {
            Zone::Battlefield
        };
        let id = g.create_object_from_definition(&c.def, A, zone);
        let mut q = end(&mut g, id);
        assert_eq!(
            q.entries.len(),
            expected as usize,
            "gain {gain} loss {loss}"
        );
        if c.id == 46169 && expected == 1 {
            let old = g.battlefield.clone();
            stack(&mut g, &mut q);
            resolve(&mut g);
            assert!(
                g.battlefield
                    .iter()
                    .any(|x| !old.contains(x) && g.current_has_subtype(*x, Subtype::Angel))
            );
        }
        if expected == 0 {
            history(&mut g, p, 5, 5);
            assert!(
                drain(&mut g, id).entries.is_empty(),
                "late change retriggered end step"
            );
        }
    }
}
fn late(c: &Case) {
    for active in [false, true] {
        let mut g = game();
        let other = matches!(c.id, 39841 | 39844);
        if other {
            g.turn.active_player = B;
        }
        let p = g.turn.active_player;
        deck(&mut g, p, 3);
        let id = put(&mut g, &c.def, A);
        let mut q = end(&mut g, id);
        assert_eq!(q.entries.len(), 1);
        stack(&mut g, &mut q);
        if other {
            history(&mut g, if active { B } else { A }, 4, 2);
        } else {
            history(&mut g, A, if active { 3 } else { 0 }, 4);
        }
        yes(&mut g);
        if c.id == 69349 {
            assert_eq!(g.battlefield.contains(&id), active);
        } else {
            assert_eq!(g.player(p).unwrap().hand.len(), usize::from(active));
        }
    }
}
fn entries(c: &Case) {
    for active in [false, true] {
        let mut g = game();
        let gain = matches!(c.id, 13589 | 73868);
        if gain {
            history(&mut g, A, if active { 5 } else { 0 }, 6);
        } else {
            history(&mut g, B, 2, i32::from(active));
        }
        let old = put(&mut g, &plain(), A);
        g.create_object_from_definition(&plain(), A, Zone::Graveyard);
        let id = enter(&mut g, &c.def);
        let mut q = drain(&mut g, id);
        let n = u32::from(active);
        let plus = CounterType::PlusOnePlusOne;
        match c.id {
            11452 | 25132 | 43759 => assert_eq!(g.counter_count(id, plus), n),
            73868 => assert_eq!(g.counter_count(id, plus), 5 * n),
            26354 | 72087 => {
                if c.id == 72087 {
                    assert_eq!(q.entries.len(), n as usize);
                    if active {
                        stack(&mut g, &mut q);
                        resolve(&mut g);
                    }
                    assert_eq!(g.counter_count(old, plus), n);
                }
                let fresh = enter(&mut g, &plain());
                assert_eq!(g.counter_count(fresh, plus), n);
            }
            _ => {
                assert_eq!(q.entries.len(), n as usize);
                if active && matches!(c.id, 22679 | 24121) {
                    stack(&mut g, &mut q);
                    resolve(&mut g);
                    let m = &g.player(A).unwrap().mana_pool;
                    assert_eq!(
                        (m.black, m.red),
                        if c.id == 22679 { (0, 3) } else { (1, 1) }
                    );
                }
            }
        }
    }
}
fn scale(c: &Case) {
    for gained in [0, 5] {
        let mut g = game();
        history(&mut g, A, gained, 8);
        let t = creature(&mut g, "Subject", 12, 14);
        let before = g.battlefield.clone();
        let mut e = match c.id {
            7421 => {
                let id = put(&mut g, &c.def, A);
                ability(&c.def, id, false, true)
            }
            48573 => {
                let id = put(&mut g, &c.def, A);
                let effects = c
                    .def
                    .abilities
                    .iter()
                    .filter_map(|a| {
                        if let AbilityKind::Activated(x) = &a.kind {
                            Some(x.effects.clone())
                        } else {
                            None
                        }
                    })
                    .nth(1)
                    .unwrap();
                StackEntry::ability(id, A, effects)
            }
            _ => spell(&mut g, &c.def),
        };
        if matches!(c.id, 24899 | 45287) {
            e.targets.push(Target::Object(t));
        }
        if c.id == 48573 {
            deck(&mut g, B, 8);
        }
        play(&mut g, e);
        match c.id {
            26312 => assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|id| !before.contains(id))
                    .count(),
                gained as usize
            ),
            48573 => assert_eq!(g.player(B).unwrap().graveyard.len(), gained as usize),
            _ => {
                let total = gained + if c.id == 45287 { 1 } else { 2 };
                let delta = if matches!(c.id, 45287 | 21413) {
                    -total
                } else {
                    total
                };
                assert_eq!(g.current_power(t), Some(12 + delta));
                assert_eq!(g.current_toughness(t), Some(14 + delta));
            }
        }
    }
}
fn continuous(c: &Case) {
    let mut g = game();
    let id = put(&mut g, &c.def, A);
    let base = g.current_power(id).unwrap();
    for n in [0, 4] {
        history(&mut g, A, 6, n);
        if c.id == 28753 {
            assert_eq!(g.current_power(id), Some(base + n));
        } else {
            for ab in [StaticAbility::flying(), StaticAbility::vigilance()] {
                assert_eq!(g.object_has_ability(id, &ab), n > 0);
            }
        }
    }
}
fn witness(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Enchantment])
        .with_trigger(Trigger::you_gain_life(), vec![Effect::draw(1)])
        .build();
    put(g, &d, p)
}
fn totals(c: &Case) {
    let mut g = game();
    history(&mut g, B, 6, 4);
    history(&mut g, A, 3, 2);
    let id = put(&mut g, &c.def, A);
    if c.scenario == "sigil" {
        let w = witness(&mut g, A);
        let e = ability(&c.def, id, true, false);
        g.move_object_by_effect(id, Zone::Graveyard).unwrap();
        g.push_to_stack(e);
        act(&mut g, B, vec![Effect::pay_life(3)]);
        act(
            &mut g,
            B,
            vec![Effect::deal_damage(1, ChooseSpec::SpecificPlayer(A))],
        );
        assert_eq!(life(&g, A), 20);
        resolve(&mut g);
        assert_eq!(life(&g, A), 30);
        assert_eq!(drain(&mut g, w).entries.len(), 1);
    } else {
        let mut ids = vec![id];
        if c.id == 76040 {
            ids.push(put(&mut g, &c.def, A));
        }
        let mut q = TriggerQueue::new();
        g.turn.phase = Phase::Ending;
        g.turn.step = Some(Step::End);
        generate_and_queue_step_triggers(&mut g, &mut q);
        q.entries.retain(|e| ids.contains(&e.source));
        assert_eq!(q.entries.len(), ids.len());
        stack(&mut g, &mut q);
        act(&mut g, B, vec![Effect::pay_life(1)]);
        assert_eq!(life(&g, B), 21);
        resolve(&mut g);
        assert_eq!(life(&g, B), 16);
        if ids.len() == 2 {
            resolve(&mut g);
            assert_eq!(life(&g, B), 6);
        }
        let last = life(&g, B);
        act(&mut g, B, vec![Effect::lose_life(2)]);
        assert_eq!(life(&g, B), last - 2);
        assert!(drain(&mut g, id).entries.is_empty());
        assert_eq!(life(&g, A), 21);
    }
}
fn prohibit(c: &Case, k: &str) {
    for active in [false, true] {
        let mut g = game();
        deck(&mut g, B, 6);
        let w = witness(&mut g, B);
        if k == "prior" {
            history(&mut g, B, 4, 0);
        }
        if active {
            match c.name.as_str() {
                "Skullcrack" => {
                    let e = spell(&mut g, &c.def).with_targets(vec![Target::Player(A)]);
                    play(&mut g, e);
                    assert_eq!(life(&g, A), 17);
                }
                "Grievous Wound" => {
                    let e = spell(&mut g, &c.def).with_targets(vec![Target::Player(B)]);
                    play(&mut g, e);
                }
                "Roiling Vortex" => {
                    let id = put(&mut g, &c.def, A);
                    play(&mut g, ability(&c.def, id, true, true));
                }
                _ => {
                    put(&mut g, &c.def, A);
                }
            }
        }
        g.refresh_continuous_state().unwrap();
        match k {
            "words" => {
                let d = named("Words of Worship", "words-of-worship");
                let id = put(&mut g, &d, B);
                let mut e = ability(&d, id, true, false);
                e.controller = B;
                play(&mut g, e);
                act(&mut g, B, vec![Effect::draw(1)]);
                assert!(g.player(B).unwrap().hand.is_empty());
                assert_eq!(life(&g, B), if active { 20 } else { 25 });
                act(&mut g, B, vec![Effect::draw(1)]);
                assert_eq!(g.player(B).unwrap().hand.len(), 1);
            }
            "lich" => {
                let mut direct = g.clone();
                act(&mut direct, B, vec![Effect::gain_life(2)]);
                assert_eq!(drain(&mut direct, w).entries.len(), usize::from(!active));
                put(&mut g, &named("Nefarious Lich", "nefarious-lich"), B);
                act(&mut g, B, vec![Effect::gain_life(3)]);
                assert_eq!(life(&g, B), 20);
                assert_eq!(g.player(B).unwrap().hand.len(), if active { 0 } else { 3 });
            }
            "cost" => {
                let forest = CardDefinitionBuilder::new(CardId::new(), "Forest")
                    .card_types(vec![CardType::Land])
                    .subtypes(vec![Subtype::Forest])
                    .build();
                put(&mut g, &forest, A);
                put(&mut g, &plain(), A);
                let id = g.create_object_from_definition(
                    &named("Invigorate", "invigorate"),
                    A,
                    Zone::Hand,
                );
                let offered=ironsmith::compute_legal_actions(&g,A).unwrap().iter().any(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method:CastingMethod::Alternative(_),..} if *spell_id==id));
                assert_eq!(offered, !active);
            }
            "prior" => {
                assert_eq!(life(&g, B), 24);
                act(&mut g, B, vec![Effect::gain_life(1)]);
                assert_eq!(life(&g, B), if active { 24 } else { 25 });
            }
            "partial" => {
                act(
                    &mut g,
                    B,
                    vec![Effect::gain_life(3), Effect::lose_life(1), Effect::draw(1)],
                );
                assert_eq!(life(&g, B), if active { 19 } else { 22 });
                assert_eq!(
                    g.player(B).unwrap().hand.len(),
                    usize::from(!active || c.id != 43664)
                );
                if c.id == 59721 {
                    act(
                        &mut g,
                        B,
                        vec![
                            Effect::prevent_all_damage(Until::EndOfTurn),
                            Effect::draw(1),
                        ],
                    );
                    act(
                        &mut g,
                        A,
                        vec![Effect::deal_damage(2, ChooseSpec::SpecificPlayer(B))],
                    );
                    assert_eq!(g.player(B).unwrap().hand.len(), 2);
                    assert_eq!(life(&g, B), if active { 17 } else { 22 });
                }
            }
            "prevent" => {
                let asymmetric = matches!(c.id, 28763 | 29133 | 67107 | 68484);
                for p in [A, B] {
                    let start = life(&g, p);
                    act(&mut g, p, vec![Effect::set_life_total(31)]);
                    assert_eq!(
                        life(&g, p),
                        if active && (p == B || !asymmetric) {
                            start
                        } else {
                            31
                        }
                    );
                    act(&mut g, p, vec![Effect::set_life_total(8)]);
                    assert_eq!(life(&g, p), 8);
                }
            }
            _ => unreachable!(),
        }
    }
}
fn doubling(c: &Case) {
    if c.id == 30105 {
        let mut g = game();
        for _ in 0..2 {
            put(&mut g, &c.def, A);
        }
        g.turn.phase = Phase::Beginning;
        g.turn.step = Some(Step::Upkeep);
        let mut q = TriggerQueue::new();
        generate_and_queue_step_triggers(&mut g, &mut q);
        assert_eq!(q.entries.len(), 2);
        stack(&mut g, &mut q);
        for n in [10, 5] {
            resolve(&mut g);
            assert_eq!(life(&g, A), n);
        }
    } else {
        for n in 0..=3 {
            let mut g = game();
            put(&mut g, &named("Mirror Gallery", "mirror-gallery"), A);
            for _ in 0..n {
                put(&mut g, &c.def, A);
            }
            act(&mut g, A, vec![Effect::gain_life(3)]);
            assert_eq!(life(&g, A), 20 + (3 << n));
        }
    }
}
fn set_total(c: &Case) {
    for start in [4, 32] {
        let mut g = game();
        g.write_life_total(A, start);
        let target = match c.id {
            34296 | 34297 => {
                deck(&mut g, A, 13);
                let e = spell(&mut g, &c.def);
                g.push_to_stack(e);
                act(&mut g, A, vec![Effect::draw(1)]);
                resolve(&mut g);
                act(&mut g, A, vec![Effect::draw(1)]);
                12
            }
            21524 | 21525 => {
                let id = enter(&mut g, &c.def);
                assert_eq!(g.counter_count(id, CounterType::Charge), start as u32);
                let land = CardDefinitionBuilder::new(CardId::new(), "Field")
                    .card_types(vec![CardType::Land])
                    .build();
                act(&mut g, A, vec![Effect::create_tokens(land, 1)]);
                let mut q = drain(&mut g, id);
                assert_eq!(q.entries.len(), 1);
                stack(&mut g, &mut q);
                g.remove_counters(id, CounterType::Charge, start as u32, None, None)
                    .unwrap();
                g.add_counters(id, CounterType::Charge, 11);
                yes(&mut g);
                11
            }
            _ => {
                let id = enter(&mut g, &c.def);
                let mut q = drain(&mut g, id);
                assert_eq!(q.entries.len(), 1);
                stack(&mut g, &mut q);
                if c.id == 39758 {
                    g.player_mut(A).unwrap().mana_pool.add(ManaSymbol::White, 6);
                    assert!(ironsmith::compute_legal_actions(&g, A).unwrap().iter().any(
                        |x| matches!(x,LegalAction::ActivateAbility{source,..} if *source==id)
                    ));
                    let base = g.current_toughness(id).unwrap();
                    play(&mut g, ability(&c.def, id, true, false));
                    assert_eq!(g.current_toughness(id), Some(base + start));
                }
                let other = creature(&mut g, "Added in response", 1, 3);
                let n = 3 + g.current_toughness(id).unwrap();
                let mut no = g.clone();
                resolve_stack_entry_with(&mut no, &mut Answer(false))
                    .unwrap()
                    .expect_complete();
                assert_eq!(life(&no, A), start);
                yes(&mut g);
                g.move_object_by_effect(other, Zone::Exile).unwrap();
                n
            }
        };
        assert_eq!(life(&g, A), target);
        let h = &g.turn_store.turn_history;
        assert_eq!(
            h.total_life_gained_for_players(&[A]),
            (target - start).max(0) as u32
        );
        assert_eq!(
            h.total_life_lost_for_players(&[A]),
            (start - target).max(0) as u32
        );
    }
}
fn attack(t: &mut CombatState, src: ObjectId, p: PlayerId) {
    t.attackers.push(AttackerInfo {
        creature: src,
        target: AttackTarget::Player(p),
    });
}
fn attacker(g: &mut GameState, p: PlayerId, power: i32, link: bool) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Attacker")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(power, 18));
    let d = if link { d.lifelink() } else { d }.build();
    put(g, &d, p)
}
fn sba(g: &mut GameState) {
    apply_state_based_actions_with(g, &mut First).unwrap();
}
fn threshold(c: &Case) {
    let anya = c.name.starts_with("Anya");
    let vital = c.name == "Angel of Vitality";
    if c.id == 2627 || c.id == 2330 {
        let mut g = GameState::new(vec!["Alice".into(), "Bob".into()], 41);
        let id = put(&mut g, &c.def, A);
        for n in [20, 21, 24, 25] {
            g.write_life_total(if anya { B } else { A }, n);
            if anya {
                assert_eq!(
                    g.object_has_ability(id, &StaticAbility::indestructible()),
                    n <= 20
                );
            } else {
                assert_eq!(g.current_toughness(id), Some(if n >= 25 { 4 } else { 2 }));
            }
        }
        return;
    }
    for active in [false, true] {
        let mut g = game();
        let id = put(&mut g, &c.def, A);
        if c.id == 2626 {
            g.write_life_total(B, 9);
            g.mark_damage(id, 8);
            sba(&mut g);
            assert!(g.battlefield.contains(&id));
            assert_eq!(g.damage_on(id), 8);
            if active {
                g.write_life_total(B, 10);
            }
            sba(&mut g);
            assert_eq!(g.battlefield.contains(&id), !active);
            continue;
        }
        let mut t = CombatState::default();
        if anya || vital {
            g.write_life_total(if anya { B } else { A }, if anya { 11 } else { 22 });
            let blocker = attacker(&mut g, B, if anya { 7 } else { 2 }, false);
            attack(&mut t, id, B);
            t.blockers.insert(id, vec![blocker]);
            if active {
                let free = attacker(&mut g, A, 3, vital);
                attack(&mut t, free, B);
            }
        } else {
            g.turn.active_player = B;
            g.write_life_total(A, 12);
            let lethal = attacker(&mut g, B, 12, false);
            attack(&mut t, lethal, A);
            t.blockers.insert(lethal, vec![id]);
            let free = attacker(&mut g, B, if active { 2 } else { 1 }, false);
            attack(&mut t, free, A);
        }
        execute_combat_damage_step(&mut g, &t, false);
        assert!(g.damage_on(id) > 0);
        sba(&mut g);
        assert_eq!(g.battlefield.contains(&id), active);
    }
    if anya {
        let mut g = game();
        g.write_life_total(B, 9);
        let id = put(&mut g, &c.def, A);
        let blocker = attacker(&mut g, B, 5, true);
        let mut t = CombatState::default();
        attack(&mut t, id, B);
        t.blockers.insert(id, vec![blocker]);
        execute_combat_damage_step(&mut g, &t, false);
        assert_eq!(life(&g, B), 14);
        sba(&mut g);
        assert!(!g.battlefield.contains(&id));
    }
}
fn floor(c: &Case) {
    let worship = c.name == "Worship";
    for enabled in [false, true] {
        let mut g = game();
        g.turn.active_player = B;
        let id = put(&mut g, &c.def, A);
        if worship && enabled {
            put(&mut g, &plain(), A);
        }
        let start = if worship || enabled { 10 } else { 6 };
        g.write_life_total(A, start);
        let mut loss = g.clone();
        act(&mut loss, A, vec![Effect::lose_life(5)]);
        assert_eq!(life(&loss, A), start - 5);
        let mut pay = g.clone();
        assert!(pay.pay_life(A, 5).unwrap());
        assert_eq!(life(&pay, A), start - 5);
        let mut t = CombatState::default();
        if !worship {
            let x = attacker(&mut g, B, 10, false);
            attack(&mut t, x, A);
            t.blockers.insert(x, vec![id]);
        }
        let src = attacker(&mut g, B, 10, true);
        attack(&mut t, src, A);
        let ev = execute_combat_damage_step(&mut g, &t, false);
        assert!(ev.iter().any(|e| e.source == src && e.amount == 10));
        assert_eq!(life(&g, B), 30);
        assert_eq!(
            life(&g, A),
            if !enabled {
                start - 10
            } else if worship {
                1
            } else {
                7
            }
        );
        if !worship && enabled {
            sba(&mut g);
            assert!(!g.battlefield.contains(&id));
        }
    }
}
fn link(c: &Case) {
    for copies in [1, 2] {
        let mut g = game();
        let host = if matches!(c.id, 71360 | 57660) {
            let id = attacker(&mut g, A, 3, copies == 2);
            if c.id == 57660 {
                // Addendum checks whether this Aura was actually cast in a main phase.
                let card = g.create_object_from_definition(&c.def, A, Zone::Hand);
                super::myriad::fund(&mut g, "1w");
                let action = LegalAction::CastSpell {
                    spell_id: card,
                    from_zone: Zone::Hand,
                    casting_method: CastingMethod::Normal,
                };
                super::myriad::act(&mut g, A, action, &mut First).unwrap();
                assert_eq!(g.stack[0].targets, [Target::Object(id)]);
                resolve(&mut g);
                let aura = *g.object(id).unwrap().attachments.first().unwrap();
                let mut q = drain(&mut g, aura);
                assert_eq!(q.entries.len(), 1);
                stack(&mut g, &mut q);
                resolve(&mut g);
            } else {
                let e = spell(&mut g, &c.def).with_targets(vec![Target::Object(id)]);
                play(&mut g, e);
            }
            id
        } else {
            let id = put(&mut g, &c.def, A);
            let activated = matches!(c.id, 47298 | 58159 | 62922 | 64138);
            let e = ability(&c.def, id, activated, true);
            let mut new = None;
            for i in 0..copies {
                if c.id == 37991 && i == 1 {
                    new = Some(put(&mut g, &plain(), A));
                }
                play(&mut g, e.clone());
            }
            if let Some(x) = new {
                assert!(g.object_has_ability(x, &StaticAbility::lifelink()));
            }
            id
        };
        assert!(g.object_has_ability(host, &StaticAbility::lifelink()));
        if matches!(c.id, 62922 | 64138) {
            assert!(g.object_has_ability(host, &StaticAbility::vigilance()));
        }
        let w = witness(&mut g, A);
        play(
            &mut g,
            StackEntry::ability(
                host,
                A,
                vec![Effect::deal_damage(4, ChooseSpec::SpecificPlayer(B))],
            ),
        );
        assert_eq!((life(&g, A), life(&g, B)), (24, 16));
        assert_eq!(drain(&mut g, w).entries.len(), 1);
    }
}
fn mantle(c: &Case) {
    for start in [14, -4] {
        let mut g = game();
        if start < 0 {
            put(&mut g, &named("Platinum Angel", "platinum-angel"), A);
        }
        let host = attacker(&mut g, A, 1, false);
        let aura = put(&mut g, &c.def, A);
        assert!(g.attach_object_to_target(aura, AttachmentTarget::Object(host)));
        g.write_life_total(A, start);
        let mut t = CombatState::default();
        attack(&mut t, host, B);
        if start > 0 {
            let healer = attacker(&mut g, A, 3, true);
            attack(&mut t, healer, B);
        }
        let ev = execute_combat_damage_step(&mut g, &t, false);
        let mut q = TriggerQueue::new();
        queue_combat_damage_triggers(&mut g, &ev, &mut q);
        q.entries.retain(|e| e.source == aura);
        assert_eq!(q.entries.len(), 1);
        stack(&mut g, &mut q);
        let base = if start < 0 { -4 } else { 17 };
        assert_eq!(life(&g, A), base);
        resolve(&mut g);
        assert_eq!(life(&g, A), base * 2);
        assert_eq!(
            g.turn_store
                .turn_history
                .total_life_gained_for_players(&[A]),
            if start < 0 { 0 } else { 20 }
        );
        assert_eq!(
            g.turn_store.turn_history.total_life_lost_for_players(&[A]),
            if start < 0 { 4 } else { 0 }
        );
    }
}
fn simultaneous(c: &Case) {
    for start in [2, 3] {
        let mut g = game();
        let id = put(&mut g, &c.def, A);
        g.write_life_total(A, start);
        let e = spell(&mut g, &named("Hurricane", "hurricane")).with_x(2);
        play(&mut g, e);
        assert_eq!((life(&g, A), life(&g, B)), (start - 2, 18));
        let mut q = drain(&mut g, id);
        assert_eq!(q.entries.len(), 1);
        sba(&mut g);
        assert_eq!(g.player(A).unwrap().has_lost, start == 2);
        if start == 3 {
            stack(&mut g, &mut q);
            resolve(&mut g);
            assert_eq!(life(&g, A), 3);
        }
    }
}
fn excess(c: &Case) {
    for more in [0, 1] {
        let mut g = game();
        let v = put(&mut g, &plain(), B);
        match c.id {
            75439 => {
                let d = CardDefinitionBuilder::new(CardId::new(), "Venom")
                    .card_types(vec![CardType::Creature])
                    .power_toughness(PowerToughness::fixed(1 + more, 5))
                    .deathtouch()
                    .build();
                let src = put(&mut g, &d, A);
                let mut e = spell(&mut g, &c.def);
                let req = extract_target_requirements_from_program_with_modes(
                    &g,
                    c.def.spell_effect.as_ref().unwrap(),
                    A,
                    Some(e.object_id),
                    None,
                );
                e.targets = vec![Target::Object(src), Target::Object(v)];
                e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
                play(&mut g, e);
                assert_eq!(
                    g.battlefield
                        .iter()
                        .filter(|&&x| g.current_has_subtype(x, Subtype::Elf))
                        .count(),
                    more as usize
                );
            }
            52329 => {
                g.turn.active_player = B;
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareBlockers);
                let mut t = CombatState::default();
                attack(&mut t, v, A);
                g.combat = Some(t);
                g.mark_damage(v, 2 + more as u32);
                let e = spell(&mut g, &c.def).with_targets(vec![Target::Object(v)]);
                play(&mut g, e);
                assert_eq!(life(&g, A), 20 + more);
            }
            40319 | 69144 => {
                let id = put(&mut g, &c.def, A);
                let src = attacker(&mut g, A, 2, false);
                let mut t = CombatState::default();
                attack(&mut t, src, B);
                t.blockers.insert(src, vec![v]);
                let ev = execute_combat_damage_step(&mut g, &t, false);
                assert_eq!(g.damage_on(v), 2);
                let mut q = TriggerQueue::new();
                queue_combat_damage_triggers(&mut g, &ev, &mut q);
                assert!(!q.entries.iter().any(|e| e.source == id));
                play(
                    &mut g,
                    StackEntry::ability(
                        src,
                        A,
                        vec![Effect::deal_damage(4 + more, ChooseSpec::SpecificObject(v))],
                    ),
                );
                let q = drain(&mut g, id);
                assert_eq!(q.entries.len(), more as usize);
                let mut control = game();
                let observer = put(&mut control, &c.def, A);
                let a = attacker(&mut control, A, 8, false);
                let b = put(&mut control, &plain(), B);
                let mut t = CombatState::default();
                attack(&mut t, a, B);
                t.blockers.insert(a, vec![b]);
                let ev = execute_combat_damage_step(&mut control, &t, false);
                assert_eq!(control.damage_on(b), 8);
                let mut q = TriggerQueue::new();
                queue_combat_damage_triggers(&mut control, &ev, &mut q);
                assert!(!q.entries.iter().any(|e| e.source == observer));
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    let k = c.scenario.as_str();
    match k {
        "gain1" | "gain3" | "gain4" | "both" | "loss" => history_end(c, k),
        "late" => late(c),
        "enters" | "counters" => entries(c),
        "scale" => scale(c),
        "static" => continuous(c),
        "wound" | "sigil" => totals(c),
        "prevent" | "partial" | "words" | "lich" | "cost" | "prior" => prohibit(c, k),
        "double" => doubling(c),
        "life" => set_total(c),
        "threshold" => threshold(c),
        "floor" => floor(c),
        "lifelink" => link(c),
        "mantle" => mantle(c),
        "simultaneous" => simultaneous(c),
        "excess" => excess(c),
        _ => panic!("unknown life scenario"),
    }
}
