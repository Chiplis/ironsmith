//! Keyword resolution, battlefield incarnation changes, and granted abilities.
use super::*;
use CounterType::PlusOnePlusOne as Plus;
use ironsmith::{
    Ability, AbilityKind, AttackEventTarget, AttackTarget, AttackerInfo, ChooseSpec, CombatState,
    DecisionMaker, Effect, LegalAction, PlayerFilter, StackEntry, StaticAbility, Target,
    TriggerEvent, TriggerQueue, UnifiedObjectSnapshot, Until, check_triggers,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker,
    decisions::context::{PriorityContext, TargetsContext},
    events::{
        CreatureAttackedEvent, DamageEvent, DamageTarget, EventCause, KeywordActionKind,
        ZoneChangeEvent,
    },
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, run_priority_loop_with,
        try_drain_pending_trigger_events,
    },
    triggers::Trigger,
};

fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
}
fn modify(g: &mut GameState, id: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn blink(g: &mut GameState, id: ObjectId) -> ObjectId {
    let away = g.move_object_by_effect(id, Zone::Exile).unwrap();
    g.move_object_by_effect(away, Zone::Battlefield).unwrap()
}
fn snapshot(g: &GameState, id: ObjectId) -> UnifiedObjectSnapshot {
    UnifiedObjectSnapshot::from_object_with_calculated_characteristics(g.object(id).unwrap(), g)
}
fn monstrous(c: &Case, mode: &str) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let effects = g
        .current_abilities(id)
        .unwrap()
        .into_iter()
        .find_map(|a| match a.kind {
            AbilityKind::Activated(x) => Some(x.effects),
            _ => None,
        })
        .unwrap();
    if c.name == "Maester Seymour" {
        // X counts counters on all creatures we control as the ability resolves.
        let other = creature(&mut g, "Counter bearer", 2, 2);
        g.add_counters(other, CounterType::Fate, 3).unwrap();
    }
    let entry = |source, roll| {
        let mut entry = StackEntry::ability(source, A, effects.clone()).with_x(3);
        if c.name == "Clay Golem" {
            // The d8 was rolled as a cost, not chosen like an X mana payment.
            entry.effect_outcomes.insert(
                ironsmith::effect::EffectId::ACTIVATION_RESULT_COST,
                ironsmith::effect::EffectOutcome::count(roll),
            );
        }
        entry
    };
    assert!(!g.is_monstrous(id));
    if c.name == "Clay Golem" && mode == "once" {
        // Respond to the 2 with another activation which rolled a 6.
        g.push_to_stack(entry(id, 2));
    }
    g.push_to_stack(entry(id, 6));
    if mode == "depart" {
        let back = blink(&mut g, id);
        resolve(&mut g);
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert!(q.entries.iter().all(|e| e.source != id));
        assert!(!g.is_monstrous(back) && !g.is_monstrous(id));
        assert_eq!(g.counter_count(back, Plus), 0);
        g.push_to_stack(entry(back, 6));
        resolve(&mut g);
        assert!(g.is_monstrous(back));
        return;
    }
    resolve(&mut g);
    assert!(g.is_monstrous(id));
    let n = g.counter_count(id, Plus);
    assert!(n > 0);
    match c.name.as_str() {
        "Clay Golem" => assert_eq!(n, 6),
        "Maester Seymour" => assert_eq!(n, 3),
        _ => {}
    }
    if mode == "once" {
        if c.name != "Clay Golem" {
            g.push_to_stack(entry(id, 3));
        }
        resolve(&mut g);
        assert_eq!(g.counter_count(id, Plus), n);
    } else {
        g.remove_counters(id, Plus, n, None, None).unwrap();
        modify(&mut g, id, Modification::RemoveAllAbilities);
        assert!(g.current_abilities(id).unwrap().is_empty());
        assert_eq!(g.counter_count(id, Plus), 0);
        assert!(g.is_monstrous(id));
        let back = blink(&mut g, id);
        assert!(!g.is_monstrous(back));
    }
}
fn damage(id: ObjectId, target: DamageTarget, combat: bool) -> TriggerEvent {
    TriggerEvent::new_with_provenance(
        DamageEvent::with_cause(
            id,
            target,
            2,
            combat,
            if combat {
                EventCause::combat_damage(id)
            } else {
                EventCause::effect()
            },
        ),
        Default::default(),
    )
}
struct Pick(ObjectId);
impl DecisionMaker for Pick {
    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
        vec![Target::Object(self.0)]
    }
}
fn triggers(g: &GameState, id: ObjectId, event: TriggerEvent) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    for t in check_triggers(g, &event)
        .into_iter()
        .filter(|t| t.source == id)
    {
        q.add(t);
    }
    q
}
fn renown(c: &Case, shared: bool, kind: &str, n: u32) {
    let mut g = game();
    let mut d = if shared {
        CardDefinitionBuilder::new(CardId::new(), "Renown attacker")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .renown(n)
            .build()
    } else {
        c.def.clone()
    };
    if kind == "double" {
        d.abilities.extend(
            CardDefinitionBuilder::new(CardId::new(), "Second")
                .renown(4)
                .build()
                .abilities,
        );
    }
    let id = g.create_object_from_definition(&d, A, Zone::Battlefield);
    let other = creature(&mut g, "Blocker", 2, 3);
    let walker = CardDefinitionBuilder::new(CardId::new(), "Walker")
        .card_types(vec![CardType::Planeswalker])
        .build();
    let walker = g.create_object_from_definition(&walker, B, Zone::Battlefield);
    for target in [other, walker] {
        assert!(
            triggers(&g, id, damage(id, DamageTarget::Object(target), true))
                .entries
                .is_empty()
        );
    }
    assert!(
        triggers(&g, id, damage(id, DamageTarget::Player(B), false))
            .entries
            .is_empty()
    );
    let mut q = triggers(
        &g,
        id,
        damage(
            id,
            DamageTarget::Player(if kind == "redirect" { A } else { B }),
            true,
        ),
    );
    assert_eq!(q.entries.len(), if kind == "double" { 2 } else { 1 });
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut SelectFirstDecisionMaker).unwrap();
    assert!(!g.is_renowned(id));
    if kind == "gone" {
        let back = blink(&mut g, id);
        resolve(&mut g);
        assert!(!g.is_renowned(id) && !g.is_renowned(back));
        assert_eq!(g.counter_count(back, Plus), 0);
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert!(!q.entries.iter().any(|e| {
            e.triggering_event
                .downcast::<ironsmith::events::KeywordActionEvent>()
                .is_some_and(|a| a.action == KeywordActionKind::Renown)
        }));
    } else {
        resolve(&mut g);
        assert!(g.is_renowned(id));
        let count = g.counter_count(id, Plus);
        if kind == "double" {
            assert!([1, 4].contains(&count));
            resolve(&mut g);
            assert_eq!(g.counter_count(id, Plus), count);
        } else {
            assert_eq!(count, n);
        }
    }
}
thread_local! {
    static BACKUP: CardDefinition=super::subject(&serde_json::json!({"route":"consuming-aetherborn","faces":["Consuming Aetherborn"]})).remove(0);
}
fn backup(c: &Case, shared: bool, key: &str, n: u32) {
    let mut g = game();
    let d = if shared {
        BACKUP.with(Clone::clone)
    } else {
        c.def.clone()
    };
    let id = g.create_object_from_definition(&d, A, Zone::Battlefield);
    let target = if key == "self" {
        id
    } else {
        creature(&mut g, "Recipient", 2, 3)
    };
    let original = g.current_abilities(id).unwrap().len();
    if key == "gained" {
        modify(&mut g, id, Modification::AddAbility(StaticAbility::haste()));
        assert_eq!(g.current_abilities(id).unwrap().len(), original + 1);
    }
    let event = TriggerEvent::new_with_provenance(
        ZoneChangeEvent::with_cause(
            id,
            Zone::Stack,
            Zone::Battlefield,
            EventCause::from_game_rule(),
            None,
        ),
        Default::default(),
    );
    let mut q = triggers(&g, id, event);
    let times = if d.card.name == "Conclave Sledge-Captain" {
        3
    } else {
        1
    };
    assert_eq!(q.entries.len(), times);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Pick(target)).unwrap();
    if key == "loss" {
        modify(&mut g, id, Modification::RemoveAllAbilities);
        assert!(g.current_abilities(id).unwrap().is_empty());
    }
    for _ in 0..times {
        resolve(&mut g);
    }
    assert_eq!(g.counter_count(target, Plus), n * times as u32);
    let received = g.current_abilities(target).unwrap();
    if key == "self" {
        assert_eq!(received.len(), original);
    } else {
        assert!(!received.is_empty());
        assert!(
            !received
                .iter()
                .any(|a| matches!(&a.kind,AbilityKind::Static(s) if s.has_haste()))
        );
        if key != "loss" {
            assert_eq!(
                g.current_abilities(id).unwrap().len(),
                original + usize::from(key == "gained")
            );
        }
        if key == "triple" {
            let mut hits = triggers(&g, target, damage(target, DamageTarget::Player(B), true));
            assert_eq!(hits.entries.len(), 3);
            put_triggers_on_stack_with_dm(&mut g, &mut hits, &mut SelectFirstDecisionMaker)
                .unwrap();
            for _ in 0..3 {
                resolve(&mut g);
            }
            assert_eq!(g.counter_count(target, Plus), 9);
        }
    }
}
fn training(c: &Case, shared: bool) {
    for (bonus, attacks, expected) in [(1, false, false), (0, true, false), (1, true, true)] {
        let mut g = game();
        let d = if shared {
            CardDefinitionBuilder::new(CardId::new(), "Recruit")
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(2, 2))
                .training()
                .build()
        } else {
            c.def.clone()
        };
        let id = g.create_object_from_definition(&d, A, Zone::Battlefield);
        let power = g.calculated_power(id).unwrap() + bonus;
        let peer = creature(&mut g, "Partner", power, 4);
        let mut combat = CombatState::default();
        let attack = |creature| AttackerInfo {
            creature,
            target: AttackTarget::Player(B),
        };
        combat.attackers.push(attack(id));
        if attacks {
            combat.attackers.push(attack(peer));
        }
        g.combat = Some(combat);
        let mut q = triggers(
            &g,
            id,
            TriggerEvent::new_with_provenance(
                CreatureAttackedEvent::new(id, AttackEventTarget::Player(B)),
                Default::default(),
            ),
        );
        assert_eq!(q.entries.len(), usize::from(expected));
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut SelectFirstDecisionMaker).unwrap();
        if expected {
            g.move_object_by_effect(peer, Zone::Graveyard).unwrap();
            resolve(&mut g);
            assert_eq!(g.counter_count(id, Plus), 1);
            if !shared {
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                assert!(q.entries.iter().any(|e| e.source == id));
            }
        } else {
            g.add_counters(peer, Plus, 2).unwrap();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            assert!(q.entries.is_empty());
            assert_eq!(g.counter_count(id, Plus), 0);
        }
    }
}

