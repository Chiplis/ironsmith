//! Romana II through Runner’s Bane.
use super::myriad::{act, fund};
use super::*;
use CounterType::PlusOnePlusOne as Plus;
use Target::{Object as O, Player as P};
use Zone::{Battlefield as BF, Exile, Graveyard as GY, Hand, Library, Stack};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, ChooseSpec, CombatState, DecisionMaker, Effect,
    LegalAction, StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
    apply_attacker_declarations,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::{BlockerDeclaration, SelectFirstDecisionMaker as First},
    decisions::context::{
        BooleanContext, NumberContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        apply_multiplayer_blocker_declarations, check_and_apply_sbas,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget::Object,
};
#[derive(Default)]
struct Plan {
    pick: Vec<ObjectId>,
    ts: Vec<Target>,
    m: Vec<usize>,
    seats: Vec<(PlayerId, usize)>,
    opts: Vec<PlayerId>,
    no: bool,
    last: bool,
    zero: bool,
    choices: Vec<(PlayerId, usize)>,
}
impl DecisionMaker for Plan {
    fn decide_distribute(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::DistributeContext,
    ) -> Vec<(Target, u32)> {
        assert_eq!(c.total, 3);
        assert_eq!(self.ts.len(), 2);
        let n = 1 + self.last as u32;
        vec![(self.ts[0], n), (self.ts[1], 3 - n)]
    }
    fn decide_order(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::OrderContext,
    ) -> Vec<ObjectId> {
        let mut order = c.items.iter().map(|i| i.0).collect::<Vec<_>>();
        self.opts.push(c.player);
        if self.last {
            order.reverse();
        }
        order
    }
    fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
        self.choices.push((c.player, g.battlefield.len()));
        !self.no && c.can_accept
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        if self.zero {
            c.min
        } else {
            2.clamp(c.min, c.max)
        }
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.seats.push((c.player, g.battlefield.len()));
        assert!(self.seats.len() < 24);
        let mut ids: Vec<_> = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect();
        if !self.pick.is_empty() {
            ids.retain(|x| self.pick.contains(x));
        }
        ids.truncate(if self.no {
            c.min
        } else {
            c.max.unwrap_or(ids.len())
        });
        ids
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        self.opts.push(c.player);
        if c.description.to_lowercase().contains("choose mode") {
            return self.m.clone();
        }
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.description.eq_ignore_ascii_case("Bear"))
        {
            return vec![o.index];
        }
        if c.description.to_lowercase().contains("kicker")
            || c.description.to_lowercase().contains("optional cost")
        {
            return vec![0];
        }
        if self.last && c.max == 1 {
            if let Some(o) = c.options.iter().rev().find(|x| x.legal) {
                return vec![o.index];
            }
        }
        First.decide_options(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.no && self.ts.is_empty() && c.requirements.iter().all(|r| r.min_targets == 0) {
            return vec![];
        }
        if self.ts.is_empty() {
            return First.decide_targets(g, c);
        }
        for t in &self.ts {
            assert!(c.requirements.iter().any(|r| r.legal_targets.contains(t)));
        }
        self.ts.clone()
    }
}
fn pop(g: &mut GameState, d: &mut Plan) {
    resolve_stack_entry_with(g, d).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn resolve(g: &mut GameState) {
    pop(g, &mut Plan::default());
}
fn stack(g: &mut GameState, q: &mut TriggerQueue, d: &mut Plan) -> usize {
    let n = q.entries.len();
    put_triggers_on_stack_with_dm(g, q, d).unwrap();
    n
}
fn drain(g: &mut GameState, d: &mut Plan) -> usize {
    let mut q = TriggerQueue::new();
    check_and_apply_sbas(g, &mut q).unwrap();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    stack(g, &mut q, d)
}
fn place(g: &mut GameState, n: &str, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(&real(n), p, z)
}
fn put(g: &mut GameState, c: &Case) -> ObjectId {
    g.create_object_from_definition(&c.def, A, BF)
}
fn spell(g: &mut GameState, c: &Case, ts: Vec<Target>) -> ObjectId {
    let s = g.create_object_from_definition(&c.def, A, Stack);
    g.push_to_stack(StackEntry::new(s, A).with_targets(ts));
    s
}
fn activate(g: &mut GameState, s: ObjectId, ts: Vec<Target>) {
    let (i, p) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .find_map(|(i, a)| match a.kind {
            AbilityKind::Activated(t) => Some((i, t.effects)),
            _ => None,
        })
        .unwrap();
    g.push_to_stack(
        StackEntry::ability(s, A, p)
            .with_ability_index(i)
            .with_targets(ts),
    );
}
fn action(g: &GameState, x: ObjectId) -> LegalAction {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| {
            matches!(a,LegalAction::ActivateAbility{source,..}if *source==x)
                || matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x)
        })
        .unwrap()
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ironsmith::ObjectKind::Token)
        .collect()
}
fn fill(g: &mut GameState) {
    let d = real("Forest");
    for _ in 0..10 {
        g.create_object_from_definition(&d, A, Library);
    }
}
fn effect(g: &mut GameState, s: ObjectId, p: PlayerId, e: Effect) {
    g.push_to_stack(StackEntry::ability(s, p, vec![e]));
    resolve(g);
}
fn real(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace([',','\''],"").replace(' ',"-"),"faces":[n]}))
        .remove(0)
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn attack(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    let v = ids
        .iter()
        .map(|&x| {
            g.remove_summoning_sickness(x);
            AttackerDeclaration {
                creature: x,
                target: AttackTarget::Player(B),
            }
        })
        .collect::<Vec<_>>();
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut q = TriggerQueue::new();
    let mut state = CombatState::default();
    apply_attacker_declarations(g, &mut state, &mut q, &v).unwrap();
    g.combat = Some(state);
    q
}
fn cast(g: &mut GameState, c: &Case, fee: &str, d: &mut Plan) {
    let id = g.create_object_from_definition(&c.def, A, Hand);
    fund(g, fee);
    let a = action(g, id);
    act(g, A, a, d).unwrap()
}
fn hit(g: &mut GameState, x: ObjectId, p: PlayerId, to: PlayerId) {
    effect(
        g,
        x,
        p,
        Effect::deal_damage(2, ChooseSpec::SpecificPlayer(to)),
    )
}
fn combat(g: &mut GameState, d: &mut Plan) {
    let mut co = g.combat.clone().unwrap();
    co.block_declaration_complete = true;
    g.combat = Some(co.clone());
    g.turn.step = Some(Step::CombatDamage);
    let events = ironsmith::execute_combat_damage_step_with_dm(g, &co, false, d);
    let mut q = TriggerQueue::new();
    ironsmith::queue_combat_damage_triggers(g, &events, &mut q);
    stack(g, &mut q, d);
}
fn block(g: &mut GameState, x: ObjectId, y: Option<ObjectId>) {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut co = g.combat.take().unwrap();
    let bs = y
        .into_iter()
        .map(|blocker| BlockerDeclaration {
            blocker,
            blocking: x,
        })
        .collect::<Vec<_>>();
    apply_multiplayer_blocker_declarations(g, &mut co, &mut TriggerQueue::new(), &bs).unwrap();
    g.combat = Some(co)
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn count(g: &GameState, x: ObjectId) -> usize {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
        .count()
}
fn run_all(g: &mut GameState, d: &mut Plan) {
    for _ in 0..12 {
        drain(g, d);
        if g.stack.is_empty() {
            return;
        }
        pop(g, d);
    }
    panic!("remaining stack")
}
fn entry(g: &mut GameState, c: &Case) -> ObjectId {
    let x = g.create_object_from_definition(&c.def, A, Hand);
    g.move_object_by_effect(x, BF).unwrap()
}
fn activated(g: &mut GameState, x: ObjectId, index: usize, ts: Vec<Target>) {
    let (i, p) = g
        .current_abilities(x)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(t) => Some((i, t.effects)),
            _ => None,
        })
        .nth(index)
        .unwrap();
    g.push_to_stack(
        StackEntry::ability(x, A, p)
            .with_ability_index(i)
            .with_targets(ts),
    );
}
fn cast_named(g: &mut GameState, n: &str, price: &str, d: &mut Plan) {
    let s = place(g, n, A, Hand);
    fund(g, price);
    let a = action(g, s);
    act(g, A, a, d).unwrap();
}
const C: PlayerId = PlayerId(2);
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g.turn.turn_number = 2;
    g.turn.step = None;
    g
}
fn legal(g: &GameState, x: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .any(|a| {
            matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x)
                || matches!(a,LegalAction::PlayLand{land_id}if *land_id==x)
        })
}
fn stage(g: &mut GameState, n: &str) {
    let s = place(g, n, A, Stack);
    g.push_to_stack(StackEntry::new(s, A));
    resolve(g)
}
fn attack_one(g: &mut GameState, x: ObjectId, d: &mut Plan) {
    let mut q = attack(g, &[x]);
    stack(g, &mut q, d);
}
fn turn(g: &mut GameState, s: Step) {
    g.turn.phase = s.containing_phase();
    g.turn.step = Some(s);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    stack(g, &mut q, &mut Plan::default());
}
pub(super) fn run(c: &Case) {
    for flag in [false, true] {
        let mut g = game();
        let mut d = Plan::default();
        match c.id {
            54746 => {
                let x = put(&mut g, c);
                stage(&mut g, "Raise the Alarm");
                let t = tokens(&g)[0];
                g.add_counters(t, Plus, 2).unwrap();
                if flag {
                    change(&mut g, t, Modification::AddAbility(StaticAbility::flying()));
                }
                activate(&mut g, x, vec![O(t)]);
                resolve(&mut g);
                let z = tokens(&g)[2];
                assert_eq!(g.current_power(z), Some(1));
                assert!(!g.object_has_ability(z, &StaticAbility::flying()));
                assert!(g.is_tapped(z));
                assert_eq!(g.current_power(t), Some(3));
            }
            54758 => {
                let x = put(&mut g, c);
                let m = || Modification::AddCardTypes(vec![CardType::Creature]);
                if flag {
                    change(&mut g, x, m());
                }
                cast_named(&mut g, "Sol Ring", "1", &mut d);
                assert_eq!(g.stack.len(), if flag { 1 } else { 2 });
                if !flag {
                    let mut h = g.clone();
                    resolve(&mut h);
                    assert_eq!(h.counter_count(x, CounterType::Charge), 2);
                    change(&mut g, x, m());
                    resolve(&mut g);
                }
                assert_eq!(g.counter_count(x, CounterType::Charge), 0);
            }
            54775 | 54848 | 54850 => {
                let n = if c.id == 54848 {
                    "Lonely Sandbar"
                } else {
                    "Architects of Will"
                };
                let x = place(&mut g, n, A, GY);
                let k = g.object(x).unwrap().stable_id;
                entry(&mut g, c);
                d.ts = vec![O(x)];
                run_all(&mut g, &mut d);
                let z = g.find_object_by_stable_id(k).unwrap();
                assert!(g.exile.contains(&z));
                fund(&mut g, if flag { "2ub" } else { "u" });
                assert_eq!(count(&g, z), 0);
                assert_eq!(legal(&g, z), flag || c.id == 54848);
                assert_eq!(hand(&g, A), 0);
            }
            54780 => {
                let s = put(&mut g, c);
                g.tap(s);
                if flag {
                    cast_named(&mut g, "Isamaru, Hound of Konda", "w", &mut d);
                } else {
                    let land_id = place(&mut g, "Pendelhaven", A, Hand);
                    act(&mut g, A, LegalAction::PlayLand { land_id }, &mut d).unwrap();
                }
                run_all(&mut g, &mut d);
                assert_eq!(g.is_tapped(s), !flag)
            }
            54803 => {
                let x = creature(&mut g, "Witness", 3, 3);
                let id = g.create_object_from_definition(&c.def, A, Hand);
                fund(&mut g, "u");
                if legal(&g, id) {
                    let mut h = g.clone();
                    let a = action(&h, id);
                    d.ts = vec![O(x), O(x)];
                    let result = act(&mut h, A, a, &mut d);
                    assert!(
                        h.stack.is_empty(),
                        "cast with same creature twice: {result:?}"
                    );
                }
                let y = creature(&mut g, "Other", 3, 3);
                d.ts = if flag {
                    vec![O(x), O(y)]
                } else {
                    vec![O(y), O(x)]
                };
                let a = action(&g, id);
                act(&mut g, A, a, &mut d).unwrap();
                assert_eq!(g.stack[0].targets, d.ts);
                resolve(&mut g);
                assert_eq!(g.current_power(x), Some(if flag { 3 } else { 1 }));
            }
            54804 => {
                let s = put(&mut g, c);
                let x = place(&mut g, "Isamaru, Hound of Konda", B, BF);
                g.set_as_commander(x, B);
                let k = g.object(x).unwrap().stable_id;
                activate(&mut g, s, vec![O(x)]);
                resolve(&mut g);
                assert_eq!(g.exile.len(), 1);
                d.no = !flag;
                ironsmith::game_loop::check_and_apply_sbas_with(
                    &mut g,
                    &mut TriggerQueue::new(),
                    &mut d,
                )
                .unwrap();
                turn(&mut g, Step::End);
                run_all(&mut g, &mut d);
                let y = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(
                    g.object(y).unwrap().zone,
                    if flag { Zone::Command } else { BF }
                )
            }
            54833 | 54835 => {
                g = three();
                if c.id == 54835 {
                    for p in [B, C] {
                        for _ in 0..4 {
                            place(&mut g, "Sol Ring", p, BF);
                        }
                    }
                    let order = if flag { [B, C, B] } else { [C, B, B] };
                    d.m = vec![3; 3];
                    d.ts = order.map(P).to_vec();
                    cast(&mut g, c, "6gg", &mut d);
                    pop(&mut g, &mut d);
                    assert_eq!(d.seats.iter().map(|r| r.0).collect::<Vec<_>>(), order);
                } else {
                    let x = creature(&mut g, "Witness", 2, 2);
                    let y = creature(&mut g, "Other", 2, 2);
                    d.m = vec![0, 2, 2];
                    d.ts = vec![O(if flag { x } else { y }), P(A), P(B)];
                    cast(&mut g, c, "6gg", &mut d);
                    let t = g.stack[0].target_id();
                    let s = place(&mut g, "Twincast", A, Stack);
                    g.push_to_stack(StackEntry::new(s, A).with_targets(vec![O(t)]));
                    d.no = true;
                    d.m.clear();
                    d.ts.clear();
                    pop(&mut g, &mut d);
                    assert_eq!(g.stack.len(), 2);
                    assert_eq!(g.stack[1].chosen_modes, g.stack[0].chosen_modes);
                    assert_eq!(g.stack[1].targets, g.stack[0].targets);
                }
            }
            54845 => {
                put(&mut g, c);
                fill(&mut g);
                if flag {
                    cast_named(&mut g, "Opt", "u", &mut d);
                    resolve(&mut g);
                }
                turn(&mut g, Step::BeginCombat);
                assert_eq!(g.stack.len(), flag as usize);
                cast_named(&mut g, "Think Twice", "1u", &mut d);
                run_all(&mut g, &mut d);
                assert_eq!(tokens(&g).len(), flag as usize);
                if flag {
                    assert_eq!(g.current_power(tokens(&g)[0]), Some(2));
                }
            }
            54854 => {
                g = three();
                struct Island;
                impl DecisionMaker for Island {
                    fn decide_options(
                        &mut self,
                        _: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        vec![
                            c.options
                                .iter()
                                .find(|o| {
                                    o.legal && o.description.to_lowercase().contains("island")
                                })
                                .unwrap()
                                .index,
                        ]
                    }
                }
                let id = g.create_object_from_definition(&c.def, A, Hand);
                let k = g.object(id).unwrap().stable_id;
                assert!(
                    !g.move_object_with_etb_processing_with_dm(id, BF, &mut Island)
                        .unwrap()
                        .pending
                );
                let s = g.find_object_by_stable_id(k).unwrap();
                for p in [A, B, C] {
                    let x = place(&mut g, if flag { "Island" } else { "Forest" }, p, BF);
                    effect(&mut g, s, A, Effect::tap(ChooseSpec::SpecificObject(x)));
                    assert!(g.is_tapped(x));
                    run_all(&mut g, &mut d);
                    let count = if p == A {
                        0
                    } else if p == B {
                        1
                    } else {
                        2
                    };
                    assert_eq!(life(&g, A), 20 + count * flag as i32, "controller {p:?}");
                }
            }
            54855 => {
                let x = place(
                    &mut g,
                    if flag { "Llanowar Elves" } else { "Forest" },
                    A,
                    GY,
                );
                let k = g.object(x).unwrap().stable_id;
                for _ in 0..4 {
                    place(&mut g, "Opt", A, Library);
                }
                spell(&mut g, c, vec![]);
                d.no = true;
                pop(&mut g, &mut d);
                assert_eq!(
                    g.object(g.find_object_by_stable_id(k).unwrap())
                        .unwrap()
                        .zone,
                    Hand
                );
                assert_eq!(g.objects_in_zone(Library).len(), 1);
            }
            54863 => {
                g = three();
                g.turn.active_player = if flag { C } else { A };
                for p in [B, C] {
                    for _ in 0..3 {
                        place(&mut g, "Forest", p, Library);
                    }
                }
                entry(&mut g, c);
                run_all(&mut g, &mut d);
                let first = if flag { C } else { B };
                let second = if flag { B } else { C };
                assert!(d.choices.contains(&(first, 1)));
                assert!(
                    d.choices.contains(&(second, 4)),
                    "active={:?}, choices={:?}, searches={:?}, battlefield={}",
                    g.turn.active_player,
                    d.choices,
                    d.seats,
                    g.battlefield.len()
                );
                assert_eq!(g.battlefield.len(), 7);
                assert_eq!(
                    g.battlefield
                        .iter()
                        .filter(|&&x| g.current_controller(x) == Some(A))
                        .count(),
                    3
                )
            }
            54905 => {
                let x = put(&mut g, c);
                let y = creature(&mut g, "Attacker", 2, 2);
                attack_one(&mut g, y, &mut d);
                turn(&mut g, Step::EndCombat);
                run_all(&mut g, &mut d);
                let t = tokens(&g)[0];
                assert!(g.current_has_subtype(t, Subtype::Junk));
                if flag {
                    effect(&mut g, t, A, Effect::sacrifice_source());
                } else {
                    g.move_object_by_effect(t, GY).unwrap();
                }
                run_all(&mut g, &mut d);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), flag as u32);
                assert!(g.battlefield.contains(&x))
            }
            54928 => {
                put(&mut g, c);
                let x = creature(&mut g, "Attacker", 2, 2);
                let y = place(&mut g, "Grizzly Bears", B, BF);
                attack(&mut g, &[x]);
                block(&mut g, x, Some(y));
                if flag {
                    assert!(g.set_face_down(x));
                    g.refresh_continuous_state().unwrap();
                    assert!(g.object_has_ability(x, &StaticAbility::menace()));
                }
                combat(&mut g, &mut d);
                assert_eq!(g.damage_on(y), 2);
                assert_eq!(life(&g, B), 20);
            }
            54937 | 54938 => {
                put(&mut g, c);
                stage(&mut g, "Raise the Alarm");
                let ids = tokens(&g);
                let t = ids[flag as usize];
                d.ts = vec![O(t)];
                assert_eq!(drain(&mut g, &mut d), 2);
                assert!(g.stack.iter().all(|e| e.targets == d.ts));
                resolve(&mut g);
                resolve(&mut g);
                assert_eq!(g.counter_count(t, Plus), 2);
            }
            54944 => {
                let x = g.create_object_from_definition(&c.def, A, GY);
                for _ in 0..3 + flag as usize {
                    place(&mut g, "Forest", A, Library);
                }
                fund(&mut g, "2bg");
                assert_eq!(count(&g, x), flag as usize)
            }
            54951 => {
                let x = place(&mut g, "Grizzly Bears", A, GY);
                if flag {
                    place(&mut g, "Opt", B, GY);
                }
                entry(&mut g, c);
                drain(&mut g, &mut d);
                assert_eq!(g.stack[0].targets, vec![O(x)]);
                resolve(&mut g);
                assert_eq!(life(&g, A), 22);
                assert_eq!(g.exile.len(), 1)
            }
            54952 => {
                let x = put(&mut g, c);
                fill(&mut g);
                attack(&mut g, &[x]);
                combat(&mut g, &mut d);
                drain(&mut g, &mut d);
                assert!(g.battlefield.contains(&x));
                assert!(g.exile.is_empty());
                d.no = !flag;
                pop(&mut g, &mut d);
                assert_eq!(g.battlefield.contains(&x), !flag);
                assert_eq!(g.exile.len(), flag as usize);
                assert!(g.stack.is_empty());
            }
            55012 | 55022 => {
                let x = put(&mut g, c);
                g.add_counters(x, CounterType::Loyalty, 8).unwrap();
                activated(&mut g, x, 2, vec![P(A)]);
                resolve(&mut g);
                if c.id == 55012 {
                    let s = place(&mut g, "Mogg Mob", A, BF);
                    d.ts = vec![P(A), P(B)];
                    d.last = flag;
                    let a = action(&g, s);
                    act(&mut g, A, a, &mut d).unwrap();
                    assert_eq!(g.stack.len(), 2);
                    d.no = true;
                    d.ts.clear();
                    pop(&mut g, &mut d);
                    assert_eq!(g.stack.len(), 2);
                    assert_eq!(
                        g.stack[1].target_distributions[0].allocations,
                        g.stack[0].target_distributions[0].allocations
                    );
                    resolve(&mut g);
                    resolve(&mut g);
                    assert_eq!(life(&g, A), 18 - 2 * flag as i32);
                } else {
                    let s = place(&mut g, "Brion Stoutarm", A, BF);
                    g.remove_summoning_sickness(s);
                    let n = if flag { 4 } else { 2 };
                    let y = creature(&mut g, "Victim", n, n);
                    d.pick = vec![y];
                    d.ts = vec![P(B)];
                    fund(&mut g, "r");
                    let a = action(&g, s);
                    act(&mut g, A, a, &mut d).unwrap();
                    assert!(!g.battlefield.contains(&y));
                    assert_eq!(g.stack.len(), 2);
                    d.no = true;
                    d.ts.clear();
                    run_all(&mut g, &mut d);
                    assert_eq!(life(&g, B), 20 - 2 * n);
                    assert!(g.battlefield.contains(&s));
                }
            }
            55026 => {
                let x = g.create_object_from_definition(&c.def, A, Zone::Command);
                if flag {
                    g.set_as_commander(x, A);
                }
                fund(&mut g, "4rr");
                assert_eq!(g.is_commander_game(), flag);
                assert_eq!(
                    ironsmith::decision::compute_commander_actions(&g, A)
                        .unwrap()
                        .iter()
                        .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x)),
                    flag
                )
            }
            55038 => {
                let x = put(&mut g, c);
                let y = place(&mut g, "Grizzly Bears", B, BF);
                let z = creature(&mut g, "Attacker", 2, 2);
                g.add_counters(x, CounterType::Loyalty, 4).unwrap();
                activated(&mut g, x, 1, vec![O(y)]);
                if flag {
                    let s = place(&mut g, "Healing Salve", B, Stack);
                    g.push_to_stack(
                        StackEntry::new(s, B)
                            .with_targets(vec![O(y)])
                            .with_chosen_modes(Some(vec![1])),
                    );
                    resolve(&mut g);
                }
                resolve(&mut g);
                assert_eq!(g.damage_on(y), (!flag) as u32);
                attack(&mut g, &[z]);
                g.turn.step = Some(Step::DeclareBlockers);
                let mut co = g.combat.clone().unwrap();
                assert!(
                    ironsmith::combat_state::declare_blockers(&g, &mut co, vec![(y, z)]).is_err()
                );
            }
            55041 => {
                let x = put(&mut g, c);
                g.add_counters(x, CounterType::Loyalty, 4).unwrap();
                activated(&mut g, x, 1, vec![]);
                resolve(&mut g);
                fill(&mut g);
                cast_named(&mut g, "Opt", "u", &mut d);
                fund(&mut g, if flag { "4" } else { "2" });
                pop(&mut g, &mut d);
                assert_eq!(g.stack.len(), 2);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 2 * flag as u32);
                run_all(&mut g, &mut d);
                assert_eq!(hand(&g, A), 2);
            }
            55047 | 55048 => {
                let x = put(&mut g, c);
                let y = place(&mut g, "Hill Giant", B, BF);
                activate(&mut g, x, vec![]);
                if flag {
                    hit(&mut g, y, B, A);
                }
                resolve(&mut g);
                if !flag {
                    hit(&mut g, y, B, A);
                }
                let s = place(&mut g, "Hill Giant", A, Hand);
                fund(&mut g, "1r");
                assert_eq!(legal(&g, s), flag);
                if !flag {
                    fund(&mut g, "2");
                }
                let a = action(&g, s);
                act(&mut g, A, a, &mut d).unwrap();
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                assert_eq!(
                    ironsmith::UnifiedObjectSnapshot::from_object(
                        g.object(g.stack[0].object_id).unwrap(),
                        &g
                    )
                    .mana_value(),
                    4
                )
            }
            55050..=55052 => {
                let choices = match c.id {
                    55050 => ["Ornithopter", "Memnite", "Steel Overseer"],
                    55051 => ["Mox Amber", "Pendelhaven", "Isamaru, Hound of Konda"],
                    _ => ["Ornithopter", "Nyxborn Shieldmate", "Grizzly Bears"],
                };
                for i in 0..3 {
                    place(&mut g, choices[(i + flag as usize) % 3], A, Library);
                }
                let x = entry(&mut g, c);
                run_all(&mut g, &mut d);
                assert_eq!(hand(&g, A), 1);
                assert_eq!(g.counter_count(x, Plus), if c.id == 55051 { 0 } else { 2 })
            }
            55053 => {
                let x = put(&mut g, c);
                for _ in 0..5 {
                    place(&mut g, if flag { "Forest" } else { "Opt" }, A, Library);
                }
                effect(&mut g, x, A, Effect::draw(2));
                assert_eq!(hand(&g, A), 2);
                assert_eq!(drain(&mut g, &mut d), flag as usize);
                if flag {
                    resolve(&mut g);
                    assert_eq!(hand(&g, A), 3);
                }
            }
            55078 => {
                let x = put(&mut g, c);
                let y = creature(&mut g, "Other", 5, 5);
                attack_one(&mut g, x, &mut d);
                g.move_object_by_effect(y, GY).unwrap();
                if flag {
                    g.add_counters(x, Plus, 2).unwrap();
                }
                resolve(&mut g);
                assert_eq!(g.current_power(x), Some(4 * flag as i32))
            }
            55091 => {
                let x = place(&mut g, "Forest", A, BF);
                g.set_summoning_sick(x);
                if flag {
                    g.remove_summoning_sickness(x);
                }
                let s = g.create_object_from_definition(&c.def, A, Stack);
                g.push_to_stack(StackEntry::new(s, A).with_chosen_modes(Some(vec![1])));
                resolve(&mut g);
                assert_eq!(g.current_power(x), Some(2));
                assert_eq!(ironsmith::can_attack(g.object(x).unwrap(), &g), flag);
                assert_eq!(
                    ironsmith::compute_legal_actions(&g, A).unwrap().iter().any(
                        |a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==x)
                    ),
                    flag
                );
            }
            55146 | 55147 | 55149 => {
                let x = put(&mut g, c);
                if flag && c.id == 55147 {
                    change(&mut g, x, Modification::ChangeController(B));
                }
                if flag && c.id == 55149 {
                    change(
                        &mut g,
                        x,
                        Modification::RewriteText(
                            ironsmith_core::TextChange::color(
                                ironsmith::Color::Red,
                                ironsmith::Color::Blue,
                            )
                            .unwrap(),
                        ),
                    );
                }
                let y = g.move_object_by_effect(x, GY).unwrap();
                run_all(&mut g, &mut d);
                if flag && c.id == 55146 {
                    g.move_object_by_effect(y, Exile).unwrap();
                }
                turn(&mut g, Step::End);
                run_all(&mut g, &mut d);
                assert_eq!(tokens(&g).len(), 1);
                let z = tokens(&g)[0];
                assert_eq!(
                    g.current_controller(z),
                    Some(if flag && c.id == 55147 { B } else { A })
                );
                assert_eq!(
                    g.current_colors(z),
                    Some(if flag && c.id == 55149 {
                        ironsmith::ColorSet::BLUE
                    } else {
                        ironsmith::ColorSet::RED
                    })
                );
            }
            55154 => {
                let x = put(&mut g, c);
                place(&mut g, "Forest", A, Library);
                attack_one(&mut g, x, &mut d);
                d.no = !flag;
                pop(&mut g, &mut d);
                assert_eq!(tokens(&g).len(), (!flag) as usize);
                assert_eq!(g.objects_in_zone(Library).len(), (!flag) as usize);
            }
            55162 => {
                let x = creature(&mut g, "Attacker", 2, 2);
                g.add_counters(x, Plus, 2).unwrap();
                let y = place(&mut g, "Hill Giant", B, BF);
                entry(&mut g, c);
                run_all(&mut g, &mut d);
                attack(&mut g, &[x]);
                block(&mut g, x, Some(y));
                if flag {
                    change(
                        &mut g,
                        y,
                        Modification::ModifyPowerToughness {
                            power: -2,
                            toughness: 0,
                        },
                    );
                }
                combat(&mut g, &mut d);
                assert_eq!(life(&g, B), 20);
                assert_eq!(g.damage_on(x), if flag { 1 } else { 3 })
            }
            55165 | 55166 => {
                let x = place(&mut g, "Grizzly Bears", B, BF);
                let k = g.object(x).unwrap().stable_id;
                let y = place(&mut g, "Pacifism", A, BF);
                assert!(g.attach_object_to_target(y, Object(x)));
                place(&mut g, "Forest", B, Library);
                d.ts = vec![O(x), O(y)];
                d.m = vec![0, 1];
                cast(&mut g, c, "4uu", &mut d);
                assert_eq!(g.stack.last().unwrap().targets, d.ts);
                assert_eq!(
                    g.stack.last().unwrap().chosen_modes.as_deref(),
                    Some(&[0usize, 1][..])
                );
                d.opts.clear();
                d.last = flag;
                pop(&mut g, &mut d);
                assert_eq!(hand(&g, A), 1);
                let z = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.object(z).unwrap().zone, Library);
                if c.id == 55165 {
                    assert!(d.opts.contains(&B) || d.choices.iter().any(|r| r.0 == B));
                }
            }
            55179 | 55180 => {
                if c.id == 55180 {
                    cast(&mut g, c, "1r", &mut d);
                    assert_eq!(g.stack.len(), 1);
                    resolve(&mut g);
                }
                let x = if c.id == 55180 {
                    g.battlefield[0]
                } else {
                    put(&mut g, c)
                };
                assert_eq!(g.counter_count(x, Plus), 0);
                g.add_counters(x, Plus, if flag { 3 } else { 2 }).unwrap();
                d.ts = vec![P(B)];
                cast_named(&mut g, "Lightning Bolt", "r", &mut d);
                assert_eq!(g.stack.len(), if flag { 1 } else { 2 });
                if !flag {
                    g.add_counters(x, Plus, 1).unwrap();
                    resolve(&mut g);
                }
                assert_eq!(g.counter_count(x, Plus), 3)
            }
            55209 => {
                let x = put(&mut g, c);
                let y = creature(&mut g, "Victim", 6, 6);
                if flag {
                    assert!(g.set_suspected(x));
                }
                fund(&mut g, "3br");
                assert_eq!(count(&g, x), flag as usize);
                if flag {
                    d.ts = vec![O(y)];
                    d.pick = vec![x];
                    let a = action(&g, x);
                    act(&mut g, A, a, &mut d).unwrap();
                    assert!(!g.battlefield.contains(&x));
                    resolve(&mut g);
                    assert_eq!(g.current_power(y), Some(1));
                }
            }
            55214 => {
                for f in &c.faces {
                    g.register_linked_face_definition(f);
                }
                let x = put(&mut g, c);
                if flag {
                    assert!(g.flip_permanent(x));
                }
                g.refresh_continuous_state().unwrap();
                assert!(g.current_has_supertype(x, ironsmith::Supertype::Legendary));
                assert_eq!(g.current_has_card_type(x, CardType::Creature), !flag);
                assert_eq!(g.current_has_card_type(x, CardType::Enchantment), flag);
            }
            55217 => {
                let x = put(&mut g, c);
                let y = place(&mut g, "Timber Wolves", A, BF);
                activate(&mut g, x, vec![P(B)]);
                if flag {
                    g.move_object_by_effect(y, GY).unwrap();
                } else {
                    place(&mut g, "Timber Wolves", A, BF);
                }
                resolve(&mut g);
                assert_eq!(life(&g, B), if flag { 19 } else { 17 });
            }
            55219 | 55220 => {
                let x = put(&mut g, c);
                let y = if c.id == 55219 {
                    g.set_chosen_named_option(x, "Grizzly Bears".into());
                    g.create_token_object_from_definition(
                        &real(if flag { "Grizzly Bears" } else { "Hill Giant" }),
                        B,
                        BF,
                    )
                } else {
                    let fs = subject(
                        &json!({"route":"bonecrusher-giant-stomp","faces":["Bonecrusher Giant","Stomp"]}),
                    );
                    for f in &fs {
                        g.register_linked_face_definition(f);
                    }
                    g.set_chosen_named_option(
                        x,
                        if flag { "Bonecrusher Giant" } else { "Stomp" }.into(),
                    );
                    g.create_object_from_definition(&fs[0], B, BF)
                };
                g.refresh_continuous_state().unwrap();
                hit(&mut g, y, B, A);
                assert_eq!(life(&g, A), if flag { 20 } else { 18 })
            }
            55223 => {
                let x = place(&mut g, "Grizzly Bears", B, BF);
                for _ in 0..4 {
                    place(&mut g, "Forest", B, Library);
                }
                effect(&mut g, x, B, Effect::draw(2 + flag as i32));
                let s = g.create_object_from_definition(&c.def, A, Hand);
                fund(&mut g, "r");
                assert_eq!(legal(&g, s), flag);
                if flag {
                    place(&mut g, "Forest", A, Hand);
                    d.ts = vec![P(A)];
                    let a = action(&g, s);
                    act(&mut g, A, a, &mut d).unwrap();
                    resolve(&mut g);
                    assert_eq!(life(&g, A), 19);
                }
            }
            55225..=55227 => {
                let x = put(&mut g, c);
                let rune = if c.id == 55227 {
                    CardDefinitionBuilder::new(CardId::new(), "Runic Cost")
                        .card_types(vec![CardType::Enchantment])
                        .subtypes(vec![Subtype::Rune])
                        .mana_cost(ironsmith::ManaCost::from_generic(4))
                        .additional_cost(ironsmith::TotalCost::from_cost(
                            ironsmith::costs::Cost::life(2),
                        ))
                        .build()
                } else {
                    real("Rune of Flight")
                };
                let z = g.create_object_from_definition(&rune, A, Hand);
                fund(&mut g, "1");
                if c.id == 55226 && flag {
                    g.turn.phase = Phase::Combat;
                    g.turn.step = Some(Step::BeginCombat);
                }
                if c.id == 55225 && !flag {
                    g.move_object_by_effect(x, GY).unwrap();
                }
                if c.id == 55227 && !flag {
                    g.write_life_total(A, 1);
                }
                let allowed = match c.id {
                    55226 => !flag,
                    _ => flag,
                };
                assert_eq!(legal(&g, z), allowed);
                if allowed {
                    if c.id != 55227 {
                        d.ts = vec![O(x)];
                    }
                    let a = action(&g, z);
                    act(&mut g, A, a, &mut d).unwrap();
                    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                    assert_eq!(
                        ironsmith::UnifiedObjectSnapshot::from_object(
                            g.object(g.stack[0].object_id).unwrap(),
                            &g
                        )
                        .mana_value(),
                        rune.card.mana_value()
                    );
                    assert_eq!(life(&g, A), if c.id == 55227 { 18 } else { 20 });
                }
            }
            55242..=55244 => {
                g.create_object_from_definition(&c.def, B, BF);
                place(&mut g, "Forest", B, Library);
                let creature_ability = c.id == 55244 || flag;
                let x = if creature_ability {
                    let s = place(&mut g, "Prodigal Sorcerer", A, BF);
                    g.remove_summoning_sickness(s);
                    d.ts = vec![P(B)];
                    s
                } else if c.id == 55242 {
                    fund(&mut g, "u");
                    place(&mut g, "Lonely Sandbar", A, Hand)
                } else {
                    let pilot = creature(&mut g, "Pilot", 3, 3);
                    d.pick = vec![pilot];
                    place(&mut g, "Sky Skiff", A, BF)
                };
                let a = action(&g, x);
                act(&mut g, A, a, &mut d).unwrap();
                assert_eq!(g.stack.len(), 1 + creature_ability as usize);
                if creature_ability {
                    d.no = c.id == 55244 && !flag;
                    pop(&mut g, &mut d);
                    assert_eq!(hand(&g, B), (!d.no) as usize);
                    assert_eq!(life(&g, B), 20);
                    assert_eq!(g.stack.len(), 1);
                    resolve(&mut g);
                    assert_eq!(life(&g, B), 19);
                }
            }
            55245..=55247 => {
                let x = if c.id == 55246 && !flag {
                    let y = place(&mut g, "Opt", A, GY);
                    let k = g.object(y).unwrap().stable_id;
                    let s = place(&mut g, "Snapcaster Mage", A, Hand);
                    g.move_object_by_effect(s, BF).unwrap();
                    d.ts = vec![O(y)];
                    run_all(&mut g, &mut d);
                    fill(&mut g);
                    fund(&mut g, "u");
                    let a = action(&g, y);
                    d.ts.clear();
                    act(&mut g, A, a, &mut d).unwrap();
                    resolve(&mut g);
                    g.find_object_by_stable_id(k).unwrap()
                } else if c.id == 55247 && flag {
                    let y = place(&mut g, "Think Twice", A, GY);
                    g.move_object_by_effect(y, Exile).unwrap()
                } else {
                    place(&mut g, "Think Twice", A, Exile)
                };
                assert!(g.exile.contains(&x));
                if c.id == 55245 && !flag {
                    assert!(g.set_face_down(x));
                }
                let z = g.create_object_from_definition(&c.def, A, Hand);
                fund(&mut g, "2u");
                let ok = c.id == 55247 || flag;
                assert_eq!(legal(&g, z), ok);
                if ok {
                    d.ts = vec![O(x)];
                    let a = action(&g, z);
                    act(&mut g, A, a, &mut d).unwrap();
                    resolve(&mut g);
                    assert_eq!(hand(&g, A), 1);
                }
            }
            55254 | 55255 => {
                let x = creature(&mut g, "Witness", 3, 3);
                let y = put(&mut g, c);
                assert!(g.attach_object_to_target(y, Object(x)));
                g.tap(x);
                if c.id == 55254 {
                    if flag {
                        g.add_counters(x, Plus, 1).unwrap();
                    }
                    assert!(g.battlefield.contains(&y));
                    drain(&mut g, &mut d);
                    assert_eq!(g.battlefield.contains(&y), !flag);
                    assert_eq!(g.objects_in_zone(GY).len(), flag as usize);
                } else {
                    g.turn.phase = Phase::Beginning;
                    g.turn.step = Some(Step::Untap);
                    ironsmith::turn::execute_untap_step(&mut g);
                    assert!(g.is_tapped(x));
                    if flag {
                        g.turn.phase = Phase::FirstMain;
                        g.turn.step = None;
                        effect(&mut g, y, A, Effect::untap(ChooseSpec::SpecificObject(x)));
                    }
                    assert_eq!(g.is_tapped(x), !flag);
                }
            }
            _ => unreachable!(),
        }
    }
}
