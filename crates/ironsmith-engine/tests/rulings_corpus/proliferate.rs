//! Start at the named card's compiled keyword instruction. Outer costs and
//! unrelated effects are outside the keyword checks. Poison threshold spells
//! instead resolve complete programs, with legal targets announced up front.
use super::*;
use CounterType::{Charge, MinusOneMinusOne as M, PlusOnePlusOne as P};
use ironsmith::{
    AbilityKind, AttackEventTarget, AttackTarget, AttackerDeclaration, ChooseSpec, CombatState,
    DecisionMaker, Effect, EffectContext, EffectExecutor, ObjectKind, StackEntry, Supertype,
    Target, TriggerEvent, TriggerQueue, check_triggers,
    decision::SelectFirstDecisionMaker as First,
    decisions::{context::ProliferateContext, specs::ProliferateResponse},
    effects::{DealDamageEffect, ProliferateEffect, RingTemptsYouEffect},
    events::{CreatureAttackedEvent, CreatureBlockedEvent, DamageEvent, DamageTarget, EventCause},
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    rules::combat::{can_attack_defending_player, can_block},
};

fn instruction(e: &Effect, ring: bool) -> Option<Effect> {
    if (ring && e.downcast_ref::<RingTemptsYouEffect>().is_some())
        || (!ring && e.downcast_ref::<ProliferateEffect>().is_some())
    {
        return Some(e.clone());
    }
    let mut found = None;
    e.visit_child_effects(&mut |child| {
        if found.is_none() {
            found = instruction(child, ring)
        }
    });
    found
}
fn keyword(d: &CardDefinition, ring: bool) -> Effect {
    let spells = d
        .spell_effect
        .iter()
        .flat_map(|p| p.flattened_default_effects());
    let abilities = d.abilities.iter().flat_map(|a| match &a.kind {
        AbilityKind::Activated(a) => a.effects.flattened_default_effects(),
        AbilityKind::Triggered(t) => t.effects.flattened_default_effects(),
        _ => &[],
    });
    spells
        .chain(abilities)
        .find_map(|e| instruction(e, ring))
        .expect("compiled keyword instruction")
}

fn resolve(g: &mut GameState, dm: &mut impl DecisionMaker) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn spell(g: &mut GameState, c: &Case, target: Option<ObjectId>) {
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let req = extract_target_requirements_from_program_with_modes(
        g,
        c.def.spell_effect.as_ref().unwrap(),
        A,
        Some(id),
        None,
    );
    let mut e = StackEntry::new(id, A);
    if let Some(t) = target {
        assert!(
            req.iter()
                .any(|r| r.legal_targets.contains(&Target::Object(t))),
            "expected legal target"
        );
        e.targets.push(Target::Object(t));
    }
    e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
    g.push_to_stack(e);
}

