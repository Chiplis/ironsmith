//! Chrome Dome through Collective Effort.
use super::*;
use ironsmith::{
    DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, ObjectKind, PriorityLoopState,
    PriorityResponse, StackEntry, Step, Subtype, Target, TriggerQueue,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    decisions::context::{BooleanContext, DecisionContext, SelectOptionsContext, TargetsContext},
    game_loop::{
        CastStage, apply_decision_context_with_dm as auto,
        apply_priority_response_with_dm as answer, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
};
struct Decide(bool);
impl DecisionMaker for Decide {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 && c.can_accept
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if self.0
            && c.options.iter().any(|o| o.description == "Don't copy")
            && let Some(o) = c.options.iter().find(|o| o.legal && o.object_id.is_some())
        {
            return vec![o.index];
        }
        c.options
            .iter()
            .filter(|o| o.legal)
            .take(c.min.max(1))
            .map(|o| o.index)
            .collect()
    }
    fn decide_objects(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|i| i.legal)
            .take(if self.0 {
                c.max.unwrap_or(c.candidates.len())
            } else {
                c.min
            })
            .map(|i| i.id)
            .collect()
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        First.decide_targets(g, c)
    }
}
fn resolve(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(g, &mut Decide(yes))
        .unwrap()
        .expect_complete();
}
fn drain(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn fund(g: &mut GameState, p: PlayerId, d: &CardDefinition) {
    for pip in d.card.mana_cost.as_ref().unwrap().pips() {
        let (mana, n) = match pip[0] {
            ManaSymbol::Generic(x) => (ManaSymbol::Colorless, u32::from(x)),
            other => (other, 1),
        };
        g.player_mut(p).unwrap().mana_pool.add(mana, n);
    }
}
fn perform(g: &mut GameState, a: LegalAction, x: u32, kick: bool, targets: &[Target]) {
    perform_modes(g, a, x, kick, targets, &[])
}
fn perform_modes(
    g: &mut GameState,
    a: LegalAction,
    x: u32,
    kick: bool,
    targets: &[Target],
    modes: &[usize],
) {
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
            && s.pending_mana_ability.is_none()
            && s.pending_cast.is_none()
            && s.pending_method_selection.is_none()
        {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = out else {
            panic!("payment interrupted")
        };
        let response = if matches!(&ctx, DecisionContext::Modes(_)) && !modes.is_empty() {
            Some(PriorityResponse::Modes(modes.to_vec()))
        } else if matches!(&ctx, DecisionContext::Targets(r) if !targets.is_empty() || r.requirements.iter().all(|t|t.min_targets==0))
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
            && s.pending_mana_ability.is_none()
            && s.pending_cast.is_none()
            && s.pending_method_selection.is_none()
    );
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn cast(
    g: &mut GameState,
    p: PlayerId,
    d: &CardDefinition,
    x: u32,
    kick: bool,
    targets: &[Target],
) -> ObjectId {
    let id = g.create_object_from_definition(d, p, Zone::Hand);
    let stable = g.object(id).unwrap().stable_id;
    g.turn.priority_player = Some(p);
    let action = ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        .expect("payable spell");
    perform(g, action, x, kick, targets);
    let id = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(id).unwrap().zone, Zone::Stack);
    id
}
fn boon(name: &str, n: u32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Instant])
        .mana_cost(ManaCost::from_generic(n))
        .with_spell_effect(vec![Effect::gain_life(1)])
        .build()
}
fn body(name: &str) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Artifact, CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 3))
        .mana_cost(ManaCost::from_generic(1))
        .build()
}
use super::myriad::fund as mana;
const BF: Zone = Zone::Battlefield;

