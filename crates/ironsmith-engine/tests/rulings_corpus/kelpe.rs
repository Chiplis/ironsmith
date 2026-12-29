//! Alphabetical card-specific cases. Preserve identity across zone changes
//! and resolve the printed abilities on the actual card under test.
use super::myriad::{act, fund};
use super::*;
use Target::{Object as O, Player as P};
use Zone::{Battlefield as F, Exile as X, Graveyard as G, Hand as H, Library as L, Stack as S};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    ChooseSpec, CombatState, DecisionMaker, Effect, LegalAction, ManaCost, ObjectFilter,
    StackEntry, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, NumberContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
        ViewCardsContext,
    },
    game_loop::{
        apply_attacker_declarations_with_dm, generate_and_queue_step_triggers,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    ids::StableId,
};
use ironsmith::{StaticAbility, decision::BlockerDeclaration};
const C: PlayerId = PlayerId(2);
const PLUS: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct D {
    yes: bool,
    last: bool,
    distribution: Option<(PlayerId, ObjectId)>,
    ordered: Vec<ObjectId>,
    x: u32,
    prefer: Option<ObjectId>,
    targets: Vec<Target>,
    seen: Vec<ObjectId>,
    choices: Vec<PlayerId>,
    objects: Vec<(PlayerId, usize)>,
    stages: Vec<(PlayerId, Zone, CardType, String)>,
    target_menus: Vec<(PlayerId, Vec<Target>)>,
    draws_at_choice: Vec<usize>,
    attack_targets: bool,
}
impl DecisionMaker for D {
    fn decide_distribute(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::DistributeContext,
    ) -> Vec<(Target, u32)> {
        let (p, o) = self.distribution.unwrap();
        assert_eq!(c.player, p);
        self.choices.push(c.player);
        vec![(O(o), c.total)]
    }
    fn decide_order(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::OrderContext,
    ) -> Vec<ObjectId> {
        self.ordered = c.items.iter().rev().map(|i| i.0).collect();
        self.ordered.clone()
    }
    fn decide_partition(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::PartitionContext,
    ) -> Vec<ObjectId> {
        self.choices.push(c.player);
        c.cards.iter().take(1).map(|v| v.0).collect()
    }
    fn decide_colors(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::ColorsContext,
    ) -> Vec<ironsmith::Color> {
        self.draws_at_choice.push(g.players[0].hand.len());
        First.decide_colors(g, c)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.yes && c.can_accept
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        self.x.clamp(c.min, c.max)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        for r in &c.requirements {
            self.target_menus.push((c.player, r.legal_targets.clone()));
        }
        if self.attack_targets {
            return c
                .requirements
                .iter()
                .filter_map(|r| {
                    self.targets
                        .iter()
                        .copied()
                        .find(|t| r.legal_targets.contains(t))
                })
                .collect();
        }
        if self.targets.is_empty() {
            First.decide_targets(g, c)
        } else {
            self.targets.clone()
        }
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.objects.push((c.player, g.stack.len()));
        if let Some(x) = c
            .candidates
            .iter()
            .find(|o| o.legal)
            .and_then(|o| g.object(o.id))
        {
            if let Some(t) = x.zone_card_types().first() {
                self.stages
                    .push((c.player, x.zone, *t, c.description.clone()))
            }
        }
        let mut ids: Vec<_> = c
            .candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .collect();
        ids.sort_by_key(|i| Some(*i) != self.prefer);
        ids.truncate(if self.yes {
            c.max.unwrap_or(ids.len())
        } else {
            c.min
        });
        ids
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if c.description == "Choose a Miracle reveal" {
            return vec![1];
        }
        if let Some(t) = self.prefer
            && let Some(o) = c.options.iter().find(|o| o.legal && o.object_id == Some(t))
        {
            return vec![o.index];
        }
        self.choices.push(c.player);
        self.draws_at_choice.push(g.players[0].hand.len());
        if self.yes
            && let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.description == "Confirm payment")
        {
            return vec![o.index];
        }
        if self.last {
            return vec![c.options.iter().rev().find(|o| o.legal).unwrap().index];
        }
        First.decide_options(g, c)
    }
    fn view_cards(&mut self, _: &GameState, _: PlayerId, ids: &[ObjectId], _: &ViewCardsContext) {
        self.seen.extend(ids);
    }
}
fn yes() -> D {
    D {
        yes: true,
        ..Default::default()
    }
}
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.turn_number = 2;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g
}
fn body(types: Vec<CardType>) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Sample")
        .mana_cost(ManaCost::from_generic(1))
        .card_types(types)
        .power_toughness(PowerToughness::fixed(2, 3))
}
fn make(g: &mut GameState, p: PlayerId, z: Zone, t: CardType) -> ObjectId {
    g.create_object_from_definition(&body(vec![t]).build(), p, z)
}
fn stock(g: &mut GameState, p: PlayerId, z: Zone, n: usize) {
    for _ in 0..n {
        make(g, p, z, Instant);
    }
}
fn fixture(name: &str, route: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn key(g: &GameState, i: ObjectId) -> StableId {
    g.object(i).unwrap().stable_id
}
fn now(g: &GameState, id: StableId) -> ObjectId {
    g.find_object_by_stable_id(id).unwrap()
}
fn zone(g: &GameState, id: StableId) -> Zone {
    g.object(now(g, id)).unwrap().zone
}
fn enter(g: &mut GameState, c: &Case) -> ObjectId {
    let i = g.create_object_from_definition(&c.def, A, F);
    g.refresh_continuous_state().unwrap();
    i
}
fn change(g: &mut GameState, i: ObjectId, m: Modification) {
    let s = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(s, A, EffectTarget::Specific(i), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn resolve(g: &mut GameState, dm: &mut D) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn done(g: &mut GameState) {
    resolve(g, &mut yes())
}
fn play(g: &mut GameState, i: ObjectId, e: Effect) {
    g.push_to_stack(StackEntry::ability(i, A, vec![e]));
    done(g)
}
fn move_to(g: &mut GameState, i: ObjectId, z: Zone) -> ObjectId {
    let k = key(g, i);
    let s = g.new_object_id();
    play(
        g,
        s,
        Effect::move_to_zone(ChooseSpec::SpecificObject(i), z, false),
    );
    now(g, k)
}
fn spell(g: &mut GameState, c: &Case, ts: Vec<Target>) -> ObjectId {
    let i = g.create_object_from_definition(&c.def, A, S);
    g.push_to_stack(StackEntry::new(i, A).with_targets(ts));
    i
}
fn drain(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn queued(g: &mut GameState) {
    let q = drain(g);
    stack(g, q)
}
fn step(g: &mut GameState, s: Step) {
    g.turn.phase = match s {
        Step::Upkeep => Phase::Beginning,
        Step::End => Phase::Ending,
        _ => Phase::Combat,
    };
    g.turn.step = Some(s);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    stack(g, q)
}
fn attack(g: &mut GameState, id: ObjectId, p: PlayerId, t: PlayerId) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.turn.active_player = p;
    g.turn.priority_player = Some(p);
    g.remove_summoning_sickness(id);
    g.refresh_continuous_state().unwrap();
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    apply_attacker_declarations_with_dm(
        g,
        &mut combat,
        &mut q,
        &[AttackerDeclaration {
            creature: id,
            target: AttackTarget::Player(t),
        }],
        &mut First,
    )
    .unwrap();
    g.combat = Some(combat);
    stack(g, q);
}
fn actions(g: &GameState) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g, A).unwrap()
}
fn casts(g: &GameState, id: ObjectId) -> Vec<LegalAction> {
    actions(g)
        .into_iter()
        .filter(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        .collect()
}
fn acts(g: &GameState, id: ObjectId) -> Vec<LegalAction> {
    actions(g)
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id))
        .collect()
}

