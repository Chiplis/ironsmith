//! Last Juniper section. Inspect payment, trigger and zone outcomes on the named cards.
use super::*;
use Target::{Object as O, Player as P};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo,
    CardType::*,
    CombatState, DecisionMaker, Effect, ManaCost, StackEntry, StaticAbility, Step, Subtype, Target,
    TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, TargetsContext},
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes as reqs,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
        validate_stack_entry_targets,
    },
    resolution::ResolutionProgram as Program,
};
const BF: Zone = Zone::Battlefield;
const GY: Zone = Zone::Graveyard;
const ST: Zone = Zone::Stack;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn body(n: i32) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Creature])
        .mana_cost(ManaCost::from_generic(1))
        .power_toughness(PowerToughness::fixed(n, n))
}
fn unit(g: &mut GameState, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(&body(2).build(), p, BF)
}
fn refresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap();
    g.update_cant_effects();
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let s = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(s, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    refresh(g);
}
fn hide(g: &mut GameState, id: ObjectId) {
    change(g, id, Modification::AddAbility(StaticAbility::shroud()));
}
fn invalid(g: &GameState) -> bool {
    validate_stack_entry_targets(g, g.stack.last().unwrap())
        .unwrap()
        .2
}
fn program(g: &GameState, s: ObjectId, i: usize) -> (StackEntry, Program) {
    let o = g.object(s).unwrap();
    if o.zone == ST {
        return (
            StackEntry::new(s, A),
            o.spell_effect.as_deref().unwrap().clone(),
        );
    }
    let mut choices = o
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(j, a)| match &a.kind {
            AbilityKind::Triggered(t) => Some((j, t.effects.clone())),
            AbilityKind::Activated(t) => Some((j, t.effects.clone())),
            _ => None,
        });
    let (j, p) = if i == usize::MAX {
        choices.last()
    } else {
        choices.nth(i)
    }
    .expect("ability");
    (
        StackEntry::ability(s, A, p.clone())
            .with_source_info(o.stable_id, o.name.to_string())
            .with_ability_index(j),
        p,
    )
}
fn announce(g: &mut GameState, s: ObjectId, i: usize, ts: Vec<Target>) {
    refresh(g);
    let (mut e, p) = program(g, s, i);
    let r = reqs(g, &p, A, Some(s), None);
    for t in &ts {
        assert!(
            r.iter().any(|q| q.legal_targets.contains(t)),
            "missing legal target {t:?}"
        );
    }
    e.target_assignments = build_target_assignments(&r, &ts, 0).unwrap();
    e.targets = ts;
    g.push_to_stack(e);
    assert!(!invalid(g), "legal initially");
}
use ironsmith::{
    LegalAction, compute_legal_actions,
    decisions::context::{NumberContext, SelectObjectsContext},
    game_loop::execute_combat_damage_step,
};
struct Choice {
    ts: Vec<Target>,
    yes: bool,
    x: u32,
}
impl DecisionMaker for Choice {
    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
        self.ts.clone()
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.yes && c.can_accept
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        self.x.clamp(c.min, c.max)
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|o| o.legal)
            .take(if self.yes {
                c.max.unwrap_or(c.candidates.len())
            } else {
                c.min
            })
            .map(|o| o.id)
            .collect()
    }
}
fn pop_as(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(
        g,
        &mut Choice {
            ts: vec![],
            yes,
            x: 4,
        },
    )
    .unwrap()
    .expect_complete();
    refresh(g);
}
fn pop(g: &mut GameState) {
    pop_as(g, true)
}
fn pending(g: &mut GameState, id: ObjectId) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == id);
    q
}
fn damage(g: &mut GameState, s: ObjectId, attacker: ObjectId) {
    let mut t = CombatState::default();
    t.attackers.push(AttackerInfo {
        creature: attacker,
        target: AttackTarget::Player(B),
    });
    execute_combat_damage_step(g, &t, false);
    let mut q = pending(g, s);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut Choice {
            ts: vec![],
            yes: true,
            x: 0,
        },
    )
    .unwrap();
    assert_eq!(g.stack.len(), 1);
}
fn stock(g: &mut GameState, p: PlayerId, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&body(1).build(), p, Zone::Library);
    }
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
use super::myriad::{act, fund};
use ironsmith::{
    AttackTarget as At, AttackerDeclaration, ChooseSpec, ObjectKind, Supertype,
    decision::BlockerDeclaration,
    game_loop::{
        apply_attacker_declarations_with_dm, apply_blocker_declarations,
        generate_and_queue_step_triggers,
    },
};
fn ready(g: &mut GameState) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    for x in g.battlefield.clone() {
        g.remove_summoning_sickness(x);
    }
    refresh(g);
}
fn put(g: &mut GameState, c: &Case) -> ObjectId {
    let s = g.create_object_from_definition(&c.def, A, BF);
    refresh(g);
    s
}
fn named(route: &str, n: &str) -> CardDefinition {
    subject(&json!({"route":route,"faces":[n]})).remove(0)
}
fn step(g: &mut GameState, p: PlayerId, step: Step) -> TriggerQueue {
    g.turn.active_player = p;
    g.turn.phase = if step == Step::End {
        Phase::Ending
    } else {
        Phase::Beginning
    };
    g.turn.step = Some(step);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue, s: ObjectId, n: usize, ts: Vec<Target>) {
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut Choice {
            ts,
            yes: true,
            x: 2,
        },
    )
    .unwrap();
}
fn offer(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
}
fn activations(g: &GameState, id: ObjectId) -> Vec<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id))
        .collect()
}
fn effect(g: &mut GameState, id: ObjectId, p: PlayerId, e: Effect) {
    g.push_to_stack(StackEntry::ability(id, p, vec![e]));
    pop(g);
}
use Zone::{Hand as H, Library as L};
use ironsmith::{
    Ability, ColorSet, continuous::PtSublayer, decisions::context::SelectOptionsContext,
    events::SpellCastEvent, object::AttachmentTarget, triggers::TriggerEvent,
};
const C: PlayerId = PlayerId(2);
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ObjectKind::Token)
        .collect()
}
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn = game().turn;
    g
}
fn move_to(g: &mut GameState, x: ObjectId, z: Zone) -> ObjectId {
    g.move_object_by_effect(x, z).unwrap()
}
fn arrive(g: &mut GameState, c: &Case) -> ObjectId {
    let x = g.create_object_from_definition(&c.def, A, H);
    move_to(g, x, BF)
}
fn trigger(g: &mut GameState, s: ObjectId, ts: Vec<Target>) {
    let q = pending(g, s);
    stack(g, q, s, 1, ts)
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
    )
}
fn cast(g: &mut GameState, x: ObjectId) {
    let a = offer(g, x).unwrap();
    act(g, A, a, &mut First).unwrap()
}
fn phase(g: &mut GameState, p: Phase, t: Step) -> TriggerQueue {
    g.turn.phase = p;
    g.turn.step = Some(t);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    q
}
fn all(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn hit(g: &mut GameState, s: ObjectId, x: ObjectId) {
    effect(g, s, A, Effect::deal_damage(1, Obj(x)))
}
fn typ(t: CardType) -> CardDefinition {
    body(1).card_types(vec![t]).build()
}
use ChooseSpec::SpecificObject as Obj;
use ironsmith::ManaSymbol;
fn pref(ts: Vec<Target>) -> Choice {
    Choice {
        yes: true,
        x: 1,
        ts,
    }
}
fn caster(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    let x = g.create_object_from_definition(d, p, ST);
    g.push_to_stack(StackEntry::new(x, p));
    let ev = TriggerEvent::new(
        SpellCastEvent::from_completed_cast(x, p, H, g),
        Default::default(),
    );
    g.queue_trigger_event(ev.provenance(), ev);
    x
}
fn sub(g: &mut GameState, p: PlayerId, t: Subtype) -> ObjectId {
    g.create_object_from_definition(&body(2).subtypes(vec![t]).build(), p, BF)
}
fn attach(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    refresh(g)
}
fn single(g: &mut GameState, s: ObjectId, i: usize, ts: Vec<Target>) {
    announce(g, s, i, ts);
    pop(g)
}
fn sba(g: &mut GameState) {
    for _ in 0..6 {
        if !ironsmith::rules::state_based::apply_state_based_actions_with(g, &mut First).unwrap() {
            return;
        }
    }
    panic!("unstable state")
}
fn front(g: &mut GameState, c: &Case) -> ObjectId {
    g.create_object_from_definition(&c.def, A, ST)
}
fn finish(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    refresh(g)
}
fn key(g: &GameState, x: ObjectId) -> ironsmith::ids::StableId {
    g.object(x).unwrap().stable_id
}
fn returned(g: &GameState, k: ironsmith::ids::StableId) -> ObjectId {
    g.find_object_by_stable_id(k).unwrap()
}
fn endstep(g: &mut GameState) {
    let mut q = phase(g, Phase::Ending, Step::End);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap()
}
use ironsmith::decisions::context::{TextInputContext, ViewCardsContext};
const MINUS: CounterType = CounterType::MinusOneMinusOne;
fn real(n: &str) -> CardDefinition {
    named(
        &n.to_lowercase()
            .replace(',', "")
            .replace("'", "-")
            .replace(' ', "-"),
        n,
    )
}
fn land(g: &mut GameState, n: &str, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(&real(n), p, BF)
}
fn activate(g: &mut GameState, x: ObjectId, i: usize, ts: Vec<Target>) {
    let a = activations(g, x).remove(i);
    act(g, A, a, &mut pref(ts)).unwrap()
}
fn enter_step(g: &mut GameState, s: ObjectId, p: PlayerId, n: usize) {
    let q = step(g, p, Step::Upkeep);
    stack(g, q, s, n, vec![])
}
fn attack_one(g: &mut GameState, s: ObjectId, ts: Vec<Target>) {
    let q = attack(g, &[(s, At::Player(B))]);
    stack(g, q, s, 1, ts)
}
fn state(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::check_and_apply_sbas_with(g, &mut q, &mut First).unwrap();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    refresh(g)
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn early(c: &Case) {
    let mut g = game();
    match c.id {
        38481..=38483 => {
            let s = put(&mut g, c);
            let w = land(&mut g, "Chandra, Flamecaller", A);
            g.add_counters(w, CounterType::Loyalty, 5).unwrap();
            let t = g.create_object_from_definition(&body(6).build(), B, BF);
            damage(&mut g, s, s);
            struct Chandra;
            impl DecisionMaker for Chandra {
                fn decide_options(
                    &mut self,
                    g: &GameState,
                    c: &SelectOptionsContext,
                ) -> Vec<usize> {
                    if let Some(v) = c.options.iter().find(|v| v.description == "Chandra") {
                        assert!(!c.options.iter().any(|o| o.legal && o.description == "Elf"));
                        return vec![v.index];
                    }
                    First.decide_options(g, c)
                }
                fn decide_text(&mut self, _: &GameState, _: &TextInputContext) -> String {
                    "Chandra".into()
                }
            }
            resolve_stack_entry_with(&mut g, &mut Chandra)
                .unwrap()
                .expect_complete();
            activate(&mut g, w, 2, vec![]);
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack[0].x_value, Some(1));
            let id = g.stack[0].target_id();
            if c.id == 38482 {
                effect(&mut g, t, B, Effect::counter(Obj(id)))
            }
            pop(&mut g);
            assert_eq!(g.stack.last().unwrap().x_value, Some(1));
            pop(&mut g);
            assert_eq!(g.damage_on(t), 1);
            if c.id != 38482 {
                pop(&mut g);
                assert_eq!(g.damage_on(t), 2)
            } else {
                assert!(g.stack.is_empty())
            }
        }
        38495 => {
            let s = put(&mut g, c);
            let t = unit(&mut g, B);
            attack(&mut g, &[(s, At::Player(B))]);
            block(&mut g, &[(t, s)]);
            change(
                &mut g,
                s,
                Modification::SetPowerToughness {
                    power: 0.into(),
                    toughness: 4.into(),
                    sublayer: PtSublayer::Setting,
                },
            );
            fund(&mut g, "b");
            activate(&mut g, s, 0, vec![O(t)]);
            pop(&mut g);
            assert_eq!(g.calculated_power(s), Some(0));
            assert_eq!(g.calculated_toughness(t), Some(2))
        }
        38512 => {
            let d = body(2).color_indicator(ColorSet::BLACK).build();
            let a = g.create_object_from_definition(&d, A, BF);
            let b = g.create_object_from_definition(&d, A, BF);
            let x = unit(&mut g, B);
            stock(&mut g, A, 2);
            // Make both discards real choices. Otherwise a single card is auto-discarded.
            g.create_object_from_definition(&body(1).build(), A, H);
            fund(&mut g, "2");
            let s = g.create_object_from_definition(&c.def, A, H);
            let action = offer(&g, s).unwrap();
            act(&mut g, A, action, &mut pref(vec![O(x)])).unwrap();
            assert!(g.is_tapped(a) && g.is_tapped(b));
            struct Flow(Vec<usize>);
            impl DecisionMaker for Flow {
                fn decide_objects(
                    &mut self,
                    g: &GameState,
                    c: &SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    if c.candidates
                        .iter()
                        .any(|v| g.players[0].hand.contains(&v.id))
                    {
                        self.0.push(g.players[0].hand.len())
                    }
                    First.decide_objects(g, c)
                }
            }
            let mut dm = Flow(vec![]);
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            assert_eq!(dm.0, [2, 2]);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            assert_eq!(g.counter_count(a, PLUS), 1);
            assert_eq!(g.counter_count(b, PLUS), 1)
        }
        38520 => {
            let x = unit(&mut g, B);
            let s = g.create_object_from_definition(&c.def, A, H);
            fund(&mut g, "2b");
            assert!(offer(&g, s).is_none());
            let t = unit(&mut g, A);
            let a = offer(&g, s).unwrap();
            act(&mut g, A, a, &mut pref(vec![O(x)])).unwrap();
            assert_eq!(g.counter_count(t, MINUS), 1);
            pop(&mut g);
            assert!(!g.battlefield.contains(&x))
        }
        38529 => {
            let id = g.create_object_from_definition(&c.def, A, H);
            let s = g
                .move_object_with_etb_processing(id, BF)
                .unwrap()
                .original
                .into_result()
                .unwrap()
                .new_id;
            let x = land(&mut g, "Island", A);
            let y = land(&mut g, "Island", A);
            assert!(g.is_tapped(s));
            effect(&mut g, x, A, Effect::untap(Obj(s)));
            assert!(!g.is_tapped(s));
            assert!(g.battlefield.contains(&x) && g.battlefield.contains(&y));
            assert!(pending(&mut g, s).entries.is_empty())
        }
        38539 => {
            let t = unit(&mut g, B);
            let k = key(&g, t);
            let s = arrive(&mut g, c);
            trigger(&mut g, s, vec![O(t)]);
            pop(&mut g);
            assert_eq!(g.exile.len(), 1);
            // Resolve a real destruction effect including the end-of-duration checks.
            let v = g.new_object_id();
            effect(&mut g, v, A, Effect::destroy(Obj(s)));
            assert!(!g.battlefield.contains(&s));
            assert!(g.battlefield.contains(&returned(&g, k)));
            all(&mut g);
            assert!(g.stack.is_empty())
        }
        38544 => {
            let s = put(&mut g, c);
            fund(&mut g, "rrr");
            move_to(&mut g, s, GY);
            all(&mut g);
            assert_eq!(g.stack.len(), 1);
            assert!(g.stack[0].targets.is_empty());
            finish(&mut g);
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut pref(vec![P(B)])).unwrap();
            assert_eq!(g.stack[0].targets, [P(B)]);
            pop(&mut g);
            assert_eq!(life(&g, B), 17)
        }
        38560 | 38562 => {
            let s = put(&mut g, c);
            let x = caster(&mut g, A, &real("Stormblood Berserker"));
            let k = key(&g, x);
            fund(&mut g, "3");
            trigger(&mut g, s, vec![P(B)]);
            finish(&mut g);
            assert_eq!(life(&g, B), 19);
            assert_eq!(g.players[0].mana_pool.total(), 2);
            pop(&mut g);
            assert_eq!(g.counter_count(returned(&g, k), PLUS), 2)
        }
        38585 => {
            put(&mut g, c);
            put(&mut g, c);
            let _ = step(&mut g, A, Step::Upkeep);
            state(&mut g);
            assert_eq!(g.battlefield.len(), 1);
            assert_eq!(g.players[0].graveyard.len(), 1)
        }
        38617 => {
            let s = put(&mut g, c);
            let x = g.create_object_from_definition(&real("Giant Growth"), A, L);
            let k = key(&g, x);
            attack_one(&mut g, s, vec![]);
            pop(&mut g);
            assert_eq!(g.turn.step, Some(Step::DeclareAttackers));
            fund(&mut g, "g");
            let a = offer(&g, returned(&g, k)).unwrap();
            act(&mut g, A, a, &mut pref(vec![O(s)])).unwrap();
            let n = g.calculated_power(s).unwrap();
            pop(&mut g);
            assert_eq!(g.calculated_power(s), Some(n + 3))
        }
        38618 => {
            let x = put(&mut g, c);
            let y = put(&mut g, c);
            stock(&mut g, A, 2);
            for _ in 0..7 {
                g.create_object_from_definition(&typ(Land), A, H);
            }
            activate(&mut g, x, 0, vec![]);
            activate(&mut g, y, 0, vec![]);
            assert_eq!(g.stack.len(), 2);
            pop(&mut g);
            pop(&mut g);
            assert_eq!(g.players[0].hand.len(), 9)
        }
        38619 | 38620 | 38625 => {
            let s = put(&mut g, c);
            let n = if c.id == 38619 { 2 } else { 1 };
            for _ in 0..n {
                g.create_object_from_definition(&body(1).build(), A, H);
            }
            if c.id == 38625 {
                g.create_object_from_definition(&real("Forest"), A, H);
            }
            struct Leng(usize, Vec<String>);
            impl DecisionMaker for Leng {
                fn decide_options(
                    &mut self,
                    g: &GameState,
                    c: &SelectOptionsContext,
                ) -> Vec<usize> {
                    if let Some(o) = c
                        .options
                        .iter()
                        .find(|v| v.description.to_lowercase().contains("library"))
                    {
                        assert_eq!(c.player, A);
                        for view in &c.ui_hints.hidden_card_views {
                            assert_eq!(view.visibility, ironsmith::decisions::context::DecisionHiddenCardVisibility::PrivateToDecisionPlayer);
                            assert!(view.object_ids.iter().all(|id| g.players[0].hand.contains(id)));
                            self.0 += view.object_ids.len();
                        }
                        self.1.push(c.description.clone());
                        if self.1.len() == 1 {
                            return vec![o.index];
                        }
                        if let Some(t) = c
                            .options
                            .iter()
                            .find(|v| v.description.to_lowercase().contains("graveyard"))
                        {
                            return vec![t.index];
                        }
                    }
                    First.decide_options(g, c)
                }
                fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                    self.0 += c
                        .ui_hints
                        .hidden_card_views
                        .iter()
                        .map(|h| h.object_ids.len())
                        .sum::<usize>();
                    self.1.push(format!(
                        "{} {:?} {:?}",
                        c.description, c.ui_hints.context_text, c.source_name
                    ));
                    self.1.len() == 1 && c.can_accept
                }
                fn view_cards(
                    &mut self,
                    _: &GameState,
                    p: PlayerId,
                    ids: &[ObjectId],
                    _: &ViewCardsContext,
                ) {
                    assert_eq!(p, A);
                    self.0 += ids.len()
                }
            }
            let mut dm = Leng(0, vec![]);
            g.push_to_stack(StackEntry::ability(
                s,
                B,
                vec![Effect::discard_player(
                    n,
                    ironsmith::PlayerFilter::Specific(A),
                    c.id == 38625,
                )],
            ));
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            assert_eq!(g.players[0].library.len(), 1);
            assert_eq!(g.players[0].graveyard.len(), (n - 1) as usize);
            let y = g.players[0].library[0];
            assert!(!g.is_publicly_revealed_hidden_card(y));
            if c.id == 38625 {
                assert!(
                    dm.0 > 0
                        || dm
                            .1
                            .iter()
                            .any(|v| v.contains(g.object(y).unwrap().name.as_str())),
                    "{:?}",
                    dm.1
                )
            }
        }
        38637 => {
            let s = put(&mut g, c);
            stock(&mut g, B, 6);
            sub(&mut g, A, Subtype::Zombie);
            sub(&mut g, B, Subtype::Zombie);
            single(&mut g, s, 0, vec![]);
            fund(&mut g, "uubb");
            let drain = activations(&g, s).into_iter().find(|a| {
                matches!(a, LegalAction::ActivateAbility { ability_index: 1, .. })
            }).expect("Zombie drain ability");
            act(&mut g, A, drain, &mut pref(vec![P(B)])).unwrap();
            pop(&mut g);
            assert_eq!(life(&g, B), 17);
            assert_eq!(g.players[1].graveyard.len(), 3)
        }
        38651 => {
            let s = g.create_object_from_definition(&c.def, B, BF);
            change(&mut g, s, Modification::ChangeController(A));
            stock(&mut g, A, 20);
            for _ in 0..2 {
                g.player_mut(A).unwrap().life = 0;
                state(&mut g);
                assert!(g.battlefield.contains(&s));
                assert_eq!(life(&g, A), 20);
                assert_eq!(g.players[0].hand.len(), 7)
            }
        }
        38666 => {
            let s = put(&mut g, c);
            let t = unit(&mut g, B);
            change(
                &mut g,
                t,
                Modification::AddAbility(StaticAbility::lifelink()),
            );
            effect(&mut g, t, B, Effect::deal_damage(2, Obj(s)));
            assert_eq!(life(&g, B), 20);
            assert_eq!(g.counter_count(s, MINUS), 2);
            assert_eq!(g.damage_on(s), 0)
        }
        38667 => {
            let s = put(&mut g, c);
            activate(&mut g, s, 0, vec![]);
            let t = g.stack.last().unwrap().target_id();
            effect(&mut g, s, B, Effect::counter(Obj(t)));
            assert!(g.stack.is_empty());
            assert_eq!(life(&g, A), 15);
            assert!(activations(&g, s).is_empty())
        }
        38671 | 38672 => {
            for pip in [
                ManaSymbol::White,
                ManaSymbol::Blue,
                ManaSymbol::Black,
                ManaSymbol::Green,
                ManaSymbol::Red,
                ManaSymbol::Colorless,
                ManaSymbol::Snow,
            ] {
                let mut g = game();
                let x = g.create_object_from_definition(
                    &body(1)
                        .mana_cost(ManaCost::from_symbols(vec![pip.clone()]))
                        .build(),
                    B,
                    L,
                );
                let k = key(&g, x);
                stock(&mut g, A, 1);
                let s = front(&mut g, c);
                single(&mut g, s, 0, vec![]);
                fund(&mut g, "w");
                assert_eq!(
                    offer(&g, returned(&g, k)).is_some(),
                    pip != ManaSymbol::Snow,
                    "{pip:?}"
                )
            }
        }
        38673 | 38674 => {
            let x = g.create_object_from_definition(&body(3).build(), A, BF);
            g.add_counters(x, PLUS, 3).unwrap();
            let s = g.create_object_from_definition(&c.def, A, H);
            fund(&mut g, "bgu");
            assert!(offer(&g, s).is_none());
            let y = move_to(&mut g, x, GY);
            assert!(offer(&g, s).is_none());
            let z = g.create_object_from_definition(&body(7).build(), B, BF);
            let a = offer(&g, s).unwrap();
            act(&mut g, A, a, &mut pref(vec![O(y), O(z)])).unwrap();
            pop(&mut g);
            assert_eq!(g.damage_on(z), 3);
            assert_eq!(g.players[0].hand.len(), 1)
        }
        38676 => {
            let s = put(&mut g, c);
            fund(&mut g, "2");
            g.player_mut(B).unwrap().mana_pool.add(ManaSymbol::Blue, 1);
            move_to(&mut g, s, GY);
            all(&mut g);
            struct Pay(Vec<PlayerId>);
            impl DecisionMaker for Pay {
                fn decide_number(&mut self, g: &GameState, c: &NumberContext) -> u32 {
                    assert!(tokens(g).is_empty());
                    self.0.push(c.player);
                    if c.player == A { 2 } else { 1 }
                }
                fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                    c.can_accept
                }
                fn decide_options(
                    &mut self,
                    g: &GameState,
                    c: &SelectOptionsContext,
                ) -> Vec<usize> {
                    First.decide_options(g, c)
                }
            }
            let mut dm = Pay(vec![]);
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            assert_eq!(dm.0, [A, B]);
            assert_eq!(tokens(&g).len(), 3)
        }
        38679 | 38680 => {
            let s = put(&mut g, c);
            let x = land(&mut g, "Forest", A);
            let y = land(&mut g, "Forest", A);
            let mut co = CombatState::default();
            co.attackers.push(AttackerInfo {
                creature: s,
                target: At::Player(B),
            });
            execute_combat_damage_step(&mut g, &co, false);
            trigger(&mut g, s, vec![O(x)]);
            pop(&mut g);
            move_to(&mut g, s, GY);
            refresh(&mut g);
            assert_eq!(g.calculated_power(x), Some(8));
            let k = CounterType::Awakening;
            g.remove_counters(x, k, 1, None, None).unwrap();
            g.add_counters(y, k, 1).unwrap();
            refresh(&mut g);
            assert!(!g.current_is_creature(x) && !g.current_is_creature(y))
        }
        38693 => {
            land(&mut g, "Sphere of Resistance", A);
            let s = g.create_object_from_definition(&c.def, A, Zone::Command);
            g.set_as_commander(s, A);
            g.record_commander_cast_from_command_zone_by(s, A);
            let menu = |g: &GameState| {
                ironsmith::decision::compute_commander_actions(g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==s))
            };
            fund(&mut g, "2wwb");
            assert!(menu(&g).is_none());
            fund(&mut g, "1");
            let a = menu(&g).unwrap();
            act(&mut g, A, a, &mut First).unwrap();
            assert_eq!(life(&g, A), 18);
            assert_eq!(g.players[0].mana_pool.total(), 0)
        }
        38697 => {
            let s = put(&mut g, c);
            let x = unit(&mut g, A);
            g.add_counters(s, PLUS, 1).unwrap();
            g.add_counters(x, CounterType::Flying, 1).unwrap();
            g.add_counters(x, CounterType::Vigilance, 1).unwrap();
            stock(&mut g, A, 1);
            fund(&mut g, "1");
            let a = activations(&g, s).remove(0);
            act(&mut g, A, a, &mut First).unwrap();
            assert_eq!(
                g.counter_count(x, CounterType::Flying)
                    + g.counter_count(x, CounterType::Vigilance)
                    + g.counter_count(s, PLUS),
                0
            );
            pop(&mut g);
            assert_eq!(g.players[0].hand.len(), 1)
        }
        _ => unreachable!(),
    }
}
fn combat(g: &mut GameState, s: ObjectId, first: bool, ts: Vec<Target>) {
    let mut co = CombatState::default();
    co.attackers.push(AttackerInfo {
        creature: s,
        target: At::Player(B),
    });
    execute_combat_damage_step(g, &co, first);
    trigger(g, s, ts)
}
fn middle(c: &Case) {
    let mut g = game();
    match c.id {
        38733 => {
            let s = put(&mut g, c);
            let t = unit(&mut g, B);
            single(&mut g, s, 0, vec![O(t)]);
            assert_eq!(g.counter_count(t, CounterType::Matrix), 1);
            assert!(activations(&g, t).is_empty());
            g.turn.priority_player = Some(B);
            let a = compute_legal_actions(&g, B)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==t))
                .unwrap();
            act(&mut g, B, a, &mut First).unwrap();
            pop(&mut g);
            assert_eq!(g.counter_count(t, CounterType::Matrix), 0);
            effect(&mut g, s, A, Effect::destroy(Obj(t)));
            assert!(g.battlefield.contains(&t));
            assert!(g.is_tapped(t))
        }
        38735 => {
            let x = sub(&mut g, A, Subtype::Saproling);
            let y = land(&mut g, "Forest", A);
            put(&mut g, c);
            for id in [x, y] {
                assert!(g.current_has_subtype(id, Subtype::Forest));
                g.remove_summoning_sickness(id);
                let a = compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(
                        |a| matches!(a,LegalAction::ActivateManaAbility{source,..} if *source==id),
                    )
                    .unwrap();
                act(&mut g, A, a, &mut First).unwrap();
            }
            assert_eq!(g.players[0].mana_pool.green, 2)
        }
        38753 | 38781 | 38782 => {
            let mut g = three();
            let s = put(&mut g, c);
            for p in [A, B, C, B] {
                let x = land(&mut g, if c.id == 38753 { "Mountain" } else { "Forest" }, p);
                effect(&mut g, x, p, Effect::tap(Obj(x)));
                let q = pending(&mut g, s);
                stack(&mut g, q, s, usize::from(p != A), vec![]);
                if p != A {
                    pop(&mut g)
                }
            }
            assert_eq!(life(&g, A), 23)
        }
        38765 => {
            let s = put(&mut g, c);
            stock(&mut g, A, 3);
            fund(&mut g, "ggg");
            caster(&mut g, A, &body(1).build());
            trigger(&mut g, s, vec![]);
            finish(&mut g);
            assert_eq!(g.players[0].mana_pool.green, 2);
            assert_eq!(g.players[0].hand.len(), 1)
        }
        38780 => {
            let x = g.create_object_from_definition(&body(4).build(), A, BF);
            stock(&mut g, A, 10);
            fund(&mut g, "7gg");
            let s = g.create_object_from_definition(&c.def, A, H);
            cast(&mut g, s);
            move_to(&mut g, x, GY);
            g.create_object_from_definition(&body(7).build(), A, BF);
            pop(&mut g);
            assert_eq!(g.players[0].hand.len(), 4)
        }
        38811 => {
            let x = g.create_object_from_definition(&body(8).build(), B, BF);
            let s = front(&mut g, c);
            announce(&mut g, s, 0, vec![O(x)]);
            let t = land(&mut g, "Bonesplitter", B);
            attach(&mut g, t, x);
            finish(&mut g);
            assert_eq!(g.damage_on(x), 6);
            assert!(!g.battlefield.contains(&t))
        }
        38887 | 38888 | 38899 => {
            let s = put(&mut g, c);
            let cycling = c.id == 38899;
            if cycling {
                let x = g.create_object_from_definition(&real("Forgotten Cave"), A, H);
                stock(&mut g, A, 1);
                fund(&mut g, "r");
                activate(&mut g, x, 0, vec![P(B)])
            } else {
                caster(&mut g, B, &body(1).color_indicator(ColorSet::RED).build());
                trigger(&mut g, s, vec![P(B)])
            }
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack.last().unwrap().targets, [P(B)]);
            assert_eq!(life(&g, B), 20);
            fund(&mut g, "r");
            finish(&mut g);
            assert_eq!(life(&g, B), if cycling { 18 } else { 19 });
            assert_eq!(g.players[0].mana_pool.total(), 0);
            assert_eq!(g.stack.len(), 1)
        }
        38894 => {
            let x = unit(&mut g, A);
            let s = arrive(&mut g, c);
            all(&mut g);
            finish(&mut g);
            assert!(g.object_has_ability(x, &StaticAbility::haste()));
            attack(&mut g, &[(x, At::Player(B))]);
            move_to(&mut g, s, GY);
            refresh(&mut g);
            assert!(!g.object_has_ability(x, &StaticAbility::haste()));
            assert_eq!(
                ironsmith::combat_state::get_attack_target(g.combat.as_ref().unwrap(), x),
                Some(&At::Player(B))
            )
        }
        38900 => {
            let s = put(&mut g, c);
            let x = unit(&mut g, A);
            g.tap(x);
            g.player_mut(A).unwrap().energy_counters = 6;
            attack_one(&mut g, s, vec![]);
            assert!(g.is_tapped(s));
            finish(&mut g);
            assert_eq!(g.players[0].energy_counters, 0);
            assert!(!g.is_tapped(s) && !g.is_tapped(x))
        }
        38911 => {
            for leaving in [false, true] {
                let mut g = game();
                let s = put(&mut g, c);
                let k = key(&g, s);
                endstep(&mut g);
                if leaving {
                    move_to(&mut g, s, GY);
                }
                pop(&mut g);
                assert_eq!(
                    g.object(returned(&g, k)).unwrap().zone,
                    if leaving { GY } else { L }
                )
            }
        }
        38917 => {
            for n in [6, 7] {
                let mut g = game();
                for _ in 0..n {
                    g.create_object_from_definition(&typ(Land), A, GY);
                }
                let s = front(&mut g, c);
                single(&mut g, s, 0, vec![P(B)]);
                assert_eq!(life(&g, B), if n == 6 { 16 } else { 14 })
            }
        }
        38925..=38927 => {
            let s = put(&mut g, c);
            combat(&mut g, s, true, vec![]);
            pop(&mut g);
            let x = g.create_object_from_definition(
                &body(4)
                    .with_ability(Ability::static_ability(StaticAbility::trample()))
                    .build(),
                A,
                BF,
            );
            let y = unit(&mut g, B);
            let old = life(&g, B);
            if c.id == 38926 {
                attack(&mut g, &[(x, At::Player(B))]);
                block(&mut g, &[(y, x)]);
                let co = g.combat.clone().unwrap();
                execute_combat_damage_step(&mut g, &co, false);
                assert_eq!(g.damage_on(y), 4);
                assert_eq!(life(&g, B), old - 4)
            } else if c.id == 38927 {
                let a = life(&g, A);
                effect(
                    &mut g,
                    x,
                    A,
                    Effect::deal_damage(2, ChooseSpec::SpecificPlayer(B)),
                );
                assert_eq!(life(&g, B), old - 4);
                assert_eq!(life(&g, A), a)
            } else {
                struct Pick(usize);
                impl DecisionMaker for Pick {
                    fn decide_options(
                        &mut self,
                        g: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        let v = c.options.iter().filter(|o| o.legal).collect::<Vec<_>>();
                        if v.len() == 2 {
                            assert_eq!(c.player, B);
                            return vec![v[self.0].index];
                        }
                        First.decide_options(g, c)
                    }
                }
                effect(
                    &mut g,
                    y,
                    B,
                    Effect::prevent_damage(1, ChooseSpec::SpecificPlayer(B), Until::EndOfTurn),
                );
                let mut ds = vec![];
                for i in 0..2 {
                    let mut h = g.clone();
                    h.push_to_stack(StackEntry::ability(
                        x,
                        A,
                        vec![Effect::deal_damage(2, ChooseSpec::SpecificPlayer(B))],
                    ));
                    resolve_stack_entry_with(&mut h, &mut Pick(i))
                        .unwrap()
                        .expect_complete();
                    ds.push(old - life(&h, B))
                }
                ds.sort();
                assert_eq!(ds, [2, 3])
            }
        }
        38928 => {
            let s = put(&mut g, c);
            stock(&mut g, A, 1);
            damage(&mut g, s, s);
            pop(&mut g);
            let x = g.exile[0];
            fund(&mut g, "1");
            assert!(offer(&g, x).is_some());
            change(&mut g, s, Modification::ChangeController(B));
            assert!(offer(&g, x).is_none());
            change(&mut g, s, Modification::ChangeController(A));
            assert_eq!(g.current_controller(s), Some(A));
            assert!(offer(&g, x).is_none())
        }
        38939 => {
            let s = put(&mut g, c);
            let x = land(&mut g, "Swamp", B);
            let y = land(&mut g, "Mountain", B);
            let z = g.create_object_from_definition(&real("Raging Goblin"), B, BF);
            g.create_object_from_definition(&real("Raging Goblin"), B, BF);
            // "That player" is determined by the damage event, so inspect the live trigger.
            struct Inspect(ObjectId, ObjectId, ObjectId, bool);
            impl DecisionMaker for Inspect {
                fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
                    let ts = &c.requirements[0].legal_targets;
                    assert!(!ts.contains(&O(self.0)) && !ts.contains(&O(self.1)));
                    assert!(ts.contains(&O(self.2)));
                    self.3 = true;
                    vec![O(self.2)]
                }
            }
            let mut co = CombatState::default();
            co.attackers.push(AttackerInfo {
                creature: s,
                target: At::Player(B),
            });
            let events = execute_combat_damage_step(&mut g, &co, true);
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::queue_combat_damage_triggers(&mut g, &events, &mut q);
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            let mut dm = Inspect(x, y, z, false);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
            assert!(dm.3);
            pop(&mut g);
            assert_eq!(g.exile.len(), 1)
        }
        38955 => {
            let s = put(&mut g, c);
            let x = g.create_object_from_definition(&real("Basking Rootwalla"), A, GY);
            fund(&mut g, "6gg");
            let a = activations(&g, s).pop().unwrap();
            act(&mut g, A, a, &mut pref(vec![O(x)])).unwrap();
            pop(&mut g);
            assert!(g.object_has_ability(s, &StaticAbility::flying()));
            assert_eq!(activations(&g, s).len(), 2);
            activate(&mut g, s, 0, vec![]);
            pop(&mut g);
            assert_eq!(activations(&g, s).len(), 1);
            activate(&mut g, s, 0, vec![O(x)]);
            pop(&mut g);
            assert_eq!(activations(&g, s).len(), 2)
        }
        38959 | 38962 => {
            let l = put(&mut g, c);
            // A printed two-color spell with a legal target and explicit self-exile.
            let d = real("Treasured Find");
            let t = g.create_object_from_definition(&body(1).build(), A, GY);
            let s = g.create_object_from_definition(&d, A, H);
            let k = key(&g, s);
            fund(&mut g, "bg");
            cast(&mut g, s);
            assert!(g.stack.len() >= 2);
            for _ in 0..4 {
                if g.stack.len() > 1 {
                    pop(&mut g)
                }
            }
            let spell = g.stack[0].object_id;
            if c.id == 38959 {
                effect(&mut g, l, B, Effect::counter(Obj(spell)))
            } else {
                pop(&mut g)
            }
            let x = returned(&g, k);
            assert_eq!(
                g.object(x).unwrap().zone,
                if c.id == 38959 { GY } else { Zone::Exile }
            );
            assert!(!g.is_plotted_by(x, A));
            assert_eq!(g.player(A).unwrap().graveyard.contains(&t), c.id == 38959);
            assert_eq!(g.player(A).unwrap().hand.len(), usize::from(c.id == 38962))
        }
        38965 => {
            let s = put(&mut g, c);
            for t in [Artifact, Enchantment, Land] {
                g.create_object_from_definition(
                    &body(1).card_types(vec![Creature, t]).build(),
                    B,
                    GY,
                );
            }
            g.create_object_from_definition(&typ(Land), B, GY);
            single(&mut g, s, 2, vec![]);
            assert_eq!(g.players[1].graveyard.len(), 1);
            assert_eq!(g.battlefield.len(), 4);
            for &x in &g.battlefield {
                assert_eq!(g.current_controller(x), Some(A))
            }
        }
        38966 => {
            let s = put(&mut g, c);
            let x = land(&mut g, "Swamp", A);
            single(&mut g, s, 2, vec![]);
            let mana: Vec<_> = compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .filter(|a| matches!(a,LegalAction::ActivateManaAbility{source,..} if *source==x))
                .collect();
            assert!(mana.len() >= 2);
            let mut ns = vec![];
            for a in mana {
                let mut h = g.clone();
                act(&mut h, A, a, &mut First).unwrap();
                ns.push(h.players[0].mana_pool.black)
            }
            assert!(ns.contains(&1) && ns.contains(&4))
        }
        38967 => {
            let s = put(&mut g, c);
            let t = g.create_object_from_definition(&body(6).build(), A, BF);
            announce(&mut g, s, 1, vec![O(t)]);
            assert!(g.stack[0].chosen_modes.is_none());
            for _ in 0..3 {
                land(&mut g, "Swamp", A);
            }
            finish(&mut g);
            assert_eq!((g.calculated_power(t).unwrap() - 6).abs(), 3)
        }
        38972 => {
            let s = put(&mut g, c);
            let x = unit(&mut g, B);
            let y = land(&mut g, "Pacifism", B);
            attach(&mut g, y, x);
            announce(&mut g, s, 2, vec![P(B)]);
            struct Split(ObjectId, bool);
            impl DecisionMaker for Split {
                fn decide_partition(
                    &mut self,
                    _: &GameState,
                    c: &ironsmith::decisions::context::PartitionContext,
                ) -> Vec<ObjectId> {
                    assert_eq!(c.player, A);
                    assert_eq!(c.cards.len(), 2);
                    self.1 = true;
                    vec![self.0]
                }
                fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                    assert_eq!(c.player, B);
                    true
                }
            }
            let mut split = Split(y, false);
            resolve_stack_entry_with(&mut g, &mut split)
                .unwrap()
                .expect_complete();
            assert!(split.1, "no partition choice offered");
            assert_eq!(
                usize::from(g.battlefield.contains(&x)) + usize::from(g.battlefield.contains(&y)),
                1
            )
        }
        38973 => {
            let s = put(&mut g, c);
            activate(&mut g, s, 0, vec![]);
            pop(&mut g);
            assert!(g.players.iter().all(|p| p.hand.is_empty()));
            assert!(g.counter_count(s, CounterType::Loyalty) > 0)
        }
        _ => unreachable!(),
    }
}
fn lily(c: &Case) {
    let mut g = game();
    match c.id {
        38979 => {
            put(&mut g, c);
            let t = unit(&mut g, B);
            move_to(&mut g, t, GY);
            fund(&mut g, "3bbb");
            endstep(&mut g);
            finish(&mut g);
            assert_eq!(tokens(&g).len(), 1);
            assert_eq!(g.players[0].mana_pool.total(), 4)
        }
        38982 => {
            let s = put(&mut g, c);
            damage(&mut g, s, s);
            pop(&mut g);
            assert!(g.players[1].hand.is_empty());
            let x = tokens(&g)[0];
            assert!(g.is_tapped(x) && g.current_has_subtype(x, Subtype::Zombie))
        }
        38985 => {
            put(&mut g, c);
            let t = unit(&mut g, A);
            move_to(&mut g, t, GY);
            let x = land(&mut g, "Liliana Vess", A);
            endstep(&mut g);
            assert!(g.stack[0].targets.is_empty());
            let y = land(&mut g, "Liliana of the Veil", A);
            let k = CounterType::Loyalty;
            let n = g.counter_count(y, k);
            let m = g.counter_count(x, k);
            struct Pick(ObjectId);
            impl DecisionMaker for Pick {
                fn decide_objects(
                    &mut self,
                    _: &GameState,
                    c: &SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    assert!(c.candidates.iter().any(|t| t.legal && t.id == self.0));
                    vec![self.0]
                }
                fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                    c.can_accept
                }
            }
            resolve_stack_entry_with(&mut g, &mut Pick(y))
                .unwrap()
                .expect_complete();
            assert_eq!(g.counter_count(y, k), n + 1);
            assert_eq!(g.counter_count(x, k), m)
        }
        38987 => {
            stock(&mut g, A, 4);
            g.create_object_from_definition(
                &body(1).color_indicator(ColorSet::BLACK).build(),
                A,
                L,
            );
            let s = front(&mut g, c);
            single(&mut g, s, 0, vec![P(B)]);
            assert!(g.players[1].graveyard.is_empty());
            assert_eq!(g.players[0].hand.len(), 1);
            assert_eq!(g.players[0].library.len(), 4)
        }
        38989 => {
            let w = land(&mut g, "Liliana Vess", A);
            g.add_counters(w, CounterType::Loyalty, 4).unwrap();
            let s = put(&mut g, c);
            attach(&mut g, s, w);
            let t = unit(&mut g, B);
            effect(&mut g, t, B, Effect::deal_damage(1, Obj(w)));
            trigger(&mut g, s, vec![]);
            pop(&mut g);
            assert!(!g.battlefield.contains(&t))
        }
        38991 | 38992 => {
            for n in [0, 1, 2] {
                let mut g = game();
                unit(&mut g, B);
                for _ in 0..2 {
                    g.create_object_from_definition(&typ(Land), B, H);
                }
                let s = front(&mut g, c);
                announce(&mut g, s, 0, vec![]);
                for &name in ["Liliana Vess", "Liliana of the Veil"].iter().take(n) {
                    land(&mut g, name, A);
                }
                pop(&mut g);
                assert_eq!(g.players[1].hand.len(), if n == 0 { 2 } else { 1 });
                assert_eq!(g.players[1].graveyard.len(), if n == 0 { 1 } else { 2 })
            }
        }
        38996 => {
            let s = put(&mut g, c);
            let x = g.create_object_from_definition(
                &body(2)
                    .subtypes(vec![Subtype::Zombie, Subtype::Jackal])
                    .build(),
                A,
                BF,
            );
            let t = sub(&mut g, B, Subtype::Jackal);
            single(&mut g, s, 2, vec![]);
            assert!(g.battlefield.contains(&x));
            assert!(!g.battlefield.contains(&t))
        }
        38997 | 39001 | 39002 => {
            let mut g = three();
            let s = put(&mut g, c);
            let mut prefer = vec![];
            for p in [B, C] {
                for t in [Creature, Artifact, Land, Enchantment, Planeswalker] {
                    g.create_object_from_definition(&body(1).card_types(vec![t]).build(), p, BF);
                    g.create_object_from_definition(
                        &body(1)
                            .card_types(vec![t])
                            .supertypes(vec![Supertype::Snow])
                            .build(),
                        p,
                        BF,
                    );
                }
                if c.id == 39002 {
                    prefer.push(g.create_object_from_definition(
                        &body(1).card_types(vec![Creature, Enchantment]).build(),
                        p,
                        BF,
                    ))
                }
            }
            struct Keep(Vec<PlayerId>, Vec<ObjectId>);
            impl DecisionMaker for Keep {
                fn decide_objects(
                    &mut self,
                    g: &GameState,
                    c: &SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    assert!(g.players[1].graveyard.is_empty() && g.players[2].graveyard.is_empty());
                    self.0.push(c.player);
                    if let Some(t) = c
                        .candidates
                        .iter()
                        .find(|o| o.legal && self.1.contains(&o.id))
                    {
                        return vec![t.id];
                    }
                    First.decide_objects(g, c)
                }
            }
            announce(&mut g, s, 3, vec![]);
            let mut dm = Keep(vec![], prefer);
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            dm.0.dedup();
            assert_eq!(dm.0, [B, C]);
            for t in dm.1 {
                assert!(g.battlefield.contains(&t))
            }
            for p in [B, C] {
                assert_eq!(
                    g.battlefield
                        .iter()
                        .filter(|&&x| g.current_controller(x) == Some(p))
                        .count(),
                    if c.id == 39002 { 4 } else { 5 }
                )
            }
        }
        39007 | 39010 | 39013 => {
            for d in &c.faces {
                g.register_linked_face_definition(d)
            }
            let x = g.create_object_from_definition(&c.def, A, H);
            let k = key(&g, x);
            assert_eq!(
                ironsmith::UnifiedObjectSnapshot::from_object_id(&g, x)
                    .unwrap()
                    .mana_value(),
                3
            );
            let s = move_to(&mut g, x, BF);
            let t = unit(&mut g, A);
            let y = unit(&mut g, A);
            move_to(&mut g, t, GY);
            move_to(&mut g, y, GY);
            let q = pending(&mut g, s);
            stack(&mut g, q, s, 2, vec![]);
            pop(&mut g);
            pop(&mut g);
            assert_eq!(tokens(&g).len(), 1);
            let z = returned(&g, k);
            assert!(g.current_has_card_type(z, Planeswalker));
            assert_eq!(
                ironsmith::UnifiedObjectSnapshot::from_object_id(&g, z)
                    .unwrap()
                    .mana_value(),
                3
            );
            assert_eq!(g.current_colors(z), Some(ColorSet::BLACK));
            if c.id == 39010 {
                let i = move_to(&mut g, z, GY);
                assert_eq!(
                    ironsmith::UnifiedObjectSnapshot::from_object_id(&g, i)
                        .unwrap()
                        .mana_value(),
                    3
                )
            }
        }
        39022 => {
            let s = put(&mut g, c);
            single(&mut g, s, 2, vec![]);
            let x = g.create_object_from_definition(&body(1).build(), A, GY);
            let k = key(&g, x);
            let mut q = phase(&mut g, Phase::Combat, Step::BeginCombat);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut pref(vec![O(x)])).unwrap();
            pop(&mut g);
            let z = returned(&g, k);
            assert!(g.object_has_ability(z, &StaticAbility::haste()));
            g.next_turn();
            g.next_turn();
            refresh(&mut g);
            assert!(g.object_has_ability(z, &StaticAbility::haste()))
        }
        39027 => {
            let s = put(&mut g, c);
            single(&mut g, s, 2, vec![]);
            endstep(&mut g);
            pop(&mut g);
            assert_eq!(tokens(&g).len(), 2);
            for t in tokens(&g) {
                assert!(g.current_has_subtype(t, Subtype::Zombie))
            }
        }
        39030 => {
            let s = put(&mut g, c);
            let d = body(1)
                .with_trigger(
                    ironsmith::triggers::Trigger::this_dies(),
                    vec![Effect::gain_life(1)],
                )
                .build();
            let x = g.create_object_from_definition(&d, A, BF);
            let y = g.create_object_from_definition(&d, A, BF);
            single(&mut g, s, 2, vec![O(x), O(y)]);
            assert_eq!(g.battlefield.len(), 3);
            assert_eq!(life(&g, A), 20);
            all(&mut g);
            assert_eq!(g.stack.len(), 2);
            pop(&mut g);
            pop(&mut g);
            assert_eq!(life(&g, A), 22)
        }
        39035 => {
            let s = put(&mut g, c);
            fund(&mut g, "u");
            assert!(activations(&g, s).is_empty());
            let x = g.create_object_from_definition(
                &body(1).subtypes(vec![Subtype::Frog]).build(),
                A,
                H,
            );
            let y = move_to(&mut g, x, BF);
            move_to(&mut g, y, GY);
            assert!(!activations(&g, s).is_empty())
        }
        39039 => {
            stock(&mut g, A, 5);
            let s = front(&mut g, c);
            announce(&mut g, s, 0, vec![]);
            struct Vault(usize, Vec<Vec<ObjectId>>);
            impl DecisionMaker for Vault {
                fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                    self.0 += 1;
                    assert!(self.0 < 8);
                    self.0 <= 2 && c.can_accept
                }
                fn view_cards(
                    &mut self,
                    _: &GameState,
                    _: PlayerId,
                    ids: &[ObjectId],
                    _: &ViewCardsContext,
                ) {
                    let mut v = ids.to_vec();
                    v.sort();
                    self.1.push(v)
                }
            }
            let mut dm = Vault(0, vec![]);
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            assert_eq!(life(&g, A), 18);
            assert_eq!(dm.1.len(), 3);
            assert!(dm.1.windows(2).all(|v| v[0] == v[1]));
            assert_eq!(g.players[0].library.len(), 5)
        }
        _ => unreachable!(),
    }
}
fn late(c: &Case) {
    let mut g = game();
    match c.id {
        39046 | 39047 => {
            let n = if c.id == 39046 { 3 } else { 6 };
            for p in [A, B] {
                for _ in 0..n {
                    land(&mut g, "Forest", p);
                }
            }
            let s = arrive(&mut g, c);
            trigger(&mut g, s, vec![]);
            land(&mut g, "Island", B);
            struct Keep(Vec<PlayerId>);
            impl DecisionMaker for Keep {
                fn decide_objects(
                    &mut self,
                    g: &GameState,
                    c: &SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    self.0.push(c.player);
                    First.decide_objects(g, c)
                }
            }
            let mut dm = Keep(vec![]);
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            if n == 6 {
                dm.0.dedup();
                assert_eq!(dm.0, [A, B])
            }
            assert_eq!(g.players[0].graveyard.len(), if n == 6 { 1 } else { 0 });
            assert_eq!(g.players[1].graveyard.len(), if n == 6 { 2 } else { 0 });
        }
        39075 => {
            let s = put(&mut g, c);
            let mut xs = vec![];
            for t in [Creature, Artifact, Enchantment, Land] {
                for _ in 0..2 {
                    let x = g.create_object_from_definition(&typ(t), B, BF);
                    hide(&mut g, x);
                    xs.push(x)
                }
            }
            announce(&mut g, s, 1, vec![P(B)]);
            assert_eq!(g.stack[0].targets, [P(B)]);
            struct Back(Vec<usize>);
            impl DecisionMaker for Back {
                fn decide_objects(
                    &mut self,
                    g: &GameState,
                    c: &SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    assert_eq!(c.player, B);
                    self.0.push(g.players[1].hand.len());
                    First.decide_objects(g, c)
                }
            }
            let mut dm = Back(vec![]);
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            assert_eq!(dm.0, [0, 1, 2, 3]);
            assert_eq!(g.players[1].hand.len(), 4);
            for pair in xs.chunks(2) {
                assert_eq!(pair.iter().filter(|x| g.battlefield.contains(x)).count(), 1)
            }
        }
        39097 | 39102 => {
            let s = put(&mut g, c);
            for t in [
                Subtype::Warrior,
                Subtype::Rogue,
                Subtype::Wizard,
                Subtype::Cleric,
            ] {
                sub(&mut g, A, t);
            }
            let x = land(
                &mut g,
                if c.id == 39102 {
                    "Llanowar Elves"
                } else {
                    "Bonesplitter"
                },
                B,
            );
            let q = phase(&mut g, Phase::Combat, Step::BeginCombat);
            stack(&mut g, q, s, 1, vec![O(x)]);
            pop(&mut g);
            assert!(!g.can_activate_abilities_of(x));
            g.remove_summoning_sickness(x);
            if c.id == 39102 {
                g.turn.priority_player = Some(B);
                assert!(
                    !compute_legal_actions(&g, B).unwrap().iter().any(
                        |a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==x)
                    ),
                    "mana activated ability still offered"
                );
                assert!(
                    ironsmith::special_actions::perform_activate_mana_ability(
                        &mut g, B, x, 0, &mut First
                    )
                    .is_err()
                )
            } else {
                g.player_mut(B)
                    .unwrap()
                    .mana_pool
                    .add(ManaSymbol::Colorless, 2);
                g.turn.active_player = B;
                g.turn.priority_player = Some(B);
                g.turn.phase = Phase::FirstMain;
                g.turn.step = None;
                unit(&mut g, B);
                assert!(
                    !compute_legal_actions(&g, B)
                        .unwrap()
                        .iter()
                        .any(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
                )
            }
        }
        39127 => {
            let x = unit(&mut g, A);
            let s = g.create_object_from_definition(&c.def, A, H);
            fund(&mut g, "5gg");
            assert!(offer(&g, s).is_none());
            g.add_counters(x, PLUS, 1).unwrap();
            cast(&mut g, s);
            assert_eq!(g.stack[0].targets, [O(x)]);
            pop(&mut g);
            assert_eq!(g.calculated_power(x), Some(6))
        }
        39133 => {
            for n in [0, 5] {
                let mut g = game();
                let t = g.create_object_from_definition(&body(8).build(), B, BF);
                let s = g.create_object_from_definition(&c.def, A, H);
                fund(&mut g, "4rr");
                let a = offer(&g, s).unwrap();
                act(
                    &mut g,
                    A,
                    a,
                    &mut Choice {
                        ts: vec![O(t)],
                        yes: true,
                        x: n,
                    },
                )
                .unwrap();
                pop(&mut g);
                assert_eq!(g.damage_on(t), n);
                assert_eq!(life(&g, B), 15 + n as i32)
            }
        }
        39135 => {
            let s = put(&mut g, c);
            for t in [Artifact, Creature, Land, Enchantment, Planeswalker, Battle] {
                let x = g.create_object_from_definition(&typ(t), B, BF);
                single(&mut g, s, 0, vec![O(x)]);
                assert!(g.current_has_card_type(x, Artifact) && g.current_has_card_type(x, t))
            }
        }
        39180 | 39181 => {
            let s = put(&mut g, c);
            let d = body(3)
                .with_ability(Ability::static_ability(StaticAbility::vigilance()))
                .build();
            let x = if c.id == 39180 {
                g.create_token_object_from_definition(&d, A, BF)
            } else {
                g.create_object_from_definition(&d, A, BF)
            };
            g.tap(x);
            g.add_counters(x, PLUS, 4).unwrap();
            change(&mut g, x, Modification::AddAbility(StaticAbility::flying()));
            single(&mut g, s, usize::MAX, vec![O(x)]);
            let y = tokens(&g).into_iter().find(|i| *i != x).unwrap();
            assert!(!g.is_tapped(y));
            assert_eq!(g.counter_count(y, PLUS), 1);
            assert_eq!(g.calculated_power(y), Some(4));
            assert!(g.object_has_ability(y, &StaticAbility::vigilance()));
            assert!(!g.object_has_ability(y, &StaticAbility::flying()))
        }
        39221 | 39222 => {
            let x = g.create_object_from_definition(&typ(Artifact), B, BF);
            let s = front(&mut g, c);
            let k = key(&g, s);
            single(&mut g, s, 0, vec![O(x)]);
            let y = returned(&g, k);
            effect(&mut g, x, A, Effect::lose_life(2));
            assert!(pending(&mut g, y).entries.is_empty());
            effect(
                &mut g,
                x,
                B,
                Effect::deal_damage(2, ChooseSpec::SpecificPlayer(A)),
            );
            trigger(&mut g, y, vec![]);
            assert_eq!(g.stack[0].controller, A);
            pop(&mut g);
            assert_eq!(g.counter_count(y, CounterType::Vitality), 2);
            enter_step(&mut g, y, A, 1);
            pop(&mut g);
            assert_eq!(life(&g, A), 17);
            assert_eq!(life(&g, B), 20)
        }
        39258 => {
            let s = put(&mut g, c);
            let x = g.create_object_from_definition(&real("Wrath of God"), A, ST);
            let k = key(&g, x);
            g.push_to_stack(StackEntry::new(x, A));
            pop(&mut g);
            assert!(!g.battlefield.contains(&s));
            let y = returned(&g, k);
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut pref(vec![O(y)])).unwrap();
            assert_eq!(g.stack[0].targets, [O(y)]);
            pop(&mut g);
            assert!(g.players[0].hand.contains(&returned(&g, k)))
        }
        39286 => {
            let s = put(&mut g, c);
            let x = unit(&mut g, A);
            let y = unit(&mut g, B);
            let a = key(&g, x);
            let b = key(&g, y);
            single(&mut g, s, 0, vec![O(x)]);
            let z = move_to(&mut g, s, H);
            let t = move_to(&mut g, z, BF);
            single(&mut g, t, 0, vec![O(y)]);
            assert_eq!(g.exile.len(), 2);
            single(&mut g, t, 1, vec![]);
            assert!(g.exile.is_empty());
            assert_eq!(g.current_controller(returned(&g, a)), Some(A));
            assert_eq!(g.current_controller(returned(&g, b)), Some(B))
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.id {
        ..=38697 => early(c),
        ..=38973 => middle(c),
        ..=39039 => lily(c),
        _ => late(c),
    }
}