fn named(route: &str, name: &str) -> CardDefinition {
    thread_local! {static CACHE:std::cell::RefCell<std::collections::HashMap<String,CardDefinition>>=Default::default();}
    CACHE.with(|v| {
        v.borrow_mut()
            .entry(route.to_owned())
            .or_insert_with(|| subject(&json!({"route":route,"faces":[name]})).remove(0))
            .clone()
    })
}
fn place(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, A, BF)
}
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) -> ObjectId {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, p).with_targets(ts));
    id
}
fn enter(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let id = spell(g, d, A, vec![]);
    let k = g.object(id).unwrap().stable_id;
    resolve(g, true);
    drain(g);
    g.find_object_by_stable_id(k).unwrap()
}
fn ready(g: &mut GameState, x: ObjectId) -> Option<LegalAction> {
    g.turn.priority_player = Some(A);
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
}
fn activate(g: &mut GameState, x: ObjectId) {
    let a = ready(g, x).expect("legal activation");
    perform(g, a, 0, false, &[]);
}
fn can(g: &mut GameState, id: ObjectId, p: PlayerId) -> bool {
    g.turn.priority_player = Some(p);
    ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
}
const GY: Zone = Zone::Graveyard;
const EX: Zone = Zone::Exile;
fn put(g: &mut GameState, d: &CardDefinition, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, A, z)
}
use Target::{Object as O, Player as P};
const LIB: Zone = Zone::Library;
fn land() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Island probe")
        .card_types(vec![CardType::Land])
        .build()
}
fn find(g: &GameState, z: Zone, n: &str) -> ObjectId {
    g.objects_in_zone(z)
        .into_iter()
        .find(|id| g.current_name(*id).as_deref() == Some(n))
        .unwrap_or_else(|| panic!("{n} missing in {z:?}"))
}
fn action(g: &mut GameState, id: ObjectId, x: u32, mana: bool) {
    g.turn.priority_player = Some(A);
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| match a {
            LegalAction::ActivateManaAbility { source, .. } => mana && *source == id,
            LegalAction::ActivateAbility { source, .. } => !mana && *source == id,
            _ => false,
        })
        .last()
        .expect("activation available");
    perform(g, a, x, false, &[]);
}
fn pass(g: &mut GameState, yes: bool) -> TriggerQueue {
    let mut s = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    for _ in 0..2 {
        answer(
            g,
            &mut q,
            &mut s,
            &PriorityResponse::PriorityAction(LegalAction::PassPriority),
            &mut Decide(yes),
        )
        .unwrap();
    }
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&id| g.object(id).unwrap().kind == ObjectKind::Token)
        .collect()
}
const HAND: Zone = Zone::Hand;
fn attack(g: &mut GameState, x: ObjectId, p: PlayerId) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.turn.priority_player = Some(p);
    g.mark_combat_phase_started();
    g.remove_summoning_sickness(x);
    g.refresh_continuous_state().unwrap();
    let mut q = TriggerQueue::new();
    let mut combat = ironsmith::CombatState::default();
    let targets = [ironsmith::AttackerDeclaration {
        creature: x,
        target: ironsmith::AttackTarget::Player(if p == B { A } else { B }),
    }];
    ironsmith::game_loop::apply_attacker_declarations_with_dm(
        g,
        &mut combat,
        &mut q,
        &targets,
        &mut Decide(true),
    )
    .unwrap();
    g.combat = Some(combat);
    q
}
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn typed(st: Subtype) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Typed")
        .card_types(vec![CardType::Creature])
        .subtypes(vec![st])
        .power_toughness(PowerToughness::fixed(2, 3))
        .mana_cost(ManaCost::from_generic(1))
        .build()
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut Decide(true)).unwrap();
}
fn cast_subject(g: &mut GameState, c: &Case, targets: &[Target]) -> ObjectId {
    fund(g, A, &c.def);
    cast(g, A, &c.def, 0, false, targets)
}
use ironsmith::decisions::context::{NumberContext, SelectObjectsContext, TextInputContext};
fn apply(g: &mut GameState, e: Effect) {
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(src, A, vec![e]));
    resolve(g, true);
}
use ironsmith::{
    Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
};
fn modify(g: &mut GameState, x: ObjectId, m: Modification) {
    let s = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(s, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn step(g: &mut GameState, p: Phase, t: Option<Step>) -> TriggerQueue {
    g.turn.phase = p;
    g.turn.step = t;
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
#[derive(Default)]
struct Plan {
    player: Option<PlayerId>,
    id: Option<ObjectId>,
    last: bool,
    order: Vec<PlayerId>,
}
impl DecisionMaker for Plan {
    fn decide_text(&mut self, _: &GameState, _: &TextInputContext) -> String {
        "Lightning Bolt".into()
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        4u32.clamp(c.min, c.max)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.order.push(c.player);
        if let Some(x) = self.id
            && c.candidates.iter().any(|o| o.legal && o.id == x)
        {
            return vec![x];
        }
        if self.last
            && let Some(x) = c.candidates.iter().rfind(|o| o.legal)
        {
            return vec![x.id];
        }
        First.decide_objects(g, c)
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        self.order.push(c.player);
        if self.last {
            return vec![c.options.iter().rfind(|o| o.legal).unwrap().index];
        }
        First.decide_options(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        let t = self.id.map(O).or_else(|| self.player.map(P));
        if let Some(t) = t {
            assert!(c.requirements[0].legal_targets.contains(&t));
            return vec![t];
        }
        First.decide_targets(g, c)
    }
}
fn draw_pile(g: &mut GameState, p: PlayerId, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&land(), p, LIB);
    }
}
fn aim(g: &mut GameState, mut q: TriggerQueue, x: ObjectId) {
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut Plan {
            id: Some(x),
            ..Default::default()
        },
    )
    .unwrap();
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn bolter() -> CardDefinition {
    named("lightning-bolt", "Lightning Bolt")
}
fn multi() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.turn_number = 2;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
const C: PlayerId = PlayerId(2);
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
use ironsmith::{
    Color, decision::BlockerDeclaration, decisions::context::ColorsContext,
    game_loop::apply_multiplayer_blocker_declarations, object::AttachmentTarget,
};
fn remove(g: &mut GameState, id: ObjectId) {
    g.move_object_by_effect(id, GY).unwrap();
}
fn sba(g: &mut GameState) {
    ironsmith::game_loop::check_and_apply_sbas(g, &mut TriggerQueue::new()).unwrap();
}
fn swing(g: &mut GameState, n: usize) -> Vec<ObjectId> {
    g.turn.active_player = B;
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut co = ironsmith::CombatState::default();
    let mut v = vec![];
    for _ in 0..n {
        let x = g.create_object_from_definition(&named("raging-goblin", "Raging Goblin"), B, BF);
        co.attackers.push(ironsmith::AttackerInfo {
            creature: x,
            target: ironsmith::AttackTarget::Player(A),
        });
        v.push(x);
    }
    g.combat = Some(co);
    v
}
fn circle(c: &Case) {
    let mut g = multi();
    let s = place(&mut g, &c.def);
    g.set_chosen_color(s, Color::Red);
    mana(&mut g, "6");
    let n = if c.id == 11458 { 3 } else { 1 };
    let v = swing(&mut g, n);
    if c.id == 11457 {
        g.add_counters(v[0], PLUS, 3).unwrap();
    }
    if c.id == 11459 {
        g.player_mut(A).unwrap().life = 1;
    }
    g.turn.step = Some(Step::CombatDamage);
    let co = g.combat.clone().unwrap();
    let events = ironsmith::execute_combat_damage_step(&mut g, &co, false);
    let mut q = TriggerQueue::new();
    ironsmith::queue_combat_damage_triggers(&mut g, &events, &mut q);
    if c.id == 11459 {
        assert_eq!(g.player(A).unwrap().life, 0);
        ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut q).unwrap();
        assert!(!g.player(A).unwrap().is_in_game());
        return;
    }
    let victim = if c.id == 11460 { C } else { B };
    put_triggers_on_stack_with_dm(
        &mut g,
        &mut q,
        &mut Plan {
            player: Some(victim),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(g.stack.len(), n);
    for _ in 0..n {
        resolve(&mut g, true);
    }
    assert_eq!(g.player(victim).unwrap().life, 20 - n as i32);
    assert_eq!(
        g.player(A).unwrap().life,
        if c.id == 11457 { 17 } else { 20 }
    );
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 6 - n as u32);
}
fn activations(c: &Case) {
    let mut g = game();
    match c.id {
        11362 => {
            let s = place(&mut g, &c.def);
            let x = place(&mut g, &named("ichor-wellspring", "Ichor Wellspring"));
            draw_pile(&mut g, A, 2);
            mana(&mut g, "5");
            let a = ready(&mut g, s).unwrap();
            perform(&mut g, a, 0, false, &[O(x)]);
            let q = pass(&mut g, true);
            stack(&mut g, q);
            assert_eq!(tokens(&g).len(), 1);
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        11480 => {
            let n = place(&mut g, &named("pithing-needle", "Pithing Needle"));
            g.set_chosen_named_option(n, c.name.clone());
            g.refresh_continuous_state().unwrap();
            let x = put(&mut g, &c.def, HAND);
            ironsmith::special_actions::perform(
                ironsmith::special_actions::SpecialAction::DiscardFromHand { card_id: x },
                &mut g,
                A,
                &mut First,
            )
            .unwrap();
            assert!(g.stack.is_empty());
            find(&g, GY, &c.name);
        }
        11520 => {
            for yes in [false, true] {
                let mut g = game();
                let s = place(&mut g, &c.def);
                put(&mut g, &body("eligible"), LIB);
                mana(&mut g, "3");
                action(&mut g, s, 3, false);
                resolve(&mut g, yes);
                find(&g, if yes { HAND } else { LIB }, "eligible");
            }
        }
        11702 => {
            let s = place(&mut g, &c.def);
            let x = place(&mut g, &land());
            for n in [3, 6] {
                mana(&mut g, "6");
                g.force_next_die_roll(n);
                activate(&mut g, s);
                assert_eq!(g.take_forced_die_roll(), None);
                let q = pass(&mut g, true);
                assert_eq!(g.counter_count(s, PLUS), 3);
                if n == 3 {
                    aim(&mut g, q, x);
                    resolve(&mut g, true);
                } else {
                    stack(&mut g, q);
                    assert!(g.stack.is_empty());
                }
            }
        }
        11946 => {
            for gone in [false, true] {
                let mut g = game();
                let x = creature(&mut g, "chosen", 2, 4);
                let y = g.create_object_from_definition(&body("target"), B, BF);
                cast_subject(&mut g, c, &[O(y)]);
                g.add_counters(x, PLUS, 2).unwrap();
                if gone {
                    remove(&mut g, x);
                }
                resolve(&mut g, true);
                assert_eq!(g.damage_on(y), 4);
            }
        }
        12059 => {
            let s = place(&mut g, &c.def);
            g.remove_summoning_sickness(s);
            g.turn.active_player = B;
            g.create_object_from_definition(&named("abrade", "Abrade"), B, HAND);
            let a = ready(&mut g, s).unwrap();
            perform(&mut g, a, 0, false, &[P(B)]);
            resolve(&mut g, true);
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack[0].chosen_modes, Some(vec![0]));
            assert_eq!(g.stack[1].chosen_modes, g.stack[0].chosen_modes);
            resolve(&mut g, true);
            assert_eq!(g.damage_on(s), 3);
        }
        12072 => {
            struct Mix(usize);
            impl DecisionMaker for Mix {
                fn decide_colors(&mut self, _: &GameState, c: &ColorsContext) -> Vec<Color> {
                    (0..c.count)
                        .map(|_| {
                            self.0 += 1;
                            if self.0 == 1 { Color::Blue } else { Color::Red }
                        })
                        .collect()
                }
            }
            let s = place(&mut g, &c.def);
            g.add_counters(s, CounterType::Charge, 2).unwrap();
            g.mark_main_phase_started();
            let q = step(&mut g, Phase::FirstMain, None);
            stack(&mut g, q);
            resolve_stack_entry_with(&mut g, &mut Mix(0))
                .unwrap()
                .expect_complete();
            assert_eq!(g.counter_count(s, CounterType::Charge), 0);
            let m = &g.player(A).unwrap().mana_pool;
            assert_eq!((m.blue, m.red), (1, 1));
        }
        12098 => {
            let s = place(&mut g, &c.def);
            let v = swing(&mut g, 3);
            for _ in 0..2 {
                mana(&mut g, "1w");
                activate(&mut g, s);
                resolve(&mut g, true);
            }
            block(&mut g, &[(s, v[0]), (s, v[1]), (s, v[2])]);
        }
        12153 => {
            let s = place(&mut g, &c.def);
            g.remove_summoning_sickness(s);
            mana(&mut g, "4");
            action(&mut g, s, 0, true);
            assert!(g.is_tapped(s));
            assert_eq!(g.effect_store.delayed_triggers.len(), 1);
            put(&mut g, &bolter(), LIB);
            // A two-mana instant with a land back face distinguishes the
            // type test from the strict mana-value comparison.
            let shelter = subject(&json!({
                "route":"sejiri-shelter-sejiri-glacier",
                "faces":["Sejiri Shelter", "Sejiri Glacier"]
            }));
            for (cost, expected) in [(3, "Sejiri Shelter"), (2, "Lightning Bolt")] {
                let mut h = g.clone();
                for face in &shelter {
                    h.register_linked_face_definition(face);
                }
                put(&mut h, &shelter[0], LIB);
                cast(&mut h, A, &boon("Cause", cost), 0, false, &[]);
                assert_eq!(h.stack.len(), 2);
                resolve(&mut h, true);
                let selected = find(&h, EX, expected);
                assert!(can(&mut h, selected, A));
                assert_eq!(h.player(A).unwrap().library.len(), 1);
            }
            for (route, a, b) in [
                ("fire-ice", "Fire", "Ice"),
                (
                    "delver-of-secrets-insectile-aberration",
                    "Delver of Secrets",
                    "Insectile Aberration",
                ),
            ] {
                let ds = subject(&json!({"route":route,"faces":[a,b]}));
                for face in &ds {
                    g.register_linked_face_definition(face);
                }
                let witness = put(&mut g, &ds[0], LIB);
                if route == "fire-ice" {
                    assert_eq!(g.object(witness).unwrap().linked_face_mana_value(), Some(4));
                }
            }
            cast(&mut g, A, &boon("Cause", 4), 0, false, &[]);
            assert_eq!(g.stack.len(), 2, "the next spell must trigger the delayed ability");
            resolve(&mut g, true);
            let x = find(&g, EX, "Lightning Bolt");
            assert_eq!(g.player(A).unwrap().library.len(), 2);
            assert!(can(&mut g, x, A));
        }
        _ => unreachable!(),
    }
}
fn city(c: &Case) {
    let mut g = game();
    match c.id {
        11532 | 11533 => {
            let ape = named("kird-ape", "Kird Ape");
            let x = place(&mut g, &ape);
            let v = g.create_token_object_from_definition(&ape, B, BF);
            let other = place(&mut g, &body("Unrelated"));
            g.add_counters(other, PLUS, 1).unwrap();
            place(&mut g, &c.def);
            g.refresh_continuous_state().unwrap();
            let (entries, _) = ironsmith::triggers::check_state_triggers(&g, &[]);
            let mut q = TriggerQueue::new();
            assert_eq!(entries.len(), 1);
            for e in entries {
                q.add(e);
            }
            stack(&mut g, q);
            resolve(&mut g, true);
            assert!(!g.battlefield.contains(&x));
            assert!(g.battlefield.contains(&v));
            assert_eq!(g.counter_count(other, PLUS), 1);
        }
        11540 => {
            let s = place(&mut g, &c.def);
            for _ in 0..2 {
                let mut q = TriggerQueue::new();
                ironsmith::game_loop::add_lore_counters_and_check_chapters(&mut g, s, 1, &mut q)
                    .unwrap();
                stack(&mut g, q);
                resolve(&mut g, true);
                let x = tokens(&g)[0];
                if tokens(&g).len() == 1 {
                    g.tap(x);
                    g.add_counters(x, CounterType::Charge, 2).unwrap();
                }
            }
            let t = tokens(&g);
            assert_eq!(t.len(), 2);
            assert_eq!(g.current_name(t[0]), g.current_name(t[1]));
            let new = t.into_iter().find(|&x| !g.is_tapped(x)).unwrap();
            assert_eq!(g.counter_count(new, CounterType::Charge), 0);
        }
        11543 | 11545 => {
            let (d, z) = if c.id == 11543 {
                (named("street-wraith", "Street Wraith"), HAND)
            } else {
                (named("forest", "Forest"), BF)
            };
            let x = g.create_object_from_definition(&d, B, z);
            g.turn.priority_player = Some(B);
            let legal = |g: &GameState| {
                ironsmith::compute_legal_actions(g,B).unwrap().iter().any(|a|matches!(a,LegalAction::ActivateAbility{source,..}|LegalAction::ActivateManaAbility{source,..} if *source==x))
            };
            assert!(legal(&g));
            place(&mut g, &c.def);
            g.refresh_continuous_state().unwrap();
            assert!(!legal(&g));
            // Rebuild turn-dependent restrictions through the real turn boundary.
            g.next_turn();
            assert_eq!(g.turn.active_player, B);
            g.turn.phase = Phase::FirstMain;
            g.turn.step = None;
            g.turn.priority_player = Some(B);
            g.refresh_continuous_state().unwrap();
            assert!(legal(&g));
        }
        11544 => {
            place(&mut g, &c.def);
            g.create_object_from_definition(&named("soul-warden", "Soul Warden"), B, BF);
            enter(&mut g, &body("visitor"));
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g, true);
            assert_eq!(g.player(B).unwrap().life, 21);
        }
        11546 => {
            let land_id = put(&mut g, &c.def, HAND);
            perform(&mut g, LegalAction::PlayLand { land_id }, 0, false, &[]);
            assert!(g.stack.is_empty());
            find(&g, BF, &c.name);
            g.turn.priority_player = Some(A);
            place(&mut g, &named("exploration", "Exploration"));
            g.refresh_continuous_state().unwrap();
            let land_id = put(&mut g, &land(), HAND);
            perform(&mut g, LegalAction::PlayLand { land_id }, 0, false, &[]);
            resolve(&mut g, true);
            find(&g, GY, &c.name);
        }
        11577 => {
            let s = place(&mut g, &c.def);
            let x = g.create_object_from_definition(&body("food"), B, BF);
            draw_pile(&mut g, A, 1);
            let q = step(&mut g, Phase::Combat, Some(Step::BeginCombat));
            stack(&mut g, q);
            g.push_to_stack(StackEntry::ability(x, B, vec![Effect::sacrifice_source()]));
            resolve(&mut g, true);
            find(&g, GY, "food");
            resolve(&mut g, true);
            assert!(!g.is_tapped(s));
            assert_eq!(g.player(A).unwrap().life, 20);
            assert!(g.player(A).unwrap().hand.is_empty());
        }
        _ => unreachable!(),
    }
}
fn modes(g: &mut GameState, c: &Case, ms: &[usize], ts: &[Target], x: u32) {
    let id = put(g, &c.def, HAND);
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        .unwrap();
    perform_modes(g, a, x, false, ts, ms);
    assert_eq!(g.stack[0].chosen_modes.as_deref(), Some(ms));
}
fn attach(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    g.refresh_continuous_state().unwrap();
}
fn spells(c: &Case) {
    let mut g = game();
    match c.id {
        11492 => {
            for (rolls, n) in [([1, 4, 4], 2), ([3, 3, 3], 1), ([1, 2, 3], 3)] {
                let mut g = game();
                for z in rolls {
                    g.force_next_die_roll(z);
                }
                spell(&mut g, &c.def, A, vec![]);
                resolve(&mut g, true);
                assert_eq!(tokens(&g).len(), n);
            }
        }
        11614 | 11615 => {
            for m in 1usize..8 {
                let mut g = game();
                let x = place(&mut g, &named("serra-angel", "Serra Angel"));
                let y = creature(&mut g, "ground", 2, 4);
                let ms = (0..3)
                    .filter(|&i| m & (1 << i) != 0)
                    .collect::<Vec<usize>>();
                let ts = ms
                    .iter()
                    .map(|&i| [O(x), O(y), P(B)][i])
                    .collect::<Vec<_>>();
                mana(&mut g, "rg2");
                modes(&mut g, c, &ms, &ts, 2);
                resolve(&mut g, true);
                assert_eq!(g.damage_on(x), 2 * (m as u32 & 1));
                assert_eq!(g.damage_on(y), m as u32 & 2);
                assert_eq!(g.player(B).unwrap().life, if m & 4 == 0 { 20 } else { 18 });
            }
        }
        11639 => {
            let bear = named("grizzly-bears", "Grizzly Bears");
            let aura = named("holy-strength", "Holy Strength");
            let x = place(&mut g, &bear);
            let a = place(&mut g, &aura);
            attach(&mut g, a, x);
            for _ in 0..3 {
                place(&mut g, &land());
            }
            put(&mut g, &bear, LIB);
            put(&mut g, &aura, LIB);
            spell(&mut g, &c.def, A, vec![]);
            resolve(&mut g, true);
            assert_eq!(g.battlefield.len(), 7);
            assert_eq!(g.current_power(x), Some(4));
            assert_eq!(g.battlefield.iter().filter(|&&v| g.is_tapped(v)).count(), 2);
        }
        11647 | 11648 => {
            let s = place(&mut g, &named("the-eldest-reborn", "The Eldest Reborn"));
            let n = if c.id == 11648 { 2 } else { 1 };
            g.add_counters(s, CounterType::Lore, n).unwrap();
            let _ = pending(&mut g);
            if n == 2 {
                fund(&mut g, A, &c.def);
                modes(&mut g, c, &[1], &[O(s)], 0);
                let q = pass(&mut g, true);
                stack(&mut g, q);
                assert!(g.stack.is_empty());
                assert_eq!(g.counter_count(s, CounterType::Lore), 1);
            }
            fund(&mut g, A, &c.def);
            modes(&mut g, c, &[2], &[O(s)], 0);
            let q = pass(&mut g, true);
            stack(&mut g, q);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.counter_count(s, CounterType::Lore), 2);
        }
        11713 => {
            let x = place(&mut g, &named("courser-of-kruphix", "Courser of Kruphix"));
            let a = place(&mut g, &named("holy-strength", "Holy Strength"));
            attach(&mut g, a, x);
            for _ in 0..7 {
                put(&mut g, &land(), GY);
            }
            spell(&mut g, &c.def, A, vec![]);
            resolve(&mut g, true);
            find(&g, GY, "Holy Strength");
            assert_ne!(find(&g, BF, "Courser of Kruphix"), x);
        }
        11719 => {
            for _ in 0..3 {
                put(&mut g, &land(), GY);
            }
            spell(&mut g, &c.def, A, vec![P(A)]);
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            find(&g, GY, &c.name);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        11815 => {
            let x = put(&mut g, &body("hybrid"), GY);
            draw_pile(&mut g, A, 1);
            spell(&mut g, &c.def, A, vec![O(x)]);
            resolve(&mut g, true);
            find(&g, EX, "hybrid");
            assert_eq!(g.player(A).unwrap().life, 23);
            assert!(g.player(A).unwrap().hand.is_empty());
        }
        12010 => {
            let x = place(&mut g, &body("blink"));
            spell(&mut g, &bolter(), B, vec![O(x)]);
            spell(&mut g, &c.def, A, vec![O(x)]);
            resolve(&mut g, true);
            let y = find(&g, BF, "blink");
            assert_ne!(x, y);
            resolve(&mut g, true);
            assert_eq!(g.damage_on(y), 0);
            spell(&mut g, &named("wrath-of-god", "Wrath of God"), B, vec![]);
            resolve(&mut g, true);
            find(&g, GY, "blink");
        }
        12038 => {
            for n in [1u32, 2] {
                let mut g = game();
                for _ in 0..n {
                    for i in 1..=6 {
                        g.force_next_die_roll(i);
                    }
                }
                mana(&mut g, if n == 1 { "6" } else { "66" });
                cast(&mut g, A, &c.def, n * 6, false, &[]);
                resolve(&mut g, true);
                drain(&mut g);
                resolve(&mut g, true);
                let s = find(&g, BF, &c.name);
                assert_eq!(g.counter_count(s, PLUS), 3 * n);
                assert_eq!(tokens(&g).len(), 3 * n as usize);
            }
        }
        12046 => {
            for robot in [false, true] {
                let mut g = game();
                place(
                    &mut g,
                    &if robot {
                        typed(Subtype::Robot)
                    } else {
                        body("Mechanical helper")
                    },
                );
                g.force_next_die_roll(3);
                spell(&mut g, &c.def, A, vec![]);
                resolve(&mut g, true);
                assert_eq!(tokens(&g).len(), if robot { 3 } else { 2 });
            }
        }
        12116 => {
            for destroy in [false, true] {
                let mut g = game();
                let x = place(&mut g, &named("sol-ring", "Sol Ring"));
                let d = if destroy {
                    named("disenchant", "Disenchant")
                } else {
                    named("revoke-existence", "Revoke Existence")
                };
                spell(&mut g, &d, B, vec![O(x)]);
                resolve(&mut g, true);
                find(&g, if destroy { GY } else { EX }, "Sol Ring");
                mana(&mut g, "g");
                let s = put(&mut g, &c.def, HAND);
                assert_eq!(can(&mut g, s, A), destroy);
            }
        }
        12257 => {
            draw_pile(&mut g, A, 3);
            for n in [3, 3, 4] {
                let d = CardDefinitionBuilder::new(
                    CardId::new(),
                    if n == 3 { "cheap" } else { "costly" },
                )
                .mana_cost(ManaCost::from_generic(n))
                .card_types(vec![CardType::Sorcery])
                .with_spell_effect(vec![Effect::gain_life(n as i32)])
                .build();
                put(&mut g, &d, LIB);
            }
            spell(&mut g, &c.def, A, vec![]);
            resolve(&mut g, true);
            assert_eq!(g.stack.len(), 2);
            find(&g, LIB, "costly");
            resolve(&mut g, true);
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().life, 26);
        }
        _ => unreachable!(),
    }
}
use ironsmith::{ChooseSpec::SpecificObject as Obj, StaticAbility};
fn entry(c: &Case) {
    let mut g = game();
    match c.id {
        11643 => {
            for spirit in [true, false] {
                let mut g = game();
                place(&mut g, &c.def);
                let x = place(
                    &mut g,
                    &typed(if spirit {
                        Subtype::Human
                    } else {
                        Subtype::Spirit
                    }),
                );
                enter(
                    &mut g,
                    &typed(if spirit {
                        Subtype::Spirit
                    } else {
                        Subtype::Human
                    }),
                );
                assert_eq!(g.stack.len(), 1);
                resolve(&mut g, true);
                assert_eq!(g.damage_on(x), 3);
            }
        }
        11685 => {
            for tapped in [true, false] {
                let mut g = game();
                let x = place(&mut g, &body("host"));
                if tapped {
                    g.tap(x);
                }
                cast_subject(&mut g, c, &[O(x)]);
                resolve(&mut g, true);
                drain(&mut g);
                resolve(&mut g, true);
                find(&g, BF, &c.name);
                assert!(g.is_tapped(x));
            }
        }
        11736 => {
            swing(&mut g, 3);
            fund(&mut g, A, &c.def);
            mana(&mut g, "2r");
            cast(&mut g, A, &c.def, 0, true, &[]);
            let mut q = pass(&mut g, true);
            put_triggers_on_stack_with_dm(
                &mut g,
                &mut q,
                &mut Plan {
                    player: Some(B),
                    ..Default::default()
                },
            )
            .unwrap();
            resolve(&mut g, true);
            assert_eq!(g.player(B).unwrap().life, 17);
        }
        11754 => {
            let s = place(&mut g, &c.def);
            g.set_class_level(s, 2);
            let x = place(&mut g, &named("child-of-night", "Child of Night"));
            let y = place(&mut g, &body("survivor"));
            g.refresh_continuous_state().unwrap();
            g.push_to_stack(StackEntry::ability(
                x,
                A,
                vec![Effect::deal_damage(1, Obj(x))],
            ));
            let mut q = pass(&mut g, true);
            // Passes resolve the damage. The next priority checkpoint
            // performs state-based actions before announcing targets.
            ironsmith::game_loop::check_and_apply_sbas_with(&mut g, &mut q, &mut Decide(true)).unwrap();
            stack(&mut g, q);
            find(&g, GY, "Child of Night");
            assert_eq!(g.player(A).unwrap().life, 22);
            assert_eq!(g.stack[0].targets, vec![O(y)]);
            resolve(&mut g, true);
            assert_eq!(g.counter_count(y, PLUS), 1);
        }
        11756 => {
            let s = place(&mut g, &c.def);
            g.set_class_level(s, 2);
            put(&mut g, &body("revive"), GY);
            place(&mut g, &named("glorious-anthem", "Glorious Anthem"));
            mana(&mut g, "4w");
            activate(&mut g, s);
            let q = pass(&mut g, true);
            stack(&mut g, q);
            resolve(&mut g, true);
            let x = find(&g, BF, "revive");
            assert_eq!(g.current_toughness(x), Some(4));
            assert_eq!(g.player(A).unwrap().life, 25);
        }
        11787 => {
            put(&mut g, &c.def, GY);
            put(&mut g, &body("newcomer"), GY);
            spell(&mut g, &named("living-death", "Living Death"), A, vec![]);
            resolve(&mut g, true);
            find(&g, BF, "newcomer");
            let x = find(&g, BF, &c.name);
            assert_eq!(g.current_toughness(x), Some(0));
        }
        11943 => {
            draw_pile(&mut g, A, 4);
            enter(&mut g, &c.def);
            resolve(&mut g, false);
            assert_eq!(g.player(A).unwrap().library.len(), 3);
            assert_eq!(g.objects_in_zone(EX).len(), 1);
        }
        11967 | 11968 => {
            if c.id == 11967 {
                place(&mut g, &named("glorious-anthem", "Glorious Anthem"));
            }
            enter(&mut g, &c.def);
            if c.id == 11967 {
                resolve(&mut g, false);
                find(&g, GY, "Glorious Anthem");
            }
            assert!(g.stack.is_empty());
            find(&g, BF, &c.name);
        }
        12206 | 12216 => {
            draw_pile(&mut g, B, 1);
            draw_pile(&mut g, A, 3);
            place(&mut g, &named("beast-whisperer", "Beast Whisperer"));
            let x = put(&mut g, &named("flametongue-kavu", "Flametongue Kavu"), GY);
            fund(&mut g, A, &c.def);
            cast(&mut g, A, &c.def, 0, true, &[O(x)]);
            let mut q = pass(&mut g, true);
            assert_eq!(g.player(B).unwrap().hand.len(), 1);
            assert_eq!(tokens(&g).len(), 1);
            let token = tokens(&g)[0];
            let original = *g
                .battlefield
                .iter()
                .find(|&&v| v != token && g.current_name(v).as_deref() == Some("Flametongue Kavu"))
                .unwrap();
            put_triggers_on_stack_with_dm(
                &mut g,
                &mut q,
                &mut Plan {
                    id: Some(token),
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(g.stack.len(), 2);
            assert!(
                g.stack
                    .iter()
                    .any(|e| e.object_id == original && e.targets == vec![O(token)])
            );
            assert!(g.player(A).unwrap().hand.is_empty());
        }
        12247 => {
            let s = place(&mut g, &c.def);
            modify(
                &mut g,
                s,
                Modification::AddAbility(StaticAbility::indestructible()),
            );
            let a = place(&mut g, &body("first"));
            let b = place(&mut g, &body("second"));
            for x in [a, b] {
                g.add_counters(x, PLUS, 1).unwrap();
            }
            spell(&mut g, &named("wrath-of-god", "Wrath of God"), A, vec![]);
            let mut q = pass(&mut g, true);
            let a = find(&g, GY, "first");
            let b = find(&g, GY, "second");
            struct Pick;
            impl DecisionMaker for Pick {
                fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
                    let v = &c.requirements[0].legal_targets;
                    assert_eq!(v.len(), 1);
                    v.clone()
                }
            }
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Pick).unwrap();
            assert_eq!(g.stack.len(), 2);
            for x in [a, b] {
                assert!(g.stack.iter().any(|e| e.targets == vec![O(x)]));
            }
        }
        _ => unreachable!(),
    }
}
fn hide(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        let d = if c.id == 11841 {
            land()
        } else {
            boon("hidden", 6)
        };
        for _ in 0..4 {
            put(&mut g, &d, LIB);
        }
        let h = put(&mut g, &named("clive-s-hideaway", "Clive's Hideaway"), HAND);
        perform(&mut g, LegalAction::PlayLand { land_id: h }, 0, false, &[]);
        resolve(&mut g, true);
        let s = find(&g, BF, "Clive's Hideaway");
        g.untap(s);
        for name in ["one", "two", "three"] {
            let def = CardDefinitionBuilder::new(CardId::new(), name)
                .supertypes(vec![ironsmith::Supertype::Legendary])
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(2, 2))
                .build();
            place(&mut g, &def);
        }
        if c.id == 11841 && yes {
            place(&mut g, &named("exploration", "Exploration"));
            g.refresh_continuous_state().unwrap();
        }
        mana(&mut g, "2");
        activate(&mut g, s);
        if c.id != 11834 || yes {
            place(&mut g, &c.def);
        }
        resolve(&mut g, c.id != 11850 || yes);
        if yes && c.id == 11841 {
            find(&g, BF, "Island probe");
        } else if yes {
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().life, 21);
        } else {
            assert!(g.stack.is_empty());
            assert_eq!(g.objects_in_zone(EX).len(), 1);
            if c.id != 11841 {
                let x = g.objects_in_zone(EX)[0];
                assert!(!can(&mut g, x, A));
            }
        }
    }
}
fn combat(c: &Case) {
    let mut g = game();
    match c.id {
        11759 => {
            let s = place(&mut g, &c.def);
            g.turn.active_player = B;
            let x = g.create_object_from_definition(
                &named("steadfast-guard", "Steadfast Guard"),
                B,
                BF,
            );
            let q = attack(&mut g, x, B);
            stack(&mut g, q);
            assert!(!g.is_tapped(x));
            let q = block(&mut g, &[(s, x)]);
            stack(&mut g, q);
            resolve(&mut g, true);
            assert!(!g.is_tapped(x));
        }
        11862 => {
            place(&mut g, &c.def);
            draw_pile(&mut g, A, 4);
            for _ in 0..2 {
                let x = place(&mut g, &typed(Subtype::Human));
                let src = g.new_object_id();
                g.push_to_stack(StackEntry::ability(
                    src,
                    A,
                    vec![Effect::put_counters(PLUS, 3, Obj(x))],
                ));
                let q = pass(&mut g, true);
                stack(&mut g, q);
                assert_eq!(g.counter_count(x, PLUS), 3);
                if !g.stack.is_empty() {
                    resolve(&mut g, true);
                }
                assert!(g.stack.is_empty());
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
            }
        }
        11871 | 11873 => {
            let leader = named("isamaru-hound-of-konda", "Isamaru, Hound of Konda");
            let s = place(&mut g, &leader);
            g.set_as_commander(s, A);
            if c.id == 11871 {
                place(&mut g, &c.def);
                remove(&mut g, s);
                let x = find(&g, GY, "Isamaru, Hound of Konda");
                let y = g.move_object_by_effect(x, Zone::Command).unwrap();
                mana(&mut g, "2w");
                let a = ironsmith::decision::compute_commander_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==y))
                    .unwrap();
                perform(&mut g, a, 0, false, &[]);
                resolve(&mut g, true);
            } else {
                let x = put(&mut g, &body("discarded"), HAND);
                remove(&mut g, x);
                let y = find(&g, GY, "discarded");
                g.move_object_by_effect(y, EX).unwrap();
                place(&mut g, &c.def);
            }
            g.refresh_continuous_state().unwrap();
            let q = step(&mut g, Phase::Ending, Some(Step::End));
            stack(&mut g, q);
            resolve(&mut g, true);
            assert_eq!(tokens(&g).len(), 2);
            assert!(tokens(&g).iter().all(|&v| g.is_tapped(v)));
        }
        11901 => {
            let x = place(&mut g, &c.def);
            draw_pile(&mut g, A, 2);
            let q = attack(&mut g, x, A);
            stack(&mut g, q);
            assert!(g.object_exerted_this_turn(x));
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g, true);
            assert_eq!(g.turn.step, Some(Step::DeclareAttackers));
            assert!(ready(&mut g, x).is_none());
        }
        _ => unreachable!(),
    }
}
fn flags(c: &Case) {
    let mut g = game();
    match c.id {
        12068 => {
            let x = place(&mut g, &body("host"));
            let s = place(&mut g, &c.def);
            attach(&mut g, s, x);
            sba(&mut g);
            assert!(g.battlefield.contains(&s));
            g.set_current_controller(x, B).unwrap();
            sba(&mut g);
            find(&g, GY, &c.name);
        }
        12069 => {
            g.create_object_from_definition(&c.def, B, BF);
            let x = place(&mut g, &body("ordinary"));
            spell(
                &mut g,
                &named("flametongue-kavu", "Flametongue Kavu"),
                A,
                vec![],
            );
            let q = pass(&mut g, true);
            aim(&mut g, q, x);
            resolve(&mut g, true);
            assert_eq!(g.damage_on(x), 4);
        }
        12070 => {
            for p in [A, B] {
                let mut g = game();
                let a = place(&mut g, &c.def);
                let b = g.create_object_from_definition(&c.def, B, BF);
                let x = if p == A { a } else { b };
                let s = place(&mut g, &named("seal-of-strength", "Seal of Strength"));
                let act = ready(&mut g, s).unwrap();
                let before = g.current_power(x).unwrap();
                perform(&mut g, act, 0, false, &[O(x)]);
                resolve(&mut g, true);
                assert_eq!(g.current_power(x), Some(before + 3));
            }
        }
        12071 => {
            let b = g.create_object_from_definition(&c.def, B, BF);
            let x = place(&mut g, &body("ordinary"));
            let y = spell(&mut g, &bolter(), A, vec![O(b)]);
            spell(&mut g, &named("redirect", "Redirect"), A, vec![O(y)]);
            resolve_stack_entry_with(
                &mut g,
                &mut Plan {
                    id: Some(x),
                    ..Default::default()
                },
            )
            .unwrap()
            .expect_complete();
            assert_eq!(g.stack[0].targets, vec![O(x)]);
            resolve(&mut g, true);
            assert_eq!(g.damage_on(x), 3);
        }
        12121..=12123 => {
            let x = place(&mut g, &body("host"));
            if c.id == 12121 {
                g.tap(x);
            }
            cast_subject(&mut g, c, &[O(x)]);
            resolve(&mut g, true);
            drain(&mut g);
            resolve(&mut g, true);
            let s = find(&g, BF, &c.name);
            let p = CounterType::Pupa;
            assert!(g.is_tapped(x));
            assert_eq!(g.counter_count(s, p.clone()), 3);
            if c.id == 12122 {
                apply(&mut g, Effect::untap(Obj(x)));
                assert!(!g.is_tapped(x));
            }
            if c.id == 12123 {
                let q = step(&mut g, Phase::Beginning, Some(Step::Upkeep));
                stack(&mut g, q);
                resolve(&mut g, true);
                let y = place(&mut g, &body("new host"));
                attach(&mut g, s, y);
                assert_eq!(g.counter_count(s, p), 2);
            }
        }
        _ => unreachable!(),
    }
}
fn settle(g: &mut GameState) {
    drain(g);
    for _ in 0..4 {
        if g.stack.is_empty() {
            break;
        }
        resolve(g, true);
        drain(g);
    }
    assert!(g.stack.is_empty());
}
fn queen(c: &Case) {
    for early in [false, true] {
        let mut g = game();
        let s = place(&mut g, &c.def);
        g.remove_summoning_sickness(s);
        let x = put(&mut g, &body("revived"), GY);
        mana(&mut g, "2b");
        let a = ready(&mut g, s).unwrap();
        perform(&mut g, a, 0, false, &[O(x)]);
        assert!(g.is_tapped(s));
        if c.id == 12184 {
            if early {
                remove(&mut g, s);
            } else {
                g.untap(s);
            }
        }
        settle(&mut g);
        let v = find(&g, BF, "revived");
        match c.id {
            12182 => {
                if early {
                    let x = g.move_object_by_effect(v, EX).unwrap();
                    g.move_object_by_effect(x, BF).unwrap();
                }
                apply(&mut g, Effect::untap(Obj(s)));
            }
            12183 => {
                g.phase_out(v);
                if early {
                    remove(&mut g, s);
                    settle(&mut g);
                }
                g.phase_in(v);
                if !early {
                    apply(&mut g, Effect::untap(Obj(s)));
                }
            }
            12184 => {
                if !early {
                    g.tap(s);
                    apply(&mut g, Effect::untap(Obj(s)));
                }
            }
            _ => unreachable!(),
        }
        settle(&mut g);
        find(&g, if early { BF } else { EX }, "revived");
    }
}
fn escalate(c: &Case) {
    let mut g = game();
    match c.id {
        12263 => {
            place(&mut g, &named("jet-medallion", "Jet Medallion"));
            put(&mut g, &land(), HAND);
            mana(&mut g, "b");
            let x = place(&mut g, &body("victim"));
            modes(&mut g, c, &[1, 2], &[O(x), P(B)], 0);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            assert!(g.player(A).unwrap().hand.is_empty());
            resolve(&mut g, true);
            assert_eq!(g.current_power(x), Some(0));
            assert_eq!(g.player(B).unwrap().life, 18);
        }
        12278 => {
            place(&mut g, &named("pearl-medallion", "Pearl Medallion"));
            let x = place(&mut g, &body("helper"));
            let y = creature(&mut g, "big", 5, 5);
            mana(&mut g, "ww");
            modes(&mut g, c, &[0, 2], &[O(y), P(A)], 0);
            assert!(g.is_tapped(x) || g.is_tapped(y));
            resolve(&mut g, true);
            find(&g, GY, "big");
            assert_eq!(g.counter_count(x, PLUS), 1);
        }
        12282 => {
            let x = place(&mut g, &body("return"));
            spell(
                &mut g,
                &named("banishing-light", "Banishing Light"),
                B,
                vec![],
            );
            resolve(&mut g, true);
            let q = pending(&mut g);
            aim(&mut g, q, x);
            resolve(&mut g, true);
            find(&g, EX, "return");
            let s = find(&g, BF, "Banishing Light");
            place(&mut g, &body("helper"));
            fund(&mut g, A, &c.def);
            modes(&mut g, c, &[1, 2], &[O(s), P(A)], 0);
            resolve(&mut g, true);
            let y = find(&g, BF, "return");
            assert_eq!(g.counter_count(y, PLUS), 1);
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "activate" => activations(c),
        "circle" => circle(c),
        "city" => city(c),
        "spells" | "unsupported:infinite-un-game" => spells(c),
        "entry" => entry(c),
        "shared:hide" => hide(c),
        "combat" => combat(c),
        "flags" => flags(c),
        "queen" => queen(c),
        "escalate" => escalate(c),
        _ => unreachable!(),
    }
}