fn cast_as(g: &mut GameState, p: PlayerId, d: &CardDefinition, dm: &mut D) -> ObjectId {
    let i = g.create_object_from_definition(d, p, H);
    let k = key(g, i);
    g.turn.priority_player = Some(p);
    let a = ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==i))
        .expect("castable");
    act(g, p, a, dm).unwrap();
    now(g, k)
}

use ironsmith::object::AttachmentTarget;
fn attach(g: &mut GameState, s: ObjectId, t: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(t)));
    g.refresh_continuous_state().unwrap()
}
fn sba(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    ironsmith::check_and_apply_sbas(g, &mut q).unwrap();
    stack(g, q);
    queued(g)
}
fn typed(g: &mut GameState, sub: Subtype) -> ObjectId {
    g.create_object_from_definition(&body(vec![Creature]).subtypes(vec![sub]).build(), A, F)
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&i| g.object(i).unwrap().kind == ironsmith::ObjectKind::Token)
        .collect()
}
fn arrive(g: &mut GameState, c: &Case, ts: Vec<Target>) -> ObjectId {
    let s = spell(g, c, vec![]);
    let k = key(g, s);
    done(g);
    let mut q = drain(g);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut D {
            targets: ts,
            ..yes()
        },
    )
    .unwrap();
    now(g, k)
}

