use super::*;
use ironsmith::{
    Ability, AbilityKind,
    CardType::*,
    CastingMethod, ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol,
    PlayerFilter, PriorityLoopState, PriorityResponse, StackEntry, StaticAbility, Step, Target,
    TriggerQueue, compute_legal_actions,
    decision::GameProgress,
    game_loop::{
        apply_decision_context_with_dm, apply_priority_response_with_dm,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    generate_step_trigger_events,
    triggers::{Trigger, check_delayed_triggers},
};
#[derive(Default)]
struct Pick {
    accept: bool,
    last: bool,
}
impl DecisionMaker for Pick {
    fn decide_order(&mut self, _: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        let mut order: Vec<_> = c.items.iter().map(|p| p.0).collect();
        if self.last {
            order.reverse();
        }
        order
    }
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        self.accept
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        c.requirements
            .iter()
            .flat_map(|r| r.legal_targets.iter().copied().take(r.min_targets))
            .collect()
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        let mut v: Vec<_> = c
            .options
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.index)
            .collect();
        if self.last && c.description.to_lowercase().contains("replacement") {
            v.reverse();
        }
        v.truncate(if self.accept { c.min.max(1) } else { c.min });
        v
    }
}
fn resolve(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn spell(e: Vec<Effect>) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Probe")
        .card_types(vec![Instant])
        .mana_cost(ManaCost::new())
        .with_spell_effect(e)
        .build()
}
fn upkeep(g: &mut GameState, p: PlayerId, dm: &mut Pick) {
    g.turn.turn_number += 1;
    g.turn.active_player = p;
    g.turn.priority_player = Some(p);
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    let event = generate_step_trigger_events(g).unwrap();
    let mut q = TriggerQueue::new();
    for t in check_delayed_triggers(g, &event) {
        q.add(t);
    }
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
}

