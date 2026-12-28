//! Compost through Coralhelm Chronicler. Use actual trigger and payment paths
//! where a ruling concerns a choice before resolution.
use super::myriad::{act, fund};
use super::*;
use CardType::{Artifact, Creature, Enchantment, Instant, Land};
use Target::{Object as O, Player as P};
use Zone::{Battlefield as BF, Graveyard as GY, Hand, Library};
use ironsmith::{
    Ability, AbilityKind, AttackTarget, AttackerDeclaration, ChooseSpec, CombatState,
    DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, ObjectKind, StackEntry,
    StaticAbility, Step, Subtype, Target, TriggerEvent, TriggerQueue, Until,
    ability::ProtectionFrom,
    compute_legal_actions,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, OrderContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
        TextInputContext, ViewCardsContext,
    },
    events::{DamageEvent, DamageTarget, EventCause},
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
const C: PlayerId = PlayerId(2);
#[derive(Default)]
struct Pick {
    no: bool,
    last: bool,
    select: Option<ObjectId>,
    look: usize,
    public: Vec<ObjectId>,
    target: Vec<Target>,
    ordered: bool,
    chooser: Option<PlayerId>,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, b: &BooleanContext) -> bool {
        !self.no && b.can_accept
    }
    fn decide_text(&mut self, _: &GameState, _: &TextInputContext) -> String {
        "Elf".into()
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        let choices: Vec<_> = c.options.iter().filter(|o| o.legal).collect();
        if let Some(o) = choices.iter().find(|o| o.description == "Elf") {
            return vec![o.index];
        }
        if self.last && c.max == 1 && !choices.is_empty() {
            return vec![choices.last().unwrap().index];
        }
        First.decide_options(g, c)
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.chooser = Some(c.player);
        let mut v: Vec<_> = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect();
        if let Some(x) = self.select
            && v.contains(&x)
        {
            return vec![x];
        }
        if self.last {
            v.reverse();
        }
        v.truncate(if self.no {
            c.min
        } else {
            c.max.unwrap_or(v.len())
        });
        v
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.target.is_empty() {
            First.decide_targets(g, c)
        } else {
            self.target.clone()
        }
    }
    fn decide_order(&mut self, _: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        self.ordered = c.private && c.player == A && c.items.len() == 3;
        c.items.iter().rev().map(|v| v.0).collect()
    }
    fn view_cards(&mut self, _: &GameState, _: PlayerId, cards: &[ObjectId], c: &ViewCardsContext) {
        if c.public {
            self.public.extend_from_slice(cards);
        } else {
            self.look = self.look.max(cards.len());
        }
    }
}
fn named(route: &str, name: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn probe(ty: CardType, n: u32) -> CardDefinition {
    let mut d = CardDefinitionBuilder::new(CardId::new(), format!("Test {n}")).card_types(vec![ty]);
    if ty != Land {
        d = d.mana_cost(ManaCost::from_generic(n));
    }
    if ty == Creature {
        d = d.power_toughness(PowerToughness::fixed(2, 5));
    }
    d.build()
}
fn put(g: &mut GameState, d: &CardDefinition, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, A, z)
}
fn add(g: &mut GameState, t: CardType, n: u32) -> ObjectId {
    put(g, &probe(t, n), BF)
}
fn body(g: &mut GameState, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(&probe(Creature, 2), p, BF)
}
fn settle(g: &mut GameState, d: &mut Pick) {
    resolve_stack_entry_with(g, d).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn pop(g: &mut GameState) {
    settle(g, &mut Pick::default());
}
fn effect(g: &mut GameState, s: ObjectId, p: PlayerId, e: Effect) {
    g.push_to_stack(StackEntry::ability(s, p, vec![e]));
    pop(g);
}
fn spell(g: &mut GameState, c: &Case, ts: Vec<Target>) {
    let id = put(g, &c.def, Zone::Stack);
    let req = requirements(g, c.def.spell_effect.as_ref().unwrap(), A, Some(id), None);
    let mut e = StackEntry::new(id, A).with_targets(ts);
    e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
    g.push_to_stack(e);
}
fn entry(g: &GameState, s: ObjectId, trig: bool, index: usize, ts: Vec<Target>) -> StackEntry {
    let (i, p) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Triggered(t) if trig => Some((i, t.effects)),
            AbilityKind::Activated(t) if !trig => Some((i, t.effects)),
            _ => None,
        })
        .nth(index)
        .unwrap();
    let o = g.object(s).unwrap();
    StackEntry::ability(s, A, p)
        .with_ability_index(i)
        .with_source_info(o.stable_id, o.name.to_string())
        .with_targets(ts)
}
fn ready(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==id))
}
fn offer(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
}
fn activate(g: &mut GameState, id: ObjectId, ts: Vec<Target>) {
    g.turn.priority_player = Some(A);
    let a = ready(g, id).unwrap();
    act(
        g,
        A,
        a,
        &mut Pick {
            target: ts,
            ..Default::default()
        },
    )
    .unwrap();
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut Pick::default()).unwrap();
}
fn pending(g: &mut GameState, x: ObjectId, n: usize) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == x);
    assert_eq!(q.entries.len(), n);
    stack(g, q);
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ObjectKind::Token)
        .collect()
}
fn enter(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let id = put(g, d, Hand);
    g.move_object_with_etb_processing(id, BF)
        .unwrap()
        .original
        .into_result()
        .unwrap()
        .new_id
}
fn sba(g: &mut GameState) {
    for _ in 0..6 {
        if !ironsmith::rules::state_based::apply_state_based_actions_with(g, &mut First).unwrap() {
            return;
        }
    }
    panic!("state-based actions did not finish")
}
fn early(c: &Case) {
    let g = &mut game();
    match c.id {
        12600 => {
            let s = put(g, &c.def, BF);
            let mut d = probe(Creature, 1);
            d.card.mana_cost = Some(ManaCost::from_symbols(vec![ManaSymbol::Black]));
            for z in [Hand, Library, Zone::Stack, BF] {
                let mut h = g.clone();
                put(&mut h, &probe(Artifact, 1), Library);
                let id = h.create_object_from_definition(&d, B, z);
                match z {
                    Hand => effect(&mut h, s, B, Effect::discard(1)),
                    Library => effect(&mut h, s, B, Effect::mill(1)),
                    Zone::Stack => {
                        h.push_to_stack(StackEntry::new(id, B));
                        effect(
                            &mut h,
                            s,
                            A,
                            Effect::counter(ChooseSpec::SpecificObject(id)),
                        );
                    }
                    _ => {
                        h.move_object_by_effect(id, GY).unwrap();
                    }
                }
                pending(&mut h, s, 1);
                pop(&mut h);
                assert_eq!(h.player(A).unwrap().hand.len(), 1);
            }
            let y = body(g, B);
            g.move_object_by_effect(y, GY).unwrap();
            pending(g, s, 0);
        }
        12601 => {
            for lands in 0..=2 {
                let mut h = g.clone();
                for i in 0..3 {
                    put(
                        &mut h,
                        &probe(if i < lands { Land } else { Artifact }, 1),
                        Library,
                    );
                }
                spell(&mut h, c, vec![P(A)]);
                pop(&mut h);
                let p = h.player(A).unwrap();
                let discarded: Vec<_> = p
                    .graveyard
                    .iter()
                    .copied()
                    .filter(|&x| {
                        h.current_has_card_type(x, Land) || h.current_has_card_type(x, Artifact)
                    })
                    .collect();
                assert_eq!(p.hand.len() + discarded.len(), 3);
                assert!(
                    discarded.len() == 2
                        || discarded.len() == 1 && h.current_has_card_type(discarded[0], Land)
                );
            }
        }
        12647 => {
            let s = put(g, &c.def, BF);
            let abs = [
                StaticAbility::flying(),
                StaticAbility::landwalk(Subtype::Island),
                StaticAbility::vigilance(),
                StaticAbility::protection(ProtectionFrom::Color(ironsmith::ColorSet::RED)),
                StaticAbility::protection(ProtectionFrom::Color(ironsmith::ColorSet::GREEN)),
            ];
            let mut ids = vec![];
            for i in 0..3 {
                let mut d = probe(Creature, 1);
                for j in 0..5 {
                    if j % 3 == i {
                        d.abilities.push(Ability::static_ability(abs[j].clone()));
                    }
                }
                ids.push(put(g, &d, BF));
            }
            g.push_to_stack(entry(g, s, true, 0, vec![]));
            pop(g);
            for &id in &ids {
                for a in &abs {
                    assert!(g.object_has_ability(id, a));
                }
            }
            g.effect_store.continuous_effects.cleanup_end_of_turn();
            g.refresh_continuous_state().unwrap();
            assert!(!g.object_has_ability(ids[1], &abs[0]));
        }
        12668 => {
            let mut d = c.def.clone();
            d.abilities.push(Ability::static_ability(
                StaticAbility::enters_with_counters(PLUS, 1),
            ));
            let x = enter(g, &d);
            assert_eq!(g.counter_count(x, PLUS), 1);
            let y = enter(g, &d);
            assert_eq!(g.counter_count(y, PLUS), 2);
        }
        12703 => {
            let x = body(g, A);
            let y = body(g, B);
            let s = put(g, &c.def, BF);
            g.refresh_continuous_state().unwrap();
            for i in [x, y] {
                assert!(g.object_has_ability(i, &StaticAbility::haste()));
            }
            g.move_object_by_effect(s, GY).unwrap();
            g.refresh_continuous_state().unwrap();
            assert!(!g.object_has_ability(y, &StaticAbility::haste()));
        }
        12705 => {
            for n in [2, 3] {
                let mut h = g.clone();
                let old = body(&mut h, B);
                for _ in 0..n {
                    add(&mut h, Artifact, 1);
                }
                spell(&mut h, c, vec![P(B)]);
                pop(&mut h);
                let new = body(&mut h, B);
                h.refresh_continuous_state().unwrap();
                let y = body(&mut h, A);
                attack(&mut h, y);
                h.turn.step = Some(Step::DeclareBlockers);
                for x in [old, new] {
                    assert_eq!(
                        ironsmith::combat_state::declare_blockers(
                            &h,
                            &mut h.combat.clone().unwrap(),
                            vec![(x, y)]
                        )
                        .is_ok(),
                        n == 2,
                        "metalcraft {n}, late {}",
                        x == new
                    );
                }
            }
        }
        12771 => {
            let y = g.create_object_from_definition(&probe(Artifact, 0), B, BF);
            spell(g, c, vec![O(y)]);
            pop(g);
            assert_eq!(g.current_controller(y), Some(A));
            assert_eq!(g.player(A).unwrap().energy_counters, 4);
        }
        12820 => {
            let mut cards = vec![];
            for i in 1..=3 {
                cards.push(put(g, &probe(Creature, i), Library));
            }
            spell(g, c, vec![]);
            let mut dm = Pick::default();
            settle(g, &mut dm);
            // The same public reveal is delivered to each viewer.
            assert!(cards.iter().all(|card| dm.public.contains(card)));
            assert!(dm.public.iter().all(|card| cards.contains(card)));
            assert!(
                g.player(A)
                    .unwrap()
                    .library
                    .iter()
                    .all(|&x| !g.physical_card_viewable_by(x, B))
            );
            assert_eq!(cards.len(), g.player(A).unwrap().library.len());
            assert!(dm.ordered, "no private library ordering decision");
        }
        _ => unreachable!(),
    }
}
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g.turn.turn_number = 2;
    g.turn.step = None;
    g
}
fn damage(g: &mut GameState, x: ObjectId, p: PlayerId) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    let ev = TriggerEvent::new_with_provenance(
        DamageEvent::with_cause(
            x,
            DamageTarget::Player(p),
            2,
            true,
            EventCause::combat_damage(x),
        ),
        Default::default(),
    );
    g.queue_trigger_event(ev.provenance(), ev);
}
fn attack(g: &mut GameState, x: ObjectId) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    g.remove_summoning_sickness(x);
    let mut q = TriggerQueue::new();
    let mut combat = CombatState::default();
    ironsmith::apply_attacker_declarations(
        g,
        &mut combat,
        &mut q,
        &[AttackerDeclaration {
            creature: x,
            target: AttackTarget::Player(B),
        }],
    )
    .unwrap();
    g.combat = Some(combat);
    stack(g, q);
}
fn end(g: &mut GameState) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::EndCombat);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    stack(g, q);
    for _ in 0..4 {
        if g.stack.is_empty() {
            break;
        }
        pop(g);
    }
    assert!(g.stack.is_empty());
}
fn combat(c: &Case) {
    let g = &mut three();
    match c.id {
        12662 => {
            let s = put(g, &c.def, BF);
            attack(g, s);
            pop(g);
            let first = tokens(g);
            assert_eq!(first.len(), 1);
            damage(g, first[0], C);
            pending(g, first[0], 1);
            pop(g);
            assert_eq!(tokens(g).len(), 2);
            end(g);
            assert_eq!(tokens(g).len(), 1);
            assert!(!g.battlefield.contains(&first[0]));
        }
        12748 => {
            for (i, d) in c.faces.iter().enumerate() {
                let mut h = g.clone();
                let s = put(&mut h, d, BF);
                attack(&mut h, s);
                pop(&mut h);
                h.move_object_by_effect(s, GY).unwrap();
                end(&mut h);
                h.turn.phase = Phase::NextMain;
                h.turn.step = None;
                h.mark_main_phase_started();
                let mut q = TriggerQueue::new();
                ironsmith::generate_and_queue_step_triggers(&mut h, &mut q);
                stack(&mut h, q);
                assert_eq!(h.stack.len(), 1);
                pop(&mut h);
                let pool = &h.player(A).unwrap().mana_pool;
                if i == 0 {
                    assert_eq!(pool.red, 1);
                } else {
                    assert_eq!(pool.colorless, 2);
                }
            }
        }
        12857 => {
            let x = put(g, &c.def, BF);
            for f in &c.faces {
                g.register_linked_face_definition(f);
            }
            let pilot = put(g, &named("serra-angel", "Serra Angel"), BF);
            g.remove_summoning_sickness(pilot);
            activate(g, x, vec![]);
            pop(g);
            assert!(g.current_is_creature(x));
            attack(g, x);
            pop(g);
            let y = g.move_object_by_effect(x, GY).unwrap();
            end(g);
            assert!(g.player(A).unwrap().graveyard.contains(&y));
            assert!(g.exile.is_empty());
        }
        12932 => {
            let x = put(g, &c.def, BF);
            fund(g, "3");
            for _ in 0..3 {
                put(g, &probe(Land, 1), Hand);
                put(g, &probe(Creature, 1), Library);
            }
            attack(g, x);
            pop(g);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 2);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            assert_eq!(g.player(A).unwrap().library.len(), 2);
        }
        13218 | 13219 => {
            let mut elf = probe(Creature, 2);
            elf.card.subtypes.push(Subtype::Elf);
            let x = put(g, &elf, BF);
            let mut kind = probe(Enchantment, 2);
            kind.card.card_types.push(CardType::Kindred);
            kind.card.subtypes.push(Subtype::Elf);
            put(g, &kind, BF);
            attack(g, x);
            spell(g, c, vec![O(x)]);
            let mut h = g.clone();
            effect(&mut h, x, A, Effect::prevent_all_damage(Until::EndOfTurn));
            pop(&mut h);
            assert_eq!(h.damage_on(x), 0);
            pop(g);
            assert_eq!(g.damage_on(x), 2);
        }
        _ => unreachable!(),
    }
}
fn control(c: &Case) {
    let g = &mut game();
    match c.id {
        12750 | 12751 => {
            for before in [false, true] {
                let mut h = g.clone();
                fund(&mut h, "4");
                let extra = put(&mut h, &probe(Artifact, 1), Hand);
                if before {
                    let a = offer(&h, extra).unwrap();
                    act(&mut h, A, a, &mut First).unwrap();
                    let s = h.stack[0].object_id;
                    let src = h.new_object_id();
                    effect(
                        &mut h,
                        src,
                        B,
                        Effect::counter(ChooseSpec::SpecificObject(s)),
                    );
                    assert!(h.stack.is_empty());
                }
                let s = put(&mut h, &c.def, BF);
                let id = put(&mut h, &probe(Creature, 1), GY);
                activate(&mut h, s, vec![O(id)]);
                if !before {
                    let mut declined = h.clone();
                    settle(
                        &mut declined,
                        &mut Pick {
                            no: true,
                            ..Default::default()
                        },
                    );
                    declined.turn.priority_player = Some(A);
                    assert!(declined.stack.is_empty() && offer(&declined, id).is_none());
                    assert!(offer(&declined, extra).is_some());
                }
                pop(&mut h);
                assert_eq!(h.stack.len(), usize::from(!before));
                if !before {
                    pop(&mut h);
                    h.turn.priority_player = Some(A);
                    assert!(offer(&h, extra).is_none());
                }
            }
        }
        12935 => {
            put(g, &c.def, BF);
            put(g, &named("kess-dissident-mage", "Kess, Dissident Mage"), BF);
            let d = CardDefinitionBuilder::new(CardId::new(), "Replay")
                .card_types(vec![Instant])
                .mana_cost(ManaCost::from_generic(10))
                .with_spell_effect(vec![Effect::gain_life(1)])
                .build();
            let id = put(g, &d, GY);
            assert!(offer(g, id).is_none());
            put(g, &probe(Artifact, 10), GY);
            let a = offer(g, id).expect("pay with other evidence");
            act(g, A, a, &mut First).unwrap();
            assert_eq!(g.exile.len(), 1);
            assert_eq!(g.stack.len(), 1);
        }
        12937 => {
            put(g, &c.def, BF);
            put(g, &probe(Artifact, 10), GY);
            let mut d = probe(Creature, 6);
            d.additional_cost = ironsmith::TotalCost::from_cost(ironsmith::costs::Cost::life(3));
            let id = put(g, &d, Hand);
            let mut h = g.clone();
            h.player_mut(A).unwrap().life = 2;
            assert!(offer(&h, id).is_none());
            let a = offer(g, id).unwrap();
            act(g, A, a, &mut First).unwrap();
            assert_eq!(g.player(A).unwrap().life, 17);
            assert_eq!(g.exile.len(), 1);
        }
        13117 | 13119 => {
            let s = enter(g, &c.def);
            assert!(g.battlefield.contains(&s));
            let t = put(g, &probe(Creature, 1), Hand);
            let blocked = g.object(t).unwrap().stable_id;
            let receipt = g.move_object_with_etb_processing(t, BF).unwrap();
            assert!(!receipt.pending);
            assert!(
                g.exile
                    .contains(&g.find_object_by_stable_id(blocked).unwrap())
            );
            put(
                g,
                &named("muldrotha-the-gravetide", "Muldrotha, the Gravetide"),
                BF,
            );
            let id = put(g, &probe(Creature, 1), GY);
            let key = g.object(id).unwrap().stable_id;
            fund(g, "1");
            let a = offer(g, id).unwrap();
            act(g, A, a, &mut First).unwrap();
            pop(g);
            assert!(
                g.battlefield
                    .contains(&g.find_object_by_stable_id(key).unwrap())
            );
        }
        13278 => {
            put(g, &c.def, BF);
            let d = CardDefinitionBuilder::new(CardId::new(), "Kicked")
                .card_types(vec![Artifact])
                .mana_cost(ManaCost::from_generic(2))
                .kicker_mana(ManaCost::from_generic(3))
                .build();
            let x = put(g, &d, Zone::Stack);
            let mut paid = ironsmith::OptionalCostsPaid::from_costs(&d.optional_costs);
            paid.pay_times(0, 1);
            g.object_mut(x).unwrap().optional_costs_paid = paid.clone();
            g.push_to_stack(StackEntry::new(x, A).with_optional_costs_paid(paid));
            let total = ManaCost::from_generic(2).add_generic(
                d.optional_costs[0]
                    .cost
                    .mana_cost()
                    .unwrap()
                    .generic_mana_total(),
            );
            let price = |g: &GameState| {
                ironsmith::decision::calculate_effective_mana_cost(
                    g,
                    A,
                    g.object(x).unwrap(),
                    &total,
                )
                .mana_value()
            };
            assert_eq!(price(g), 5);
            for _ in 0..6 {
                put(g, &named("stone-calendar", "Stone Calendar"), BF);
            }
            assert_eq!(price(g), 0);
            for _ in 0..2 {
                put(
                    g,
                    &named("sphere-of-resistance", "Sphere of Resistance"),
                    BF,
                );
            }
            assert_eq!(price(g), 1);
            assert_eq!(
                ironsmith::UnifiedObjectSnapshot::from_object_id(g, x)
                    .unwrap()
                    .mana_value(),
                2
            );
        }
        _ => unreachable!(),
    }
}
fn permanent(c: &Case) {
    let g = &mut game();
    match c.id {
        12876 => {
            for n in [5, 6] {
                let mut h = g.clone();
                let s = put(&mut h, &c.def, BF);
                h.add_counters(s, CounterType::Quest, n).unwrap();
                enter(&mut h, &probe(Artifact, 1));
                pending(&mut h, s, 1);
                h.move_object_by_effect(s, GY).unwrap();
                pop(&mut h);
                assert_eq!(tokens(&h).len(), if n == 5 { 1 } else { 2 });
            }
        }
        12940 => {
            let s = put(g, &c.def, BF);
            let mut keys = vec![];
            for p in [A, B] {
                let x = body(g, p);
                keys.push((p, g.object(x).unwrap().stable_id));
                effect(g, s, A, Effect::put_counters(PLUS, 1, ChooseSpec::SpecificObject(s)));
                let mut q = TriggerQueue::new();
                try_drain_pending_trigger_events(g, &mut q).unwrap();
                q.entries.retain(|e| e.source == s);
                assert_eq!(q.entries.len(), 1);
                put_triggers_on_stack_with_dm(
                    g,
                    &mut q,
                    &mut Pick {
                        target: vec![O(x)],
                        ..Default::default()
                    },
                )
                .unwrap();
                pop(g);
                assert!(!g.battlefield.contains(&x));
            }
            let destroyer = g.new_object_id();
            effect(g, destroyer, A, Effect::destroy(ChooseSpec::SpecificObject(s)));
            for (p, key) in keys {
                let x = g.find_object_by_stable_id(key).unwrap();
                assert!(g.battlefield.contains(&x));
                assert_eq!(g.current_controller(x), Some(p));
            }
        }
        13044 => {
            let s = put(g, &c.def, BF);
            put(g, &probe(Land, 0), GY);
            g.push_to_stack(entry(g, s, true, 0, vec![]));
            pop(g);
            let child = tokens(g)[0];
            for ty in [Creature, Artifact] {
                put(g, &probe(ty, 2), GY);
                g.refresh_continuous_state().unwrap();
                assert_eq!(g.current_power(child), g.current_power(s));
                assert_eq!(g.current_toughness(child), g.current_toughness(s));
            }
            assert_eq!(g.current_power(child), Some(3));
        }
        13069 => {
            let x = put(g, &c.def, BF);
            g.push_to_stack(entry(g, x, false, 0, vec![O(x)]));
            pop(g);
            sba(g);
            assert!(g.battlefield.contains(&x));
            assert_eq!(g.counter_count(x, PLUS), 1);
            assert_eq!(g.current_toughness(x), Some(1));
        }
        13080 => {
            let x = body(g, A);
            let s = enter(g, &c.def);
            pending(g, s, 1);
            assert_eq!(g.stack[0].targets, vec![O(x)]);
            pop(g);
            assert_eq!(g.counter_count(x, CounterType::MinusOneMinusOne), 1);
        }
        13108 => {
            for n in [2, 3] {
                let mut h = g.clone();
                let mut d = probe(Artifact, n);
                d.abilities
                    .push(Ability::static_ability(StaticAbility::indestructible()));
                let x = put(&mut h, &d, BF);
                spell(&mut h, c, vec![O(x)]);
                pop(&mut h);
                assert!(h.battlefield.contains(&x));
                assert_eq!(tokens(&h).len(), usize::from(n == 2));
            }
        }
        13198 | 13199 => {
            for delirium in [false, true] {
                let mut h = g.clone();
                if delirium {
                    put(&mut h, &probe(Land, 0), GY);
                }
                let t = vec![
                    O(add(&mut h, Artifact, 2)),
                    O(add(&mut h, Creature, 3)),
                    O(add(&mut h, Enchantment, 4)),
                ];
                spell(&mut h, c, t);
                pop(&mut h);
                assert_eq!(tokens(&h).len(), usize::from(delirium));
                if delirium {
                    assert_eq!(h.current_power(tokens(&h)[0]), Some(9));
                }
            }
        }
        13269 => {
            let s = put(g, &c.def, BF);
            g.push_to_stack(entry(g, s, false, 0, vec![P(B)]));
            put(g, &named("wall-of-omens", "Wall of Omens"), BF);
            for _ in 0..4 {
                g.create_object_from_definition(&probe(Artifact, 1), B, Library);
            }
            pop(g);
            assert_eq!(g.player(B).unwrap().graveyard.len(), 2);
        }
        _ => unreachable!(),
    }
}
fn aura(c: &Case) {
    let g = &mut game();
    let x = put(g, &named("grizzly-bears", "Grizzly Bears"), BF);
    let id = put(g, &c.def, Hand);
    let key = g.object(id).unwrap().stable_id;
    let price = c.def.card.mana_cost.as_ref().unwrap();
    for pip in price.pips() {
        let (m, n) = match pip[0] {
            ManaSymbol::Generic(k) => (ManaSymbol::Colorless, u32::from(k)),
            m => (m, 1),
        };
        g.player_mut(A).unwrap().mana_pool.add(m, n);
    }
    assert!(!g.is_tapped(x));
    let a = offer(g, id).unwrap();
    act(
        g,
        A,
        a,
        &mut Pick {
            target: vec![O(x)],
            ..Default::default()
        },
    )
    .unwrap();
    pop(g);
    let s = g.find_object_by_stable_id(key).unwrap();
    assert!(g.battlefield.contains(&s));
    sba(g);
    assert!(g.battlefield.contains(&s));
    match c.id {
        13115 | 13184 => {
            g.tap(x);
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Untap);
            ironsmith::turn::execute_untap_step(g);
            assert!(g.is_tapped(x));
            effect(g, x, A, Effect::untap(ChooseSpec::SpecificObject(x)));
            assert!(!g.is_tapped(x));
            assert!(g.battlefield.contains(&s));
        }
        13189 => {
            pending(g, s, 1);
            pop(g);
            assert!(g.is_suspected(x));
            g.move_object_by_effect(s, GY).unwrap();
            assert!(g.is_suspected(x));
            let y = g.move_object_by_effect(x, Hand).unwrap();
            assert!(!g.is_suspected(y));
        }
        13203 => {
            assert_eq!(
                (g.current_power(x), g.current_toughness(x)),
                (Some(3), Some(5))
            );
            attack(g, x);
            g.turn.step = Some(Step::DeclareBlockers);
            fund(g, "w");
            activate(g, s, vec![]);
            pop(g);
            assert_eq!(
                (g.current_power(x), g.current_toughness(x)),
                (Some(2), Some(2))
            );
            assert!(
                g.player(A)
                    .unwrap()
                    .hand
                    .contains(&g.find_object_by_stable_id(key).unwrap())
            );
        }
        _ => unreachable!(),
    }
}
fn war(c: &Case) {
    for tapped in [false, true] {
        let g = &mut three();
        let s = put(g, &c.def, BF);
        if tapped {
            g.tap(s);
        }
        let x = body(g, B);
        let y = body(g, C);
        damage(g, x, A);
        if c.id == 13164 {
            damage(g, y, A);
        }
        pending(g, s, if c.id == 13164 { 2 } else { 1 });
        let n = g.stack.len();
        assert!(g.stack.iter().all(|e| e.controller == A));
        pop(g);
        let first = g.current_controller(s).unwrap();
        assert_ne!(first, A);
        assert_eq!(g.is_tapped(s), tapped);
        if n == 2 {
            pop(g);
            assert_ne!(g.current_controller(s), Some(first));
            assert_ne!(g.current_controller(s), Some(A));
        } else {
            assert_eq!(first, B);
            damage(g, y, A);
            pending(g, s, 0);
            damage(g, y, B);
            pending(g, s, 1);
            pop(g);
            assert_eq!(g.current_controller(s), Some(C));
        }
    }
}
fn choices(c: &Case) {
    let g = &mut game();
    match c.id {
        12700 | 12701 => {
            let s = put(g, &c.def, BF);
            let x = body(g, A);
            put(g, &probe(Artifact, 1), Library);
            let p = g
                .current_abilities(s)
                .unwrap()
                .into_iter()
                .find_map(|a| {
                    if let AbilityKind::Triggered(t) = a.kind {
                        Some(t.effects)
                    } else {
                        None
                    }
                })
                .unwrap();
            let legal = |g: &GameState| {
                requirements(g, &p, A, Some(s), Some(&[0]))
                    .iter()
                    .any(|r| r.legal_targets.contains(&O(x)))
            };
            assert!(!legal(g));
            g.add_counters(x, PLUS, 1).unwrap();
            assert!(legal(g));
            let hit = c.id == 12700;
            let e = entry(g, s, true, 0, if hit { vec![O(x)] } else { vec![] })
                .with_chosen_modes(Some(if hit { vec![0, 1, 2] } else { vec![1, 2] }));
            g.push_to_stack(e);
            let y = body(g, A);
            let aura = put(g, &named("holy-strength", "Holy Strength"), BF);
            let gear = put(g, &named("short-sword", "Short Sword"), BF);
            for a in [aura, gear] {
                assert!(g.attach_object_to_target(a, AttachmentTarget::Object(y)));
            }
            if hit {
                g.move_object_by_effect(x, GY).unwrap();
            }
            g.refresh_continuous_state().unwrap();
            assert_eq!(g.object(y).unwrap().attachments.len(), 2);
            pop(g);
            assert_eq!(g.player(A).unwrap().hand.len(), usize::from(!hit));
            assert_eq!(tokens(g).len(), usize::from(!hit));
        }
        12993 => {
            let s = put(g, &c.def, BF);
            g.player_mut(A).unwrap().energy_counters = 2;
            activate(g, s, vec![]);
            assert!(g.stack[0].targets.is_empty());
            let x = body(g, B);
            let y = body(g, B);
            settle(
                g,
                &mut Pick {
                    select: Some(x),
                    ..Default::default()
                },
            );
            for v in [x, y] {
                effect(
                    g,
                    v,
                    B,
                    Effect::deal_damage(2, ChooseSpec::SpecificPlayer(A)),
                );
                assert_eq!(g.player(A).unwrap().life, if v == x { 20 } else { 18 });
            }
        }
        13017 => {
            for _ in 0..5 {
                put(g, &probe(Artifact, 2), Library);
            }
            add(g, Land, 0);
            spell(g, c, vec![]);
            add(g, Land, 0);
            add(g, Land, 0);
            let mut dm = Pick::default();
            settle(g, &mut dm);
            assert_eq!(dm.look, 3);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        13025 => {
            let x = body(g, B);
            let y = body(g, B);
            let low =
                g.create_object_from_definition(&named("llanowar-elves", "Llanowar Elves"), B, BF);
            for chosen in [x, y] {
                let mut h = g.clone();
                spell(&mut h, c, vec![P(B)]);
                let mut dm = Pick {
                    select: Some(chosen),
                    ..Default::default()
                };
                settle(&mut h, &mut dm);
                assert_eq!(dm.chooser, Some(B));
                assert!(!h.battlefield.contains(&chosen));
                assert!(h.battlefield.contains(&low));
                assert_eq!(h.player(B).unwrap().graveyard.len(), 1);
            }
        }
        13176 => {
            let x = body(g, A);
            let y = body(g, A);
            let id = put(g, &c.def, Hand);
            fund(g, "2w");
            let a = offer(g, id).unwrap();
            act(g, A, a, &mut First).unwrap();
            pop(g);
            for i in [x, y] {
                assert_eq!(g.counter_count(i, CounterType::Shield), 1);
            }
        }
        13222 => {
            let x = put(g, &c.def, BF);
            fund(g, "4");
            activate(g, x, vec![]);
            assert!(g.stack[0].targets.is_empty());
            let a = put(g, &probe(Artifact, 4), Hand);
            let key = g.object(a).unwrap().stable_id;
            pop(g);
            assert!(
                g.battlefield
                    .contains(&g.find_object_by_stable_id(key).unwrap())
            );
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "early" => early(c),
        "combat" => combat(c),
        "control" => control(c),
        "permanent" => permanent(c),
        "aura" => aura(c),
        "war" => war(c),
        "choices" => choices(c),
        _ => unreachable!(),
    }
}