fn real(g: &mut GameState, n: &str, p: PlayerId, z: Zone) -> ObjectId {
    let path = n.to_lowercase().replace(",", "").replace([' ', '\''], "-");
    g.create_object_from_definition(&fixture(n, &path), p, z)
}
fn blocks(g: &mut GameState, p: PlayerId, ds: &[BlockerDeclaration]) {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut co = g.combat.take().unwrap();
    let mut q = TriggerQueue::new();
    ironsmith::apply_blocker_declarations(g, &mut co, &mut q, ds, p).unwrap();
    g.combat = Some(co);
    stack(g, q);
}
fn target(g: &mut GameState, t: Vec<Target>) {
    let mut q = drain(g);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut D {
            targets: t,
            ..yes()
        },
    )
    .unwrap();
}
fn hit(g: &mut GameState, i: ObjectId, p: PlayerId) {
    use ironsmith::events::{DamageEvent, DamageTarget, EventCause};
    let ev = ironsmith::TriggerEvent::new_with_provenance(
        DamageEvent::with_cause(
            i,
            DamageTarget::Player(p),
            2,
            true,
            EventCause::combat_damage(i),
        ),
        Default::default(),
    );
    g.queue_trigger_event(Default::default(), ev);
}
fn ability(g: &mut GameState, c: &Case, i: ObjectId, n: usize, ts: Vec<Target>) {
    let (j, e) = c
        .def
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(j, a)| match &a.kind {
            AbilityKind::Activated(v) => Some((j, v.effects.clone())),
            AbilityKind::Triggered(v) => Some((j, v.effects.clone())),
            _ => None,
        })
        .nth(n)
        .unwrap();
    g.push_to_stack(
        StackEntry::ability(i, A, e)
            .with_ability_index(j)
            .with_targets(ts),
    );
}
fn many(g: &mut GameState, ids: &[ObjectId], ts: Vec<Target>) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let ds: Vec<_> = ids
        .iter()
        .map(|&i| {
            g.remove_summoning_sickness(i);
            AttackerDeclaration {
                creature: i,
                target: AttackTarget::Player(B),
            }
        })
        .collect();
    g.refresh_continuous_state().unwrap();
    let mut co = CombatState::default();
    let mut q = TriggerQueue::new();
    apply_attacker_declarations_with_dm(g, &mut co, &mut q, &ds, &mut First).unwrap();
    g.combat = Some(co);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut D {
            targets: ts,
            ..yes()
        },
    )
    .unwrap();
}
fn start(c: &Case) {
    let mut g = game();
    match c.id {
        41216 => {
            real(&mut g, "Exquisite Blood", A, F);
            g.players[1].life = 4;
            let x = enter(&mut g, c);
            attack(&mut g, x, A, B);
            blocks(&mut g, B, &[]);
            done(&mut g);
            assert_eq!(g.players[1].life, 1);
            queued(&mut g);
            done(&mut g);
            assert_eq!(g.players[0].life, 23)
        }
        41241 => {
            let fs = super::subject(
                &serde_json::json!({"route":"breaking-entering","faces":["Breaking","Entering"]}),
            );
            for f in &fs {
                g.register_linked_face_definition(f);
            }
            let s = enter(&mut g, c);
            g.create_object_from_definition(&fs[0], A, H);
            hit(&mut g, s, B);
            queued(&mut g);
            let mut outcomes = vec![];
            for guess in [false, true] {
                let mut h = g.clone();
                resolve(
                    &mut h,
                    &mut D {
                        last: guess,
                        ..yes()
                    },
                );
                outcomes.push(h.stack.len());
                if let Some(e) = h.stack.last() {
                    assert!(matches!(
                        h.object(e.object_id).unwrap().name.as_str(),
                        "Breaking" | "Entering"
                    ));
                }
            }
            // The Greater guess is correct because Breaking and Entering total eight.

            assert_eq!(outcomes, vec![0, 1]);
        }
        41254 => {
            let s = enter(&mut g, c);
            fund(&mut g, "1");
            cast_as(&mut g, A, &body(vec![Instant]).build(), &mut yes());
            queued(&mut g);
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.current_power(s), Some(1));
            let mut h = g.clone();
            resolve(&mut h, &mut D::default());
            assert_eq!(h.current_power(s), Some(1));
            done(&mut g);
            assert_eq!(g.current_power(s), Some(4));
            assert_eq!(g.current_toughness(s), Some(1));
        }
        41255 => {
            let s = enter(&mut g, c);
            fund(&mut g, "4gggg");
            for _ in 0..2 {
                let a = acts(&g, s).remove(0);
                act(&mut g, A, a, &mut First).unwrap();
                done(&mut g);
            }
            assert_eq!(tokens(&g).len(), 2);
            assert!(!g.is_tapped(s));
        }
        41259 | 41261 | 41262 => {
            let s = enter(&mut g, c);
            g.remove_summoning_sickness(s);
            let old = typed(&mut g, Subtype::Wolf);
            let t = make(&mut g, B, F, Creature);
            let a = acts(&g, s).remove(0);
            act(
                &mut g,
                A,
                a,
                &mut D {
                    targets: vec![O(t)],
                    ..yes()
                },
            )
            .unwrap();
            assert!(!g.is_tapped(old));
            assert_eq!(g.stack[0].targets, vec![O(t)]);
            g.tap(old);
            let new = typed(&mut g, Subtype::Wolf);
            if c.id == 41262 {
                typed(&mut g, Subtype::Wolf);
            }
            let mut dm = D {
                distribution: Some((B, new)),
                ..yes()
            };
            resolve(&mut g, &mut dm);
            assert!(g.is_tapped(new));
            assert_eq!(g.damage_on(old), 0);
            assert_eq!(g.damage_on(new), 2);
            assert_eq!(g.damage_on(t), if c.id == 41262 { 4 } else { 2 });
            if c.id == 41262 {
                assert!(dm.choices.contains(&B))
            }
        }
        41266 | 41267 => {
            enter(&mut g, c);
            let a = real(&mut g, "Isamaru, Hound of Konda", A, F);
            let b = real(&mut g, "Ragavan, Nimble Pilferer", A, F);
            let x = make(&mut g, A, F, Creature);
            let y = make(&mut g, A, F, Creature);
            if c.id == 41266 {
                let boar = real(&mut g, "Ilharg, the Raze-Boar", A, F);
                let rider = move_to(&mut g, b, H);
                let k = key(&g, rider);
                many(&mut g, &[boar, x], vec![]);
                assert_eq!(g.stack.len(), 1);
                done(&mut g);
                queued(&mut g);
                let returned = now(&g, k);
                assert_eq!(zone(&g, k), F);
                assert!(ironsmith::combat_state::is_attacking(
                    g.combat.as_ref().unwrap(),
                    returned
                ));
                assert!(!g.creature_attacked_this_turn(returned));
                assert!(g.stack.is_empty());
            } else {
                many(&mut g, &[a, b, x, y], vec![O(x), O(y)]);
                done(&mut g);
                for i in [x, y] {
                    assert_eq!(g.counter_count(i, PLUS), 1);
                }
                assert_eq!(g.counter_count(a, PLUS), 0);
            }
        }
        41270 => {
            let s = g.create_object_from_definition(&c.faces[1], A, F);
            assert!(acts(&g, s).is_empty());
            let t = make(&mut g, A, H, Artifact);
            let t = move_to(&mut g, t, F);
            move_to(&mut g, t, G);
            let a = acts(&g, s).remove(0);
            act(&mut g, A, a, &mut First).unwrap();
            done(&mut g);
            assert_eq!(tokens(&g).len(), 1);
        }
        41279 => {
            let i = make(&mut g, A, F, Creature);
            let e = real(&mut g, "Bonesplitter", A, F);
            attach(&mut g, e, i);
            let t = spell(&mut g, c, vec![]);
            let k = key(&g, t);
            resolve(
                &mut g,
                &mut D {
                    prefer: Some(e),
                    ..yes()
                },
            );
            let s = now(&g, k);
            assert_eq!(g.current_name(s), g.current_name(e));
            assert_eq!(g.object(s).unwrap().attached_to, None);
            assert_eq!(g.current_power(i), Some(4));
        }
        41296 | 41299 => {
            let s = enter(&mut g, c);
            stock(&mut g, A, L, 4);
            let i = make(&mut g, B, F, Creature);
            let counter = CounterType::Bounty;
            if c.id == 41296 {
                let spare = make(&mut g, B, F, Creature);
                g.add_counters(spare, counter.clone(), 1).unwrap();
                move_to(&mut g, spare, G);
                queued(&mut g);
                assert!(g.stack.is_empty());
                real(&mut g, "Doubling Season", B, F);
            }
            step(&mut g, Step::End);
            done(&mut g);
            assert_eq!(
                g.counter_count(i, counter),
                if c.id == 41296 { 2 } else { 1 }
            );
            move_to(&mut g, s, G);
            move_to(&mut g, i, G);
            queued(&mut g);
            assert_eq!(g.stack.len(), 1);
            done(&mut g);
            assert_eq!(g.players[0].hand.len(), 1);
            assert_eq!(g.players[0].life, 22)
        }
        41300 => {
            for ty in [Instant, Creature] {
                let mut g = game();
                let s = enter(&mut g, c);
                let i = make(&mut g, A, L, ty);
                let k = key(&g, i);
                move_to(&mut g, s, G);
                queued(&mut g);
                resolve(&mut g, &mut D::default());
                assert_eq!(zone(&g, k), H);
            }
        }
        41323 | 41324 => {
            let t = make(&mut g, A, F, Creature);
            g.add_counters(t, PLUS, 1).unwrap();
            if c.id == 41324 {
                real(&mut g, "Doubling Season", A, F);
            }
            let s = arrive(&mut g, c, vec![O(t)]);
            done(&mut g);
            assert_eq!(g.counter_count(t, PLUS), if c.id == 41324 { 3 } else { 2 });
            move_to(&mut g, s, G);
            target(&mut g, vec![O(t)]);
            done(&mut g);
            assert_eq!(g.counter_count(t, PLUS), if c.id == 41324 { 5 } else { 3 })
        }
        41348 => {
            enter(&mut g, c);
            let x = typed(&mut g, Subtype::Vampire);
            attack(&mut g, x, A, B);
            move_to(&mut g, x, G);
            done(&mut g);
            assert_eq!(tokens(&g).len(), 1);
            assert!(g.current_has_subtype(tokens(&g)[0], Subtype::Vampire));
        }
        41373 | 41393 => {
            let s = enter(&mut g, c);
            if c.id == 41393 {
                assert!(acts(&g, s).is_empty())
            }
            let i = make(&mut g, B, F, Artifact);
            g.push_to_stack(StackEntry::ability(
                i,
                B,
                vec![Effect::sacrifice(ObjectFilter::artifact(), 1)],
            ));
            done(&mut g);
            target(&mut g, vec![P(B)]);
            assert_eq!(g.stack[0].controller, A);
            done(&mut g);
            if c.id == 41373 {
                assert_eq!(g.players[1].life, 19)
            } else {
                assert_eq!(g.counter_count(s, PLUS), 1)
            }
        }
        41379 => {
            let t = g.create_object_from_definition(
                &body(vec![Creature])
                    .subtypes(vec![Subtype::Wolf, Subtype::Werewolf])
                    .build(),
                A,
                F,
            );
            g.create_object_from_definition(&c.faces[1], A, F);
            g.refresh_continuous_state().unwrap();
            assert_eq!(g.current_power(t), Some(3));
            assert_eq!(g.current_toughness(t), Some(4))
        }
        41389 => {
            let i = enter(&mut g, c);
            let k = key(&g, i);
            g.add_counters(i, CounterType::Page, 4).unwrap();
            sba(&mut g);
            assert_eq!(g.stack.len(), 1);
            move_to(&mut g, i, G);
            done(&mut g);
            assert_eq!(zone(&g, k), G);
            assert_eq!(g.players[0].life, 20);
        }
        _ => unreachable!(),
    }
}