fn rebound(c: &Case) {
    let key = c.scenario.as_str();
    let mut g = game();
    let mut dm = Pick::default();
    let body = CardDefinitionBuilder::new(CardId::new(), "Recipient")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(3, 4))
        .build();
    let opponent = g.create_object_from_definition(&body, B, Zone::Battlefield);
    let grave = g.create_object_from_definition(&body, A, Zone::Graveyard);
    if c.name == "Profound Journey" {
        // The first resolution removes the original target from the graveyard.
        g.create_object_from_definition(&body, A, Zone::Graveyard);
    }
    let own = g.create_object_from_definition(&body, A, Zone::Battlefield);
    for p in [A, B] {
        for _ in 0..4 {
            g.create_object_from_definition(&body, p, Zone::Library);
        }
    }
    let targets = match c.name.as_str() {
        "Artful Maneuver" | "Center Soul" | "Emerge Unscathed" | "Ephemerate"
        | "Distortion Strike" | "Prey's Vengeance" | "Taigam's Strike" | "Virulent Swipe" => {
            vec![Target::Object(own)]
        }
        "Blessed Reincarnation" | "Ojutai's Breath" | "Void Squall" => {
            vec![Target::Object(opponent)]
        }
        "Recurring Insight" | "Consuming Vapors" | "Staggershock" => vec![Target::Player(B)],
        "Profound Journey" => vec![Target::Object(grave)],
        _ => vec![],
    };
    let d = if c.name == "Cast Through Time" {
        g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        spell(vec![Effect::gain_life(1)])
    } else {
        c.def.clone()
    };
    let id = g.create_object_from_definition(&d, A, Zone::Stack);
    let stable = g.object(id).unwrap().stable_id;
    let zone = |g: &GameState| {
        g.object(g.find_object_by_stable_id(stable).unwrap())
            .unwrap()
            .zone
    };
    g.push_to_stack(StackEntry::new(id, A).with_targets(targets));
    resolve(&mut g, &mut dm);
    assert_eq!(zone(&g), Zone::Exile);
    if key == "stifle" {
        if c.name == "Emerge Unscathed" {
            // Clear the initial protection before targeting the creature again.
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(Step::Cleanup);
            ironsmith::turn::execute_cleanup_step(&mut g);
            g.refresh_continuous_state().unwrap();
        }
        upkeep(&mut g, B, &mut dm);
        assert!(g.stack.is_empty());
        upkeep(&mut g, A, &mut dm);
        assert_eq!(g.stack.len(), 1);
        for counter in [false, true] {
            let mut h = g.clone();
            if counter {
                let t = h.stack[0].target_id();
                let r = h.create_object_from_definition(
                    &spell(vec![Effect::counter_activated_or_triggered_ability()]),
                    B,
                    Zone::Stack,
                );
                h.push_to_stack(StackEntry::new(r, B).with_targets(vec![Target::Object(t)]));
            }
            resolve(&mut h, &mut dm);
            assert!(h.stack.is_empty());
            assert_eq!(zone(&h), Zone::Exile);
            upkeep(&mut h, A, &mut dm);
            assert!(h.stack.is_empty());
        }
        dm.accept = true;
        resolve(&mut g, &mut dm);
        assert_eq!(zone(&g), Zone::Stack);
    } else {
        let other =
            super::subject(&json!({"route":"ojutai-s-summons","faces":["Ojutai's Summons"]}))
                .remove(0);
        let second = g.create_object_from_definition(&other, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(second, A));
        resolve(&mut g, &mut dm);
        upkeep(&mut g, B, &mut dm);
        assert!(g.stack.is_empty());
        let law = super::subject(&json!({"route":"rule-of-law","faces":["Rule of Law"]})).remove(0);
        let mut order = vec![];
        for reverse in [true, false] {
            let mut h = g.clone();
            dm.last = reverse;
            dm.accept = true;
            upkeep(&mut h, A, &mut dm);
            assert_eq!(h.stack.len(), 2);
            assert!(h.stack.iter().all(|e| e.is_ability));
            let mut restricted = h.clone();
            restricted.create_object_from_definition(&law, B, Zone::Battlefield);
            for t in [&mut h, &mut restricted] {
                resolve(t, &mut dm);
                assert_eq!(t.stack.len(), 2);
                assert!(!t.stack[1].is_ability);
                resolve(t, &mut dm);
                assert_eq!(t.stack.len(), 1);
                assert!(t.stack[0].is_ability);
            }
            order.push(zone(&h));
            resolve(&mut restricted, &mut dm);
            assert!(
                restricted.stack.is_empty(),
                "Rule of Law should prevent the second cast"
            );
            resolve(&mut h, &mut dm);
            assert_eq!(h.stack.len(), 1);
            assert!(!h.stack[0].is_ability);
            resolve(&mut h, &mut dm);
            assert_eq!(zone(&h), Zone::Graveyard);
        }
        assert_ne!(
            order[0], order[1],
            "controller orders both rebound triggers"
        );
    }
}
use ironsmith::{
    EffectContext, EffectExecutor,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, OrderContext, SelectOptionsContext, TargetsContext},
    game_loop::CastStage,
    object::AttachmentTarget,
};
use serde_json::json;
fn phase(g: &mut GameState, p: PlayerId, main: bool, dm: &mut Pick) {
    g.turn.active_player = p;
    g.turn.priority_player = Some(p);
    if main {
        g.turn.phase = Phase::FirstMain;
        g.turn.step = None;
        g.mark_main_phase_started();
    } else {
        g.turn.phase = Phase::Ending;
        g.turn.step = Some(Step::End);
    }
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
}
fn sba(g: &mut GameState) {
    ironsmith::rules::state_based::apply_state_based_actions_with(g, &mut First).unwrap();
}
fn paradigm(c: &Case) {
    let mut g = game();
    let mut dm = Pick::default();
    let body = CardDefinitionBuilder::new(CardId::new(), "Stand-in")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Generic(4)]]))
        .build();
    for _ in 0..6 {
        g.create_object_from_definition(&body, A, Zone::Library);
    }
    let corpse = g.create_object_from_definition(&body, A, Zone::Graveyard);
    g.create_object_from_definition(&body, A, Zone::Graveyard);
    let own = g.create_object_from_definition(&body, A, Zone::Battlefield);
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let stable = g.object(id).unwrap().stable_id;
    let targets = match c.name.as_str() {
        "Decorum Dissertation" => vec![Target::Player(A)],
        "Echocasting Symposium" => vec![Target::Player(A), Target::Object(own)],
        "Restoration Seminar" => vec![Target::Object(corpse)],
        _ => vec![],
    };
    g.push_to_stack(StackEntry::new(id, A).with_targets(targets));
    resolve(&mut g, &mut dm);
    let exiled = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(exiled).unwrap().zone, Zone::Exile);
    if c.scenario == "remove" {
        g.move_object_by_effect(exiled, Zone::Graveyard).unwrap();
    }
    for accept in [false, true] {
        g.next_turn();
        phase(&mut g, B, true, &mut dm);
        assert!(g.stack.is_empty());
        g.next_turn();
        phase(&mut g, A, true, &mut dm);
        assert_eq!(g.stack.len(), 1);
        dm.accept = accept;
        resolve(&mut g, &mut dm);
        sba(&mut g);
        if accept {
            assert_eq!(g.stack.len(), 1);
            let copy = g.object(g.stack[0].object_id).unwrap();
            assert_eq!(copy.name, c.name);
            assert_ne!(copy.stable_id, stable);
        } else {
            assert!(g.stack.is_empty());
            assert!(g.exile.iter().all(|i| {
                let o = g.object(*i).unwrap();
                o.name != c.name || o.stable_id == stable
            }));
        }
    }
}
fn fund(g: &mut GameState, price: &str) {
    for part in price.split('}').filter(|s| !s.is_empty()) {
        let (symbol, n) = match &part[1..] {
            "W" => (ManaSymbol::White, 1),
            "U" => (ManaSymbol::Blue, 1),
            "B" => (ManaSymbol::Black, 1),
            "R" => (ManaSymbol::Red, 1),
            "G" => (ManaSymbol::Green, 1),
            "X" => continue,
            n => (ManaSymbol::Colorless, n.parse().unwrap()),
        };
        g.player_mut(A).unwrap().mana_pool.add(symbol, n);
    }
}
fn alternate(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A).unwrap().into_iter().find(|a| {
        matches!(a,LegalAction::CastSpell{
        spell_id,casting_method:CastingMethod::Alternative(_),..} if *spell_id==id)
    })
}

