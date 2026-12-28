//! Individual card rulings from Avatar’s Wrath to Bane of the Living.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    CombatState, DecisionMaker, LegalAction, ObjectKind, StackEntry, StaticAbility, Step, Subtype,
    Target, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::TargetsContext,
    decisions::context::{BooleanContext, SelectObjectsContext, SelectOptionsContext},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
        validate_stack_entry_targets,
    },
    object::AttachmentTarget,
    special_actions::{SpecialAction, TurnFaceUpMethod, perform},
};
use ironsmith::{
    ChooseSpec, ColorSet, Effect, EffectContext, ManaCost, ManaSymbol, ObjectFilter, PlayerFilter,
    decisions::context::NumberContext,
};
const BF: Zone = Zone::Battlefield;
fn named(n: &str) -> CardDefinition {
    super::subject(&json!({"route":n.to_lowercase().replace(',',"").replace([' ',char::from(39)],"-"),"faces":[n]})).remove(0)
}
fn solve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn spell(g: &mut GameState, c: &Case, targets: Vec<Target>) {
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A).with_targets(targets));
}
fn stage(g: &mut GameState, id: ObjectId, trigger: bool, n: usize, targets: Vec<Target>) {
    let (i, p) = g
        .object(id)
        .unwrap()
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(t) if !trigger => Some((i, t.effects.clone())),
            AbilityKind::Triggered(t) if trigger => Some((i, t.effects.clone())),
            _ => None,
        })
        .nth(n)
        .expect("printed ability");
    g.push_to_stack(
        StackEntry::ability(id, A, p)
            .with_ability_index(i)
            .with_targets(targets),
    );
}
fn place(g: &mut GameState, d: &CardDefinition, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, p, z)
}
fn test(g: &mut GameState, p: PlayerId, t: CardType) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Control")
        .card_types(vec![t])
        .power_toughness(PowerToughness::fixed(3, 6))
        .build();
    place(g, &d, p, BF)
}
fn attach(g: &mut GameState, x: ObjectId, y: ObjectId) {
    assert!(g.attach_object_to_target(x, AttachmentTarget::Object(y)));
    g.refresh_continuous_state().unwrap();
}
fn pend(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn at(g: &mut GameState, s: Step) {
    g.turn.phase = match s {
        Step::End => Phase::Ending,
        Step::Upkeep => Phase::Beginning,
        _ => Phase::Combat,
    };
    g.turn.step = Some(s);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    stack(g, q);
}
fn enter(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let id = place(g, d, p, Zone::Hand);
    let k = g.object(id).unwrap().stable_id;
    let moved = g
        .move_object_with_etb_processing_with_dm(id, BF, &mut First)
        .unwrap();
    assert!(!moved.pending);
    let x = g.find_object_by_stable_id(k).unwrap();
    assert!(g.battlefield.contains(&x));
    x
}
fn triggers(g: &mut GameState, id: ObjectId, n: usize) {
    let mut q = pend(g);
    q.entries.retain(|t| t.source == id);
    assert_eq!(q.entries.len(), n, "triggers");
    stack(g, q);
}
fn stats(g: &GameState, x: ObjectId, p: i32, t: i32) {
    assert!(g.current_is_creature(x));
    assert_eq!(
        (g.current_power(x), g.current_toughness(x)),
        (Some(p), Some(t))
    );
}
fn put(g: &mut GameState, n: &str) -> ObjectId {
    place(g, &named(n), A, BF)
}
fn activate(g: &mut GameState, src: ObjectId, i: usize, x: Option<ObjectId>) {
    stage(
        g,
        src,
        false,
        i,
        x.into_iter().map(Target::Object).collect(),
    );
    solve(g);
}
fn activate_action(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==id))
}
#[derive(Default)]
struct Pick {
    number: u32,
    seen: Vec<usize>,
    sizes: Vec<(PlayerId, usize, usize)>,
    last: bool,
    limit: Option<usize>,
    second: bool,
}
impl DecisionMaker for Pick {
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        self.number.clamp(c.min, c.max)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.limit != Some(0) && c.can_accept
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(o) = c.options.iter().find(|o| {
            o.legal
                && o.description.eq_ignore_ascii_case(if self.second {
                    "Island"
                } else {
                    "Mountain"
                })
        }) {
            self.second = true;
            return vec![o.index];
        }
        if self.last && c.max == 1 && c.options.len() > 1 {
            return vec![c.options.iter().rev().find(|o| o.legal).unwrap().index];
        }
        First.decide_options(g, c)
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut ids: Vec<_> = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect();
        self.seen.push(ids.len());
        self.sizes
            .push((c.player, c.min, c.max.unwrap_or(ids.len())));
        if self.last {
            ids.reverse();
        }
        ids.truncate(
            self.limit
                .unwrap_or(ids.len())
                .max(c.min)
                .min(c.max.unwrap_or(ids.len())),
        );
        ids
    }
}
fn choose(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn valid(g: &GameState) -> bool {
    !validate_stack_entry_targets(g, g.stack.last().unwrap())
        .unwrap()
        .2
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ObjectKind::Token)
        .collect()
}
fn remove(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, Zone::Exile).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn sba(g: &mut GameState) {
    for _ in 0..6 {
        if !ironsmith::rules::state_based::apply_state_based_actions_with(g, &mut First).unwrap() {
            return;
        }
    }
    panic!("attachments not stable")
}
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.turn_number = 2;
    g
}
struct Aim(ObjectId);
impl DecisionMaker for Aim {
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        let t = Target::Object(self.0);
        assert!(c.requirements.iter().any(|r| r.legal_targets.contains(&t)));
        vec![t]
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if c.candidates.iter().any(|o| o.id == self.0 && o.legal) {
            vec![self.0]
        } else {
            First.decide_objects(g, c)
        }
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
}
fn spell_named(g: &mut GameState, n: &str, t: Vec<Target>) {
    let s = place(g, &named(n), A, Zone::Stack);
    g.push_to_stack(StackEntry::new(s, A).with_targets(t));
    solve(g);
}
fn allowed(g: &GameState, x: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .contains(&LegalAction::PlayLand { land_id: x })
}
fn offered(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
}
fn fill(g: &mut GameState, p: PlayerId, z: Zone, n: usize) {
    for _ in 0..n {
        place(g, &named("Forest"), p, z);
    }
}
fn direct(g: &mut GameState, s: ObjectId, e: Effect) {
    g.push_to_stack(StackEntry::ability(s, A, vec![e]));
    solve(g);
}
fn air(c: &Case) {
    let mut g = game();
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Airbend witness")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(2, 4))
        .mana_cost(ManaCost::from_symbols(vec![
            ManaSymbol::X,
            ManaSymbol::Generic(6),
        ]));
    if c.id == 4505 {
        b = b.additional_cost(ironsmith::TotalCost::mana(ManaCost::from_generic(1)));
    }
    let x = if c.id == 4504 {
        put(&mut g, "Dryad Arbor")
    } else {
        place(&mut g, &b.build(), A, BF)
    };
    let k = g.object(x).unwrap().stable_id;
    let keep = put(&mut g, "Grizzly Bears");
    spell(&mut g, c, vec![Target::Object(keep)]);
    solve(&mut g);
    assert!(g.battlefield.contains(&keep));
    let z = g.find_object_by_stable_id(k).unwrap();
    assert!(g.exile.contains(&z));
    fund(&mut g, "1");
    assert!(offered(&g, z).is_none());
    fund(&mut g, "1");
    if c.id == 4504 {
        assert!(!allowed(&g, z) && offered(&g, z).is_none());
    } else {
        if c.id == 4505 {
            assert!(offered(&g, z).is_none());
            fund(&mut g, "1");
        }
        let a = offered(&g, z).unwrap();
        if c.id == 4503 {
            fund(&mut g, "5");
        }
        act(
            &mut g,
            A,
            a,
            &mut Pick {
                number: u32::from(c.id == 4503),
                ..Default::default()
            },
        )
        .unwrap();
        let e = g.stack.last().unwrap();
        assert_eq!(e.x_value.unwrap_or(0), 0);
        assert_eq!(
            g.object(e.object_id).unwrap().mana_spent_to_cast.total(),
            if c.id == 4505 { 3 } else { 2 }
        );
    }
}
fn first(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let mut dm = Pick::default();
        match c.id {
            4522 => {
                let s = place(&mut g, &c.def, A, BF);
                let d = CardDefinitionBuilder::new(CardId::new(), "Wing")
                    .card_types(vec![Creature])
                    .subtypes(if alt {
                        vec![Subtype::Bird, Subtype::Soldier]
                    } else {
                        vec![Subtype::Soldier]
                    })
                    .power_toughness(PowerToughness::fixed(1, 1))
                    .build();
                let x = place(&mut g, &d, B, BF);
                let n = if alt { 3 } else { 2 };
                stats(&g, x, n, n);
                remove(&mut g, s);
                stats(&g, x, 1, 1);
            }
            4545 => {
                let x = put(&mut g, "Grizzly Bears");
                let y = put(&mut g, "Giant Spider");
                let id = place(&mut g, &named("Giant Growth"), A, Zone::Stack);
                let k = g.object(id).unwrap().stable_id;
                g.push_to_stack(StackEntry::new(id, A).with_targets(vec![Target::Object(x)]));
                let s = place(&mut g, &c.def, A, BF);
                stage(&mut g, s, true, 0, vec![Target::Object(id)]);
                solve(&mut g);
                let v = g.find_object_by_stable_id(k).unwrap();
                assert!(g.exile.contains(&v));
                assert!(offered(&g, v).is_none());
                g.next_turn();
                g.next_turn();
                g.turn.phase = Phase::FirstMain;
                g.turn.step = None;
                g.turn.priority_player = Some(A);
                let a = offered(&g, v).unwrap();
                let t = if alt { y } else { x };
                act(&mut g, A, a, &mut Aim(t)).unwrap();
                assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(t)]);
                solve(&mut g);
                stats(&g, x, if alt { 2 } else { 5 }, if alt { 2 } else { 5 });
            }
            4584 | 4651 | 4653 => {
                let arr = c.id == 4584;
                let x = if arr {
                    test(&mut g, A, Creature)
                } else {
                    place(&mut g, &c.def, A, BF)
                };
                let y = test(&mut g, if alt { A } else { B }, Creature);
                direct(
                    &mut g,
                    x,
                    Effect::deal_damage(1, ChooseSpec::SpecificObject(y)),
                );
                assert_eq!(g.damage_on(y), 1);
                g.move_object_by_effect(y, Zone::Graveyard).unwrap();
                if arr {
                    let other = test(&mut g, A, Creature);
                    spell(&mut g, c, vec![Target::Object(x)]);
                    assert!(valid(&g));
                    solve(&mut g);
                    assert!(!g.battlefield.contains(&x) && g.battlefield.contains(&other));
                } else {
                    triggers(&mut g, x, 1);
                    let player = if alt { B } else { A };
                    g.stack.last_mut().unwrap().targets = vec![Target::Player(player)];
                    assert!(valid(&g));
                    solve(&mut g);
                    assert_eq!(g.player(B).unwrap().life, if alt { 19 } else { 20 });
                    assert_eq!(g.player(A).unwrap().life, if alt { 21 } else { 20 });
                }
            }
            4598 => {
                place(&mut g, &c.def, A, BF);
                if alt {
                    place(&mut g, &named("Grizzly Bears"), A, Zone::Library);
                }
                fill(&mut g, A, Zone::Library, 1);
                let x = place(&mut g, &named("Bloodbraid Elf"), A, Zone::Hand);
                fund(&mut g, "2rg");
                let a = offered(&g, x).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                assert_eq!(g.stack.len(), 2);
                struct Decline;
                impl DecisionMaker for Decline {
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        !c.description.to_ascii_lowercase().contains("cast")
                    }
                    fn decide_objects(
                        &mut self,
                        _: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        c.candidates
                            .iter()
                            .filter(|o| o.legal)
                            .map(|x| x.id)
                            .take(1)
                            .collect()
                    }
                }
                resolve_stack_entry_with(&mut g, &mut Decline)
                    .unwrap()
                    .expect_complete();
                assert_eq!(g.stack.len(), 1);
                assert!(
                    g.battlefield
                        .iter()
                        .any(|&x| g.current_has_card_type(x, Land) && g.is_tapped(x))
                );
            }
            4620 => {
                let x = test(&mut g, A, Creature);
                let mut spells = vec![];
                for n in ["Giant Growth", "Pacifism"] {
                    let id = place(&mut g, &named(n), B, Zone::Stack);
                    g.push_to_stack(StackEntry::new(id, B).with_targets(vec![Target::Object(x)]));
                    spells.push(id);
                }
                spell(&mut g, c, vec![Target::Object(spells[usize::from(alt)])]);
                assert!(valid(&g));
                g.stack.last_mut().unwrap().targets =
                    vec![Target::Object(spells[usize::from(!alt)])];
                assert!(valid(&g));
                solve(&mut g);
                assert_eq!(g.stack.len(), 1);
                assert_eq!(g.stack[0].object_id, spells[usize::from(alt)]);
            }
            4626 => {
                fill(&mut g, A, Zone::Hand, if alt { 0 } else { 1 });
                fill(&mut g, B, Zone::Hand, 3);
                spell(&mut g, c, vec![]);
                solve(&mut g);
                for (p, n) in [(A, usize::from(!alt)), (B, 3)] {
                    assert_eq!(
                        tokens(&g)
                            .iter()
                            .filter(|&&x| g.current_controller(x) == Some(p)
                                && g.current_has_subtype(x, Subtype::Zombie))
                            .count(),
                        n
                    );
                }
            }
            4627 => {
                let s = place(&mut g, &c.def, A, BF);
                let old = place(&mut g, &named("Island"), A, Zone::Graveyard);
                let x = place(&mut g, &named("Grizzly Bears"), A, Zone::Hand);
                let k = g.object(x).unwrap().stable_id;
                stage(&mut g, s, true, 2, vec![]);
                choose(&mut g, &mut dm);
                let y = g.find_object_by_stable_id(k).unwrap();
                assert!(g.player(A).unwrap().graveyard.contains(&y));
                let t = if alt { old } else { y };
                let mut q = pend(&mut g);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Aim(t)).unwrap();
                assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(t)]);
                solve(&mut g);
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
            }
            4677 | 4678 => {
                let s = place(&mut g, &c.def, A, BF);
                let n = g.current_power(s).unwrap() + 1;
                stage(&mut g, s, true, 0, vec![]);
                g.add_counters(s, CounterType::PlusOnePlusOne, 1).unwrap();
                for mv in [n, n, n + 1, n + 1] {
                    let d = CardDefinitionBuilder::new(CardId::new(), "Machine")
                        .card_types(vec![Artifact])
                        .mana_cost(ManaCost::from_generic(mv as u32))
                        .build();
                    place(&mut g, &d, A, Zone::Library);
                }
                if alt {
                    remove(&mut g, s);
                }
                choose(&mut g, &mut dm);
                assert_eq!(
                    g.battlefield
                        .iter()
                        .filter(|&&x| g.current_has_card_type(x, Artifact) && g.is_tapped(x))
                        .count(),
                    2
                );
            }
            4684 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = enter(&mut g, &named("Grizzly Bears"), A);
                let foe = test(&mut g, B, Creature);
                let mut q = pend(&mut g);
                q.entries.retain(|t| t.source == s);
                assert_eq!(q.entries.len(), 1);
                stage(
                    &mut g,
                    s,
                    true,
                    0,
                    if alt {
                        vec![Target::Object(s), Target::Object(foe)]
                    } else {
                        vec![Target::Object(s)]
                    },
                );
                g.stack.last_mut().unwrap().chosen_modes = Some(vec![usize::from(alt)]);
                assert!(valid(&g));
                solve(&mut g);
                assert_eq!(g.damage_on(foe), if alt { 2 } else { 0 });
                assert_eq!(
                    g.counter_count(s, CounterType::PlusOnePlusOne),
                    if alt { 0 } else { 2 }
                );
                stats(&g, x, 2, 2);
            }
            4701 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, B, Creature);
                stage(
                    &mut g,
                    s,
                    true,
                    0,
                    if alt { vec![Target::Object(x)] } else { vec![] },
                );
                solve(&mut g);
                assert_eq!(tokens(&g).len(), usize::from(alt));
                if alt {
                    let t = tokens(&g)[0];
                    assert_eq!(g.current_controller(t), Some(B));
                    stats(&g, t, 3, 3);
                }
            }
            _ => unreachable!(),
        }
    }
}
fn second(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let mut dm = Pick::default();
        match c.id {
            4711 | 4713 | 4714 => {
                for d in &c.faces {
                    g.register_linked_face_definition(d);
                }
                let x = place(&mut g, &c.def, A, BF);
                let split = subject(&json!({"route":"fire-ice","faces":["Fire","Ice"]}));
                for d in &split {
                    g.register_linked_face_definition(d);
                }
                for n in 0..5 {
                    let d = match n {
                        0 => named("Forest"),
                        1 => named("Opt"),
                        2 => named("Grizzly Bears"),
                        3 => named("Centaur Courser"),
                        _ => {
                            if alt && c.id == 4714 {
                                split[0].clone()
                            } else if alt {
                                named("Hill Giant")
                            } else {
                                named("Opt")
                            }
                        }
                    };
                    place(&mut g, &d, A, Zone::Library);
                    activate(&mut g, x, 0, None);
                    assert_eq!(g.exile.len(), n + 1);
                    assert!(g.exile.iter().all(|&id| !g.is_face_down(id)));
                    assert_eq!(g.is_transformed_permanent(x), alt && n == 4);
                }
                assert_eq!(g.player(A).unwrap().life, if alt { 25 } else { 20 });
            }
            4726 => {
                let y = put(&mut g, "Grizzly Bears");
                let a = put(&mut g, "Pacifism");
                attach(&mut g, a, y);
                let x = if alt {
                    place(&mut g, &c.def, A, BF)
                } else {
                    put(&mut g, "Hill Giant")
                };
                direct(
                    &mut g,
                    y,
                    Effect::attach_objects(
                        ChooseSpec::SpecificObject(a),
                        ChooseSpec::SpecificObject(x),
                    ),
                );
                assert_eq!(
                    g.object(a).unwrap().attached_to,
                    Some(AttachmentTarget::Object(if alt { y } else { x }))
                );
            }
            4732 => {
                g = three();
                let s = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, B, Creature);
                let y = test(&mut g, if alt { PlayerId(2) } else { B }, Creature);
                stage(
                    &mut g,
                    s,
                    true,
                    0,
                    vec![Target::Object(x), Target::Object(y)],
                );
                assert!(valid(&g));
                solve(&mut g);
                g.update_cant_effects();
                assert!(!g.can_block(x) && !g.can_block(y) && g.can_block(s));
            }
            4742 => {
                g = GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
                g.set_teams(vec![vec![A, B], vec![PlayerId(2), PlayerId(3)]])
                    .unwrap();
                g.enable_shared_team_turns().unwrap();
                for p in [A, B] {
                    fill(&mut g, p, Zone::Library, 2);
                    fill(&mut g, p, Zone::Hand, 1);
                }
                let s = place(&mut g, &c.def, A, BF);
                stage(&mut g, s, true, 0, vec![]);
                struct Team(PlayerId);
                impl DecisionMaker for Team {
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        c.player == self.0
                    }
                    fn decide_objects(
                        &mut self,
                        g: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        if c.player == self.0 {
                            First.decide_objects(g, c)
                        } else {
                            vec![]
                        }
                    }
                }
                let yes = if alt { A } else { B };
                resolve_stack_entry_with(&mut g, &mut Team(yes))
                    .unwrap()
                    .expect_complete();
                for p in [A, B] {
                    assert_eq!(g.player(p).unwrap().graveyard.len(), usize::from(p == yes));
                    assert_eq!(
                        g.player(p).unwrap().library.len(),
                        2 - usize::from(p == yes)
                    );
                }
            }
            4755 | 4756 => {
                let x = place(&mut g, &named("Llanowar Elves"), B, BF);
                let y = place(&mut g, &named("Mulldrifter"), B, Zone::Graveyard);
                let k = g
                    .object(if c.id == 4755 { x } else { y })
                    .unwrap()
                    .stable_id;
                let s = enter(&mut g, &c.def, A);
                triggers(&mut g, s, 1);
                choose(&mut g, &mut dm);
                let z = g.find_object_by_stable_id(k).unwrap();
                assert!(g.exile.contains(&z));
                assert!(offered(&g, z).is_none());
                if c.id == 4755 {
                    for budget in ["w", "u", "b", "r", "g", "1"] {
                        let mut h = g.clone();
                        fund(&mut h, budget);
                        let a = offered(&h, z).unwrap();
                        act(&mut h, A, a, &mut First).unwrap();
                        assert_eq!(h.player(A).unwrap().mana_pool.total(), 0);
                    }
                } else {
                    fund(&mut g, if alt { "2u" } else { "1u" });
                    assert_eq!(offered(&g, z).is_some(), alt);
                    if alt {
                        let a = offered(&g, z).unwrap();
                        act(&mut g, A, a, &mut First).unwrap();
                        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                    }
                }
            }
            4788 => {
                let s = place(&mut g, &c.def, A, BF);
                put(&mut g, "Lantern of Insight");
                for _ in 0..4 {
                    place(&mut g, &named("Sol Ring"), A, Zone::Library);
                }
                struct Reveal(bool);
                impl DecisionMaker for Reveal {
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        self.0 && c.can_accept
                    }
                    fn decide_objects(
                        &mut self,
                        _: &GameState,
                        _: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        vec![]
                    }
                }
                stage(&mut g, s, false, 0, vec![]);
                resolve_stack_entry_with(&mut g, &mut Reveal(alt))
                    .unwrap()
                    .expect_complete();
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(alt));
                assert_eq!(
                    g.counter_count(s, CounterType::PlusOnePlusOne),
                    if alt { 0 } else { 2 }
                );
            }
            4803 => {
                let x = place(&mut g, &named("Grizzly Bears"), A, Zone::Graveyard);
                let y = place(&mut g, &named("Hill Giant"), A, Zone::Graveyard);
                let id = place(&mut g, &c.def, A, Zone::Stack);
                let mut paid = ironsmith::OptionalCostsPaid::from_costs(&c.def.optional_costs);
                paid.pay(0);
                g.object_mut(id).unwrap().optional_costs_paid = paid.clone();
                g.push_to_stack(
                    StackEntry::new(id, A)
                        .with_optional_costs_paid(paid)
                        .with_targets(vec![Target::Object(x), Target::Object(y)]),
                );
                dm.limit = Some(usize::from(alt));
                choose(&mut g, &mut dm);
                assert_eq!(g.battlefield.len(), usize::from(alt));
                assert_eq!(g.player(A).unwrap().hand.len(), 2 - usize::from(alt));
            }
            4807 | 4808 | 4810 => {
                let s = place(&mut g, &c.def, A, BF);
                let d = match c.id {
                    4807 => {
                        put(&mut g, "Heartless Summoning");
                        named("Mulldrifter")
                    }
                    4808 => named(if alt {
                        "Elvish Visionary"
                    } else {
                        "Arcbound Worker"
                    }),
                    _ => {
                        let ds = subject(
                            &json!({"route":"delver-of-secrets-insectile-aberration","faces":["Delver of Secrets","Insectile Aberration"]}),
                        );
                        for d in &ds {
                            g.register_linked_face_definition(d);
                        }
                        ds[0].clone()
                    }
                };
                let x = place(&mut g, &d, A, Zone::Graveyard);
                let k = g.object(x).unwrap().stable_id;
                fund(
                    &mut g,
                    match c.id {
                        4807 => {
                            if alt {
                                "4u"
                            } else {
                                "2u"
                            }
                        }
                        4808 => {
                            if alt {
                                "1g"
                            } else {
                                "1"
                            }
                        }
                        _ => "u",
                    },
                );
                if c.id == 4807 && !alt {
                    assert!(activate_action(&g, s).is_none());
                    continue;
                }
                let a = activate_action(&g, s).unwrap();
                act(&mut g, A, a, &mut Aim(x)).unwrap();
                assert!(g.exile.contains(&g.find_object_by_stable_id(k).unwrap()));
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                solve(&mut g);
                let z = tokens(&g)[0];
                if c.id == 4810 {
                    assert_eq!(g.current_name(z).as_deref(), Some("Delver of Secrets"));
                    // The original ruling predates CR 707.8a. The token
                    // copies both faces, initially showing the front one.
                    direct(&mut g, z, Effect::transform(ChooseSpec::Source));
                    assert_eq!(g.current_name(z).as_deref(), Some("Insectile Aberration"));
                } else if c.id == 4808 {
                    if alt {
                        triggers(&mut g, z, 1);
                    } else {
                        assert_eq!(g.counter_count(z, CounterType::PlusOnePlusOne), 1);
                    }
                } else {
                    assert_eq!(g.current_name(z).as_deref(), Some("Mulldrifter"));
                }
            }
            _ => unreachable!(),
        }
    }
}
fn combat(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let s = place(&mut g, &c.def, A, BF);
        if c.id == 4514 {
            let x = put(&mut g, "Typhoid Rats");
            let ev = ironsmith::TriggerEvent::new_with_provenance(
                ironsmith::events::DamageEvent::with_cause(
                    x,
                    ironsmith::events::DamageTarget::Player(B),
                    1,
                    true,
                    ironsmith::events::EventCause::combat_damage(x),
                ),
                Default::default(),
            );
            let mut q = TriggerQueue::new();
            for t in ironsmith::check_triggers(&g, &ev) {
                q.add(t);
            }
            assert_eq!(q.entries.len(), 1);
            if alt {
                g.mark_damage(x, 1);
            }
            sba(&mut g);
            stack(&mut g, q);
            solve(&mut g);
            assert_eq!(g.battlefield.contains(&x), !alt);
            if !alt {
                stats(&g, x, 2, 2);
            }
            continue;
        }
        let mut target = AttackTarget::Player(B);
        let mut aim = None;
        let mut doomed = vec![];
        let x = match c.id {
            4697 | 4698 => {
                let d = CardDefinitionBuilder::new(CardId::new(), "Scion")
                    .card_types(vec![Creature])
                    .subtypes(vec![Subtype::Eldrazi, Subtype::Scion])
                    .power_toughness(PowerToughness::fixed(2, 2))
                    .build();
                let x = place(&mut g, &d, A, BF);
                activate(&mut g, s, 0, None);
                if c.id == 4698 {
                    let pw = place(&mut g, &named("Jace Beleren"), B, BF);
                    g.add_counters(pw, CounterType::Loyalty, 3).unwrap();
                    target = AttackTarget::Planeswalker(pw);
                    doomed.push(pw);
                } else {
                    doomed.push(test(&mut g, B, Creature));
                }
                x
            }
            5005 | 5047 => {
                let v = if c.id == 5047 {
                    put(&mut g, "Sky Skiff")
                } else {
                    s
                };
                let pilot = if c.id == 5047 {
                    s
                } else {
                    put(&mut g, "Hill Giant")
                };
                let a = activate_action(&g, v).unwrap();
                act(&mut g, A, a, &mut Aim(pilot)).unwrap();
                solve(&mut g);
                assert!(g.current_is_creature(v));
                if c.id == 5005 {
                    let y = place(&mut g, &named("Llanowar Elves"), B, BF);
                    aim = Some(y);
                    doomed.push(y);
                } else if alt {
                    fund(&mut g, "1rg");
                }
                v
            }
            5028 => {
                aim = Some(put(&mut g, "Hill Giant"));
                s
            }
            5081 => {
                for _ in 0..2 {
                    doomed.push(test(&mut g, B, Creature));
                }
                s
            }
            _ => unreachable!(),
        };
        g.remove_summoning_sickness(x);
        g.mark_combat_phase_started();
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        let mut co = CombatState::default();
        let mut q = TriggerQueue::new();
        ironsmith::apply_attacker_declarations(
            &mut g,
            &mut co,
            &mut q,
            &[AttackerDeclaration {
                creature: x,
                target,
            }],
        )
        .unwrap();
        g.combat = Some(co);
        assert!(!q.entries.is_empty());
        if let Some(t) = aim {
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Aim(t)).unwrap();
        } else {
            stack(&mut g, q);
        }
        choose(
            &mut g,
            &mut Pick {
                last: alt && c.id != 5047,
                ..Default::default()
            },
        );
        sba(&mut g);
        assert_eq!(g.turn.step, Some(Step::DeclareAttackers));
        for v in doomed {
            assert!(!g.battlefield.contains(&v));
        }
        if c.id == 4698 {
            let co = g.combat.clone().unwrap();
            assert!(ironsmith::combat_state::is_attacking(&co, x));
            let _ = ironsmith::game_loop::execute_combat_damage_step(&mut g, &co, false);
            assert_eq!(g.player(B).unwrap().life, 20);
        }
        if c.id == 5028 {
            let y = aim.unwrap();
            let pair = |v| {
                (
                    g.object_has_ability(v, &StaticAbility::first_strike()),
                    g.object_has_ability(v, &StaticAbility::lifelink()),
                )
            };
            assert_eq!(pair(s), pair(y));
            assert_ne!(pair(s).0, pair(s).1);
        }
        if c.id == 5047 {
            assert_eq!(
                g.turn_store.additional_phases,
                if alt { vec![Phase::Combat] } else { vec![] }
            );
        }
        if c.id == 5081 {
            assert_eq!(g.exile.len(), 2);
        }
    }
}
fn last(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let mut dm = Pick::default();
        match c.id {
            4850 => {
                let x = place(&mut g, &c.def, A, BF);
                assert!(
                    g.current_has_subtype(x, Subtype::Swamp)
                        && g.current_has_subtype(x, Subtype::Mountain)
                );
                if alt {
                    spell_named(&mut g, "Spreading Seas", vec![Target::Object(x)]);
                    assert!(g.current_has_subtype(x, Subtype::Island));
                    assert!(
                        !g.current_has_subtype(x, Subtype::Mountain)
                            && !g.current_has_subtype(x, Subtype::Swamp)
                    );
                } else {
                    put(&mut g, "Conversion");
                    g.refresh_continuous_state().unwrap();
                    assert!(g.current_has_subtype(x, Subtype::Plains));
                    assert!(
                        !g.current_has_subtype(x, Subtype::Mountain)
                            && !g.current_has_subtype(x, Subtype::Swamp)
                    );
                }
            }
            4889 => {
                let x = place(&mut g, &c.def, A, BF);
                fill(&mut g, A, Zone::Library, 2);
                fund(&mut g, "w");
                let a = activate_action(&g, x).unwrap();
                let y = if alt {
                    Some(put(&mut g, "Grizzly Bears"))
                } else {
                    None
                };
                if let Some(v) = y {
                    act(&mut g, A, a, &mut Aim(v)).unwrap();
                } else {
                    act(&mut g, A, a, &mut First).unwrap();
                    assert!(g.stack.last().unwrap().targets.is_empty());
                }
                solve(&mut g);
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
                if let Some(v) = y {
                    stats(&g, v, 3, 3);
                }
            }
            4924 => {
                let s = place(&mut g, &c.def, A, BF);
                fill(&mut g, B, Zone::Hand, 4);
                stage(&mut g, s, true, 0, vec![Target::Player(B)]);
                if alt {
                    put(&mut g, "Hada Freeblade");
                }
                choose(&mut g, &mut dm);
                assert_eq!(g.player(B).unwrap().hand.len(), 3);
                assert!(
                    dm.sizes.iter().any(|&(player, min, max)| player == B
                        && min == max
                        && max == if alt { 2 } else { 1 })
                        || dm.seen.contains(&if alt { 2 } else { 1 }),
                    "choices {:?}, constraints {:?}",
                    dm.seen,
                    dm.sizes
                );
            }
            4931 => {
                for d in &c.faces {
                    g.register_linked_face_definition(d);
                }
                let x = place(&mut g, &c.def, A, BF);
                activate(&mut g, x, 1, None);
                assert!(g.current_has_card_type(x, Artifact));
                assert_eq!(g.current_colors(x), Some(ColorSet::COLORLESS));
                // Balamb Garden is a colorless exception. A printed color indicator on a different back face sets the color directly.
                let ds = subject(
                    &json!({"route":"delver-of-secrets-insectile-aberration","faces":["Delver of Secrets","Insectile Aberration"]}),
                );
                for d in &ds {
                    g.register_linked_face_definition(d);
                }
                let y = place(&mut g, &ds[0], A, BF);
                assert!(g.transform_permanent(y).unwrap());
                assert_eq!(g.current_colors(y), Some(ColorSet::BLUE));
            }
            4937 | 4938 => {
                let land = put(&mut g, "Island");
                let tree = put(&mut g, "Dryad Arbor");
                place(&mut g, &named("Forest"), B, BF);
                let b = test(&mut g, B, Creature);
                fill(&mut g, A, Zone::Hand, 3);
                fill(&mut g, B, Zone::Hand, 1);
                spell(&mut g, c, vec![]);
                let keep = if alt { land } else { tree };
                resolve_stack_entry_with(&mut g, &mut Aim(keep))
                    .unwrap()
                    .expect_complete();
                assert!(g.battlefield.contains(&keep));
                assert_eq!(g.battlefield.contains(&b), !alt);
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
            }
            4939 => {
                fill(&mut g, A, Zone::Library, 6);
                fill(&mut g, B, Zone::Hand, 2);
                spell(&mut g, c, vec![Target::Player(B)]);
                fill(&mut g, if alt { A } else { B }, Zone::Hand, 1);
                solve(&mut g);
                assert_eq!(g.player(A).unwrap().hand.len(), if alt { 2 } else { 3 });
            }
            4942 => {
                let x = place(&mut g, &c.def, A, BF);
                let s = put(&mut g, "Sol Ring");
                direct(
                    &mut g,
                    s,
                    Effect::destroy(ChooseSpec::All(ObjectFilter::creature().named(if alt {
                        "E. Honda, Sumo Champion"
                    } else {
                        "Giant Spider"
                    }))),
                );
                assert_eq!(g.battlefield.contains(&x), !alt);
            }
            5000 => {
                let s = place(&mut g, &c.def, A, BF);
                if alt {
                    g.turn.active_player = B;
                }
                at(&mut g, Step::End);
                assert_eq!(g.stack.len(), 1);
                solve(&mut g);
                assert!(!g.battlefield.contains(&s));
            }
            5058 => {
                let s = place(&mut g, &c.def, A, BF);
                stage(&mut g, s, false, 0, vec![Target::Player(A)]);
                solve(&mut g);
                g.force_next_die_roll(3);
                g.force_next_die_roll(6);
                struct Roll(bool, bool);
                impl DecisionMaker for Roll {
                    fn decide_options(
                        &mut self,
                        g: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        let opts: Vec<_> = c.options.iter().filter(|o| o.legal).collect();
                        if opts.len() == 2 {
                            self.1 = true;
                            let text = format!(
                                "{:?}",
                                opts.iter().map(|o| &o.description).collect::<Vec<_>>()
                            );
                            assert!(text.contains('3') && text.contains('6'));
                            vec![opts[usize::from(self.0)].index]
                        } else {
                            First.decide_options(g, c)
                        }
                    }
                }
                let mut pick = Roll(alt, false);
                let out = ironsmith::effects::execute_effect(
                    &mut g,
                    &Effect::roll_die(6, PlayerFilter::You),
                    &mut EffectContext::new(s, A, &mut pick),
                )
                .unwrap();
                let ev = out
                    .events
                    .iter()
                    .find_map(|e| e.downcast::<ironsmith::events::other::DieRolledEvent>())
                    .unwrap();
                assert!(pick.1);
                assert_eq!(ev.result, if alt { 3 } else { 6 });
                assert_eq!(g.turn_store.turn_history.completed_die_roll_count(A), 1);
            }
            5071 => {
                let s = place(&mut g, &c.def, A, BF);
                for _ in 0..3 {
                    place(&mut g, &named("Opt"), B, Zone::Hand);
                }
                stage(&mut g, s, true, 0, vec![]);
                dm.limit = Some(if alt { 2 } else { 1 });
                dm.last = alt;
                resolve_stack_entry_with(&mut g, &mut dm)
                    .unwrap_or_else(|e| {
                        panic!(
                            "discard two={alt}, choices {:?}, sizes {:?}: {e:?}",
                            dm.seen, dm.sizes
                        )
                    })
                    .expect_complete();
                assert_eq!(
                    g.player(B).unwrap().graveyard.len(),
                    if alt { 2 } else { 1 }
                );
            }
            5082 => {
                let s = place(&mut g, &c.def, A, BF);
                let mut gone = vec![];
                for p in [A, B] {
                    for t in [Artifact, Enchantment] {
                        gone.push(test(&mut g, p, t));
                    }
                }
                let y = test(&mut g, B, Creature);
                stage(&mut g, s, true, 0, vec![]);
                solve(&mut g);
                assert!(gone.iter().all(|v| !g.battlefield.contains(v)));
                assert!(g.battlefield.contains(&y));
                assert_eq!(g.counter_count(s, CounterType::PlusOnePlusOne), 4);
            }
            5084 => {
                let s = place(&mut g, &c.def, A, BF);
                assert!(g.set_face_down(s));
                let y = test(&mut g, B, Creature);
                fund(&mut g, if alt { "2bb" } else { "bb" });
                dm.number = if alt { 2 } else { 0 };
                perform(
                    SpecialAction::TurnFaceUp {
                        permanent_id: s,
                        method: TurnFaceUpMethod::TurnFaceUpAbility,
                    },
                    &mut g,
                    A,
                    &mut dm,
                )
                .unwrap();
                triggers(&mut g, s, 1);
                solve(&mut g);
                let n = if alt { 2 } else { 0 };
                stats(&g, y, 3 - n, 6 - n);
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "air" => air(c),
        "combat" => combat(c),
        "first" => first(c),
        "second" => second(c),
        "last" => last(c),
        _ => unreachable!(),
    }
}