fn middle(c: &Case) {
    let mut g = game();
    match c.id {
        41394 => {
            enter(&mut g, c);
            let host = make(&mut g, A, F, Creature);
            let aura = real(&mut g, "Holy Strength", A, F);
            // The original Aura needs a legal host through the SBA
            // checkpoint or its own death puts another trigger on top.
            attach(&mut g, aura, host);
            let x = real(&mut g, "Grizzly Bears", A, F);
            let k = key(&g, x);
            super::prepare::copy_as(&mut g, x, aura);
            assert!(g.current_has_subtype(x, ironsmith::Subtype::Aura));
            attach(&mut g, x, host);
            move_to(&mut g, x, G);
            queued(&mut g);
            assert_eq!(g.stack.len(), 1);
            assert!(g.battlefield.contains(&aura));
            done(&mut g);
            assert_eq!(zone(&g, k), X);
            fund(&mut g, "1g");
            assert!(!casts(&g, now(&g, k)).is_empty())
        }
        41396..=41398 => {
            let i = enter(&mut g, c);
            let k = key(&g, i);
            let charge = CounterType::Named("study".into());
            g.add_counters(i, PLUS, 1).unwrap();
            g.add_counters(i, charge.clone(), 3).unwrap();
            if c.id == 41398 {
                real(&mut g, "Aven Mimeomancer", A, F);
                g.turn.phase = Phase::Beginning;
                g.turn.step = Some(Step::Upkeep);
                let mut q = TriggerQueue::new();
                generate_and_queue_step_triggers(&mut g, &mut q);
                put_triggers_on_stack_with_dm(
                    &mut g,
                    &mut q,
                    &mut D {
                        targets: vec![O(i)],
                        ..yes()
                    },
                )
                .unwrap();
                done(&mut g);
                assert_eq!(g.counter_count(i, CounterType::Feather), 1);
                assert!(g.object_has_ability(i, &StaticAbility::flying()));
            }
            let x = move_to(&mut g, i, if c.id == 41397 { Zone::Command } else { G });
            assert_ne!(x, i);
            assert_eq!(g.counter_count(x, charge), 3);
            assert_eq!(g.counter_count(x, PLUS), 1);
            assert_eq!(g.current_power(x), Some(4));
            assert_eq!(g.current_toughness(x), Some(4));
            if c.id == 41398 {
                let y = move_to(&mut g, x, F);
                assert_eq!(zone(&g, k), F);
                assert_eq!(g.counter_count(y, PLUS), 1);
                assert_eq!(g.counter_count(y, CounterType::Feather), 1);
                assert!(!g.object_has_ability(y, &StaticAbility::flying()));
            }
        }
        41409..=41412 => {
            let mut g = three();
            let i = if c.id == 41411 {
                let x = g.create_object_from_definition(&c.def, B, F);
                change(&mut g, x, Modification::ChangeController(A));
                x
            } else {
                enter(&mut g, c)
            };
            let k = key(&g, i);
            attack(&mut g, i, A, if c.id == 41409 { C } else { B });
            assert!(g.creature_attacked_this_turn(i));
            done(&mut g);
            assert_eq!(zone(&g, k), X);
            for _ in 0..3 {
                g.next_turn();
            }
            assert_eq!(g.turn.active_player, A);
            g.combat = Some(CombatState::default());
            step(&mut g, Step::DeclareAttackers);
            done(&mut g);
            queued(&mut g);
            let x = now(&g, k);
            assert_eq!(g.current_controller(x), Some(A));
            assert!(g.is_tapped(x));
            assert!(
                g.combat
                    .as_ref()
                    .unwrap()
                    .attackers
                    .iter()
                    .any(|a| a.creature == x && a.target == AttackTarget::Player(B))
            );
            assert!(g.stack.is_empty());
            assert!(!g.creature_attacked_this_turn(x));
        }
        41415 => {
            let s = enter(&mut g, c);
            step(&mut g, Step::End);
            change(&mut g, s, Modification::ChangeController(B));
            done(&mut g);
            assert_eq!(g.players[0].life, 12);
            assert!(g.battlefield.contains(&s));
            assert_eq!(g.current_controller(s), Some(B))
        }
        41440 => {
            let s = enter(&mut g, c);
            g.remove_summoning_sickness(s);
            assert!(!g.can_attack(s));
            let t = make(&mut g, A, H, Artifact);
            let t = move_to(&mut g, t, F);
            move_to(&mut g, t, G);
            assert!(g.can_attack(s));
            attack(&mut g, s, A, B);
            assert!(g.creature_attacked_this_turn(s));
        }
        41468 => {
            let t = make(&mut g, A, F, Land);
            arrive(&mut g, c, vec![O(t)]);
            assert_eq!(g.stack[0].targets, vec![O(t)]);
            done(&mut g);
            assert!(g.battlefield.contains(&t));
        }
        41469 => {
            stock(&mut g, A, L, 5);
            spell(&mut g, c, vec![]);
            done(&mut g);
            assert_eq!(g.players[0].hand.len(), 4);
            g.next_turn();
            assert_eq!(g.turn.active_player, B);
            g.next_turn();
            assert_eq!(g.turn.active_player, B);
            g.next_turn();
            assert_eq!(g.turn.active_player, A);
        }
        41482 => {
            let s = enter(&mut g, c);
            ability(&mut g, c, s, 2, vec![]);
            done(&mut g);
            fund(&mut g, "1");
            cast_as(&mut g, A, &body(vec![Instant]).build(), &mut yes());
            queued(&mut g);
            assert_eq!(g.stack.len(), 1);
            done(&mut g);
            assert!(g.players[0].hand.is_empty());
        }
        41486 => {
            for flicker in [false, true] {
                let mut g = game();
                let s = enter(&mut g, c);
                let i = make(&mut g, A, H, Creature);
                let k = key(&g, i);
                ability(&mut g, c, s, 0, vec![]);
                done(&mut g);
                let t = now(&g, k);
                assert_eq!(zone(&g, k), F);
                if flicker {
                    let x = move_to(&mut g, t, X);
                    move_to(&mut g, x, F);
                } else {
                    change(&mut g, t, Modification::ChangeController(B));
                }
                step(&mut g, Step::End);
                while !g.stack.is_empty() {
                    done(&mut g)
                }
                assert_eq!(zone(&g, k), F);
            }
        }
        41493 => {
            stock(&mut g, A, L, 9);
            let x = real(&mut g, "Rafiq of the Many", A, L);
            let k = key(&g, x);
            spell(&mut g, c, vec![]);
            done(&mut g);
            assert_eq!(zone(&g, k), X);
            let a = casts(&g, now(&g, k)).remove(0);
            act(&mut g, A, a, &mut First).unwrap();
            assert_eq!(g.players[0].mana_pool.total(), 6);
            assert_eq!(zone(&g, k), S)
        }
        41511 | 41512 | 41514 | 41516 => {
            for f in &c.faces {
                g.register_linked_face_definition(f);
            }
            let s = g.create_object_from_definition(&c.faces[1], A, F);
            let k = key(&g, s);
            let v = make(&mut g, B, F, Creature);
            let a = g.create_object_from_definition(
                &body(vec![Artifact])
                    .mana_cost(ManaCost::from_generic(5))
                    .build(),
                A,
                F,
            );
            attack(&mut g, s, A, B);
            resolve(
                &mut g,
                &mut D {
                    prefer: Some(a),
                    targets: vec![O(v)],
                    ..yes()
                },
            );
            target(&mut g, vec![O(v)]);
            assert_eq!(g.stack[0].targets, vec![O(v)]);
            assert!(!g.battlefield.contains(&a));
            let excess = match c.id {
                41511 => {
                    g.mark_damage(v, 1);
                    change(
                        &mut g,
                        v,
                        Modification::AddAbility(StaticAbility::indestructible()),
                    );
                    3
                }
                41512 => {
                    change(
                        &mut g,
                        s,
                        Modification::AddAbility(StaticAbility::deathtouch()),
                    );
                    4
                }
                41514 => {
                    move_to(&mut g, v, G);
                    0
                }
                _ => 2,
            };
            done(&mut g);
            assert_eq!(g.players[1].life, 20 - excess);
            if excess > 0 {
                assert_eq!(g.damage_on(v), if c.id == 41512 { 1 } else { 3 });
                assert_eq!(
                    g.current_name(now(&g, k)).as_deref(),
                    Some("Megatron, Tyrant")
                );
            }
        }
        41524 | 41526 => {
            let s = enter(&mut g, c);
            let x = make(&mut g, B, F, Creature);
            attack(&mut g, x, B, A);
            blocks(
                &mut g,
                A,
                &[BlockerDeclaration {
                    blocker: s,
                    blocking: x,
                }],
            );
            g.add_counters(s, PLUS, 2).unwrap();
            if c.id == 41524 {
                move_to(&mut g, s, G);
            }
            done(&mut g);
            assert_eq!(g.players[1].life, 12);
        }
        41529 => {
            let x = make(&mut g, A, F, Creature);
            let t = make(&mut g, A, F, Creature);
            attack(&mut g, x, A, B);
            g.combat
                .as_mut()
                .unwrap()
                .attackers
                .push(ironsmith::AttackerInfo {
                    creature: t,
                    target: AttackTarget::Player(B),
                });
            g.tap(t);
            assert!(!g.creature_attacked_this_turn(t));
            spell(&mut g, c, vec![]);
            done(&mut g);
            blocks(&mut g, B, &[]);
            assert_eq!(g.stack.len(), 2);
            done(&mut g);
            done(&mut g);
            assert!(!g.is_tapped(t));
            assert!(g.combat.as_ref().unwrap().attackers.is_empty());
        }
        41534 => {
            let s = enter(&mut g, c);
            real(&mut g, "Temporal Mastery", A, L);
            fund(&mut g, "1u");
            play(&mut g, s, Effect::draw(1));
            queued(&mut g);
            assert_eq!(g.stack.len(), 1);
            done(&mut g);
            queued(&mut g);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(
                g.current_name(g.stack[0].object_id).as_deref(),
                Some("Temporal Mastery")
            );
        }
        41558 => {
            let mut results = vec![];
            for last in [false, true] {
                let mut g = game();
                real(&mut g, "Vorinclex, Monstrous Raider", A, F);
                let s = enter(&mut g, c);
                g.add_player_counters_with_source_with_dm(
                    A,
                    CounterType::Poison,
                    3,
                    Some(s),
                    Some(A),
                    &mut D { last, ..yes() },
                )
                .unwrap();
                results.push(g.players[0].counter_count(CounterType::Poison));
            }
            results.sort();
            assert_eq!(results, vec![1, 2]);
        }
        41568 | 41569 => {
            let s = enter(&mut g, c);
            let t = make(&mut g, B, F, Creature);
            fund(&mut g, "4uuu");
            for n in 0..2 {
                let a = acts(&g,s).into_iter().find(|a|matches!(a,LegalAction::ActivateAbility{ability_index,..}if *ability_index==n)).expect("the requested Memnarch ability is legal");
                act(
                    &mut g,
                    A,
                    a,
                    &mut D {
                        targets: vec![O(t)],
                        ..yes()
                    },
                )
                .unwrap();
                done(&mut g);
                assert!(g.current_has_card_type(t, Artifact));
            }
            assert_eq!(g.current_controller(t), Some(A));
            move_to(&mut g, s, G);
            g.next_turn();
            assert_eq!(g.current_controller(t), Some(A));
            assert!(g.current_has_card_type(t, Artifact))
        }
        _ => unreachable!(),
    }
}