struct Choices {
    select: bool,
    chosen: ObjectId,
    other: ObjectId,
    empty: ObjectId,
    calls: u32,
}
impl DecisionMaker for Choices {
    fn decide_proliferate(
        &mut self,
        _: &GameState,
        ctx: &ProliferateContext,
    ) -> ProliferateResponse {
        self.calls += 1;
        assert_eq!(ctx.player, A);
        let eligible = |id| ctx.eligible_permanents.iter().any(|x| x.0 == id);
        assert!(eligible(self.chosen) && eligible(self.other) && !eligible(self.empty));
        assert!(ctx.eligible_players.iter().any(|p| p.0 == A));
        assert!(ctx.eligible_players.iter().any(|p| p.0 == B));
        ProliferateResponse {
            permanents: if self.select {
                vec![self.chosen]
            } else {
                vec![]
            },
            players: if self.select { vec![B] } else { vec![] },
        }
    }
}
fn proliferate(c: &Case) {
    let grim = c.scenario == "grim";
    for select in [false, true] {
        let mut g = game();
        let chosen = creature(&mut g, "Marked", 5, 5);
        let other = creature(&mut g, "Unselected", 5, 5);
        let empty = creature(&mut g, "Unmarked", 5, 5);
        if !grim {
            g.add_counters(chosen, P, 2).unwrap();
            g.add_counters(chosen, Charge, 3).unwrap();
        }
        g.add_counters(other, Charge, 1).unwrap();
        g.player_mut(A).unwrap().energy_counters = 2;
        g.player_mut(B).unwrap().energy_counters = 3;
        g.player_mut(B).unwrap().poison_counters = 1;
        let mut dm = Choices {
            select,
            chosen,
            other,
            empty,
            calls: 0,
        };
        if grim {
            spell(&mut g, c, Some(chosen));
            resolve(&mut g, &mut dm);
        } else if c.name == "Voidwing Hybrid" {
            // This card observes proliferation from the graveyard.
            let hybrid = g.create_object_from_definition(&c.def, A, Zone::Graveyard);
            let stable = g.object(hybrid).unwrap().stable_id;
            // Stack resolution publishes the keyword action's completion
            // event even when zero objects and players are chosen.
            g.push_to_stack(StackEntry::ability(chosen, A, vec![Effect::proliferate(1)]));
            ironsmith::game_loop::run_priority_loop_with(&mut g, &mut TriggerQueue::new(), &mut dm)
                .unwrap()
                .expect_complete();
            assert!(g.stack.is_empty());
            assert!(
                g.player(A)
                    .unwrap()
                    .hand
                    .contains(&g.find_object_by_stable_id(stable).unwrap())
            );
        } else {
            if c.name == "Tam, the Possibility" {
                let walker = CardDefinitionBuilder::new(CardId::new(), "Walker")
                    .card_types(vec![CardType::Planeswalker])
                    .subtypes(vec![ironsmith::Subtype::Jace])
                    .loyalty(3)
                    .build();
                g.create_object_from_definition(&walker, A, Zone::Battlefield);
            } else if c.name == "Tromell, Seymour's Butler" {
                let visitor = CardDefinitionBuilder::new(CardId::new(), "Arrival")
                    .card_types(vec![CardType::Creature])
                    .power_toughness(PowerToughness::fixed(2, 2))
                    .build();
                let hand = g.create_object_from_definition(&visitor, A, Zone::Hand);
                g.move_object_by_effect(hand, Zone::Battlefield).unwrap();
            }
            let source = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let e = keyword(&c.def, false);
            let mut ctx = EffectContext::new_default(source, A).with_decision_maker(&mut dm);
            if c.name == "Expansion Algorithm" {
                ctx = ctx.with_x(1);
            }
            ironsmith::execute_effect(&mut g, &e, &mut ctx).unwrap();
        }
        assert_eq!(dm.calls, if c.scenario == "twice" { 2 } else { 1 });
        let added = if select { dm.calls } else { 0 };
        if grim {
            assert_eq!(g.counter_count(chosen, M), 1 + added);
        } else {
            assert_eq!(g.counter_count(chosen, P), 2 + added);
            assert_eq!(g.counter_count(chosen, Charge), 3 + added);
        }
        assert_eq!(g.counter_count(other, Charge), 1);
        assert_eq!(g.player(A).unwrap().energy_counters, 2);
        assert_eq!(g.player(B).unwrap().energy_counters, 3 + added);
        assert_eq!(g.player(B).unwrap().poison_counters, 1 + added);
    }
}

fn ring(c: &Case) {
    let mut g = game();
    let source = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let bearer = creature(&mut g, "Bearer", 2, 2);
    let d = CardDefinitionBuilder::new(CardId::new(), "Larger blocker")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(4, 4))
        .build();
    let blocker = g.create_object_from_definition(&d, B, Zone::Battlefield);
    let small = CardDefinitionBuilder::new(CardId::new(), "Smaller blocker")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(1, 1))
        .build();
    let legal = g.create_object_from_definition(&small, B, Zone::Battlefield);
    let action = keyword(&c.def, true);
    for step in 0..=5 {
        if step > 0 {
            let mut first = First;
            ironsmith::execute_effect(
                &mut g,
                &action,
                &mut EffectContext::new_default(source, A).with_decision_maker(&mut first),
            )
            .unwrap();
            assert_eq!(g.current_ring_bearer(A), Some(bearer));
        }
        if step == 5 {
            g.next_turn();
        }
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.ring_level(A), step.min(4));
        assert_eq!(g.ring_level(B), 0);
        assert_eq!(
            g.current_characteristics(bearer)
                .unwrap()
                .supertypes
                .contains(&Supertype::Legendary),
            step >= 1
        );
        assert_eq!(
            can_block(g.object(bearer).unwrap(), g.object(blocker).unwrap(), &g),
            step == 0
        );
        assert!(can_block(
            g.object(bearer).unwrap(),
            g.object(legal).unwrap(),
            &g
        ));
        let events = [
            TriggerEvent::new(
                CreatureAttackedEvent::new(bearer, AttackEventTarget::Player(B)),
                Default::default(),
            ),
            TriggerEvent::new(CreatureBlockedEvent::new(legal, bearer), Default::default()),
            TriggerEvent::new(
                DamageEvent::with_cause(
                    bearer,
                    DamageTarget::Player(B),
                    2,
                    true,
                    EventCause::combat_damage(bearer),
                ),
                Default::default(),
            ),
        ];
        for (need, event) in (2..=4).zip(events) {
            let triggers = check_triggers(&g, &event);
            assert_eq!(
                triggers
                    .iter()
                    .filter(|e| e.source_name == "The Ring")
                    .count(),
                usize::from(step >= need),
                "temptations {step}, ability {need}"
            );
        }
    }
}