fn announce(g: &mut GameState, a: LegalAction) {
    let method = match &a {
        LegalAction::CastSpell { casting_method, .. } => Some(casting_method.clone()),
        _ => None,
    };
    let mut q = TriggerQueue::new();
    let mut state = PriorityLoopState::new(g.players_in_game());
    let dm = &mut First;
    let mut progress = apply_priority_response_with_dm(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(a),
        dm,
    )
    .unwrap();
    for _ in 0..28 {
        if state.pending_method_selection.is_none()
            && state.pending_activation.is_none()
            && state.pending_cast.is_none()
        {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("interrupted alternative price")
        };
        progress = if let Some(options) = &state.pending_method_selection {
            let index = options
                .available_methods
                .iter()
                .position(|opt| Some(&opt.method) == method.as_ref())
                .unwrap();
            apply_priority_response_with_dm(
                g,
                &mut q,
                &mut state,
                &PriorityResponse::CastingMethodChoice(index),
                dm,
            )
        } else if state
            .pending_cast
            .as_ref()
            .is_some_and(|p| p.stage == CastStage::ChoosingOptionalCosts)
        {
            let choice = vec![];
            apply_priority_response_with_dm(
                g,
                &mut q,
                &mut state,
                &PriorityResponse::OptionalCosts(choice),
                dm,
            )
        } else {
            apply_decision_context_with_dm(g, &mut q, &mut state, &ctx, dm)
        }
        .unwrap();
    }
    assert!(
        state.pending_method_selection.is_none()
            && state.pending_activation.is_none()
            && state.pending_cast.is_none()
    );
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
}