fn end(c: &Case) {
    let mut g = game();
    match c.id {
        41586 => {
            stock(&mut g, A, L, 10);
            fund(&mut g, "6uu");
            let s = cast_as(&mut g, A, &c.def, &mut yes());
            let flip = real(&mut g, "Flip the Switch", B, S);
            g.push_to_stack(StackEntry::new(flip, B).with_targets(vec![O(s)]));
            done(&mut g);
            assert_eq!(g.players[0].mana_pool.total(), 0);
            assert_eq!(g.stack.len(), 1);
            let mut d = yes();
            resolve(&mut g, &mut d);
            assert_eq!(g.players[0].hand.len(), 2);
            assert_eq!(g.players[0].library.len(), 8);
            assert_eq!(
                d.seen
                    .iter()
                    .copied()
                    .collect::<std::collections::HashSet<_>>()
                    .len(),
                4
            );
        }
        41596 | 41598 => {
            let n = if c.id == 41596 {
                "Murder"
            } else {
                "Divination"
            };
            let s = real(&mut g, n, B, G);
            let k = key(&g, s);
            g.turn.active_player = B;
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(Step::End);
            spell(&mut g, c, vec![O(s)]);
            done(&mut g);
            if c.id == 41596 {
                assert_eq!(zone(&g, k), G);
                assert!(g.stack.is_empty())
            } else {
                assert_eq!(zone(&g, k), S);
                assert_eq!(g.stack[0].controller, A);
            }
        }
        41605 | 41606 => {
            let s = enter(&mut g, c);
            let t = real(&mut g, "Divination", B, G);
            let e = g.create_object_from_definition(
                &body(vec![Instant])
                    .mana_cost(ManaCost::from_generic(9))
                    .build(),
                A,
                G,
            );
            let k = key(&g, e);
            stock(&mut g, B, L, 4);
            attack(&mut g, s, A, B);
            blocks(&mut g, B, &[]);
            g.turn.step = Some(Step::CombatDamage);
            let co = g.combat.clone().unwrap();
            let ev = ironsmith::execute_combat_damage_step(&mut g, &co, false);
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::queue_combat_damage_triggers(&mut g, &ev, &mut q);
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            let mut dm = D {
                attack_targets: true,
                targets: if c.id == 41606 { vec![] } else { vec![P(B)] },
                ..yes()
            };
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
            assert_eq!(g.stack[0].targets, dm.targets);
            resolve(
                &mut g,
                &mut D {
                    prefer: Some(e),
                    targets: vec![O(t)],
                    ..yes()
                },
            );
            target(&mut g, vec![O(t)]);
            assert_eq!(zone(&g, k), X);
            assert_eq!(
                g.players[1].library.len(),
                if c.id == 41606 { 4 } else { 0 }
            );
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].targets, vec![O(t)]);
            assert_eq!(g.object(t).unwrap().zone, G)
        }
        41607 | 41608 => {
            let s = enter(&mut g, c);
            let k = key(&g, s);
            stock(&mut g, A, L, 7);
            stock(&mut g, B, L, 7);
            let x = make(&mut g, A, H, Instant);
            let flash = real(&mut g, "Think Twice", A, G);
            fund(&mut g, "8u");
            let a = acts(&g, s).remove(0);
            act(&mut g, A, a, &mut First).unwrap();
            done(&mut g);
            assert_eq!(zone(&g, k), X);
            assert!(casts(&g, now(&g, k)).is_empty());
            assert!(casts(&g, x).is_empty());
            assert!(!casts(&g, flash).is_empty());
            let mut playable = 0;
            for id in g.objects_in_zone(X) {
                if !casts(&g, id).is_empty() {
                    playable += 1;
                    assert_eq!(g.object(id).unwrap().owner, A)
                }
            }
            assert_eq!(playable, 7)
        }
        41617 => {
            let s = g.create_object_from_definition(&c.def, A, G);
            let x = make(&mut g, A, G, Instant);
            fund(&mut g, "g");
            let a = casts(&g, s).remove(0);
            let mut dm = D {
                targets: vec![P(A), O(x)],
                ..yes()
            };
            act(&mut g, A, a, &mut dm).unwrap();
            assert!(dm.target_menus.iter().any(|(_, ts)| ts.contains(&O(x))));
            assert!(dm.target_menus.iter().all(|(_, ts)| !ts.contains(&O(s))));
            assert_eq!(g.stack[0].targets, dm.targets)
        }
        41625 => {
            for x in [0, 3] {
                let mut g = game();
                let i = arrive(&mut g, c, vec![]);
                resolve(&mut g, &mut D { x, ..yes() });
                assert_eq!(g.players[0].life, 20 - x as i32);
                assert_eq!(g.players[1].life, 20 - x as i32);
                assert_eq!(g.counter_count(i, PLUS), 2);
            }
        }
        41639 => {
            let s = enter(&mut g, c);
            let t = make(&mut g, A, F, Creature);
            let k = key(&g, t);
            change(&mut g, t, Modification::ChangeController(B));
            hit(&mut g, s, B);
            target(&mut g, vec![O(t)]);
            assert_eq!(g.stack[0].targets, vec![O(t)]);
            done(&mut g);
            assert_ne!(now(&g, k), t);
            assert_eq!(zone(&g, k), F);
            assert_eq!(g.current_controller(now(&g, k)), Some(A))
        }
        41666 => {
            enter(&mut g, c);
            stock(&mut g, A, L, 5);
            fund(&mut g, "4");
            let t = make(&mut g, A, H, Creature);
            move_to(&mut g, t, F);
            queued(&mut g);
            assert_eq!(g.stack.len(), 1);
            done(&mut g);
            assert_eq!(g.players[0].hand.len(), 1);
            assert_eq!(g.players[0].mana_pool.total(), 3)
        }
        41667 => {
            for n in [0, 2] {
                let mut g = game();
                fund(&mut g, "2u");
                cast_as(&mut g, A, &c.def, &mut yes());
                queued(&mut g);
                assert_eq!(g.stack.len(), 2);
                for _ in 0..n {
                    typed(&mut g, Subtype::Wizard);
                }
                done(&mut g);
                assert_eq!(g.stack.len(), if n == 0 { 1 } else { 2 });
            }
        }
        41668 => {
            enter(&mut g, c);
            let i = make(&mut g, A, F, Creature);
            let v = make(&mut g, B, F, Creature);
            g.refresh_continuous_state().unwrap();
            play(
                &mut g,
                i,
                Effect::deal_damage(1, ChooseSpec::SpecificObject(v)),
            );
            queued(&mut g);
            assert_eq!(g.damage_on(v), 1);
            done(&mut g);
            assert_eq!(g.counter_count(i, PLUS), 1)
        }
        41675 => {
            let t = make(&mut g, A, F, Creature);
            let v = make(&mut g, A, F, Creature);
            make(&mut g, B, F, Land);
            make(&mut g, B, F, Land);
            attack(&mut g, t, A, B);
            spell(&mut g, c, vec![]);
            done(&mut g);
            assert_eq!(g.current_power(t), Some(4));
            attack(&mut g, v, A, B);
            assert_eq!(g.current_power(v), Some(2));
            assert_eq!(g.current_power(t), Some(4));
        }
        41687 => {
            enter(&mut g, c);
            enter(&mut g, c);
            g.create_object_from_definition(
                &body(vec![Artifact]).subtypes(vec![Subtype::Clue]).build(),
                A,
                F,
            );
            let v = make(&mut g, A, F, Creature);
            attack(&mut g, v, A, B);
            assert_eq!(g.stack.len(), 2);
            done(&mut g);
            done(&mut g);
            assert_eq!(g.current_power(v), Some(4));
        }
        41703..=41705 => {
            let s = enter(&mut g, c);
            g.remove_summoning_sickness(s);
            let n = if c.id == 41703 { 0 } else { 4 };
            let xs: Vec<_> = (0..n).map(|_| make(&mut g, A, F, Artifact)).collect();
            stock(&mut g, A, L, 4);
            let before = g.players[0].library.iter().copied().collect::<Vec<_>>();
            fund(&mut g, "3u");
            let a = acts(&g, s).remove(0);
            let mut d = D {
                x: n,
                prefer: xs.first().copied(),
                ..yes()
            };
            act(&mut g, A, a, &mut d).unwrap();
            assert!(g.is_tapped(s));
            assert!(xs.iter().all(|&x| g.is_tapped(x)));
            d.seen.clear();
            resolve(&mut g, &mut d);
            let after = g.players[0].library.iter().copied().collect::<Vec<_>>();
            if n == 0 {
                assert!(d.seen.is_empty());
                assert_eq!(before, after);
                assert!(g.players[0].hand.is_empty())
            } else {
                assert_eq!(g.players[0].hand.len(), 1);
                assert_eq!(after.len(), 3);
                assert_eq!(d.ordered.len(), 3);
                // This bottom-placement prompt explicitly requests the bottom-most card first.
                assert_eq!(after, d.ordered);
            }
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.id {
        41216..=41393 => start(c),
        41394..=41569 => middle(c),
        41586..=41705 => end(c),
        _ => unreachable!(),
    }
}
