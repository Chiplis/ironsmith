//! Sarcomite Myr through Screams from Within.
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
    limit: bool,
    last: bool,
    private: Vec<(PlayerId, bool)>,
    menus: Vec<(usize, Vec<usize>)>,
    choices: Vec<(PlayerId, usize)>,
}
impl DecisionMaker for Plan {
    fn decide_colors(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::ColorsContext,
    ) -> Vec<ironsmith::Color> {
        vec![ironsmith::Color::Red; c.count as usize]
    }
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
        if !self.pick.is_empty() && ids.iter().any(|x| self.pick.contains(x)) {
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
        if c.description.to_lowercase().contains("choose mode")
            || (c.options.len() == 3 && !self.m.is_empty())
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
            return if self.no { vec![] } else { vec![0] };
        }
        if self.last && c.max == 1 {
            if let Some(o) = c.options.iter().rev().find(|x| x.legal) {
                return vec![o.index];
            }
        }
        First.decide_options(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.limit {
            assert_eq!(
                c.requirements
                    .iter()
                    .map(|r| r.max_targets.unwrap_or(4))
                    .sum::<usize>(),
                2
            );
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
    check_and_apply_sbas(g, &mut q).unwrap();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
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
    let (i, p, restrictions) = g
        .current_abilities(x)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(t) => Some((i, t.effects, t.mana_usage_restrictions)),
            _ => None,
        })
        .nth(index)
        .unwrap();
    g.push_to_stack(
        StackEntry::ability(x, A, p)
            .with_ability_index(i)
            .with_mana_usage_restrictions(restrictions, g.chosen_creature_type(x))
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
fn legal(g: &GameState, p: PlayerId, x: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .iter()
        .any(|a| {
            matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x)
                || matches!(a,LegalAction::PlayLand{land_id}if *land_id==x)
        })
}
fn play(g: &mut GameState, x: ObjectId, d: &mut Plan) {
    let a = action(g, x);
    act(g, A, a, d).unwrap();
}
fn reenter(g: &mut GameState, x: ObjectId, d: &mut Plan) -> ObjectId {
    let k = g.object(x).unwrap().stable_id;
    let r = g.move_object_with_etb_processing_with_dm(x, BF, d).unwrap();
    assert!(!r.pending);
    g.refresh_continuous_state().unwrap();
    g.find_object_by_stable_id(k).unwrap()
}
fn trigger_step(g: &mut GameState, step: Step, d: &mut Plan) {
    g.turn.phase = step.containing_phase();
    g.turn.step = Some(step);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    stack(g, &mut q, d);
}
// Preserve resolution-produced events through priority, including sacrifices and dies triggers.
fn resolve_through_priority(g: &mut GameState, d: &mut Plan) {
    use ironsmith::{PriorityLoopState, PriorityResponse};
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    for _ in 0..2 {
        ironsmith::game_loop::apply_priority_response_with_dm(
            g,
            &mut q,
            &mut state,
            &PriorityResponse::PriorityAction(LegalAction::PassPriority),
            d,
        )
        .unwrap();
    }
    check_and_apply_sbas(g, &mut q).unwrap();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    stack(g, &mut q, d);
}
pub(super) fn run(c: &Case) {
    for flag in [false, true] {
        let mut g = game();
        let mut d = Plan::default();
        match c.id {
            56096 => {
                let x = put(&mut g, c);
                let y = place(&mut g, "Ornithopter", A, BF);
                let z = if flag { x } else { y };
                assert!(
                    g.current_has_card_type(z, CardType::Creature)
                        && g.current_has_card_type(z, CardType::Artifact)
                );
                assert_eq!(
                    g.current_colors(z),
                    Some(if flag {
                        ironsmith::ColorSet::BLUE
                    } else {
                        ironsmith::ColorSet::COLORLESS
                    })
                );
            }
            56107 => {
                let s = put(&mut g, c);
                let y = creature(&mut g, "Witness", 2, 2);
                let m = || Modification::AddCardTypes(vec![CardType::Creature]);
                if flag {
                    change(&mut g, s, m());
                }
                assert_eq!(g.current_has_card_type(s, CardType::Creature), flag);
                g.move_object_by_effect(y, GY).unwrap();
                drain(&mut g, &mut d);
                assert_eq!(g.stack.len(), (!flag) as usize);
                if !flag {
                    let mut h = g.clone();
                    resolve(&mut h);
                    assert_eq!(h.counter_count(s, CounterType::Charge), 1);
                    change(&mut g, s, m());
                    resolve(&mut g);
                }
                assert_eq!(g.counter_count(s, CounterType::Charge), 0)
            }
            56143 => {
                let s = put(&mut g, c);
                let pw = place(&mut g, "Jace Beleren", B, BF);
                let before = g.counter_count(pw, CounterType::Loyalty);
                place(&mut g, "Shivan Dragon", A, BF);
                place(&mut g, "Dragon Whelp", A, BF);
                activated(&mut g, s, 2, vec![if flag { P(B) } else { O(pw) }]);
                resolve(&mut g);
                assert_eq!(life(&g, B), if flag { 13 } else { 20 });
                assert_eq!(
                    g.counter_count(pw, CounterType::Loyalty),
                    if flag { before } else { 0 }
                );
                assert!(c.scenario.starts_with("unsupported:"));
            }
            56151 => {
                let x = place(&mut g, "Shivan Dragon", A, if flag { Hand } else { BF });
                spell(&mut g, c, vec![P(B)]);
                g.move_object_by_effect(x, if flag { BF } else { GY })
                    .unwrap();
                resolve(&mut g);
                assert_eq!((life(&g, A), life(&g, B)), (if flag { 20 } else { 18 }, 15))
            }
            56156 => {
                let y = place(&mut g, "Shivan Dragon", A, if flag { Hand } else { BF });
                entry(&mut g, c);
                d.pick = vec![y];
                run_all(&mut g, &mut d);
                assert_eq!(tokens(&g).len(), 1);
                g.move_object_by_effect(y, GY).unwrap();
                assert!(g.current_has_subtype(tokens(&g)[0], Subtype::Treasure));
            }
            56161 => {
                let s = put(&mut g, c);
                let x = place(
                    &mut g,
                    if flag {
                        "Dragon Whelp"
                    } else {
                        "Dragon's Hoard"
                    },
                    A,
                    Hand,
                );
                fund(&mut g, if flag { "2" } else { "1" });
                activated(&mut g, s, 1, vec![]);
                pop(&mut g, &mut d);
                assert_eq!(
                    g.player(A).unwrap().mana_pool.total(),
                    if flag { 4 } else { 3 }
                );
                assert_eq!(legal(&g, A, x), flag);
            }
            56171 | 56172 => {
                let x = put(&mut g, c);
                g.add_counters(x, CounterType::Loyalty, 2).unwrap();
                place(&mut g, "Soul Warden", A, BF);
                activated(&mut g, x, 0, vec![]);
                resolve(&mut g);
                assert!(g.current_has_card_type(x, CardType::Creature));
                assert_eq!(drain(&mut g, &mut d), 0);
                if c.id == 56172 {
                    let y = place(&mut g, "Clone", if flag { A } else { B }, Hand);
                    d.pick = vec![x];
                    let z = reenter(&mut g, y, &mut d);
                    assert_eq!(g.current_name(z), g.current_name(x));
                    assert_eq!(g.counter_count(z, CounterType::Loyalty), 4);
                    assert!(g.current_has_card_type(z, CardType::Planeswalker));
                } else if flag {
                    let y = place(&mut g, "Grizzly Bears", A, Hand);
                    g.move_object_by_effect(y, BF).unwrap();
                    assert_eq!(drain(&mut g, &mut d), 1);
                }
            }
            56186 => {
                let x = put(&mut g, c);
                let y = place(&mut g, if flag { "Opt" } else { "Forest" }, B, Hand);
                d.ts = vec![O(x)];
                d.pick = vec![y];
                named_cast(&mut g, B, "Shock", ironsmith::ManaSymbol::Red, &mut d);
                drain(&mut g, &mut d);
                assert_eq!(g.stack.len(), 2);
                pop(&mut g, &mut d);
                assert_eq!(hand(&g, B), (!flag) as usize);
                assert_eq!(g.stack.len(), flag as usize);
            }
            56189 => {
                put(&mut g, c);
                fill(&mut g);
                for _ in 0..2 {
                    place(&mut g, if flag { "Opt" } else { "Forest" }, B, Library);
                }
                named_cast(&mut g, A, "Opt", ironsmith::ManaSymbol::Blue, &mut d);
                resolve(&mut g);
                named_cast(&mut g, A, "Opt", ironsmith::ManaSymbol::Blue, &mut d);
                assert_eq!(g.stack.len(), 2);
                assert!(g.stack[1].targets.is_empty());
                resolve(&mut g);
                drain(&mut g, &mut d);
                assert_eq!(g.player(B).unwrap().graveyard.len(), 2);
                assert_eq!(g.stack.len(), 1 + flag as usize);
                if flag {
                    assert_eq!(g.stack[1].targets.len(), 1);
                }
            }
            56214 => {
                let s = put(&mut g, c);
                let x = creature(&mut g, "Untapped", 2, 2);
                let y = creature(&mut g, "Tapped", 2, 2);
                g.tap(y);
                if flag {
                    g.tap(s);
                }
                g.refresh_continuous_state().unwrap();
                for z in [x, y] {
                    assert_eq!(
                        g.object_has_ability(z, &StaticAbility::deathtouch()),
                        z == y
                    );
                    assert_eq!(g.object_has_ability(z, &StaticAbility::hexproof()), z == x);
                }
            }
            56223..=56226 => {
                g = three();
                let s = put(&mut g, c);
                let mut chosen = if flag || c.id == 56225 { C } else { B };
                g.set_chosen_player(s, chosen);
                if c.id == 56223 {
                    let x = g.move_object_by_effect(s, Exile).unwrap();
                    d.last = !flag;
                    let z = reenter(&mut g, x, &mut d);
                    let fresh = g.chosen_player(z).unwrap();
                    assert_ne!(fresh, chosen);
                    chosen = fresh;
                }
                let left = c.id == 56225 && flag;
                if left {
                    g.leave_game(C).unwrap();
                }
                let y = creature(&mut g, "Witness", 2, 2);
                attack(&mut g, &[y]);
                combat(&mut g, &mut d);
                run_all(&mut g, &mut d);
                assert_eq!(
                    g.turn_store.turn_history.total_combat_damage_to_player(B),
                    2
                );
                assert_eq!(life(&g, B), if chosen == B { 16 } else { 18 });
                if !left {
                    assert_eq!(
                        g.turn_store
                            .turn_history
                            .total_noncombat_damage_to_players(&[chosen]),
                        2
                    );
                }
            }
            56227 | 56232 => {
                put(&mut g, c);
                fill(&mut g);
                let x = creature(&mut g, "Attacker", 1, 1);
                attack(&mut g, &[x]);
                block(&mut g, x, None);
                let y = place(
                    &mut g,
                    if flag { "Grizzly Bears" } else { "Hill Giant" },
                    A,
                    Hand,
                );
                let k = g.object(y).unwrap().stable_id;
                fund(&mut g, "2ub");
                play(&mut g, y, &mut d);
                assert_eq!(g.stack.len(), 2);
                assert!(g.is_revealed_by_pending_ninjutsu(y));
                assert_eq!(hand(&g, A), 2);
                pop(&mut g, &mut d);
                assert_eq!(hand(&g, A), 3);
                assert!(g.is_revealed_by_pending_ninjutsu(y));
                resolve(&mut g);
                let z = g.find_object_by_stable_id(k).unwrap();
                assert!(
                    g.combat
                        .as_ref()
                        .unwrap()
                        .attackers
                        .iter()
                        .any(|a| a.creature == z)
                );
                assert!(!g.creature_attacked_this_turn(z));
            }
            56237 => {
                let s = put(&mut g, c);
                let x = place(&mut g, "The First Iroan Games", A, BF);
                g.add_counters(x, CounterType::Lore, 3).unwrap();
                if flag {
                    let mut q = TriggerQueue::new();
                    ironsmith::game_loop::add_lore_counters_and_check_chapters(
                        &mut g, x, 1, &mut q,
                    )
                    .unwrap();
                    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                    stack(&mut g, &mut q, &mut d);
                    assert_eq!(g.stack.len(), 1);
                }
                activate(&mut g, s, vec![]);
                resolve(&mut g);
                drain(&mut g, &mut d);
                assert_eq!(g.stack.len(), 1);
                assert_eq!(g.counter_count(x, CounterType::Lore), 4 + flag as u32)
            }
            56293 => {
                put(&mut g, c);
                let x = place(&mut g, "Isamaru, Hound of Konda", B, BF);
                g.set_as_commander(x, B);
                let k = g.object(x).unwrap().stable_id;
                g.move_object_by_effect(x, GY).unwrap();
                d.no = !flag;
                let mut q = TriggerQueue::new();
                ironsmith::game_loop::check_and_apply_sbas_with(&mut g, &mut q, &mut d).unwrap();
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                stack(&mut g, &mut q, &mut d);
                assert_eq!(
                    g.object(g.find_object_by_stable_id(k).unwrap())
                        .unwrap()
                        .zone,
                    if flag { Zone::Command } else { GY }
                );
                resolve(&mut g);
                assert_eq!(g.ring_temptations(A), 1);
            }
            56323 => {
                let s = put(&mut g, c);
                let y = place(&mut g, "Grizzly Bears", A, GY);
                d.ts = vec![O(y)];
                attack_one(&mut g, s, &mut d);
                resolve(&mut g);
                let t = tokens(&g)[0];
                turn(&mut g, Step::End);
                let bearer = if flag {
                    let x = g.move_object_by_effect(s, Exile).unwrap();
                    g.move_object_by_effect(x, BF).unwrap()
                } else {
                    s
                };
                g.set_ring_bearer(A, bearer);
                resolve(&mut g);
                assert_eq!(g.battlefield.contains(&t), !flag);
            }
            56331 | 56332 => {
                let x = creature(&mut g, "Attacker", 4, 4);
                let y = place(
                    &mut g,
                    if c.id == 56331 {
                        "Stuffy Doll"
                    } else {
                        "Air Elemental"
                    },
                    B,
                    BF,
                );
                let s = g.create_object_from_definition(&c.def, A, Stack);
                if c.id == 56331 {
                    g.set_chosen_player(y, A);
                    g.push_to_stack(
                        StackEntry::new(s, A)
                            .with_chosen_modes(Some(vec![1, 2]))
                            .with_targets(vec![O(y), P(B)]),
                    );
                    resolve(&mut g);
                    assert_eq!(g.damage_on(y), 3);
                    assert_eq!(drain(&mut g, &mut d), 2);
                } else {
                    attack(&mut g, &[x]);
                    block(&mut g, x, Some(y));
                    g.push_to_stack(
                        StackEntry::new(s, A)
                            .with_chosen_modes(Some(vec![0, 1]))
                            .with_targets(vec![P(A), O(y)]),
                    );
                    resolve(&mut g);
                    assert_eq!(g.damage_on(y), 2);
                    g.turn.step = Some(Step::CombatDamage);
                    let prompt = ironsmith::game_loop::next_combat_damage_assignment_prompt(
                        &g,
                        g.combat.as_ref().unwrap(),
                        false,
                        None,
                    )
                    .unwrap();
                    let n = if flag { 3 } else { 2 };
                    assert_eq!(
                        prompt.validate(&g, &[(O(y), 4 - n), (P(B), n)]).is_ok(),
                        !flag
                    );
                }
            }
            56343 => {
                let x = put(&mut g, c);
                let y = creature(&mut g, "Target", 4, 4);
                fill(&mut g);
                activate(&mut g, x, vec![O(y)]);
                g.move_object_by_effect(x, GY).unwrap();
                if flag {
                    g.move_object_by_effect(y, Exile).unwrap();
                }
                resolve(&mut g);
                assert_eq!(hand(&g, A), (!flag) as usize);
            }
            56373 | 56374 | 56377 | 56379 => {
                let s = put(&mut g, c);
                let x = creature(&mut g, "Target", 3, 3);
                let y = place(&mut g, "Lonely Sandbar", A, Hand);
                fill(&mut g);
                fund(&mut g, "4u");
                play(&mut g, y, &mut d);
                drain(&mut g, &mut d);
                assert_eq!(g.stack.len(), 2);
                assert!(g.stack[1].targets.is_empty());
                if c.id == 56379 && flag {
                    g.move_object_by_effect(s, GY).unwrap();
                }
                d.ts = vec![O(x)];
                pop(&mut g, &mut d);
                drain(&mut g, &mut d);
                assert_eq!(g.stack.len(), 2);
                assert_eq!(g.stack[1].targets, d.ts);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 2);
                assert_eq!(life(&g, A), 20);
                let invalid = c.id == 56373 && flag;
                if invalid {
                    g.move_object_by_effect(x, Exile).unwrap();
                }
                resolve(&mut g);
                assert_eq!(life(&g, A), if invalid { 20 } else { 22 });
                if !invalid {
                    assert_eq!(g.damage_on(x), 2);
                }
            }
            56382 => {
                let s = put(&mut g, c);
                fill(&mut g);
                if flag {
                    g.add_counters(s, CounterType::Charge, 2).unwrap();
                }
                turn(&mut g, Step::BeginCombat);
                resolve(&mut g);
                let n = if flag { 3 } else { 1 };
                assert_eq!(hand(&g, A), n);
                assert_eq!(life(&g, A), 20 - n as i32)
            }
            56389 => {
                let y = creature(&mut g, "Mine", 2, 2);
                if flag {
                    change(&mut g, y, Modification::ChangeController(B));
                }
                d.ts = vec![O(y)];
                cast(&mut g, c, "u", &mut d);
                resolve(&mut g);
                assert_eq!((hand(&g, A), hand(&g, B)), (1, 0));
            }
            56409 | 56410 => {
                let s = put(&mut g, c);
                let y = place(&mut g, "Grizzly Bears", B, BF);
                assert_eq!(count(&g, s), 0);
                d.last = flag;
                effect(&mut g, s, A, Effect::sacrifice_source());
                assert_eq!(drain(&mut g, &mut d), 2);
                pop(&mut g, &mut d);
                assert!(matches!(life(&g, A), 18 | 22));
                pop(&mut g, &mut d);
                assert_eq!(life(&g, A), 20);
                assert!(!g.battlefield.contains(&y));
            }
            56417 => {
                let y = place(&mut g, "Forest", A, GY);
                let k = g.object(y).unwrap().stable_id;
                let x = entry(&mut g, c);
                d.ts = vec![O(y)];
                run_all(&mut g, &mut d);
                let z = g.find_object_by_stable_id(k).unwrap();
                if flag {
                    change(&mut g, x, Modification::ChangeController(B));
                } else {
                    g.move_object_by_effect(x, GY).unwrap();
                }
                assert!(legal(&g, A, z));
                g.turn.active_player = B;
                g.turn.priority_player = Some(B);
                assert!(!legal(&g, B, z))
            }
            56431 => {
                let s = put(&mut g, c);
                g.set_chosen_player(s, B);
                let z = place(&mut g, "Healing Salve", B, Stack);
                g.push_to_stack(
                    StackEntry::new(z, B)
                        .with_chosen_modes(Some(vec![1]))
                        .with_targets(vec![P(B)]),
                );
                resolve(&mut g);
                d.last = flag;
                g.push_to_stack(StackEntry::ability(
                    s,
                    A,
                    vec![Effect::deal_damage(2, ChooseSpec::SpecificPlayer(B))],
                ));
                pop(&mut g, &mut d);
                assert!(d.opts.contains(&B));
                assert!(matches!(life(&g, B), 19 | 20));
            }
            56434 => {
                g = three();
                let s = put(&mut g, c);
                g.set_chosen_player(s, if flag { B } else { C });
                let def = CardDefinitionBuilder::new(CardId::new(), "Siege")
                    .card_types(vec![CardType::Battle])
                    .subtypes(vec![Subtype::Siege])
                    .defense(6)
                    .build();
                let y = g.create_object_from_definition(&def, B, BF);
                assert!(g.set_battle_protector(y, C));
                effect(
                    &mut g,
                    s,
                    A,
                    Effect::deal_damage(2, ChooseSpec::SpecificObject(y)),
                );
                assert_eq!(
                    g.counter_count(y, CounterType::Defense),
                    if flag { 2 } else { 4 }
                )
            }
            56456 => {
                let a = place(&mut g, "Grizzly Bears", B, BF);
                let b = place(&mut g, "Hill Giant", B, BF);
                let t = place(&mut g, "Air Elemental", B, BF);
                change(&mut g, t, Modification::AddAbility(StaticAbility::shroud()));
                let mut n = 0;
                for seed in 1..=64 {
                    let mut h = g.clone();
                    h.set_random_seed(seed + 64 * flag as u64);
                    entry(&mut h, c);
                    drain(&mut h, &mut d);
                    let ts = &h.stack[0].targets;
                    assert!(*ts == [O(a)] || *ts == [O(b)]);
                    n += usize::from(*ts == [O(a)]);
                }
                assert!(
                    (14..=50).contains(&n),
                    "one of two legal targets chosen {n} of 64 times"
                );
            }
            56457 => {
                let x = put(&mut g, c);
                let y = place(&mut g, "Grizzly Bears", B, BF);
                let z = place(&mut g, "Air Elemental", B, BF);
                attack_one(&mut g, x, &mut d);
                d.no = !flag;
                pop(&mut g, &mut d);
                assert_eq!(g.turn.step, Some(Step::DeclareAttackers));
                assert_eq!(g.damage_on(y), flag as u32);
                assert_eq!(g.damage_on(z), 0)
            }
            56459 => {
                g = three();
                put(&mut g, c);
                for p in if flag { [C, B] } else { [B, C] } {
                    d.ts = vec![P(p)];
                    trigger_step(&mut g, Step::Upkeep, &mut d);
                    assert_eq!(g.stack[0].targets, d.ts);
                    resolve(&mut g);
                }
                assert_eq!((life(&g, B), life(&g, C)), (19, 19))
            }
            56491 => {
                // Bound trigger expansion so a missed mandatory loop cannot hang a corpus run.
                struct Guard(std::cell::Cell<u32>);
                impl DecisionMaker for Guard {
                    fn awaiting_choice(&self) -> bool {
                        let n = self.0.get();
                        assert!(
                            n < 256,
                            "mandatory Reckoner loop not stopped after 256 decision checks"
                        );
                        self.0.set(n + 1);
                        false
                    }
                    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
                        First.decide_targets(g, c)
                    }
                }
                let y = g.create_object_from_definition(&c.def, B, BF);
                if flag {
                    put(&mut g, c);
                } else {
                    place(&mut g, "Sol Ring", A, BF);
                }
                let s = place(&mut g, "Shock", A, Stack);
                g.push_to_stack(StackEntry::new(s, A).with_targets(vec![O(y)]));
                let ev = ironsmith::TriggerEvent::new_with_provenance(
                    ironsmith::events::BecomesTargetedEvent::from_stack_entry(O(y), &g.stack[0]),
                    Default::default(),
                );
                let mut q = TriggerQueue::new();
                for t in ironsmith::check_triggers(&g, &ev) {
                    q.add(t);
                }
                assert_eq!(q.entries.len(), 1);
                let mut guard = Guard(Default::default());
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut guard).unwrap();
                if flag {
                    use ironsmith::decision::{GameProgress, GameResult};
                    assert!(
                        matches!(
                            ironsmith::game_loop::advance_priority_with_dm(
                                &mut g, &mut q, &mut guard
                            )
                            .unwrap(),
                            GameProgress::GameOver(GameResult::Draw)
                        ),
                        "forced loop must draw the game"
                    );
                } else {
                    assert_eq!(g.stack.len(), 2);
                }
            }
            56493 => {
                let s = put(&mut g, c);
                attack_one(&mut g, s, &mut d);
                assert_eq!(g.stack.len(), 1);
                if flag {
                    g.add_counters(s, Plus, 1).unwrap();
                }
                resolve(&mut g);
                assert_eq!(tokens(&g).len(), flag as usize)
            }
            56511 => {
                let x = put(&mut g, c);
                let y = place(
                    &mut g,
                    if flag { "Grizzly Bears" } else { "Hill Giant" },
                    A,
                    BF,
                );
                g.remove_summoning_sickness(x);
                g.remove_summoning_sickness(y);
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                assert!(!super::myriad::attacks(&g, &[(x, B)]));
                assert_eq!(super::myriad::attacks(&g, &[(x, B), (y, B)]), flag)
            }
            56541 | 56542 => {
                let s = place(&mut g, "Hill Giant", B, Stack);
                g.push_to_stack(StackEntry::new(s, B));
                place(&mut g, "Griselbrand", A, Library);
                place(&mut g, "Forest", B, Library);
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::BeginCombat);
                spell(&mut g, c, vec![O(s)]);
                resolve(&mut g);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                g.turn.phase = Phase::NextMain;
                g.turn.step = None;
                g.mark_main_phase_started();
                let mut q = TriggerQueue::new();
                ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
                stack(&mut g, &mut q, &mut d);
                assert_eq!(g.stack.len(), 1);
                d.no = !flag;
                pop(&mut g, &mut d);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 4 * flag as u32)
            }
            56567..=56569 => {
                let s = put(&mut g, c);
                g.set_class_level(s, if c.id == 56569 { 3 } else { 2 });
                fill(&mut g);
                for _ in 0..8 {
                    place(&mut g, "Forest", B, Library);
                }
                if c.id == 56567 {
                    let land = place(&mut g, "Evolving Wilds", A, BF);
                    d.ts = vec![P(if flag { B } else { A })];
                    play(&mut g, land, &mut d);
                    drain(&mut g, &mut d);
                    assert_eq!(g.stack.len(), 2);
                    let p = if flag { B } else { A };
                    let n = g.player(p).unwrap().library.len();
                    resolve(&mut g);
                    assert_eq!(g.player(p).unwrap().library.len(), n - 2);
                    assert_eq!(g.stack.len(), 1)
                } else if c.id == 56568 {
                    if flag {
                        place(&mut g, "Fervor", A, BF);
                    }
                    let spell = place(&mut g, "All Is Dust", A, Stack);
                    g.push_to_stack(StackEntry::new(spell, A));
                    d.ts = vec![P(B)];
                    resolve_through_priority(&mut g, &mut d);
                    assert!(!g.battlefield.contains(&s));
                    assert_eq!(g.stack.len(), 1 + flag as usize);
                    run_all(&mut g, &mut d);
                    assert_eq!(g.player(B).unwrap().graveyard.len(), 2 + 2 * flag as usize);
                } else {
                    let y = place(
                        &mut g,
                        if flag { "Hill Giant" } else { "Grizzly Bears" },
                        A,
                        BF,
                    );
                    let k = g.object(y).unwrap().stable_id;
                    let a = place(&mut g, "Sol Ring", A, BF);
                    let b = place(&mut g, "Mind Stone", A, BF);
                    d.pick = vec![a, b, y];
                    turn(&mut g, Step::End);
                    pop(&mut g, &mut d);
                    let z = g.find_object_by_stable_id(k).unwrap();
                    assert!(g.battlefield.contains(&z));
                    assert_ne!(y, z);
                    assert_eq!(g.counter_count(z, CounterType::Finality), 1)
                }
            }
            56582 | 56583 => {
                let x = put(&mut g, c);
                let y = place(&mut g, "Crown of Empires", A, BF);
                place(&mut g, "Throne of Empires", A, BF);
                activate(&mut g, x, vec![P(B)]);
                if flag {
                    if c.id == 56582 {
                        change(
                            &mut g,
                            y,
                            Modification::AddCardTypes(vec![CardType::Enchantment]),
                        );
                        change(
                            &mut g,
                            y,
                            Modification::RemoveCardTypes(vec![CardType::Artifact]),
                        );
                    } else {
                        g.move_object_by_effect(y, GY).unwrap();
                    }
                }
                resolve(&mut g);
                assert_eq!(life(&g, B), if flag { 19 } else { 17 })
            }
            56585 => {
                let x = put(&mut g, c);
                let y = place(&mut g, "Ornithopter", B, BF);
                g.add_counters(y, Plus, 2).unwrap();
                if flag {
                    change(&mut g, y, Modification::AddAbility(StaticAbility::menace()));
                }
                attack(&mut g, &[x]);
                d.ts = vec![O(y)];
                combat(&mut g, &mut d);
                resolve(&mut g);
                let t = tokens(&g)[0];
                assert_eq!(g.current_power(t), Some(0));
                assert_eq!(g.counter_count(t, Plus), 0);
                assert!(!g.object_has_ability(t, &StaticAbility::menace()))
            }
            56590..=56592 => {
                let n = if c.id == 56592 {
                    "Bonesplitter"
                } else {
                    "Shivan Dragon"
                };
                let y = place(&mut g, n, B, BF);
                let id = g.create_object_from_definition(&c.def, A, Hand);
                d.pick = vec![y];
                let x = reenter(&mut g, id, &mut d);
                fund(&mut g, if flag { "g" } else { "r" });
                assert!(!g.object_has_ability(x, &StaticAbility::flying()));
                if c.id == 56592 {
                    let z = creature(&mut g, "Target", 2, 2);
                    d.ts = vec![O(z)];
                    play(&mut g, x, &mut d);
                    resolve(&mut g);
                    assert!(g.object(x).unwrap().attached_to.is_none());
                    assert_eq!(g.current_power(z), Some(2));
                } else {
                    let n = g.current_power(x).unwrap();
                    play(&mut g, x, &mut d);
                    resolve(&mut g);
                    assert_eq!(g.current_power(x), Some(n + 1));
                    assert_eq!(g.current_power(y), Some(5));
                }
            }
            56611 => {
                let a = place(&mut g, "Opt", A, GY);
                let b = place(&mut g, if flag { "Ponder" } else { "Shock" }, A, GY);
                place(&mut g, "Disentomb", A, GY);
                entry(&mut g, c);
                d.limit = true;
                d.ts = vec![O(a), O(b)];
                drain(&mut g, &mut d);
                resolve(&mut g);
                assert_eq!(hand(&g, A), 2);
            }
            56625 => {
                let x = put(&mut g, c);
                let y = place(
                    &mut g,
                    if flag { "Grizzly Bears" } else { "Hill Giant" },
                    B,
                    BF,
                );
                let k = g.object(y).unwrap().stable_id;
                attack(&mut g, &[x]);
                block(&mut g, x, Some(y));
                combat(&mut g, &mut d);
                let z = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.stack[0].targets, vec![O(z)]);
                pop(&mut g, &mut d);
                let back = g.find_object_by_stable_id(k).unwrap();
                assert!(g.battlefield.contains(&back));
                assert_eq!(g.current_controller(back), Some(A))
            }
            56666 | 56667 => {
                let x = put(&mut g, c);
                place(&mut g, "Shivan Dragon", A, Library);
                fund(&mut g, "2");
                play(&mut g, x, &mut d);
                pop(&mut g, &mut d);
                let y = g.player(A).unwrap().graveyard[0];
                if flag {
                    g.move_object_by_effect(y, Exile).unwrap();
                }
                assert_eq!(g.current_name(x).as_deref(), Some("Shivan Dragon"));
                fund(&mut g, "2");
                assert_eq!(count(&g, x), 0);
                fund(&mut g, "r");
                assert_eq!(count(&g, x), 1);
            }
            56684 => {
                let y = place(&mut g, "Forest", B, BF);
                if flag {
                    place(&mut g, "Prodigal Sorcerer", B, BF);
                }
                d.ts = vec![O(y)];
                cast(&mut g, c, "4r", &mut d);
                assert_eq!(g.stack[0].targets, d.ts);
                resolve(&mut g);
                assert!(!g.battlefield.contains(&y));
                if flag {
                    assert_eq!(g.damage_on(g.battlefield[0]), 1)
                }
            }
            56717 => {
                let x = put(&mut g, c);
                let y = if flag {
                    change(
                        &mut g,
                        x,
                        Modification::AddCardTypes(vec![CardType::Artifact]),
                    );
                    x
                } else {
                    place(&mut g, "Ornithopter", A, BF)
                };
                let a = creature(&mut g, "Attacker", 2, 2);
                let b = place(&mut g, "Hill Giant", B, BF);
                d.ts = vec![O(a)];
                d.pick = vec![y];
                play(&mut g, x, &mut d);
                assert!(g.is_tapped(y));
                resolve(&mut g);
                attack(&mut g, &[a]);
                assert!(!can_block(&g, a, b));
            }
            56722 => {
                let s = put(&mut g, c);
                let x = creature(&mut g, "Beam", 2, 2);
                if flag {
                    place(&mut g, "Thalia, Guardian of Thraben", B, BF);
                }
                let y = place(&mut g, "Opt", A, GY);
                fill(&mut g);
                fund(&mut g, "u");
                assert_eq!(legal(&g, A, y), !flag);
                if flag {
                    fund(&mut g, "1");
                }
                d.pick = vec![x];
                play(&mut g, y, &mut d);
                assert!(g.battlefield.contains(&s));
                assert!(!g.battlefield.contains(&x));
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                assert_eq!(
                    ironsmith::UnifiedObjectSnapshot::from_object(
                        g.object(g.stack[0].object_id).unwrap(),
                        &g
                    )
                    .mana_value(),
                    1
                );
                resolve(&mut g);
                assert_eq!(g.exile.len(), 1)
            }
            56726 => {
                let x = place(&mut g, "Grizzly Bears", B, BF);
                for z in [Library, Hand, GY] {
                    place(&mut g, "Grizzly Bears", B, z);
                }
                if flag {
                    change(
                        &mut g,
                        x,
                        Modification::AddCardTypes(vec![CardType::Enchantment]),
                    );
                }
                let y = g.create_object_from_definition(&c.def, A, Hand);
                fund(&mut g, "2ww");
                assert_eq!(legal(&g, A, y), flag);
                if flag {
                    d.ts = vec![O(x)];
                    play(&mut g, y, &mut d);
                    pop(&mut g, &mut d);
                    assert_eq!(g.exile.len(), 4);
                }
            }
            56734 => {
                let x = place(&mut g, "Mortivore", A, GY);
                if flag {
                    place(&mut g, "Grizzly Bears", B, GY);
                }
                g.refresh_continuous_state().unwrap();
                assert_eq!(
                    g.current_toughness(x),
                    Some(1 + flag as i32),
                    "Mortivore before exile"
                );
                spell(&mut g, c, vec![O(x)]);
                resolve(&mut g);
                assert_eq!(g.exile.len(), 1);
                assert_eq!(tokens(&g).len(), 1 + flag as usize);
            }
            56735 => {
                use ironsmith::grant_registry::{GrantSource, PlayFromConstraints};
                let s = creature(&mut g, "Witness", 1, 1);
                for n in ["Forest", "Grizzly Bears", "Fervor"] {
                    place(&mut g, n, A, GY);
                }
                if flag {
                    place(&mut g, "Sol Ring", A, GY);
                }
                let x = g.create_object_from_definition(&c.def, A, GY);
                g.effect_store.grant_registry.grant_play_from_to_card(
                    x,
                    GY,
                    A,
                    PlayFromConstraints::default(),
                    GrantSource::Effect {
                        source_id: s,
                        expires_end_of_turn: g.turn.turn_number,
                    },
                );
                fill(&mut g);
                fund(&mut g, "4uu");
                play(&mut g, x, &mut d);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 2 * flag as u32);
                resolve(&mut g);
                assert_eq!(hand(&g, A), 3);
            }
            56781 => {
                put(&mut g, c);
                for _ in 0..6 {
                    place(&mut g, "Forest", A, GY);
                }
                let x = place(&mut g, "Forest", A, BF);
                let k = g.object(x).unwrap().stable_id;
                effect(&mut g, x, A, Effect::sacrifice_source());
                drain(&mut g, &mut d);
                if flag {
                    let y = g.find_object_by_stable_id(k).unwrap();
                    g.move_object_by_effect(y, Exile).unwrap();
                }
                resolve(&mut g);
                let t = tokens(&g)[0];
                assert!(g.is_tapped(t));
                assert_eq!(g.current_name(t) == Some(c.name.clone()), !flag);
            }
            56785 => {
                if flag {
                    place(&mut g, "Forest", A, Library);
                }
                cast(&mut g, c, "3gw", &mut d);
                assert!(g.stack[0].optional_costs_paid.was_kicked());
                pop(&mut g, &mut d);
                assert_eq!(tokens(&g).len(), 2);
                assert_eq!(g.battlefield.len(), 2 + flag as usize);
            }
            56793..=56795 => {
                fill(&mut g);
                for _ in 0..if c.id == 56793 { 2 } else { 1 } {
                    spell(&mut g, c, vec![]);
                    resolve(&mut g);
                }
                if c.id == 56794 {
                    g.turn.active_player = B;
                    let x = place(&mut g, "Dryad Arbor", A, Hand);
                    assert!(!legal(&g, A, x));
                }
                let x = place(&mut g, "Grizzly Bears", A, Hand);
                let y = place(&mut g, "Hill Giant", A, Hand);
                fund(&mut g, "4gr");
                if flag || c.id == 56794 {
                    g.turn.phase = Phase::Combat;
                    g.turn.step = Some(Step::BeginCombat);
                }
                assert!(legal(&g, A, x));
                assert!(legal(&g, A, y));
                play(&mut g, x, &mut d);
                resolve(&mut g);
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::BeginCombat);
                assert!(!legal(&g, A, y));
            }
            56801 | 56804 => {
                let a = place(&mut g, "Glorious Anthem", A, BF);
                let b = place(&mut g, "Grizzly Bears", B, BF);
                let land = place(&mut g, "Forest", B, BF);
                g.tap(a);
                g.tap(b);
                g.tap(land);
                let mut changed = false;
                for seed in 1..=12 {
                    let mut h = g.clone();
                    h.set_random_seed(seed + flag as u64 * 12);
                    spell(&mut h, c, vec![]);
                    pop(&mut h, &mut d);
                    assert!(h.stack.is_empty());
                    assert!(h.is_tapped(land) && !h.is_tapped(a) && !h.is_tapped(b));
                    assert_eq!(h.current_controller(land), Some(B));
                    let (p, q) = (h.current_controller(a), h.current_controller(b));
                    changed |= p != Some(A) || q != Some(B);
                    assert_eq!(h.current_power(b), Some(if p == q { 3 } else { 2 }));
                }
                assert!(changed)
            }
            56806 => {
                let x = place(&mut g, "Sol Ring", A, GY);
                let y = place(&mut g, "Mind Stone", A, BF);
                let k = g.object(x).unwrap().stable_id;
                let l = g.object(y).unwrap().stable_id;
                if flag {
                    place(&mut g, "Rest in Peace", A, BF);
                }
                spell(&mut g, c, vec![]);
                resolve(&mut g);
                assert!(
                    g.battlefield
                        .contains(&g.find_object_by_stable_id(k).unwrap())
                );
                assert_eq!(
                    g.object(g.find_object_by_stable_id(l).unwrap())
                        .unwrap()
                        .zone,
                    if flag { Exile } else { GY }
                )
            }
            56808 => {
                put(&mut g, c);
                let a = place(
                    &mut g,
                    if flag { "Thran Dynamo" } else { "Mind Stone" },
                    A,
                    BF,
                );
                let y = place(&mut g, "Sculpting Steel", A, Hand);
                d.pick = vec![a];
                let z = reenter(&mut g, y, &mut d);
                assert_eq!(g.current_name(z), g.current_name(a));
                let x = g.move_object_by_effect(z, GY).unwrap();
                d.pick.clear();
                if flag {
                    d.ts = vec![O(x)];
                }
                drain(&mut g, &mut d);
                assert_eq!(g.stack.len(), flag as usize);
                if flag {
                    resolve(&mut g);
                    assert_eq!(hand(&g, A), 1);
                }
            }
            56849 => {
                let y = place(&mut g, "Sol Ring", A, if flag { BF } else { GY });
                place(&mut g, "Mind Stone", A, GY);
                spell(&mut g, c, vec![P(B)]);
                g.move_object_by_effect(y, if flag { GY } else { Exile })
                    .unwrap();
                resolve(&mut g);
                assert_eq!(life(&g, B), if flag { 18 } else { 19 });
            }
            56859 => {
                let x = put(&mut g, c);
                let y = creature(&mut g, "Witness", 1, 1);
                fill(&mut g);
                let ids = if flag { vec![x, y] } else { vec![x] };
                d.ts = vec![P(A)];
                let mut q = attack(&mut g, &ids);
                stack(&mut g, &mut q, &mut d);
                resolve(&mut g);
                assert_eq!(g.player(A).unwrap().graveyard.len(), ids.len());
            }
            56864 => {
                let x = put(&mut g, c);
                let k = g.object(x).unwrap().stable_id;
                let y = creature(&mut g, "Host", 2, 2);
                let z = creature(&mut g, "Next", 2, 2);
                assert!(g.attach_object_to_target(x, Object(y)));
                if flag {
                    change(&mut g, x, Modification::ChangeController(B));
                }
                g.refresh_continuous_state().unwrap();
                assert_eq!(g.current_controller(x), Some(if flag { B } else { A }));
                let doom = place(&mut g, "Doom Blade", A, Stack);
                g.push_to_stack(StackEntry::new(doom, A).with_targets(vec![O(y)]));
                d.pick = vec![z];
                resolve_through_priority(&mut g, &mut d);
                assert!(!g.battlefield.contains(&y));
                run_all(&mut g, &mut d);
                let id = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.object(id).unwrap().zone, if flag { GY } else { BF });
                if !flag {
                    assert_eq!(g.object(id).unwrap().attached_to, Some(Object(z)));
                }
            }
            _ => unreachable!(),
        }
    }
}
