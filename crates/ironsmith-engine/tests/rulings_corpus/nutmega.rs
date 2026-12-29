//! Portal of Sanctuary through Primal Adversary.
use super::myriad::fund;
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget as At, AttackerDeclaration, CardType as T, CombatState,
    DecisionMaker, ManaCost, SelectObjectsContext, StackEntry, StaticAbility as S, Step, Subtype,
    Target, TriggerQueue, Until,
    combat_state::{declare_blockers, get_attack_target},
    continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer},
    decision::{BlockerDeclaration, SelectFirstDecisionMaker as First},
    decisions::context::{BooleanContext, SelectOptionsContext, TargetsContext},
    game_loop::{
        apply_attacker_declarations_with_dm, apply_blocker_declarations,
        generate_and_queue_step_triggers, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
const C: PlayerId = PlayerId(2);
const P: CounterType = CounterType::PlusOnePlusOne;
fn table(n: usize) -> GameState {
    let mut g = GameState::new((0..n).map(|i| format!("Player {i}")).collect(), 40);
    g.turn.active_player = A;
    g.turn.turn_number = 2;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn named(name: &str, route: &str) -> CardDefinition {
    subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn place(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Zone::Battlefield);
    g.remove_summoning_sickness(x);
    x
}
fn stack(g: &mut GameState, mut q: TriggerQueue, id: ObjectId) -> usize {
    q.entries.retain(|e| e.source == id);
    let n = q.entries.len();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    n
}
fn drain(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn ready(g: &mut GameState) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.refresh_continuous_state().unwrap();
}
fn attack(g: &mut GameState, ds: &[(ObjectId, At)]) -> TriggerQueue {
    ready(g);
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    let ds = ds
        .iter()
        .map(|(x, t)| AttackerDeclaration {
            creature: *x,
            target: t.clone(),
        })
        .collect::<Vec<_>>();
    apply_attacker_declarations_with_dm(g, &mut combat, &mut q, &ds, &mut First).unwrap();
    g.combat = Some(combat);
    q
}
fn walker(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Planeswalker])
        .loyalty(10)
        .build();
    g.create_object_from_definition(&d, p, Zone::Battlefield)
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let s = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(s, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn set(g: &mut GameState, x: ObjectId, n: i32) {
    change(
        g,
        x,
        Modification::SetPowerToughness {
            power: n.into(),
            toughness: n.into(),
            sublayer: PtSublayer::Setting,
        },
    );
}
fn attach(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    g.refresh_continuous_state().unwrap();
}
fn fighter(g: &mut GameState, p: PlayerId, sub: Subtype) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Fighter")
        .card_types(vec![T::Creature])
        .subtypes(vec![sub])
        .power_toughness(PowerToughness::fixed(3, 3))
        .build();
    place(g, &d, p)
}
fn named_a(g: &mut GameState, n: &str, r: &str) -> ObjectId {
    place(g, &named(n, r), A)
}
fn vanilla(g: &mut GameState) -> ObjectId {
    fighter(g, A, Subtype::Goblin)
}
fn go(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    attack(
        g,
        &ids.iter().map(|&x| (x, At::Player(B))).collect::<Vec<_>>(),
    )
}
fn filler(g: &mut GameState, p: PlayerId, t: T, z: Zone) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Filler")
        .card_types(vec![t])
        .build();
    g.create_object_from_definition(&d, p, z)
}
fn block(g: &mut GameState, ds: &[(ObjectId, ObjectId)]) -> TriggerQueue {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut combat = g.combat.take().unwrap();
    let ds = ds
        .iter()
        .map(|&(b, x)| BlockerDeclaration {
            blocker: b,
            blocking: x,
        })
        .collect::<Vec<_>>();
    let mut q = TriggerQueue::new();
    apply_blocker_declarations(g, &mut combat, &mut q, &ds, B).unwrap();
    g.combat = Some(combat);
    q
}
fn body(sub: Subtype, n: i32, mv: u32) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Guest")
        .card_types(vec![T::Creature])
        .subtypes(vec![sub])
        .mana_cost(ManaCost::from_generic(mv))
        .power_toughness(PowerToughness::fixed(n, n))
}
fn damage(g: &mut GameState) {
    g.turn.step = Some(Step::CombatDamage);
    let state = g.combat.clone().unwrap();
    ironsmith::execute_combat_damage_step(g, &state, false);
}