fn damage(g: &mut GameState, source: ObjectId, target: ChooseSpec, n: i32) {
    let p = g.current_controller(source).unwrap();
    DealDamageEffect::new(n, target)
        .execute(
            g,
            &mut EffectContext::new_default(source, p).with_decision_maker(&mut First),
        )
        .unwrap();
}
fn activated(g: &mut GameState, id: ObjectId, d: &CardDefinition) {
    let a = d
        .abilities
        .iter()
        .rev()
        .find_map(|a| match &a.kind {
            AbilityKind::Activated(a) => Some(a),
            _ => None,
        })
        .unwrap();
    g.push_to_stack(StackEntry::ability(id, A, a.effects.clone()));
    resolve(g, &mut First);
}
fn infect(c: &Case) {
    let mut g = game();
    let src = match c.name.as_str() {
        "Tainted Strike" | "Grafted Exoskeleton" => {
            let host = creature(&mut g, "Recipient", 3, 3);
            if c.name == "Tainted Strike" {
                spell(&mut g, c, Some(host));
                resolve(&mut g, &mut First);
            } else {
                let gear = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                assert!(g.attach_object_to_target(gear, AttachmentTarget::Object(host)));
            }
            host
        }
        "Trigon of Infestation" | "Carrion Call" => {
            if c.name == "Carrion Call" {
                spell(&mut g, c, None);
                resolve(&mut g, &mut First);
            } else {
                let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                activated(&mut g, id, &c.def);
            }
            *g.battlefield
                .iter()
                .find(|&&id| g.object(id).unwrap().kind == ObjectKind::Token)
                .unwrap()
        }
        _ => {
            let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            if c.name == "Vector Asp" {
                activated(&mut g, id, &c.def);
            }
            id
        }
    };
    let victim = creature(&mut g, "Recipient", 5, 5);
    damage(&mut g, src, ChooseSpec::SpecificObject(victim), 2);
    damage(&mut g, src, ChooseSpec::SpecificPlayer(B), 3);
    assert_eq!(g.damage_on(victim), 0);
    assert_eq!(g.counter_count(victim, M), 2);
    assert_eq!(g.player(B).unwrap().life, 20);
    assert_eq!(g.player(B).unwrap().poison_counters, 3);
    let walker = CardDefinitionBuilder::new(CardId::new(), "Walker")
        .card_types(vec![CardType::Planeswalker])
        .loyalty(4)
        .build();
    let id = g.create_object_from_definition(&walker, B, Zone::Battlefield);
    damage(&mut g, src, ChooseSpec::SpecificObject(id), 2);
    assert_eq!(g.counter_count(id, CounterType::Loyalty), 2);
    assert_eq!(g.counter_count(id, M), 0);
    if c.comment.contains("battles") {
        let d = CardDefinitionBuilder::new(CardId::new(), "Battle")
            .card_types(vec![CardType::Battle])
            .defense(5)
            .build();
        let id = g.create_object_from_definition(&d, B, Zone::Battlefield);
        damage(&mut g, src, ChooseSpec::SpecificObject(id), 2);
        assert_eq!(g.counter_count(id, CounterType::Defense), 3);
    }
}

