//! Compare legal declaration sets before and after adding combat costs or restrictions.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget as At, AttackerDeclaration, CombatState, DecisionMaker, StackEntry,
    StaticAbility as S, Step, Target, TriggerQueue, Until,
    combat_state::declare_blockers,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::{BlockerDeclaration, SelectFirstDecisionMaker as First},
    decisions::context::{BooleanContext, TargetsContext},
    game_loop::{
        apply_attacker_declarations_with_dm, apply_multiplayer_blocker_declarations,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with,
    },
    object::AttachmentTarget,
};
fn named(name: &str) -> CardDefinition {
    super::subject(&json!({"route":name.to_lowercase().split(|c:char|!c.is_ascii_alphanumeric()).filter(|x|!x.is_empty()).collect::<Vec<_>>().join("-"),"faces":[name]})).remove(0)
}
fn place(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Zone::Battlefield);
    g.remove_summoning_sickness(x);
    x
}
fn unit() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(3, 4))
        .build()
}
fn body(g: &mut GameState, p: PlayerId) -> ObjectId {
    place(g, p, &unit())
}
fn grant(g: &mut GameState, x: ObjectId, s: S) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(
            src,
            A,
            EffectTarget::Specific(x),
            Modification::AddAbility(s),
        )
        .until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
struct Choose(bool, Option<ObjectId>);
impl DecisionMaker for Choose {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 && c.can_accept
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(t) = self.1 {
            assert!(c.requirements[0].legal_targets.contains(&Target::Object(t)));
            vec![Target::Object(t)]
        } else {
            First.decide_targets(g, c)
        }
    }
}
// Choose a legal card even for a "may" search. The default picks the minimum (often zero).
fn resolve(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(g, &mut Choose(yes, None))
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn entry(g: &GameState, s: ObjectId, activated: bool, n: usize, ts: Vec<Target>) -> StackEntry {
    let (i, es) = g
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
        .expect("printed ability");
    let obj = g.object(s).unwrap();
    StackEntry::ability(s, g.current_controller(s).unwrap(), es)
        .with_ability_index(i)
        .with_source_info(obj.stable_id, obj.name.to_string())
        .with_targets(ts)
}
fn stage(g: &mut GameState, s: ObjectId, act: bool, n: usize, ts: Vec<Target>) {
    let e = entry(g, s, act, n, ts);
    g.push_to_stack(e);
    resolve(g, true);
}
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) {
    let s = g.create_object_from_definition(d, p, Zone::Stack);
    g.push_to_stack(StackEntry::new(s, p).with_targets(ts));
    resolve(g, true)
}
fn attack(g: &mut GameState, pairs: &[(ObjectId, At)]) -> Result<TriggerQueue, String> {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    g.refresh_continuous_state().unwrap();
    let mut co = CombatState::default();
    let mut q = TriggerQueue::new();
    let ds = pairs
        .iter()
        .map(|(x, t)| AttackerDeclaration {
            creature: *x,
            target: t.clone(),
        })
        .collect::<Vec<_>>();
    apply_attacker_declarations_with_dm(g, &mut co, &mut q, &ds, &mut Choose(true, None))
        .map_err(|e| format!("{e:?}"))?;
    g.combat = Some(co);
    g.refresh_continuous_state().unwrap();
    Ok(q)
}
fn start(g: &mut GameState, xs: &[ObjectId]) -> TriggerQueue {
    attack(
        g,
        &xs.iter().map(|&x| (x, At::Player(B))).collect::<Vec<_>>(),
    )
    .unwrap()
}
fn trig(g: &mut GameState, mut q: TriggerQueue, s: ObjectId, t: Option<ObjectId>, n: usize) {
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(g, &mut q, &mut Choose(true, t)).unwrap();
    assert_eq!(g.stack.len(), n);
}
fn legal(g: &GameState, ds: &[(ObjectId, ObjectId)]) -> bool {
    let mut h = g.clone();
    h.turn.step = Some(Step::DeclareBlockers);
    let mut co = h.combat.take().unwrap();
    h.combat = Some(co.clone());
    declare_blockers(&h, &mut co, ds.to_vec()).is_ok()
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
    apply_multiplayer_blocker_declarations(g, &mut combat, &mut q, &ds).unwrap();
    assert!(combat.block_declaration_complete);
    g.combat = Some(combat);
    q
}
use ironsmith::{CardType as T, Subtype};
fn attach(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    g.refresh_continuous_state().unwrap();
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn power(g: &GameState, x: ObjectId) -> i32 {
    g.current_power(x).unwrap()
}
fn drain(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn last(g: &mut GameState, s: ObjectId, ts: Vec<Target>) {
    let n = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a.kind, AbilityKind::Activated(_)))
        .count();
    stage(g, s, true, n - 1, ts);
}
fn damage(g: &mut GameState) -> TriggerQueue {
    g.turn.step = Some(Step::CombatDamage);
    let co = g.combat.clone().unwrap();
    let ev = ironsmith::execute_combat_damage_step(g, &co, false);
    let mut q = TriggerQueue::new();
    ironsmith::queue_combat_damage_triggers(g, &ev, &mut q);
    q
}
use super::myriad::{act, fund};
use Zone::{Battlefield as F, Exile as X, Graveyard as G, Hand as H, Library as L};
use ironsmith::{ChooseSpec, Effect, LegalAction};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn offer(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
}
fn options(g: &GameState, x: ObjectId) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
        .collect()
}
fn enter(g: &mut GameState, c: &Case, p: PlayerId) -> ObjectId {
    let x = g.create_object_from_definition(&c.def, p, H);
    g.move_object_by_effect(x, F).unwrap()
}
fn step(g: &mut GameState, up: bool) -> TriggerQueue {
    g.turn.phase = if up { Phase::Beginning } else { Phase::Ending };
    g.turn.step = Some(if up { Step::Upkeep } else { Step::End });
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn resolve_event(g: &mut GameState, s: ObjectId) {
    let q = drain(g);
    trig(g, q, s, None, 1);
    resolve(g, true);
}
use ironsmith::{
    EffectContext, EffectExecutor,
    decisions::context::{OrderContext, SelectObjectsContext, SelectOptionsContext},
    effects::{DealDamageEffect, DestroyEffect},
};
fn kill(g: &mut GameState, x: ObjectId) {
    DestroyEffect::with_spec(ChooseSpec::SpecificObject(x))
        .execute(g, &mut EffectContext::new_default(x, A))
        .unwrap();
}
fn hit(g: &mut GameState, s: ObjectId, x: ObjectId, n: i32) {
    DealDamageEffect::new(n, ChooseSpec::SpecificObject(x))
        .execute(g, &mut EffectContext::new_default(s, A))
        .unwrap();
}
fn card(g: &mut GameState, name: &str, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(&named(name), p, z)
}
fn hand(g: &GameState) -> usize {
    g.player(A).unwrap().hand.len()
}
fn front(g: &mut GameState, c: &Case) -> ObjectId {
    place(g, A, &c.def)
}
fn push(g: &mut GameState, d: &CardDefinition, ts: Vec<Target>) -> ObjectId {
    let x = g.create_object_from_definition(d, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(x, A).with_targets(ts));
    x
}
fn activate(g: &mut GameState, x: ObjectId) {
    let a = options(g, x)
        .into_iter()
        .next()
        .expect("payable activation");
    act(g, A, a, &mut First).unwrap();
}
#[derive(Default)]
struct Select {
    target: Option<ObjectId>,
    chooser: Option<PlayerId>,
    reverse: bool,
    orders: usize,
}
impl DecisionMaker for Select {
    fn decide_proliferate(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::ProliferateContext,
    ) -> ironsmith::decisions::specs::ProliferateResponse {
        ironsmith::decisions::specs::ProliferateResponse {
            permanents: c.eligible_permanents.iter().map(|e| e.0).collect(),
            players: vec![],
        }
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept && !self.reverse
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if self.reverse && c.min == 1 {
            if let Some(x) = c.options.iter().rev().find(|o| o.legal) {
                return vec![x.index];
            }
        }
        First.decide_options(g, c)
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.chooser = Some(c.player);
        if let Some(x) = self.target {
            if c.candidates.iter().any(|t| t.id == x && t.legal) {
                return vec![x];
            }
        }
        First.decide_objects(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(x) = self.target {
            if c.requirements
                .iter()
                .any(|r| r.legal_targets.contains(&Target::Object(x)))
            {
                return vec![Target::Object(x)];
            }
        }
        First.decide_targets(g, c)
    }
    fn decide_order(&mut self, g: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        self.orders += 1;
        self.chooser = Some(c.player);
        let mut ids = First.decide_order(g, c);
        if self.reverse {
            ids.reverse();
        }
        ids
    }
}
fn pick(g: &mut GameState, dm: &mut Select) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn tokens(g: &GameState, t: Subtype) -> usize {
    g.battlefield
        .iter()
        .filter(|&&x| {
            g.current_has_subtype(x, t) && g.object(x).unwrap().kind == ironsmith::ObjectKind::Token
        })
        .count()
}
const C: PlayerId = PlayerId(2);
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn stock(g: &mut GameState, p: PlayerId, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&unit(), p, L);
    }
}
fn gather(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::check_and_apply_sbas(g, &mut q).unwrap();
    ironsmith::game_loop::try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn run_effect(g: &mut GameState, s: ObjectId, p: PlayerId, e: Effect) {
    g.push_to_stack(StackEntry::ability(s, p, vec![e]));
    resolve(g, true);
}
fn chapter(g: &mut GameState, s: ObjectId, x: Option<ObjectId>) {
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::add_lore_counters_and_check_chapters(g, s, 1, &mut q).unwrap();
    ironsmith::game_loop::try_drain_pending_trigger_events(g, &mut q).unwrap();
    trig(g, q, s, x, 1);
}
fn loopdraw(c: &Case) {
    use ironsmith::{
        PriorityLoopState, PriorityResponse,
        decision::{GameProgress, GameResult},
        game_loop::{advance_priority, apply_priority_response_with_dm},
    };
    for yes in [false, true] {
        let mut g = game();
        if yes {
            card(&mut g, "Platinum Angel", A, F);
        }
        front(&mut g, c);
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.can_lose_game(A), !yes);
        let mut q = TriggerQueue::new();
        let mut state = PriorityLoopState::new(g.players_in_game());
        let mut p = advance_priority(&mut g, &mut q).unwrap();
        for _ in 0..48 {
            p = match p {
                GameProgress::GameOver(_) => break,
                GameProgress::NeedsDecisionCtx(_) => apply_priority_response_with_dm(
                    &mut g,
                    &mut q,
                    &mut state,
                    &PriorityResponse::PriorityAction(LegalAction::PassPriority),
                    &mut First,
                )
                .unwrap(),
                GameProgress::StackResolved => advance_priority(&mut g, &mut q).unwrap(),
                _ => panic!("mandatory lose-game trigger stopped without a game result"),
            };
        }
        if yes {
            assert!(
                matches!(p, GameProgress::GameOver(GameResult::Draw)),
                "no draw detected in 48 priority transitions"
            );
        } else {
            assert!(matches!(p, GameProgress::GameOver(GameResult::Winner(B))));
        }
    }
}
fn entry_tests(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        match c.id {
            69716 => {
                let s = front(&mut g, c);
                assert!(g.attach_object_to_target(s, AttachmentTarget::Player(B)));
                let d = CardDefinitionBuilder::new(CardId::new(), "Healer")
                    .card_types(vec![T::Creature])
                    .power_toughness(PowerToughness::fixed(1, 1))
                    .with_trigger(
                        ironsmith::triggers::Trigger::this_enters_battlefield(),
                        vec![Effect::gain_life(2)],
                    )
                    .build();
                g.turn.active_player = if yes { B } else { A };
                let x = g.create_object_from_definition(&d, B, H);
                g.move_object_by_effect(x, F).unwrap();
                let q = drain(&mut g);
                stack(&mut g, q);
                assert_eq!(g.stack.len(), 2);
                assert_eq!(g.stack[1].controller, if yes { A } else { B });
                resolve(&mut g, true);
                assert_eq!(g.player(B).unwrap().life, if yes { 19 } else { 22 });
                resolve(&mut g, true);
                assert_eq!(g.player(B).unwrap().life, 21);
            }
            69738 => {
                let s = front(&mut g, c);
                let mut ks = vec![];
                for _ in 0..if yes { 3 } else { 1 } {
                    let x = body(&mut g, B);
                    ks.push(g.object(x).unwrap().stable_id);
                    chapter(&mut g, s, Some(x));
                    resolve(&mut g, true);
                    assert!(!g.battlefield.contains(&x));
                }
                spell(&mut g, &named("Disenchant"), A, vec![Target::Object(s)]);
                assert!(!g.battlefield.contains(&s));
                let q = gather(&mut g);
                stack(&mut g, q);
                for _ in 0..g.stack.len() {
                    resolve(&mut g, true);
                }
                for k in ks {
                    let x = g.find_object_by_stable_id(k).unwrap();
                    assert!(g.battlefield.contains(&x));
                    assert_eq!(g.current_controller(x), Some(B));
                }
            }
            69753 => {
                use ironsmith::{ManaCost, ManaSymbol::*};
                let d = CardDefinitionBuilder::new(CardId::new(), "Variable")
                    .card_types(vec![T::Artifact])
                    .mana_cost(ManaCost::from_pips(vec![
                        vec![X],
                        vec![Generic(if yes { 2 } else { 1 })],
                    ]))
                    .build();
                g.create_object_from_definition(&d, A, L);
                let s = enter(&mut g, c, A);
                let q = drain(&mut g);
                trig(&mut g, q, s, None, 1);
                pick(&mut g, &mut Select::default());
                assert_eq!(hand(&g), yes as usize);
            }
            69854 => {
                let n = if yes { 6 } else { 5 };
                stock(&mut g, A, n);
                let before = g.player(A).unwrap().library.clone();
                let s = front(&mut g, c);
                let k = g.object(s).unwrap().stable_id;
                kill(&mut g, s);
                let q = drain(&mut g);
                trig(&mut g, q, s, None, 1);
                let x = g.find_object_by_stable_id(k).unwrap();
                if yes {
                    g.move_object_by_effect(x, H).unwrap();
                }
                resolve(&mut g, true);
                assert_eq!(g.player(A).unwrap().library, before);
                assert_eq!(
                    g.object(g.find_object_by_stable_id(k).unwrap())
                        .unwrap()
                        .zone,
                    if yes { H } else { G }
                );
            }
            69866 => {
                let x = body(&mut g, B);
                let d = body(&mut g, A);
                change(
                    &mut g,
                    d,
                    Modification::AddSubtypes(vec![Subtype::Dinosaur]),
                );
                push(&mut g, &c.def, vec![Target::Object(x)]);
                if yes {
                    g.add_counters(d, PLUS, 2).unwrap();
                } else {
                    g.move_object_by_effect(d, G).unwrap();
                }
                resolve(&mut g, true);
                assert_eq!(g.damage_on(x), if yes { 5 } else { 2 });
            }
            69881 => {
                let s = enter(&mut g, c, A);
                g.add_counters(s, PLUS, 1).unwrap();
                let x = g.create_object_from_definition(&unit(), B, H);
                let x = g.move_object_by_effect(x, F).unwrap();
                let e = entry(&g, s, true, 0, vec![]);
                g.push_to_stack(e);
                if yes {
                    change(&mut g, x, Modification::ChangeController(A));
                }
                let old = g.counter_count(s, PLUS);

                pick(&mut g, &mut Select::default());
                assert_eq!(g.counter_count(s, PLUS) - old, 1 + yes as u32);
            }
            69947 => {
                let s = front(&mut g, c);
                fund(&mut g, "4");
                for _ in 0..if yes { 2 } else { 1 } {
                    run_effect(&mut g, s, A, Effect::gain_life(5));
                    resolve_event(&mut g, s);
                }
                assert_eq!(tokens(&g, Subtype::Beast), 1 + yes as usize);
                assert_eq!(
                    g.player(A).unwrap().mana_pool.total(),
                    if yes { 0 } else { 2 }
                );
            }
            70202 => {
                let d = CardDefinitionBuilder::new(CardId::new(), "Candidate")
                    .card_types(vec![T::Creature])
                    .power_toughness(PowerToughness::fixed(1, 2))
                    .mana_cost(ironsmith::ManaCost::from_generic(if yes { 3 } else { 4 }))
                    .build();
                let x = g.create_object_from_definition(&d, A, L);
                push(&mut g, &c.def, vec![]);
                pick(
                    &mut g,
                    &mut Select {
                        target: Some(x),
                        ..Default::default()
                    },
                );
                assert_eq!(g.battlefield.len(), 1);
                assert_eq!(g.counter_count(g.battlefield[0], PLUS), 3 * yes as u32);
            }
            70275 => {
                let observer = CardDefinitionBuilder::new(CardId::new(), "Observer")
                    .card_types(vec![T::Enchantment])
                    .with_trigger(
                        ironsmith::triggers::Trigger::enters_battlefield_one_or_more(
                            ironsmith::ObjectFilter::creature(),
                            None,
                        ),
                        vec![Effect::gain_life(1)],
                    )
                    .build();
                let s = place(&mut g, A, &observer);
                for p in [A, B] {
                    g.create_object_from_definition(&unit(), p, G);
                }
                spell(&mut g, &c.def, if yes { A } else { B }, vec![]);
                assert_eq!(g.battlefield.len(), 3);
                resolve_event(&mut g, s);
                assert_eq!(g.player(A).unwrap().life, 21);
            }
            70484 | 70485 => {
                let s = front(&mut g, c);
                for _ in 0..2 {
                    stock(&mut g, A, 3);
                    chapter(&mut g, s, None);
                    let old = g.player(A).unwrap().graveyard.len();
                    if yes {
                        pick(&mut g, &mut Select::default());
                    } else {
                        resolve(&mut g, false);
                    }
                    assert_eq!(
                        g.player(A).unwrap().graveyard.len(),
                        old + if yes { 2 } else { 3 }
                    );
                }
                assert_eq!(tokens(&g, Subtype::Zombie), if yes { 2 } else { 0 });
            }
            _ => unreachable!(),
        }
    }
}
fn combat(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        match c.id {
            69718 => {
                let s = front(&mut g, c);
                let x = body(&mut g, B);
                grant(
                    &mut g,
                    x,
                    if yes {
                        S::double_strike()
                    } else {
                        S::first_strike()
                    },
                );
                hit(&mut g, x, s, 2);
                assert_eq!(g.damage_on(s), if yes { 2 } else { 0 });
            }
            69734 => {
                let x = place(&mut g, A, &named("Glory-Bound Initiate"));
                if yes {
                    let s = enter(&mut g, c, A);
                    resolve_event(&mut g, s);
                }
                let q = start(&mut g, &[x]);
                assert!(g.object_exerted_this_turn(x));
                assert_eq!(g.is_tapped(x), !yes);
                assert!(q.entries.iter().any(|t| t.source == x));
            }
            69794 => {
                let s = place(&mut g, if yes { A } else { B }, &c.def);
                let x = body(&mut g, A);
                attach(&mut g, s, x);
                start(&mut g, &[x]);
                block(&mut g, &[]);
                let q = damage(&mut g);
                trig(&mut g, q, x, None, 1);
                resolve(&mut g, true);
                assert_eq!(g.battlefield.contains(&s), !yes);
                assert_eq!(
                    g.battlefield
                        .iter()
                        .filter(|&&i| g.object(i).unwrap().kind == ironsmith::ObjectKind::Token)
                        .count(),
                    yes as usize
                );
            }
            69818 => {
                let s = front(&mut g, c);
                g.add_counters(s, PLUS, 3).unwrap();
                let x = creature(&mut g, "Unused", 1, 1);
                let y = body(&mut g, B);
                g.add_counters(y, PLUS, 1).unwrap();
                start(&mut g, &[s]);
                block(&mut g, &[(y, s)]);
                if yes {
                    let a = options(&g, s).into_iter().next().unwrap();
                    act(&mut g, A, a, &mut Choose(true, Some(x))).unwrap();
                    resolve(&mut g, true);
                }
                damage(&mut g);
                assert_eq!(g.damage_on(y), if yes { 3 } else { 4 });
                gather(&mut g);
                assert!(!g.battlefield.contains(&s));
                assert!(options(&g, s).is_empty());
            }
            69832 => {
                let s = front(&mut g, c);
                let b = body(&mut g, B);
                for _ in 0..if yes { 2 } else { 1 } {
                    let a = card(&mut g, "Glorious Anthem", A, H);
                    g.move_object_by_effect(a, F).unwrap();
                    resolve_event(&mut g, s);
                }
                assert!(g.object_has_ability(s, &S::flying()));
                start(&mut g, &[s]);
                assert!(!legal(&g, &[(b, s)]));
                grant(&mut g, b, S::reach());
                assert!(legal(&g, &[(b, s)]));
            }
            69855 => {
                let x = body(&mut g, A);
                if yes {
                    grant(&mut g, x, S::infect());
                }
                spell(&mut g, &c.def, A, vec![]);
                start(&mut g, &[x]);
                block(&mut g, &[]);
                damage(&mut g);
                assert_eq!(g.player(B).unwrap().poison_counters, 4);
                assert_eq!(g.player(B).unwrap().life, 20);
            }
            69919 => {
                let s = front(&mut g, c);
                stock(&mut g, A, 3);
                stock(&mut g, B, 4);
                let x = body(&mut g, B);
                run_effect(&mut g, x, B, Effect::draw(3));
                resolve_event(&mut g, s);
                g.turn.active_player = B;
                g.turn.priority_player = Some(B);
                let y = body(&mut g, B);
                let mut ds = vec![(x, At::Player(A))];
                if yes {
                    ds.push((y, At::Player(A)));
                }
                let q = attack(&mut g, &ds).unwrap();
                trig(&mut g, q, s, None, yes as usize);
                if yes {
                    resolve(&mut g, true);
                }
                assert_eq!(hand(&g), 1 + yes as usize);
            }
            70007 => {
                let s = front(&mut g, c);
                let x = body(&mut g, A);
                let b = body(&mut g, B);
                let q = if yes {
                    start(&mut g, &[s, x])
                } else {
                    start(&mut g, &[s])
                };
                trig(&mut g, q, s, yes.then_some(x), 1);
                resolve(&mut g, true);
                assert!(legal(&g, &[(b, s)]));
                if yes {
                    assert!(!legal(&g, &[(b, x)]));
                }
            }
            70016 => {
                let s = front(&mut g, c);
                let x = body(&mut g, A);
                let y = body(&mut g, A);
                if yes {
                    start(&mut g, &[x, y]);
                    g.move_object_by_effect(x, X).unwrap();
                    g.move_object_by_effect(y, X).unwrap();
                }
                let q = step(&mut g, false);
                trig(&mut g, q, s, None, yes as usize);
                if yes {
                    resolve(&mut g, true);
                }
                assert_eq!(tokens(&g, Subtype::Soldier), yes as usize);
            }
            70235 => {
                let s = front(&mut g, c);
                let q = start(&mut g, &[s]);
                trig(&mut g, q, s, None, 1);
                if yes {
                    g.add_counters(s, PLUS, 20).unwrap();
                }
                resolve(&mut g, true);
                assert_eq!(g.player(B).unwrap().has_lost, yes);
            }
            70366 => {
                let s = front(&mut g, c);
                run_effect(
                    &mut g,
                    s,
                    A,
                    Effect::deal_damage(1, ChooseSpec::SpecificPlayer(B)),
                );
                let d = CardDefinitionBuilder::new(CardId::new(), "Bloodthirst")
                    .card_types(vec![T::Creature])
                    .power_toughness(PowerToughness::fixed(1, 1))
                    .bloodthirst(1)
                    .build();
                let id = g.create_object_from_definition(&d, A, H);
                if !yes {
                    g.move_object_by_effect(s, H).unwrap();
                }
                let k = g.object(id).unwrap().stable_id;
                let entry = g
                    .move_object_with_etb_processing_with_dm(id, F, &mut First)
                    .unwrap();
                assert!(!entry.pending && entry.programs.is_empty());
                let x = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.counter_count(x, PLUS), if yes { 3 } else { 1 });
            }
            70367 => {
                let s = front(&mut g, c);
                let b = card(&mut g, "Raging Goblin", B, F);
                assert!(g.set_face_down(b));
                let q = start(&mut g, &[s]);
                trig(&mut g, q, s, None, 1);
                struct Parity(bool);
                impl DecisionMaker for Parity {
                    fn decide_options(
                        &mut self,
                        _: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        vec![
                            c.options
                                .iter()
                                .find(|o| {
                                    o.description.to_lowercase().contains(if self.0 {
                                        "even"
                                    } else {
                                        "odd"
                                    })
                                })
                                .unwrap()
                                .index,
                        ]
                    }
                }
                resolve_stack_entry_with(&mut g, &mut Parity(yes))
                    .unwrap()
                    .expect_complete();
                assert_eq!(legal(&g, &[(b, s)]), !yes);
            }
            _ => unreachable!(),
        }
    }
}
fn counter(c: &Case) {
    let mut g = game();
    if c.id == 69774 {
        use ironsmith::special_actions::{SpecialAction, TurnFaceUpMethod, perform};
        let x = card(&mut g, "Willbender", A, F);
        assert!(g.set_face_down(x));
        let y = body(&mut g, A);
        g.push_to_stack(StackEntry::ability(y, A, vec![Effect::draw(1)]));
        push(&mut g, &c.def, vec![Target::Object(y)]);
        fund(&mut g, "1u");
        perform(
            SpecialAction::TurnFaceUp {
                permanent_id: x,
                method: TurnFaceUpMethod::TurnFaceUpAbility,
            },
            &mut g,
            A,
            &mut First,
        )
        .unwrap();
        assert!(!g.is_face_down(x));
        assert_eq!(g.stack.len(), 2);
        return;
    }
    let echo = c.id == 69769;
    let x = if echo {
        let y = card(&mut g, "Goblin Patrol", A, H);
        g.move_object_by_effect(y, F).unwrap()
    } else {
        body(&mut g, A)
    };
    let b = body(&mut g, B);
    let q = if echo {
        g.mark_upkeep_began(A);
        step(&mut g, true)
    } else {
        grant(&mut g, x, S::flanking());
        start(&mut g, &[x]);
        block(&mut g, &[(b, x)])
    };
    trig(&mut g, q, x, None, 1);
    let mut h = g.clone();
    resolve(&mut h, false);
    let ability = g.stack[0].target_id();
    spell(&mut g, &c.def, B, vec![Target::Object(ability)]);
    assert!(g.stack.is_empty());
    if echo {
        assert!(!h.battlefield.contains(&x));
        assert!(g.battlefield.contains(&x));
        g.turn.turn_number += 1;
        g.mark_upkeep_began(A);
        let q = step(&mut g, true);
        trig(&mut g, q, x, None, 0);
    } else {
        assert_eq!(power(&h, b), 2);
        assert_eq!(power(&g, b), 3);
    }
}
fn choose(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        let x = body(&mut g, B);
        let y = body(&mut g, B);
        if matches!(c.id, 70278 | 70280) {
            struct Divide(Vec<Target>);
            impl DecisionMaker for Divide {
                fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
                    self.0.clone()
                }
                fn decide_distribute(
                    &mut self,
                    _: &GameState,
                    _: &ironsmith::decisions::context::DistributeContext,
                ) -> Vec<(Target, u32)> {
                    self.0
                        .iter()
                        .cloned()
                        .map(|t| (t, if self.0.len() == 1 { 2 } else { 1 }))
                        .collect()
                }
            }
            let ts = if yes {
                vec![Target::Object(x), Target::Object(y)]
            } else {
                vec![Target::Object(x)]
            };
            let id = g.create_object_from_definition(&c.def, A, H);
            fund(&mut g, "1r");
            let a = offer(&g, id).unwrap();
            act(&mut g, A, a, &mut Divide(ts.clone())).unwrap();
            assert_eq!(g.stack[0].targets, ts);
            resolve(&mut g, true);
            assert_eq!(g.damage_on(x), if yes { 1 } else { 2 });
            assert_eq!(g.damage_on(y), yes as u32);
        } else {
            let turn = c.id == 70175;
            let land = card(&mut g, "Forest", B, F);
            push(
                &mut g,
                &c.def,
                vec![if turn {
                    Target::Player(B)
                } else {
                    Target::Object(x)
                }],
            );
            assert!(g.stack[0].chosen_modes.is_none());
            if yes {
                g.tap(x);
                g.tap(y);
            }
            struct Tap;
            impl DecisionMaker for Tap {
                fn decide_options(
                    &mut self,
                    g: &GameState,
                    c: &SelectOptionsContext,
                ) -> Vec<usize> {
                    if let Some(o) = c.options.iter().find(|o| {
                        o.legal
                            && matches!(
                                o.description.to_ascii_lowercase().as_str(),
                                "tap" | "creature" | "creatures"
                            )
                    }) {
                        return vec![o.index];
                    }
                    First.decide_options(g, c)
                }
                fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                    c.can_accept
                }
            }
            resolve_stack_entry_with(&mut g, &mut Tap)
                .unwrap()
                .expect_complete();
            assert!(g.is_tapped(x));
            assert_eq!(g.is_tapped(y), turn || yes);
            assert!(!g.is_tapped(land));
        }
    }
}
fn drover(c: &Case) {
    for n in [1, 2] {
        let mut g = three();
        let s = front(&mut g, c);
        if c.id == 70253 {
            g.add_counters(s, PLUS, 1).unwrap();
            fund(&mut g, "2w");
            activate(&mut g, s);
            resolve(&mut g, true);
            assert_eq!(tokens(&g, Subtype::Spirit), 2);
            assert_eq!(g.counter_count(s, PLUS), 0);
            let ts = g
                .battlefield
                .iter()
                .copied()
                .filter(|&x| x != s)
                .collect::<Vec<_>>();
            for &x in ts.iter().take(n) {
                g.move_object_by_effect(x, H).unwrap();
            }
        } else {
            for _ in 0..n {
                let x = g.create_token_object_from_definition(&unit(), B, F);
                if c.id == 70254 {
                    continue;
                }
                if c.id == 70255 {
                    assert!(options(&g, s).is_empty());
                }
                g.move_object_by_effect(x, if n == 1 { G } else { X })
                    .unwrap();
            }
            if c.id == 70254 {
                assert!(g.leave_game(B).unwrap());
            }
        }
        let q = gather(&mut g);
        trig(&mut g, q, s, None, n);
        for _ in 0..n {
            resolve(&mut g, true);
        }
        assert_eq!(g.counter_count(s, PLUS), n as u32);
    }
}
fn tap(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        let x = body(&mut g, B);
        let s = enter(&mut g, c, A);
        let q = drain(&mut g);
        trig(&mut g, q, s, Some(x), 1);
        if yes && c.id == 70473 {
            change(&mut g, s, Modification::ChangeController(B));
        }
        resolve(&mut g, true);
        assert!(g.is_tapped(x));
        if yes && c.id == 70474 {
            g.move_object_by_effect(s, X).unwrap();
        }
        if yes && c.id == 70475 {
            change(&mut g, s, Modification::ChangeController(B));
            change(&mut g, s, Modification::ChangeController(A));
        }
        g.turn.active_player = B;
        ironsmith::turn::execute_untap_step(&mut g);
        assert_eq!(g.is_tapped(x), !yes);
    }
}
fn tymna(c: &Case) {
    for yes in [false, true] {
        let mut g = three();
        let s = front(&mut g, c);
        stock(&mut g, A, 6);
        let x = body(&mut g, A);
        let y = body(&mut g, A);
        attack(&mut g, &[(x, At::Player(B)), (y, At::Player(C))]).unwrap();
        block(&mut g, &[]);
        damage(&mut g);
        assert_eq!(g.player(B).unwrap().life, 17);
        assert_eq!(g.player(C).unwrap().life, 17);
        if yes && c.id == 70496 {
            g.leave_game(B).unwrap();
        }
        g.combat = None;
        let pay = c.id != 70503 || yes;
        for i in 1..=if yes && c.id == 70497 { 2 } else { 1 } {
            if i > 1 {
                g.turn.phase = Phase::Combat;
                g.mark_combat_phase_started();
            }
            g.turn.phase = Phase::NextMain;
            g.turn.step = None;
            g.mark_main_phase_started();
            let mut q = TriggerQueue::new();
            ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, pay);
            assert_eq!(hand(&g), if pay { 2 * i } else { 0 });
            assert_eq!(g.player(A).unwrap().life, 20 - hand(&g) as i32);
        }
    }
}
fn pitlord(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        if c.id == 70527 && yes {
            let x = g.create_object_from_definition(&unit(), A, G);
            let k = g.object(x).unwrap().stable_id;
            g.create_object_from_definition(&c.def, A, G);
            spell(&mut g, &named("Twilight's Call"), A, vec![]);
            let y = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(power(&g, y), 3);
            continue;
        }
        let x = body(&mut g, A);
        let id = g.create_object_from_definition(&c.def, A, H);
        let k = g.object(id).unwrap().stable_id;
        let entry = g
            .move_object_with_etb_processing_with_dm(
                id,
                F,
                &mut Select {
                    target: Some(x),
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(!entry.pending && entry.programs.is_empty());
        let s = g.find_object_by_stable_id(k).unwrap();
        g.refresh_continuous_state().unwrap();
        assert!(drain(&mut g).entries.is_empty());
        assert_eq!(power(&g, x), 6);
        assert!(g.object_has_ability(x, &S::flying()));
        if c.id == 70530 {
            let y = body(&mut g, A);
            g.move_object_by_effect(x, if yes { X } else { G }).unwrap();
            assert_eq!(power(&g, y), 3);
            assert!(!g.object_has_ability(y, &S::flying()));
            continue;
        }
        if yes && matches!(c.id, 70528 | 70529) {
            change(&mut g, x, Modification::ChangeController(B));
            assert_eq!(power(&g, x), 6);
            assert!(g.object_has_ability(x, &S::flying()));
        }
        let theirs = g.current_controller(x) == Some(B);
        kill(&mut g, s);
        let q = drain(&mut g);
        trig(&mut g, q, s, None, 1);
        resolve(&mut g, true);
        assert_eq!(g.battlefield.contains(&x), theirs);
    }
}
fn discord(c: &Case) {
    for yes in [false, true] {
        let mut g = three();
        let s = front(&mut g, c);
        if c.id == 70537 && yes {
            place(&mut g, B, &named("Sigarda, Host of Herons"));
        }
        let d = CardDefinitionBuilder::new(CardId::new(), "Observer")
            .card_types(vec![T::Creature])
            .power_toughness(PowerToughness::fixed(1, 1))
            .with_trigger(
                ironsmith::triggers::Trigger::this_dies(),
                vec![Effect::gain_life(1)],
            )
            .build();
        for _ in 0..3 {
            place(&mut g, B, &d);
        }
        let y = body(&mut g, C);
        let e = entry(&g, s, false, 0, vec![Target::Player(B)]);
        g.push_to_stack(e);
        assert_eq!(g.stack[0].targets.len(), 1);
        resolve(&mut g, true);
        assert!(g.battlefield.contains(&y));
        assert!(g.stack.is_empty());
        let n = if c.id == 70537 && yes { 0 } else { 3 };
        assert_eq!(g.player(B).unwrap().graveyard.len(), n);
        assert_eq!(g.player(B).unwrap().life, 20);
        let q = drain(&mut g);
        stack(&mut g, q);
        assert_eq!(g.stack.len(), n);
        for _ in 0..n {
            resolve(&mut g, true);
        }
        assert_eq!(g.player(B).unwrap().life, 20 + n as i32);
    }
}
fn tap_mana(g: &mut GameState, x: ObjectId) {
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==x))
        .unwrap();
    act(g, A, a, &mut First).unwrap();
    let q = drain(g);
    stack(g, q);
}
fn elf(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        let s = front(&mut g, c);
        match c.id {
            70557 => {
                let x = body(&mut g, A);
                change(&mut g, x, Modification::AddSubtypes(vec![Subtype::God]));
                last(&mut g, s, vec![Target::Object(x)]);
                assert!(g.object_has_ability(x, &S::indestructible()));
                if yes {
                    g.remove_counters(x, CounterType::Indestructible, 1, None, None)
                        .unwrap();
                }
                kill(&mut g, x);
                assert_eq!(g.battlefield.contains(&x), !yes);
            }
            70573 => {
                stock(&mut g, A, 3);
                if yes {
                    last(&mut g, s, vec![]);
                }
                let id = card(&mut g, "Llanowar Elves", A, H);
                fund(&mut g, "g");
                let a = offer(&g, id).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                assert_eq!(g.stack.len(), 1 + yes as usize);
                if yes {
                    resolve(&mut g, true);
                }
                resolve(&mut g, true);
                assert_eq!(hand(&g), 2 * yes as usize);
                let x = *g.battlefield.iter().find(|&&z| z != s).unwrap();
                assert_eq!(g.object_has_ability(x, &S::haste()), yes);
            }
            70576..=70578 => {
                let x = place(&mut g, A, &named("Llanowar Elves"));
                if c.id == 70577 {
                    let id = card(&mut g, "Raging Goblin", A, H);
                    let mut d = named("Llanowar Elves");
                    d.card.subtypes.push(Subtype::Elf);
                    let spell = g.create_object_from_definition(&d, A, H);
                    if !yes {
                        tap_mana(&mut g, x);
                        resolve(&mut g, true);
                    }
                    let a = offer(&g, spell).unwrap();
                    act(&mut g, A, a, &mut First).unwrap();
                    assert_eq!(g.stack.len(), 1 + yes as usize);
                    if yes {
                        resolve(&mut g, true);
                    }
                    assert_eq!(g.counter_count(x, PLUS), 1);
                    assert_eq!(g.stack.len(), 1);
                    assert!(g.player(A).unwrap().hand.contains(&id));
                } else {
                    tap_mana(&mut g, x);
                    resolve(&mut g, true);
                    assert_eq!(g.counter_count(x, PLUS), 1);
                    let y = if c.id == 70578 && yes {
                        place(&mut g, A, &named("Llanowar Elves"))
                    } else {
                        x
                    };
                    if c.id == 70576 && yes {
                        let a = g.move_object_by_effect(s, X).unwrap();
                        g.move_object_by_effect(a, F).unwrap();
                        g.refresh_continuous_state().unwrap();
                    }
                    g.untap(y);
                    tap_mana(&mut g, y);
                    assert_eq!(g.stack.len(), yes as usize);
                    if yes {
                        resolve(&mut g, true);
                    }
                    assert_eq!(
                        g.counter_count(y, PLUS),
                        if c.id == 70576 && yes { 2 } else { 1 }
                    );
                }
            }
            70584 => {
                let n = if yes { 2 } else { 1 };
                for _ in 0..n {
                    let e = ironsmith::TriggerEvent::new_with_provenance(
                        ironsmith::events::DamageEvent::with_cause(
                            s,
                            ironsmith::events::DamageTarget::Player(B),
                            2,
                            true,
                            ironsmith::events::EventCause::combat_damage(s),
                        ),
                        Default::default(),
                    );
                    let mut q = TriggerQueue::new();
                    for t in ironsmith::check_triggers(&g, &e) {
                        q.add(t);
                    }
                    trig(&mut g, q, s, None, 1);
                    resolve(&mut g, true);
                }
                stock(&mut g, A, 8);
                let id = card(&mut g, "Opt", A, H);
                fund(&mut g, "u");
                let a = offer(&g, id).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                assert_eq!(g.stack.len(), 1 + n, "independent delayed triggers");
                // Each copy resolves above any remaining delayed triggers.
                for _ in 0..(1 + 2 * n) {
                    resolve(&mut g, true);
                }
                assert_eq!(hand(&g), 1 + n);
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "additional" => additional(c),
        "loopdraw" => loopdraw(c),
        "entry" => entry_tests(c),
        "combat" => combat(c),
        "counter" => counter(c),
        "choose" => choose(c),
        "drover" => drover(c),
        "tap" => tap(c),
        "tymna" => tymna(c),
        "pitlord" => pitlord(c),
        "discord" => discord(c),
        "elf" => elf(c),
        _ => unreachable!(),
    }
}
fn additional(c: &Case) {
    let mut positions = Vec::new();
    for yes in [false, true] {
        let mut g = game();
        match c.id {
            70006 => {
                #[derive(Default)]
                struct Split {
                    partitioned: bool,
                    pile: bool,
                    card: bool,
                    empty: bool,
                }
                impl DecisionMaker for Split {
                    fn decide_partition(
                        &mut self,
                        _: &GameState,
                        c: &ironsmith::decisions::context::PartitionContext,
                    ) -> Vec<ObjectId> {
                        assert_eq!(c.player, A);
                        assert_eq!(c.cards.len(), 5);
                        self.partitioned = true;
                        c.cards
                            .iter()
                            .take(if self.empty { 0 } else { 2 })
                            .map(|t| t.0)
                            .collect()
                    }
                    fn decide_options(
                        &mut self,
                        g: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        if c.player == B {
                            self.pile = true;
                            assert!(self.partitioned);
                            if self.empty {
                                return vec![
                                    c.options.iter().rev().find(|o| o.legal).unwrap().index,
                                ];
                            }
                        }
                        First.decide_options(g, c)
                    }
                    fn decide_objects(
                        &mut self,
                        g: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        // The compiled binary pile effect selects the first pile
                        // with a subset prompt. Its complement forms pile two.
                        if !self.partitioned {
                            assert_eq!(c.player, A);
                            assert_eq!(c.candidates.len(), 5);
                            self.partitioned = true;
                            return c.candidates.iter().take(if self.empty { 0 } else { 2 })
                                .map(|candidate| candidate.id).collect();
                        }
                        if self.pile {
                            assert_eq!(c.player, A);
                            self.card = true;
                        }
                        First.decide_objects(g, c)
                    }
                }
                stock(&mut g, A, 7);
                let third = g.player(A).unwrap().library[1];
                push(&mut g, &c.def, vec![]);
                let mut dm = Split {
                    empty: yes,
                    ..Default::default()
                };
                resolve_stack_entry_with(&mut g, &mut dm)
                    .unwrap()
                    .expect_complete();
                assert!(dm.partitioned && dm.pile);
                assert_eq!(g.player(A).unwrap().library.last(), Some(&third));
                assert_eq!(hand(&g) + g.player(A).unwrap().library.len(), 7);
                if !yes {
                    assert!(dm.card);
                    assert_eq!(hand(&g), 1);
                }
            }
            70276 => {
                let land = card(&mut g, "Command Tower", A, F);
                card(&mut g, "Magus of the Moon", A, G);
                card(&mut g, "Harbinger of the Seas", A, G);
                let s = g.create_object_from_definition(&c.def, B, Zone::Stack);
                g.push_to_stack(StackEntry::new(s, B));
                let mut dm = Select {
                    reverse: yes,
                    ..Default::default()
                };
                pick(&mut g, &mut dm);
                assert_eq!(dm.chooser, Some(A));
                assert!(dm.orders > 0);
                assert_ne!(
                    g.current_has_subtype(land, Subtype::Mountain),
                    g.current_has_subtype(land, Subtype::Island)
                );
                positions.push(g.current_has_subtype(land, Subtype::Mountain) as usize);
            }
            70363 | 70364 => {
                let s = front(&mut g, c);
                let x = body(&mut g, A);
                let y = body(&mut g, B);
                let id = push(&mut g, &named("Giant Growth"), vec![Target::Object(x)]);
                g.push_to_stack(StackEntry::ability(
                    s,
                    A,
                    vec![Effect::copy_spell(ChooseSpec::SpecificObject(id))],
                ));

                // The original copy has no permission to change targets. Only the Staff copy can.
                struct Copies {
                    to: ObjectId,
                    reverse: bool,
                }
                impl DecisionMaker for Copies {
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        c.can_accept
                    }
                    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
                        vec![Target::Object(self.to)]
                    }
                    fn decide_order(&mut self, g: &GameState, c: &OrderContext) -> Vec<ObjectId> {
                        let mut ids = First.decide_order(g, c);
                        if self.reverse {
                            ids.reverse();
                        }
                        ids
                    }
                    fn decide_options(
                        &mut self,
                        g: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        if self.reverse && c.min == 1 {
                            vec![c.options.iter().rev().find(|o| o.legal).unwrap().index]
                        } else {
                            First.decide_options(g, c)
                        }
                    }
                }
                let mut picker = Copies {
                    to: y,
                    reverse: yes,
                };
                resolve_stack_entry_with(&mut g, &mut picker)
                    .unwrap()
                    .expect_complete();
                assert_eq!(g.stack.len(), 3);
                assert_eq!(g.stack[0].targets, vec![Target::Object(x)]);
                assert_eq!(
                    g.stack
                        .iter()
                        .filter(|e| e.targets == vec![Target::Object(y)])
                        .count(),
                    1
                );
                positions.push(
                    g.stack
                        .iter()
                        .position(|e| e.targets == vec![Target::Object(y)])
                        .unwrap(),
                );
            }
            _ => unreachable!(),
        }
    }
    if matches!(c.id, 70276 | 70363) {
        assert_ne!(positions[0], positions[1]);
    }
}