fn legal(g: &GameState, ds: &[(ObjectId, ObjectId)]) -> bool {
    let mut h = g.clone();
    h.turn.step = Some(Step::DeclareBlockers);
    let mut co = h.combat.take().unwrap();
    h.combat = Some(co.clone());
    declare_blockers(&h, &mut co, ds.to_vec()).is_ok()
}
use Target::{Object as O, Player as Pl};
use Zone::{Battlefield as F, Exile as X, Graveyard as G, Hand as H, Library as L, Stack as Z};
use ironsmith::{
    Effect, EffectContext, EffectExecutor, LegalAction, ManaSymbol, TotalCost, TriggerEvent,
};
#[derive(Default)]
struct Decide {
    no: bool,
    prefer: Vec<ObjectId>,
    walker: bool,
    record: Vec<(PlayerId, usize, usize, usize)>,
}
impl DecisionMaker for Decide {
    fn decide_number(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::NumberContext,
    ) -> u32 {
        c.min.max(c.max.min(1))
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.no && c.can_accept
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if c.description == "Choose a Miracle reveal" {
            return vec![1];
        }
        for text in ["Confirm payment", "Reveal", "Miracle", "Witness"] {
            if self.no || text == "Witness" && !self.walker {
                continue;
            }
            if let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.description.contains(text))
            {
                return vec![o.index];
            }
        }
        First.decide_options(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        let r = &c.requirements[0];
        for &i in &self.prefer {
            if r.legal_targets.contains(&O(i)) {
                return vec![O(i)];
            }
        }
        if r.legal_targets.contains(&Pl(B)) {
            return vec![Pl(B)];
        }
        First.decide_targets(g, c)
    }
    fn decide_distribute(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::DistributeContext,
    ) -> Vec<(Target, u32)> {
        if c.targets.len() == 1 && c.targets[0].target == Pl(B) {
            return vec![(Pl(B), c.total)];
        }
        First.decide_distribute(g, c)
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.record.push((
            c.player,
            g.players[0].hand.len() + g.players[1].hand.len(),
            g.battlefield.len(),
            g.players[0].life as usize,
        ));
        if !c.alternatives.is_empty() {
            let desired = if self.no { 2 } else { 1 };
            let a = c
                .alternatives
                .iter()
                .find(|a| a.min == desired && a.candidates.len() >= desired)
                .expect("legal discard branch");
            return a.candidates[..desired].to_vec();
        }
        let mut v = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect::<Vec<_>>();
        v.sort_by_key(|x| {
            self.prefer
                .iter()
                .position(|i| i == x)
                .unwrap_or(usize::MAX)
        });
        v.truncate(if self.no {
            c.min
        } else {
            c.max.unwrap_or(v.len())
        });
        v
    }
    fn decide_counters(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::CountersContext,
    ) -> Vec<(CounterType, u32)> {
        let mut n = c.max_total as u32;
        c.available_counters
            .iter()
            .filter_map(|(k, a)| {
                let t = (*a).min(n);
                n -= t;
                (t > 0).then_some((k.clone(), t))
            })
            .collect()
    }
}
fn pop(g: &mut GameState, dm: &mut Decide) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn yes(g: &mut GameState) {
    pop(g, &mut Decide::default());
}
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>, n: u32) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Z);
    if n > 0 {
        g.object_mut(x).unwrap().x_value = Some(n);
    }
    g.push_to_stack(StackEntry::new(x, p).with_targets(ts).with_x(n));
    x
}
fn ability(g: &mut GameState, x: ObjectId, trig: bool, ts: Vec<Target>) {
    let (i, prog) = g
        .current_abilities(x)
        .unwrap()
        .into_iter()
        .enumerate()
        .find_map(|(i, a)| match a.kind {
            AbilityKind::Activated(a) if !trig => Some((i, a.effects)),
            AbilityKind::Triggered(t) if trig => Some((i, t.effects)),
            _ => None,
        })
        .unwrap();
    g.push_to_stack(
        StackEntry::ability(x, A, prog)
            .with_ability_index(i)
            .with_targets(ts),
    );
}
fn upkeep(g: &mut GameState, x: ObjectId) {
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    assert!(stack(g, q, x) > 0);
}
fn activate(g: &mut GameState, x: ObjectId, dm: &mut Decide) {
    let action = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
        .unwrap();
    super::myriad::act(g, A, action, dm).unwrap();
}
fn power(c: &Case) {
    let mut g = game();
    match c.id {
        49715 => {
            let x = place(&mut g, &c.def, A);
            let y = vanilla(&mut g);
            let a = named_a(&mut g, "Bonesplitter", "bonesplitter");
            let b = named_a(&mut g, "Holy Strength", "holy-strength");
            attach(&mut g, a, y);
            attach(&mut g, b, y);
            fund(&mut g, "1");
            activate(
                &mut g,
                x,
                &mut Decide {
                    prefer: vec![y],
                    ..Default::default()
                },
            );
            yes(&mut g);
            assert_eq!(g.players[0].hand.len(), 2);
            assert!(g.battlefield.contains(&a));
            assert!(g.object(a).unwrap().attached_to.is_none());
        }
        49733 => {
            for diff in [false, true] {
                let mut h = game();
                let mut d = body(Subtype::Scout, 2, 1).build();
                d.card.supertypes.push(ironsmith::Supertype::Legendary);
                h.create_object_from_definition(&d, A, L);
                let mut d = body(Subtype::Raccoon, 2, 1).build();
                d.card.supertypes.push(ironsmith::Supertype::Snow);
                if diff {
                    d.card.card_types.push(T::Artifact);
                }
                h.create_object_from_definition(&d, A, L);
                spell(&mut h, &c.def, A, vec![], 2);
                yes(&mut h);
                assert_eq!(h.players[0].hand.len(), if diff { 2 } else { 1 });
                assert!(h.exile.is_empty());
            }
        }
        49773 => {
            let x = place(&mut g, &c.def, A);
            g.add_counters(x, CounterType::Fuse, 2).unwrap();
            let mut ids = vec![];
            for t in [T::Creature, T::Artifact, T::Enchantment] {
                for n in 1..=3 {
                    let d = body(Subtype::Human, 2, n).card_types(vec![t]).build();
                    ids.push((place(&mut g, &d, A), t, n));
                }
            }
            activate(&mut g, x, &mut Decide::default());
            yes(&mut g);
            for (id, t, n) in ids {
                assert_eq!(g.battlefield.contains(&id), t == T::Enchantment || n != 2);
            }
        }
        49779 => {
            let x = place(&mut g, &c.def, A);
            let m = ManaCost::from_symbols(vec![
                ManaSymbol::Generic(1),
                ManaSymbol::Snow,
                ManaSymbol::Snow,
            ]);
            let d = CardDefinitionBuilder::new(CardId::new(), "Frost")
                .card_types(vec![T::Artifact])
                .with_activated(TotalCost::mana(m.clone()), vec![Effect::gain_life(1)])
                .build();
            let y = place(&mut g, &d, A);
            attach(&mut g, x, y);
            let cost = ironsmith::decision::calculate_effective_activation_mana_cost(&g, A, y, &m);
            assert_eq!(cost, m.reduce_generic(1));
        }
        49781 => {
            let x = place(&mut g, &c.def, A);
            let y = place(
                &mut g,
                &body(Subtype::Human, 2, 2)
                    .card_types(vec![T::Creature, T::Artifact])
                    .build(),
                A,
            );
            change(&mut g, x, Modification::AddCardTypes(vec![T::Creature]));
            set(&mut g, x, 1);
            g.add_counters(x, P, 3).unwrap();
            g.add_counters(x, CounterType::MinusOneMinusOne, 4).unwrap();
            ironsmith::apply_state_based_actions(&mut g).unwrap();
            assert!(!g.battlefield.contains(&x));
            let q = drain(&mut g);
            assert_eq!(stack(&mut g, q, x), 1);
            yes(&mut g);
            assert_eq!(g.counter_count(y, P), 3);
        }
        49782 => {
            let x = g.create_object_from_definition(&c.def, A, H);
            assert!(
                !ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
            );
            ironsmith::special_actions::perform(
                ironsmith::special_actions::SpecialAction::PlayLand { card_id: x },
                &mut g,
                A,
                &mut First,
            )
            .unwrap();
            assert_eq!(g.battlefield.len(), 1);
            assert!(g.stack.is_empty());
        }
        49785 => {
            for both in [true, false] {
                let mut h = game();
                let x = place(&mut h, &c.def, A);
                let p = h.current_power(x).unwrap();
                named_a(&mut h, "Mine Worker", "mine-worker");
                fund(&mut h, "3");
                activate(&mut h, x, &mut Decide::default());
                if both {
                    named_a(&mut h, "Tower Worker", "tower-worker");
                }
                yes(&mut h);
                assert_eq!(h.current_power(x), Some(p + 2));
                assert_eq!(h.counter_count(x, P), if both { 2 } else { 0 });
            }
        }
        49786 => {
            for pay in [true, false] {
                let mut h = game();
                let t = spell(
                    &mut h,
                    &named("Grizzly Bears", "grizzly-bears"),
                    A,
                    vec![],
                    0,
                );
                spell(&mut h, &c.def, B, vec![O(t)], 2);
                if pay {
                    fund(&mut h, "2");
                }
                yes(&mut h);
                assert_eq!(h.stack.len(), usize::from(pay));
                if pay {
                    assert_eq!(
                        h.object(t).unwrap().mana_cost_owned().unwrap().mana_value(),
                        2
                    );
                    assert_eq!(h.players[0].mana_pool.total(), 0);
                }
            }
        }
        49789 => {
            let a = filler(&mut g, A, T::Land, F);
            let b = filler(&mut g, A, T::Land, F);
            g.tap(b);
            g.record_turn_start_hand_sizes();
            g.tap(a);
            let x = place(&mut g, &c.def, A);
            upkeep(&mut g, x);
            yes(&mut g);
            assert_eq!(g.players[0].life, 19);
        }
        49809 => {
            let mut h = table(3);
            let x = place(&mut h, &c.def, A);
            for p in [B, C, A] {
                let y = filler(&mut h, p, T::Artifact, F);
                h.push_to_stack(StackEntry::ability(
                    x,
                    A,
                    vec![Effect::tap(ironsmith::ChooseSpec::SpecificObject(y))],
                ));
                yes(&mut h);
                let q = drain(&mut h);
                assert_eq!(stack(&mut h, q, x), usize::from(p != A));
                if p != A {
                    yes(&mut h);
                }
            }
            assert_eq!(h.players[0].life, 42);
        }
        _ => unreachable!(),
    }
}
fn plain(t: T, n: u32) -> CardDefinition {
    let mut d = CardDefinitionBuilder::new(CardId::new(), "Test")
        .card_types(vec![t])
        .mana_cost(ManaCost::from_generic(n));
    if t == T::Creature {
        d = d.power_toughness(PowerToughness::fixed(3, 3));
    }
    if matches!(t, T::Instant | T::Sorcery) {
        d = d.with_spell_effect(vec![Effect::gain_life(1)]);
    }
    d.build()
}
fn event(g: &mut GameState, t: ObjectId, p: PlayerId, src: ObjectId) {
    let ev = TriggerEvent::new(
        ironsmith::events::SpellCastEvent::from_completed_cast(t, p, H, g),
        Default::default(),
    );
    let mut q = TriggerQueue::new();
    q.entries.extend(ironsmith::check_triggers(g, &ev));
    assert_eq!(stack(g, q, src), 1);
}
fn cast(g: &mut GameState, x: ObjectId, dm: &mut Decide) {
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
        .unwrap();
    super::myriad::act(g, A, a, dm).unwrap();
}
fn casts(c: &Case) {
    let mut g = game();
    match c.id {
        49736 | 49737 | 49741 => {
            let x = place(&mut g, &c.def, A);
            let mut original = plain(T::Creature, 2);
            original.card.card_types.push(T::Artifact);
            let t = spell(&mut g, &original, A, vec![], 0);
            let k = g.object(t).unwrap().stable_id;
            let a = g.create_object_from_definition(&plain(T::Artifact, 1), A, L);
            let key = g.object(a).unwrap().stable_id;
            filler(&mut g, A, T::Land, L);
            event(&mut g, t, A, x);
            if c.id == 49737 {
                g.stack.remove(0);
                g.move_object_by_effect(t, X).unwrap();
            }
            let mut dm = Decide {
                no: c.id == 49741,
                ..Default::default()
            };
            pop(&mut g, &mut dm);
            assert_eq!(
                g.players[0].library.len(),
                match c.id {
                    49741 => 3,
                    49737 => 1,
                    _ => 2,
                }
            );
            for (key, z) in [
                (k, if c.id == 49737 { X } else { L }),
                (key, if c.id == 49741 { L } else { Z }),
            ] {
                assert_eq!(
                    g.object(g.find_object_by_stable_id(key).unwrap())
                        .unwrap()
                        .zone,
                    z
                );
            }
        }
        49740 => {
            let x = place(&mut g, &c.def, A);
            g.create_object_from_definition(&named("Thunderous Wrath", "thunderous-wrath"), A, L);
            fund(&mut g, "r");
            let mut dm = Decide::default();
            let r = ironsmith::effects::DrawCardsEffect::you(1)
                .execute(&mut g, &mut EffectContext::new(x, A, &mut dm))
                .unwrap();
            for e in r.events {
                g.queue_trigger_event(e.provenance(), e);
            }
            let mut q = drain(&mut g);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
            assert_eq!(g.stack.len(), 1);
            pop(&mut g, &mut dm);
            assert!(!g.stack[0].is_ability);
            let q = drain(&mut g);
            stack(&mut g, q, x);
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack[1].object_id, x);
        }
        49803 | 49806 | 49807 => {
            let x = place(&mut g, &c.def, A);
            let source = if c.id == 49803 {
                named("Fireball", "fireball")
            } else {
                plain(T::Instant, 4)
            };
            let top = match c.id {
                49803 => plain(T::Artifact, 4),
                49806 => named("Frogmyr Enforcer", "frogmyr-enforcer"),
                _ => {
                    let mut faces = subject(&json!({"route":"fire-ice","faces":["Fire","Ice"]}));
                    for face in &faces {
                        g.register_linked_face_definition(face);
                    }
                    faces.remove(0)
                }
            };
            g.create_object_from_definition(&top, A, L);
            let t = spell(
                &mut g,
                &source,
                B,
                vec![],
                if c.id == 49803 { 3 } else { 0 },
            );
            event(&mut g, t, B, x);
            yes(&mut g);
            if c.id == 49807 {
                assert_eq!(
                    g.stack.len(),
                    1,
                    "two-mana halves cannot be cast against a four-mana spell"
                );
                assert_eq!(g.players[0].library.len(), 1);
                let second = spell(&mut g, &plain(T::Instant, 2), B, vec![], 0);
                event(&mut g, second, B, x);
                yes(&mut g);
                assert_eq!(
                    g.stack.len(),
                    3,
                    "one half can be cast against a two-mana spell"
                );
                assert_eq!(g.object(g.stack[2].object_id).unwrap().name.as_str(), "Fire");
                assert_eq!(g.stack[2].targets, vec![Pl(B)]);
                assert_eq!(
                    g.object(g.stack[2].object_id)
                        .unwrap()
                        .mana_cost_owned()
                        .unwrap()
                        .mana_value(),
                    2
                );
            } else {
                assert_eq!(g.stack.len(), 2);
                assert_eq!(
                    g.object(g.stack[1].object_id)
                        .unwrap()
                        .mana_cost_owned()
                        .unwrap()
                        .mana_value(),
                    4
                );
            }
        }
        49959 | 49960 => {
            let x = place(&mut g, &c.def, A);
            let d = plain(T::Enchantment, 1);
            let t = spell(&mut g, &d, B, vec![], 0);
            event(&mut g, t, B, x);
            assert_eq!(g.stack.len(), 2);
            yes(&mut g);
            assert!(g.stack.is_empty());
            assert_eq!(g.players[1].graveyard.len(), 1);
            let y = g.create_object_from_definition(&d, B, H);
            let z = g.move_object_by_effect(y, F).unwrap();
            let q = drain(&mut g);
            assert_eq!(stack(&mut g, q, x), 0);
            assert!(g.battlefield.contains(&z));
        }
        49974 => {
            for n in [2, 3] {
                let mut h = game();
                let t = spell(&mut h, &named("Fireball", "fireball"), B, vec![], n);
                let k = h.object(t).unwrap().stable_id;
                h.create_object_from_definition(&plain(T::Instant, 4), A, H);
                spell(&mut h, &c.def, A, vec![O(t)], 0);
                yes(&mut h);
                assert!(
                    h.players[1]
                        .hand
                        .contains(&h.find_object_by_stable_id(k).unwrap())
                );
                assert_eq!(
                    h.stack.len(),
                    usize::from(n == 3),
                    "Fireball X={n} remaining spell {:?}",
                    h.stack.first().map(|e| e.object_id)
                );
            }
        }
        50067 => {
            for face in &c.faces {
                g.register_linked_face_definition(face);
            }
            let x = place(&mut g, &c.def, A);
            g.add_counters(x, CounterType::Charge, 3).unwrap();
            let t = g.create_object_from_definition(&plain(T::Instant, 2), A, H);
            assert!(
                !ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==t))
            );
            fund(&mut g, "1");
            cast(&mut g, t, &mut Decide::default());
            let q = drain(&mut g);
            stack(&mut g, q, x);
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.counter_count(x, CounterType::Charge), 3);
            yes(&mut g);
            assert_eq!(
                g.current_name(x).unwrap(),
                "Primal Wellspring",
                "charge remaining {}",
                g.counter_count(x, CounterType::Charge)
            );
        }
        50073 => {
            let x = place(&mut g, c.faces.last().unwrap(), A);
            let y = vanilla(&mut g);
            let t = g.create_object_from_definition(&named("Fling", "fling"), A, H);
            fund(&mut g, "r");
            let action = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateManaAbility{source,..} if *source==x))
                .unwrap();
            let mut dm = Decide::default();
            super::myriad::act(&mut g, A, action, &mut dm).unwrap();
            cast(&mut g, t, &mut dm);
            assert!(!g.battlefield.contains(&y));
            let q = drain(&mut g);
            stack(&mut g, q, x);
            assert_eq!(g.stack.len(), 2);
            for _ in 0..3 {
                yes(&mut g);
            }
            assert_eq!(g.players[1].life, 14);
        }
        _ => unreachable!(),
    }
}
fn choices(c: &Case) {
    let mut g = game();
    match c.id {
        49814 => {
            for p in [A, B] {
                for _ in 0..4 {
                    filler(&mut g, p, T::Artifact, H);
                    filler(&mut g, p, T::Land, F);
                    fighter(&mut g, p, Subtype::Human);
                }
            }
            spell(&mut g, &c.def, A, vec![], 0);
            let mut dm = Decide::default();
            pop(&mut g, &mut dm);
            for p in [A, B] {
                assert_eq!(g.player(p).unwrap().hand.len(), 2);
                assert_eq!(g.player(p).unwrap().life, 13);
            }
            assert_eq!(g.battlefield.len(), 8);
            assert_eq!(
                dm.record,
                vec![
                    (A, 8, 16, 13),
                    (B, 8, 16, 13),
                    (A, 4, 16, 13),
                    (B, 4, 16, 13),
                    (A, 4, 12, 13),
                    (B, 4, 12, 13)
                ]
            );
        }
        49816 => {
            g.create_object_from_definition(&named("Dodecapod", "dodecapod"), B, H);
            for _ in 0..3 {
                fighter(&mut g, B, Subtype::Human);
            }
            spell(&mut g, &c.def, A, vec![], 0);
            yes(&mut g);
            assert_eq!(g.battlefield.len(), 2);
            assert_eq!(g.players[1].graveyard.len(), 2);
        }
        49817 => {
            for special in [false, true] {
                let mut h = game();
                for _ in 0..3 {
                    filler(&mut h, A, T::Land, L);
                }
                filler(&mut h, A, if special { T::Instant } else { T::Land }, L);
                spell(&mut h, &c.def, A, vec![], 0);
                pop(
                    &mut h,
                    &mut Decide {
                        no: !special,
                        ..Default::default()
                    },
                );
                assert_eq!(h.players[0].hand.len(), if special { 3 } else { 2 });
            }
        }
        49830 => {
            let mut h = table(3);
            filler(&mut h, B, T::Land, L);
            spell(&mut h, &c.def, A, vec![Pl(B)], 0);
            yes(&mut h);
            let id = h.exile[0];
            assert!(h.is_face_down(id));
            for p in [A, B, C] {
                assert_eq!(h.can_player_look_at_face_down_exiled_card(id, p), p == A);
            }
        }
        49840 | 49841 => {
            let mut h = table(3);
            let t = vanilla(&mut h);
            let x = place(&mut h, &c.def, B);
            ready(&mut h);
            let legal = |h: &GameState| {
                [B, C].map(|p| {
                    ironsmith::rules::combat::can_attack_target(
                        h.object(t).unwrap(),
                        p,
                        &At::Player(p),
                        h,
                    )
                })
            };
            assert_eq!(legal(&h), [true, true]);
            h.set_chosen_named_option(x, "Left".into());
            ready(&mut h);
            assert_eq!(legal(&h).into_iter().filter(|b| *b).count(), 1);
            if c.id == 49841 {
                let y = place(&mut h, &c.def, C);
                h.set_chosen_named_option(y, "Right".into());
                ready(&mut h);
                assert_eq!(legal(&h), [false, false]);
            }
        }
        49857 => {
            for protected in [false, true] {
                let mut h = game();
                let x = place(&mut h, &c.def, A);
                let mut d = body(Subtype::Human, 2, 1);
                if protected {
                    d = d.protection_from_card_type(T::Artifact);
                }
                let t = h.create_object_from_definition(&d.build(), A, G);
                let k = h.object(t).unwrap().stable_id;
                ability(&mut h, x, true, vec![O(t)]);
                yes(&mut h);
                let y = h.find_object_by_stable_id(k).unwrap();
                assert!(h.battlefield.contains(&y) && h.battlefield.contains(&x));
                assert_eq!(h.object(x).unwrap().attached_to.is_some(), !protected);
            }
        }
        49872 | 49873 => {
            if c.id == 49872 {
                g.record_completed_dungeon(A, "Lost Mine of Phandelver");
            }
            let x = place(&mut g, &c.def, A);
            let y = fighter(&mut g, B, Subtype::Human);
            attach(&mut g, x, y);
            assert_eq!(g.current_power(y), Some(if c.id == 49872 { -2 } else { 1 }));
            if c.id == 49873 {
                ironsmith::dungeon::register_dungeon_definition(&named(
                    "Lost Mine of Phandelver",
                    "lost-mine-of-phandelver",
                ))
                .unwrap();
                ability(&mut g, x, true, vec![]);
                yes(&mut g);
                assert!(g.active_dungeon(A).is_some());
                assert!(g.active_dungeon(B).is_none());
            }
        }
        49935 => {
            let x = place(&mut g, &c.def, A);
            for _ in 0..2 {
                filler(&mut g, A, T::Land, L);
            }
            fund(&mut g, "2gg");
            upkeep(&mut g, x);
            yes(&mut g);
            assert_eq!(g.players[0].hand.len(), 1);
            assert_eq!(g.turn_store.turn_history.cards_drawn_by_player(A), 0);
        }
        _ => unreachable!(),
    }
}
fn combat(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        match c.id {
            49903..=49905 => {
                let a = vanilla(&mut g);
                spell(&mut g, &c.def, A, vec![], 0);
                pop(
                    &mut g,
                    &mut Decide {
                        no: !alt,
                        ..Default::default()
                    },
                );
                let b = vanilla(&mut g);
                let z = walker(&mut g, B);
                let y = fighter(&mut g, B, Subtype::Human);
                let w = fighter(&mut g, B, Subtype::Human);
                attack(&mut g, &[(a, At::Player(B)), (b, At::Planeswalker(z))]);
                block(&mut g, &[(y, a), (w, b)]);
                damage(&mut g);
                assert_eq!(g.players[1].life, if alt { 17 } else { 20 });
                assert_eq!(
                    g.counter_count(z, CounterType::Loyalty),
                    if alt { 7 } else { 10 }
                );
                for id in [y, w] {
                    assert_eq!(g.damage_on(id), if alt { 0 } else { 3 });
                }
            }
            49908 => {
                let x = place(&mut g, &c.def, B);
                let a = vanilla(&mut g);
                let b = vanilla(&mut g);
                attach(&mut g, x, a);
                let y = fighter(&mut g, B, Subtype::Human);
                let z = fighter(&mut g, B, Subtype::Human);
                go(&mut g, &[a, b]);
                assert!(!legal(&g, &[]));
                assert!(legal(&g, &[(y, a)]));
                assert!(legal(&g, &[(y, a), (z, if alt { a } else { b })]));
            }
            49924 => {
                let x = place(&mut g, &c.def, B);
                let a = vanilla(&mut g);
                let y = fighter(&mut g, B, Subtype::Human);
                attach(&mut g, x, a);
                for p in [A, B] {
                    g.turn.priority_player = Some(p);
                    assert_eq!(
                        ironsmith::compute_legal_actions(&g, p).unwrap().iter().any(
                            |a1| matches!(a1,LegalAction::ActivateAbility{source,..}if *source==a)
                        ),
                        p == A
                    );
                }
                g.turn.priority_player = Some(A);
                activate(
                    &mut g,
                    a,
                    &mut Decide {
                        prefer: vec![y],
                        ..Default::default()
                    },
                );
                yes(&mut g);
                assert_eq!(g.damage_on(y), 3);
            }
            49934 => {
                let x = place(&mut g, &c.def, A);
                let z = walker(&mut g, B);
                let y =
                    g.create_object_from_definition(&body(Subtype::Soldier, 2, 1).build(), A, H);
                let k = g.object(y).unwrap().stable_id;
                let q = go(&mut g, &[x]);
                assert_eq!(stack(&mut g, q, x), 1);
                pop(
                    &mut g,
                    &mut Decide {
                        walker: alt,
                        ..Default::default()
                    },
                );
                let y = g.find_object_by_stable_id(k).unwrap();
                let t = if alt {
                    At::Planeswalker(z)
                } else {
                    At::Player(B)
                };
                assert_eq!(get_attack_target(g.combat.as_ref().unwrap(), y), Some(&t));
            }
            49940 => {
                let x = vanilla(&mut g);
                let y = fighter(&mut g, B, Subtype::Human);
                spell(&mut g, &c.def, A, vec![O(x)], 0);
                yes(&mut g);
                assert_eq!(g.current_power(x), Some(5));
                let t = spell(&mut g, &c.faces[1], A, vec![O(x), O(y)], 0);
                let r = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                    &g,
                    c.faces[1].spell_effect.as_ref().unwrap(),
                    A,
                    Some(t),
                    None,
                );
                g.stack.last_mut().unwrap().target_assignments =
                    ironsmith::game_loop::build_target_assignments(&r, &[O(x), O(y)], 0).unwrap();
                assert_ne!(t, x);
                yes(&mut g);
                assert_eq!(g.damage_on(y), 5);
                assert_eq!(g.players[0].life, 25);
            }
            49979 => {
                let x = place(&mut g, &c.def, A);
                let mut b =
                    CardDefinitionBuilder::new(CardId::new(), "Home").card_types(vec![T::Land]);
                if alt {
                    b = b.protection_from_card_type(T::Enchantment);
                }
                let y = place(&mut g, &b.build(), A);
                ability(&mut g, x, true, vec![O(y)]);
                yes(&mut g);
                assert_eq!(g.battlefield.len(), if alt { 2 } else { 3 });
            }
            49994 => {
                let x = place(&mut g, &c.def, A);
                let mut q = go(&mut g, &[x]);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Decide::default()).unwrap();
                let n = if alt { 4 } else { 2 };
                g.add_counters(x, P, n).unwrap();
                yes(&mut g);
                assert_eq!(g.players[1].life, 20 - n as i32);
            }
            _ => unreachable!(),
        }
        if matches!(c.id, 49924 | 49940) {
            break;
        }
    }
}
fn primal(c: &Case) {
    let mut g = game();
    match c.id {
        49995 => {
            let source = g.new_object_id();
            ironsmith::execute_effect(
                &mut g,
                &Effect::create_emblem(ironsmith::effect::EmblemDescription::new("Test", "")),
                &mut EffectContext::new_default(source, B),
            )
            .unwrap();
            let e = g.command_zone[0];
            g.add_player_counters_with_source(B, CounterType::Energy, 3, None, None)
                .unwrap();
            spell(&mut g, &c.def, A, vec![Pl(B)], 0);
            yes(&mut g);
            assert_eq!(g.players[1].counter_count(CounterType::Energy), 0);
            assert!(g.command_zone.contains(&e));
        }
        50035 => {
            let x = place(&mut g, &c.def, A);
            assert!(!g.object_has_ability(x, &S::trample()));
            g.add_counters(x, P, 1).unwrap();
            assert!(g.object_has_ability(x, &S::trample()));
            g.remove_counters(x, P, 1, None, None).unwrap();
            assert!(!g.object_has_ability(x, &S::trample()));
        }
        50054 | 50055 => {
            let x = place(&mut g, &c.def, A);
            let n = if c.id == 50054 { 2 } else { 1 };
            for _ in 0..n {
                g.create_object_from_definition(&body(Subtype::Dinosaur, 3, 3).build(), A, H);
            }
            for i in 1..=2 {
                upkeep(&mut g, x);
                yes(&mut g);
                assert_eq!(g.players[0].life, 20 + 2 * i);
                assert_eq!(g.players[0].hand.len(), n);
                g.next_turn();
                g.next_turn();
            }
        }
        50058 | 50059 => {
            let x = place(&mut g, &c.def, A);
            let y = named_a(&mut g, "Forest", "forest");
            fund(&mut g, "1g");
            ability(&mut g, x, true, vec![]);
            let mut dm = Decide {
                prefer: vec![y],
                ..Default::default()
            };
            pop(&mut g, &mut dm);
            let mut q = drain(&mut g);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].targets, vec![O(y)]);
            assert_eq!(g.counter_count(x, P), 0);
            assert!(!g.current_is_creature(y));
            yes(&mut g);
            assert_eq!(g.counter_count(x, P), 1);
            assert_eq!(g.current_power(y), Some(3));
            assert!(g.current_has_subtype(y, Subtype::Forest));
            assert!(g.current_has_subtype(y, Subtype::Wolf));
            assert!(g.current_has_supertype(y, ironsmith::Supertype::Basic));
            assert!(g.current_card_types(y).unwrap().contains(&T::Land));
            assert!(g.object_has_ability(y, &S::haste()));
            assert!(
                ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==y))
            );
        }
        50083 => {
            let x = place(&mut g, &c.def, A);
            let y = vanilla(&mut g);
            attach(&mut g, x, y);
            upkeep(&mut g, x);
            yes(&mut g);
            assert_eq!(g.counter_count(x, P), 0);
            let q = go(&mut g, &[y]);
            assert_eq!(stack(&mut g, q, x), 1);
            yes(&mut g);
            assert!(!g.battlefield.contains(&x));
            assert_eq!(g.counter_count(y, P), 1);
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "power" => power(c),
        "cast" => casts(c),
        "choices" => choices(c),
        "combat" => combat(c),
        "primal" => primal(c),
        _ => unreachable!(),
    }
}
