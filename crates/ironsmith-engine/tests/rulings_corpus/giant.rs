//! Four seats, two life totals. Resolution cases run the named card's program
//! after its trigger or activation has been put on the stack.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, CombatState, EffectContext, EffectExecutor,
    StackEntry, Step, Subtype, Target, TriggerQueue, TurnAction, TurnRunner, TurnRunnerState,
    decision::SelectFirstDecisionMaker as First,
    effects::GainLifeEffect,
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    static_abilities::StaticAbilityId,
};
const C: PlayerId = PlayerId(2);
const D: PlayerId = PlayerId(3);

fn table() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
    g.set_random_seed(810);
    g.enable_two_headed_giant(vec![vec![A, B], vec![C, D]])
        .unwrap();
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    assert_eq!(pools(&g), [30; 4]);
    assert!(g.are_opponents(A, C) && g.are_opponents(A, D) && !g.are_opponents(A, B));
    g
}
fn pools(g: &GameState) -> [i32; 4] {
    [A, B, C, D].map(|p| g.player(p).unwrap().life)
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn stack(g: &mut GameState, q: &mut TriggerQueue) {
    put_triggers_on_stack_with_dm(g, q, &mut First).unwrap();
}
fn step(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn body(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Attacker")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(1, 3))
        .haste()
        .build();
    g.create_object_from_definition(&d, p, Zone::Battlefield)
}
fn attacks(g: &mut GameState, ds: &[(ObjectId, PlayerId)]) -> (CombatState, TriggerQueue) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut state = CombatState::default();
    let mut q = TriggerQueue::new();
    let attacks = ds
        .iter()
        .map(|&(creature, p)| {
            g.remove_summoning_sickness(creature);
            AttackerDeclaration {
                creature,
                target: AttackTarget::Player(p),
            }
        })
        .collect::<Vec<_>>();
    g.refresh_continuous_state().unwrap();
    ironsmith::apply_attacker_declarations(g, &mut state, &mut q, &attacks).unwrap();
    (state, q)
}

fn initiative(c: &Case) {
    static READY: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    READY.get_or_init(|| {
        let defs = super::subject(&json!({"route":"undercity","faces":["Undercity"]}));
        ironsmith::dungeon::register_dungeon_definition(&defs[0]).unwrap();
    });
    let mut g = table();
    g.create_object_from_definition(&c.def, C, Zone::Hand);
    g.set_initiative(Some(C));
    let ds = [A, A, B].map(|p| (body(&mut g, p), C));
    let (combat, mut q) = attacks(&mut g, &ds);
    g.combat = Some(combat.clone());
    let mut runner = TurnRunner::from_state_for_sync(TurnRunnerState::CombatDamageRegular);
    *runner.combat_mut() = combat;
    for _ in 0..12 {
        match runner.advance(&mut g, &mut q).unwrap() {
            TurnAction::Continue => {}
            TurnAction::RunPriority => break,
            _ => panic!("unexpected combat decision"),
        }
    }
    assert_eq!(pools(&g), [30, 30, 27, 27]);
    assert_eq!(q.entries.len(), 2);
    assert!(q.entries.iter().all(|e| e.controller == C));
    stack(&mut g, &mut q);
    assert_eq!(g.stack.len(), 2);
    let mut order = vec![];
    for _ in 0..2 {
        resolve(&mut g);
        let who = g.initiative().unwrap();
        assert!([A, B].contains(&who) && !order.contains(&who));
        order.push(who);
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert_eq!(q.entries.len(), 1);
        assert_eq!(q.entries[0].controller, who);
        stack(&mut g, &mut q);
        resolve(&mut g);
        let progress = g.active_dungeon(who).unwrap();
        assert_eq!(progress.dungeon_name, "Undercity");
        assert_eq!(progress.room_name, "Secret Entrance");
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        stack(&mut g, &mut q);
        while g.stack.len() > 2 - order.len() {
            resolve(&mut g);
        }
    }
    assert_eq!(g.initiative(), order.last().copied());
}

fn radiation(c: &Case) {
    let mut g = table();
    let src = g.create_object_from_definition(&c.def, A, Zone::Hand);
    for p in [C, A, B] {
        g.add_player_counters_with_source(p, CounterType::Rad, 2, Some(src), Some(A))
            .unwrap();
        let q = step(&mut g);
        let mut players = q.entries.iter().map(|e| e.controller).collect::<Vec<_>>();
        players.sort_by_key(|p| p.0);
        assert_eq!(
            players,
            if p == C {
                vec![]
            } else if p == A {
                vec![A]
            } else {
                vec![A, B]
            }
        );
    }
}

fn attacking(c: &Case) {
    let mut g = table();
    let me = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    match c.scenario.as_str() {
        "exalted" => {
            let other = g.create_object_from_definition(&c.def, B, Zone::Battlefield);
            let x = body(&mut g, A);
            let y = body(&mut g, B);
            for ds in [vec![(x, C), (y, D)], vec![(x, D)], vec![(y, C)]] {
                let (_, q) = attacks(&mut g.clone(), &ds);
                assert_eq!(
                    q.entries.iter().any(|e| e.source == me),
                    ds.len() == 1 && ds[0].0 == x
                );
                assert_eq!(
                    q.entries.iter().any(|e| e.source == other),
                    ds.len() == 1 && ds[0].0 == y
                );
            }
        }
        "alone" => {
            let ally = body(&mut g, B);
            g.remove_summoning_sickness(me);
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            g.refresh_continuous_state().unwrap();
            let mut ds = vec![(me, AttackTarget::Player(C))];
            assert!(
                ironsmith::declare_attackers(
                    &mut g.clone(),
                    &mut CombatState::default(),
                    ds.clone()
                )
                .is_err()
            );
            ds.push((ally, AttackTarget::Player(D)));
            ironsmith::declare_attackers(&mut g, &mut CombatState::default(), ds).unwrap();
            if c.comment.contains("attack or block") {
                let mut g = table();
                g.turn.active_player = C;
                g.turn.priority_player = Some(C);
                let me = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                let wing = body(&mut g, B);
                let enemy = body(&mut g, C);
                let (mut combat, _) = attacks(&mut g, &[(enemy, A)]);
                g.turn.step = Some(Step::DeclareBlockers);
                assert!(
                    ironsmith::declare_blockers(
                        &mut g.clone(),
                        &mut combat.clone(),
                        vec![(me, enemy)]
                    )
                    .is_err()
                );
                ironsmith::declare_blockers(&mut g, &mut combat, vec![(me, enemy), (wing, enemy)])
                    .unwrap();
            }
        }
        _ => {
            let id = if c.scenario == "shared:dethrone" {
                let d =
                    super::subject(&json!({"route":"treasonous-ogre","faces":["Treasonous Ogre"]}));
                g.create_object_from_definition(&d[0], A, Zone::Battlefield)
            } else {
                me
            };
            for p in [C, D] {
                for delta in [-1, 0, 1] {
                    let mut h = g.clone();
                    h.write_life_total(D, 30 + delta);
                    let (_, q) = attacks(&mut h, &[(id, p)]);
                    assert_eq!(q.entries.iter().any(|e| e.source == id), delta >= 0);
                }
            }
        }
    }
}
fn upkeep(c: &Case) {
    for active in [A, C] {
        let mut g = table();
        g.turn.active_player = active;
        g.turn.phase = Phase::Beginning;
        g.turn.step = Some(Step::Upkeep);
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        if c.id == 69591 {
            let host = body(&mut g, A);
            assert!(
                g.attach_object_to_target(src, ironsmith::object::AttachmentTarget::Object(host))
            );
        }
        if c.id == 63990 {
            g.add_counters(src, CounterType::Charge, 2).unwrap();
        }
        if c.scenario == "threshold-upkeep" {
            let n = if c.id == 44671 { 1 } else { 40 };
            g.write_life_total(B, n);
            assert_eq!(step(&mut g).entries.len(), usize::from(active == A));
            g.write_life_total(B, 30);
            assert!(step(&mut g).entries.is_empty());
        } else {
            let mut q = step(&mut g);
            let expected = match c.scenario.as_str() {
                "each-upkeep" => 2,
                "opposing-upkeep" if active == C => 2,
                "opposing-upkeep" if c.id == 58421 => 1,
                "opposing-upkeep" => 0,
                _ => 1,
            };
            assert_eq!(
                q.entries.iter().filter(|e| e.source == src).count(),
                expected
            );
            if c.id == 54706 {
                stack(&mut g, &mut q);
                resolve(&mut g);
                resolve(&mut g);
                assert_eq!(
                    pools(&g),
                    if active == A {
                        [28, 28, 30, 30]
                    } else {
                        [30, 30, 28, 28]
                    }
                );
            }
        }
    }
}

fn threshold(c: &Case) {
    for high in [false, true] {
        let mut g = table();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let min = if matches!(c.id, 7039 | 57782) { 30 } else { 25 };
        g.write_life_total(B, if high { min } else { min - 1 });
        g.write_life_total(D, 10);
        g.refresh_continuous_state().unwrap();
        let flying = |g: &GameState| g.current_has_static_ability_id(src, StaticAbilityId::Flying);
        let power = g.current_power(src).unwrap();
        match c.id {
            2328 => assert_eq!(power, if high { 4 } else { 2 }),
            31353 => assert_eq!(power, if high { 4 } else { 2 }),
            15894 => assert_eq!(power, 13 - g.player(B).unwrap().life),
            57782 => {
                assert_eq!(power, if high { 6 } else { 1 });
                assert_eq!(flying(&g), high);
            }
            70288 => assert_eq!(
                g.current_has_static_ability_id(src, StaticAbilityId::DoubleStrike),
                high
            ),
            7039 => {
                assert_eq!(power, if high { 10 } else { 4 });
                assert_eq!(flying(&g), high);
                g.write_life_total(D, 11);
                g.refresh_continuous_state().unwrap();
                assert_eq!(g.current_power(src), Some(4));
                assert!(!flying(&g));
            }
            _ => unreachable!(),
        }
    }
}

fn gain(c: &Case) {
    for who in [A, B] {
        let mut g = table();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let outcome = GainLifeEffect::you(5)
            .execute(&mut g, &mut EffectContext::new_default(src, who))
            .unwrap();
        for e in outcome.events {
            g.queue_trigger_event(e.provenance(), e);
        }
        try_drain_pending_trigger_events(&mut g, &mut TriggerQueue::new()).unwrap();
        assert_eq!(pools(&g), [35, 35, 30, 30]);
        g.turn.phase = Phase::Ending;
        g.turn.step = Some(Step::End);
        assert_eq!(
            step(&mut g).entries.iter().any(|e| e.source == src),
            who == A
        );
    }
}

fn entry(g: &mut GameState, c: &Case, route: &str) -> StackEntry {
    if route == "s" {
        let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
        return StackEntry::new(src, A);
    }
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let mut entries = c.def.abilities.iter().enumerate().filter_map(|(index, a)| {
        let program = match &a.kind {
            AbilityKind::Triggered(t) if route.eq_ignore_ascii_case("t") => t.effects.clone(),
            AbilityKind::Activated(t) if route.eq_ignore_ascii_case("a") => t.effects.clone(),
            _ => return None,
        };
        let obj = g.object(src).unwrap();
        Some(
            StackEntry::ability(src, A, program)
                .with_ability_index(index)
                .with_source_info(obj.stable_id, obj.name.to_string()),
        )
    });
    if c.id == 60835 {
        entries.nth(1)
    } else if route == "T" || route == "A" {
        entries.last()
    } else {
        entries.next()
    }
    .expect("printed ability")
}
fn totals(c: &Case) {
    let mut g = table();
    let (route, home, away) = match c.scenario.as_str() {
        "third" => {
            g.write_life_total(D, 13);
            ("t", -20, -10)
        }
        "half" => {
            g.write_life_total(D, 13);
            ("s", -30, -14)
        }
        "reset" => {
            g.write_life_total(B, 7);
            (
                if c.id == 46549 { "s" } else { "t" },
                if c.id == 24839 { 8 } else { 23 },
                0,
            )
        }
        "target" => (
            if c.id == 60835 { "a" } else { "t" },
            0,
            if c.id == 69181 { -15 } else { -20 },
        ),
        key => {
            let mut parts = key.split(':');
            (
                parts.next().unwrap(),
                parts.next().unwrap().parse::<i32>().unwrap(),
                parts.next().unwrap().parse::<i32>().unwrap(),
            )
        }
    };
    let before = pools(&g);
    if matches!(c.id, 28347 | 57811 | 62962) {
        // These damage effects refer to the creature that entered or died.
        // Let the zone event provide its identity, including the dead Scorpion's LKI.
        if c.id == 57811 {
            let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            g.push_to_stack(StackEntry::ability(
                id,
                A,
                vec![ironsmith::Effect::sacrifice_source()],
            ));
        } else {
            let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(id, A));
        }
        resolve(&mut g);
        assert_eq!(pools(&g), before);
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert_eq!(q.entries.len(), 1);
        stack(&mut g, &mut q);
        resolve(&mut g);
        assert_eq!(
            pools(&g),
            [
                before[0] + home,
                before[1] + home,
                before[2] + away,
                before[3] + away
            ]
        );
        return;
    }
    let mut spell = entry(&mut g, c, route);
    let source = spell.object_id;
    if c.id == 29659 {
        g.add_counters(source, CounterType::PlusOnePlusOne, 2)
            .unwrap();
    }
    if c.scenario == "target" {
        spell = spell.with_targets(vec![Target::Player(D)]);
    }
    let filler = CardDefinitionBuilder::new(CardId::new(), "Filler")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(3, 3))
        .build();
    for p in [A, B, C, D] {
        for _ in 0..3 {
            g.create_object_from_definition(&filler, p, Zone::Library);
            g.create_object_from_definition(&filler, p, Zone::Hand);
        }
    }
    if matches!(
        c.id,
        67434 | 68285 | 6844 | 29081 | 55951 | 66364 | 39863 | 26468 | 70204
    ) {
        let d = match c.id {
            67434 => CardDefinitionBuilder::new(CardId::new(), "Zombie")
                .card_types(vec![CardType::Creature])
                .subtypes(vec![Subtype::Zombie])
                .power_toughness(PowerToughness::fixed(2, 2))
                .build(),
            6844 => CardDefinitionBuilder::new(CardId::new(), "Wall")
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(0, 4))
                .defender()
                .build(),
            55951 => CardDefinitionBuilder::new(CardId::new(), "Shrine")
                .card_types(vec![CardType::Enchantment])
                .subtypes(vec![Subtype::Shrine])
                .build(),
            66364 => CardDefinitionBuilder::new(CardId::new(), "Stone")
                .card_types(vec![CardType::Artifact])
                .build(),
            26468 | 70204 => CardDefinitionBuilder::new(CardId::new(), "Wizard")
                .card_types(vec![CardType::Creature])
                .subtypes(vec![Subtype::Wizard])
                .power_toughness(PowerToughness::fixed(5, 5))
                .build(),
            _ => filler.clone(),
        };
        let n = if matches!(c.id, 6844 | 55951 | 26468 | 70204) {
            1
        } else {
            2
        };
        for _ in 0..n {
            let id = g.create_object_from_definition(&d, A, Zone::Battlefield);
            g.tap(id);
        }
        let ally = g.create_object_from_definition(&d, B, Zone::Battlefield);
        g.tap(ally);
        if c.id == 39863 {
            // two distinct powers, 3 + 2
            let first = g.battlefield.as_slice()[1];
            g.move_object_by_effect(first, Zone::Graveyard).unwrap();
            creature(&mut g, "Soldier", 2, 2);
        }
    }
    g.refresh_continuous_state().unwrap();
    assert_eq!(pools(&g), before);
    g.push_to_stack(spell);
    resolve(&mut g);
    assert_eq!(
        pools(&g),
        [
            before[0] + home,
            before[1] + home,
            before[2] + away,
            before[3] + away
        ]
    );
    if c.scenario == "target" {
        try_drain_pending_trigger_events(&mut g, &mut TriggerQueue::new()).unwrap();
        assert_eq!(
            g.turn_store.turn_history.total_life_lost_for_players(&[D]),
            (-away) as u32
        );
        assert_eq!(
            g.turn_store.turn_history.total_life_lost_for_players(&[C]),
            0
        );
    }
    if c.id == 10790 {
        g.turn.phase = Phase::Beginning;
        g.turn.step = Some(Step::Upkeep);
        assert!(step(&mut g).entries.is_empty());
        g.turn.active_player = C;
        let mut q = step(&mut g);
        assert_eq!(q.entries.len(), 2);
        for p in [C, D] {
            assert!(q.entries.iter().any(|e| e.controller == p));
        }
        stack(&mut g, &mut q);
        resolve(&mut g);
        resolve(&mut g);
        assert_eq!(pools(&g), [30, 30, 28, 28]);
    }
    let hands = [A, B, C, D].map(|p| g.player(p).unwrap().hand.len());
    match c.id {
        4833 => assert_eq!(hands, [5, 3, 1, 1]),
        72949 => {
            assert_eq!(hands, [3, 3, 2, 2]);
            for p in [C, D] {
                assert_eq!(g.player(p).unwrap().graveyard.len(), 2);
            }
        }
        63072 | 29833 => assert_eq!(hands, [4; 4]),
        61217 => assert_eq!(g.counter_count(source, CounterType::PlusOnePlusOne), 0),
        _ => {}
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "shared:rad" => radiation(c),
        "shared:initiative" => initiative(c),
        "exalted" | "alone" | "dethrone" | "shared:dethrone" => attacking(c),
        "threshold" => threshold(c),
        "gain" => gain(c),
        "team-loss" => {
            let mut g = table();
            assert!(g.can_lose_game(B) && g.can_win_game(D));
            g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            g.refresh_continuous_state().unwrap();
            assert!(!g.can_lose_game(A) && !g.can_lose_game(B));
            assert!(!g.can_win_game(C) && !g.can_win_game(D));
        }
        "shared:control" => {
            let mut g = table();
            // Start when control has taken effect. These effects don't
            // require the card to remain on the battlefield.
            use ironsmith::game_state::{PlayerControlDuration, PlayerControlStart};
            g.turn.active_player = C;
            let src = g.create_object_from_definition(&c.def, A, Zone::Graveyard);
            let stable = g.object(src).unwrap().stable_id;
            g.add_player_control(
                A,
                C,
                PlayerControlStart::Immediate,
                PlayerControlDuration::UntilEndOfTurn,
                Some(stable),
            );
            assert_eq!(g.controlling_player_for(C), A);
            assert_eq!(g.controlling_player_for(D), A);
            assert_eq!(g.controlling_player_for(B), B);
            g.cleanup_player_control_end_of_turn();
            assert_eq!(g.controlling_player_for(C), C);
            assert_eq!(g.controlling_player_for(D), D);
        }
        key if key.ends_with("upkeep") => upkeep(c),
        _ => totals(c),
    }
}
