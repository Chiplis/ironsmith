//! Not of This World through Observed Stasis. Separate announcement from
//! resolution and vary the battlefield while the actual program is pending.
use super::myriad::{act, fund};
use super::*;
use CardType::*;
use Target::{Object as O, Player as P};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo, ChooseSpec, CombatState, DecisionMaker, Effect,
    LegalAction, ManaCost, ManaSymbol, StackEntry, StaticAbility, Step, Subtype, Target,
    TriggerEvent, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::{
        SelectFirstDecisionMaker as First,
        calculate_effective_mana_cost_with_chosen_targets as quote,
    },
    decisions::context::{
        BooleanContext, DistributeContext, NumberContext, SelectObjectsContext, TargetsContext,
    },
    events::SpellCastEvent,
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
const C: PlayerId = PlayerId(2);
const PLUS: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct Pick {
    ts: Option<Vec<Target>>,
    ids: Vec<ObjectId>,
    n: u32,
    split: bool,
    all: bool,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        self.n.clamp(c.min, c.max)
    }
    fn decide_distribute(&mut self, _: &GameState, c: &DistributeContext) -> Vec<(Target, u32)> {
        if !self.ids.is_empty() && c.total == 2 && c.min_per_target == 0 {
            let each = 2 / self.ids.len() as u32;
            return self.ids.iter().map(|id| (O(*id), each)).collect();
        }
        assert_eq!((c.total, c.min_per_target), (3, 1));
        assert_eq!(c.targets.len(), 2);
        self.split = true;
        let ts = self.ts.as_ref().unwrap();
        vec![(ts[0], 2), (ts[1], 1)]
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(ts) = &self.ts {
            for t in ts {
                assert!(
                    c.requirements.iter().any(|r| r.legal_targets.contains(t)),
                    "{t:?} unavailable"
                )
            }
            ts.clone()
        } else {
            First.decide_targets(g, c)
        }
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let xs: Vec<_> = c
            .candidates
            .iter()
            .filter(|x| x.legal && (self.all || self.ids.contains(&x.id)))
            .take(c.max.unwrap_or(usize::MAX))
            .map(|x| x.id)
            .collect();
        if !xs.is_empty() {
            xs
        } else {
            First.decide_objects(g, c)
        }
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
    g.turn.phase = if t == Step::End {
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
fn ability(g: &mut GameState, s: ObjectId, activated: bool, n: usize, ts: Vec<Target>) {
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
    let r = requirements(g, &p, A, Some(s), None);
    let o = g.object(s).unwrap();
    let mut e = StackEntry::ability(s, A, p)
        .with_ability_index(idx)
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
fn counter(c: &Case) {
    for mode in 0..=3 {
        let mut g = game();
        let x = creature(&mut g, "Giant", 6, 8);
        let f =
            g.create_object_from_definition(&named("forked-bolt", "Forked Bolt"), B, Zone::Stack);
        let mut ts = vec![P(A)];
        if mode > 0 {
            ts.push(O(x))
        }
        g.push_to_stack(StackEntry::new(f, B).with_targets(ts));
        if mode >= 2 {
            g.add_counters(x, PLUS, 1);
        }
        if mode == 3 {
            change(&mut g, x, Modification::AddAbility(StaticAbility::shroud()))
        }
        let s = g.create_object_from_definition(&c.def, A, Zone::Hand);
        fresh(&mut g);
        let r = requirements(&g, c.def.spell_effect.as_ref().unwrap(), A, Some(s), None);
        assert_eq!(r[0].legal_targets.contains(&O(f)), mode > 0);
        if mode > 0 {
            let o = g.object(s).unwrap();
            let cost = quote(&g, A, o, &o.mana_cost_owned().unwrap(), &[O(f)]);
            assert_eq!(cost.generic_mana_total(), if mode >= 2 { 0 } else { 7 });
        }
        fund(&mut g, "7");
        assert_eq!(castable(&g, s), mode > 0)
    }
}
fn cast(c: &Case) {
    for k in 0..=2 {
        let mut g = game();
        let mut d = Pick::default();
        stock(&mut g, Zone::Library, 3);
        let uhura = matches!(c.id, 46003..=46006);
        let n = if c.id == 46006 { [0, 10, 3][k] } else { 4 };
        let s = if uhura {
            let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let key = g.object(id).unwrap().stable_id;
            d.n = n;
            g.push_to_stack(StackEntry::new(id, A));
            pop(&mut g, &mut d);
            let x = g.find_object_by_stable_id(key).unwrap();
            // Nyota's linked abilities store the number per acquisition.
            // chosen_number() only reads the separate named-option slot.
            let choices = g.numeric_choice_memory(x);
            assert_eq!(choices.len(), 1);
            assert_eq!(choices.values().next().unwrap().number, n);
            x
        } else {
            g.create_object_from_definition(&c.def, A, BF)
        };
        let player = if uhura { B } else { A };
        let mut mv = if uhura { n } else { 1 };
        if k == 1 && c.id != 46006 {
            mv += 1
        }
        let land = add(&mut g, A, Land);
        if c.id == 45865 {
            d.ts = Some(vec![O(land)])
        }
        if matches!(c.id, 46241 | 46242) && k == 2 {
            g.add_counters(s, CounterType::Soul, 1);
            mv = 2
        }
        let varying = c.id == 46004;
        let cost = if varying {
            ManaCost::from_symbols(vec![ManaSymbol::X, ManaSymbol::Blue])
        } else {
            ManaCost::from_generic(mv)
        };
        let def = piece(Instant)
            .mana_cost(cost)
            .with_spell_effect(vec![Effect::gain_life(1)])
            .build();
        let spell = g.create_object_from_definition(&def, player, Zone::Stack);
        let mut e = StackEntry::new(spell, player);
        if varying {
            e.x_value = Some(mv - 1);
            g.object_mut(spell).unwrap().x_value = e.x_value
        }
        if c.id == 46003 {
            g.create_object_from_definition(
                &named("sphere-of-resistance", "Sphere of Resistance"),
                A,
                BF,
            );
            fresh(&mut g);
            let o = g.object(spell).unwrap();
            assert_eq!(
                quote(&g, B, o, &o.mana_cost_owned().unwrap(), &[]).generic_mana_total(),
                mv + 1
            )
        }
        g.push_to_stack(e);
        fresh(&mut g);
        let ev = TriggerEvent::new_with_provenance(
            SpellCastEvent::new(spell, player, Zone::Hand),
            Default::default(),
        );
        let mut q = TriggerQueue::new();
        for t in ironsmith::check_triggers(&g, &ev)
            .into_iter()
            .filter(|t| t.source == s)
        {
            q.add(t)
        }
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut d).unwrap();
        let fires = k != 1 || matches!(c.id, 46006 | 45865);
        assert_eq!(g.stack.len(), 1 + usize::from(fires));
        if !fires {
            continue;
        }
        assert_eq!(g.stack.last().unwrap().object_id, s);
        if c.id == 46005 && k == 2 {
            g.stack.remove(0);
            remove(&mut g, spell);
        }
        if c.id == 46242 && k == 0 {
            g.add_counters(s, CounterType::Soul, 1);
        }
        pop(&mut g, &mut d);
        if uhura {
            assert_eq!(g.player(A).unwrap().hand.len(), 1)
        } else if c.id == 45865 {
            assert!(g.current_is_creature(land));
            assert_eq!(g.counter_count(land, PLUS), 3);
            assert_eq!(g.player(A).unwrap().life, 20);
            pop(&mut g, &mut d);
            assert_eq!(g.player(A).unwrap().life, 21)
        } else {
            let blocked = c.id == 46242 && k == 0;
            assert_eq!(
                g.counter_count(s, CounterType::Soul),
                if k == 2 { 2 } else { 1 }
            );
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&x| g.current_has_subtype(x, Subtype::Spirit))
                    .count(),
                usize::from(!blocked)
            )
        }
    }
}
fn board(c: &Case) {
    for alt in [true, false] {
        let mut g = game();
        let mut d = Pick::default();
        if c.id == 45819 {
            g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
            g.turn.active_player = A;
            g.turn.priority_player = Some(A);
            g.turn.phase = Phase::FirstMain;
            g.turn.turn_number = 3;
            for (who, p, n) in [(A, B, 2), (B, C, 3), (B, A, 4)] {
                let a = add(&mut g, who, Creature);
                g.push_to_stack(StackEntry::ability(
                    a,
                    who,
                    vec![Effect::deal_damage(n, ChooseSpec::SpecificPlayer(p))],
                ));
                pop(&mut g, &mut d)
            }
            if alt {
                assert!(g.leave_game(C).unwrap())
            }
            let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(s, A));
            pop(&mut g, &mut d);
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&x| g.current_has_subtype(x, Subtype::Faerie))
                    .count(),
                5
            );
            continue;
        }
        if c.id == 46091 {
            g.turn.active_player = B;
            g.turn.priority_player = Some(A);
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(Step::End);
            g.set_daytime(alt);
            let s = g.create_object_from_definition(&c.def, A, Zone::Hand);
            fund(&mut g, "2g");
            assert!(!castable(&g, s));
            fund(&mut g, "2");
            assert!(castable(&g, s));
            continue;
        }
        if c.id == 45973 {
            let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let a = g.create_object_from_definition(
                &piece(Creature)
                    .flying()
                    .with_trigger(
                        Trigger::is_dealt_damage(ChooseSpec::Source),
                        vec![Effect::gain_life(1)],
                    )
                    .build(),
                A,
                BF,
            );
            let b = add(&mut g, B, Creature);
            let x = if alt { 2 } else { 1 };
            g.object_mut(s).unwrap().x_value = Some(x);
            g.push_to_stack(
                StackEntry::new(s, A)
                    .with_chosen_modes(Some(vec![1]))
                    .with_x(x),
            );
            pop(&mut g, &mut d);
            assert_eq!(g.damage_on(a), 2 * x);
            assert_eq!(g.damage_on(b), 0);
            drain(&mut g, &mut d);
            assert_eq!(g.stack.len(), 1);
            continue;
        }
        let s = g.create_object_from_definition(
            &c.def,
            A,
            if c.id == 45832 { Zone::Stack } else { BF },
        );
        match c.id {
            45830 => {
                let x = add(&mut g, A, Creature);
                let y = add(&mut g, B, Creature);
                let z = add(&mut g, A, Artifact);
                ability(&mut g, s, false, 0, vec![]);
                pop(&mut g, &mut d);
                assert!(!g.battlefield.contains(&x) && !g.battlefield.contains(&y));
                assert!(g.battlefield.contains(&s) && g.battlefield.contains(&z))
            }
            45832 => {
                let x = add(&mut g, A, Creature);
                let y = add(&mut g, B, Creature);
                let stable = g.object(s).unwrap().stable_id;
                d.ts = Some(vec![O(x)]);
                g.push_to_stack(StackEntry::new(s, A));
                pop(&mut g, &mut d);
                drain(&mut g, &mut d);
                let s = g.find_object_by_stable_id(stable).unwrap();
                assert_eq!(g.stack[0].targets, vec![O(x)]);
                pop(&mut g, &mut d);
                assert_eq!(
                    g.object(s).unwrap().attached_to,
                    Some(AttachmentTarget::Object(x))
                );
                d.ts = Some(if alt { vec![O(y)] } else { vec![] });
                drain(&mut g, &mut d);
                assert_eq!(g.stack.len(), 1);
                assert_eq!(g.stack[0].targets, *d.ts.as_ref().unwrap());
                pop(&mut g, &mut d);
                assert_eq!(g.damage_on(y), if alt { 3 } else { 0 })
            }
            45839 => {
                let x = add(&mut g, A, Creature);
                let y = add(&mut g, A, Creature);
                d.ids = if alt { vec![x, y] } else { vec![x] };
                g.add_counters(x, PLUS, if alt { 1 } else { 2 });
                if alt {
                    g.add_counters(y, PLUS, 1);
                }
                stock(&mut g, Zone::Library, 1);
                fund(&mut g, "1");
                let a = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==s))
                    .unwrap();
                act(&mut g, A, a, &mut d).unwrap();
                assert_eq!(g.counter_count(x, PLUS) + g.counter_count(y, PLUS), 0);
                pop(&mut g, &mut d);
                assert_eq!(g.player(A).unwrap().hand.len(), 1)
            }
            45840 | 46090 => {
                for owner in [A, B] {
                    let id = g.create_object_from_definition(
                        &piece(Creature).subtypes(vec![Subtype::Bear]).build(),
                        owner,
                        Zone::Hand,
                    );
                    let x = g.move_object_by_effect(id, BF).unwrap();
                    let oak = c.id == 46090;
                    ability(&mut g, s, true, if oak { 2 } else { 1 }, vec![]);
                    if alt {
                        change(&mut g, x, Modification::AddSubtypes(vec![Subtype::Frog]))
                    }
                    pop(&mut g, &mut d);
                    assert_eq!(
                        g.counter_count(x, PLUS),
                        u32::from(!oak || owner == A && alt)
                    );
                }
            }
            45853 => {
                let x = add(&mut g, A, Land);
                let y = g.create_object_from_definition(
                    &piece(Creature)
                        .protection_from(ironsmith::ColorSet::BLACK)
                        .build(),
                    B,
                    BF,
                );
                assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
                ability(&mut g, x, true, 0, vec![]);
                pop(&mut g, &mut d);
                assert_eq!(g.damage_on(y), 1);
                assert_eq!(g.player(A).unwrap().life, 19)
            }
            45912 => {
                assert!(g.object_has_ability(s, &StaticAbility::hexproof()));
                ability(&mut g, s, true, 0, vec![]);
                pop(&mut g, &mut d);
                assert!(!g.object_has_ability(s, &StaticAbility::hexproof()));
                change(&mut g, s, Modification::AddAbility(StaticAbility::flying()));
                assert!(g.object_has_ability(s, &StaticAbility::flying()))
            }
            45933 => {
                let x = add(&mut g, B, if alt { Artifact } else { Creature });
                assert!(!g.is_tapped(x));
                let spell = g.create_object_from_definition(&c.def, A, Zone::Hand);
                fund(&mut g, "3uu");
                assert!(castable(&g, spell));
                assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
                fresh(&mut g);
                assert_eq!(
                    g.object(s).unwrap().attached_to,
                    Some(AttachmentTarget::Object(x))
                )
            }
            45934 => {
                let x = add(&mut g, B, Land);
                fund(&mut g, "2r");
                ability(&mut g, s, false, 0, if alt { vec![O(x)] } else { vec![] });
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 3);
                pop(&mut g, &mut d);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                assert_eq!(g.battlefield.contains(&x), !alt)
            }
            45937 => {
                let x = add(&mut g, A, Creature);
                assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
                ability(&mut g, s, false, 0, vec![]);
                if alt {
                    remove(&mut g, s);
                }
                pop(&mut g, &mut d);
                drain(&mut g, &mut d);
                assert_eq!(g.stack.len(), usize::from(!alt));
                if !alt {
                    pop(&mut g, &mut d)
                }
                assert_eq!(g.current_power(x), Some(if alt { 2 } else { 3 }))
            }
            45954 => {
                let x =
                    g.create_object_from_definition(&piece(Creature).build(), A, Zone::Graveyard);
                let k = g.object(x).unwrap().stable_id;
                ability(&mut g, s, false, 0, vec![O(x)]);
                pop(&mut g, &mut d);
                let id = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.object(id).unwrap().zone, Zone::Exile);
                for y in g.battlefield.to_vec() {
                    if g.current_has_subtype(y, Subtype::Clue) {
                        remove(&mut g, y);
                    }
                }
                if alt {
                    let old = remove(&mut g, s);
                    let new = g.move_object_by_effect(old, BF).unwrap();
                    drain(&mut g, &mut d);
                    while !g.stack.is_empty() {
                        pop(&mut g, &mut d)
                    }
                    assert!(g.battlefield.contains(&new))
                }
                step(&mut g, Step::End, &mut d);
                assert_eq!(g.stack.len(), usize::from(!alt));
                if !alt {
                    pop(&mut g, &mut d)
                }
                assert_eq!(
                    g.object(g.find_object_by_stable_id(k).unwrap())
                        .unwrap()
                        .zone,
                    if alt { Zone::Exile } else { Zone::Hand }
                )
            }
            46016 => {
                let x = add(&mut g, A, Creature);
                let a = g.create_object_from_definition(
                    &named("holy-strength", "Holy Strength"),
                    A,
                    BF,
                );
                assert!(g.attach_object_to_target(a, AttachmentTarget::Object(x)));
                ability(&mut g, s, false, 0, vec![O(x)]);
                pop(&mut g, &mut d);
                remove(&mut g, a);
                assert!(g.object_has_ability(x, &StaticAbility::trample()));
                assert_eq!(g.current_power(x), Some(3))
            }
            _ => unreachable!(),
        }
    }
}
fn reflexive(c: &Case) {
    for invalid in [false, true] {
        let mut g = game();
        let s = g.create_object_from_definition(&c.def, A, BF);
        let numa = c.id < 46000;
        let mut d = Pick {
            n: 3,
            ..Default::default()
        };
        let [x, y] = [1, 2].map(|_| {
            g.create_object_from_definition(
                &piece(Creature).subtypes(vec![Subtype::Elf]).build(),
                A,
                BF,
            )
        });
        if numa {
            fund(&mut g, "6")
        } else {
            stock(&mut g, Zone::Library, 4);
            d.ids.push(add(&mut g, A, Artifact));
            d.ids.push(add(&mut g, A, Artifact))
        }
        ability(&mut g, s, false, 0, vec![]);
        assert!(g.stack[0].targets.is_empty());
        pop(&mut g, &mut d);
        d.ts = Some(if numa { vec![O(x), O(y)] } else { vec![O(x)] });
        drain(&mut g, &mut d);
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].targets, *d.ts.as_ref().unwrap());
        if numa {
            assert!(d.split);
            assert_eq!(g.counter_count(x, PLUS), 0)
        } else {
            assert!(d.ids.iter().all(|id| !g.battlefield.contains(id)))
        }
        if invalid {
            remove(&mut g, if numa { y } else { x });
        }
        pop(&mut g, &mut d);
        if numa {
            assert_eq!(g.counter_count(x, PLUS), 2);
            if !invalid {
                assert_eq!(g.counter_count(y, PLUS), 1)
            }
        } else {
            assert_eq!(g.player(A).unwrap().hand.len(), if invalid { 0 } else { 2 });
            if !invalid {
                assert!(g.is_tapped(x))
            }
        }
    }
}
fn oath(c: &Case) {
    for alt in [true, false] {
        let mut g = game();
        let mut d = Pick::default();
        let s = g.create_object_from_definition(&c.def, A, BF);
        if c.id == 46144 {
            let ty = if alt { Subtype::Samurai } else { Subtype::Elf };
            let x =
                g.create_object_from_definition(&piece(Creature).subtypes(vec![ty]).build(), A, BF);
            let k = g.object(x).unwrap().stable_id;
            assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
            change(
                &mut g,
                x,
                if alt {
                    Modification::RemoveSubtypes(vec![Subtype::Samurai])
                } else {
                    Modification::AddSubtypes(vec![Subtype::Samurai])
                },
            );
            assert_eq!(g.current_has_subtype(x, Subtype::Samurai), !alt);
            g.move_object_by_effect(x, Zone::Graveyard).unwrap();
            drain(&mut g, &mut d);
            while !g.stack.is_empty() {
                pop(&mut g, &mut d)
            }
            assert_eq!(
                g.object(g.find_object_by_stable_id(k).unwrap())
                    .unwrap()
                    .zone,
                if alt { BF } else { Zone::Graveyard }
            )
        } else {
            let x = add(&mut g, A, Creature);
            let a =
                g.create_object_from_definition(&named("holy-strength", "Holy Strength"), A, BF);
            let k = g.object(a).unwrap().stable_id;
            assert!(g.attach_object_to_target(a, AttachmentTarget::Object(x)));
            ability(&mut g, s, false, 0, vec![O(a)]);
            pop(&mut g, &mut d);
            remove(&mut g, x);
            let y = alt.then(|| {
                g.create_object_from_definition(&piece(Creature).hexproof().build(), B, BF)
            });
            step(&mut g, Step::End, &mut d);
            assert_eq!(g.stack.len(), 1);
            assert!(g.stack[0].targets.is_empty());
            pop(&mut g, &mut d);
            let obj = g.object(g.find_object_by_stable_id(k).unwrap()).unwrap();
            assert_eq!(obj.zone, if alt { BF } else { Zone::Exile });
            assert_eq!(obj.attached_to, y.map(AttachmentTarget::Object))
        }
    }
}
fn loss(c: &Case) {
    for mode in 0..3 {
        let mut g = game();
        let mut d = Pick::default();
        let s = g.create_object_from_definition(&c.def, A, BF);
        stock(&mut g, Zone::Library, 2);
        fresh(&mut g);
        if c.id == 46159 {
            if mode == 1 {
                add(&mut g, B, Creature);
            }
            // Generate the search by resolving a real tutor under B's control.
            let t = g.create_object_from_definition(
                &named("demonic-tutor", "Demonic Tutor"),
                B,
                Zone::Stack,
            );
            g.create_object_from_definition(&piece(Artifact).build(), B, Zone::Library);
            g.push_to_stack(StackEntry::new(t, B));
            pop(&mut g, &mut d);
            drain(&mut g, &mut d);
            assert_eq!(g.stack.len(), 1);
            pop(&mut g, &mut d);
            assert_eq!(g.player(B).unwrap().life, 10);
            continue;
        }
        if c.id == 46154 {
            let mut cs = CombatState::default();
            for _ in 0..=mode {
                let x = creature(&mut g, "Attacker", 1, 2);
                cs.attackers.push(AttackerInfo {
                    creature: x,
                    target: AttackTarget::Player(B),
                })
            }
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::CombatDamage);
            g.combat = Some(cs.clone());
            let hits = execute_combat_damage_step(&mut g, &cs, false);
            let mut q = TriggerQueue::new();
            queue_combat_damage_triggers(&mut g, &hits, &mut q);
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut d).unwrap();
            assert_eq!(g.player(B).unwrap().life, 19 - mode);
        } else {
            if mode == 1 {
                let dfn = piece(Instant)
                    .mana_cost(ManaCost::from_generic(0))
                    .additional_cost(ironsmith::TotalCost::from_cost(
                        ironsmith::costs::Cost::life(1),
                    ))
                    .with_spell_effect(vec![Effect::gain_life(1)])
                    .build();
                let id = g.create_object_from_definition(&dfn, B, Zone::Hand);
                g.turn.priority_player = Some(B);
                let a = ironsmith::compute_legal_actions(&g, B)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
                    .unwrap();
                act(&mut g, B, a, &mut d).unwrap();
            } else {
                g.push_to_stack(StackEntry::ability(
                    s,
                    B,
                    vec![if mode == 0 {
                        Effect::deal_damage(1, ChooseSpec::SpecificPlayer(B))
                    } else {
                        Effect::lose_life(1)
                    }],
                ));
                let mut state = ironsmith::PriorityLoopState::new(g.players_in_game());
                let mut q = TriggerQueue::new();
                for _ in 0..2 {
                    ironsmith::game_loop::apply_priority_response_with_dm(
                        &mut g,
                        &mut q,
                        &mut state,
                        &ironsmith::PriorityResponse::PriorityAction(LegalAction::PassPriority),
                        &mut d,
                    )
                    .unwrap();
                }
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut d).unwrap();
            }
            drain(&mut g, &mut d);
            assert_eq!(g.player(B).unwrap().life, 19);
        }
        let fires = c.id == 46155 || mode == 0;
        assert_eq!(
            g.stack
                .iter()
                .filter(|e| e.object_id == s && e.is_ability)
                .count(),
            usize::from(fires),
            "mode {mode}"
        );
        if fires {
            pop(&mut g, &mut d);
            assert_eq!(g.counter_count(s, PLUS), 1);
            assert_eq!(g.objects_in_zone(Zone::Exile).len(), 1)
        }
    }
}
fn oblivion(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let mut d = Pick::default();
        if c.id == 46251 {
            let s = g.create_object_from_definition(&c.def, A, BF);
            fresh(&mut g);
            let spell = g.create_object_from_definition(
                &named("write-into-being", "Write into Being"),
                A,
                Zone::Hand,
            );
            let o = g.object(spell).unwrap();
            let cost = o.mana_cost_owned().unwrap();
            assert_eq!(quote(&g, A, o, &cost, &[]), cost);
            assert!(g.battlefield.contains(&s));
            continue;
        }
        let s = g.create_object_from_definition(&c.def, A, BF);
        match c.id {
            46215 => {
                // Advance a finite prefix of the mandatory cycle. Every returned Ring
                // must target the sole other Ring and release its previous captive.
                let first = g.create_object_from_definition(&c.def, A, BF);
                ability(&mut g, s, false, 0, vec![O(first)]);
                pop(&mut g, &mut d);
                drain(&mut g, &mut d);
                while !g.stack.is_empty() {
                    pop(&mut g, &mut d)
                }
                assert_eq!(g.battlefield.len(), 1);
                let third = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.push_to_stack(StackEntry::new(third, A));
                pop(&mut g, &mut d);
                for _ in 0..6 {
                    drain(&mut g, &mut d);
                    assert_eq!(g.stack.len(), 1);
                    pop(&mut g, &mut d)
                }
                assert_eq!(g.battlefield.len(), 2);
                assert_eq!(g.objects_in_zone(Zone::Exile).len(), 1);
            }
            46218 | 46219 => {
                let old = g.create_object_from_definition(&piece(Land).build(), B, Zone::Exile);
                let key = g.object(old).unwrap().stable_id;
                if alt {
                    assert!(g.set_face_down(old))
                }
                for _ in 0..3 {
                    g.create_object_from_definition(&piece(Artifact).build(), B, Zone::Library);
                }
                let top = g.create_object_from_definition(&piece(Land).build(), B, Zone::Library);
                let k = g.object(top).unwrap().stable_id;
                let mine = g.create_object_from_definition(&piece(Land).build(), A, Zone::Exile);

                // The current incarnation of the milled land only exists at choice time.
                d.all = true;
                ability(&mut g, s, false, 0, vec![P(B)]);
                pop(&mut g, &mut d);
                let id = g.find_object_by_stable_id(k).unwrap();
                assert!(g.battlefield.contains(&id));
                assert_eq!(g.current_controller(id), Some(A));
                assert_eq!(
                    g.object(g.find_object_by_stable_id(key).unwrap())
                        .unwrap()
                        .zone,
                    if alt { Zone::Exile } else { BF }
                );
                assert_eq!(g.object(mine).unwrap().zone, Zone::Exile)
            }
            46221 => {
                stock(&mut g, Zone::Library, 2);
                stock(&mut g, Zone::Hand, 1);
                step(&mut g, Step::End, &mut d);
                if alt {
                    let id = g.create_object_from_definition(
                        &named("soul-summons", "Soul Summons"),
                        A,
                        Zone::Stack,
                    );
                    g.push_to_stack(StackEntry::new(id, A));
                    pop(&mut g, &mut d);
                    assert!(g.battlefield.iter().any(|&i| g.is_face_down(i)))
                }
                pop(&mut g, &mut d);
                assert_eq!(g.player(A).unwrap().hand.len(), 1 + usize::from(alt))
            }
            46223 => {
                let x = add(&mut g, B, Creature);
                stock(&mut g, Zone::Hand, if alt { 2 } else { 1 });
                ability(&mut g, s, true, 0, vec![O(x)]);
                pop(&mut g, &mut d);
                assert_eq!(g.current_power(x), Some(if alt { 0 } else { 1 }));
                g.effect_store.continuous_effects.cleanup_end_of_turn();
                fresh(&mut g);
                assert_eq!(g.current_power(x), Some(2))
            }
            46259 => {
                let x = add(&mut g, B, Creature);
                stock(&mut g, Zone::Library, 3);
                g.turn.active_player = B;
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                let mut cs = CombatState::default();
                cs.attackers.push(AttackerInfo {
                    creature: x,
                    target: AttackTarget::Player(A),
                });
                g.combat = Some(cs);
                if alt {
                    g.tap(x)
                }
                assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
                ability(&mut g, s, false, 0, vec![]);
                pop(&mut g, &mut d);
                assert!(g.combat.as_ref().unwrap().attackers.is_empty());
                assert_eq!(g.is_tapped(x), alt);
                // The ruling concerns tap status, independent of the number drawn.
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "identity" => identity(c),
        "kami" => kami(c),
        "board" => board(c),
        "counter" => counter(c),
        "cast" => cast(c),
        "reflexive" => reflexive(c),
        "oath" => oath(c),
        "loss" => loss(c),
        "oblivion" => oblivion(c),
        _ => unreachable!(),
    }
}
fn identity(c: &Case) {
    let mut g = game();
    let mut d = Pick::default();
    match c.id {
        45864 => {
            let x = g.create_object_from_definition(&c.def, A, Zone::Graveyard);
            let y = g.create_object_from_definition(
                &named("planar-outburst", "Planar Outburst"),
                A,
                Zone::Graveyard,
            );
            let s = g.create_object_from_definition(
                &named("halimar-tidecaller", "Halimar Tidecaller"),
                A,
                BF,
            );
            let p = g
                .current_abilities(s)
                .unwrap()
                .into_iter()
                .find_map(|a| {
                    if let AbilityKind::Triggered(t) = a.kind {
                        Some(t.effects)
                    } else {
                        None
                    }
                })
                .unwrap();
            let req = requirements(&g, &p, A, Some(s), None);
            assert!(!req[0].legal_targets.contains(&O(x)));
            assert!(req[0].legal_targets.contains(&O(y)))
        }
        45890 | 45892 => {
            struct Names(Vec<PlayerId>);
            impl DecisionMaker for Names {
                fn decide_text(
                    &mut self,
                    g: &GameState,
                    c: &ironsmith::decisions::context::TextInputContext,
                ) -> String {
                    let n = if c.player == A {
                        "Grizzly Bears"
                    } else {
                        "Llanowar Elves"
                    };
                    assert!(c.allows_card_name(g, n));
                    self.0.push(c.player);
                    n.into()
                }
                fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
                    panic!("named opponent isn't a target")
                }
            }
            let bear = named("grizzly-bears", "Grizzly Bears");
            let copy = g.create_object_from_definition(&bear, A, Zone::Hand);
            fund(&mut g, "1g");
            assert!(castable(&g, copy));
            let x = g.create_object_from_definition(&bear, A, Zone::Stack);
            let k = g.object(x).unwrap().stable_id;
            g.push_to_stack(StackEntry::new(x, A));
            let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(s, A));
            let mut names = Names(vec![]);
            resolve_stack_entry_with(&mut g, &mut names)
                .unwrap()
                .expect_complete();
            assert_eq!(names.0, vec![A, B]);
            assert_eq!(g.stack.len(), 1);
            pop(&mut g, &mut d);
            assert!(
                g.battlefield
                    .contains(&g.find_object_by_stable_id(k).unwrap())
            );
            assert!(!castable(&g, copy))
        }
        45899 => {
            let s = g.create_object_from_definition(&c.def, A, BF);
            stock(&mut g, Zone::Library, 5);
            let l = g.create_object_from_definition(&named("forest", "Forest"), A, Zone::Hand);
            act(&mut g, A, LegalAction::PlayLand { land_id: l }, &mut d).unwrap();
            drain(&mut g, &mut d);
            assert_eq!(g.stack.len(), 1);
            pop(&mut g, &mut d);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            for copy in [false, true] {
                let id = g.create_object_from_definition(
                    &piece(Instant)
                        .with_spell_effect(vec![Effect::gain_life(1)])
                        .build(),
                    A,
                    Zone::Stack,
                );
                if copy {
                    g.object_mut(id).unwrap().kind = ironsmith::ObjectKind::SpellCopy
                }
                g.push_to_stack(StackEntry::new(id, A));
                let ev = TriggerEvent::new_with_provenance(
                    SpellCastEvent::new(id, A, if copy { Zone::Exile } else { Zone::Hand }),
                    Default::default(),
                );
                assert_eq!(
                    ironsmith::check_triggers(&g, &ev)
                        .iter()
                        .filter(|t| t.source == s)
                        .count(),
                    usize::from(!copy)
                );
                pop(&mut g, &mut d)
            }
        }
        46027 => {
            use ironsmith::effects::{ApplyContinuousEffect, RuntimeModification};
            for _ in 0..3 {
                g.create_object_from_definition(&piece(Artifact).build(), B, Zone::Hand);
            }
            let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let k = g.object(id).unwrap().stable_id;
            g.push_to_stack(StackEntry::new(id, A));
            pop(&mut g, &mut d);
            let s = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(g.current_power(s), Some(4));
            let x = add(&mut g, A, Creature);
            let e = Effect::new(ApplyContinuousEffect::new_runtime(
                EffectTarget::Specific(x),
                RuntimeModification::CopyOf {
                    source: ChooseSpec::SpecificObject(s),
                    preserve_source_abilities: false,
                    name_override: None,
                    name_override_surface: None,
                    add_supertypes: vec![],
                    copy_exception_surface: None,
                },
                Until::EndOfTurn,
            ));
            g.push_to_stack(StackEntry::ability(x, A, vec![e]));
            pop(&mut g, &mut d);
            assert_eq!(g.current_name(x), g.current_name(s));
            assert_eq!(g.current_power(x), Some(7))
        }
        _ => unreachable!(),
    }
}
fn kami(c: &Case) {
    for walker in [true, false] {
        let mut g = game();
        let mut d = Pick::default();
        g.turn.active_player = B;
        g.turn.priority_player = Some(B);
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        g.mark_combat_phase_started();
        let w = g.create_object_from_definition(
            &CardDefinitionBuilder::new(CardId::new(), "Walker")
                .card_types(vec![Planeswalker])
                .loyalty(6)
                .build(),
            A,
            BF,
        );
        let mut ds = vec![];
        for _ in 0..3 {
            let a = add(&mut g, B, Creature);
            g.remove_summoning_sickness(a);
            ds.push(ironsmith::AttackerDeclaration {
                creature: a,
                target: if walker {
                    AttackTarget::Planeswalker(w)
                } else {
                    AttackTarget::Player(A)
                },
            })
        }
        fresh(&mut g);
        ironsmith::apply_attacker_declarations(
            &mut g,
            &mut CombatState::default(),
            &mut TriggerQueue::new(),
            &ds,
        )
        .unwrap();
        g.next_turn();
        assert_eq!(g.turn.active_player, A);
        let s = g.create_object_from_definition(&c.def, A, BF);
        let x = add(&mut g, B, Artifact);
        let y = g.create_object_from_definition(
            &piece(Creature)
                .flying()
                .power_toughness(PowerToughness::fixed(1, 1))
                .build(),
            B,
            BF,
        );
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareBlockers);
        let mut cs = CombatState::default();
        cs.attackers.push(AttackerInfo {
            creature: s,
            target: AttackTarget::Player(B),
        });
        g.combat = Some(cs.clone());
        fresh(&mut g);
        ironsmith::combat_state::declare_blockers(&g, &mut cs, vec![(y, s)]).unwrap();
        g.combat = Some(cs.clone());
        g.turn.step = Some(Step::CombatDamage);
        let events = execute_combat_damage_step(&mut g, &cs, false);
        assert!(g.player(B).unwrap().life < 20);
        let mut q = TriggerQueue::new();
        queue_combat_damage_triggers(&mut g, &events, &mut q);
        ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut q).unwrap();
        assert!(!g.battlefield.contains(&y));
        d.ts = Some(vec![O(x)]);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut d).unwrap();
        assert_eq!(g.stack.len(), usize::from(!walker));
        if !walker {
            assert_eq!(g.stack[0].targets, vec![O(x)]);
            pop(&mut g, &mut d);
            assert!(!g.battlefield.contains(&x));
            assert_eq!(g.objects_in_zone(Zone::Exile).len(), 1)
        }
    }
}
