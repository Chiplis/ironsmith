//! Fight and power-based damage. Compare legal targets, source attribution,
//! simultaneous damage, delayed triggers and post-resolution state actions.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    Ability, AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    ChooseSpec, ColorSet, CombatState, DecisionMaker, Effect, EffectContext, EffectExecutor,
    LegalAction, ManaCost, StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
    ability::ProtectionFrom,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectObjectsContext, TargetsContext},
    effects::DealDamageEffect,
    game_loop::{
        build_target_assignments, check_and_apply_sbas,
        extract_target_requirements_from_program_with_modes, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    triggers::Trigger,
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
struct Pick(Vec<Target>, bool);
impl DecisionMaker for Pick {
    fn decide_options(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectOptionsContext,
    ) -> Vec<usize> {
        // A Boolean "yes" does not opt into an optional casting cost.
        if c.description == "Choose optional costs for Dragon's Fire" {
            return vec![c.options.iter().find(|option| option.legal).expect("additional cost offered").index];
        }
        First.decide_options(g, c)
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        for t in &self.0 {
            if let Target::Object(x) = t
                && c.candidates.iter().any(|v| v.legal && v.id == *x)
            {
                return vec![*x];
            }
        }
        if !self.1 && c.min == 0 {
            return vec![];
        }
        if self.1
            && let Some(v) = c.candidates.iter().find(|v| v.legal)
        {
            return vec![v.id];
        }
        First.decide_objects(g, c)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.1 && c.can_accept
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        // This script can also contain sacrifice choices and later targets.
        let mut out = Vec::new();
        for r in &c.requirements {
            let mut selected = self
                .0
                .iter()
                .copied()
                .filter(|t| r.legal_targets.contains(t) && !out.contains(t))
                .take(r.max_targets.unwrap_or(usize::MAX))
                .collect::<Vec<_>>();
            out.append(&mut selected);
        }
        out
    }
}
fn body(p: i32, t: i32) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(p, t))
}
fn named(r: &str, n: &str) -> CardDefinition {
    subject(&json!({"route":r,"faces":[n]})).remove(0)
}
fn put(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, p, Zone::Battlefield)
}
fn unit(g: &mut GameState, p: PlayerId, a: i32, b: i32) -> ObjectId {
    put(g, p, &body(a, b).build())
}
fn load(g: &mut GameState, p: PlayerId, z: Zone, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&body(1, 1).build(), p, z);
    }
}
fn refresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap();
}
fn attach(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    refresh(g);
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let id = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(id, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    refresh(g);
}
fn gone(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, Zone::Exile).unwrap();
    refresh(g);
}
fn hit(g: &mut GameState, s: ObjectId, to: Target, n: i32) {
    let spec = match to {
        Target::Object(x) => ChooseSpec::SpecificObject(x),
        Target::Player(p) => ChooseSpec::SpecificPlayer(p),
    };
    let p = g.current_controller(s).unwrap();
    DealDamageEffect::new(n, spec)
        .execute(g, &mut EffectContext::new_default(s, p))
        .unwrap();
}
fn resolve(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    refresh(g);
}
fn play(g: &mut GameState, e: StackEntry) {
    g.push_to_stack(e);
    resolve(g, &mut Pick(vec![], true));
}
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) -> StackEntry {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    let mut e = StackEntry::new(id, p).with_targets(ts);
    let req = extract_target_requirements_from_program_with_modes(
        g,
        d.spell_effect.as_ref().unwrap(),
        p,
        Some(id),
        None,
    );
    if req.len() > 1 {
        e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
    }
    e
}
fn ability(g: &GameState, x: ObjectId, trig: bool, last: bool, targets: Vec<Target>) -> StackEntry {
    let a = g.current_abilities(x).unwrap();
    let mut it = a.iter().enumerate().filter_map(|(i, a)| match &a.kind {
        AbilityKind::Activated(t) if !trig => Some((i, t.effects.clone())),
        AbilityKind::Triggered(t) if trig => Some((i, t.effects.clone())),
        _ => None,
    });
    let (i, e) = if last { it.last() } else { it.next() }.expect("ability");
    StackEntry::ability(x, A, e)
        .with_ability_index(i)
        .with_targets(targets)
}
fn drain(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn sba(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    check_and_apply_sbas(g, &mut q).unwrap();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue, ts: Vec<Target>) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut Pick(ts, true)).unwrap();
}
fn count(g: &mut GameState, s: ObjectId) -> usize {
    drain(g).entries.iter().filter(|t| t.source == s).count()
}
fn attack(g: &mut GameState, xs: &[ObjectId]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    let mut cs = CombatState::default();
    let mut q = TriggerQueue::new();
    let ds = xs
        .iter()
        .map(|&id| {
            g.remove_summoning_sickness(id);
            AttackerDeclaration {
                creature: id,
                target: AttackTarget::Player(B),
            }
        })
        .collect::<Vec<_>>();
    refresh(g);
    ironsmith::apply_attacker_declarations(g, &mut cs, &mut q, &ds).unwrap();
    g.combat = Some(cs);
    q
}
fn bar(c: &Case) {
    for live in [false, true] {
        let g = &mut game();
        let x = unit(g, A, 3, 15);
        let y = unit(g, B, 2, if live { 12 } else { 2 });
        let ts = vec![Target::Object(x), Target::Object(y)];
        let e = spell(g, &c.def, A, ts);
        g.push_to_stack(e);
        let swapped = vec![Target::Object(y), Target::Object(x)];
        resolve(g, &mut Pick(swapped.clone(), true));
        assert_eq!(g.damage_on(y), 3);
        assert_eq!(g.damage_on(x), 2);
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].controller, B);
        assert_eq!(g.stack[0].targets, swapped);
        sba(g);
        assert_eq!(g.battlefield.contains(&y), live);
        resolve(g, &mut Pick(vec![], false));
        assert_eq!(g.damage_on(x), if live { 4 } else { 2 });
    }
}
fn god(c: &Case) {
    let g = &mut game();
    load(g, B, Zone::Library, 7);
    fund(g, "2uub");
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let legal = |g: &GameState| {
        ironsmith::compute_legal_actions(g, A)
            .unwrap()
            .iter()
            .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
    };
    assert!(!legal(g));
    let x = put(
        g,
        A,
        &body(1, 1)
            .with_trigger(Trigger::you_gain_life(), vec![Effect::gain_life(1)])
            .with_trigger(Trigger::this_dies(), vec![Effect::gain_life(1)])
            .build(),
    );
    refresh(g);
    assert!(legal(g));
    let ts = vec![Target::Object(x), Target::Player(B)];
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        .unwrap();
    act(g, A, a, &mut Pick(ts.clone(), true)).unwrap();
    assert_eq!(g.stack[0].targets, ts);
    resolve(g, &mut Pick(vec![], true));
    assert_eq!(g.damage_on(x), 4);
    assert_eq!(g.player(A).unwrap().life, 24);
    assert_eq!(g.player(B).unwrap().graveyard.len(), 4);
    assert!(g.stack.is_empty());
    let army = *g.battlefield.iter().find(|&&i| i != x).unwrap();
    assert_eq!(g.counter_count(army, PLUS), 4);
    let q = sba(g);
    assert!(!g.battlefield.contains(&x));
    assert_eq!(q.entries.iter().filter(|v| v.source == x).count(), 2);
    stack(g, q, vec![]);
    assert_eq!(g.stack.len(), 2);
    while !g.stack.is_empty() {
        resolve(g, &mut Pick(vec![], true));
    }
    assert_eq!(g.player(A).unwrap().life, 26);
}
fn source(c: &Case) {
    let bolt = named("lightning-bolt", "Lightning Bolt");
    let soul = named("soul-s-fire", "Soul's Fire");
    let prey = named("prey-upon", "Prey Upon");
    for direct in [false, true] {
        let g = &mut game();
        let x = unit(g, A, 2, 2);
        let y = unit(g, B, 4, 4);
        let s = if c.id == 7227 {
            g.create_object_from_definition(&c.def, A, Zone::Graveyard)
        } else {
            put(g, A, &c.def)
        };
        load(g, A, Zone::Library, 10);
        load(g, B, Zone::Library, 10);
        refresh(g);
        match c.id {
            7227 | 23877 | 24083 => {
                let e = if direct {
                    spell(g, &bolt, A, vec![Target::Player(B)])
                } else {
                    spell(g, &soul, A, vec![Target::Object(x), Target::Player(B)])
                };
                play(g, e);
                assert_eq!(
                    g.player(B).unwrap().life,
                    20 - if direct {
                        if c.id == 23877 { 6 } else { 3 }
                    } else {
                        2
                    }
                );
                if c.id != 23877 {
                    assert_eq!(count(g, s), usize::from(direct));
                }
            }
            64513..=64515 => {
                if direct {
                    let e = spell(g, &bolt, B, vec![Target::Object(s)]);
                    play(g, e);
                } else {
                    let e = StackEntry::ability(
                        x,
                        A,
                        vec![Effect::deal_damage(3, ChooseSpec::SpecificObject(s))],
                    );
                    if c.id == 64515 {
                        g.set_current_controller(x, B).unwrap();
                    }
                    play(g, e);
                }
                assert_eq!(g.damage_on(s), 0);
                let b = direct || c.id == 64515;
                assert_eq!(g.player(A).unwrap().hand.len(), if b { 0 } else { 3 });
                assert_eq!(g.player(B).unwrap().hand.len(), if b { 3 } else { 0 });
            }
            8137 | 45115 | 53050 | 61005 => {
                let menu = |g: &GameState| {
                    ironsmith::compute_legal_actions(g, A)
                        .unwrap()
                        .iter()
                        .any(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==s))
                };
                if c.id == 8137 {
                    assert!(!menu(g));
                }
                let e = if direct {
                    spell(g, &bolt, A, vec![Target::Object(y)])
                } else if c.id == 45115 {
                    StackEntry::ability(
                        s,
                        A,
                        vec![Effect::fight(
                            ChooseSpec::SpecificObject(x),
                            ChooseSpec::SpecificObject(s),
                        )],
                    )
                } else {
                    spell(g, &prey, A, vec![Target::Object(x), Target::Object(y)])
                };
                play(g, e);
                match c.id {
                    8137 => assert_eq!(menu(g), !direct),
                    45115 => {
                        let q = drain(g);
                        assert_eq!(
                            q.entries.iter().filter(|e| e.source == s).count(),
                            usize::from(!direct)
                        );
                        if !direct {
                            stack(g, q, vec![]);
                            resolve(g, &mut Pick(vec![], true));
                            assert_eq!(g.player(A).unwrap().hand.len(), 1);
                        }
                    }
                    53050 => {
                        assert_eq!(g.damage_on(y), if direct { 4 } else { 2 });
                        assert_eq!(g.damage_on(x), if direct { 0 } else { 4 });
                    }
                    61005 => {
                        assert_eq!(g.damage_on(y), 0);
                        assert_eq!(
                            g.counter_count(y, CounterType::MinusOneMinusOne),
                            if direct { 3 } else { 2 }
                        );
                        assert_eq!(g.damage_on(x), if direct { 0 } else { 4 });
                    }
                    _ => unreachable!(),
                }
            }
            _ => unreachable!(),
        }
    }
}
fn predation(c: &Case) {
    for fail in [false, true] {
        let g = &mut game();
        let x = if c.id == 40512 {
            let h = g.create_object_from_definition(&body(2, 10).build(), A, Zone::Hand);
            let id = g.move_object_by_effect(h, Zone::Battlefield).unwrap();
            let key = g.object(id).unwrap().stable_id;
            assert_eq!(
                g.turn_store
                    .turn_history
                    .object_entered_battlefield_controller_this_turn(key),
                Some(A)
            );
            id
        } else {
            unit(g, A, if fail && c.id == 71149 { 0 } else { 2 }, 10)
        };
        let y = unit(g, B, 3, 9);
        match c.id {
            22313 => {
                let z = unit(g, B, 1, 9);
                let e = spell(g, &c.def, A, vec![]);
                play(g, e);
                let mut wounds = g
                    .battlefield
                    .iter()
                    .filter(|&&i| i != x && i != y && i != z)
                    .map(|&i| g.damage_on(i))
                    .collect::<Vec<_>>();
                wounds.sort();
                assert_eq!(wounds, vec![1, 3]);
                assert_eq!(g.damage_on(y), 4);
                assert_eq!(g.damage_on(z), 4);
            }
            40512 | 71149 => {
                let e = spell(g, &c.def, A, vec![Target::Object(x), Target::Object(y)]);
                if c.id == 40512 && fail {
                    gone(g, y);
                }
                play(g, e);
                if c.id == 40512 {
                    assert_eq!(g.counter_count(x, PLUS), 1);
                    assert_eq!(g.damage_on(x), if fail { 0 } else { 3 });
                    if !fail {
                        assert_eq!(g.damage_on(y), 3);
                    }
                } else {
                    assert_eq!(g.damage_on(x), 3);
                    sba(g);
                    assert_eq!(g.battlefield.contains(&y), fail);
                }
            }
            14808 => {
                if fail {
                    change(
                        g,
                        x,
                        Modification::AddAbility(StaticAbility::protection(
                            ProtectionFrom::CardType(Enchantment),
                        )),
                    );
                }
                let e = spell(g, &c.def, A, vec![Target::Object(x)]);
                play(g, e);
                let q = drain(g);
                stack(g, q, vec![Target::Object(y)]);
                assert_eq!(g.stack.len(), usize::from(!fail));
                if !fail {
                    resolve(g, &mut Pick(vec![], true));
                    assert_eq!(g.damage_on(y), 3);
                } else {
                    assert_eq!(g.damage_on(x), 0);
                }
            }
            19233 => {
                let l = put(g, A, &named("forest", "Forest"));
                let e = spell(g, &c.def, A, vec![Target::Object(l)]);
                play(g, e);
                let q = drain(g);
                stack(g, q, vec![Target::Object(x), Target::Object(y)]);
                assert_eq!(g.stack.len(), 1);
                if fail {
                    gone(g, y);
                } else {
                    gone(g, x);
                }
                resolve(g, &mut Pick(vec![], true));
                assert_eq!(g.damage_on(if fail { x } else { y }), 0);
            }
            _ => unreachable!(),
        }
    }
}
fn death(c: &Case) {
    for before in [false, true] {
        let g = &mut game();
        let x = unit(g, A, 1, 4);
        let y = unit(g, B, 2, 4);
        let z = unit(g, A, 1, 4);
        let _ = attack(g, &[x, z]);
        if !before {
            let mut cs = g.combat.take().unwrap();
            ironsmith::combat_state::declare_blockers(g, &mut cs, vec![(y, x)]).unwrap();
            g.combat = Some(cs);
            g.turn.step = Some(Step::DeclareBlockers);
        }
        let e = spell(g, &c.def, A, vec![]);
        play(g, e);
        assert_eq!(g.battlefield.contains(&x), before);
        assert_eq!(g.battlefield.contains(&y), before);
        assert!(g.battlefield.contains(&z));
    }
}
fn grothama(c: &Case) {
    for yes in [false, true] {
        let g = &mut game();
        let s = put(g, B, &c.def);
        load(g, A, Zone::Library, 30);
        if c.id == 28977 {
            let e = spell(g, &named("blaze", "Blaze"), A, vec![Target::Object(s)]).with_x(10);
            play(g, e);
            assert_eq!(g.damage_on(s), 10);
            let q = sba(g);
            stack(g, q, vec![]);
            resolve(g, &mut Pick(vec![], true));
            assert_eq!(g.player(A).unwrap().hand.len(), 10);
            return;
        }
        let x = unit(g, A, if c.id == 28978 { 10 } else { 1 }, 15);
        let y = unit(
            g,
            A,
            if c.id == 28978 { 10 } else { 1 },
            if c.id == 28978 { 15 } else { 1 },
        );
        let q = attack(g, &[x, y]);
        assert_eq!(q.entries.len(), 2);
        stack(g, q, vec![]);
        assert!(g.stack.iter().all(|e| e.controller == A));
        while !g.stack.is_empty() {
            resolve(g, &mut Pick(vec![], yes));
            let q = sba(g);
            stack(g, q, vec![]);
        }
        if !yes {
            assert_eq!(g.damage_on(s), 0);
            assert_eq!(g.damage_on(x), 0);
            continue;
        }
        if c.id == 28978 {
            assert!(!g.battlefield.contains(&s));
            assert_eq!(g.damage_on(x) + g.damage_on(y), 10);
            continue;
        }
        assert_eq!(g.damage_on(x), 10);
        assert!(!g.battlefield.contains(&y));
        let cs = g.combat.clone().unwrap();
        assert!(ironsmith::combat_state::is_attacking(&cs, x));
        assert!(!ironsmith::combat_state::is_attacking(&cs, y));
        ironsmith::game_loop::execute_combat_damage_step(g, &cs, false);
        assert_eq!(g.player(B).unwrap().life, 19);
    }
}
fn legal_action(g: &mut GameState, p: PlayerId, id: ObjectId, casting: bool, dm: &mut Pick) {
    g.remove_summoning_sickness(id);
    g.turn.priority_player = Some(p);
    refresh(g);
    let a = ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| match a {
            LegalAction::CastSpell { spell_id, .. } => casting && *spell_id == id,
            LegalAction::ActivateAbility { source, .. } => !casting && *source == id,
            _ => false,
        })
        .expect("legal action");
    act(g, p, a, dm).unwrap();
}
fn choice(c: &Case) {
    for yes in [false, true] {
        let g = &mut game();
        let y = unit(g, B, 2, 20);
        let t = Target::Object(y);
        match c.id {
            376 => {
                let s = put(g, A, &c.def);
                let a = put(g, A, &named("bonesplitter", "Bonesplitter"));
                let q = attack(g, &[s]);
                stack(g, q, vec![]);
                resolve(g, &mut Pick(vec![Target::Object(a)], true));
                assert!(!g.battlefield.contains(&a));
                let q = drain(g);
                stack(g, q, if yes { vec![t] } else { vec![] });
                if yes {
                    gone(g, y);
                }
                resolve(g, &mut Pick(vec![], true));
                assert_eq!(g.counter_count(s, PLUS), u32::from(!yes));
                assert_eq!(g.damage_on(s), 0);
            }
            24838 => {
                let s = put(g, A, &c.def);
                g.turn.phase = Phase::Beginning;
                g.turn.step = Some(Step::Upkeep);
                let mut q = TriggerQueue::new();
                ironsmith::generate_and_queue_step_triggers(g, &mut q);
                put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
                assert_eq!(g.stack[0].object_id, s);
                assert_eq!(g.stack[0].targets, vec![t]);
                if yes {
                    gone(g, y);
                }
                resolve(g, &mut Pick(vec![], false));
                if !yes {
                    assert_eq!(g.damage_on(y), 15);
                }
                assert_eq!(g.player(A).unwrap().life, if yes { 20 } else { 18 });
            }
            25254 | 11155 => {
                let s = put(g, A, &c.def);
                if c.id == 25254 {
                    g.set_chosen_named_option(s, "Dragons".into());
                } else {
                    g.move_object_by_effect(s, Zone::Graveyard).unwrap();
                    let q = drain(g);
                    stack(g, q, vec![]);
                    resolve(g, &mut Pick(vec![], true));
                }
                let d = body(3, 9)
                    .subtypes(vec![Subtype::Dinosaur])
                    .mana_cost(ManaCost::from_generic(0))
                    .with_ability(Ability::static_ability(StaticAbility::flying()))
                    .build();
                let id = g.create_object_from_definition(&d, A, Zone::Hand);
                let key = g.object(id).unwrap().stable_id;
                legal_action(g, A, id, true, &mut Pick(vec![], true));
                while !g.stack.is_empty() {
                    resolve(g, &mut Pick(vec![], true));
                }
                let x = g.find_object_by_stable_id(key).unwrap();
                let q = drain(g);
                stack(g, q, vec![t]);
                assert_eq!(g.stack.last().unwrap().targets, vec![t]);
                resolve(g, &mut Pick(vec![], yes));
                assert_eq!(g.damage_on(x), if yes { 2 } else { 0 });
                assert_eq!(g.damage_on(y), if yes { 3 } else { 0 });
            }
            70899 => {
                for d in &c.faces {
                    g.register_linked_face_definition(d);
                }
                let s = put(g, A, &c.faces[0]);
                // Transform through an effect so the face change is
                // accompanied by its trigger-visible transformed event.
                play(g, StackEntry::ability(s, A, vec![Effect::transform(ChooseSpec::Source)]));
                assert_eq!(g.current_name(s).unwrap(), c.faces[1].card.name);
                let mut q = drain(g);
                q.entries.retain(|e| e.source == s);
                assert_eq!(q.entries.len(), 1);
                stack(g, q, vec![t]);
                assert_eq!(g.stack[0].targets, vec![t]);
                resolve(g, &mut Pick(vec![], yes));
                assert_eq!(g.damage_on(s), if yes { 2 } else { 0 });
            }
            25915 => {
                let s = put(g, A, &c.def);
                let x = unit(g, A, 1, 8);
                let d = CardDefinitionBuilder::new(CardId::new(), "Enemy spell")
                    .card_types(vec![Instant])
                    .mana_cost(ManaCost::from_generic(0))
                    .with_spell_effect(vec![Effect::tap(ChooseSpec::target_creature())])
                    .build();
                let i = g.create_object_from_definition(&d, B, Zone::Hand);
                legal_action(g, B, i, true, &mut Pick(vec![Target::Object(x), t], yes));
                if g.stack.len() == 1 {
                    let q = drain(g);
                    stack(g, q, vec![t]);
                }
                assert_eq!(g.stack.last().unwrap().controller, A);
                assert_eq!(g.stack.last().unwrap().targets, vec![t]);
                resolve(g, &mut Pick(vec![], true));
                assert_eq!(g.damage_on(s), 2);
                assert_eq!(g.damage_on(y), g.current_power(s).unwrap() as u32);
            }
            29308 | 29310 => {
                let s = put(g, A, &c.def);
                for p in [A, B] {
                    if c.id == 29308 || (yes && p == A) {
                        g.create_object_from_definition(
                            &body(3, 1)
                                .with_trigger(
                                    Trigger::this_enters_battlefield(),
                                    vec![Effect::gain_life(1)],
                                )
                                .build(),
                            p,
                            Zone::Library,
                        );
                    }
                }
                let e = ability(g, s, true, false, vec![Target::Player(B)]);
                play(g, e);
                assert!(g.stack.is_empty());
                let xs = g
                    .battlefield
                    .iter()
                    .filter(|&&i| i != s && i != y)
                    .copied()
                    .collect::<Vec<_>>();
                assert_eq!(xs.len(), if c.id == 29308 { 2 } else { usize::from(yes) });
                for &x in &xs {
                    assert_eq!(g.damage_on(x), if c.id == 29308 { 3 } else { 0 });
                }
                let q = sba(g);
                if c.id == 29308 {
                    assert!(xs.iter().all(|x| !g.battlefield.contains(x)));
                    stack(g, q, vec![]);
                    assert_eq!(g.stack.len(), 2);
                }
            }
            36951 => {
                let s = put(g, A, &c.def);
                let e = ability(g, s, false, true, vec![]);
                play(g, e);
                let q = drain(g);
                stack(g, q, vec![t]);
                assert_eq!(g.stack.len(), 3);
                while !g.stack.is_empty() {
                    resolve(g, &mut Pick(vec![], yes));
                }
                assert_eq!(g.damage_on(y), if yes { 24 } else { 0 });
            }
            63192 | 63193 => {
                let s = put(g, A, &c.def);
                let hp = g.current_toughness(s).unwrap();
                let mut picks = vec![];
                for p in [A, B] {
                    unit(g, p, 1, 8);
                    picks.push(Target::Object(unit(g, p, hp, 9)));
                }
                let e = ability(g, s, false, false, vec![]);
                play(g, e);
                let q = drain(g);
                stack(g, q, picks.clone());
                assert_eq!(g.stack[0].controller, A);
                assert_eq!(g.stack[0].targets.len(), 1);
                assert!(picks.contains(&g.stack[0].targets[0]));
                resolve(g, &mut Pick(vec![], true));
                assert_eq!(g.damage_on(s), hp as u32);
                let q = sba(g);
                assert!(!g.battlefield.contains(&s));
                assert!(q.entries.iter().any(|v| v.source == s));
            }
            73872 => {
                for d in &c.faces {
                    g.register_linked_face_definition(d);
                }
                let s = put(g, A, &c.faces[1]);
                let x = unit(g, A, 3, 7);
                let a = put(g, A, &named("bonesplitter", "Bonesplitter"));
                let baseline = g.current_abilities(a).unwrap().len();
                let e = ability(g, s, true, true, vec![]);
                play(g, e);
                let late = unit(g, A, 2, 4);
                change(g, a, Modification::AddCardTypes(vec![Creature]));
                assert!(g.current_abilities(late).unwrap().is_empty());
                assert_eq!(g.current_abilities(a).unwrap().len(), baseline);
                fund(g, "1");
                legal_action(g, A, x, false, &mut Pick(vec![t], true));
                // The chapter also returns the front face, whose entry
                // trigger may be queued on top of the fight. Check the
                // actual activation before resolving any intervening entry.
                let fight = g.stack.iter().position(|e| e.object_id == x && e.is_ability)
                    .expect("the original creature activated its granted fight");
                assert_eq!(g.stack[fight].targets, vec![t]);
                while g.stack.len() > fight + 1 {
                    let other = g.stack.last().unwrap();
                    assert!(other.is_ability && other.object_id != x);
                    resolve(g, &mut Pick(vec![], false));
                }
                assert_eq!(g.stack.last().unwrap().targets, vec![t]);
                resolve(g, &mut Pick(vec![], true));
                assert_eq!(g.damage_on(y), 3);
            }
            _ => unreachable!(),
        }
    }
}
fn power(c: &Case) {
    let g = &mut game();
    let y = unit(g, B, 2, 15);
    match c.id {
        3444 => {
            let s = put(g, A, &c.faces[1]);
            let x = unit(g, A, 2, 7);
            let e = ability(g, s, false, true, vec![]);
            play(g, e);
            let e = ability(g, x, false, false, vec![Target::Object(y)]);
            g.push_to_stack(e);
            g.add_counters(x, PLUS, 3).unwrap();
            let mut h = g.clone();
            gone(&mut h, x);
            for game in [g, &mut h] {
                resolve(game, &mut Pick(vec![], true));
                assert_eq!(game.damage_on(y), 5);
            }
        }
        15719 | 13852 => {
            let lord = named("lord-of-extinction", "Lord of Extinction");
            load(g, B, Zone::Graveyard, 4);
            let x = g.create_object_from_definition(
                &lord,
                A,
                if c.id == 15719 {
                    Zone::Graveyard
                } else {
                    Zone::Hand
                },
            );
            if c.id == 15719 {
                assert_eq!(g.current_power(x), Some(5), "Lord before moving");
                let e = spell(g, &c.def, A, vec![Target::Object(x), Target::Object(y)]);
                play(g, e);
                assert_eq!(g.player(A).unwrap().library.len(), 1);
                assert_eq!(g.damage_on(y), 5);
            } else {
                let s = put(g, A, &c.def);
                let e = ability(g, s, true, false, vec![Target::Player(B)]);
                play(g, e);
                assert_eq!(g.player(B).unwrap().life, 15);
            }
        }
        18186 => {
            let x = put(g, A, &body(4, 8).subtypes(vec![Subtype::Dragon]).build());
            let i = g.create_object_from_definition(&c.def, A, Zone::Hand);
            fund(g, "1r");
            legal_action(
                g,
                A,
                i,
                true,
                &mut Pick(vec![Target::Object(y), Target::Object(x)], true),
            );
            assert_eq!(g.stack.last().unwrap().optional_costs_paid.times_paid(0), 1);
            g.add_counters(x, PLUS, 2).unwrap();
            refresh(g);
            let mut h = g.clone();
            gone(&mut h, x);
            for game in [g, &mut h] {
                resolve(game, &mut Pick(vec![], true));
                assert_eq!(game.damage_on(y), 6);
            }
        }
        39582 => {
            load(g, B, Zone::Graveyard, 3);
            let x = put(g, A, &c.def);
            refresh(g);
            assert_eq!(g.current_toughness(x), Some(3));
            let e = spell(
                g,
                &named("lightning-bolt", "Lightning Bolt"),
                B,
                vec![Target::Object(x)],
            );
            play(g, e);
            assert_eq!(g.damage_on(x), 3);
            sba(g);
            assert!(g.battlefield.contains(&x));
            assert_eq!(g.current_toughness(x), Some(4));
        }
        _ => unreachable!(),
    }
}
fn gear(c: &Case) {
    let g = &mut game();
    let y = unit(g, B, 1, 10);
    let t = Target::Object(y);
    let x = put(g, A, &body(4, 8).lifelink().build());
    let s = put(g, A, if c.id == 69145 { &c.faces[1] } else { &c.def });
    if matches!(c.id, 5296 | 5304) {
        change(g, x, Modification::AddAbility(StaticAbility::deathtouch()));
        fund(g, "2r");
        legal_action(g, A, s, false, &mut Pick(vec![t, Target::Object(x)], true));
        assert!(!g.battlefield.contains(&x));
        resolve(g, &mut Pick(vec![], true));
        sba(g);
        assert!(g.battlefield.contains(&y));
        assert_eq!(g.damage_on(y), if c.id == 5296 { 4 } else { 1 });
        assert_eq!(g.player(A).unwrap().life, 20);
        return;
    }
    change(g, x, Modification::SetColors(ColorSet::GREEN));
    attach(g, s, x);
    match c.id {
        6759 => {
            hit(g, y, Target::Object(x), 3);
            let q = drain(g);
            stack(g, q, vec![t]);
            assert_eq!(g.stack[0].object_id, s);
            resolve(g, &mut Pick(vec![], true));
        }
        30215 | 64101 | 68304 => {
            if c.id != 64101 {
                change(
                    g,
                    y,
                    Modification::AddAbility(StaticAbility::protection(ProtectionFrom::Color(
                        ColorSet::GREEN,
                    ))),
                );
            }
            let q = attack(g, &[x]);
            stack(g, q, vec![t]);
            assert_eq!(g.stack[0].object_id, if c.id == 64101 { x } else { s });
            resolve(g, &mut Pick(vec![], true));
            if c.id == 64101 {
                let q = drain(g);
                stack(g, q, vec![t]);
                resolve(g, &mut Pick(vec![], true));
            }
        }
        6763 | 41112 | 52325 | 60803 | 69145 => {
            fund(g, "1r");
            if matches!(c.id, 6763 | 52325 | 69145) {
                change(
                    g,
                    y,
                    Modification::AddAbility(StaticAbility::protection(if c.id == 69145 {
                        ProtectionFrom::Color(ColorSet::RED)
                    } else {
                        ProtectionFrom::CardType(Artifact)
                    })),
                );
            }
            if c.id == 41112 {
                change(
                    g,
                    y,
                    Modification::AddAbility(StaticAbility::protection(ProtectionFrom::Color(
                        ColorSet::RED,
                    ))),
                );
            }
            let to = if c.id == 60803 { Target::Player(B) } else { t };
            legal_action(g, A, x, false, &mut Pick(vec![to], true));
            assert_eq!(g.stack[0].object_id, x);
            assert_eq!(g.stack[0].targets, vec![to]);
            resolve(g, &mut Pick(vec![], true));
        }
        _ => unreachable!(),
    }
    let (wounds, life) = match c.id {
        6759 => (3, 23),
        30215 => (1, 20),
        64101 => (2, 22),
        68304 => (2, 20),
        41112 => (1, 21),
        60803 => {
            assert_eq!(g.player(B).unwrap().life, 19);
            (0, 21)
        }
        _ => (0, 20),
    };
    assert_eq!(g.damage_on(y), wounds);
    assert_eq!(g.player(A).unwrap().life, life);
}
fn aura(c: &Case) {
    let g = &mut game();
    load(g, A, Zone::Library, 8);
    let s = put(g, A, &c.def);
    let x = unit(g, if matches!(c.id, 14639 | 46963) { B } else { A }, 5, 9);
    attach(g, s, x);
    if c.id == 61751 {
        g.player_mut(A).unwrap().life = 1;
        let z = unit(g, B, 1, 4);
        let mut cs = CombatState::default();
        cs.attackers.push(ironsmith::AttackerInfo {
            creature: z,
            target: AttackTarget::Player(A),
        });
        // A trampling attacker hits the player as the linked blocker deals damage.
        g.turn.active_player = B;
        change(g, z, Modification::AddAbility(StaticAbility::trample()));
        change(
            g,
            z,
            Modification::ModifyPowerToughness {
                power: 9,
                toughness: 0,
            },
        );
        cs.blockers.insert(z, vec![x]);
        cs.blocked_attackers.insert(z);
        cs.block_declaration_complete = true;
        let events = ironsmith::game_loop::execute_combat_damage_step(g, &cs, false);
        let mut q = TriggerQueue::new();
        ironsmith::game_loop::queue_combat_damage_triggers(g, &events, &mut q);
        try_drain_pending_trigger_events(g, &mut q).unwrap();
        assert!(q.entries.iter().any(|e| e.source == s));
        assert_eq!(g.player(A).unwrap().life, 0);
        check_and_apply_sbas(g, &mut q).unwrap();
        assert!(g.player(A).unwrap().has_lost);
        return;
    }
    if c.id == 14638 {
        for (ty, ct) in [
            (Planeswalker, CounterType::Loyalty),
            (Battle, CounterType::Defense),
        ] {
            let t = put(
                g,
                B,
                &CardDefinitionBuilder::new(CardId::new(), "Other")
                    .card_types(vec![ty])
                    .build(),
            );
            g.add_counters(t, ct, 6).unwrap();
            hit(g, x, Target::Object(t), 3);
            assert_eq!(g.counter_count(t, ct), 3);
            assert_eq!(count(g, s), 0);
        }
    }
    hit(g, x, Target::Player(A), 1);
    assert_eq!(count(g, s), 0);
    for amount in [1, 5] {
        hit(g, x, Target::Player(B), amount);
        let q = drain(g);
        assert_eq!(q.entries.iter().filter(|e| e.source == s).count(), 1);
        stack(g, q, vec![]);
        resolve(g, &mut Pick(vec![], true));
    }
    assert_eq!(g.player(A).unwrap().hand.len(), 2);
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "bar" => bar(c),
        "god" => god(c),
        "source" => source(c),
        "predation" => predation(c),
        "death" => death(c),
        "grothama" => grothama(c),
        "choice" => choice(c),
        "power" => power(c),
        "gear" => gear(c),
        "aura" => aura(c),
        _ => unreachable!(),
    }
}
