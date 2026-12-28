//! Runo Stromkirk through Saradoc.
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
    private: Vec<(PlayerId, bool)>,
    menus: Vec<(usize, Vec<usize>)>,
    choices: Vec<(PlayerId, usize)>,
}
impl DecisionMaker for Plan {
    fn decide_order(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::OrderContext,
    ) -> Vec<ObjectId> {
        self.private.push((c.player, c.private));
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
        2.clamp(c.min, c.max)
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
        if (c.description.to_lowercase().contains("choose mode") && !self.m.is_empty())
            || (matches!(c.options.len(), 2 | 3) && !self.m.is_empty())
        {
            self.menus.push((
                c.max,
                c.options
                    .iter()
                    .filter(|o| o.legal)
                    .map(|o| o.index)
                    .collect(),
            ));
            return self.m.clone();
        }
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.object_id.is_some_and(|id| self.pick.contains(&id)))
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
    let mut q = TriggerQueue::new();
    apply_multiplayer_blocker_declarations(g, &mut co, &mut q, &bs).unwrap();
    stack(g, &mut q, &mut Plan::default());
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
fn named_cast(g: &mut GameState, p: PlayerId, n: &str, m: ironsmith::ManaSymbol, d: &mut Plan) {
    let x = place(g, n, p, Hand);
    g.turn.priority_player = Some(p);
    g.player_mut(p).unwrap().mana_pool.add(m, 1);
    let a = ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
        .unwrap();
    act(g, p, a, d).unwrap()
}
fn can_block(g: &GameState, x: ObjectId, y: ObjectId) -> bool {
    let mut h = g.clone();
    h.turn.step = Some(Step::DeclareBlockers);
    let mut co = h.combat.clone().unwrap();
    ironsmith::combat_state::declare_blockers(&h, &mut co, vec![(y, x)]).is_ok()
}
fn arriving(g: &mut GameState, n: &str, p: PlayerId) -> ObjectId {
    let x = place(g, n, p, Hand);
    g.move_object_by_effect(x, BF).unwrap()
}
pub(super) fn run(c: &Case) {
    for flag in [false, true] {
        let mut g = game();
        let mut d = Plan::default();
        match c.id {
            55256 | 55260..=55262 => {
                g = three();
                let t = place(&mut g, "Grizzly Bears", A, BF);
                let x = if c.id == 55260 {
                    let s = place(&mut g, "Clone", A, Stack);
                    let k = g.object(s).unwrap().stable_id;
                    g.push_to_stack(StackEntry::new(s, A));
                    d.pick = vec![t];
                    pop(&mut g, &mut d);
                    g.find_object_by_stable_id(k).unwrap()
                } else {
                    t
                };
                assert_eq!(g.current_name(x).as_deref(), Some("Grizzly Bears"));
                let s = g.create_object_from_definition(&c.faces[1], A, BF);
                g.add_counters(x, Plus, 2).unwrap();
                change(&mut g, x, Modification::AddAbility(StaticAbility::menace()));
                let mut q = attack(&mut g, &[s, x]);
                d.ts = vec![O(x)];
                stack(&mut g, &mut q, &mut d);
                d.last = flag;
                d.ts.clear();
                pop(&mut g, &mut d);
                let z = tokens(&g)[0];
                assert_eq!(g.current_name(z).as_deref(), Some("Grizzly Bears"));
                assert_eq!(g.current_power(z), Some(2));
                assert!(!g.object_has_ability(z, &StaticAbility::menace()));
                assert!(g.is_tapped(z));
                assert!(!g.creature_attacked_this_turn(z));
                let info = g
                    .combat
                    .as_ref()
                    .unwrap()
                    .attackers
                    .iter()
                    .find(|e| e.creature == z)
                    .unwrap();
                if c.id == 55262 {
                    assert_eq!(info.target, AttackTarget::Player(if flag { C } else { B }));
                }
            }
            55267 => {
                put(&mut g, c);
                let p = if flag { A } else { B };
                place(&mut g, "Forest", p, Library);
                named_cast(&mut g, p, "Opt", ironsmith::ManaSymbol::Blue, &mut d);
                assert_eq!(g.stack.len(), 2);
                resolve(&mut g);
                assert_eq!(life(&g, p), 14);
                assert_eq!(hand(&g, p), 0);
            }
            55268 => {
                let x = place(&mut g, "Ruric Thar, the Unbowed", A, BF);
                let y = creature(&mut g, "Nonwarrior", 2, 2);
                spell(&mut g, c, vec![]);
                if flag {
                    change(&mut g, y, Modification::AddSubtypes(vec![Subtype::Warrior]));
                }
                resolve(&mut g);
                assert_eq!(
                    (g.current_power(x), g.current_toughness(x)),
                    (Some(8), Some(7))
                );
                assert!(g.object_has_ability(x, &StaticAbility::lifelink()));
                assert_eq!(g.object_has_ability(y, &StaticAbility::lifelink()), flag);
            }
            55275 => {
                g = three();
                let (p, q) = if flag { (B, C) } else { (C, B) };
                for _ in 0..2 {
                    place(&mut g, "Grizzly Bears", p, BF);
                    place(&mut g, "Forest", q, Hand);
                }
                let x = g.create_object_from_definition(&c.def, A, Stack);
                let mut e = StackEntry::new(x, A)
                    .with_chosen_modes(Some(vec![0, 1]))
                    .with_targets(vec![P(p), P(q)]);
                let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                    &g,
                    c.def.spell_effect.as_ref().unwrap(),
                    A,
                    Some(x),
                    Some(&[0, 1]),
                );
                e.target_assignments =
                    ironsmith::game_loop::build_target_assignments(&req, &e.targets, 0).unwrap();
                g.push_to_stack(e);
                pop(&mut g, &mut d);
                assert_eq!(d.seats, vec![(p, 2), (q, 1)]);
                assert_eq!(hand(&g, q), 1)
            }
            55298 => {
                let x = place(
                    &mut g,
                    if flag {
                        "Hill Giant"
                    } else {
                        "Walking Ballista"
                    },
                    A,
                    BF,
                );
                if !flag {
                    g.add_counters(x, Plus, 4).unwrap();
                }
                place(&mut g, "Hangarback Walker", A, Library);
                spell(&mut g, c, vec![O(x)]);
                resolve(&mut g);
                g.move_object_by_effect(x, GY).unwrap();
                drain(&mut g, &mut d);
                pop(&mut g, &mut d);
                assert_eq!(g.battlefield.len(), flag as usize);
                if flag {
                    let z = g.battlefield[0];
                    assert!(g.is_tapped(z));
                    assert_eq!(g.current_name(z).as_deref(), Some("Hangarback Walker"));
                }
            }
            55299 => {
                let land = place(&mut g, "Forest", A, BF);
                if flag {
                    g.tap(land);
                }
                let x = creature(&mut g, "First", 1, 1);
                let y = creature(&mut g, "Second", 1, 1);
                d.pick = vec![land];
                d.ts = vec![O(x), O(y)];
                cast(&mut g, c, "2u", &mut d);
                assert!(!g.battlefield.contains(&land));
                assert!(g.stack[0].optional_costs_paid.was_kicked());
                resolve(&mut g);
                assert_eq!(hand(&g, A), 2);
            }
            55326 => {
                let s = put(&mut g, c);
                g.remove_summoning_sickness(s);
                let x = place(&mut g, "Sol Ring", B, BF);
                if flag {
                    g.tap(x);
                }
                fund(&mut g, "1");
                d.ts = vec![O(x)];
                let a = action(&g, s);
                act(&mut g, A, a, &mut d).unwrap();
                assert_eq!(g.stack[0].targets, d.ts);
                resolve(&mut g);
                assert!(g.is_tapped(x));
                g.turn.active_player = B;
                g.turn.phase = Phase::Beginning;
                g.turn.step = Some(Step::Untap);
                ironsmith::turn::execute_untap_step(&mut g);
                assert!(g.is_tapped(x));
            }
            55332 => {
                cast(&mut g, c, "5g", &mut d);
                run_all(&mut g, &mut d);
                let a = g.battlefield[0];
                let b = tokens(&g)[0];
                assert_eq!(g.current_power(b), Some(1));
                let x = place(
                    &mut g,
                    if flag { "Hill Giant" } else { "Grizzly Bears" },
                    B,
                    BF,
                );
                attack(&mut g, &[a, b]);
                assert_eq!(can_block(&g, a, x), flag);
                assert_eq!(can_block(&g, b, x), flag)
            }
            55338 => {
                let s = entry(&mut g, c);
                if flag {
                    g.remove_summoning_sickness(s);
                }
                place(&mut g, "Sol Ring", A, BF);
                place(&mut g, "Mind Stone", A, BF);
                g.refresh_continuous_state().unwrap();
                assert_eq!(g.current_power(s), Some(5));
                assert_eq!(ironsmith::can_attack(g.object(s).unwrap(), &g), flag)
            }
            55354 => {
                let s = put(&mut g, c);
                let y = place(&mut g, "Grizzly Bears", B, BF);
                let z = if flag {
                    s
                } else {
                    creature(&mut g, "Other", 2, 2)
                };
                effect(&mut g, z, A, Effect::sacrifice_source());
                assert_eq!(drain(&mut g, &mut d), 1);
                resolve(&mut g);
                assert!(!g.battlefield.contains(&y));
            }
            55361 => {
                let x = creature(&mut g, "Witness", 2, 2);
                if flag {
                    g.tap(x);
                }
                // Only mode zero has a legal target. Let the default chooser
                // select it without overriding unrelated payment menus.
                d.ts = vec![O(x)];
                cast(&mut g, c, "2g", &mut d);
                let announced = g.stack.last().expect("nonattacking mode cast");
                assert_eq!(announced.chosen_modes, Some(vec![0]));
                assert_eq!(announced.targets, vec![O(x)]);
                resolve(&mut g);
                assert!(!g.is_tapped(x));
                assert!(g.object_has_ability(x, &StaticAbility::reach()));
                attack(&mut g, &[x]);
                assert!(g.creature_attacked_this_turn(x));
            }
            55389 => {
                put(&mut g, c);
                let t = creature(&mut g, "Witness", 5, 5);
                let y = place(&mut g, "Lonely Sandbar", A, Hand);
                fill(&mut g);
                fund(&mut g, if flag { "3u" } else { "1u" });
                d.ts = vec![O(t)];
                let a = action(&g, y);
                act(&mut g, A, a, &mut d).unwrap();
                run_all(&mut g, &mut d);
                assert_eq!(g.counter_count(t, CounterType::MinusOneMinusOne), 1);
                assert_eq!(
                    g.player(A).unwrap().mana_pool.total(),
                    if flag { 2 } else { 0 }
                );
            }
            55395..=55398 => {
                put(&mut g, c);
                let x = place(&mut g, "Grizzly Bears", A, BF);
                if c.id == 55395 {
                    let y = place(&mut g, "Architects of Will", A, BF);
                    if flag {
                        assert!(g.set_face_down(y));
                    }
                    g.refresh_continuous_state().unwrap();
                    assert_eq!(g.current_power(y), Some(3));
                    assert_eq!(g.current_power(x), Some(3));
                    assert_eq!(g.current_toughness(y), Some(3));
                } else {
                    if c.id == 55396 {
                        let e = place(
                            &mut g,
                            if flag {
                                "Swiftfoot Boots"
                            } else {
                                "Bonesplitter"
                            },
                            A,
                            BF,
                        );
                        assert!(g.attach_object_to_target(e, Object(x)));
                    }
                    let y = place(&mut g, "Hill Giant", B, BF);
                    attack(&mut g, &[x]);
                    block(&mut g, x, Some(y));
                    g.turn.step = Some(Step::CombatDamage);
                    let opt = ironsmith::game_loop::next_combat_damage_assignment_prompt(
                        &g,
                        g.combat.as_ref().unwrap(),
                        false,
                        None,
                    );
                    if c.id == 55396 && flag {
                        assert!(opt.is_none_or(|o| o.division.unblocked_alternative.is_none()));
                        assert_eq!(g.current_power(x), Some(2));
                    } else {
                        let p = opt.unwrap();
                        assert_eq!(p.division.unblocked_alternative, Some(P(B)));
                        let n = g.current_power(x).unwrap() as u32;
                        p.validate(&g, &[(if flag { P(B) } else { O(y) }, n)])
                            .unwrap();
                        assert!(p.validate(&g, &[(O(y), 1), (P(B), n - 1)]).is_err());
                    }
                }
            }
            55406 | 55407 => {
                let x = put(&mut g, c);
                let n = if c.id == 55407 {
                    "Village Rites"
                } else {
                    "Opt"
                };
                place(&mut g, n, A, Library);
                if c.id == 55407 {
                    let y = creature(&mut g, "Victim", 2, 2);
                    d.pick = vec![y];
                }
                attack_one(&mut g, x, &mut d);
                d.no = !flag;
                pop(&mut g, &mut d);
                assert_eq!(g.stack.len(), flag as usize);
                assert!(g.exile.is_empty());
                if c.id == 55407 {
                    assert_eq!(g.battlefield.len(), if flag { 1 } else { 2 });
                }
            }
            55429 | 55430 => {
                g = three();
                let s = put(&mut g, c);
                let y = creature(&mut g, "Soldier", 2, 2);
                change(&mut g, y, Modification::AddSubtypes(vec![Subtype::Soldier]));
                let cmd = place(&mut g, "Isamaru, Hound of Konda", B, BF);
                g.set_as_commander(cmd, B);
                change(&mut g, cmd, Modification::ChangeController(A));
                if flag {
                    let z = place(&mut g, "Griselbrand", A, BF);
                    g.set_as_commander(z, A);
                }
                d.m = vec![0, 1];
                d.ts = vec![O(y)];
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::BeginCombat);
                let mut q = TriggerQueue::new();
                ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
                stack(&mut g, &mut q, &mut d);
                assert_eq!(g.stack[0].object_id, s);
                pop(&mut g, &mut d);
                assert_eq!(tokens(&g).len(), 1);
                assert_eq!(g.counter_count(y, Plus), 1);
            }
            55435 => {
                let x = creature(&mut g, "Attacker", 3, 7);
                attack(&mut g, &[x]);
                let y = place(&mut g, "Grizzly Bears", B, BF);
                let id = g.create_object_from_definition(&c.def, B, Hand);
                g.move_object_by_effect(id, BF).unwrap();
                d.ts = vec![O(x)];
                drain(&mut g, &mut d);
                if flag {
                    g.move_object_by_effect(y, Exile).unwrap();
                }
                resolve(&mut g);
                assert_eq!(g.damage_on(x), if flag { 2 } else { 3 });
            }
            55442..=55446 => {
                let x = g.create_object_from_definition(&c.def, A, Hand);
                let k = g.object(x).unwrap().stable_id;
                let discard = place(&mut g, "Forest", A, Hand);
                d.pick = vec![discard];
                fill(&mut g);
                fund(&mut g, "2rr");
                let blitz = |g: &GameState| {
                    ironsmith::compute_legal_actions(g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method:ironsmith::CastingMethod::Alternative(_),..}if *spell_id==x))
                };
                if c.id == 55443 {
                    let mut h = g.clone();
                    h.turn.phase = Phase::Combat;
                    h.turn.step = Some(Step::BeginCombat);
                    assert!(blitz(&h).is_none());
                }
                let a = blitz(&g).expect("blitz cost");
                act(&mut g, A, a, &mut d).unwrap();
                assert_eq!(g.stack.len(), 1);
                assert_eq!(hand(&g, A), 0);
                let z = g.stack[0].object_id;
                if c.id == 55443 && flag {
                    let s = place(&mut g, "Counterspell", B, Stack);
                    g.push_to_stack(StackEntry::new(s, B).with_targets(vec![O(z)]));
                    resolve(&mut g);
                    assert!(g.stack.is_empty());
                    assert_eq!(
                        g.object(g.find_object_by_stable_id(k).unwrap())
                            .unwrap()
                            .zone,
                        GY
                    );
                } else {
                    resolve(&mut g);
                    let z = g.find_object_by_stable_id(k).unwrap();
                    assert!(g.object_has_ability(z, &StaticAbility::haste()));
                    match c.id {
                        55442 => {
                            let y = place(
                                &mut g,
                                if flag { "Spark Double" } else { "Clone" },
                                A,
                                Stack,
                            );
                            let k = g.object(y).unwrap().stable_id;
                            g.push_to_stack(StackEntry::new(y, A));
                            d.pick = vec![z];
                            pop(&mut g, &mut d);
                            let copy = g.find_object_by_stable_id(k).unwrap();
                            assert_eq!(g.current_name(copy), g.current_name(z));
                            assert!(!g.object_has_ability(copy, &StaticAbility::haste()));
                            g.move_object_by_effect(copy, GY).unwrap();
                            assert_eq!(drain(&mut g, &mut d), 0);
                        }
                        55444 => {
                            turn(&mut g, Step::End);
                            assert_eq!(g.stack.len(), 1);
                            let to = if flag { Exile } else { Hand };
                            let id = g.move_object_by_effect(z, to).unwrap();
                            resolve(&mut g);
                            assert_eq!(g.object(id).unwrap().zone, to);
                        }
                        55445 => {
                            if flag {
                                g.move_object_by_effect(z, GY).unwrap();
                            } else {
                                turn(&mut g, Step::End);
                            }
                            run_all(&mut g, &mut d);
                            assert_eq!(hand(&g, A), 1);
                        }
                        _ => {
                            let ids = if flag { vec![z] } else { vec![] };
                            attack(&mut g, &ids);
                            assert_eq!(g.creature_attacked_this_turn(z), flag);
                        }
                    }
                }
            }
            55473 => {
                let x = if flag {
                    let x = place(&mut g, "Forest", A, BF);
                    let s = place(&mut g, "Rude Awakening", A, Stack);
                    g.push_to_stack(StackEntry::new(s, A).with_chosen_modes(Some(vec![1])));
                    resolve(&mut g);
                    x
                } else {
                    place(&mut g, "Grizzly Bears", A, BF)
                };
                d.pick = vec![x];
                cast(&mut g, c, "b", &mut d);
                assert!(!g.battlefield.contains(&x));
                resolve(&mut g);
                assert_eq!(
                    g.player(A).unwrap().mana_pool.total(),
                    if flag { 0 } else { 2 }
                );
            }
            55480 | 55481 => {
                if flag {
                    arriving(&mut g, "Grizzly Bears", A);
                }
                let s = entry(&mut g, c);
                g.refresh_continuous_state().unwrap();
                assert_eq!(g.current_power(s), Some(if flag { 4 } else { 2 }));
                for _ in 0..2 {
                    arriving(&mut g, "Grizzly Bears", A);
                    g.refresh_continuous_state().unwrap();
                    assert_eq!(g.current_power(s), Some(4));
                }
            }
            55490 => {
                g = three();
                for p in [B, C] {
                    for _ in 0..2 {
                        place(&mut g, "Grizzly Bears", p, BF);
                    }
                }
                spell(&mut g, c, vec![]);
                d.last = flag;
                pop(&mut g, &mut d);
                assert_eq!(d.seats, vec![(B, 4), (C, 4), (A, 4)]);
                assert!(g.battlefield.len() < 4);
            }
            55534 => {
                put(&mut g, c);
                let x = place(&mut g, "Prodigal Sorcerer", if flag { A } else { B }, GY);
                let k = g.object(x).unwrap().stable_id;
                let s = place(&mut g, "Reanimate", A, Stack);
                g.push_to_stack(StackEntry::new(s, A).with_targets(vec![O(x)]));
                resolve(&mut g);
                let z = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.current_controller(z), Some(A));
                assert_eq!(g.counter_count(z, Plus), 1)
            }
            55588 => {
                let s = put(&mut g, c);
                let mut ids = Vec::new();
                for n in ["Forest", "Island", "Swamp"] {
                    let x = place(&mut g, n, A, Library);
                    ids.push(g.object(x).unwrap().stable_id);
                }
                g.push_to_stack(StackEntry::ability(s, A, vec![Effect::draw(1)]));
                d.last = flag;
                pop(&mut g, &mut d);
                assert_eq!(d.private, vec![(A, true)]);
                assert_eq!(hand(&g, A), 0);
                assert_eq!(g.objects_in_zone(Library).len(), ids.len());
            }
            55590 => {
                g = three();
                let target = place(&mut g, "Air Elemental", if flag { B } else { C }, BF);
                let ids = [A, B, C].map(|p| place(&mut g, "Air Elemental", p, BF));
                spell(&mut g, c, vec![O(target)]);
                resolve(&mut g);
                assert!(!g.battlefield.contains(&target));
                assert_eq!(ids.map(|id| g.damage_on(id)), [0, 1, 1]);
            }
            55624 | 55640 | 55864 => {
                let samut = c.id == 55864;
                let mut names = if samut {
                    vec!["Soul Warden", "Soul's Attendant"]
                } else {
                    vec!["Simulacrum Synthesizer", "Cathodion", "Myr Enforcer"]
                };
                if flag {
                    names.reverse();
                }
                for n in names {
                    place(&mut g, n, A, Library);
                }
                if c.id == 55640 {
                    for _ in 0..4 {
                        place(&mut g, "Forest", A, Library);
                    }
                    let s = g.create_object_from_definition(&c.def, A, Stack);
                    g.object_mut(s).unwrap().x_value = Some(7);
                    g.push_to_stack(StackEntry::new(s, A).with_x(7));
                } else {
                    let x = put(&mut g, c);
                    g.add_counters(x, CounterType::Loyalty, 7).unwrap();
                    activated(&mut g, x, 2, vec![]);
                }
                pop(&mut g, &mut d);
                assert_eq!(g.objects_in_zone(Library).len(), 0);
                if c.id == 55640 {
                    for name in ["Simulacrum Synthesizer", "Cathodion", "Myr Enforcer"] {
                        assert!(g.battlefield.iter().any(|&id| g.current_name(id).as_deref() == Some(name)),
                            "{name} must enter before checking simultaneous triggers");
                    }
                }
                if samut {
                    assert_eq!(drain(&mut g, &mut d), 2);
                    run_all(&mut g, &mut d);
                    assert_eq!(life(&g, A), 22);
                } else {
                    run_all(&mut g, &mut d);
                    assert_eq!(tokens(&g).len(), 2);
                }
            }
            55659 | 55669 => {
                let s = put(&mut g, c);
                let x = place(&mut g, "Elvish Visionary", A, BF);
                fill(&mut g);
                g.player_mut(A).unwrap().energy_counters = 3;
                if flag {
                    g.add_counters(x, Plus, 3).unwrap();
                    change(&mut g, x, Modification::AddAbility(StaticAbility::menace()));
                }
                turn(&mut g, Step::BeginCombat);
                d.ts = vec![O(x)];
                pop(&mut g, &mut d);
                run_all(&mut g, &mut d);
                let z = tokens(&g)[0];
                assert_eq!(hand(&g, A), 1);
                assert_eq!(g.current_power(z), Some(5));
                assert_eq!(g.counter_count(z, Plus), 0);
                assert!(!g.object_has_ability(z, &StaticAbility::menace()));
                assert!(g.object_has_ability(z, &StaticAbility::haste()));
                assert!(g.battlefield.contains(&s));
            }
            55692 => {
                let e = put(&mut g, c);
                let x = creature(&mut g, "Equipped", 2, 2);
                assert!(g.attach_object_to_target(e, Object(x)));
                let y = arriving(&mut g, "Grizzly Bears", A);
                drain(&mut g, &mut d);
                d.no = !flag;
                pop(&mut g, &mut d);
                assert_eq!(
                    g.object(e).unwrap().attached_to,
                    Some(Object(if flag { y } else { x }))
                );
            }
            55715 => {
                let x = put(&mut g, c);
                for i in 1..=4 + flag as usize {
                    effect(&mut g, x, A, Effect::tap(ChooseSpec::SpecificObject(x)));
                    run_all(&mut g, &mut d);
                    assert_eq!(tokens(&g).len(), i.min(3));
                    g.untap(x);
                }
            }
            55740 => {
                let x = g.create_object_from_definition(&c.def, A, GY);
                let k = g.object(x).unwrap().stable_id;
                let y = place(&mut g, "Grizzly Bears", A, if flag { Hand } else { GY });
                if flag {
                    g.move_object_by_effect(y, BF).unwrap();
                }
                stage(&mut g, "Living Death");
                let z = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.current_name(z).as_deref(), Some("Sakashima's Protege"));
            }
            55755 => {
                let x = place(&mut g, "Grizzly Bears", A, BF);
                if flag {
                    place(&mut g, "Hill Giant", A, BF);
                }
                attack(&mut g, &[x]);
                block(&mut g, x, None);
                let y = g.create_object_from_definition(&c.def, A, Hand);
                let k = g.object(y).unwrap().stable_id;
                fund(&mut g, "1u");
                let a = action(&g, y);
                act(&mut g, A, a, &mut d).unwrap();
                assert!(!g.battlefield.contains(&x));
                assert_eq!(hand(&g, A), 2);
                pop(&mut g, &mut d);
                let z = g.find_object_by_stable_id(k).unwrap();
                assert_ne!(g.current_name(z).as_deref(), Some("Grizzly Bears"));
                assert!(g.is_tapped(z));
            }
            55777 => {
                let x = put(&mut g, c);
                place(&mut g, "Abzan Falconer", A, BF);
                if flag {
                    g.remove_summoning_sickness(x);
                    fund(&mut g, "1w");
                    let a = action(&g, x);
                    act(&mut g, A, a, &mut d).unwrap();
                    resolve(&mut g);
                } else {
                    g.add_counters(x, Plus, 1).unwrap();
                    g.refresh_continuous_state().unwrap();
                }
                assert!(g.object_has_ability(x, &StaticAbility::flying()));
            }
            55788 => {
                let x = put(&mut g, c);
                if flag {
                    place(&mut g, "Sol Ring", A, BF);
                }
                attack_one(&mut g, x, &mut d);
                resolve(&mut g);
                assert_eq!(hand(&g, A), flag as usize);
                assert!(g.battlefield.contains(&x));
            }
            55794 | 55795 => {
                let x = place(&mut g, "Grizzly Bears", A, if flag { BF } else { Stack });
                if flag {
                    g.move_object_by_effect(x, GY).unwrap();
                } else {
                    g.push_to_stack(StackEntry::new(x, A));
                    let s = place(&mut g, "Counterspell", B, Stack);
                    g.push_to_stack(StackEntry::new(s, B).with_targets(vec![O(x)]));
                    resolve(&mut g);
                }
                let z = put(&mut g, c);
                assert_eq!(
                    g.objects_in_zone(GY)
                        .iter()
                        .filter(|&&id| g.object(id).unwrap().owner == A)
                        .count(),
                    1
                );
                assert_eq!(count(&g, z), flag as usize);
                if flag {
                    let a = action(&g, z);
                    act(&mut g, A, a, &mut d).unwrap();
                    resolve(&mut g);
                    assert_eq!(hand(&g, A), 1);
                }
            }
            55883 => {
                put(&mut g, c);
                for _ in 0..2 {
                    for n in ["Forest", "Grizzly Bears", "Shock", "Opt"] {
                        place(&mut g, n, A, Library);
                    }
                }
                g.turn.phase = Phase::FirstMain;
                g.turn.step = None;
                g.mark_main_phase_started();
                let mut q = TriggerQueue::new();
                ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
                stack(&mut g, &mut q, &mut d);
                assert_eq!(g.stack.len(), 1);
                if flag {
                    place(&mut g, "Grizzly Bears", A, BF);
                }
                pop(&mut g, &mut d);
                assert_eq!(g.exile.len(), 2 + flag as usize);
            }
            55904 => {
                let x = g.create_object_from_definition(&c.def, A, if flag { BF } else { GY });
                place(&mut g, "Grizzly Bears", A, GY);
                fund(&mut g, "2w");
                assert_eq!(count(&g, x), flag as usize);
            }
            55905 => {
                put(&mut g, c);
                let x = place(&mut g, "Mountain", B, BF);
                g.turn.priority_player = Some(B);
                let a = ironsmith::compute_legal_actions(&g, B)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==x))
                    .unwrap();
                act(&mut g, B, a, &mut d).unwrap();
                drain(&mut g, &mut d);
                assert_eq!(g.stack.len(), 1);
                d.no = !flag;
                pop(&mut g, &mut d);
                drain(&mut g, &mut d);
                assert_eq!(life(&g, A), 20 + flag as i32);
                assert!(g.stack.is_empty());
            }
            55977 => {
                let x = put(&mut g, c);
                for _ in 0..4 {
                    place(&mut g, "Forest", A, BF);
                }
                let y = place(&mut g, "Hill Giant", B, BF);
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
                assert_eq!(g.damage_on(x), if flag { 1 } else { 3 });
                assert_eq!(life(&g, B), 20);
            }
            55979 => {
                let x = put(&mut g, c);
                g.tap(x);
                let p = if flag { B } else { A };
                let y = place(&mut g, "Forest", p, BF);
                let z = place(&mut g, "Grizzly Bears", p, BF);
                g.tap(z);
                g.turn.active_player = p;
                g.refresh_continuous_state().unwrap();
                assert!(g.player_skips_untap_step(p));
                turn(&mut g, Step::Upkeep);
                resolve(&mut g);
                assert!(g.is_tapped(y));
                assert!(!g.is_tapped(z));
                assert_eq!(g.is_tapped(x), flag);
            }
            55986 => {
                fill(&mut g);
                named_cast(&mut g, B, "Opt", ironsmith::ManaSymbol::Blue, &mut d);
                if flag {
                    let x = g.stack[0].object_id;
                    let s = place(&mut g, "Counterspell", A, Stack);
                    g.push_to_stack(StackEntry::new(s, A).with_targets(vec![O(x)]));
                    resolve(&mut g);
                }
                entry(&mut g, c);
                assert_eq!(drain(&mut g, &mut d), 1);
                pop(&mut g, &mut d);
                assert_eq!(hand(&g, A), 1);
                assert_eq!(g.stack.len(), (!flag) as usize);
            }
            55989 => {
                // Both printed Outcast modes are untargeted. Exercise its chooser and
                // Knight of Autumn's targeted mode on the same empty artifact board.
                let s = entry(&mut g, c);
                d.m = vec![flag as usize];
                drain(&mut g, &mut d);
                pop(&mut g, &mut d);
                assert_eq!(g.counter_count(s, Plus), (!flag) as u32);
                assert_eq!(tokens(&g).len(), flag as usize);
                d.m = vec![0];
                d.menus.clear();
                arriving(&mut g, "Knight of Autumn", A);
                drain(&mut g, &mut d);
                assert_eq!(d.menus.first().map(|v| &v.1), Some(&vec![0, 2]));
                assert_eq!(g.stack[0].chosen_modes, Some(vec![0]));
            }
            56007 => {
                let x = entry(&mut g, c);
                run_all(&mut g, &mut d);
                let t = tokens(&g)[0];
                if flag {
                    place(&mut g, "Solemnity", A, BF);
                }
                activate(&mut g, x, vec![]);
                resolve(&mut g);
                assert_eq!(g.counter_count(t, Plus), (!flag) as u32);
                assert!(g.object_has_ability(t, &StaticAbility::trample()));
            }
            56009 => {
                let y = place(&mut g, "Forest", B, BF);
                place(&mut g, "Island", B, Library);
                if flag {
                    change(
                        &mut g,
                        y,
                        Modification::AddAbility(StaticAbility::indestructible()),
                    );
                }
                entry(&mut g, c);
                d.ts = vec![O(y)];
                run_all(&mut g, &mut d);
                assert_eq!(g.battlefield.contains(&y), flag);
                let z = *g
                    .battlefield
                    .iter()
                    .find(|&&id| g.object(id).unwrap().name == "Island")
                    .unwrap();
                assert_eq!(g.current_controller(z), Some(B));
                assert!(g.is_tapped(z));
            }
            56043 => {
                put(&mut g, c);
                fill(&mut g);
                for n in [
                    "Forest",
                    "Opt",
                    "Grizzly Bears",
                    "Centaur Courser",
                    if flag {
                        "Decree of Justice"
                    } else {
                        "Fireball"
                    },
                ] {
                    place(&mut g, n, A, GY);
                }

                if !flag {
                    let mut h = g.clone();
                    place(&mut h, "Giant Spider", A, GY);
                    turn(&mut h, Step::End);
                    assert_eq!(
                        h.stack.len(),
                        1,
                        "five distinct printed values including four"
                    );
                }
                turn(&mut g, Step::End);
                assert_eq!(
                    g.stack.len(),
                    flag as usize,
                    "X card with base mana value {}",
                    if flag { 4 } else { 1 }
                );
                if flag {
                    resolve(&mut g);
                    assert_eq!(hand(&g, A), 1);
                    assert_eq!(life(&g, A), 18);
                }
            }
            56055 => {
                let x = put(&mut g, c);
                for _ in 0..5 {
                    place(&mut g, "Forest", A, Library);
                }
                place(&mut g, "Myr Retriever", A, Library);
                if flag {
                    fund(&mut g, "2");
                }
                attack_one(&mut g, x, &mut d);
                drain(&mut g, &mut d);
                pop(&mut g, &mut d);
                assert_eq!(g.stack.len(), flag as usize);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                assert!(
                    g.exile.is_empty(),
                    "paid={flag}, cards left in exile {:?}",
                    g.exile
                );
            }
            56059 | 56061 => {
                let x = put(&mut g, c);
                let (p, t) = if c.id == 56059 {
                    for _ in 0..2 + flag as usize {
                        place(&mut g, "Grizzly Bears", B, GY);
                    }
                    place(&mut g, "Mortivore", A, Library);
                    let n = 2 + flag as u32;
                    (n, n)
                } else {
                    place(
                        &mut g,
                        if flag {
                            "Wall of Omens"
                        } else {
                            "Grizzly Bears"
                        },
                        A,
                        Library,
                    );
                    if flag { (0, 4) } else { (2, 2) }
                };
                attack_one(&mut g, x, &mut d);
                resolve(&mut g);
                assert_eq!(hand(&g, A), 1);
                assert_eq!(
                    g.turn_store
                        .turn_history
                        .total_life_gained_for_players(&[A]),
                    t
                );
                assert_eq!(
                    g.turn_store.turn_history.total_life_lost_for_players(&[A]),
                    p
                );
                assert_eq!(life(&g, A), 20 + t as i32 - p as i32)
            }
            56080 => {
                let x = put(&mut g, c);
                let y = place(&mut g, "Hill Giant", B, BF);
                attack(&mut g, &[x]);
                block(&mut g, x, flag.then_some(y));
                run_all(&mut g, &mut d);
                assert_eq!(hand(&g, A), flag as usize);
                let before = life(&g, B);
                combat(&mut g, &mut d);
                assert_eq!(g.damage_on(y), 0);
                assert_eq!(life(&g, B) == before, flag);
            }
            56081 => {
                let a = put(&mut g, c);
                let b = put(&mut g, c);
                let mut ids = vec![];
                for (s, n) in [(a, 3), (b, 5)] {
                    g.add_counters(s, CounterType::Fade, n).unwrap();
                    let q = action(&g, s);
                    act(&mut g, A, q, &mut d).unwrap();
                    resolve(&mut g);
                    let t = *tokens(&g).last().unwrap();
                    assert_eq!(g.current_power(t), Some(n as i32 - 1));
                    ids.push(t);
                }
                let gone = flag as usize;
                g.move_object_by_effect([a, b][gone], GY).unwrap();
                run_all(&mut g, &mut d);
                assert_eq!(tokens(&g), vec![ids[1 - gone]]);
            }
            56088 => {
                if flag {
                    place(&mut g, "Glorious Anthem", A, BF);
                }
                let s = entry(&mut g, c);
                run_all(&mut g, &mut d);
                assert_eq!(g.current_power(s), Some(2 + flag as i32));
                assert_eq!(tokens(&g).len(), 1);
                assert!(g.current_has_subtype(tokens(&g)[0], Subtype::Halfling));
            }
            _ => unreachable!(),
        }
    }
}