fn threshold(c: &Case) {
    for n in [0, 1, 4] {
        let mut g = game();
        g.player_mut(B).unwrap().poison_counters = n;
        if c.scenario == "resolve" {
            let d = CardDefinitionBuilder::new(CardId::new(), "Test spell")
                .card_types(vec![CardType::Instant])
                .build();
            let victim = g.create_object_from_definition(&d, B, Zone::Stack);
            g.push_to_stack(StackEntry::new(victim, B));
            spell(&mut g, c, Some(victim));
            resolve(&mut g, &mut First);
            assert_eq!(g.stack.len(), usize::from(n == 0));
            continue;
        }
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        g.remove_summoning_sickness(src);
        g.refresh_continuous_state().unwrap();
        match c.scenario.as_str() {
            "attack" => assert_eq!(
                can_attack_defending_player(g.object(src).unwrap(), B, &g),
                n > 0
            ),
            "rats" => {
                // Attacker declarations record the actual defending player's tenure.
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(ironsmith::Step::DeclareAttackers);
                let mut combat = CombatState::default();
                let mut q = TriggerQueue::new();
                ironsmith::apply_attacker_declarations(
                    &mut g,
                    &mut combat,
                    &mut q,
                    &[AttackerDeclaration {
                        creature: src,
                        target: AttackTarget::Player(B),
                    }],
                )
                .unwrap();
                g.combat = Some(combat);
                assert_eq!(q.entries.len(), usize::from(n > 0));
                if n > 0 {
                    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                    resolve(&mut g, &mut First);
                }
                assert_eq!(g.current_power(src), Some(if n > 0 { 3 } else { 2 }));
            }
            "threshold" => {
                damage(&mut g, src, ChooseSpec::SpecificPlayer(B), 2);
                assert_eq!(g.player(B).unwrap().life, if n > 0 { 20 } else { 18 });
                assert_eq!(
                    g.player(B).unwrap().poison_counters,
                    if n > 0 { n + 2 } else { 0 }
                );
            }
            _ => unreachable!(),
        }
    }
}

fn special_spell(c: &Case) {
    if c.scenario == "snap" {
        let mut g = game();
        let victim = creature(&mut g, "Charged", 3, 3);
        g.add_counters(victim, Charge, 3).unwrap();
        let away = creature(&mut g, "Away", 2, 2);
        let away = g.move_object_by_effect(away, Zone::Exile).unwrap();
        g.add_counters(away, CounterType::Time, 2).unwrap();
        g.player_mut(B).unwrap().poison_counters = 3;
        spell(&mut g, c, None);
        resolve(&mut g, &mut First);
        assert_eq!(g.counter_count(victim, Charge), 0);
        assert_eq!(g.counter_count(away, CounterType::Time), 2);
        assert_eq!(g.player(B).unwrap().poison_counters, 3);
        return;
    }
    if c.scenario == "one-each" {
        let mut g = game();
        let victim = creature(&mut g, "Marked", 3, 3);
        g.add_counters(victim, Charge, 1).unwrap();
        g.add_counters(victim, P, 2).unwrap();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let program = c
            .def
            .abilities
            .iter()
            .find_map(|a| match &a.kind {
                AbilityKind::Triggered(t) => Some(t.effects.clone()),
                _ => None,
            })
            .unwrap();
        g.push_to_stack(
            StackEntry::ability(src, A, program).with_targets(vec![Target::Object(victim)]),
        );
        resolve(&mut g, &mut First);
        assert_eq!(g.counter_count(victim, Charge), 2);
        assert_eq!(g.counter_count(victim, P), 3);
        return;
    }
    if c.scenario == "corrupted" {
        for (cost, n, exiled) in [
            (3, 0, true),
            (4, 0, false),
            (4, 2, false),
            (4, 3, true),
            (9, 4, true),
        ] {
            let mut g = game();
            let d = CardDefinitionBuilder::new(CardId::new(), "Test creature")
                .mana_cost(ironsmith::ManaCost::from_generic(cost))
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(4, 4))
                .build();
            let id = g.create_object_from_definition(&d, B, Zone::Battlefield);
            let sid = g.object(id).unwrap().stable_id;
            spell(&mut g, c, Some(id));
            g.player_mut(B).unwrap().poison_counters = n;
            resolve(&mut g, &mut First);
            let zone = g
                .object(g.find_object_by_stable_id(sid).unwrap())
                .unwrap()
                .zone;
            assert_eq!(
                zone,
                if exiled {
                    Zone::Exile
                } else {
                    Zone::Battlefield
                }
            );
        }
        return;
    }
    for gone in [false, true] {
        let mut g = game();
        let d = CardDefinitionBuilder::new(CardId::new(), "Indestructible flier")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(4, 4))
            .flying()
            .indestructible()
            .build();
        let victim = g.create_object_from_definition(&d, B, Zone::Battlefield);
        spell(&mut g, c, Some(victim));
        if gone {
            g.move_object_by_effect(victim, Zone::Exile).unwrap();
        }
        resolve(&mut g, &mut First);
        assert_eq!(g.player(A).unwrap().poison_counters, 0);
        assert_eq!(g.player(B).unwrap().poison_counters, u32::from(!gone));
        assert_eq!(g.battlefield.contains(&victim), !gone);
    }
}