fn impending(c: &Case) {
    let mut parts = c.scenario.split(':');
    let test = parts.next().unwrap();
    let n: u32 = parts.next().unwrap().parse().unwrap();
    let mut g = game();
    let mut dm = Pick::default();
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let stable = g.object(id).unwrap().stable_id;
    fund(&mut g, parts.next().unwrap());
    if test == "timing" {
        g.turn.active_player = B;
        assert!(alternate(&g, id).is_none());
        g.turn.active_player = A;
        let mut h = g.clone();
        let other = h.create_object_from_definition(&spell(vec![]), B, Zone::Stack);
        h.push_to_stack(StackEntry::new(other, B));
        assert!(alternate(&h, id).is_none());
    }
    let a = alternate(&g, id).expect("impending offered");
    announce(&mut g, a);
    let cast = g.stack[0].object_id;
    assert!(g.object(cast).unwrap().card_types.contains(&Creature));
    if test == "counter" {
        let mut h = g.clone();
        let src = creature(&mut h, "Counter source", 2, 2);
        h.push_to_stack(StackEntry::ability(
            src,
            A,
            vec![Effect::counter(ChooseSpec::SpecificObject(cast))],
        ));
        resolve(&mut h, &mut dm);
        assert!(h.stack.is_empty());
        assert_eq!(
            h.object(h.find_object_by_stable_id(stable).unwrap())
                .unwrap()
                .zone,
            Zone::Graveyard
        );
    }
    resolve(&mut g, &mut dm);
    let id = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.battlefield.contains(&id));
    assert_eq!(g.counter_count(id, CounterType::Time), n);
    assert!(!g.current_is_creature(id));
    if test == "copy" {
        ironsmith::effects::CreateTokenCopyEffect::one(ChooseSpec::SpecificObject(id))
            .execute(&mut g, &mut EffectContext::new_default(id, A))
            .unwrap();
        let copy = *g
            .battlefield
            .iter()
            .find(|&&obj| obj != id && g.object(obj).unwrap().name == c.name)
            .unwrap();
        assert_eq!(g.counter_count(copy, CounterType::Time), 0);
        assert!(g.current_is_creature(copy));
    }
    if test == "clock" {
        for _ in 0..5 {
            g.create_object_from_definition(&spell(vec![Effect::gain_life(1)]), A, Zone::Library);
        }
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
        assert_eq!(
            g.stack.len(),
            1,
            "resolve the Overlord's ETB before the end step"
        );
        resolve(&mut g, &mut dm);
        assert_eq!(g.counter_count(id, CounterType::Time), n);
        for count in (1..=n).rev() {
            phase(&mut g, A, false, &mut dm);
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g, &mut dm);
            assert_eq!(g.counter_count(id, CounterType::Time), count - 1);
            assert_eq!(g.current_is_creature(id), count == 1);
            g.next_turn();
            phase(&mut g, B, false, &mut dm);
            assert!(g.stack.is_empty());
            g.next_turn();
        }
    }
}
fn skip(c: &Case) {
    let mut g = game();
    let mut dm = Pick::default();
    let hate = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let mut normal = g.clone();
    normal.next_turn();
    assert_eq!(normal.turn.active_player, B);
    assert!(!normal.player_has_begun_extra_turn_this_game(B));
    let src = creature(&mut g, "Turn source", 2, 2);
    g.push_to_stack(StackEntry::ability(
        src,
        A,
        vec![Effect::extra_turn_player(PlayerFilter::Specific(B))],
    ));
    resolve(&mut g, &mut dm);
    assert_eq!(g.turn_store.extra_turns, vec![B]);
    let mut h = g.clone();
    h.move_object_by_effect(hate, Zone::Graveyard).unwrap();
    h.next_turn();
    assert_eq!(h.turn.active_player, B);
    assert!(h.player_has_begun_extra_turn_this_game(B));
    g.next_turn();
    assert_eq!(g.turn.active_player, B);
    assert!(!g.player_has_begun_extra_turn_this_game(B));
    assert!(g.turn_store.extra_turns.is_empty());
}
fn sequence(c: &Case) {
    let (num, owners, order): (usize, &[usize], &[usize]) = match c.id {
        38864 => (4, &[0], &[0, 1, 0, 2, 0, 3, 0, 0, 1]),
        38865 => (3, &[1, 2], &[0, 1, 2, 1, 2, 1, 2]),
        38866 => (2, &[0, 1], &[0, 1, 0, 1, 0, 1, 0]),
        38867 => (2, &[0], &[0, 1, 0, 0, 1, 0, 0, 1]),
        38869 => (2, &[0, 0], &[0, 1, 0, 0, 0, 1, 0, 0, 0]),
        _ => unreachable!(),
    };
    let mut g = GameState::new((0..num).map(|i| format!("Player {i}")).collect(), 20);
    let mut dm = Pick::default();
    let mut sources = vec![];
    for &owner in owners {
        let i = g.create_object_from_definition(
            &c.def,
            PlayerId::from_index(owner as _),
            Zone::Battlefield,
        );
        g.add_counters(i, CounterType::Level, 7).unwrap();
        sources.push(i);
    }
    for &p in order {
        let active = PlayerId::from_index(p as _);
        assert_eq!(g.turn.active_player, active);
        phase(&mut g, active, false, &mut dm);
        assert_eq!(g.stack.len(), owners.iter().filter(|&&o| o != p).count());
        while !g.stack.is_empty() {
            resolve(&mut g, &mut dm);
        }
        g.next_turn();
    }
    if c.id == 38866 {
        for id in sources {
            g.move_object_by_effect(id, Zone::Graveyard).unwrap();
        }
        g.next_turn();
        assert_eq!(g.turn.active_player, B);
    }
}
fn ability(g: &GameState, id: ObjectId, triggered: bool, last: bool) -> StackEntry {
    let mut programs = g
        .current_abilities(id)
        .unwrap()
        .into_iter()
        .filter_map(|a| match a.kind {
            AbilityKind::Triggered(t) if triggered => Some(t.effects),
            AbilityKind::Activated(a) if !triggered => Some(a.effects),
            _ => None,
        });
    let program = if last {
        programs.last()
    } else {
        programs.next()
    }
    .unwrap();
    StackEntry::ability(id, A, program)
}
fn blink(c: &Case) {
    let mut g = game();
    let mut dm = Pick {
        accept: true,
        last: false,
    };
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let watch = CardDefinitionBuilder::new(CardId::new(), "End watcher")
        .card_types(vec![Creature, Artifact])
        .power_toughness(PowerToughness::fixed(3, 3))
        .with_ability(Ability::triggered(
            Trigger::beginning_of_end_step(PlayerFilter::Any),
            vec![Effect::gain_life(1)],
        ))
        .build();
    let id = g.create_object_from_definition(&watch, A, Zone::Battlefield);
    let stable = g.object(id).unwrap().stable_id;
    let mut h = g.clone();
    phase(&mut h, A, false, &mut dm);
    assert!(h.stack.iter().any(|e| e.object_id == id));
    g.push_to_stack(ability(&g, src, c.id != 66861, false).with_targets(vec![Target::Object(id)]));
    resolve(&mut g, &mut dm);
    assert_eq!(
        g.object(g.find_object_by_stable_id(stable).unwrap())
            .unwrap()
            .zone,
        Zone::Exile
    );
    phase(&mut g, A, false, &mut dm);
    assert_eq!(g.stack.len(), 1);
    resolve(&mut g, &mut dm);
    let back = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.battlefield.contains(&back));
    assert_ne!(back, id);
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    assert!(q.entries.iter().all(|e| e.source != back));
    g.next_turn();
    phase(&mut g, B, false, &mut dm);
    assert!(g.stack.iter().any(|e| e.object_id == back));
}
use ironsmith::{
    TurnRunner, TurnRunnerState, Until,
    combat_state::{AttackTarget, AttackerInfo, CombatState},
};
fn combat(g: &mut GameState, id: ObjectId) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareBlockers);
    let mut combat = CombatState::default();
    combat.attackers.push(AttackerInfo {
        creature: id,
        target: AttackTarget::Player(B),
    });
    g.combat = Some(combat);
}
fn end(c: &Case) {
    let mut g = game();
    let mut dm = Pick {
        accept: true,
        last: false,
    };
    let protected = CardDefinitionBuilder::new(CardId::new(), "Copy source")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .with_ability(Ability::static_ability(StaticAbility::indestructible()))
        .build();
    let src = g.create_object_from_definition(&protected, A, Zone::Battlefield);
    g.push_to_stack(StackEntry::ability(
        src,
        A,
        vec![Effect::new(
            ironsmith::effects::CreateTokenCopyEffect::one(ChooseSpec::SpecificObject(src))
                .exile_at_next_end_step(true),
        )],
    ));
    resolve(&mut g, &mut dm);
    let token = *g.battlefield.iter().find(|&&i| i != src).unwrap();
    let mut control = g.clone();
    phase(&mut control, A, false, &mut dm);
    assert_eq!(control.stack.len(), 1);
    resolve(&mut control, &mut dm);
    assert!(!control.battlefield.contains(&token));
    let other = CardDefinitionBuilder::new(CardId::new(), "Can't counter")
        .card_types(vec![Instant])
        .with_ability(Ability::static_ability(StaticAbility::uncounterable()))
        .with_spell_effect(vec![Effect::gain_life(5)])
        .build();
    let sorcery = matches!(c.name.as_str(), "Day's Undoing" | "Ultima");
    let mut runner = TurnRunner::from_state_for_sync(if sorcery {
        TurnRunnerState::FirstMainPriority
    } else {
        TurnRunnerState::DeclareBlockersPriority
    });
    let mut underneath = None;
    if !sorcery {
        combat(&mut g, src);
        *runner.combat_mut() = g.combat.clone().unwrap();
        let i = g.create_object_from_definition(&other, B, Zone::Stack);
        underneath = Some(g.object(i).unwrap().stable_id);
        g.push_to_stack(StackEntry::new(i, B));
        g.push_to_stack(StackEntry::ability(src, A, vec![Effect::gain_life(2)]));
    }
    if matches!(
        c.name.as_str(),
        "Obeka, Brute Chronologist" | "Sundial of the Infinite"
    ) {
        let i = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        g.push_to_stack(ability(&g, i, false, false));
    } else {
        let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(id, A));
    }
    let collateral = creature(&mut g, "Collateral", 1, 1);
    for _ in 0..8 {
        g.create_object_from_definition(&protected, A, Zone::Library);
        g.create_object_from_definition(&protected, B, Zone::Library);
    }
    g.mark_damage(src, 1);
    resolve(&mut g, &mut dm);
    assert!(g.stack.is_empty());
    assert!(g.turn_store.end_turn_procedure_pending);
    assert_eq!(g.battlefield.contains(&collateral), c.name != "Ultima");
    if let Some(key) = underneath {
        assert_eq!(
            g.object(g.find_object_by_stable_id(key).unwrap())
                .unwrap()
                .zone,
            Zone::Exile
        );
    }
    let mut q = TriggerQueue::new();
    runner.advance(&mut g, &mut q).unwrap();
    assert!(runner.combat().attackers.is_empty());
    assert_eq!(g.turn.step, Some(Step::Cleanup));
    assert!(g.stack.is_empty());
    assert!(g.battlefield.contains(&token));
    ironsmith::turn::execute_cleanup_step(&mut g);
    assert_eq!(g.damage_on(src), 0);
    g.next_turn();
    phase(&mut g, B, false, &mut dm);
    assert_eq!(g.stack.len(), 1);
    resolve(&mut g, &mut dm);
    assert!(!g.battlefield.contains(&token));
}
fn destroy(g: &mut GameState, id: ObjectId) {
    g.push_to_stack(StackEntry::ability(
        id,
        A,
        vec![Effect::destroy(ChooseSpec::SpecificObject(id))],
    ));
    resolve(g, &mut Pick::default());
}
// Regenerate installs one-shot replacements in the effect store.
fn shields(g: &GameState, id: ObjectId) -> usize {
    g.effect_store
        .replacement_effects
        .effects()
        .iter()
        .filter(|r| {
            r.source == id
                && r.matcher
                    .as_ref()
                    .is_some_and(|m| m.is_regeneration_shield())
        })
        .count()
}
fn regen(c: &Case) {
    let mut g = game();
    let mut dm = Pick::default();
    let mut id = creature(&mut g, "Subject", 2, 3);
    let other = creature(&mut g, "Other", 2, 3);
    let mut body = CardDefinitionBuilder::new(CardId::new(), "Recipient")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(3, 3))
        .build();
    g.create_object_from_definition(&body, A, Zone::Library);
    if c.id == 15959 {
        id = g.create_object_from_definition(&body, B, Zone::Battlefield);
    }
    if c.id == 52957 {
        for t in [Artifact, Creature, Enchantment, Land, Planeswalker] {
            let mut h = g.clone();
            body.card.card_types = vec![t];
            let v = h.create_object_from_definition(&body, A, Zone::Battlefield);
            h.mark_damage(v, 1);
            let s = h.create_object_from_definition(&c.def, A, Zone::Stack);
            h.push_to_stack(StackEntry::new(s, A).with_targets(vec![Target::Object(v)]));
            resolve(&mut h, &mut dm);
            assert!(!h.is_tapped(v));
            destroy(&mut h, v);
            assert!(h.battlefield.contains(&v));
            assert!(h.is_tapped(v));
            assert_eq!(h.damage_on(v), 0);
        }
        return;
    }
    let entry = if matches!(c.id, 15344 | 15959) {
        let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
        StackEntry::new(s, A).with_targets(vec![Target::Object(id)])
    } else {
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        match c.id {
            69874..=69877 => {
                assert!(g.attach_object_to_target(src, AttachmentTarget::Object(id)));
                let a = ability(&g, id, false, false);
                if c.id == 69877 {
                    g.move_object_by_effect(src, Zone::Graveyard).unwrap();
                }
                a
            }
            39754 | 28102 | 28103 => {
                let mut a = ability(&g, src, false, false);
                g.move_object_by_effect(src, Zone::Graveyard).unwrap();
                if c.id != 39754 {
                    a = a.with_targets(vec![Target::Object(id)]);
                }
                if c.id == 28102 {
                    g.mark_damage(id, 2);
                }
                a
            }
            _ => {
                id = src;
                if c.id == 61701 {
                    StackEntry::ability(
                        other,
                        A,
                        vec![Effect::regenerate(
                            ChooseSpec::SpecificObject(id),
                            Until::EndOfTurn,
                        )],
                    )
                } else {
                    ability(&g, id, false, c.id == 59604)
                }
            }
        }
    };
    if c.id == 59604 {
        combat(&mut g, id);
    }
    if matches!(c.id, 14474 | 69876) {
        let mut h = g.clone();
        h.push_to_stack(entry.clone());
        destroy(&mut h, id);
        resolve(&mut h, &mut dm);
        assert!(!h.battlefield.contains(&id));
    }
    g.push_to_stack(entry);
    assert_eq!(shields(&g, id), 0);
    resolve(&mut g, &mut dm);
    if c.id == 28102 {
        assert_eq!(g.counter_count(id, CounterType::MinusOneMinusOne), 1);
        sba(&mut g);
        assert!(g.battlefield.contains(&id));
        assert!(g.is_tapped(id));
        assert_eq!(g.damage_on(id), 0);
        return;
    }
    assert_eq!(shields(&g, id), 1);
    assert!(!g.is_tapped(id));
    if c.id == 15344 {
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
    }
    if c.id == 15959 {
        assert_eq!(g.current_controller(id).unwrap(), B);
    }
    if c.id == 61700 {
        let mut h = g.clone();
        phase(&mut h, A, false, &mut dm);
        while !h.stack.is_empty() {
            resolve(&mut h, &mut dm);
        }
        assert_eq!(h.battlefield.len(), g.battlefield.len());
    }
    if matches!(c.id, 14472 | 69874 | 28103 | 39754) {
        let mut h = g.clone();
        ironsmith::turn::execute_cleanup_step(&mut h);
        assert_eq!(shields(&h, id), 0);
        destroy(&mut h, id);
        assert!(!h.battlefield.contains(&id));
        if c.id == 39754 {
            assert_eq!(shields(&h, other), 0);
        }
    }
    if matches!(c.id, 14472 | 69874 | 14473 | 69875) {
        let toughness = g.current_toughness(id).unwrap();
        for (damage, touch) in [(toughness, true), (1, true), (toughness, false)] {
            let mut h = g.clone();
            h.mark_damage(id, damage as _);
            if touch {
                h.mark_deathtouch_damage_since_sba(id);
            }
            sba(&mut h);
            assert!(h.battlefield.contains(&id));
            assert!(h.is_tapped(id));
            assert_eq!(shields(&h, id), 0);
            assert_eq!(h.damage_on(id), 0);
        }
        for effect in [
            Effect::sacrifice_source(),
            Effect::pump(
                0,
                -toughness,
                ChooseSpec::SpecificObject(id),
                Until::EndOfTurn,
            ),
        ] {
            let mut h = g.clone();
            h.push_to_stack(StackEntry::ability(id, A, vec![effect]));
            resolve(&mut h, &mut dm);
            sba(&mut h);
            assert!(!h.battlefield.contains(&id));
        }
    }
    g.mark_damage(id, 1);
    destroy(&mut g, id);
    assert!(g.battlefield.contains(&id));
    assert_eq!(shields(&g, id), 0);
    assert!(g.is_tapped(id));
    assert_eq!(g.damage_on(id), 0);
    match c.id {
        59604 => assert!(g.combat.as_ref().unwrap().attackers.is_empty()),
        39754 => {
            assert_eq!(shields(&g, other), 1);
            destroy(&mut g, other);
            assert!(g.battlefield.contains(&other));
            assert_eq!(shields(&g, other), 0);
        }
        15959 => {
            assert_eq!(g.current_controller(id).unwrap(), A);
            ironsmith::turn::execute_cleanup_step(&mut g);
            g.next_turn();
            assert_eq!(g.current_controller(id).unwrap(), A);
        }
        15344 => assert_eq!(g.player(A).unwrap().hand.len(), 1),
        61700 | 61701 => {
            assert_eq!(
                g.regenerated_this_turn_count(id),
                1,
                "used shield must count as regeneration"
            );
            let n = g.battlefield.len();
            phase(&mut g, A, false, &mut dm);
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g, &mut dm);
            assert_eq!(g.battlefield.len(), n + 1);
        }
        _ => {}
    }
    destroy(&mut g, id);
    assert!(!g.battlefield.contains(&id));
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "order" | "stifle" => rebound(c),
        "decline" | "remove" => paradigm(c),
        "sequence" => sequence(c),
        "skip" => skip(c),
        "blink" => blink(c),
        "end" => end(c),
        "regen" => regen(c),
        _ => impending(c),
    }
}
