//! Player control changes who answers a decision. Costs, ownership, priority,
//! and the active player's identity remain independently observable.
use super::*;
use ironsmith::{
    Ability, AbilityKind,
    CardType::*,
    ChooseSpec, DecisionMaker, DecisionRouter, Effect, EffectContext, LegalAction, ManaCost,
    ManaSymbol, ObjectKind, PlayerFilter, ResolutionProgram, StackEntry, StaticAbility, Step,
    Subtype, Target, TriggerQueue, compute_legal_actions,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, PriorityContext, ViewCardsContext},
    effect::EmblemDescription,
    execute_effect,
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    triggers::Trigger,
};
use std::sync::{Arc, Mutex};
const C: PlayerId = PlayerId::from_index(2);
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.turn_number = 2;
    main_phase(&mut g, A);
    g
}
fn main_phase(g: &mut GameState, p: PlayerId) {
    g.turn.priority_player = Some(p);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn ability(c: &Case, n: usize) -> ResolutionProgram {
    c.def
        .abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Activated(a) => Some(a.effects.clone()),
            AbilityKind::Triggered(t) => Some(t.effects.clone()),
            _ => None,
        })
        .nth(n)
        .unwrap()
}
fn cast(g: &mut GameState, c: &Case, who: PlayerId, targets: Vec<Target>) {
    let s = g.create_object_from_definition(&c.def, who, Zone::Stack);
    g.push_to_stack(StackEntry::new(s, who).with_targets(targets));
    resolve(g)
}
fn fire(g: &mut GameState, src: ObjectId, p: PlayerId, e: Effect) {
    g.push_to_stack(StackEntry::ability(src, p, vec![e]));
    resolve(g)
}
fn control(g: &mut GameState, c: &Case, p: PlayerId, t: PlayerId) {
    let target = vec![Target::Player(t)];
    let z = if c.name == "Emrakul, the Promised End" {
        Zone::Stack
    } else {
        Zone::Battlefield
    };
    match c.name.as_str() {
        "Cruel Entertainment" => cast(g, c, p, vec![Target::Player(p), Target::Player(t)]),
        "Worst Fears" | "Secret of Bloodbending" => cast(g, c, p, target),
        "The Dominion Bracelet" => {
            let eq = g.create_object_from_definition(&c.def, p, z);
            let id = g.create_object_from_definition(&body(), p, z);
            assert!(g.attach_object_to_target(eq, AttachmentTarget::Object(id)));
            let powers = g.current_abilities(id).unwrap();
            let program = powers
                .iter()
                .find_map(|a| {
                    if let AbilityKind::Activated(a) = &a.kind {
                        Some(a.effects.clone())
                    } else {
                        None
                    }
                })
                .expect("granted control ability");
            g.push_to_stack(StackEntry::ability(id, p, program).with_targets(target));
            g.move_object_by_effect(eq, Zone::Exile).unwrap();
            resolve(g);
        }
        _ => {
            let src = g.create_object_from_definition(&c.def, p, z);
            let program = ability(c, if c.name == "Sorin Markov" { 2 } else { 0 });
            g.push_to_stack(StackEntry::ability(src, p, program).with_targets(target));
            if c.name == "Mindslaver" {
                g.move_object_by_effect(src, Zone::Graveyard).unwrap();
            }
            resolve(g);
        }
    }
}
fn body() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Recipient")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(2, 3))
        .build()
}
fn probe() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Probe")
        .card_types(vec![Instant])
        .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Blue]]))
        .with_spell_effect(vec![Effect::gain_life(2)])
        .build()
}
fn can_cast(g: &GameState, p: PlayerId, id: ObjectId) -> bool {
    compute_legal_actions(g, p)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
}
type Log = Arc<Mutex<Vec<(PlayerId, PlayerId)>>>;
struct Seat(PlayerId, Log);
impl DecisionMaker for Seat {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.1.lock().unwrap().push((self.0, c.player));
        self.0 == A
    }
    fn decide_priority(&mut self, _: &GameState, c: &PriorityContext) -> LegalAction {
        self.1.lock().unwrap().push((self.0, c.player));
        LegalAction::PassPriority
    }
    fn view_cards(
        &mut self,
        _: &GameState,
        viewer: PlayerId,
        cards: &[ObjectId],
        _: &ViewCardsContext,
    ) {
        assert!(!cards.is_empty());
        self.1.lock().unwrap().push((self.0, viewer));
    }
}
fn router() -> (DecisionRouter, Log) {
    let log = Log::default();
    let mut r = DecisionRouter::new(Box::new(First));
    for p in [A, B, C] {
        r.set_player(p, Box::new(Seat(p, log.clone())));
    }
    (r, log)
}
fn decisions(g: &mut GameState) {
    let (mut r, log) = router();
    for p in [A, B, C] {
        let yes = r.decide_boolean(g, &BooleanContext::new(p, None, "May draw"));
        assert_eq!(yes, p != C);
        g.turn.priority_player = Some(p);
        let ctx = PriorityContext::new(g, p, compute_legal_actions(g, p).unwrap()).unwrap();
        r.decide_priority(g, &ctx);
    }
    assert_eq!(
        *log.lock().unwrap(),
        vec![(A, A), (A, A), (A, B), (A, B), (C, C), (C, C)]
    );
}
fn take_turn(c: &Case) {
    let mut g = three();
    let key = c.scenario.as_str();
    let src = creature(&mut g, "Independent", 2, 2);
    let victim = g.create_object_from_definition(&body(), B, Zone::Battlefield);
    if key == "view" {
        assert!(g.set_face_down(victim));
        assert!(!g.can_player_look_at_face_down_permanent(victim, A));
    }
    if key == "overwrite" || key == "self" {
        control(&mut g, c, C, B);
    }
    if key == "self" {
        let mut before = g.clone();
        before.next_turn();
        assert_eq!(before.controlling_player_for(B), C);
        control(&mut g, c, B, B);
    } else {
        control(&mut g, c, A, B);
    }
    assert_eq!(g.controlling_player_for(B), B);
    if key == "skip" {
        fire(
            &mut g,
            src,
            A,
            Effect::skip_turn_player(PlayerFilter::Specific(B)),
        );
        g.next_turn();
        assert_eq!(g.turn.active_player, C);
        assert_eq!(g.controlling_player_for(B), B);
        g.next_turn();
        assert_eq!(g.turn.active_player, A);
    }
    if c.id == 14183 {
        g.mark_player_lost(A).unwrap();
        g.next_turn();
        assert_eq!(g.turn.active_player, B);
        assert_eq!(g.controlling_player_for(B), B);
        return;
    }
    g.next_turn();
    assert_eq!(g.turn.active_player, B);
    main_phase(&mut g, B);
    if c.name == "Secret of Bloodbending" {
        assert_eq!(g.controlling_player_for(B), B);
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::BeginCombat);
        g.mark_combat_phase_started();
    }
    assert_eq!(
        g.controlling_player_for(B),
        if key == "self" { B } else { A }
    );
    assert_eq!(g.controlling_player_for(A), A);
    match key {
        "self" => {}
        "both" => {
            g.next_turn();
            assert_eq!(g.controlling_player_for(B), B);
            g.next_turn();
            assert_eq!(g.turn.active_player, A);
            assert_eq!(g.controlling_player_for(A), B);
        }
        "overwrite" if c.name == "Emrakul, the Promised End" => {
            for _ in 0..2 {
                g.next_turn();
                assert_eq!(g.turn.active_player, B);
                assert_eq!(g.controlling_player_for(B), B);
            }
            g.next_turn();
            assert_eq!(g.turn.active_player, C);
        }
        "overwrite" | "skip" | "active" => {
            if c.name == "Secret of Bloodbending" {
                // This spell's unpaid form controls only a combat. next_turn()
                // does not run the skipped end-of-combat cleanup for us.
                assert_eq!(g.turn.active_player, B);
                g.cleanup_effects_end_of_combat();
                assert_eq!(g.controlling_player_for(B), B);
            }
            g.next_turn();
            assert_eq!(
                g.turn.active_player,
                if c.name == "Emrakul, the Promised End" {
                    B
                } else {
                    C
                }
            );
            assert_eq!(g.controlling_player_for(B), B);
        }
        "depart" => {
            g.mark_player_lost(B).unwrap();
            g.next_turn();
            assert_eq!(g.turn.active_player, C);
            assert!(!g.turn_store.extra_turns.contains(&B));
        }
        "concede" => {
            // Concession is a seat-level action, not a choice forwarded by the router.
            let mut h = g.clone();
            h.concede_game(A).unwrap();
            assert!(h.player(B).unwrap().is_in_game());
            assert!(!h.player(A).unwrap().is_in_game());
            g.concede_game(B).unwrap();
            assert!(!g.player(B).unwrap().is_in_game());
            assert!(g.player(A).unwrap().is_in_game());
        }
        "own" | "route" => decisions(&mut g),
        "view" => {
            assert!(g.can_player_look_at_face_down_permanent(victim, A));
            assert!(!g.can_player_look_at_face_down_permanent(victim, C));
            let (mut r, log) = router();
            let card = g.create_object_from_definition(&body(), B, Zone::Hand);
            r.view_cards(&g, B, &[card], &ViewCardsContext::look_at_hand(B, B, None));
            let top = g.create_object_from_definition(&probe(), B, Zone::Library);
            r.view_cards(
                &g,
                B,
                &[top],
                &ViewCardsContext::new(B, B, None, Zone::Library, "Look at top"),
            );
            assert_eq!(*log.lock().unwrap(), vec![(A, B), (A, B)]);
            g.next_turn();
            assert!(!g.can_player_look_at_face_down_permanent(victim, A));
        }
        "permanents" => {
            assert_eq!(g.current_controller(victim), Some(B));
            assert_eq!(g.current_controller(src), Some(A));
            let i = g.create_object_from_definition(&probe(), B, Zone::Stack);
            g.push_to_stack(StackEntry::new(i, B));
            g.push_to_stack(StackEntry::ability(victim, B, vec![Effect::gain_life(1)]));
            assert!(g.stack.iter().all(|s| s.controller == B));
            resolve(&mut g);
            resolve(&mut g);
            assert_eq!(g.player(B).unwrap().life, 23);
            assert_eq!(g.player(A).unwrap().life, 20);
        }
        "resources" | "legal" => {
            for (p, other) in [(B, A), (A, B)] {
                let mut h = g.clone();
                h.turn.priority_player = Some(p);
                let mine = h.create_object_from_definition(&probe(), p, Zone::Hand);
                let theirs = h.create_object_from_definition(&probe(), other, Zone::Hand);
                h.player_mut(other)
                    .unwrap()
                    .mana_pool
                    .add(ManaSymbol::Blue, 1);
                assert!(!can_cast(&h, p, mine));
                h.player_mut(p).unwrap().mana_pool.add(ManaSymbol::Blue, 1);
                assert!(can_cast(&h, p, mine));
                assert!(!can_cast(&h, p, theirs));
            }
            if key == "legal" {
                g.add_combat_choice_control(C, true, true);
                assert_eq!(g.combat_choice_controller_for_attackers(), Some(C));
                assert_eq!(g.combat_choice_controller_for_blockers(), Some(C));
                assert_eq!(g.controlling_player_for(B), A);
            }
        }
        _ => panic!("{key}"),
    }
}
fn sorin(c: &Case) {
    for positive in [true, false] {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        if c.id == 60822 {
            let total = if positive { 4 } else { 17 };
            g.player_mut(B).unwrap().life = total;
            let watcher = CardDefinitionBuilder::new(CardId::new(), "Listener")
                .card_types(vec![Enchantment])
                .with_ability(Ability::triggered(
                    if positive {
                        Trigger::you_gain_life()
                    } else {
                        Trigger::you_lose_life()
                    },
                    vec![Effect::gain_life(1)],
                ))
                .build();
            let source = g.create_object_from_definition(&watcher, B, Zone::Battlefield);
            g.push_to_stack(
                StackEntry::ability(id, A, ability(c, 1)).with_targets(vec![Target::Player(B)]),
            );
            resolve(&mut g);
            assert_eq!(g.player(B).unwrap().life, 10);
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            assert!(q.entries.iter().any(|t| t.source == source));
        } else {
            let target = g.create_object_from_definition(&body(), B, Zone::Battlefield);
            g.push_to_stack(
                StackEntry::ability(id, A, ability(c, 0))
                    .with_targets(vec![Target::Object(target)]),
            );
            if !positive {
                g.move_object_by_effect(target, Zone::Hand).unwrap();
            }
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().life, if positive { 22 } else { 20 });
            if positive {
                assert_eq!(g.damage_on(target), 2);
            }
        }
    }
}
fn force(c: &Case) {
    for land in [true, false] {
        if land && !matches!(c.id, 75919 | 75912) {
            continue;
        }
        if !land && c.id == 75919 {
            continue;
        }
        let d = if land {
            CardDefinitionBuilder::new(CardId::new(), "Land")
                .card_types(vec![Land])
                .build()
        } else {
            probe()
        };
        let mut g = game();
        g.next_turn();
        main_phase(&mut g, B);
        let id = g.create_object_from_definition(&d, B, Zone::Hand);
        let stable = g.object(id).unwrap().stable_id;
        let decoy = g.create_object_from_definition(&d, B, Zone::Graveyard);
        g.player_mut(B).unwrap().mana_pool.add(ManaSymbol::Blue, 1);
        let command = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(command, A).with_targets(vec![Target::Player(B)]));
        if land || c.id == 75916 {
            let mut h = g.clone();
            if land {
                h.player_mut(B).unwrap().lands_played_this_turn = 1;
            } else {
                assert!(can_cast(&h, B, id));
                let on_stack = h.move_object_by_effect(id, Zone::Stack).unwrap();
                h.push_to_stack(StackEntry::new(on_stack, B));
                resolve(&mut h);
            }
            resolve(&mut h);
            assert!(h.stack.is_empty());
            assert!(h.battlefield.is_empty());
            if land {
                assert!(h.player(B).unwrap().hand.contains(&id));
            }
        }
        if c.id == 75921 {
            let mut h = g.clone();
            fire(
                &mut h,
                decoy,
                B,
                Effect::counter(ChooseSpec::SpecificObject(command)),
            );
            assert!(h.stack.is_empty());
            assert!(h.player(B).unwrap().hand.contains(&id));
        }
        resolve(&mut g);
        assert!(g.player(B).unwrap().hand.is_empty());
        let played = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(g.current_controller(played), Some(B));
        assert!(g.player(B).unwrap().graveyard.contains(&decoy));
        if land {
            assert!(g.battlefield.contains(&played));
            assert_eq!(g.player(B).unwrap().lands_played_this_turn, 1);
        } else {
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].object_id, played);
            assert_eq!(g.stack[0].controller, B);
            assert!(!g.stack.iter().any(|s| s.object_id == command));
            if c.id == 75921 {
                fire(
                    &mut g,
                    decoy,
                    B,
                    Effect::counter(ChooseSpec::SpecificObject(played)),
                );
                assert_eq!(g.player(B).unwrap().life, 20);
            } else {
                resolve(&mut g);
                assert_eq!(g.player(B).unwrap().life, 22);
            }
            assert!(g.stack.is_empty());
        }
    }
}
fn restart(c: &Case) {
    let mut g = three();
    g.turn.active_player = B;
    main_phase(&mut g, B);
    let src = g.create_object_from_definition(&c.def, B, Zone::Battlefield);
    let activator = CardDefinitionBuilder::new(CardId::new(), "Survivor")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(2, 3))
        .with_tap_ability(vec![Effect::gain_life(1)])
        .with_ability(Ability::static_ability(
            StaticAbility::enters_tapped_ability(),
        ))
        .with_ability(Ability::triggered(
            Trigger::this_enters_battlefield(),
            vec![Effect::gain_life(2)],
        ))
        .build();
    let first = g.create_object_from_definition(&body(), A, Zone::Hand);
    let second = g.create_object_from_definition(&activator, A, Zone::Battlefield);
    let one = g.object(first).unwrap().stable_id;
    let two = g.object(second).unwrap().stable_id;
    g.push_to_stack(
        StackEntry::ability(src, B, ability(c, 0)).with_targets(vec![Target::Player(A)]),
    );
    resolve(&mut g);
    g.push_to_stack(
        StackEntry::ability(src, B, ability(c, 1)).with_targets(vec![Target::Object(second)]),
    );
    resolve(&mut g);
    assert_eq!(g.exile.len(), 2);
    let ordinary = g.create_object_from_definition(&body(), A, Zone::Exile);
    let unlinked = g.object(ordinary).unwrap().stable_id;
    let mut excluded = vec![unlinked];
    if c.id == 36023 {
        let aura = CardDefinitionBuilder::new(CardId::new(), "Aura")
            .card_types(vec![Enchantment])
            .subtypes(vec![Subtype::Aura])
            .build();
        for d in [aura, probe()] {
            let i = g.create_object_from_definition(&d, A, Zone::Hand);
            excluded.push(g.object(i).unwrap().stable_id);
            g.push_to_stack(
                StackEntry::ability(src, B, ability(c, 0)).with_targets(vec![Target::Player(A)]),
            );
            resolve(&mut g);
        }
        assert_eq!(g.exile.len(), 5);
    }
    for p in [A, B, C] {
        for _ in 0..12 {
            g.create_object_from_definition(&body(), p, Zone::Library);
        }
        g.player_mut(p).unwrap().life = 5;
        g.player_mut(p).unwrap().add_poison(3);
    }
    let outside = g.create_object_from_definition(&probe(), A, Zone::OutsideGame);
    let side = g.object(outside).unwrap().stable_id;
    if c.id == 36022 {
        g.mark_player_lost(C).unwrap();
    }
    if c.id == 36027 {
        execute_effect(
            &mut g,
            &Effect::create_emblem(EmblemDescription::new("Legacy", "")),
            &mut EffectContext::new_default(src, B),
        )
        .unwrap();
        assert!(
            g.command_zone
                .iter()
                .any(|&i| g.object(i).unwrap().kind == ObjectKind::Emblem)
        );
    }
    if c.id == 36024 {
        let lock = CardDefinitionBuilder::new(CardId::new(), "Lock")
            .card_types(vec![Enchantment])
            .with_ability(Ability::static_ability(
                StaticAbility::players_cant_gain_life(),
            ))
            .build();
        g.create_object_from_definition(&lock, B, Zone::Battlefield);
        fire(&mut g, src, B, Effect::gain_life(1));
        assert_eq!(g.player(B).unwrap().life, 5);
    }
    let commander = g.create_object_from_definition(&body(), B, Zone::Battlefield);
    let leader = g.object(commander).unwrap().stable_id;
    if matches!(c.id, 36021 | 36028) {
        let kept = g.find_object_by_stable_id(one).unwrap();
        g.set_as_commander(kept, A);
        g.set_as_commander(commander, B);
        g.set_commander_damage_loss_enabled(true);
        g.record_commander_cast_from_command_zone_by(commander, B);
        g.record_commander_damage(A, commander, 9);
        assert_eq!(g.commander_cast_count(commander), 1);
        assert!(!g.player(A).unwrap().commander_damage.is_empty());
    }
    g.turn.active_player = B;
    main_phase(&mut g, B);
    g.push_to_stack(StackEntry::ability(src, B, ability(c, 2)));
    resolve(&mut g);
    assert!(g.restart_starting_procedure_pending());
    assert_eq!(g.turn.active_player, B);
    assert_eq!(g.turn_store.turn_order[0], B);
    assert!(g.stack.is_empty() && g.battlefield.is_empty());
    for p in [A, B, C] {
        let pl = g.player(p).unwrap();
        assert_eq!(pl.is_in_game(), p != C || c.id != 36022);
        if pl.is_in_game() {
            assert!(!pl.has_won && !pl.has_lost);
            assert_eq!(pl.life, 20);
            assert_eq!(pl.poison_counters, 0);
            assert_eq!(pl.hand.len(), 7);
        }
    }
    let zone = |g: &GameState, key| {
        g.object(g.find_object_by_stable_id(key).unwrap())
            .unwrap()
            .zone
    };
    if c.id == 36026 {
        assert_eq!(zone(&g, side), Zone::OutsideGame);
    }
    if c.id == 36027 {
        assert!(g.command_zone.is_empty());
    }
    if c.id == 36024 {
        assert_eq!(g.gain_life(B, 2), 2);
    }
    if matches!(c.id, 36021 | 36028) {
        assert_eq!(zone(&g, leader), Zone::Command);
        assert_eq!(g.commander_cast_count_for_player(B), 0);
        assert!(g.player(A).unwrap().commander_damage.is_empty());
    }
    for key in excluded {
        assert!(matches!(zone(&g, key), Zone::Library | Zone::Hand));
    }
    assert_eq!(zone(&g, one), Zone::Exile);
    assert_eq!(zone(&g, two), Zone::Exile);
    assert_eq!(g.exile.len(), 2);
    assert!(!g.pending_restart_battlefield_entries().is_empty());
    g.apply_pending_restart_battlefield_entries();
    g.complete_restart_starting_procedure();
    assert_eq!(g.battlefield.len(), 2);
    assert!(g.stack.is_empty());
    let id = g.find_object_by_stable_id(two).unwrap();
    for key in [one, two] {
        let oi = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(g.current_controller(oi), Some(B));
        assert_eq!(g.object(oi).unwrap().owner, A);
    }
    if c.id == 36020 {
        let mut h = g.clone();
        h.mark_player_lost(A).unwrap();
        assert!(h.find_object_by_stable_id(two).is_none());
        g.mark_player_lost(B).unwrap();
        assert_eq!(zone(&g, two), Zone::Exile);
        return;
    }
    assert!(g.is_tapped(id));
    g.establish_turn_start_continuous_control();
    ironsmith::turn::execute_untap_step(&mut g);
    assert!(!g.is_tapped(id));
    assert!(!g.is_summoning_sick(id));
    if c.id == 36018 {
        g.turn.phase = Phase::Beginning;
        g.turn.step = Some(Step::Upkeep);
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].object_id, id);
        resolve(&mut g);
        assert_eq!(g.player(B).unwrap().life, 22);
    }
    if c.id == 36025 {
        main_phase(&mut g, B);
        assert!(
            compute_legal_actions(&g, B)
                .unwrap()
                .iter()
                .any(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id))
        );
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        assert!(
            ironsmith::compute_legal_attackers(&g, &ironsmith::CombatState::default())
                .iter()
                .any(|a| a.creature == id)
        );
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "restart" => restart(c),
        "sorin" => sorin(c),
        "force" => force(c),
        _ => take_turn(c),
    }
}
