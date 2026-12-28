//! Obsessive Astronomer through Ondu Spiritdancer.
use super::myriad::{act, fund};
use super::*;
use CardType::*;
use Target::Object as O;
use ironsmith::{
    Ability, AbilityKind, AttackTarget, AttackerInfo, ChooseSpec, ColorSet, CombatState,
    DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, ObjectFilter, StackEntry,
    StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectObjectsContext, TargetsContext},
    game_loop::{
        build_target_assignments, execute_combat_damage_step,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, queue_combat_damage_triggers, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    triggers::Trigger,
};
const BF: Zone = Zone::Battlefield;

const PLUS: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct Pick {
    no: bool,
    targets: Vec<Target>,
    ids: Vec<ObjectId>,
    all: bool,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.no && c.can_accept
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.targets.is_empty() {
            return First.decide_targets(g, c);
        }
        for t in &self.targets {
            assert!(c.requirements.iter().any(|r| r.legal_targets.contains(t)))
        }
        self.targets.clone()
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if self.no && c.min == 0 {
            return vec![];
        }
        if self.all || !self.ids.is_empty() {
            return c
                .candidates
                .iter()
                .filter(|x| x.legal && (self.all || self.ids.contains(&x.id)))
                .take(c.max.unwrap_or(usize::MAX))
                .map(|x| x.id)
                .collect();
        }
        First.decide_objects(g, c)
    }
}
fn named(r: &str, n: &str) -> CardDefinition {
    subject(&json!({"route":r,"faces":[n]})).remove(0)
}
fn piece(t: CardType) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Specimen")
        .card_types(vec![t])
        .mana_cost(ManaCost::from_generic(1))
        .power_toughness(PowerToughness::fixed(2, 6))
}
fn add(g: &mut GameState, p: PlayerId, t: CardType) -> ObjectId {
    g.create_object_from_definition(&piece(t).build(), p, BF)
}
fn fresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap()
}
fn pop(g: &mut GameState, d: &mut Pick) {
    resolve_stack_entry_with(g, d).unwrap().expect_complete();
    fresh(g)
}
fn drain(g: &mut GameState, d: &mut Pick) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, d).unwrap()
}
fn step(g: &mut GameState, t: Step, d: &mut Pick) {
    g.turn.phase = if t == Step::Upkeep {
        Phase::Beginning
    } else if t == Step::End {
        Phase::Ending
    } else {
        Phase::Combat
    };
    g.turn.step = Some(t);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    put_triggers_on_stack_with_dm(g, &mut q, d).unwrap()
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let s = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(s, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    fresh(g)
}
fn remove(g: &mut GameState, x: ObjectId) -> ObjectId {
    let z = g.move_object_by_effect(x, Zone::Exile).unwrap();
    fresh(g);
    z
}
fn stock(g: &mut GameState, z: Zone, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&piece(Artifact).build(), A, z);
    }
}
fn program(
    g: &mut GameState,
    s: ObjectId,
    activated: bool,
    n: usize,
    ts: Vec<Target>,
    m: Option<Vec<usize>>,
) {
    fresh(g);
    let (idx, p) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(a) if activated => Some((i, a.effects)),
            AbilityKind::Triggered(a) if !activated => Some((i, a.effects)),
            _ => None,
        })
        .nth(n)
        .unwrap();
    let r = requirements(g, &p, A, Some(s), m.as_deref());
    let o = g.object(s).unwrap();
    let mut e = StackEntry::ability(s, A, p)
        .with_ability_index(idx)
        .with_chosen_modes(m)
        .with_source_info(o.stable_id, o.name.to_string());
    e.target_assignments = build_target_assignments(&r, &ts, 0).unwrap();
    e.targets = ts;
    g.push_to_stack(e)
}
fn castable(g: &GameState, x: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
}
fn ability(g: &mut GameState, s: ObjectId, a: bool, n: usize, ts: Vec<Target>) {
    program(g, s, a, n, ts, None)
}
fn apply(g: &mut GameState, s: ObjectId, e: Effect) {
    g.push_to_stack(StackEntry::ability(s, A, vec![e]));
    pop(g, &mut Pick::default())
}
fn hit(g: &mut GameState, s: ObjectId, x: ObjectId, n: i32) {
    apply(g, s, Effect::deal_damage(n, ChooseSpec::SpecificObject(x)))
}
fn sba(g: &mut GameState) {
    for _ in 0..6 {
        if !ironsmith::rules::state_based::apply_state_based_actions_with(g, &mut First).unwrap() {
            fresh(g);
            return;
        }
    }
    panic!("sba loop")
}
fn cast(g: &mut GameState, s: ObjectId, d: &mut Pick) {
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==s))
        .unwrap();
    act(g, A, a, d).unwrap()
}
fn start(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let mut d = Pick::default();
        if c.id == 46336 {
            for (i, t) in [
                Artifact,
                Enchantment,
                Creature,
                if alt { Land } else { Creature },
            ]
            .into_iter()
            .enumerate()
            {
                let mut def = piece(t).build();
                if i > 1 {
                    def.card.supertypes.push(if i == 2 {
                        ironsmith::Supertype::Legendary
                    } else {
                        ironsmith::Supertype::Snow
                    });
                    def.card.subtypes.push(if i == 2 {
                        Subtype::Human
                    } else {
                        Subtype::Scout
                    })
                }
                g.create_object_from_definition(&def, A, Zone::Library);
            }
            let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.object_mut(s).unwrap().x_value = Some(4);
            g.push_to_stack(StackEntry::new(s, A).with_x(4));
            pop(&mut g, &mut d);
            assert_eq!(g.battlefield.len(), if alt { 4 } else { 3 });
            assert!(
                g.battlefield
                    .iter()
                    .all(|&i| g.current_has_subtype(i, Subtype::Spirit))
            );
            continue;
        }
        let s = g.create_object_from_definition(&c.def, if c.id == 46334 { B } else { A }, BF);
        if c.id == 46265 {
            stock(&mut g, Zone::Hand, 2);
            stock(&mut g, Zone::Library, 3);
            d.no = !alt;
            d.all = alt;
            ability(&mut g, s, false, 0, vec![]);
            pop(&mut g, &mut d);
            assert_eq!(g.player(A).unwrap().hand.len(), 2);
            assert_eq!(
                g.player(A).unwrap().graveyard.len(),
                if alt { 2 } else { 0 }
            )
        } else {
            let k = g.object(s).unwrap().stable_id;
            change(&mut g, s, Modification::ChangeController(A));
            d.no = !alt;
            step(&mut g, Step::End, &mut d);
            assert_eq!(g.stack[0].controller, A);
            pop(&mut g, &mut d);
            assert_eq!(g.battlefield.contains(&s), !alt);
            g.effect_store.continuous_effects.cleanup_end_of_turn();
            fresh(&mut g);
            for p in [B, A] {
                g.turn.turn_number += 1;
                g.turn.active_player = p;
                g.turn.priority_player = Some(p);
                step(&mut g, Step::Upkeep, &mut d);
                assert_eq!(g.stack.len(), usize::from(p == A && alt));
                if !g.stack.is_empty() {
                    pop(&mut g, &mut d)
                }
            }
            let id = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(g.current_controller(id), Some(B));
            assert_eq!(id != s, alt)
        }
    }
}
fn copies(c: &Case) {
    let mut g = game();
    let mut d = Pick::default();
    let s = g.create_object_from_definition(&c.def, A, BF);
    let oc = c.id < 46350;
    let mut v = piece(Creature)
        .token()
        .with_trigger(
            Trigger::this_enters_battlefield(),
            vec![Effect::gain_life(1)],
        )
        .build();
    v.card.card_types.push(Artifact);
    apply(&mut g, s, Effect::create_tokens(v, 1));
    drain(&mut g, &mut d);
    assert_eq!(g.stack.len(), 1);
    pop(&mut g, &mut d);
    let x = *g.battlefield.iter().find(|&&i| i != s).unwrap();
    g.tap(x);
    g.add_counters(x, PLUS, 2);
    change(
        &mut g,
        x,
        Modification::ModifyPowerToughness {
            power: 1,
            toughness: 1,
        },
    );
    assert_eq!(g.current_power(x), Some(5));
    if oc {
        g.grant_citys_blessing(A);
        change(&mut g, x, Modification::AddAbility(StaticAbility::shroud()));
        step(&mut g, Step::End, &mut d);
        assert_eq!(g.stack.len(), 1);
        assert!(g.stack[0].targets.is_empty())
    } else if c.id == 46665 {
        program(&mut g, s, false, 0, vec![O(x)], Some(vec![1]))
    } else {
        d.targets = vec![O(x)];
        step(&mut g, Step::End, &mut d);
        assert_eq!(g.stack.len(), 1)
    }
    pop(&mut g, &mut d);
    let xs: Vec<_> = g
        .battlefield
        .iter()
        .copied()
        .filter(|&i| i != x && g.object(i).unwrap().name == "Specimen")
        .collect();
    assert_eq!(xs.len(), 1);
    let id = xs[0];
    assert!(!g.is_tapped(id));
    assert_eq!(g.counter_count(id, PLUS), 0);
    assert_eq!(g.current_power(id), Some(2));
    drain(&mut g, &mut d);
    assert_eq!(g.stack.len(), 1);
    pop(&mut g, &mut d);
    assert_eq!(g.player(A).unwrap().life, 22)
}
fn odric(c: &Case) {
    let mut g = game();
    let mut d = Pick::default();
    let s = g.create_object_from_definition(&c.def, A, BF);
    let x = add(&mut g, A, Creature);
    for color in [ColorSet::BLUE, ColorSet::WHITE] {
        let def = piece(Creature)
            .lifelink()
            .with_ability(Ability::static_ability(StaticAbility::hexproof_from(
                ObjectFilter::default().with_colors(color),
            )))
            .build();
        g.create_object_from_definition(&def, A, BF);
    }
    fresh(&mut g);
    ability(&mut g, s, false, 0, vec![]);
    pop(&mut g, &mut d);
    if c.id == 46392 {
        assert_eq!(
            g.battlefield
                .iter()
                .filter(|&&i| g.current_has_subtype(i, Subtype::Blood))
                .count(),
            2
        )
    } else {
        for color in [ColorSet::BLUE, ColorSet::WHITE] {
            assert!(g.current_abilities(x).unwrap().iter().any(|a|matches!(&a.kind,AbilityKind::Static(t)if t.hexproof_from_filter().is_some_and(|f|f.colors==Some(color)))))
        }
        let z = add(&mut g, B, Creature);
        hit(&mut g, x, z, 2);
        assert_eq!(g.player(A).unwrap().life, 22)
    }
}
fn combat(c: &Case) {
    for alt in [true, false] {
        let mut g = game();
        let mut d = Pick::default();
        let s = g.create_object_from_definition(&c.def, A, BF);
        let mut cs = CombatState::default();
        let mut q = TriggerQueue::new();
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        g.remove_summoning_sickness(s);
        fresh(&mut g);
        ironsmith::apply_attacker_declarations(
            &mut g,
            &mut cs,
            &mut q,
            &[ironsmith::AttackerDeclaration {
                creature: s,
                target: AttackTarget::Player(B),
            }],
        )
        .unwrap();
        g.combat = Some(cs.clone());
        if matches!(c.id, 46454 | 46455) {
            let z = add(&mut g, B, Creature);
            let y = add(&mut g, B, Creature);
            d.no = !alt;
            d.ids = vec![z];
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut d).unwrap();
            pop(&mut g, &mut d);
            g.turn.step = Some(Step::DeclareBlockers);
            assert_eq!(
                ironsmith::combat_state::declare_blockers(&g, &mut cs.clone(), vec![(y, s)])
                    .is_ok(),
                alt
            );
            if !alt && c.id == 46454 {
                d.no = false;
                g.untap(s);
                g.turn.step = Some(Step::DeclareAttackers);
                cs = CombatState::default();
                g.combat = None;
                let mut second = TriggerQueue::new();
                ironsmith::apply_attacker_declarations(
                    &mut g,
                    &mut cs,
                    &mut second,
                    &[ironsmith::AttackerDeclaration {
                        creature: s,
                        target: AttackTarget::Player(B),
                    }],
                )
                .unwrap();
                g.combat = Some(cs.clone());
                assert_eq!(second.entries.len(), 1);
                put_triggers_on_stack_with_dm(&mut g, &mut second, &mut d).unwrap();
                pop(&mut g, &mut d);
                g.turn.step = Some(Step::DeclareBlockers);
                assert!(!g.battlefield.contains(&z));
                assert!(
                    ironsmith::combat_state::declare_blockers(&g, &mut cs, vec![(y, s)]).is_err()
                )
            }
            continue;
        }
        if c.id == 46349 {
            let bs: Vec<_> = (0..5).map(|_| (add(&mut g, B, Creature), s)).collect();
            g.turn.step = Some(Step::DeclareBlockers);
            ironsmith::combat_state::declare_blockers(&g, &mut cs, bs.clone()).unwrap();
            g.turn.step = Some(Step::CombatDamage);
            g.combat = Some(cs.clone());
            execute_combat_damage_step(&mut g, &cs, false);
            sba(&mut g);
            assert_eq!(
                bs.iter().filter(|(i, _)| g.battlefield.contains(i)).count(),
                4
            )
        } else {
            let a = g.create_object_from_definition(&piece(Land).build(), A, Zone::Library);
            let b = g.create_object_from_definition(&piece(Creature).build(), A, Zone::Library);
            d.ids = vec![a, b];
            d.no = !alt;
            g.turn.step = Some(Step::CombatDamage);
            let events = execute_combat_damage_step(&mut g, &cs, false);
            queue_combat_damage_triggers(&mut g, &events, &mut q);
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut d).unwrap();
            pop(&mut g, &mut d);
            assert_eq!(g.battlefield.len(), if alt { 3 } else { 1 })
        }
    }
}
fn ogre(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let mut d = Pick::default();
        let hand = matches!(c.id, 46409 | 46457);
        let temple = matches!(c.id, 46474 | 46477);
        let s = g.create_object_from_definition(
            if temple {
                c.faces.last().unwrap()
            } else {
                &c.def
            },
            A,
            if hand { Zone::Hand } else { BF },
        );
        fresh(&mut g);
        let offered = |g: &GameState| {
            ironsmith::compute_legal_actions(g, A)
                .unwrap()
                .iter()
                .any(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==s))
        };
        match c.id {
            46409 => {
                let x = g.create_object_from_definition(
                    &piece(Creature).subtypes(vec![Subtype::Human]).build(),
                    A,
                    BF,
                );
                let y = add(&mut g, A, Creature);
                stock(&mut g, Zone::Library, 3);
                fund(&mut g, "u");
                cast(&mut g, s, &mut d);
                remove(&mut g, if alt { x } else { y });
                pop(&mut g, &mut d);
                assert_eq!(g.player(A).unwrap().hand.len(), 2)
            }
            46445 => {
                fund(&mut g, "1");
                assert!(!offered(&g));
                change(&mut g, s, Modification::ChangeController(B));
                assert!(offered(&g));
                stock(&mut g, Zone::Library, 1);
                let a = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==s))
                    .unwrap();
                act(&mut g, A, a, &mut d).unwrap();
                pop(&mut g, &mut d);
                assert_eq!(g.current_controller(s), Some(A));
                assert_eq!(g.counter_count(s, CounterType::MinusOneMinusOne), 1)
            }
            46446 => {
                let x =
                    g.create_object_from_definition(&named("ponder", "Ponder"), A, Zone::Graveyard);
                fund(&mut g, "urr");
                d.no = !alt;
                ability(&mut g, s, false, 0, vec![O(x)]);
                pop(&mut g, &mut d);
                assert_eq!(g.stack.len(), usize::from(alt));
                if !alt {
                    assert!(!castable(&g, x))
                }
            }
            46447 => {
                let n = g.current_toughness(s).unwrap();
                change(
                    &mut g,
                    s,
                    Modification::ModifyPowerToughness {
                        power: 0,
                        toughness: if alt { -n } else { 1 - n },
                    },
                );
                sba(&mut g);
                assert_eq!(g.battlefield.contains(&s), !alt)
            }
            46448 => {
                let n = g.current_toughness(s).unwrap();
                let x = add(&mut g, B, Creature);
                let y = add(&mut g, B, Creature);
                if alt {
                    hit(&mut g, x, s, n)
                } else {
                    hit(&mut g, x, s, n - 1);
                    hit(&mut g, y, s, 1)
                }
                assert_eq!(g.damage_on(s), n as u32);
                sba(&mut g);
                assert_eq!(g.battlefield.contains(&s), !alt)
            }
            46457 => {
                let x = add(&mut g, B, Creature);
                fund(&mut g, if alt { "3ur" } else { "4r" });
                cast(&mut g, s, &mut d);
                pop(&mut g, &mut d);
                d.targets = vec![O(x)];
                d.no = true;
                drain(&mut g, &mut d);
                assert_eq!(g.stack.len(), usize::from(alt));
                if alt {
                    pop(&mut g, &mut d);
                    assert_eq!(g.player(B).unwrap().hand.len(), 1)
                }
            }
            46458 => {
                let def = piece(Creature).subtypes(vec![Subtype::Rat]).build();
                let x = g.create_object_from_definition(&def, A, BF);
                let y = g.create_object_from_definition(&def, B, BF);
                fresh(&mut g);
                assert!(g.object_has_ability(x, &StaticAbility::deathtouch()));
                assert!(!g.object_has_ability(y, &StaticAbility::deathtouch()));
                remove(&mut g, s);
                assert!(!g.object_has_ability(x, &StaticAbility::deathtouch()))
            }
            46474 | 46477 => {
                let def = piece(Creature)
                    .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Red]))
                    .build();
                let x = g.create_object_from_definition(&def, A, BF);
                let y = g.create_object_from_definition(&def, A, BF);
                let z = add(&mut g, B, Creature);
                fund(&mut g, "2r");
                hit(&mut g, x, z, 3);
                assert!(!offered(&g));
                if alt {
                    change(&mut g, x, Modification::ChangeController(B))
                } else {
                    remove(&mut g, x);
                }
                hit(&mut g, y, z, 1);
                assert!(offered(&g))
            }
            _ => unreachable!(),
        }
    }
}
fn blink(c: &Case) {
    let mut g = game();
    let mut d = Pick::default();
    let s = g.create_object_from_definition(&c.def, A, BF);
    let x = if c.id == 46488 {
        add(&mut g, A, Creature)
    } else {
        s
    };
    let k = g.object(x).unwrap().stable_id;
    let a = g.create_object_from_definition(&named("holy-strength", "Holy Strength"), A, BF);
    let z = g.create_object_from_definition(&named("bonesplitter", "Bonesplitter"), A, BF);
    let ak = g.object(a).unwrap().stable_id;
    for t in [a, z] {
        assert!(g.attach_object_to_target(t, AttachmentTarget::Object(x)))
    }
    g.add_counters(x, PLUS, 3);
    change(&mut g, x, Modification::AddAbility(StaticAbility::flying()));
    let mut cs = CombatState::default();
    cs.attackers.push(AttackerInfo {
        creature: x,
        target: AttackTarget::Player(B),
    });
    g.combat = Some(cs);
    if c.id == 46488 {
        ability(&mut g, s, false, 1, vec![O(x)])
    } else {
        program(&mut g, s, false, 0, vec![], Some(vec![2]))
    }
    if c.id == 46490 {
        remove(&mut g, x);
    }
    pop(&mut g, &mut d);
    sba(&mut g);
    let new = g.find_object_by_stable_id(k).unwrap();
    assert_ne!(new, x);
    assert_eq!(
        g.object(new).unwrap().zone,
        if c.id == 46490 { Zone::Exile } else { BF }
    );
    assert!(g.object(z).unwrap().attached_to.is_none());
    assert_eq!(
        g.object(g.find_object_by_stable_id(ak).unwrap())
            .unwrap()
            .zone,
        Zone::Graveyard
    );
    assert_eq!(g.counter_count(new, PLUS), 0);
    assert!(!g.object_has_ability(new, &StaticAbility::flying()));
    assert!(g.combat.as_ref().is_none_or(|cs| cs.attackers.is_empty()));
}
fn old(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let mut d = Pick::default();
        let s = g.create_object_from_definition(
            &c.def,
            A,
            match c.id {
                46624 => Zone::Graveyard,
                46631 => Zone::Hand,
                46644 => Zone::Stack,
                _ => BF,
            },
        );
        fresh(&mut g);
        match c.id {
            46617 => {
                step(&mut g, Step::BeginCombat, &mut d);
                pop(&mut g, &mut d);
                let x = *g.battlefield.iter().find(|&&i| i != s).unwrap();
                if alt {
                    let mut cs = CombatState::default();
                    cs.attackers.push(AttackerInfo {
                        creature: x,
                        target: AttackTarget::Player(B),
                    });
                    g.combat = Some(cs);
                    ability(&mut g, s, true, 0, vec![O(x)]);
                    pop(&mut g, &mut d);
                    g.combat = None
                }
                step(&mut g, Step::End, &mut d);
                pop(&mut g, &mut d);
                assert_eq!(g.battlefield.contains(&x), alt);
                g.effect_store.continuous_effects.cleanup_end_of_turn();
                fresh(&mut g);
                g.turn.turn_number += 1;
                step(&mut g, Step::End, &mut d);
                assert!(g.stack.is_empty());
                assert_eq!(g.battlefield.contains(&x), alt)
            }
            46624 => {
                stock(&mut g, Zone::Hand, 2);
                let k = g.object(s).unwrap().stable_id;
                let (idx, effects) = c
                    .def
                    .abilities
                    .iter()
                    .enumerate()
                    .filter_map(|(idx, a)| match &a.kind {
                        AbilityKind::Triggered(t) => Some((idx, t.effects.clone())),
                        _ => None,
                    })
                    .last()
                    .unwrap();
                g.push_to_stack(
                    StackEntry::ability(s, A, effects)
                        .with_ability_index(idx)
                        .with_source_info(k, c.name.clone()),
                );
                if alt {
                    remove(&mut g, s);
                }
                d.all = true;
                pop(&mut g, &mut d);
                assert_eq!(
                    g.object(g.find_object_by_stable_id(k).unwrap())
                        .unwrap()
                        .zone,
                    if alt { Zone::Exile } else { Zone::Hand }
                );
                if !alt {
                    assert_eq!(g.player(A).unwrap().hand.len(), 1);
                    assert_eq!(g.player(A).unwrap().graveyard.len(), 2)
                }
            }
            46631 => {
                let x = g.move_object_by_effect(s, BF).unwrap();
                drain(&mut g, &mut d);
                assert_eq!(g.stack.len(), 1);
                if alt {
                    apply(&mut g, x, Effect::gain_life(1))
                }
                pop(&mut g, &mut d);
                assert_eq!(g.counter_count(x, PLUS), if alt { 2 } else { 0 })
            }
            46638 => {
                let x = creature(&mut g, "Marked", 1, if alt { 1 } else { 2 });
                ability(&mut g, s, true, 0, vec![O(x)]);
                pop(&mut g, &mut d);
                assert!(g.current_has_subtype(x, Subtype::Vampire));
                assert_eq!(g.damage_on(x), 1);
                sba(&mut g);
                assert_eq!(g.battlefield.contains(&x), !alt)
            }
            46644 => {
                g.set_daytime(!alt);
                let x = add(&mut g, B, Creature);
                g.push_to_stack(StackEntry::new(s, A).with_targets(vec![O(x)]));
                pop(&mut g, &mut d);
                assert_eq!(g.current_power(x), Some(if alt { -11 } else { 0 }))
            }
            46647 => {
                stock(&mut g, Zone::Hand, 1);
                let id = g.create_object_from_definition(&piece(Creature).build(), A, Zone::Hand);
                let x = g.move_object_by_effect(id, BF).unwrap();
                drain(&mut g, &mut d);
                assert_eq!(g.stack.len(), 1);
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
                d.no = !alt;
                pop(&mut g, &mut d);
                assert_eq!(g.counter_count(x, PLUS), u32::from(alt));
                assert_eq!(g.current_has_subtype(x, Subtype::Vampire), alt);
                assert_eq!(g.object_has_ability(x, &StaticAbility::haste()), alt)
            }
            46651 => {
                let x = add(&mut g, A, Creature);
                let can = |g: &GameState| {
                    ironsmith::compute_legal_actions(g, A)
                        .unwrap()
                        .iter()
                        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==s))
                        .cloned()
                };
                assert!(can(&g).is_none());
                g.add_counters(x, PLUS, 1);
                let action = can(&g).unwrap();
                d.targets = vec![O(x)];
                act(&mut g, A, action, &mut d).unwrap();
                if alt {
                    g.remove_counters(x, PLUS, 1, None, None);
                }
                pop(&mut g, &mut d);
                if !alt {
                    g.remove_counters(x, PLUS, 1, None, None);
                }
                fresh(&mut g);
                assert_eq!(g.object_has_ability(x, &StaticAbility::lifelink()), !alt);
                assert_eq!(
                    g.object_has_ability(x, &StaticAbility::indestructible()),
                    !alt
                )
            }
            _ => unreachable!(),
        }
    }
}
fn oloro(c: &Case) {
    for alt in [true, false] {
        let mut g = game();
        let mut d = Pick::default();
        let s = g.create_object_from_definition(
            &c.def,
            A,
            if alt && c.id == 46658 {
                Zone::Command
            } else {
                BF
            },
        );
        fresh(&mut g);
        if c.id == 46658 {
            g.set_commander(s);
            g.player_mut(A).unwrap().add_commander(s);
            step(&mut g, Step::Upkeep, &mut d);
            assert_eq!(g.stack.len(), 1);
            pop(&mut g, &mut d);
            assert_eq!(g.player(A).unwrap().life, 22);
            drain(&mut g, &mut d);
            assert_eq!(g.stack.len(), usize::from(!alt));
            continue;
        }
        if c.id == 46660 {
            stock(&mut g, Zone::Library, 2);
            apply(&mut g, s, Effect::gain_life(2));
            drain(&mut g, &mut d);
            assert_eq!(g.stack.len(), 1);
            fund(&mut g, "1");
            d.no = !alt;
            pop(&mut g, &mut d);
            assert_eq!(g.player(A).unwrap().hand.len(), usize::from(alt));
            assert_eq!(g.player(B).unwrap().life, 20 - i32::from(alt));
            continue;
        }
        let mut cs = CombatState::default();
        let def = piece(Creature)
            .lifelink()
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        let mut blockers = vec![];
        let count = if c.id == 46657 {
            g.turn.active_player = B;
            let a = g.create_object_from_definition(&def, A, BF);
            for i in 0..2 {
                let x = g.create_object_from_definition(
                    &piece(Creature)
                        .power_toughness(PowerToughness::fixed(3, 3))
                        .build(),
                    B,
                    BF,
                );
                cs.attackers.push(AttackerInfo {
                    creature: x,
                    target: AttackTarget::Player(A),
                });
                if i == 0 {
                    blockers.push((a, x));
                }
            }
            1
        } else {
            let n = if alt { 2 } else { 1 };
            for _ in 0..n {
                let x = g.create_object_from_definition(&def, A, BF);
                cs.attackers.push(AttackerInfo {
                    creature: x,
                    target: AttackTarget::Player(B),
                });
                if n == 1 {
                    for _ in 0..2 {
                        blockers.push((
                            g.create_object_from_definition(
                                &piece(Creature)
                                    .power_toughness(PowerToughness::fixed(1, 1))
                                    .build(),
                                B,
                                BF,
                            ),
                            x,
                        ))
                    }
                }
            }
            n
        };
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareBlockers);
        g.combat = Some(cs.clone());
        fresh(&mut g);
        ironsmith::combat_state::declare_blockers(&g, &mut cs, blockers).unwrap();
        g.turn.step = Some(Step::CombatDamage);
        g.combat = Some(cs.clone());
        let events = execute_combat_damage_step(&mut g, &cs, false);
        let mut q = TriggerQueue::new();
        queue_combat_damage_triggers(&mut g, &events, &mut q);
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert_eq!(
            g.player(A).unwrap().life,
            if c.id == 46657 {
                19
            } else {
                20 + 2 * count as i32
            }
        );
        assert_eq!(q.entries.iter().filter(|e| e.source == s).count(), count)
    }
}
fn other(c: &Case) {
    for alt in [false, true] {
        let mut d = Pick::default();
        let mut g = game();
        let s = g.create_object_from_definition(
            &c.def,
            A,
            match c.id {
                46669 | 46782 => Zone::Stack,
                46776 => Zone::Hand,
                _ => BF,
            },
        );
        fresh(&mut g);
        match c.id {
            46669 => {
                for _ in 0..2 {
                    g.create_object_from_definition(&piece(Instant).build(), A, Zone::Graveyard);
                }
                let x = add(&mut g, B, Creature);
                if alt {
                    g.add_counters(x, PLUS, 3);
                }
                fresh(&mut g);
                let id = g.object(x).unwrap().stable_id;
                assert_eq!(g.current_power(x), Some(if alt { 5 } else { 2 }));
                g.push_to_stack(StackEntry::new(s, A));
                pop(&mut g, &mut d);
                assert!(g.exile.contains(&g.find_object_by_stable_id(id).unwrap()));
                assert!(!g.battlefield.contains(&x));
                assert_eq!(g.player(B).unwrap().life, if alt { 15 } else { 18 })
            }
            46674 => {
                let n = if alt { 3 } else { 1 };
                g.add_counters(s, PLUS, n);
                stock(&mut g, Zone::Library, 4);
                let watch = piece(Enchantment)
                    .with_trigger(
                        Trigger::enters_battlefield_one_or_more(ObjectFilter::creature(), None),
                        vec![Effect::gain_life(1)],
                    )
                    .build();
                let w = g.create_object_from_definition(&watch, A, BF);
                g.move_object_by_effect(s, Zone::Graveyard).unwrap();
                drain(&mut g, &mut d);
                assert_eq!(g.stack.len(), 1);
                pop(&mut g, &mut d);
                drain(&mut g, &mut d);
                assert_eq!(
                    g.battlefield.iter().filter(|&&i| g.is_face_down(i)).count(),
                    n as usize
                );
                assert_eq!(
                    g.stack.iter().filter(|e| e.object_id == w).count(),
                    n as usize
                )
            }
            46685 => {
                let x = add(&mut g, B, Artifact);
                add(&mut g, A, Land);
                ability(&mut g, s, false, 0, vec![O(x)]);
                if alt {
                    add(&mut g, A, Land);
                }
                let n = if alt { 2 } else { 1 };
                pop(&mut g, &mut d);
                assert!(g.is_tapped(x));
                assert_eq!(g.counter_count(x, CounterType::Stun), n);
                assert_eq!(g.player(A).unwrap().life, 20 + n as i32)
            }
            46688 => {
                let mut faces = subject(
                    &json!({"route":"barkchannel-pathway-tidechannel-pathway","faces":["Barkchannel Pathway","Tidechannel Pathway"]}),
                );
                for f in &faces {
                    g.register_linked_face_definition(f)
                }
                let def = faces.remove(0);
                for _ in 0..2 {
                    g.create_object_from_definition(&def, A, Zone::Library);
                }
                if alt {
                    g.create_object_from_definition(&named("island", "Island"), A, Zone::Library);
                }
                d.all = true;
                ability(&mut g, s, false, 0, vec![]);
                pop(&mut g, &mut d);
                assert_eq!(g.objects_in_zone(Zone::Exile).len(), 1 + usize::from(alt));
                assert_eq!(g.player(A).unwrap().library.len(), 1)
            }
            46712 => {
                use ManaSymbol::*;
                let cost = if alt {
                    ManaCost::from_pips(vec![vec![Red, Green], vec![Green], vec![White, Green]])
                } else {
                    ManaCost::from_symbols(vec![Generic(4), Blue, Red, White])
                };
                g.create_object_from_definition(
                    &piece(Instant).mana_cost(cost).build(),
                    A,
                    Zone::Library,
                );
                ability(&mut g, s, false, 0, vec![]);
                pop(&mut g, &mut d);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 3);
                assert_eq!(g.player(A).unwrap().hand.len(), 1)
            }
            46723 => {
                assert!(!g.current_has_subtype(s, Subtype::Locus));
                let x = g.create_object_from_definition(&named("cloudpost", "Cloudpost"), A, BF);
                assert!(g.current_has_subtype(x, Subtype::Locus));
                assert!(!g.current_has_card_type(s, Land))
            }
            46747 => {
                let x = add(&mut g, B, Creature);
                let n = if alt { 2 } else { 1 };
                g.add_counters(x, PLUS, n);
                ability(&mut g, s, true, 0, vec![O(x)]);
                pop(&mut g, &mut d);
                assert!(g.current_has_subtype(x, Subtype::Frog));
                assert_eq!(g.current_power(x), Some(3 + n as i32));
                assert_eq!(g.current_toughness(x), Some(3 + n as i32))
            }
            46760 => {
                g.turn.active_player = B;
                g.turn.priority_player = Some(A);
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::BeginCombat);
                let x = g.create_object_from_definition(&named("ponder", "Ponder"), A, Zone::Hand);
                fund(&mut g, "2u");
                assert!(!castable(&g, x));
                d.ids = vec![x];
                ability(&mut g, s, true, 0, vec![]);
                pop(&mut g, &mut d);
                assert_eq!(g.stack.len(), 1);
                assert_eq!(g.object(g.stack[0].object_id).unwrap().name, "Ponder")
            }
            46765 => {
                let x = g.create_object_from_definition(
                    &piece(Creature).lifelink().vigilance().flying().build(),
                    A,
                    BF,
                );
                assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
                fresh(&mut g);
                assert_eq!(g.current_power(x), Some(3));
                let y = add(&mut g, B, Creature);
                hit(&mut g, x, y, 3);
                assert_eq!(g.player(A).unwrap().life, 23)
            }
            46776 => {
                g.turn.turn_number = 1;
                g.turn.active_player = if alt { A } else { B };
                g.turn.priority_player = Some(A);
                g.turn.phase = Phase::Beginning;
                g.turn.step = Some(Step::Upkeep);
                let l = g.create_object_from_definition(&named("forest", "Forest"), A, Zone::Hand);
                assert!(castable(&g, s));
                assert!(
                    !ironsmith::compute_legal_actions(&g, A)
                        .unwrap()
                        .contains(&LegalAction::PlayLand { land_id: l })
                );
                cast(&mut g, s, &mut d);
                assert_eq!(g.stack.len(), 1)
            }
            46782 => {
                let [x, y] = [Land, Artifact].map(|ty| {
                    g.create_object_from_definition(&piece(ty).build(), A, Zone::Graveyard)
                });
                let (hand, top) = if alt { (x, y) } else { (y, x) };
                let hk = g.object(hand).unwrap().stable_id;
                let tk = g.object(top).unwrap().stable_id;
                let mut e = StackEntry::new(s, A).with_targets(vec![O(hand), O(top)]);
                let r = requirements(&g, c.def.spell_effect.as_ref().unwrap(), A, Some(s), None);
                e.target_assignments = build_target_assignments(&r, &e.targets, 0).unwrap();
                g.push_to_stack(e);
                pop(&mut g, &mut d);
                assert_eq!(
                    g.object(g.find_object_by_stable_id(hk).unwrap())
                        .unwrap()
                        .zone,
                    Zone::Hand
                );
                assert_eq!(
                    g.player(A).unwrap().library.last().copied(),
                    g.find_object_by_stable_id(tk)
                )
            }
            46824 => {
                let x = add(&mut g, A, Creature);
                let a = g.create_object_from_definition(
                    &named("holy-strength", "Holy Strength"),
                    A,
                    Zone::Stack,
                );
                let key = g.object(a).unwrap().stable_id;
                let mut entry = StackEntry::new(a, A).with_targets(vec![O(x)]);
                let r = requirements(
                    &g,
                    named("holy-strength", "Holy Strength")
                        .spell_effect
                        .as_ref()
                        .unwrap(),
                    A,
                    Some(entry.object_id),
                    None,
                );
                entry.target_assignments = build_target_assignments(&r, &entry.targets, 0).unwrap();
                g.push_to_stack(entry);
                pop(&mut g, &mut d);
                drain(&mut g, &mut d);
                assert_eq!(g.stack.len(), 1);
                assert!(g.stack[0].targets.is_empty());
                let a = g.find_object_by_stable_id(key).unwrap();
                remove(&mut g, x);
                remove(&mut g, s);
                sba(&mut g);
                let y = alt.then(|| {
                    g.create_object_from_definition(&piece(Creature).hexproof().build(), B, BF)
                });
                if let Some(y) = y {
                    d.ids = vec![y]
                }
                pop(&mut g, &mut d);
                let matches: Vec<_> = g
                    .battlefield
                    .iter()
                    .copied()
                    .filter(|&i| i != a && g.object(i).unwrap().name == "Holy Strength")
                    .collect();
                assert_eq!(matches.len(), usize::from(alt));
                if let Some(y) = y {
                    assert_eq!(
                        g.object(matches[0]).unwrap().attached_to,
                        Some(AttachmentTarget::Object(y))
                    )
                }
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "start" => start(c),
        "copy" => copies(c),
        "odric" => odric(c),
        "ogre" => ogre(c),
        "combat" => combat(c),
        "blink" => blink(c),
        "old" => old(c),
        "oloro" => oloro(c),
        "other" => other(c),
        _ => unreachable!(),
    }
}
