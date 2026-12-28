//! Alphabetical card-specific cases. Preserve identity across zone changes
//! and resolve the printed abilities on the actual card under test.
use super::myriad::{act, fund};
use super::*;
use Target::Object as O;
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
        apply_attacker_declarations_with_dm,
        extract_target_requirements_from_program_with_modes as reqs,
        generate_and_queue_step_triggers, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    ids::StableId,
    triggers::Trigger,
};
const C: PlayerId = PlayerId(2);
const PLUS: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct D {
    yes: bool,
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
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.description == "Gate")
        {
            return vec![o.index];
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
fn program(g: &mut GameState, c: &Case, s: ObjectId, ts: Vec<Target>) {
    let act = matches!(c.id, 40671 | 40672 | 40720 | 41030..=41033 | 41131);
    let (j, e) = c
        .def
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(j, a)| match &a.kind {
            AbilityKind::Activated(v) if act => Some((j, v.effects.clone())),
            AbilityKind::Triggered(v) if !act => Some((j, v.effects.clone())),
            _ => None,
        })
        .next_back()
        .unwrap();
    g.push_to_stack(
        StackEntry::ability(s, A, e)
            .with_ability_index(j)
            .with_targets(ts),
    );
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
fn xspell(g: &mut GameState, c: &Case, x: u32, ts: Vec<Target>) {
    let s = g.create_object_from_definition(&c.def, A, S);
    g.object_mut(s).unwrap().x_value = Some(x);
    g.push_to_stack(StackEntry::new(s, A).with_x(x).with_targets(ts));
    done(g)
}
fn start(c: &Case) {
    let mut g = game();
    match c.id {
        40671 | 40672 => {
            stock(&mut g, A, L, 2);
            let s = if c.id == 40671 {
                enter(&mut g, c)
            } else {
                stock(&mut g, A, L, 5);
                let s = arrive(&mut g, c, vec![]);
                done(&mut g);
                assert_eq!(g.players[0].library.len(), 2);
                s
            };
            fund(&mut g, "2");
            let a = acts(&g, s).remove(0);
            act(&mut g, A, a, &mut yes()).unwrap();
            done(&mut g);
            play(&mut g, s, Effect::draw(1));
            assert_eq!(g.players[0].hand.len(), usize::from(c.id == 40672));
            assert_eq!(g.turn_store.turn_history.cards_drawn_by_player(A), 0);
            assert_eq!(g.players[0].library.len(), 2);
            play(&mut g, s, Effect::draw(1));
            assert_eq!(g.players[0].library.len(), 1);
        }
        40674 | 40677 => {
            enter(&mut g, c);
            stock(&mut g, A, L, 3);
            let n = if c.id == 40674 { 2 } else { 4 };
            let ds: Vec<_> = (0..n)
                .map(|_| {
                    let i = make(&mut g, B, F, Creature);
                    g.remove_summoning_sickness(i);
                    AttackerDeclaration {
                        creature: i,
                        target: AttackTarget::Player(A),
                    }
                })
                .collect();
            g.turn.active_player = B;
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            let mut co = CombatState::default();
            let mut q = TriggerQueue::new();
            apply_attacker_declarations_with_dm(&mut g, &mut co, &mut q, &ds, &mut First).unwrap();
            g.combat = Some(co);
            stack(&mut g, q);
            assert_eq!(g.stack.len(), 1);
            if c.id == 40674 {
                let mut h = g.clone();
                let a = ds[0].creature;
                h.set_current_controller(a, A).unwrap();
                h.refresh_continuous_state().unwrap();
                assert!(h.battlefield.contains(&a));
                assert!(
                    ironsmith::combat_state::get_attack_target(h.combat.as_ref().unwrap(), a)
                        .is_none()
                );
                done(&mut h);
                assert_eq!(h.players[0].hand.len(), 0, "left combat only");
                move_to(&mut g, a, G);
            }
            done(&mut g);
            assert_eq!(g.players[0].hand.len(), 1);
        }
        40686 => {
            let i = make(&mut g, A, F, Artifact);
            let k = key(&g, i);
            arrive(&mut g, c, vec![]);
            assert_eq!(g.stack[0].targets, vec![O(i)]);
            resolve(&mut g, &mut D::default());
            assert_eq!(zone(&g, k), G);
        }
        40704 | 40706 => {
            let mut g = three();
            stock(&mut g, A, L, 10);
            fund(&mut g, "1");
            spell(&mut g, c, vec![]);
            let mut d = yes();
            resolve(&mut g, &mut d);
            assert_eq!(g.players[0].hand.len(), 2);
            assert_eq!(g.players[0].library.len(), 8);
            assert!(g.stack.is_empty());
            if c.id == 40704 {
                let id = g.players[0].hand[0];
                let a = casts(&g, id).remove(0);
                act(&mut g, A, a, &mut First).unwrap();
                assert_eq!(g.stack.len(), 1)
            } else {
                assert_eq!(
                    d.objects.iter().map(|x| x.0).collect::<Vec<_>>(),
                    vec![B, C]
                );
            }
        }
        40720 => {
            let s = enter(&mut g, c);
            let k = key(&g, s);
            g.mark_damage(s, 6);
            sba(&mut g);
            assert_eq!(g.damage_on(s), 6);
            program(&mut g, c, s, vec![]);
            done(&mut g);
            sba(&mut g);
            assert_eq!(zone(&g, k), G)
        }
        40733 | 40734 => {
            let a = make(&mut g, A, F, Creature);
            let b = make(&mut g, A, F, Creature);
            let s = enter(&mut g, c);
            attach(&mut g, s, a);
            let aura = g.create_object_from_definition(
                &fixture("Unholy Strength", "unholy-strength"),
                A,
                G,
            );
            let eq =
                g.create_object_from_definition(&fixture("Bonesplitter", "bonesplitter"), A, G);
            let k = key(&g, eq);
            let ak = key(&g, aura);
            program(&mut g, c, s, vec![O(aura), O(eq)]);
            let ward = g.create_object_from_definition(
                &fixture("Mask of Law and Grace", "mask-of-law-and-grace"),
                A,
                F,
            );
            let recipient = if c.id == 40734 {
                attach(&mut g, s, b);
                b
            } else {
                a
            };
            attach(&mut g, ward, recipient);
            done(&mut g);
            assert_eq!(zone(&g, ak), G);
            assert_eq!(
                g.object(now(&g, k)).unwrap().attached_to,
                Some(AttachmentTarget::Object(recipient))
            );
        }
        40772 | 40775 | 40776 => {
            fund(&mut g, "2rgw");
            let x = cast_as(&mut g, A, &c.def, &mut yes());
            let k = key(&g, x);
            done(&mut g);
            let s = now(&g, k);
            assert_eq!(g.counter_count(s, PLUS), 3);
            assert_eq!(g.players[0].mana_pool.total(), 2);
            if c.id == 40775 {
                let a = acts(&g, s).remove(0);
                act(
                    &mut g,
                    A,
                    a,
                    &mut D {
                        x: 2,
                        targets: vec![O(s)],
                        ..yes()
                    },
                )
                .unwrap();
                assert_eq!(g.counter_count(s, PLUS), 1);
                assert_eq!(g.players[0].mana_pool.total(), 0);
                assert_eq!(g.stack[0].x_value, Some(2));
            }
        }
        40781 | 40782 => {
            let s = enter(&mut g, c);
            let z = typed(&mut g, Subtype::Zombie);
            g.tap(z);
            let x = make(&mut g, B, F, Creature);
            attack(&mut g, x, B, A);
            g.turn.step = Some(Step::DeclareBlockers);
            let mut co = g.combat.take().unwrap();
            ironsmith::apply_blocker_declarations(
                &mut g,
                &mut co,
                &mut TriggerQueue::new(),
                &[ironsmith::decision::BlockerDeclaration {
                    blocker: s,
                    blocking: x,
                }],
                A,
            )
            .unwrap();
            g.combat = Some(co);
            if c.id == 40782 {
                move_to(&mut g, z, G);
            }
            assert_eq!(g.combat.as_ref().unwrap().blockers.get(&x), Some(&vec![s]));
        }
        _ => unreachable!(),
    }
}

fn witness(tr: Trigger) -> CardDefinition {
    body(vec![Creature, Artifact])
        .with_ability(ironsmith::Ability::triggered(
            tr,
            vec![Effect::gain_life(1)],
        ))
        .build()
}
fn middle(c: &Case) {
    let mut g = game();
    match c.id {
        40801 | 40804 | 40805 => {
            let d = witness(Trigger::this_enters_battlefield());
            let donor = g.create_object_from_definition(&d, A, F);
            let x = if c.id == 40804 {
                let x = creature(&mut g, "Imitator", 1, 1);
                super::prepare::copy_as(&mut g, x, donor);
                x
            } else {
                donor
            };
            let land = g.create_object_from_definition(
                &body(vec![Land]).subtypes(vec![Subtype::Gate]).build(),
                A,
                F,
            );
            g.tap(x);
            g.add_counters(x, PLUS, 3).unwrap();
            spell(&mut g, c, vec![O(x)]);
            done(&mut g);
            queued(&mut g);
            assert!(g.current_has_card_type(land, Creature));
            assert_eq!(g.current_power(land), Some(2));
            assert!(!g.is_tapped(land));
            assert_eq!(g.counter_count(land, PLUS), 0);
            assert!(g.stack.is_empty());
        }
        40816 | 40817 => {
            let d = body(vec![Creature])
                .mana_cost(ManaCost::from_generic(3))
                .build();
            let t = g.create_object_from_definition(&d, A, F);
            let other = make(&mut g, A, F, Creature);
            let s = g.create_object_from_definition(&c.def, A, S);
            for x in [3, 4] {
                g.object_mut(s).unwrap().x_value = Some(x);
                let r = reqs(&g, c.def.spell_effect.as_ref().unwrap(), A, Some(s), None);
                assert!(r[0].legal_targets.contains(&O(other)));
                assert_eq!(r[0].legal_targets.contains(&O(t)), x == 4);
            }
            if c.id == 40816 {
                let mut g = game();
                let t = g.create_object_from_definition(&d, A, F);
                fund(&mut g, "4g");
                cast_as(
                    &mut g,
                    A,
                    &c.def,
                    &mut D {
                        x: 4,
                        targets: vec![O(t)],
                        ..D::default()
                    },
                );
                assert_eq!(g.players[0].mana_pool.total(), 0);
                assert_eq!(g.stack[0].x_value, Some(4));
            }
        }
        40823 | 40829 => {
            let d = witness(Trigger::this_enters_battlefield());
            let t = if c.id == 40829 {
                g.create_token_object_from_definition(&d, A, F)
            } else {
                g.create_object_from_definition(&d, A, F)
            };
            g.add_counters(t, PLUS, 2).unwrap();
            spell(&mut g, c, vec![O(t)]);
            done(&mut g);
            queued(&mut g);
            let v = tokens(&g).into_iter().find(|&x| x != t).unwrap();
            assert_eq!(g.current_power(v), Some(2));
            assert_eq!(g.stack.len(), 1);
            done(&mut g);
            assert_eq!(g.players[0].life, 21);
        }
        40835 => {
            stock(&mut g, A, L, 3);
            fund(&mut g, "3");
            xspell(&mut g, c, 3, vec![]);
            let ids = g.objects_in_zone(X);
            assert_eq!(ids.len(), 3);
            assert!(ids.iter().all(|&i| !casts(&g, i).is_empty()));
            for &i in &ids[1..] {
                let a = casts(&g, i).remove(0);
                act(&mut g, A, a, &mut First).unwrap();
                done(&mut g);
            }
            assert!(casts(&g, ids[0]).is_empty());
        }
        40856 => {
            let s = g.create_object_from_definition(&c.def, A, G);
            let d = body(vec![Creature]).subtypes(vec![Subtype::Pirate]).build();
            let i = g.create_object_from_definition(&d, A, G);
            assert!(g.current_has_subtype(i, Subtype::Pirate));
            assert!(!g.current_has_subtype(s, Subtype::Pirate));
        }
        40892 => {
            enter(&mut g, c);
            let i = g.create_object_from_definition(
                &fixture("Marchesa's Smuggler", "marchesa-s-smuggler"),
                A,
                F,
            );
            attack(&mut g, i, A, B);
            assert_eq!(g.stack.len(), 2);
            done(&mut g);
            done(&mut g);
            assert_eq!(g.counter_count(i, PLUS), 2);
        }
        40913 | 40918 | 40919 => {
            let t = if c.id == 40918 {
                let i = make(&mut g, A, F, Artifact);
                change(&mut g, i, Modification::AddCardTypes(vec![Creature]));
                i
            } else {
                g.create_object_from_definition(&witness(Trigger::this_attacks()), A, F)
            };
            g.add_counters(t, PLUS, 3).unwrap();
            let k = key(&g, t);
            let s = arrive(&mut g, c, vec![O(t)]);
            done(&mut g);
            assert_eq!(zone(&g, k), X);
            attack(&mut g, s, A, B);
            done(&mut g);
            queued(&mut g);
            assert_eq!(tokens(&g).len(), 1);
            let i = tokens(&g)[0];
            assert!(g.is_tapped(i));
            assert_eq!(
                ironsmith::combat_state::is_attacking(g.combat.as_ref().unwrap(), i),
                c.id != 40918
            );
            assert!(g.stack.is_empty());
            if c.id != 40918 {
                assert_eq!(g.current_power(i), Some(2));
            }
        }
        40932 => {
            let s = arrive(&mut g, c, vec![]);
            assert!(tokens(&g).is_empty());
            assert_eq!(g.counter_count(s, PLUS), 0);
            assert_eq!(g.stack.len(), 1);
            done(&mut g);
            assert_eq!(tokens(&g).len() + g.counter_count(s, PLUS) as usize, 1);
            assert!(g.stack.is_empty())
        }
        40958 | 40966 => {
            let s = enter(&mut g, c);
            let k = key(&g, s);
            let timing = if c.id == 40958 {
                for _ in 0..10 {
                    g.create_object_from_definition(
                        &body(vec![Land])
                            .supertypes(vec![ironsmith::Supertype::Snow])
                            .build(),
                        A,
                        F,
                    );
                }
                Step::Upkeep
            } else {
                let i = make(&mut g, A, F, Creature);
                attach(&mut g, s, i);
                Step::End
            };
            step(&mut g, timing);
            assert_eq!(g.stack.len(), 1);
            move_to(&mut g, s, G);
            done(&mut g);
            assert_eq!(zone(&g, k), G);
            assert!(tokens(&g).is_empty())
        }
        40971 => {
            let s = enter(&mut g, c);
            let k = key(&g, s);
            stock(&mut g, A, L, 2);
            let faces = super::subject(
                &serde_json::json!({"route":"tithing-blade","faces":["Tithing Blade","Consuming Sepulcher"]}),
            );
            for f in &faces {
                g.register_linked_face_definition(f);
            }
            let blade = g.create_object_from_definition(&faces[0], A, F);
            fund(&mut g, "4b");
            let a = acts(&g, blade).remove(0);
            act(
                &mut g,
                A,
                a,
                &mut D {
                    prefer: Some(s),
                    ..yes()
                },
            )
            .unwrap();
            queued(&mut g);
            assert_eq!(zone(&g, k), X);
            assert_eq!(g.stack.len(), 2);
            done(&mut g);
            assert_eq!(g.players[0].life, 21);
            assert_eq!(g.players[0].hand.len(), 1)
        }
        40987 => {
            let mut g = three();
            let i = enter(&mut g, c);
            // Model the two recipients of one redirected combat hit before priority.
            use ironsmith::events::{DamageEvent, DamageTarget, EventCause};
            g.add_counters(i, PLUS, 1).unwrap();
            let mut q = TriggerQueue::new();
            for recipient in [B, C] {
                let ev = ironsmith::TriggerEvent::new_with_provenance(
                    DamageEvent::with_cause(
                        i,
                        DamageTarget::Player(recipient),
                        1,
                        true,
                        EventCause::combat_damage(i),
                    ),
                    Default::default(),
                );
                for tr in ironsmith::check_triggers(&g, &ev) {
                    q.add(tr);
                }
            }
            stack(&mut g, q);
            assert_eq!(g.stack.len(), 2);
            done(&mut g);
            done(&mut g);
            assert_eq!(g.counter_count(i, PLUS), 3);
        }
        40995 => {
            for n in 0..=2 {
                let mut g = game();
                let a = make(&mut g, B, F, Creature);
                let b = make(&mut g, B, F, Creature);
                let ids = [O(a), O(b)];
                let s = spell(&mut g, c, vec![]);
                let k = key(&g, s);
                done(&mut g);
                let mut q = drain(&mut g);
                put_triggers_on_stack_with_dm(
                    &mut g,
                    &mut q,
                    &mut D {
                        attack_targets: n == 0,
                        targets: ids[..n].to_vec(),
                        ..yes()
                    },
                )
                .unwrap();
                assert_eq!(zone(&g, k), F);
                assert_eq!(g.stack[0].targets.len(), n);
                done(&mut g);
                assert_eq!(g.can_block(a), n == 0);
                assert_eq!(g.can_block(b), n < 2);
            }
        }
        _ => unreachable!(),
    }
}

fn more(c: &Case) {
    let mut g = game();
    match c.id {
        40996 => {
            stock(&mut g, A, H, 1);
            stock(&mut g, A, L, 1);
            let s = enter(&mut g, c);
            g.push_to_stack(StackEntry::ability(
                s,
                A,
                vec![Effect::discard(1), Effect::draw(1)],
            ));
            done(&mut g);
            sba(&mut g);
            assert_eq!(g.current_toughness(s), Some(1));
            assert_eq!(g.players[0].graveyard.len(), 1);
            assert!(g.battlefield.contains(&s));
        }
        40997 => {
            let i = make(&mut g, A, F, Creature);
            let s = enter(&mut g, c);
            attach(&mut g, s, i);
            make(&mut g, B, F, Creature);
            fund(&mut g, "3u");
            let e = g.create_object_from_definition(&fixture("Energize", "energize"), A, G);
            assert!(casts(&g, e).is_empty());
            let v = make(&mut g, A, F, Creature);
            let k = key(&g, v);
            let a = casts(&g, e).remove(0);
            act(
                &mut g,
                A,
                a,
                &mut D {
                    prefer: Some(v),
                    ..yes()
                },
            )
            .unwrap();
            assert_eq!(zone(&g, k), H);
            assert!(g.battlefield.contains(&i));
        }
        41003 => {
            let s = enter(&mut g, c);
            g.remove_summoning_sickness(s);
            let t = typed(&mut g, Subtype::Rat);
            typed(&mut g, Subtype::Rat);
            let a = acts(&g, s).remove(0);
            act(
                &mut g,
                A,
                a,
                &mut D {
                    prefer: Some(t),
                    ..yes()
                },
            )
            .unwrap();
            assert!(!g.battlefield.contains(&t));
            done(&mut g);
            assert_eq!(tokens(&g).len(), 2);
        }
        41010 => {
            let s = arrive(&mut g, c, vec![]);
            let k = key(&g, s);
            assert_eq!(g.stack.len(), 2);
            let mut zones = Vec::new();
            for rev in [false, true] {
                let mut h = g.clone();
                if rev {
                    h.stack.swap(0, 1);
                }
                done(&mut h);
                done(&mut h);
                zones.push(zone(&h, k));
            }
            assert!(zones.contains(&H) && zones.contains(&G))
        }
        41030..=41033 => {
            let s = enter(&mut g, c);
            program(&mut g, c, s, vec![]);
            let t = make(&mut g, A, H, Instant);
            if c.id == 41033 {
                assert!(casts(&g, t).is_empty());
                fund(&mut g, "1");
                let r = make(&mut g, A, H, Instant);
                let a = casts(&g, r).remove(0);
                act(&mut g, A, a, &mut First).unwrap();
                done(&mut g);
                assert_eq!(g.players[0].life, 20);
                assert!(casts(&g, t).is_empty());
            }
            done(&mut g);
            match c.id {
                41030 => {
                    fund(&mut g, "1");
                    let v = make(&mut g, A, H, Instant);
                    let a = casts(&g, t)
                        .into_iter()
                        .find(|a| {
                            matches!(
                                a,
                                LegalAction::CastSpell {
                                    casting_method: ironsmith::CastingMethod::Normal,
                                    ..
                                }
                            )
                        })
                        .unwrap();
                    act(&mut g, A, a, &mut D::default()).unwrap();
                    done(&mut g);
                    assert_eq!(g.players[0].life, 20);
                    assert!(casts(&g, v).is_empty());
                }
                41031 => {
                    // XUU cannot be cast normally with an empty pool, even with X=0.
                    let d = fixture("Mind Spring", "mind-spring");
                    let x = cast_as(&mut g, A, &d, &mut D { x: 3, ..yes() });
                    assert_eq!(g.stack.len(), 1, "life payment should complete the cast");
                    assert_eq!(g.stack[0].object_id, x);
                    assert_eq!(g.stack[0].x_value.unwrap_or(0), 0);
                    assert_eq!(g.players[0].life, 18);
                }
                41032 => {
                    let i = g.create_object_from_definition(
                        &fixture("Draconic Intervention", "draconic-intervention"),
                        A,
                        H,
                    );
                    assert!(casts(&g, i).is_empty());
                    make(&mut g, A, G, Instant);
                    let a = casts(&g, i).remove(0);
                    act(&mut g, A, a, &mut yes()).unwrap();
                    assert_eq!(g.players[0].life, 16);
                    assert_eq!(g.objects_in_zone(X).len(), 1);
                }
                _ => {
                    let a = casts(&g, t).remove(0);
                    act(&mut g, A, a, &mut yes()).unwrap();
                    assert_eq!(g.players[0].life, 19);
                }
            }
        }
        41047 | 41048 => {
            let witness =
                g.create_object_from_definition(&fixture("Soul Warden", "soul-warden"), B, F);
            let k = key(&g, witness);
            xspell(&mut g, c, 5, vec![]);
            assert_eq!(tokens(&g).len(), 5);
            assert_eq!(zone(&g, k), G);
            assert_eq!(g.players[1].life, 20);
            queued(&mut g);
            assert_eq!(g.stack.len(), 5);
            for _ in 0..5 {
                done(&mut g);
            }
            assert_eq!(g.players[1].life, 25)
        }
        41087 => {
            let d = fixture("Soul Warden", "soul-warden");
            let mut refs = vec![];
            for z in [F, G, H] {
                let i = g.create_object_from_definition(&d, A, z);
                refs.push((key(&g, i), z));
            }
            stock(&mut g, A, L, 4);
            spell(&mut g, c, vec![]);
            done(&mut g);
            for (k, z) in refs {
                assert_eq!(zone(&g, k), if z == F { X } else { z })
            }
            assert_eq!(g.players[0].hand.len(), 2)
        }
        41103 => {
            let s = enter(&mut g, c);
            g.create_object_from_definition(
                &body(vec![Creature, Artifact])
                    .subtypes(vec![Subtype::Pirate, Subtype::Vehicle])
                    .build(),
                A,
                H,
            );
            play(&mut g, s, Effect::discard(1));
            queued(&mut g);
            assert_eq!(g.stack.len(), 1);
            done(&mut g);
            assert_eq!(tokens(&g).len(), 1);
            let t = tokens(&g)[0];
            assert!(g.current_has_subtype(t, Subtype::Treasure) && g.is_tapped(t));
        }
        41110 => {
            let i = creature(&mut g, "Host", 4, 4);
            let s = enter(&mut g, c);
            attach(&mut g, s, i);
            stock(&mut g, A, L, 6);
            move_to(&mut g, i, G);
            queued(&mut g);
            assert_eq!(g.stack.len(), 1);
            for pay in [false, true] {
                let mut h = g.clone();
                resolve(
                    &mut h,
                    &mut D {
                        yes: pay,
                        x: 2,
                        ..D::default()
                    },
                );
                assert_eq!(h.players[0].life, if pay { 16 } else { 20 });
                assert_eq!(h.players[0].hand.len(), if pay { 4 } else { 0 });
            }
        }
        41113 => {
            let x = make(&mut g, A, F, Creature);
            let s = enter(&mut g, c);
            let k = key(&g, s);
            attach(&mut g, s, x);
            sba(&mut g);
            assert_eq!(zone(&g, k), F);
            change(
                &mut g,
                s,
                Modification::RewriteText(
                    ironsmith_core::TextChange::color(
                        ironsmith::Color::Red,
                        ironsmith::Color::White,
                    )
                    .unwrap(),
                ),
            );
            sba(&mut g);
            assert_eq!(zone(&g, k), G)
        }
        41120 | 41121 => {
            let d = fixture("Grizzly Bears", "grizzly-bears");
            let t = g.create_object_from_definition(&d, B, F);
            let i = g.create_object_from_definition(&d, A, L);
            let k = key(&g, i);
            let x = creature(&mut g, "Pretender", 1, 1);
            super::prepare::copy_as(&mut g, x, t);
            spell(&mut g, c, vec![O(x)]);
            resolve(
                &mut g,
                &mut D {
                    yes: c.id == 41120,
                    ..D::default()
                },
            );
            assert_eq!(zone(&g, k), if c.id == 41120 { F } else { L });
        }
        41129 => {
            let s = g.create_object_from_definition(&c.def, A, G);
            let k = key(&g, s);
            fund(&mut g, "1gg");
            let v = cast_as(&mut g, A, &body(vec![Creature]).build(), &mut yes());
            queued(&mut g);
            assert_eq!(g.stack.len(), 2);
            done(&mut g);
            assert_eq!(zone(&g, k), H);
            assert_eq!(g.stack[0].object_id, v)
        }
        41131 => {
            let t = make(&mut g, A, F, Land);
            let s = g.create_object_from_definition(&c.def, A, H);
            let k = key(&g, s);
            fund(&mut g, "2");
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
            done(&mut g);
            assert_eq!(zone(&g, k), X);
            let ex = now(&g, k);
            move_to(&mut g, ex, G);
            assert!(
                actions(&g)
                    .iter()
                    .any(|a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==t))
            )
        }
        _ => unreachable!(),
    }
}