fn reactions(c: &Case) {
    let k = c.scenario.as_str();
    if k == "unlife" {
        let mut g = game();
        g.create_object_from_definition(&c.def, B, Zone::Battlefield);
        let src = creature(&mut g, "Body", 5, 5);
        g.player_mut(B).unwrap().life = 3;
        damage(&mut g, src, ChooseSpec::SpecificPlayer(B), 5);
        assert_eq!(g.player(B).unwrap().life, -2);
        assert_eq!(g.player(B).unwrap().poison_counters, 0);
        damage(&mut g, src, ChooseSpec::SpecificPlayer(B), 3);
        assert_eq!(g.player(B).unwrap().life, -2);
        assert_eq!(g.player(B).unwrap().poison_counters, 3);
        return;
    }
    let credited = k == "credited";
    for owner in if credited { vec![A, B] } else { vec![B] } {
        let mut g = game();
        let subject = g.create_object_from_definition(&c.def, owner, Zone::Battlefield);
        let d = CardDefinitionBuilder::new(CardId::new(), "Damage source")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .lifelink();
        let d = match k {
            "swans" => d.wither(),
            "reaper" => d,
            _ => d.infect(),
        }
        .build();
        let src = g.create_object_from_definition(&d, A, Zone::Battlefield);
        let victim = if k == "solemnity" || (credited && c.name != "Defiant Greatmaw") {
            creature(&mut g, "Recipient", 5, 5)
        } else {
            subject
        };
        if k == "swans" {
            for _ in 0..3 {
                g.create_object_from_definition(&d, A, Zone::Library);
            }
        }
        let mut q = TriggerQueue::new();
        // Use the stack so damage and counter events reach ordinary triggers.
        let ability = StackEntry::ability(
            src,
            A,
            vec![Effect::deal_damage(2, ChooseSpec::SpecificObject(victim))],
        );
        g.push_to_stack(ability);
        resolve(&mut g, &mut First);
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert_eq!(g.damage_on(victim), if k == "reaper" { 2 } else { 0 });
        assert_eq!(
            g.player(A).unwrap().life,
            if k == "swans" { 20 } else { 22 }
        );
        let counters = match k {
            "vizier" => 1,
            "credited" | "ghoul" => 2,
            _ => 0,
        };
        assert_eq!(g.counter_count(victim, M), counters);
        match k {
            "solemnity" => {
                damage(&mut g, src, ChooseSpec::SpecificPlayer(B), 3);
                assert_eq!(g.player(B).unwrap().poison_counters, 0);
                assert_eq!(g.player(B).unwrap().life, 20);
                assert_eq!(g.player(A).unwrap().life, 25);
            }
            "swans" => assert_eq!(g.player(A).unwrap().hand.len(), 2),
            "credited" | "ghoul" | "reaper" => {
                q.entries.retain(|e| e.source == subject);
                assert_eq!(q.entries.len(), usize::from(!credited || owner == A));
                if k == "reaper" {
                    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                    resolve(&mut g, &mut First);
                    assert_eq!(g.player(A).unwrap().poison_counters, 1);
                    assert_eq!(g.player(B).unwrap().poison_counters, 0);
                }
            }
            "keepers" | "vizier" => {}
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "select" | "twice" | "grim" => proliferate(c),
        "ring" => ring(c),
        "infect" => infect(c),
        "threshold" | "rats" | "attack" | "resolve" => threshold(c),
        "corrupted" | "snap" | "one-each" | "illegal" | "indestructible" => special_spell(c),
        "credited" | "swans" | "unlife" | "reaper" | "vizier" | "ghoul" | "keepers"
        | "solemnity" => reactions(c),
        _ => panic!("unknown scenario {}", c.scenario),
    }
}
