//! Rile through Rolling Thunder.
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
    hands: Vec<(usize, usize)>,
}
impl DecisionMaker for Plan {
    fn decide_colors(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::ColorsContext,
    ) -> Vec<ironsmith::Color> {
        vec![ironsmith::Color::White; c.count as usize]
    }
    fn decide_proliferate(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::ProliferateContext,
    ) -> ironsmith::decisions::specs::ProliferateResponse {
        let permanents = c.eligible_permanents.iter().map(|e| e.0).collect();
        ironsmith::decisions::specs::ProliferateResponse {
            permanents,
            players: vec![],
        }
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
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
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
        self.hands.push((hand(g, A), hand(g, B)));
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
        // This prompt can list candidates before X is applied to the
        // distribution. Verify the completed transaction instead.
        if self.zero && self.no {
            if let Some(&target) = self.ts.first() {
                return if c
                    .requirements
                    .iter()
                    .any(|r| r.max_targets != Some(0) && r.legal_targets.contains(&target))
                {
                    vec![target]
                } else {
                    vec![]
                };
            }
            return vec![];
        }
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
fn step(g: &mut GameState, s: Step) {
    g.turn.phase = if s == Step::BeginCombat {
        Phase::Combat
    } else if s == Step::End {
        Phase::Ending
    } else {
        Phase::Beginning
    };
    g.turn.step = Some(s);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    stack(g, &mut q, &mut Plan::default());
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
    subject(&json!({"route":n.to_lowercase().replace(',',"").replace([' ','\''],"-"),"faces":[n]}))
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
fn ability(g: &mut GameState, x: ObjectId, n: usize, ts: Vec<Target>) {
    let (i, p) = g
        .current_abilities(x)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Triggered(t) => Some((i, t.effects)),
            _ => None,
        })
        .nth(n)
        .unwrap();
    g.push_to_stack(
        StackEntry::ability(x, A, p)
            .with_ability_index(i)
            .with_targets(ts),
    );
}
pub(super) fn run(c: &Case) {
    for flag in [false, true] {
        let mut g = game();
        let mut d = Plan::default();
        match c.id {
            54040 => {
                let x = place(&mut g, "Faerie Vandal", A, BF);
                // First draw sets up the Vandal's second-draw trigger.
                fill(&mut g);
                let s = place(&mut g, "Opt", A, Stack);
                g.push_to_stack(StackEntry::new(s, A));
                resolve(&mut g);
                if flag {
                    change(
                        &mut g,
                        x,
                        Modification::ModifyPowerToughness {
                            power: 0,
                            toughness: -1,
                        },
                    );
                }
                spell(&mut g, c, vec![O(x)]);
                resolve(&mut g);
                assert_eq!(hand(&g, A), 2);
                assert_eq!(drain(&mut g, &mut d), 1);
                assert_eq!(g.battlefield.contains(&x), !flag);
            }
            54067 | 54076 => {
                let s = put(&mut g, c);
                let x = creature(&mut g, "Test", 2, 2);
                if flag {
                    g.add_counters(x, CounterType::Ice, 1).unwrap();
                }
                g.refresh_continuous_state().unwrap();
                if c.id == 54067 {
                    assert_eq!(g.current_has_supertype(x, ironsmith::Supertype::Snow), flag);
                    assert_eq!(g.current_power(s), Some(1 + flag as i32));
                } else {
                    g.tap(x);
                    g.turn.phase = Phase::Beginning;
                    g.turn.step = Some(Step::Untap);
                    ironsmith::turn::execute_untap_step(&mut g);
                    assert_eq!(g.is_tapped(x), flag);
                }
            }
            54075 => {
                let s = put(&mut g, c);
                let x = creature(&mut g, "Flying", 2, 2);
                let y = place(&mut g, "Grizzly Bears", B, BF);
                let z = creature(&mut g, "Other", 2, 2);
                change(&mut g, x, Modification::AddAbility(StaticAbility::flying()));
                activate(&mut g, s, vec![O(y), O(x)]);
                resolve(&mut g);
                attack(&mut g, &[x, z]);
                block(&mut g, z, flag.then_some(y));
                combat(&mut g, &mut d);
                assert_eq!(life(&g, B), if flag { 18 } else { 16 });
            }
            54118 => {
                let x = place(&mut g, "Isamaru, Hound of Konda", B, BF);
                entry(&mut g, c);
                d.ts = vec![O(x)];
                drain(&mut g, &mut d);
                assert_eq!(g.stack[0].targets, d.ts);
                if flag {
                    g.move_object_by_effect(x, Exile).unwrap();
                }
                resolve(&mut g);
                assert_eq!(life(&g, B), if flag { 20 } else { 17 });
            }
            54120 => {
                let x = put(&mut g, c);
                let y = place(&mut g, "Grizzly Bears", A, BF);
                let k = g.object(if flag { x } else { y }).unwrap().stable_id;
                attack(&mut g, &[x, y]);
                let s = place(&mut g, "Wrath of God", A, Stack);
                g.push_to_stack(StackEntry::new(s, A));
                resolve(&mut g);
                d.pick = vec![g.find_object_by_stable_id(k).unwrap()];
                assert_eq!(drain(&mut g, &mut d), 1);
                pop(&mut g, &mut d);
                let z = g.find_object_by_stable_id(k).unwrap();
                assert!(g.battlefield.contains(&z) && g.is_tapped(z));
                assert_eq!(g.counter_count(z, CounterType::Flying), 1);
            }
            54126 => {
                put(&mut g, c);
                creature(&mut g, "Copy", 3, 3);
                step(&mut g, Step::BeginCombat);
                assert_eq!(g.stack.len(), 1);
                if flag {
                    fill(&mut g);
                    cast_named(&mut g, "Opt", "u", &mut d);
                    resolve(&mut g);
                }
                resolve(&mut g);
                assert_eq!(tokens(&g).len(), 1 + flag as usize)
            }
            54149 => {
                let x = creature(&mut g, "Source", 2, 2);
                let y = creature(&mut g, "Watcher", 2, 2);
                g.add_counters(x, Plus, 1).unwrap();
                g.effect_store.continuous_effects.add_effect(
                    ContinuousEffect::new(
                        x,
                        A,
                        EffectTarget::Specific(y),
                        Modification::ModifyPowerToughness {
                            power: 2,
                            toughness: 2,
                        },
                    )
                    .until(Until::YouStopControllingThis),
                );
                g.refresh_continuous_state().unwrap();
                assert_eq!(g.current_power(y), Some(4));
                spell(&mut g, c, vec![]);
                d.no = !flag;
                pop(&mut g, &mut d);
                assert_eq!(g.is_phased_out(x), flag);
                assert_eq!(g.current_power(y), Some(if flag { 2 } else { 4 }));
            }
            54160 => {
                let x = put(&mut g, c);
                if flag {
                    place(&mut g, "Fervor", A, BF);
                }
                step(&mut g, Step::Upkeep);
                g.move_object_by_effect(x, Exile).unwrap();
                resolve(&mut g);
                assert_eq!(hand(&g, A), flag as usize)
            }
            54179 => {
                if flag {
                    place(&mut g, "Opt", A, GY);
                    place(&mut g, "Ponder", A, GY);
                }
                spell(&mut g, c, vec![]);
                resolve(&mut g);
                assert_eq!(tokens(&g).len(), 2 * flag as usize);
                assert!(tokens(&g).iter().all(|x| g.is_tapped(*x)));
            }
            54195 => {
                entry(&mut g, c);
                drain(&mut g, &mut d);
                assert_eq!(g.stack.len(), 1);
                fund(&mut g, "2");
                d.no = !flag;
                d.zero = !flag;
                pop(&mut g, &mut d);
                assert_eq!(tokens(&g).len(), 2 * flag as usize);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 2 * (!flag) as u32);
                assert!(g.stack.is_empty());
            }
            54217 => {
                let x = put(&mut g, c);
                let setting = || Modification::SetPowerToughness {
                    power: 3.into(),
                    toughness: 3.into(),
                    sublayer: ironsmith::continuous::PtSublayer::Setting,
                };
                if !flag {
                    change(&mut g, x, setting());
                }
                ability(&mut g, x, 0, vec![]);
                resolve(&mut g);
                assert_eq!(g.current_power(x), Some(5));
                if flag {
                    change(&mut g, x, setting());
                }
                assert_eq!(g.current_toughness(x), Some(if flag { 3 } else { 5 }));
            }
            54246 | 54247 => {
                use ironsmith_core::CoinFace::{Heads, Tails};
                g.create_object_from_definition(&c.def, B, BF);
                let x = creature(&mut g, "Shrouded", 2, 2);
                change(&mut g, x, Modification::AddAbility(StaticAbility::shroud()));
                step(&mut g, Step::Upkeep);
                assert!(g.stack[0].targets.is_empty());
                resolve(&mut g);
                drain(&mut g, &mut d);
                assert!(g.stack[0].targets.is_empty());
                g.force_next_coin_flip(if flag { Heads } else { Tails });
                resolve(&mut g);
                let s = *g.battlefield.iter().find(|&&id| id != x).unwrap();
                g.move_object_by_effect(s, GY).unwrap();
                g.next_turn();
                assert_eq!(g.current_controller(x), Some(if flag { A } else { B }));
            }
            54248 => {
                let x = g.create_object_from_definition(&c.def, B, BF);
                g.add_counters(x, CounterType::Indestructible, 1).unwrap();
                let y = creature(&mut g, "Blocked", 4, 4);
                let z = creature(&mut g, "Unblocked", 1, 1);
                let attackers = if flag { vec![y, z] } else { vec![y] };
                attack(&mut g, &attackers);
                block(&mut g, y, Some(x));
                combat(&mut g, &mut d);
                run_all(&mut g, &mut d);
                assert_eq!(g.battlefield.contains(&x), !flag);
            }
            54287..=54289 => {
                g.turn.active_player = if flag { B } else { A };
                for p in [A, B] {
                    if c.id == 54289 {
                        place(&mut g, "Ornithopter", p, BF);
                    }
                    for _ in 0..4 {
                        for n in [
                            "Sol Ring",
                            if c.id == 54288 {
                                "Doomed Traveler"
                            } else {
                                "Grizzly Bears"
                            },
                            "Forest",
                        ] {
                            place(&mut g, n, p, BF);
                        }
                    }
                }
                let size = g.battlefield.len();
                spell(&mut g, c, vec![]);
                pop(&mut g, &mut d);
                assert!(g.stack.is_empty());
                assert_eq!(g.battlefield.len(), size - 12);
                if c.id == 54287 {
                    let seats = if flag { [B, A] } else { [A, B] };
                    let expected = [size, size - 2, size - 6]
                        .into_iter()
                        .flat_map(|n| seats.map(|p| (p, n)))
                        .collect::<Vec<_>>();
                    assert_eq!(d.seats, expected);
                }
                if c.id == 54288 {
                    let n = drain(&mut g, &mut d);
                    assert!(n > 0);
                    assert_ne!(g.stack.last().unwrap().controller, g.turn.active_player);
                }
                if c.id == 54289 {
                    assert!(
                        !g.battlefield
                            .iter()
                            .any(|&id| g.object(id).unwrap().name == "Ornithopter")
                    );
                }
            }
            54298 | 54299 => {
                let s = g.create_object_from_definition(&c.def, B, BF);
                step(&mut g, Step::Upkeep);
                resolve(&mut g);
                let x = tokens(&g)[0];
                assert_eq!(g.object(x).unwrap().name, "Lightning Rager");
                assert!(g.current_has_subtype(x, Subtype::Elemental));
                if flag {
                    g.move_object_by_effect(s, GY).unwrap();
                }
                g.refresh_continuous_state().unwrap();
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                let result = apply_attacker_declarations(
                    &mut g,
                    &mut CombatState::default(),
                    &mut TriggerQueue::new(),
                    &[AttackerDeclaration {
                        creature: x,
                        target: AttackTarget::Player(B),
                    }],
                );
                assert_eq!(result.is_ok(), flag);
            }
            54302 | 54303 => {
                let x = place(&mut g, "Grizzly Bears", if flag { A } else { B }, BF);
                g.add_counters(x, Plus, if flag { 3 } else { 1 }).unwrap();
                spell(&mut g, c, vec![O(x)]);
                resolve(&mut g);
                assert_eq!(tokens(&g).len(), 1);
                let z = tokens(&g)[0];
                assert_eq!(g.current_controller(z), Some(A));
                assert!(g.current_has_subtype(z, Subtype::Snake))
            }
            54305 => {
                for _ in 0..2 {
                    d.pick.push(place(&mut g, "Opt", A, Hand));
                }
                for _ in 0..3 {
                    let z = place(&mut g, "Forest", A, Library);
                    if d.pick.len() < 3 + flag as usize {
                        d.pick.push(z);
                    }
                }
                spell(&mut g, c, vec![]);
                pop(&mut g, &mut d);
                assert_eq!(hand(&g, A), 1 + flag as usize);
                assert_eq!(g.objects_in_zone(GY).len(), 3);
            }
            54314 => {
                let x = put(&mut g, c);
                attack(&mut g, &[x]);
                combat(&mut g, &mut d);
                drain(&mut g, &mut d);
                assert_eq!(g.stack.len(), 1);
                fund(&mut g, "2g");
                d.no = !flag;
                pop(&mut g, &mut d);
                assert_eq!(tokens(&g).len(), flag as usize);
                assert!(g.stack.is_empty());
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 3 * (!flag) as u32);
            }
            54331 => {
                let x = place(&mut g, "Grizzly Bears", A, BF);
                let y = place(&mut g, "Hill Giant", if flag { A } else { B }, BF);
                d.ts = vec![O(x), O(y)];
                cast(&mut g, c, "3r", &mut d);
                assert_eq!(g.stack[0].targets, d.ts);
                resolve(&mut g);
                assert_eq!((g.damage_on(x), g.damage_on(y)), (3, 2))
            }
            54370 => {
                let s = put(&mut g, c);
                for _ in 0..4 {
                    let x = place(&mut g, "Opt", A, Exile);
                    g.add_exiled_with_source_link(s, x);
                }
                step(&mut g, Step::Upkeep);
                d.no = !flag;
                pop(&mut g, &mut d);
                assert_eq!(g.stack.len(), flag as usize);
                assert_eq!(g.exile.len(), 4 - flag as usize);
                fund(&mut g, "u");
                assert!(!ironsmith::compute_legal_actions(&g,A).unwrap().iter().any(|a|matches!(a,LegalAction::CastSpell{spell_id,..}if g.exile.contains(spell_id))));
            }
            54403 => {
                let x = place(&mut g, "Grizzly Bears", B, BF);
                let y = place(&mut g, "Grizzly Bears", B, BF);
                let z = place(&mut g, "Llanowar Elves", B, BF);
                let s = g.create_object_from_definition(&c.def, A, Stack);
                g.push_to_stack(
                    StackEntry::new(s, A)
                        .with_targets(vec![P(B)])
                        .with_chosen_modes(Some(vec![0])),
                );
                let chosen = if flag { x } else { y };
                d.pick = vec![chosen];
                pop(&mut g, &mut d);
                assert_eq!(d.seats, vec![(B, 3)]);
                assert!(!g.battlefield.contains(&chosen));
                assert!(g.battlefield.contains(&z));
                assert_eq!(g.battlefield.len(), 2)
            }
            54416 | 54417 => {
                fill(&mut g);
                let witness = creature(&mut g, "Source", 2, 2);
                hit(&mut g, witness, A, B);
                let x = g.create_object_from_definition(&c.def, A, Hand);
                fund(&mut g, "2br");
                let a=ironsmith::compute_legal_actions(&g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method,..} if *spell_id==x && matches!(casting_method,ironsmith::CastingMethod::Alternative(_))==flag)).unwrap();
                act(&mut g, A, a, &mut d).unwrap();
                assert_eq!(hand(&g, A), 0);
                assert_eq!(
                    g.current_colors(g.stack[0].object_id),
                    Some(ironsmith::ColorSet::RED)
                );
                run_all(&mut g, &mut d);
                assert_eq!(hand(&g, A), if flag { 3 } else { 1 });
            }
            54424 => {
                let p = if flag { A } else { B };
                let x = g.create_object_from_definition(&c.def, p, BF);
                g.turn.active_player = p;
                g.turn.priority_player = Some(p);
                for who in [A, B] {
                    for _ in 0..2 {
                        place(&mut g, "Opt", who, Hand);
                    }
                }
                for m in [
                    ironsmith::ManaSymbol::Red,
                    ironsmith::ManaSymbol::Black,
                    ironsmith::ManaSymbol::Colorless,
                ] {
                    g.player_mut(p).unwrap().mana_pool.add(m, 1);
                }
                let a = ironsmith::compute_legal_actions(&g, p)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
                    .unwrap();
                act(&mut g, p, a, &mut d).unwrap();
                pop(&mut g, &mut d);
                assert_eq!(d.hands, vec![(2, 2), (2, 2)]);
                assert_eq!(d.seats[0].0, p);
                assert_eq!((hand(&g, A), hand(&g, B)), (1, 1));
            }
            54468 => {
                g.create_object_from_definition(&c.def, if flag { B } else { A }, BF);
                let x = creature(&mut g, "Attacker", 2, 2);
                let mut q = attack(&mut g, &[x]);
                assert_eq!(stack(&mut g, &mut q, &mut d), 1);
                assert_eq!(g.stack[0].controller, if flag { B } else { A });
            }
            54470 => {
                place(&mut g, "Grizzly Bears", A, BF);
                let x = creature(&mut g, "Witness", 2, 2);
                d.ts = vec![O(x)];
                cast(&mut g, c, "3r", &mut d);
                if flag {
                    let z = place(&mut g, "Healing Salve", A, Stack);
                    g.push_to_stack(
                        StackEntry::new(z, A)
                            .with_targets(vec![O(x)])
                            .with_chosen_modes(Some(vec![1])),
                    );
                    resolve(&mut g);
                }
                pop(&mut g, &mut d);
                assert_eq!(g.damage_on(x), (!flag) as u32)
            }
            54491 | 54500 => {
                for f in &c.faces {
                    g.register_linked_face_definition(f);
                }
                if flag {
                    place(&mut g, "Null Profusion", A, BF);
                }
                let s = g.create_object_from_definition(&c.faces[1], A, Stack);
                g.push_to_stack(StackEntry::new(s, A));
                resolve(&mut g);
                if !flag {
                    place(&mut g, "Null Profusion", A, BF);
                }
                for _ in 0..9 {
                    place(&mut g, "Forest", A, Hand);
                }
                g.refresh_continuous_state().unwrap();
                assert_eq!(hand(&g, A), 9);
                assert_eq!(g.player(A).unwrap().max_hand_size > 100, flag);
                g.turn.phase = Phase::Ending;
                g.turn.step = Some(Step::Cleanup);
                assert_eq!(
                    ironsmith::turn::get_cleanup_discard_spec(&g).is_none(),
                    flag
                )
            }
            54509 => {
                let x = put(&mut g, c);
                let y = place(&mut g, "Shelob, Dread Weaver", A, BF);
                let z = place(&mut g, "Grizzly Bears", B, Exile);
                if flag {
                    g.add_exiled_with_source_link(y, z);
                }
                fund(&mut g, "2b");
                assert_eq!(count(&g, x), 0);
                assert_eq!(count(&g, y), flag as usize);
            }
            54510 => {
                let x = put(&mut g, c);
                let y = place(&mut g, "Sisters of Stone Death", A, BF);
                let z = place(&mut g, "Grizzly Bears", B, BF);
                if flag {
                    attack(&mut g, &[x]);
                    block(&mut g, x, Some(z));
                    activated(&mut g, x, 1, vec![O(z)]);
                    resolve(&mut g);
                } else {
                    let id = g.move_object_by_effect(z, Exile).unwrap();
                    g.add_exiled_with_source_link(y, id);
                }
                assert_eq!(g.exile.len(), 1);
                activated(&mut g, x, 2, vec![]);
                resolve(&mut g);
                assert_eq!(g.exile.len(), (!flag) as usize);
                if flag {
                    assert_eq!(
                        g.current_controller(*g.battlefield.last().unwrap()),
                        Some(A)
                    );
                }
            }
            54511 => {
                let x = put(&mut g, c);
                place(&mut g, "Brion Stoutarm", A, BF);
                g.remove_summoning_sickness(x);
                if flag {
                    fund(&mut g, "r");
                }
                assert_eq!(count(&g, x), flag as usize)
            }
            54518 => {
                let pair = subject(
                    &json!({"route":"bonecrusher-giant-stomp","faces":["Bonecrusher Giant","Stomp"]}),
                );
                for f in &pair {
                    g.register_linked_face_definition(f);
                }
                let x = put(&mut g, c);
                place(&mut g, "Forest", B, Hand);
                g.create_object_from_definition(&pair[0], B, Library);
                let mut q = attack(&mut g, &[x]);
                stack(&mut g, &mut q, &mut d);
                resolve(&mut g);
                let id = g.exile[0];
                fund(&mut g, "1r");
                d.ts = vec![P(B)];
                let a=ironsmith::compute_legal_actions(&g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method,..}if *spell_id==id&&matches!(casting_method.origin_method(),ironsmith::CastingMethod::SplitOtherHalf|ironsmith::CastingMethod::SplitOtherHalfPlayFrom{..}))).unwrap();
                act(&mut g, A, a, &mut d).unwrap();
                resolve(&mut g);
                let z = g.exile[0];
                assert!(g.is_adventure_exiled(z));
                let p = if flag { A } else { B };
                g.turn.active_player = p;
                g.turn.priority_player = Some(p);
                g.turn.phase = Phase::FirstMain;
                g.turn.step = None;
                g.combat = None;
                g.player_mut(p)
                    .unwrap()
                    .mana_pool
                    .add(ironsmith::ManaSymbol::Red, 3);
                assert_eq!(
                    ironsmith::compute_legal_actions(&g, p)
                        .unwrap()
                        .iter()
                        .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==z)),
                    flag
                );
            }
            54553 | 54554 | 54556 => {
                let n = if flag { 3 } else { 2 };
                let x = if c.id == 54553 && !flag {
                    entry(&mut g, c)
                } else {
                    let id = g.create_object_from_definition(&c.def, A, Stack);
                    g.object_mut(id).unwrap().x_value = Some(n);
                    g.push_to_stack(StackEntry::new(id, A).with_x(n));
                    resolve(&mut g);
                    g.battlefield[0]
                };
                assert_eq!(
                    g.counter_count(x, Plus),
                    if c.id == 54553 && !flag { 0 } else { n }
                );
                assert_eq!(
                    ironsmith::UnifiedObjectSnapshot::from_object(g.object(x).unwrap(), &g)
                        .mana_value(),
                    2
                );
                if c.id == 54556 {
                    if flag {
                        fund(&mut g, "r");
                        let a = action(&g, x);
                        act(&mut g, A, a, &mut d).unwrap();
                        resolve(&mut g);
                    }
                    g.turn.phase = Phase::Ending;
                    g.turn.step = Some(Step::End);
                    let s = place(&mut g, "Hill Giant", B, BF);
                    d.last = true;
                    g.push_to_stack(StackEntry::ability(
                        s,
                        B,
                        vec![Effect::deal_damage(1, ChooseSpec::SpecificObject(x))],
                    ));
                    pop(&mut g, &mut d);
                    assert_eq!(g.counter_count(x, Plus), n - (!flag) as u32);
                }
            }
            54559 | 54729 => {
                let x = creature(&mut g, "Attacker", 3, 3);
                attack(&mut g, &[x]);
                if c.id == 54729 {
                    g.combat = None;
                    g.turn.phase = Phase::FirstMain;
                    g.turn.step = None;
                }
                d.zero = true;
                d.no = true;
                let fee = if flag { "3rr" } else { "rr" };
                let mut h = g.clone();
                let id = h.create_object_from_definition(&c.def, A, Hand);
                fund(&mut h, fee);
                let a = action(&h, id);
                d.ts = vec![O(x)];
                let result = act(&mut h, A, a, &mut d);
                if let Err(message) = result {
                    assert!(
                        message.contains("cannot divide") || message.contains("target"),
                        "{message}"
                    );
                }
                assert!(
                    h.stack.iter().all(|e| e.targets.is_empty()),
                    "X=0 cast accepted a target"
                );
                d.ts.clear();
                cast(&mut g, c, fee, &mut d);
                assert!(g.stack[0].targets.is_empty());
                assert!(g.stack[0].target_distributions.is_empty());
                assert!(g.stack[0].x_value.unwrap_or_default() == 0);
            }
            54597 => {
                let x = put(&mut g, c);
                let y = g.create_object_from_definition(&c.def, B, BF);
                fill(&mut g);
                cast_named(&mut g, "Opt", "u", &mut d);
                assert_eq!(g.stack.len(), 3);
                resolve(&mut g);
                resolve(&mut g);
                d.last = flag;
                d.opts.clear();
                pop(&mut g, &mut d);
                assert_eq!(g.exile.len(), 1);
                assert_eq!(
                    g.get_exiled_with_source_links(x).len()
                        + g.get_exiled_with_source_links(y).len(),
                    1
                );
                assert!(d.opts.contains(&A));
            }
            54603 => {
                let x = put(&mut g, c);
                let y = place(&mut g, "Centaur Courser", A, GY);
                let z = place(&mut g, "Grizzly Bears", B, BF);
                effect(&mut g, x, A, Effect::gain_life(3));
                run_all(&mut g, &mut d);
                if flag {
                    hit(&mut g, z, B, A);
                }
                assert_eq!(life(&g, A), if flag { 21 } else { 23 });
                fund(&mut g, "1w");
                step(&mut g, Step::End);
                pop(&mut g, &mut d);
                d.ts = vec![O(y)];
                drain(&mut g, &mut d);
                assert_eq!(g.stack[0].targets, d.ts);
                resolve(&mut g);
                assert_eq!(g.battlefield.len(), 3)
            }
            54604 => {
                let y = place(&mut g, "Fervor", A, GY);
                let k = g.object(y).unwrap().stable_id;
                cast(&mut g, c, "g", &mut d);
                assert!(d.seats.is_empty());
                assert!(g.stack[0].targets.is_empty());
                if flag {
                    place(&mut g, "Grizzly Bears", A, Hand);
                }
                pop(&mut g, &mut d);
                let z = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.object(z).unwrap().zone, if flag { Hand } else { GY });
            }
            54616 => {
                let x = put(&mut g, c);
                let y = put(&mut g, c);
                let z = creature(&mut g, "Test", 2, 2);
                for _ in 0..2 {
                    place(&mut g, "Forest", B, Library);
                }
                attack(&mut g, &[z]);
                d.last = flag;
                combat(&mut g, &mut d);
                run_all(&mut g, &mut d);
                assert_eq!(g.exile.len(), 2);
                let a = g.get_exiled_with_source_links(x);
                let b = g.get_exiled_with_source_links(y);
                assert_eq!((a.len(), b.len()), (1, 1));
                assert_ne!(a[0], b[0]);
            }
            54638 => {
                let x = put(&mut g, c);
                let y = place(&mut g, "Bonesplitter", A, Library);
                let k = g.object(y).unwrap().stable_id;
                g.remove_summoning_sickness(x);
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                let mut co = CombatState::default();
                let mut q = TriggerQueue::new();
                ironsmith::game_loop::apply_attacker_declarations_with_dm(
                    &mut g,
                    &mut co,
                    &mut q,
                    &[AttackerDeclaration {
                        creature: x,
                        target: AttackTarget::Player(B),
                    }],
                    &mut d,
                )
                .unwrap();
                g.combat = Some(co);
                stack(&mut g, &mut q, &mut d);
                drain(&mut g, &mut d);
                assert!(g.object_exerted_this_turn(x));
                if flag {
                    g.move_object_by_effect(x, Exile).unwrap();
                }
                run_all(&mut g, &mut d);
                let z = g.find_object_by_stable_id(k).unwrap();
                assert!(g.battlefield.contains(&z));
                assert_eq!(
                    g.object(z).unwrap().attached_to,
                    (!flag).then_some(Object(x))
                );
            }
            54681 => {
                for _ in 0..5 {
                    place(&mut g, "Forest", A, BF);
                }
                let old = g.battlefield[0];
                put(&mut g, c);
                let x = creature(&mut g, "Witness", 2, 2);
                let y = place(&mut g, "Forest", A, Hand);
                let new = g.move_object_by_effect(y, BF).unwrap();
                d.ts = vec![O(x)];
                assert_eq!(drain(&mut g, &mut d), 1);
                g.move_object_by_effect(if flag { new } else { old }, GY)
                    .unwrap();
                resolve(&mut g);
                assert_eq!(g.current_power(x), Some(if flag { 5 } else { 2 }))
            }
            54719 => {
                let x = creature(&mut g, "Witness", 2, 2);
                let k = g.object(x).unwrap().stable_id;
                g.add_counters(x, Plus, 2).unwrap();
                let y = place(&mut g, if flag { "Bonesplitter" } else { "Rancor" }, A, BF);
                assert!(g.attach_object_to_target(y, Object(x)));
                let s = put(&mut g, c);
                ability(&mut g, s, 0, vec![O(x)]);
                resolve(&mut g);
                run_all(&mut g, &mut d);
                step(&mut g, Step::End);
                run_all(&mut g, &mut d);
                let z = g.find_object_by_stable_id(k).unwrap();
                assert_ne!(z, x);
                assert!(g.battlefield.contains(&z));
                assert_eq!(g.counter_count(z, Plus), 0);
                assert_eq!(g.current_power(z), Some(2));
                if flag {
                    assert!(g.object(y).unwrap().attached_to.is_none());
                } else {
                    assert!(!g.battlefield.contains(&y));
                }
            }
            54721 => {
                let x = creature(&mut g, "Rider", 4, 4);
                let y = creature(&mut g, "Flying", 4, 4);
                change(&mut g, y, Modification::AddAbility(StaticAbility::flying()));
                if flag {
                    change(
                        &mut g,
                        x,
                        Modification::AddAbility(StaticAbility::horsemanship()),
                    );
                }
                let s = g.create_object_from_definition(&c.def, A, Stack);
                g.object_mut(s).unwrap().x_value = Some(2);
                g.push_to_stack(StackEntry::new(s, A).with_x(2));
                resolve(&mut g);
                assert_eq!((life(&g, A), life(&g, B)), (18, 18));
                assert_eq!(g.damage_on(x), if flag { 0 } else { 2 });
                assert_eq!(g.damage_on(y), 2);
            }
            54722 => {
                let x = put(&mut g, c);
                change(
                    &mut g,
                    x,
                    Modification::AddCardTypes(vec![CardType::Creature]),
                );
                let mut q = attack(&mut g, &[x]);
                d.ts = vec![P(B)];
                stack(&mut g, &mut q, &mut d);
                if flag {
                    place(&mut g, "Universal Automaton", A, BF);
                }
                pop(&mut g, &mut d);
                assert_eq!(tokens(&g).len(), 3);
                for id in tokens(&g) {
                    g.move_object_by_effect(id, Exile).unwrap();
                }
                assert_eq!(life(&g, B), 17 - flag as i32);
            }
            _ => unreachable!(),
        }
    }
}