struct Watch {
    source: ObjectId,
    finished: bool,
}
impl Watch {
    fn observe(&mut self, g: &GameState) {
        if !g.player(A).unwrap().graveyard.is_empty() {
            assert_eq!(
                g.counter_count(self.source, Plus),
                1,
                "priority between discard and counter"
            );
            self.finished = true;
        }
    }
}
impl DecisionMaker for Watch {
    fn decide_priority(&mut self, g: &GameState, _: &PriorityContext) -> LegalAction {
        self.observe(g);
        LegalAction::PassPriority
    }
    fn on_auto_pass(&mut self, g: &GameState, _: PlayerId) {
        self.observe(g);
    }
}

// The instruction to connive has already been reached. Its object is not
// an unresolved target of a spell, so leaving cannot make that spell fizzle.
fn connive(mode: &str) {
    let mut g = game();
    let id = creature(&mut g, "Conniver", 2, 2);
    let count = if mode == "multiple" { 3 } else { 1 };
    let n = if mode == "empty" { 0 } else { count };
    for i in 0..n {
        let typ = if i == 1 {
            CardType::Land
        } else {
            CardType::Sorcery
        };
        let card = CardDefinitionBuilder::new(CardId::new(), "Draw")
            .card_types(vec![typ])
            .build();
        g.create_object_from_definition(&card, A, Zone::Library);
    }
    let action = StackEntry::ability(
        id,
        A,
        vec![Effect::connive_with_count(ChooseSpec::Source, count)],
    )
    .with_source_snapshot(snapshot(&g, id));
    g.push_to_stack(action);
    if mode == "departed" {
        let witness = CardDefinitionBuilder::new(CardId::new(), "Observer")
            .card_types(vec![CardType::Enchantment])
            .with_ability(Ability::triggered(
                Trigger::keyword_action(KeywordActionKind::Connive, PlayerFilter::Specific(A)),
                vec![Effect::gain_life(1)],
            ))
            .build();
        let watcher = g.create_object_from_definition(&witness, A, Zone::Battlefield);
        let back = blink(&mut g, id);
        resolve(&mut g);
        assert_eq!(g.counter_count(back, Plus), 0);
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert_eq!(q.entries.iter().filter(|e| e.source == watcher).count(), 1);
    } else if mode == "priority" {
        let mut dm = Watch {
            source: id,
            finished: false,
        };
        run_priority_loop_with(&mut g, &mut TriggerQueue::new(), &mut dm)
            .unwrap()
            .expect_complete();
        assert!(dm.finished);
    } else {
        resolve(&mut g);
        assert_eq!(g.counter_count(id, Plus), if n == 0 { 0 } else { 2 });
    }
    let p = g.player(A).unwrap();
    assert_eq!(p.graveyard.len(), n as usize);
    assert!(p.hand.is_empty() && p.library.is_empty());
}
pub(super) fn run(c: &Case) {
    let shared = c.scenario.starts_with("shared:");
    let mut parts = c.scenario.trim_start_matches("shared:").split(':');
    match parts.next().unwrap() {
        mode @ ("once" | "status" | "depart") => monstrous(c, mode),
        key @ ("redirect" | "exclude" | "gone" | "double") => {
            renown(c, shared, key, parts.next().unwrap_or("1").parse().unwrap())
        }
        "backup" => backup(
            c,
            shared,
            parts.next().unwrap(),
            parts.next().unwrap().parse().unwrap(),
        ),
        "training" | "train" => training(c, shared),
        mode @ ("priority" | "departed" | "empty" | "multiple") => connive(mode),
        _ => panic!("unrecognized ruling"),
    }
}