fn end(c: &Case) {
    let mut g = game();
    match c.id {
        41144 => {
            stock(&mut g, A, L, 4);
            typed(&mut g, Subtype::Human);
            typed(&mut g, Subtype::Goblin);
            spell(&mut g, c, vec![]);
            typed(&mut g, Subtype::Human);
            done(&mut g);
            assert_eq!(g.players[0].hand.len(), 2);
        }
        41161 => {
            let mut g = three();
            let a = make(&mut g, B, F, Creature);
            let b = make(&mut g, C, F, Creature);
            let s = spell(&mut g, c, vec![O(b)]);
            let r = reqs(&g, c.def.spell_effect.as_ref().unwrap(), A, Some(s), None);
            assert!(!r.is_empty());
            assert!(r.iter().all(|v| v.min_targets == 0));
            done(&mut g);
            assert_eq!(g.current_controller(a), Some(B));
            assert_eq!(g.current_controller(b), Some(A));
        }
        41173 => {
            let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
            g.turn.turn_number = 2;
            g.turn.active_player = A;
            g.turn.priority_player = Some(A);
            enter(&mut g, c);
            let t = typed(&mut g, Subtype::Elemental);
            let d = witness(Trigger::enters_battlefield_one_or_more(
                ObjectFilter::default().token(),
                None,
            ));
            g.create_object_from_definition(&d, A, F);
            step(&mut g, Step::BeginCombat);
            done(&mut g);
            attack(&mut g, t, A, B);
            done(&mut g);
            queued(&mut g);
            assert_eq!(tokens(&g).len(), 2);
            assert_eq!(g.stack.len(), 1, "single entry batch expected");
            done(&mut g);
            assert_eq!(g.players[0].life, 21);
        }
        41176 | 41179 => {
            let t = creature(&mut g, "Survivor", 4, 4);
            let x = creature(&mut g, "Doomed", 1, 1);
            let s = arrive(&mut g, c, vec![]);
            assert_eq!(g.stack.len(), 1);
            if c.id == 41176 {
                move_to(&mut g, x, G);
            } else {
                move_to(&mut g, s, G);
            }
            queued(&mut g);
            assert_eq!(g.stack.len(), 1);
            done(&mut g);
            sba(&mut g);
            assert_eq!(g.current_toughness(t), Some(3));
            assert_eq!(g.stack.len(), usize::from(c.id == 41179));
            if c.id == 41179 {
                done(&mut g);
                assert_eq!(g.current_toughness(t), Some(2));
            }
        }
        41180 => {
            enter(&mut g, c);
            stock(&mut g, A, L, 2);
            let v = make(&mut g, B, F, Creature);
            let w = make(&mut g, B, F, Creature);
            g.mark_damage(v, 4);
            g.add_counters(w, CounterType::MinusOneMinusOne, 3).unwrap();
            sba(&mut g);
            assert_eq!(g.players[1].graveyard.len(), 2);
            assert_eq!(g.stack.len(), 1);
            done(&mut g);
            assert_eq!(g.players[0].hand.len(), 1);
        }
        41195 => {
            enter(&mut g, c);
            let x = g.create_object_from_definition(
                &fixture("Isamaru, Hound of Konda", "isamaru-hound-of-konda"),
                A,
                G,
            );
            g.set_commander(x);
            g.player_mut(A).unwrap().add_commander(x);
            let t = make(&mut g, A, G, Creature);
            let k = key(&g, x);
            let j = key(&g, t);
            let rise = g.create_object_from_definition(
                &fixture("Rise of the Dark Realms", "rise-of-the-dark-realms"),
                A,
                S,
            );
            g.push_to_stack(StackEntry::new(rise, A));
            done(&mut g);
            assert_eq!(zone(&g, k), F);
            assert_eq!(zone(&g, j), F);
            assert_eq!(g.counter_count(now(&g, k), PLUS), 1);
            assert_eq!(g.counter_count(now(&g, j), PLUS), 0);
        }
        41208 => {
            let v = g.create_object_from_definition(
                &body(vec![Creature, Artifact])
                    .subtypes(vec![Subtype::Servo, Subtype::Thopter])
                    .build(),
                A,
                F,
            );
            enter(&mut g, c);
            assert_eq!(g.current_power(v), Some(3));
            assert_eq!(g.current_toughness(v), Some(4));
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.id {
        40671..=40782 => start(c),
        40801..=40995 => middle(c),
        40996..=41131 => more(c),
        41144..=41208 => end(c),
        _ => unreachable!(),
    }
}
