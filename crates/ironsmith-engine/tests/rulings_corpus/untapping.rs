//! Keep skipped steps, failed untap attempts, and successful untaps distinct.
use super::*;
use ironsmith::{
    Ability, AbilityKind, AttackTarget, AttackerInfo,
    CardType::*,
    ChooseSpec, CombatState, DecisionMaker, Effect, ManaCost, ManaSymbol, PlayerFilter, StackEntry,
    StaticAbility, Step, Subtype, Target, TriggerQueue, TurnRunner, TurnRunnerState,
    decisions::context::{BooleanContext, SelectObjectsContext, TargetsContext},
    effects::ExertCostEffect,
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    triggers::Trigger,
    turn::execute_untap_step,
};
#[derive(Default)]
struct Pick {
    decline: bool,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        !self.decline
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|i| i.legal)
            .take(if self.decline { 0 } else { 1 })
            .map(|i| i.id)
            .collect()
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        c.requirements
            .iter()
            .flat_map(|r| r.legal_targets.iter().take(r.min_targets.max(1)).copied())
            .collect()
    }
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Pick::default())
        .unwrap()
        .expect_complete();
}
fn pending(g: &mut GameState, src: ObjectId) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == src);
    q
}
fn stack(g: &mut GameState, q: &mut TriggerQueue) {
    put_triggers_on_stack_with_dm(g, q, &mut Pick::default()).unwrap();
}
fn effect(g: &mut GameState, id: ObjectId, e: Effect) {
    let p = g.current_controller(id).unwrap();
    g.push_to_stack(StackEntry::ability(id, p, vec![e]));
    resolve(g);
}
fn thaw(g: &mut GameState, id: ObjectId) {
    effect(g, id, Effect::untap(ChooseSpec::SpecificObject(id)));
    assert!(!g.is_tapped(id));
}
fn step(g: &mut GameState, p: PlayerId) {
    g.next_turn();
    if g.turn.active_player != p {
        g.next_turn();
    }
    assert_eq!(g.turn.active_player, p);
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Untap);
    execute_untap_step(g);
}
fn body(g: &mut GameState, p: PlayerId, t: CardType) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Subject")
        .card_types(vec![t])
        .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Green]]))
        .power_toughness(PowerToughness::fixed(2, 5))
        .build();
    g.create_object_from_definition(&d, p, Zone::Battlefield)
}
fn cards(g: &mut GameState) {
    for _ in 0..5 {
        let d = CardDefinitionBuilder::new(CardId::new(), "Draw")
            .card_types(vec![Instant])
            .build();
        g.create_object_from_definition(&d, A, Zone::Library);
    }
}
fn program(c: &Case, id: ObjectId) -> StackEntry {
    let (triggered, last) = match c.id {
        1301
        | 5287..=5289
        | 20184
        | 20185
        | 31653
        | 60004
        | 65283
        | 65286
        | 16705
        | 20981
        | 32080
        | 32081
        | 32083
        | 48899
        | 55322..=55325
        | 2856
        | 2857
        | 53658 => (false, false),
        35784 => (false, true),
        _ => (true, true),
    };
    let mut programs = c.def.abilities.iter().filter_map(|a| match &a.kind {
        AbilityKind::Triggered(t) if triggered => Some(t.effects.clone()),
        AbilityKind::Activated(a) if !triggered => Some(a.effects.clone()),
        _ => None,
    });
    let e = if c.id == 18019 {
        c.def
            .abilities
            .iter()
            .filter_map(|a| match &a.kind {
                AbilityKind::Activated(a) => Some(a.effects.clone()),
                _ => None,
            })
            .nth(1)
    } else if last {
        programs.last()
    } else {
        programs.next()
    }
    .unwrap();
    StackEntry::ability(id, A, e)
}
fn entry(g: &mut GameState, c: &Case, targets: Vec<Target>) -> StackEntry {
    let d = if c.id == 51203 {
        c.faces.last().unwrap()
    } else {
        &c.def
    };
    let e = if d.card.is_instant() || d.card.is_sorcery() {
        let id = g.create_object_from_definition(d, A, Zone::Stack);
        StackEntry::new(id, A)
    } else {
        let id = g.create_object_from_definition(d, A, Zone::Battlefield);
        if c.id == 3169 {
            g.mark_mutated(id);
        }
        let e = program(c, id);
        if c.id == 60004 {
            g.move_object_by_effect(id, Zone::Graveyard).unwrap();
        }
        e
    };
    e.with_targets(targets)
}
fn attacking(g: &mut GameState, id: ObjectId) {
    let mut combat = CombatState::default();
    combat.attackers.push(AttackerInfo {
        creature: id,
        target: AttackTarget::Player(A),
    });
    g.combat = Some(combat);
}
fn freeze(c: &Case) {
    let key = c.scenario.as_str();
    let mut g = game();
    cards(&mut g);
    let target = body(&mut g, B, if c.id == 10775 { Land } else { Creature });
    let control = body(&mut g, B, Creature);
    g.tap(control);
    let mut ts = vec![Target::Object(target)];
    if c.id == 10775 {
        ts.insert(0, Target::Object(control));
    }
    let mut illegal = None;
    if key == "partial" {
        let other = body(&mut g, B, Creature);
        ts.push(Target::Object(other));
        illegal = Some(other);
    }
    if matches!(c.id, 57582..=57584) {
        let d = CardDefinitionBuilder::new(CardId::new(), "Mastery")
            .card_types(vec![Instant])
            .build();
        for _ in 0..2 {
            g.create_object_from_definition(&d, A, Zone::Graveyard);
        }
    }
    let large = creature(&mut g, "Ferocious", 4, 5);
    if matches!(key, "freeze" | "change" | "stack") {
        g.tap(target);
    }
    for _ in 0..if key == "stack" { 2 } else { 1 } {
        let e = entry(&mut g, c, ts.clone());
        let e = if matches!(c.id, 32206 | 32207 | 32209) {
            e.with_x(1)
        } else {
            e
        };
        g.push_to_stack(e);
        if let Some(x) = illegal {
            g.move_object_by_effect(x, Zone::Exile).unwrap();
        }
        if matches!(c.id, 39651 | 39652 | 51323 | 51324) {
            g.player_mut(A)
                .unwrap()
                .mana_pool
                .add(ManaSymbol::Colorless, if c.id < 50000 { 8 } else { 1 });
        }
        if key == "ferocious" {
            let mut h = g.clone();
            h.move_object_by_effect(large, Zone::Hand).unwrap();
            resolve(&mut h);
            assert!(h.is_tapped(target));
            creature(&mut h, "Late", 5, 5);
            step(&mut h, B);
            assert!(!h.is_tapped(target));
        }
        resolve(&mut g);
    }
    if key == "ferocious" {
        g.move_object_by_effect(large, Zone::Graveyard).unwrap();
    }
    if matches!(c.id, 31653 | 36398 | 59853 | 60004) {
        assert!(!g.is_tapped(target));
    } else if key != "expire" {
        assert!(g.is_tapped(target));
    }
    if key == "expire" {
        if !g.is_tapped(target) {
            g.tap(target);
        }
        let mut h = g.clone();
        thaw(&mut h, target);
        step(&mut h, B);
        h.tap(target);
        step(&mut h, B);
        assert!(!h.is_tapped(target), "restriction already spent");
    }
    let p = if key == "change" {
        g.set_current_controller(target, A).unwrap();
        A
    } else {
        B
    };
    let witness = body(&mut g, p, Creature);
    g.tap(witness);
    step(&mut g, p);
    assert!(!g.is_tapped(witness));
    assert!(g.is_tapped(target), "first applicable untap");
    if c.id == 65717 {
        step(&mut g, p);
        assert!(g.is_tapped(target));
    }
    step(&mut g, p);
    assert!(!g.is_tapped(target), "restriction must expire");
}
fn persistent(c: &Case) {
    let mut g = game();
    let category = c.scenario.as_str();
    let victim = body(
        &mut g,
        B,
        if matches!(c.id, 48899 | 55322..=55325) {
            Artifact
        } else {
            Creature
        },
    );
    if category == "aura" {
        let aura = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        g.tap(victim);
        assert!(g.attach_object_to_target(aura, AttachmentTarget::Object(victim)));
        step(&mut g, B);
        assert!(g.is_tapped(victim));
        thaw(&mut g, victim);
        ironsmith::rules::state_based::apply_state_based_actions_with(
            &mut g,
            &mut ironsmith::decision::SelectFirstDecisionMaker,
        )
        .unwrap();
        if c.id == 27220 {
            assert!(!g.battlefield.contains(&aura));
        } else {
            assert!(g.battlefield.contains(&aura));
            g.tap(victim);
            step(&mut g, B);
            assert!(g.is_tapped(victim));
        }
        return;
    }
    if matches!(c.id, 32080 | 32081 | 32083) {
        attacking(&mut g, victim);
    }
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    if category == "tether" {
        g.tap(src);
    } else if !matches!(c.id, 58610 | 68552) {
        g.tap(victim);
    }
    g.push_to_stack(
        program(c, src)
            .with_x(4)
            .with_targets(vec![Target::Object(victim)]),
    );
    if matches!(c.id, 58610 | 68552) {
        g.set_current_controller(src, B).unwrap();
    }
    if c.id == 20981 {
        thaw(&mut g, src);
    }
    resolve(&mut g);
    assert!(g.is_tapped(victim));
    if matches!(c.id, 58610 | 68552 | 20981) {
        step(&mut g, B);
        assert!(!g.is_tapped(victim));
        return;
    }
    let mut end = g.clone();
    end.move_object_by_effect(src, Zone::Graveyard).unwrap();
    assert!(end.is_tapped(victim));
    step(&mut end, B);
    assert!(!end.is_tapped(victim));
    if category == "tether" {
        let mut h = g.clone();
        thaw(&mut h, src);
        assert!(h.is_tapped(victim));
        step(&mut h, B);
        assert!(!h.is_tapped(victim));
    }
    let p = if matches!(c.id, 32080 | 55324 | 55325 | 58609 | 68551) {
        g.set_current_controller(victim, A).unwrap();
        A
    } else {
        B
    };
    thaw(&mut g, victim);
    g.tap(victim);
    step(&mut g, p);
    assert!(g.is_tapped(victim));
    if c.id == 55324 {
        assert!(!g.is_tapped(src));
        step(&mut g, p);
        assert!(!g.is_tapped(victim));
    }
}
fn global(c: &Case) {
    let mut g = game();
    let p = if c.scenario == "lands" { A } else { B };
    let lock = |t: CardType| match c.id {
        21896 | 21897 => matches!(t, Creature | Land),
        32109 => matches!(t, Artifact | Creature),
        32432 | 32434 | 42840 | 42841 => t == Creature,
        _ => t == Land,
    };
    let early = body(&mut g, p, Land);
    let mut ids = vec![(early, Land)];
    for _ in 0..if matches!(c.id, 7833 | 30155 | 36390 | 46548 | 53796) {
        2
    } else {
        1
    } {
        let mut victim = None;
        let ts = if p == B {
            vec![Target::Player(B)]
        } else if matches!(c.id, 36390 | 36391 | 36393) {
            let v = body(&mut g, B, Artifact);
            victim = Some(v);
            vec![Target::Object(v)]
        } else {
            vec![]
        };
        let e = entry(&mut g, c, ts);
        g.push_to_stack(e);
        if c.id == 36391 {
            g.move_object_by_effect(victim.unwrap(), Zone::Hand)
                .unwrap();
        }
        resolve(&mut g);
    }
    for t in [Creature, Artifact, Land] {
        let id = body(&mut g, p, t);
        ids.push((id, t));
    }
    for &(id, _) in &ids {
        g.tap(id);
    }
    if c.id == 32432 {
        let id = ids[1].0;
        effect(
            &mut g,
            id,
            Effect::new(ExertCostEffect::new("Exert this permanent")),
        );
        assert!(g.object_exerted_this_turn(id));
    }
    if matches!(c.id, 21896 | 42840) {
        let muse =
            super::subject(&serde_json::json!({"route":"seedborn-muse","faces":["Seedborn Muse"]}))
                .remove(0);
        g.create_object_from_definition(&muse, B, Zone::Battlefield);
    }
    step(&mut g, p);
    for &(id, t) in &ids {
        assert_eq!(g.is_tapped(id), lock(t) && c.id != 36391, "{t:?}");
    }
    step(&mut g, if matches!(c.id, 21896 | 42840) { A } else { p });
    for (id, _) in ids {
        assert!(!g.is_tapped(id));
    }
}
fn other(c: &Case) {
    let mut g = game();
    let duplicate = matches!(c.id, 34624 | 43984 | 50457 | 51244 | 71670);
    let self_only = matches!(c.id, 6043 | 20697 | 67984 | 67985 | 72970);
    let quest = matches!(c.id, 51243 | 51244 | 51246);
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    if quest {
        g.add_counters(src, CounterType::Quest, 3).unwrap();
    }
    let main = if self_only {
        src
    } else if c.id == 71700 {
        let land = body(&mut g, A, Land);
        assert!(g.attach_object_to_target(src, AttachmentTarget::Object(land)));
        land
    } else if matches!(c.id, 71670 | 71671) {
        body(&mut g, A, Artifact)
    } else {
        let d = CardDefinitionBuilder::new(CardId::new(), "Archer")
            .card_types(vec![Creature])
            .subtypes(vec![Subtype::Archer])
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Blue]]))
            .power_toughness(PowerToughness::fixed(2, 4))
            .build();
        let v = g.create_object_from_definition(&d, A, Zone::Battlefield);
        g.add_counters(v, CounterType::PlusOnePlusOne, 1).unwrap();
        v
    };
    let active = body(&mut g, B, Land);
    let artifact = body(&mut g, A, Artifact);
    let land = body(&mut g, A, Land);
    for id in [active, artifact, land, main] {
        g.tap(id);
    }
    if quest {
        let mut h = g.clone();
        step(&mut h, B);
        assert!(h.is_tapped(main));
        g.add_counters(src, CounterType::Quest, 1).unwrap();
    }
    if duplicate {
        let second = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        if quest {
            g.add_counters(second, CounterType::Quest, 4).unwrap();
        }
        let mut h = g.clone();
        h.add_counters(main, CounterType::Stun, 2).unwrap();
        step(&mut h, B);
        assert!(h.is_tapped(main));
        assert_eq!(h.counter_count(main, CounterType::Stun), 1);
    }
    let mut ordinary = g.clone();
    step(&mut ordinary, A);
    assert!(!ordinary.is_tapped(main));
    if matches!(
        c.id,
        6043 | 18763
            | 20697
            | 34626
            | 43983
            | 46471
            | 50459
            | 51246
            | 57361
            | 67984
            | 71671
            | 71700
    ) {
        g.object_mut(main)
            .unwrap()
            .abilities_mut()
            .push(Ability::static_ability(StaticAbility::doesnt_untap()));
        let mut h = g.clone();
        step(&mut h, A);
        assert!(h.is_tapped(main));
    }
    step(&mut g, B);
    assert!(!g.is_tapped(active));
    assert!(!g.is_tapped(main));
    assert_eq!(
        !g.is_tapped(artifact),
        matches!(c.id, 57361 | 57362 | 71670 | 71671)
    );
    assert_eq!(
        !g.is_tapped(land),
        matches!(c.id, 57361 | 57362 | 50457 | 50459)
    );
}
fn cap(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    if matches!(c.id, 62821 | 75513) {
        g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    }
    if c.id == 75512 {
        let d = super::subject(&serde_json::json!({"route":"static-orb","faces":["Static Orb"]}))
            .remove(0);
        g.create_object_from_definition(&d, A, Zone::Battlefield);
    }
    let mut h = g.clone();
    for (trial, tapped) in [(&mut g, false), (&mut h, true)] {
        if tapped && c.id == 75514 {
            trial.tap(src);
        }
        let lands: Vec<_> = (0..3).map(|_| body(trial, B, Land)).collect();
        let creatures: Vec<_> = (0..3).map(|_| body(trial, B, Creature)).collect();
        for &id in lands.iter().chain(creatures.iter()) {
            trial.tap(id);
        }
        step(trial, B);
        let count = |v: &[ObjectId]| v.iter().filter(|&&i| !trial.is_tapped(i)).count();
        if c.id == 75512 {
            assert!(count(&lands) <= 1);
            assert_eq!(count(&lands) + count(&creatures), 2);
        } else if c.id == 75514 || c.id == 75513 {
            assert_eq!(count(&lands), if c.id == 75514 && tapped { 3 } else { 1 });
            assert_eq!(count(&creatures), 3);
        } else {
            assert_eq!(count(&lands), 3);
            assert_eq!(count(&creatures), 1);
        }
    }
}
fn queue(c: &Case) {
    let mut g = game();
    cards(&mut g);
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let id = if c.id == 74818 {
        let v = body(&mut g, A, Creature);
        assert!(g.attach_object_to_target(src, AttachmentTarget::Object(v)));
        v
    } else {
        src
    };
    let other = body(&mut g, A, Land);
    let watch = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Enchantment])
        .with_ability(Ability::triggered(
            Trigger::beginning_of_upkeep(PlayerFilter::You),
            vec![Effect::gain_life(1)],
        ))
        .build();
    let w = g.create_object_from_definition(&watch, A, Zone::Battlefield);
    g.tap(id);
    g.tap(other);
    assert!(pending(&mut g, id).entries.is_empty());
    step(&mut g, A);
    assert!(!g.is_tapped(id) && !g.is_tapped(other));
    assert!(g.stack.is_empty());
    let mut q = pending(&mut g, id);
    let n = if matches!(c.id, 41857 | 73961) { 2 } else { 1 };
    assert_eq!(q.entries.len(), n);
    g.turn.step = Some(Step::Upkeep);
    ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
    assert!(q.entries.iter().any(|e| e.source == w));
    stack(&mut g, &mut q);
    assert_eq!(g.stack.len(), n + 1);
    if matches!(c.id, 26533 | 36619) {
        g.player_mut(A)
            .unwrap()
            .mana_pool
            .add(ManaSymbol::Colorless, 2);
    }
    let pt = g.current_power(id);
    while !g.stack.is_empty() {
        resolve(&mut g);
    }
    match c.id {
        26533 | 36619 => assert_eq!(g.player(A).unwrap().hand.len(), 1),
        41857 => assert_eq!(g.player(A).unwrap().graveyard.len(), 2),
        67212 => assert_eq!(g.counter_count(id, CounterType::Time), 2),
        67300 => {
            assert_eq!(g.turn_store.added_steps.len(), 1);
            let next = g.turn_store.added_steps[0];
            assert_eq!(next.step, Step::Upkeep);
            assert!(matches!(
                next.placement,
                ironsmith::game_state::AddedStepPlacement::AfterStep(Step::Upkeep)
            ));
        }
        73961 => assert_eq!(g.current_power(id), Some(pt.unwrap() + 2)),
        74818 => {
            assert_eq!(g.counter_count(id, CounterType::PlusOnePlusOne), 2);
            assert_eq!(g.player(A).unwrap().life, 23);
        }
        _ => {}
    }
}
fn exert(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let partner = creature(&mut g, "Ally", 2, 2);
    let foe = body(&mut g, B, Creature);
    for id in [foe, src, partner] {
        effect(
            &mut g,
            id,
            Effect::new(ExertCostEffect::new("Exert this permanent")),
        );
        assert!(g.object_exerted_this_turn(id));
        let q = pending(&mut g, src);
        assert_eq!(q.entries.len(), usize::from(id != foe));
    }
}
fn inspired(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let own = body(&mut g, A, Creature);
    let foe = body(&mut g, B, Creature);
    let top = g.create_object_from_definition(
        &CardDefinitionBuilder::new(CardId::new(), "Top")
            .card_types(vec![Artifact])
            .build(),
        A,
        Zone::Library,
    );
    g.create_object_from_definition(
        &CardDefinitionBuilder::new(CardId::new(), "Discard")
            .card_types(vec![Artifact])
            .build(),
        A,
        Zone::Hand,
    );
    g.tap(src);
    thaw(&mut g, src);
    let mut q = pending(&mut g, src);
    assert_eq!(q.entries.len(), 1);
    stack(&mut g, &mut q);
    assert_eq!(g.stack.len(), 1);
    if c.id == 15318 {
        g.stack[0].targets = vec![Target::Object(own), Target::Object(foe)];
    }
    if matches!(c.id, 36850 | 16174) {
        g.stack[0].targets = vec![Target::Object(foe)];
    }
    if c.id == 74224 {
        g.stack[0].targets = vec![Target::Object(own)];
    }
    let mut intact = g.clone();
    g.move_object_by_effect(src, Zone::Exile).unwrap();
    resolve(&mut g);
    match c.id {
        2865 => assert!(!g.player(A).unwrap().library.contains(&top)),
        15318 => {
            assert_eq!(g.current_controller(own), Some(B));
            assert_eq!(g.current_controller(foe), Some(A));
        }
        16174 => assert_eq!(g.current_power(foe), Some(-1)),
        17274 => assert_eq!(g.player(A).unwrap().graveyard.len(), 1),
        36850 => assert!(!g.battlefield.contains(&foe)),
        37518 | 48793 => {
            let p = intact.current_power(src).unwrap();
            resolve(&mut intact);
            assert!(intact.current_power(src).unwrap() > p);
        }
        74224 => assert!(g.object_has_ability(own, &StaticAbility::intimidate())),
        _ => unreachable!(),
    }
    // This note was published even on inspired cards with no optional payment.
    // Verify its conditional clause with a real paying trigger in the same game.
    let d = super::subject(
        &serde_json::json!({"route":"aerie-worshippers","faces":["Aerie Worshippers"]}),
    )
    .remove(0);
    let payer = g.create_object_from_definition(&d, A, Zone::Battlefield);
    g.tap(payer);
    thaw(&mut g, payer);
    let mut q = pending(&mut g, payer);
    assert_eq!(q.entries.len(), 1);
    stack(&mut g, &mut q);
    g.move_object_by_effect(payer, Zone::Exile).unwrap();
    let n = g.battlefield.len();
    g.player_mut(A).unwrap().mana_pool.add(ManaSymbol::Blue, 1);
    g.player_mut(A)
        .unwrap()
        .mana_pool
        .add(ManaSymbol::Colorless, 2);
    let mut no = g.clone();
    resolve_stack_entry_with(&mut no, &mut Pick { decline: true })
        .unwrap()
        .expect_complete();
    assert_eq!(no.battlefield.len(), n);
    assert_eq!(no.player(A).unwrap().mana_pool.total(), 3);
    resolve(&mut g);
    assert_eq!(g.battlefield.len(), n + 1);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
}
// Exercise the actual enters trigger. Dragon Turtle refers back to the
// triggering object, and Champions has a separate leaves trigger.
fn enters(g: &mut GameState, c: &Case, target: Option<ObjectId>) -> ObjectId {
    struct Select(Option<ObjectId>);
    impl DecisionMaker for Select {
        fn decide_targets(&mut self, _: &GameState, ctx: &TargetsContext) -> Vec<Target> {
            let answer = self.0.map(Target::Object);
            if let Some(t) = answer {
                assert!(
                    ctx.requirements
                        .iter()
                        .any(|r| r.legal_targets.contains(&t))
                );
            }
            answer.into_iter().collect()
        }
    }
    // ZoneChange triggers require both incarnations of the permanent. Let
    // normal permanent resolution produce the entry and its pending events.
    let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let key = g.object(spell).unwrap().stable_id;
    g.push_to_stack(StackEntry::new(spell, A));
    resolve(g);
    let src = g.find_object_by_stable_id(key).unwrap();
    assert!(g.battlefield.contains(&src));
    let mut q = pending(g, src);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(g, &mut q, &mut Select(target)).unwrap();
    assert_eq!(g.stack.len(), 1);
    assert_eq!(
        g.stack[0].targets,
        target.map(Target::Object).into_iter().collect::<Vec<_>>()
    );
    src
}
fn stun(c: &Case) {
    let mut g = game();
    let v = body(&mut g, B, Creature);
    cards(&mut g);
    if c.id == 10723 {
        enters(&mut g, c, Some(v));
    } else {
        let e = if c.id == 64749 {
            entry(&mut g, c, vec![Target::Player(A), Target::Object(v)])
                .with_chosen_modes(Some(vec![2, 3]))
        } else {
            entry(&mut g, c, vec![Target::Object(v)])
        };
        if c.id == 57608 {
            let mut combat = CombatState::default();
            combat.attackers.push(AttackerInfo {
                creature: e.object_id,
                target: AttackTarget::Player(B),
            });
            g.combat = Some(combat);
        }
        g.push_to_stack(e);
    }
    resolve_stack_entry_with(&mut g, &mut Pick { decline: true })
        .unwrap()
        .expect_complete();
    assert!(g.is_tapped(v));
    assert!(g.counter_count(v, CounterType::Stun) > 0);
    g.add_counters(v, CounterType::Stun, 1).unwrap();
    let n = g.counter_count(v, CounterType::Stun);
    for k in (0..n).rev() {
        step(&mut g, B);
        assert!(g.is_tapped(v));
        assert_eq!(g.counter_count(v, CounterType::Stun), k);
    }
    step(&mut g, B);
    assert!(!g.is_tapped(v));
}
fn personal(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let v = body(&mut g, B, Creature);
    attacking(&mut g, v);
    g.tap(src);
    g.push_to_stack(program(c, src).with_targets(vec![Target::Object(v)]));
    if c.id == 2857 {
        let mut h = g.clone();
        h.move_object_by_effect(v, Zone::Hand).unwrap();
        resolve(&mut h);
        step(&mut h, A);
        assert!(!h.is_tapped(src));
    }
    resolve(&mut g);
    assert!(g.damage_on(v) > 0);
    let mut ordinary = g.clone();
    step(&mut ordinary, A);
    assert!(ordinary.is_tapped(src));
    step(&mut ordinary, A);
    assert!(!ordinary.is_tapped(src));
    g.set_current_controller(src, B).unwrap();
    if c.id == 2856 {
        step(&mut g, A);
        g.set_current_controller(src, A).unwrap();
        step(&mut g, A);
    } else {
        step(&mut g, B);
    }
    assert!(!g.is_tapped(src));
}
fn turtle(c: &Case) {
    let mut g = game();
    let v = body(&mut g, B, Creature);
    let mut normal = g.clone();
    let src = enters(&mut normal, c, Some(v));
    resolve(&mut normal);
    assert!(normal.is_tapped(v) && normal.is_tapped(src));
    if c.id == 18157 {
        let src = enters(&mut g, c, Some(v));
        g.move_object_by_effect(v, Zone::Exile).unwrap();
        resolve(&mut g);
        assert!(!g.is_tapped(src));
        g.tap(src);
        step(&mut g, A);
        assert!(!g.is_tapped(src));
    } else {
        let src = enters(&mut g, c, None);
        resolve(&mut g);
        assert!(g.is_tapped(src));
        assert!(!g.is_tapped(v));
        step(&mut g, A);
        assert!(g.is_tapped(src));
        step(&mut g, A);
        assert!(!g.is_tapped(src));
    }
}
fn skipped(c: &Case) {
    let mut g = game();
    let v = body(&mut g, B, Creature);
    g.tap(v);
    if c.id == 62494 {
        g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        thaw(&mut g, v);
        return;
    }
    if matches!(c.id, 62495 | 55980) {
        let d = CardDefinitionBuilder::new(CardId::new(), "Phaser")
            .card_types(vec![Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .with_ability(Ability::static_ability(StaticAbility::phasing()))
            .build();
        let phase = g.create_object_from_definition(&d, B, Zone::Battlefield);
        effect(
            &mut g,
            phase,
            Effect::phase_out(ChooseSpec::SpecificObject(v)),
        );
        assert!(g.is_phased_out(v));
        let mut h = g.clone();
        g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        for (t, skip) in [(&mut h, false), (&mut g, true)] {
            t.next_turn();
            let mut runner = TurnRunner::from_state_for_sync(TurnRunnerState::BeginTurn);
            runner.advance(t, &mut TriggerQueue::new()).unwrap();
            assert_eq!(t.is_phased_out(v), skip);
            assert_eq!(t.is_phased_out(phase), !skip);
        }
    } else {
        let tap = super::subject(
            &serde_json::json!({"route":"take-into-custody","faces":["Take into Custody"]}),
        )
        .remove(0);
        let id = g.create_object_from_definition(&tap, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(id, A).with_targets(vec![Target::Object(v)]));
        resolve(&mut g);
        let ctrl = body(&mut g, B, Creature);
        g.tap(ctrl);
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let mut e = program(c, src);
        if c.id == 76473 {
            e = e.with_targets(vec![Target::Player(B)]);
        }
        g.push_to_stack(e);
        resolve(&mut g);
        g.next_turn();
        let mut runner = TurnRunner::from_state_for_sync(TurnRunnerState::BeginTurn);
        runner.advance(&mut g, &mut TriggerQueue::new()).unwrap();
        assert!(g.is_tapped(v) && g.is_tapped(ctrl));
        step(&mut g, B);
        assert!(g.is_tapped(v) && !g.is_tapped(ctrl));
        step(&mut g, B);
        assert!(!g.is_tapped(v));
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "freeze" | "change" | "expire" | "stack" | "partial" | "ferocious" => freeze(c),
        "linked" | "tether" | "aura" => persistent(c),
        "lands" | "lock" => global(c),
        "other" => other(c),
        "cap" => cap(c),
        "queue" => queue(c),
        "exert" => exert(c),
        "shared:inspired" => inspired(c),
        "stun" => stun(c),
        "personal" => personal(c),
        "turtle" => turtle(c),
        "escape" => skipped(c),
        _ => unreachable!(),
    }
}
