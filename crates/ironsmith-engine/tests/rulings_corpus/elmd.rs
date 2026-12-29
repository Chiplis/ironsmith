//! Dragonhawk through Drought.
use super::myriad::{act, fund};
use super::*;
use Target::{Object as O, Player as P};
use Zone::{Battlefield as BF, Graveyard as GY, Hand, Library, Stack};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, ChooseSpec, CombatState, DecisionMaker, Effect,
    LegalAction, ObjectKind, StackEntry, StaticAbility, Step, Subtype, Target, TriggerEvent,
    TriggerQueue, Until, apply_attacker_declarations, check_triggers,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, NumberContext, OrderContext, PartitionContext, SelectObjectsContext,
        TargetsContext,
    },
    events::{DamageEvent, DamageTarget, EventCause},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct Plan {
    targets: Vec<Target>,
    ids: Vec<ObjectId>,
    no: bool,
    last: bool,
    empty: bool,

    order: Vec<PlayerId>,
    booleans: Vec<PlayerId>,
    legal: Vec<Target>,

    offered: Vec<ObjectId>,
}
impl DecisionMaker for Plan {
    fn decide_options(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectOptionsContext,
    ) -> Vec<usize> {
        self.order.push(c.player);
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.object_id.is_some_and(|x| self.ids.contains(&x)))
        {
            return vec![o.index];
        }
        if c.options.iter().any(|o| o.description == "Don't copy")
            && let Some(o) = c.options.iter().find(|o| o.legal && o.object_id.is_some())
        {
            return vec![o.index];
        }
        if let Some(i) = c
            .soulbond_partners
            .iter()
            .position(|x| self.ids.contains(x))
        {
            return vec![i];
        }
        if self.last
            && let Some(o) = c.options.iter().rev().find(|o| o.legal)
        {
            return vec![o.index];
        }
        First.decide_options(g, c)
    }
    fn decide_order(&mut self, _: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        c.items.iter().map(|o| o.0).collect()
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        {
            self.booleans.push(c.player);
            !self.no && c.can_accept
        }
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        self.legal.extend(
            c.requirements
                .iter()
                .flat_map(|r| r.legal_targets.iter().cloned()),
        );
        if self.empty {
            return vec![];
        }
        if self.targets.is_empty() {
            return First.decide_targets(g, c);
        }
        for t in &self.targets {
            assert!(
                c.requirements.iter().any(|r| r.legal_targets.contains(t)),
                "missing {t:?} in {:?}",
                c.requirements
            );
        }
        self.targets.clone()
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.order.push(c.player);
        let legal: Vec<_> = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect();
        self.offered.extend(legal.iter().copied());
        let wanted: Vec<_> = self
            .ids
            .iter()
            .copied()
            .filter(|x| legal.contains(x))
            .collect();
        if !wanted.is_empty() {
            return wanted;
        }
        legal
            .into_iter()
            .take(if self.no { c.min } else { c.min.max(1) })
            .collect()
    }
    fn decide_text(
        &mut self,
        _: &GameState,
        _: &ironsmith::decisions::context::TextInputContext,
    ) -> String {
        "Bear".into()
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        2u32.clamp(c.min, c.max)
    }
    fn decide_partition(&mut self, _: &GameState, _: &PartitionContext) -> Vec<ObjectId> {
        vec![]
    }
}
fn resolve(g: &mut GameState, dm: &mut Plan) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn put(g: &mut GameState, dm: &mut Plan, mut q: TriggerQueue, n: usize) {
    let before = g.stack.len();
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
    assert_eq!(g.stack.len(), before + n);
}
fn gather(g: &mut GameState, dm: &mut Plan, n: usize) {
    let q = pending(g);
    put(g, dm, q, n);
}
fn add(g: &mut GameState, name: &str, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(&named(name), p, z)
}
fn play(g: &mut GameState, e: Effect) {
    let y = g.new_object_id();
    g.push_to_stack(StackEntry::ability(y, A, vec![e]));
    resolve(g, &mut Plan::default());
}
fn enter(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Hand);
    let k = g.object(x).unwrap().stable_id;
    play(
        g,
        Effect::move_to_zone(ChooseSpec::SpecificObject(x), BF, false),
    );
    g.find_object_by_stable_id(k).unwrap()
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn tokens(g: &GameState) -> usize {
    g.battlefield
        .iter()
        .filter(|&&x| g.object(x).unwrap().kind == ObjectKind::Token)
        .count()
}
fn named(name: &str) -> CardDefinition {
    super::subject(&json!({"route":name.to_lowercase().split(|c:char|!c.is_ascii_alphanumeric()).filter(|x|!x.is_empty()).collect::<Vec<_>>().join("-"),"faces":[name]})).remove(0)
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn attack(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    declare(g, ids, AttackTarget::Player(B))
}
fn declare(g: &mut GameState, ids: &[ObjectId], target: AttackTarget) -> TriggerQueue {
    let v = ids
        .iter()
        .map(|&x| {
            g.remove_summoning_sickness(x);
            AttackerDeclaration {
                creature: x,
                target: target.clone(),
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
fn hit(g: &GameState, x: ObjectId, p: PlayerId, n: u32) -> TriggerQueue {
    let e = TriggerEvent::new_with_provenance(
        DamageEvent::with_cause(
            x,
            DamageTarget::Player(p),
            n,
            true,
            EventCause::combat_damage(x),
        ),
        Default::default(),
    );
    let mut q = TriggerQueue::new();
    q.entries.extend(check_triggers(g, &e));
    q
}
fn part(g: &mut GameState, p: PlayerId, step: Step) -> TriggerQueue {
    g.turn.active_player = p;
    g.turn.priority_player = Some(p);
    g.turn.phase = if step == Step::End {
        Phase::Ending
    } else {
        Phase::Beginning
    };
    g.turn.step = Some(step);
    if step == Step::Upkeep {
        g.mark_upkeep_began(p);
    }
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn setup(c: &Case) -> (GameState, Plan) {
    let mut g = game();
    for f in &c.faces {
        g.register_linked_face_definition(f);
    }
    (g, Plan::default())
}
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Stack);
    g.push_to_stack(StackEntry::new(x, p).with_targets(ts));
    x
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let a = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(a, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn library(g: &mut GameState, p: PlayerId, n: usize) {
    for _ in 0..n {
        add(g, "Forest", p, Library);
    }
}
fn kill(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, GY).unwrap();
}
fn ability(g: &mut GameState, x: ObjectId, n: usize, ts: Vec<Target>) {
    let (i, p) = g
        .current_abilities(x)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(t) => Some((i, t.effects)),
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
fn dmg(g: &mut GameState, x: ObjectId, p: PlayerId, t: ChooseSpec, n: i32) {
    g.push_to_stack(StackEntry::ability(x, p, vec![Effect::deal_damage(n, t)]));
    resolve(g, &mut Plan::default());
}
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g
}
const C: PlayerId = PlayerId(2);
fn cast(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
}
fn blockers(g: &mut GameState, v: &[(ObjectId, ObjectId)]) -> TriggerQueue {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut state = g.combat.take().unwrap();
    let ds = v
        .iter()
        .map(|&(blocker, blocking)| ironsmith::decision::BlockerDeclaration { blocker, blocking })
        .collect::<Vec<_>>();
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::apply_blocker_declarations(g, &mut state, &mut q, &ds, B).unwrap();
    g.combat = Some(state);
    q
}
fn permanent(g: &mut GameState, c: &Case) -> ObjectId {
    g.create_object_from_definition(&c.def, A, BF)
}
fn damage(g: &mut GameState, first: bool) {
    g.turn.step = Some(Step::CombatDamage);
    let st = g.combat.clone().unwrap();
    ironsmith::execute_combat_damage_step(g, &st, first);
}
fn cast_now(g: &mut GameState, x: ObjectId, dm: &mut Plan) {
    let a = cast(g, x).expect("cast available");
    act(g, A, a, dm).unwrap();
}
fn put_down(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    for pip in d.card.mana_cost.as_ref().unwrap().pips() {
        let (symbol, n) = match pip[0] {
            ironsmith::ManaSymbol::Generic(n) => (ironsmith::ManaSymbol::Colorless, n as u32),
            s => (s, 1),
        };
        g.player_mut(A).unwrap().mana_pool.add(symbol, n);
    }
    g.create_object_from_definition(d, A, Hand)
}
use ironsmith::{
    PriorityLoopState, PriorityResponse,
    decision::GameProgress,
    decisions::context::DecisionContext,
    game_loop::{
        CastStage, apply_decision_context_with_dm as auto,
        apply_priority_response_with_dm as answer,
    },
};
fn perform(g: &mut GameState, a: LegalAction, x: u32, kick: bool, targets: &[Target]) {
    let mut q = TriggerQueue::new();
    let mut s = PriorityLoopState::new(g.players_in_game());
    let mut out = answer(
        g,
        &mut q,
        &mut s,
        &PriorityResponse::PriorityAction(a),
        &mut First,
    )
    .unwrap();
    for _ in 0..30 {
        if s.pending_activation.is_none()
            && s.pending_cast.is_none()
            && s.pending_method_selection.is_none()
        {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = out else {
            panic!("payment interrupted")
        };
        let response = if matches!(&ctx, DecisionContext::Targets(r) if !targets.is_empty() || r.requirements.iter().all(|t|t.min_targets==0))
        {
            Some(PriorityResponse::Targets(targets.to_vec()))
        } else if matches!(&ctx,DecisionContext::Number(n) if n.is_x_value) {
            Some(PriorityResponse::XValue(x))
        } else if s
            .pending_cast
            .as_ref()
            .is_some_and(|p| p.stage == CastStage::ChoosingOptionalCosts)
        {
            Some(PriorityResponse::OptionalCosts(if kick {
                vec![(0, 1)]
            } else {
                vec![]
            }))
        } else {
            None
        };
        out = if let Some(r) = response {
            answer(g, &mut q, &mut s, &r, &mut First)
        } else {
            auto(g, &mut q, &mut s, &ctx, &mut First)
        }
        .unwrap();
    }
    assert!(
        s.pending_activation.is_none()
            && s.pending_cast.is_none()
            && s.pending_method_selection.is_none()
    );
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn available(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
}
fn walker(g: &mut GameState) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Walker")
        .card_types(vec![CardType::Planeswalker])
        .loyalty(4)
        .build();
    g.create_object_from_definition(&d, B, BF)
}
fn early(c: &Case) {
    for alt in [false, true] {
        let (mut g, mut dm) = setup(c);
        match c.id {
            18206 => {
                library(&mut g, A, 6);
                let x = enter(&mut g, &c.def, A);
                gather(&mut g, &mut dm, 1);
                resolve(&mut g, &mut dm);
                assert_eq!(g.exile.len(), 1);
                creature(&mut g, "Giant", 4, 4);
                let q = attack(&mut g, &[x]);
                put(&mut g, &mut dm, q, 1);
                resolve(&mut g, &mut dm);
                assert_eq!(g.exile.len(), 3);
                let q = part(&mut g, A, Step::End);
                put(&mut g, &mut dm, q, 2);
                resolve(&mut g, &mut dm);
                assert!([16, 18].contains(&g.player(B).unwrap().life));
                resolve(&mut g, &mut dm);
                assert_eq!(g.player(B).unwrap().life, 14);
            }
            18220 => {
                g.create_object_from_definition(&c.def, B, BF);
                let x = add(&mut g, "Willbender", A, Hand);
                add(&mut g, "Willbender", A, GY);
                fund(&mut g, "3u");
                let a=ironsmith::compute_legal_actions(&g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method,..}if *spell_id==x&&matches!(casting_method.origin_method(),ironsmith::CastingMethod::FaceDown)==alt)).unwrap();
                act(&mut g, A, a, &mut dm).unwrap();
                assert_eq!(g.stack.len(), if alt { 1 } else { 2 });
                if !alt {
                    resolve(&mut g, &mut dm);
                    assert_eq!(g.player(A).unwrap().life, 10);
                }
            }
            18235 | 18236 => {
                let t = creature(&mut g, "Raider", 2, 2);
                let y = creature(&mut g, "Spare", 2, 2);
                let after = c.id == 18236 || alt;
                if after {
                    attack(&mut g, &[t, y]);
                }
                spell(&mut g, &c.def, A, vec![]);
                if after {
                    kill(&mut g, y);
                }
                resolve(&mut g, &mut dm);
                if !after {
                    attack(&mut g, &[t]);
                }
                assert_eq!(g.player(A).unwrap().mana_pool.total(), u32::from(after));
                assert_eq!(available(&g, t).is_some(), after);
                if c.id == 18236 {
                    g.empty_mana_pools().unwrap();
                    blockers(&mut g, &[]);
                    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                    assert!(available(&g, t).is_none());
                }
            }
            18239 | 18240 => {
                let s = permanent(&mut g, c);
                let y = creature(&mut g, "Small", 1, 1);
                let t = creature(&mut g, "Large", 3, 3);
                g.tap(s);
                let q = part(&mut g, A, Step::End);
                put(&mut g, &mut dm, q, 1);
                if alt {
                    g.tap(t);
                }
                resolve(&mut g, &mut dm);
                assert_eq!(g.counter_count(y, PLUS), if alt { 2 } else { 1 });
                assert!(!g.is_tapped(y));
            }
            18279 | 18280 | 18281 => {
                let y = add(
                    &mut g,
                    match c.id {
                        18279 => "Crystal Vein",
                        18280 => "Adarkar Wastes",
                        _ => "Mountain",
                    },
                    B,
                    BF,
                );
                let z = add(&mut g, "Forest", B, BF);
                spell(&mut g, &c.def, A, vec![P(B)]);
                if c.id == 18281 {
                    let x = add(&mut g, "Lightning Bolt", B, Hand);
                    g.turn.priority_player = Some(B);
                    let a = ironsmith::compute_legal_actions(&g, B)
                        .unwrap()
                        .into_iter()
                        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
                        .unwrap();
                    dm.targets = vec![P(A)];
                    act(&mut g, B, a, &mut dm).unwrap();
                    resolve(&mut g, &mut dm);
                    assert_eq!(g.player(A).unwrap().life, 17);
                    assert!(g.is_tapped(y));
                }
                dm.last = alt;
                dm.order.clear();
                resolve(&mut g, &mut dm);
                assert!(g.is_tapped(z));
                assert_eq!(g.player(B).unwrap().mana_pool.total(), 0);
                let pool = &g.player(A).unwrap().mana_pool;
                assert_eq!(pool.amount(ironsmith::ManaSymbol::Green), 1);
                if c.id == 18281 {
                    assert_eq!(pool.total(), 1);
                } else {
                    assert!(dm.order.contains(&B));
                    if c.id == 18279 {
                        assert_eq!(pool.total(), if alt { 3 } else { 2 });
                    } else {
                        assert_eq!(pool.total(), 2);
                        assert_eq!(
                            pool.amount(ironsmith::ManaSymbol::Colorless),
                            u32::from(!alt)
                        );
                    }
                }
            }
            18286 => {
                let x = permanent(&mut g, c);
                for _ in 0..3 {
                    add(&mut g, "Forest", B, Hand);
                }
                fund(&mut g, "bbb");
                kill(&mut g, x);
                dm.targets = vec![P(B)];
                gather(&mut g, &mut dm, 1);
                dm.no = alt;
                resolve(&mut g, &mut dm);
                assert_eq!(hand(&g, B), if alt { 3 } else { 2 });
                assert_eq!(
                    g.player(A).unwrap().mana_pool.total(),
                    if alt { 3 } else { 2 }
                );
            }
            18287 => {
                if alt {
                    add(&mut g, "Glorious Anthem", B, BF);
                }
                let x = enter(&mut g, &c.def, A);
                gather(&mut g, &mut dm, 1);
                resolve(&mut g, &mut dm);
                assert_eq!(g.battlefield.contains(&x), alt);
                assert_eq!(hand(&g, B), usize::from(alt));
            }
            18292 => {
                permanent(&mut g, c);
                add(&mut g, "Forest", A, Hand);
                fund(&mut g, "3");
                play(&mut g, Effect::discard(1));
                gather(&mut g, &mut dm, 1);
                resolve(&mut g, &mut dm);
                assert_eq!(tokens(&g), 1);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 2);
            }
            18305 => {
                let x = permanent(&mut g, c);
                let w = walker(&mut g);
                let b = add(&mut g, "Serra Angel", B, BF);
                let q = declare(&mut g, &[x], AttackTarget::Planeswalker(w));
                dm.targets = vec![O(w)];
                put(&mut g, &mut dm, q, 1);
                resolve(&mut g, &mut dm);
                ironsmith::apply_state_based_actions(&mut g).unwrap();
                assert!(!g.battlefield.contains(&w));
                assert!(ironsmith::combat_state::is_attacking(
                    g.combat.as_ref().unwrap(),
                    x
                ));
                let pairs = [(b, x)];
                blockers(&mut g, if alt { &pairs } else { &[] });
                damage(&mut g, false);
                assert_eq!(g.player(B).unwrap().life, 20);
                assert_eq!(g.damage_on(b), if alt { 7 } else { 0 });
            }
            18307 => {
                let d = CardDefinitionBuilder::new(CardId::new(), "Flier watcher")
                    .card_types(vec![CardType::Enchantment])
                    .with_trigger(
                        ironsmith::triggers::Trigger::enters_battlefield(
                            ironsmith::ObjectFilter::creature().with_static_ability(
                                ironsmith::static_abilities::StaticAbilityId::Flying,
                            ),
                            None,
                        ),
                        vec![Effect::gain_life(1)],
                    )
                    .build();
                g.create_object_from_definition(&d, A, BF);
                let x = g.create_object_from_definition(&c.def, A, Hand);
                add(&mut g, "Grizzly Bears", A, Hand);
                fund(&mut g, "3uub");
                let a = cast(&g, x).unwrap();
                perform(&mut g, a, 0, alt, &[]);
                resolve(&mut g, &mut dm);
                gather(&mut g, &mut dm, usize::from(alt));
                if alt {
                    resolve(&mut g, &mut dm);
                    assert_eq!(g.player(A).unwrap().life, 21);
                }
            }
            18316 | 18317 => {
                let x = permanent(&mut g, c);
                let y = add(&mut g, "Forest", A, BF);
                let z = add(&mut g, "Grizzly Bears", B, BF);
                dm.ids = vec![x];
                g.push_to_stack(StackEntry::ability(
                    z,
                    B,
                    vec![Effect::deal_damage(
                        if c.id == 18316 { 1 } else { 4 },
                        ChooseSpec::SpecificObject(x),
                    )],
                ));
                resolve(&mut g, &mut dm);
                assert!(!g.battlefield.contains(&x));
                assert_eq!(g.battlefield.contains(&y), c.id == 18316);
            }
            18322 => {
                let x = permanent(&mut g, c);
                let y = add(&mut g, "Ripjaw Raptor", A, BF);
                let d = CardDefinitionBuilder::new(CardId::new(), "Watcher")
                    .card_types(vec![CardType::Enchantment])
                    .with_trigger(
                        ironsmith::triggers::Trigger::is_dealt_damage(ChooseSpec::SpecificObject(
                            y,
                        )),
                        vec![Effect::gain_life(1)],
                    )
                    .build();
                let w = g.create_object_from_definition(&d, B, BF);
                dm.ids = vec![y];
                g.push_to_stack(StackEntry::ability(
                    w,
                    B,
                    vec![Effect::deal_damage(
                        1,
                        ChooseSpec::All(ironsmith::ObjectFilter::creature()),
                    )],
                ));
                resolve(&mut g, &mut dm);
                assert!(g.battlefield.contains(&x) && !g.battlefield.contains(&y));
                let q = pending(&mut g);
                assert_eq!(
                    q.entries.iter().map(|e| e.source).collect::<Vec<_>>(),
                    vec![w]
                );
            }
            18330 => {
                fund(&mut g, "wu");
                let x = g.create_object_from_definition(&c.def, A, Hand);
                assert!(cast(&g, x).is_none());
                let y = creature(&mut g, "Target", 2, 2);
                dm.targets = vec![O(y)];
                cast_now(&mut g, x, &mut dm);
                resolve(&mut g, &mut dm);
                assert_eq!(hand(&g, A), 1);
                assert_eq!(g.player(A).unwrap().life, 22);
            }
            _ => unreachable!(),
        }
    }
}
fn middle(c: &Case) {
    for alt in [false, true] {
        let (mut g, mut dm) = setup(c);
        match c.id {
            18343 | 18344 => {
                let x = permanent(&mut g, c);
                let y = if c.id == 18344 {
                    x
                } else {
                    add(&mut g, "Grizzly Bears", B, BF)
                };
                fund(&mut g, "3bb");
                let a = available(&g, x).unwrap();
                perform(&mut g, a, 3, false, &[O(y)]);
                resolve(&mut g, &mut dm);
                assert_eq!(g.calculated_power(x), Some(7));
                assert_eq!(g.calculated_toughness(y), Some(if y == x { 1 } else { -1 }));
            }
            18348..=18350 => {
                let x = permanent(&mut g, c);
                let a = add(&mut g, "Grizzly Bears", A, GY);
                let b = add(&mut g, "Hill Giant", A, GY);
                let t = if alt { a } else { b };
                let k = g.object(t).unwrap().stable_id;
                let w = walker(&mut g);
                let q = declare(
                    &mut g,
                    &[x],
                    if c.id == 18348 {
                        AttackTarget::Planeswalker(w)
                    } else {
                        AttackTarget::Player(B)
                    },
                );
                put(&mut g, &mut dm, q, 1);
                assert!(g.stack[0].targets.is_empty());
                dm.ids = vec![t];
                dm.order.clear();
                resolve(&mut g, &mut dm);
                assert!(dm.order.contains(&B));
                let y = g.find_object_by_stable_id(k).unwrap();
                assert!(g.battlefield.contains(&y));
                assert_eq!(g.counter_count(y, PLUS), 1);
                kill(&mut g, x);
                assert!(g.current_has_subtype(y, Subtype::Vampire));
                assert!(g.current_has_subtype(y, if alt { Subtype::Bear } else { Subtype::Giant }));
            }
            18377 => {
                let observer = add(&mut g, "Mentor of the Meek", A, BF);
                fund(&mut g, "2b");
                enter(&mut g, &c.def, A);
                gather(&mut g, &mut dm, 1);
                resolve(&mut g, &mut dm);
                assert_eq!(tokens(&g), 1);
                let t = *g
                    .battlefield
                    .iter()
                    .find(|&&a| g.object(a).unwrap().kind == ObjectKind::Token)
                    .unwrap();
                assert_eq!(g.calculated_power(t), Some(4));
                let q = pending(&mut g);
                assert!(q.entries.iter().any(|e| e.source == observer));
            }
            18385 | 18386 => {
                let x = permanent(&mut g, c);
                fund(&mut g, "4");
                if c.id == 18385 {
                    play(&mut g, Effect::create_tokens(named("Grizzly Bears"), 1));
                    let t = *g.battlefield.iter().find(|&&a| a != x).unwrap();
                    kill(&mut g, t);
                    ironsmith::apply_state_based_actions(&mut g).unwrap();
                    assert!(available(&g, x).is_none());
                }
                let t = add(
                    &mut g,
                    if alt { "Craw Wurm" } else { "Grizzly Bears" },
                    A,
                    GY,
                );
                let k = g.object(t).unwrap().stable_id;
                dm.ids = vec![t];
                dm.targets = vec![P(B)];
                let a = available(&g, x).unwrap();
                act(&mut g, A, a, &mut dm).unwrap();
                let z = g.find_object_by_stable_id(k).unwrap();
                assert!(g.exile.contains(&z));
                g.move_object_by_effect(z, Hand).unwrap();
                resolve(&mut g, &mut dm);
                assert_eq!(g.player(B).unwrap().life, if alt { 14 } else { 18 });
            }
            18416 => {
                let x = permanent(&mut g, c);
                let y = add(&mut g, "Ball Lightning", B, BF);
                let k = g.object(y).unwrap().stable_id;
                attack(&mut g, &[x]);
                blockers(&mut g, &[(y, x)]);
                damage(&mut g, false);
                ironsmith::apply_state_based_actions(&mut g).unwrap();
                assert!(g.battlefield.is_empty());
                gather(&mut g, &mut dm, 1);
                resolve(&mut g, &mut dm);
                let z = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.current_controller(z), Some(A));
                assert!(g.current_has_subtype(z, Subtype::Zombie));
            }
            18420 => {
                add(
                    &mut g,
                    if alt {
                        "Emrakul, the Aeons Torn"
                    } else {
                        "Blightsteel Colossus"
                    },
                    A,
                    Library,
                );
                library(&mut g, B, 1);
                let x = g.create_object_from_definition(&c.def, A, Stack);
                g.object_mut(x).unwrap().x_value = Some(1);
                g.push_to_stack(StackEntry::new(x, A).with_x(1));
                resolve(&mut g, &mut dm);
                assert_eq!(tokens(&g), usize::from(alt));
                assert_eq!(g.player(A).unwrap().library.len(), usize::from(!alt));
            }
            18424 => {
                let mut g = three();
                let x = g.create_object_from_definition(&c.def, A, Hand);
                fund(&mut g, "1b");
                let y = add(&mut g, "Grizzly Bears", C, BF);
                let z = add(&mut g, "Sol Ring", A, BF);
                assert!(cast(&g, x).is_none());
                if alt {
                    dmg(&mut g, z, A, ChooseSpec::SpecificObject(y), 2);
                }
                g.player_mut(C).unwrap().life = 0;
                ironsmith::apply_state_based_actions(&mut g).unwrap();
                assert!(!g.player(C).unwrap().is_in_game());
                assert_eq!(cast(&g, x).is_some(), alt);
            }
            18434 | 18438 => {
                let x = permanent(&mut g, c);
                let t = add(&mut g, "Opt", A, GY);
                let u = add(&mut g, "Divination", A, GY);
                if c.id == 18438 {
                    add(&mut g, "Akrasan Squire", A, BF);
                }
                let mut q = attack(&mut g, &[x]);
                q.entries.retain(|e| e.source == x);
                dm.targets = vec![O(t)];
                put(&mut g, &mut dm, q, 1);
                assert_eq!(g.stack[0].targets, vec![O(t)]);
                assert!(!dm.legal.contains(&O(u)));
                dm.targets.clear();
                if c.id == 18434 {
                    if alt {
                        g.add_counters(x, CounterType::MinusOneMinusOne, 1).unwrap();
                    }
                    kill(&mut g, x);
                }
                resolve(&mut g, &mut dm);
                assert_eq!(g.stack.len(), usize::from(!(c.id == 18434 && alt)));
            }
            18447 => {
                permanent(&mut g, c);
                play(&mut g, Effect::create_tokens(named("Walking Corpse"), 1));
                let t = *g
                    .battlefield
                    .iter()
                    .find(|&&a| g.object(a).unwrap().kind == ObjectKind::Token)
                    .unwrap();
                g.add_counters(t, PLUS, if alt { 4 } else { 3 }).unwrap();
                let q = attack(&mut g, &[t]);
                put(&mut g, &mut dm, q, usize::from(alt));
                if alt {
                    resolve(&mut g, &mut dm);
                }
                assert_eq!(g.object_has_ability(t, &StaticAbility::lifelink()), alt);
            }
            18475 => {
                let x = permanent(&mut g, c);
                let b = add(&mut g, "Grizzly Bears", B, BF);
                let y = add(&mut g, "Hill Giant", B, BF);
                attack(&mut g, &[x]);
                let q = blockers(&mut g, &[(b, x), (y, x)]);
                put(&mut g, &mut dm, q, 2);
                resolve(&mut g, &mut dm);
                resolve(&mut g, &mut dm);
                assert!([x, b, y].iter().all(|&t| g.is_phased_out(t)));
            }
            18476 => {
                let x = g.create_object_from_definition(&c.def, B, BF);
                let y = add(&mut g, "Benalish Cavalry", A, BF);
                attack(&mut g, &[y]);
                let q = blockers(&mut g, &[(x, y)]);
                put(&mut g, &mut dm, q, 2);
                assert_eq!(g.stack[0].controller, A);
                resolve(&mut g, &mut dm);
                assert!(g.is_phased_out(x) && g.is_phased_out(y));
                resolve(&mut g, &mut dm);
                assert!(g.is_phased_out(x));
            }
            18477 => {
                permanent(&mut g, c);
                let x = add(&mut g, "Tormenting Voice", A, Hand);
                add(&mut g, "Lightning Bolt", A, Hand);
                library(&mut g, A, 4);
                if alt {
                    // Reserve the red card for the color-constrained cost.
                    // Tormenting Voice's unrestricted discard can spend Forest.
                    dm.ids.push(add(&mut g, "Forest", A, Hand));
                }
                if !alt && let Some(a) = cast(&g, x) {
                    let mut h = g.clone();
                    assert!(
                        act(&mut h, A, a, &mut Plan::default()).is_err() || h.stack.is_empty(),
                        "cast without additional discard"
                    );
                }
                if alt {
                    cast_now(&mut g, x, &mut dm);
                    assert_eq!(g.player(A).unwrap().graveyard.len(), 2);
                    resolve(&mut g, &mut dm);
                    assert_eq!(hand(&g, A), 2);
                }
            }
            18503 => {
                permanent(&mut g, c);
                let x = add(&mut g, "Hill Giant", A, BF);
                let y = add(&mut g, "Grizzly Bears", A, BF);
                g.tap(x);
                g.tap(y);
                fund(&mut g, "4");
                let q = part(&mut g, A, Step::Upkeep);
                put(&mut g, &mut dm, q, 1);
                dm.ids = vec![x];
                resolve(&mut g, &mut dm);
                assert!(!g.is_tapped(x) && g.is_tapped(y));
                play(&mut g, Effect::tap(ChooseSpec::SpecificObject(x)));
                gather(&mut g, &mut dm, 0);
                assert!(g.is_tapped(x));
            }
            18504 => {
                let x = permanent(&mut g, c);
                library(&mut g, A, 1);
                let q = attack(&mut g, &[x]);
                put(&mut g, &mut dm, q, 1);
                resolve(&mut g, &mut dm);
                assert_eq!(hand(&g, A), 1);
                gather(&mut g, &mut dm, 1);
                resolve(&mut g, &mut dm);
                assert_eq!(g.turn.step, Some(Step::DeclareAttackers));
                assert_eq!(g.calculated_power(x), Some(4));
            }
            _ => unreachable!(),
        }
    }
}
fn late(c: &Case) {
    for alt in [false, true] {
        let (mut g, mut dm) = setup(c);
        match c.id {
            18533 | 18534 => {
                let x = permanent(&mut g, c);
                let y = add(&mut g, "Elite Vanguard", A, GY);
                let k = g.object(y).unwrap().stable_id;
                ability(&mut g, x, 0, vec![O(y)]);
                resolve(&mut g, &mut dm);
                let z = g.find_object_by_stable_id(k).unwrap();
                assert!(g.battlefield.contains(&z));
                if alt {
                    spell(&mut g, &named("Momentary Blink"), A, vec![O(z)]);
                    resolve(&mut g, &mut dm);
                    let t = g.find_object_by_stable_id(k).unwrap();
                    assert_ne!(t, z);
                    assert!(g.battlefield.contains(&t));
                    play(&mut g, Effect::destroy(ChooseSpec::SpecificObject(t)));
                    assert!(
                        g.player(A)
                            .unwrap()
                            .graveyard
                            .contains(&g.find_object_by_stable_id(k).unwrap())
                    );
                } else {
                    play(&mut g, Effect::destroy(ChooseSpec::SpecificObject(z)));
                    assert!(g.exile.contains(&g.find_object_by_stable_id(k).unwrap()));
                    gather(&mut g, &mut dm, 0);
                }
            }
            18537 => {
                let x = permanent(&mut g, c);
                let y = add(&mut g, "Sol Ring", A, BF);
                library(&mut g, A, 5);
                fund(&mut g, "2r");
                let q = part(&mut g, A, Step::End);
                put(&mut g, &mut dm, q, 1);
                dm.ids = vec![y];
                resolve(&mut g, &mut dm);
                assert_eq!(g.battlefield, vec![x]);
                assert_eq!(g.player(A).unwrap().library.len(), 5);
                assert!(g.exile.is_empty());
            }
            18586 => {
                let x = permanent(&mut g, c);
                // Leave the attacker alive so state-based deaths cannot
                // be mistaken for an extra sacrifice.
                let blocker = CardDefinitionBuilder::new(CardId::new(), "Blocker")
                    .card_types(vec![CardType::Creature])
                    .power_toughness(ironsmith::card::PowerToughness::fixed(1, 2))
                    .build();
                let a = g.create_object_from_definition(&blocker, B, BF);
                let b = g.create_object_from_definition(&blocker, B, BF);
                let land = add(&mut g, "Forest", A, BF);
                dm.ids = vec![land];
                attack(&mut g, &[x]);
                blockers(&mut g, &[(a, x), (b, x)]);
                let co = g.combat.clone().unwrap();
                g.turn.step = Some(Step::CombatDamage);
                // Damage assignment is submitted before the step. The DM
                // passed below handles replacements, not the allocation.
                let power = g.calculated_power(x).unwrap() as u32;
                assert!(power > 2);
                g.turn_store.combat_damage_assignments
                    .insert(x, [(a, 2), (b, power - 2)].into_iter().collect());
                let ev = ironsmith::game_loop::execute_combat_damage_step_with_dm(
                    &mut g, &co, false, &mut dm,
                );
                assert!(g.damage_on(a) > 0 && g.damage_on(b) > 0);
                let mut q = TriggerQueue::new();
                ironsmith::game_loop::queue_combat_damage_triggers(&mut g, &ev, &mut q);
                put(&mut g, &mut dm, q, 1);
                resolve(&mut g, &mut dm);
                assert!(g.battlefield.contains(&x) && !g.battlefield.contains(&land));
                assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            }
            18597 => {
                let y = creature(&mut g, "Witness", 2, 2);
                library(&mut g, A, 2);
                for _ in 0..2 {
                    add(&mut g, "Forest", B, Hand);
                    let x = g.create_object_from_definition(&c.def, A, Stack);
                    let mut e = StackEntry::new(x, A);
                    if alt {
                        g.object_mut(x).unwrap().apply_definition_face(&c.faces[1]);
                        e = e.with_casting_method(ironsmith::CastingMethod::SplitOtherHalf);
                    }
                    g.push_to_stack(e);
                    resolve(&mut g, &mut dm);
                }
                let q = hit(&g, y, B, 2);
                put(&mut g, &mut dm, q, 2);
                resolve(&mut g, &mut dm);
                resolve(&mut g, &mut dm);
                assert_eq!(
                    (hand(&g, A), hand(&g, B)),
                    if alt { (0, 0) } else { (2, 2) }
                );
            }
            18602 => {
                let s = permanent(&mut g, c);
                let y = spell(&mut g, &named("Phantasmal Image"), A, vec![]);
                let k = g.object(y).unwrap().stable_id;
                dm.ids = vec![s];
                resolve(&mut g, &mut dm);
                let t = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.current_name(t), g.current_name(s));
                kill(&mut g, t);
                let z = g.find_object_by_stable_id(k).unwrap();
                dm.targets = vec![O(z)];
                gather(&mut g, &mut dm, 1);
                assert_eq!(g.stack[0].targets, vec![O(z)]);
                resolve(&mut g, &mut dm);
                assert!(
                    g.battlefield
                        .contains(&g.find_object_by_stable_id(k).unwrap())
                );
            }
            18613 => {
                let x = permanent(&mut g, c);
                if alt {
                    ability(&mut g, x, 0, vec![]);
                    resolve(&mut g, &mut dm);
                    assert_eq!(tokens(&g), 1);
                } else {
                    enter(&mut g, &named("Mausoleum Wanderer"), A);
                }
                gather(&mut g, &mut dm, 1);
                resolve(&mut g, &mut dm);
                assert_eq!(g.player(A).unwrap().life, 22);
            }
            18641 => {
                let x = permanent(&mut g, c);
                let y = creature(&mut g, "Other", 3, 3);
                let a = add(&mut g, "Grizzly Bears", B, BF);
                let b = add(&mut g, "Hill Giant", B, BF);
                let j = add(&mut g, "General Jarkeld", A, BF);
                attack(&mut g, &[x, y]);
                let q = blockers(&mut g, &[(a, x), (b, y)]);
                put(&mut g, &mut dm, q, 1);
                resolve(&mut g, &mut dm);
                assert_eq!(g.calculated_power(x), Some(4));
                ability(&mut g, j, 0, vec![O(x), O(y)]);
                resolve(&mut g, &mut dm);
                assert_eq!(
                    ironsmith::combat_state::get_blockers(g.combat.as_ref().unwrap(), x),
                    &[b]
                );
                gather(&mut g, &mut dm, 0);
            }
            18645 => {
                let x = permanent(&mut g, c);
                let y = creature(&mut g, "Passenger", 2, 2);
                g.push_to_stack(
                    StackEntry::ability(x, A, c.def.spell_effect.clone().unwrap())
                        .with_targets(vec![O(y)]),
                );
                resolve(&mut g, &mut dm);
                assert!(g.object_has_ability(y, &StaticAbility::flying()));
                g.force_next_die_roll(if alt { 1 } else { 2 });
                play(
                    &mut g,
                    Effect::roll_die(6, ironsmith::PlayerFilter::Specific(B)),
                );
                assert_eq!(g.object_has_ability(y, &StaticAbility::flying()), !alt);
            }
            18647 => {
                let x = permanent(&mut g, c);
                let y = creature(&mut g, "Only creature", 2, 2);
                let k = g.object(y).unwrap().stable_id;
                if alt {
                    creature(&mut g, "Other", 2, 2);
                }
                spell(&mut g, &named("Momentary Blink"), A, vec![O(y)]);
                resolve(&mut g, &mut dm);
                assert!(
                    g.battlefield
                        .contains(&g.find_object_by_stable_id(k).unwrap())
                );
                let mut q = pending(&mut g);
                for e in ironsmith::triggers::check_state_triggers(&g, &[]).0 {
                    q.add(e);
                }
                put(&mut g, &mut dm, q, usize::from(!alt));
                if !alt {
                    resolve(&mut g, &mut dm);
                }
                assert_eq!(g.battlefield.contains(&x), alt);
            }
            18658 => {
                permanent(&mut g, c);
                let x = add(&mut g, "Pestilence", A, BF);
                for _ in 0..4 {
                    add(&mut g, "Swamp", A, BF);
                }
                fund(&mut g, "bbbbb");
                for n in 1..=4 {
                    let a = available(&g, x).unwrap();
                    act(&mut g, A, a, &mut dm).unwrap();
                    assert_eq!(g.player(A).unwrap().graveyard.len(), n);
                }
                if let Some(a) = available(&g, x) {
                    let n = g.stack.len();
                    assert!(
                        act(&mut g, A, a, &mut dm).is_err() || g.stack.len() == n,
                        "fifth activation with no Swamp"
                    );
                }
            }
            18659 => {
                permanent(&mut g, c);
                let x = add(&mut g, "Rakdos Cackler", A, Hand);
                fund(&mut g, if alt { "r" } else { "b" });
                if let Some(a) = cast(&g, x) {
                    let mut h = g.clone();
                    assert!(
                        act(&mut h, A, a, &mut Plan::default()).is_err() || h.stack.is_empty(),
                        "cast without Swamp"
                    );
                }
                add(&mut g, "Swamp", A, BF);
                cast_now(&mut g, x, &mut dm);
                assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            }
            18668 => {
                let t = if alt {
                    let t = add(&mut g, "Isamaru, Hound of Konda", B, BF);
                    g.set_as_commander(t, B);
                    change(&mut g, t, Modification::ChangeController(A));
                    t
                } else {
                    let t = spell(&mut g, &named("Isamaru, Hound of Konda"), A, vec![]);
                    g.set_as_commander(t, A);
                    t
                };
                assert_eq!(g.current_controller(t), Some(A));
                let s = g.create_object_from_definition(&c.def, A, Hand);
                fund(&mut g, "4u");
                let a = cast(&g, s).unwrap();
                let mut state = PriorityLoopState::new(g.players_in_game());
                let mut q = TriggerQueue::new();
                let mut out = answer(
                    &mut g,
                    &mut q,
                    &mut state,
                    &PriorityResponse::PriorityAction(a),
                    &mut dm,
                )
                .unwrap();
                let mut seen = false;
                for _ in 0..20 {
                    let GameProgress::NeedsDecisionCtx(ctx) = out else {
                        break;
                    };
                    if let DecisionContext::Modes(m) = &ctx {
                        assert_eq!(m.spec.max_modes, if alt { 2 } else { 1 });
                        seen = true;
                        break;
                    }
                    out = auto(&mut g, &mut q, &mut state, &ctx, &mut dm).unwrap();
                }
                assert!(seen);
            }
            18670 => {
                let x = put_down(&mut g, &c.def);
                let t = creature(&mut g, "Victim", 5, 5);
                library(&mut g, A, 4);
                dm.targets = vec![O(t)];
                cast_now(&mut g, x, &mut dm);
                assert_eq!(g.stack[0].targets, vec![O(t)]);
                assert_eq!(g.player(A).unwrap().library.len(), 4);
                if alt {
                    add(&mut g, "Hill Giant", A, Library);
                }
                resolve(&mut g, &mut dm);
                assert_eq!(g.calculated_power(t), Some(if alt { 2 } else { 1 }));
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.id {
        ..=18330 => early(c),
        18343..=18504 => middle(c),
        _ => late(c),
    }
}
