//! Cyclonus through Darksteel Axe.
use super::myriad::{act, fund};
use super::*;
use CardType::{Artifact, Creature, Instant, Land};
use Target::{Object as O, Player as P};
use Zone::{Battlefield as BF, Graveyard as GY, Hand, Library};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, ChooseSpec, CombatState, DecisionMaker, Effect,
    LegalAction, ManaCost, ObjectKind, StackEntry, StaticAbility, Step, Subtype, Target,
    TriggerQueue, compute_legal_actions,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, OrderContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
        TextInputContext, ViewCardsContext,
    },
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
    seats: Vec<PlayerId>,
    prices: Vec<ObjectId>,
    optional: bool,
    last: bool,
    select: Option<ObjectId>,
    returned: Option<ironsmith::ids::StableId>,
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
        "Opt".into()
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        let choices: Vec<_> = c.options.iter().filter(|o| o.legal).collect();
        if let Some(k) = self.returned
            && let Some(o) = choices.iter().find(|o| {
                o.object_id
                    .and_then(|id| g.object(id))
                    .is_some_and(|o| o.stable_id == k)
            })
        {
            return vec![o.index];
        }
        if self.no && c.min == 0 {
            return vec![];
        }
        if let Some(o) = choices.iter().find(|o| {
            o.description == "Confirm payment"
                || (c.description == "Choose what to copy as this permanent enters"
                    && o.object_id.is_some())
        }) {
            return vec![o.index];
        }
        if let Some(o) = choices
            .iter()
            .find(|o| o.description.eq_ignore_ascii_case("creature"))
        {
            return vec![o.index];
        }
        if self.last && c.max == 1 && !choices.is_empty() {
            return vec![choices.last().unwrap().index];
        }
        if self.optional && c.min == 0 && !choices.is_empty() {
            return vec![choices[0].index];
        }
        First.decide_options(g, c)
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if !self.prices.is_empty() && self.seats.len() < self.prices.len() {
            assert_eq!(g.turn_store.turn_history.completed_die_roll_count(A), 0);
            assert!(self.prices.iter().all(|id| g.battlefield.contains(id)));
            self.seats.push(c.player);
            return vec![self.prices[self.seats.len() - 1]];
        }
        self.chooser = Some(c.player);
        let mut v: Vec<_> = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect();
        if let Some(k) = self.returned
            && let Some(x) = g.find_object_by_stable_id(k)
            && v.contains(&x)
        {
            return vec![x];
        }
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
        } else if self.target.len() > 1 && c.requirements.len() == 1 {
            // A target dependent on another is requested separately.
            self.target.iter().copied()
                .filter(|target| c.requirements[0].legal_targets.contains(target))
                .take(1).collect()
        } else {
            self.target.clone()
        }
    }
    fn decide_order(&mut self, _: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        self.ordered = true;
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
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g.turn.turn_number = 2;
    g.turn.step = None;
    g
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
fn step(g: &mut GameState) {
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::End);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    stack(g, q);
}
fn printed(g: &mut GameState, s: ObjectId, trig: bool, n: usize, targets: Vec<Target>) {
    g.push_to_stack(entry(g, s, trig, n, targets));
    pop(g)
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn attach(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    g.refresh_continuous_state().unwrap();
}
use ironsmith::{
    Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    special_actions::perform_activate_mana_ability,
};
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn sub(g: &mut GameState, t: Subtype) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Creature])
        .subtypes(vec![t])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    put(g, &d, BF)
}
fn play(g: &mut GameState, x: ObjectId, dm: &mut Pick) {
    g.turn.priority_player = Some(A);
    let a = offer(g, x).expect("spell available");
    act(g, A, a, dm).unwrap();
}
fn mana(g: &mut GameState, s: ObjectId, last: bool) {
    let a = compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter_map(|a| match a {
            LegalAction::ActivateManaAbility {
                source,
                ability_index,
            } if source == s => Some(ability_index),
            _ => None,
        })
        .last()
        .expect("mana ability");
    perform_activate_mana_ability(
        g,
        A,
        s,
        a,
        &mut Pick {
            last,
            ..Default::default()
        },
    )
    .unwrap();
}
fn stage(g: &mut GameState, step: Step) {
    g.turn.phase = match step {
        Step::Upkeep => Phase::Beginning,
        _ => Phase::Combat,
    };
    g.turn.step = Some(step);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    stack(g, q);
}
fn die(g: &mut GameState, id: ObjectId) {
    g.move_object_by_effect(id, GY).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn copy(g: &mut GameState, d: &CardDefinition, id: ObjectId) -> ObjectId {
    let x = put(g, d, Hand);
    let k = g.object(x).unwrap().stable_id;
    let receipt = g
        .move_object_with_etb_processing_with_dm(
            x,
            BF,
            &mut Pick {
                select: Some(id),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(!receipt.pending);
    let s = g.find_object_by_stable_id(k).unwrap();
    assert_eq!(g.current_name(s), g.current_name(id));
    s
}
fn destroy(g: &mut GameState, x: ObjectId) {
    effect(g, x, A, Effect::destroy(ChooseSpec::SpecificObject(x)));
}
fn cyclops(c: &Case) {
    let g = &mut game();
    match c.id {
        14989 => {
            for d in &c.faces {
                g.register_linked_face_definition(d);
            }
            let s = put(g, &c.faces[1], BF);
            g.add_counters(s, PLUS, 3).unwrap();
            change(
                g,
                s,
                Modification::AddAbility(StaticAbility::double_strike()),
            );
            put(g, &probe(Land, 1), Library);
            attack(g, s);
            for first in [true, false] {
                let t = g.combat.clone().unwrap();
                g.turn.step = Some(Step::CombatDamage);
                let events = ironsmith::game_loop::execute_combat_damage_step(g, &t, first);
                let mut q = TriggerQueue::new();
                ironsmith::game_loop::queue_combat_damage_triggers(g, &events, &mut q);
                try_drain_pending_trigger_events(g, &mut q).unwrap();
                q.entries.retain(|e| e.source == s);
                assert_eq!(q.entries.len(), 1);
                stack(g, q);
                pop(g);
                assert_eq!(
                    g.current_name(s).unwrap(),
                    c.faces[usize::from(!first)].card.name
                );
                assert!(g.object_has_ability(s, &StaticAbility::double_strike()));
                assert_eq!(g.combat.as_ref().unwrap().attackers[0].creature, s);
            }
        }
        15001 => {
            let x = put(g, &c.def, BF);
            let land = put(g, &named("forest", "Forest"), BF);
            let s = put(
                g,
                &named("vesuvan-shapeshifter", "Vesuvan Shapeshifter"),
                Zone::Stack,
            );
            let key = g.object(s).unwrap().stable_id;
            g.push_to_stack(StackEntry::new(s, A));
            settle(
                g,
                &mut Pick {
                    select: Some(x),
                    optional: true,
                    ..Default::default()
                },
            );
            let s = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(
                g.current_name(s),
                g.current_name(x),
                "copy not established via permanent spell resolution"
            );
            let k = g.object(s).unwrap().stable_id;
            die(g, s);
            pending(g, s, 1);
            pop(g);
            assert!(g.current_has_subtype(land, Subtype::Swamp));
            assert!(g.exile.contains(&g.find_object_by_stable_id(k).unwrap()));
        }
        15003 | 15004 => {
            for zone in [Hand, Zone::Stack, BF] {
                let g = &mut game();
                let s = put(g, &c.def, zone);
                let k = g.object(s).unwrap().stable_id;
                die(g, s);
                assert!(
                    g.player(A)
                        .unwrap()
                        .graveyard
                        .contains(&g.find_object_by_stable_id(k).unwrap())
                );
                pending(g, s, usize::from(zone == BF));
                if zone == BF {
                    pop(g);
                    assert!(g.exile.contains(&g.find_object_by_stable_id(k).unwrap()));
                }
            }
        }
        15006 | 15007 => {
            let s = put(g, &c.def, BF);
            let a = put(g, &named("forest", "Forest"), BF);
            let b = put(g, &named("island", "Island"), BF);
            let unrelated = add(g, Land, 1);
            let m = CounterType::Mire;
            g.add_counters(unrelated, m.clone(), 1).unwrap();
            stage(g, Step::Upkeep);
            fund(g, "4");
            for x in [a, b] {
                g.untap(s);
                activate(g, s, vec![O(x)]);
                pop(g);
                assert!(g.current_has_subtype(x, Subtype::Swamp));
            }
            g.add_counters(a, m.clone(), 1).unwrap();
            die(g, s);
            for x in [a, b] {
                assert!(g.current_has_subtype(x, Subtype::Swamp));
            }
            pending(g, s, 1);
            pop(g);
            for id in [a, b] {
                g.next_turn();
                g.next_turn();
                stage(g, Step::Upkeep);
                assert_eq!(g.stack.len(), 1);
                settle(
                    g,
                    &mut Pick {
                        select: Some(id),
                        ..Default::default()
                    },
                );
                assert_eq!(g.counter_count(id, m.clone()), 0);
                assert!(!g.current_has_subtype(id, Subtype::Swamp));
                assert_eq!(g.counter_count(unrelated, m.clone()), 1);
            }
        }
        15009 => {
            let y = body(g, B);
            let x = put(g, &probe(Instant, 2), GY);
            let s = enter(g, &c.def);
            pending(g, s, 1);
            let mut h = g.clone();
            h.move_object_by_effect(x, Hand).unwrap();
            pop(&mut h);
            assert_eq!(h.damage_on(y), 0);
            put(g, &probe(CardType::Sorcery, 2), GY);
            pop(g);
            assert_eq!(g.damage_on(y), 2);
        }
        15017 => {
            let s = put(g, &c.def, BF);
            let x = g.create_object_from_definition(&c.def, B, BF);
            let y = body(g, A);
            let n = g.current_power(x).unwrap();
            fund(g, "rgw");
            activate(g, s, vec![]);
            die(g, s);
            pop(g);
            assert_eq!(g.current_power(x), Some(n + 3));
            assert_eq!(g.current_power(y), Some(2));
        }
        15079 | 15080 | 15083 => {
            let y = body(g, A);
            let s = copy(g, &c.def, y);
            let w = g.create_object_from_definition(
                &CardDefinitionBuilder::new(CardId::new(), "Walker")
                    .card_types(vec![CardType::Planeswalker])
                    .loyalty(5)
                    .build(),
                B,
                BF,
            );
            g.player_mut(B).unwrap().life = 25;
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            let mut q = TriggerQueue::new();
            ironsmith::apply_attacker_declarations(
                &mut g.clone(),
                &mut CombatState::default(),
                &mut q,
                &[AttackerDeclaration {
                    creature: s,
                    target: AttackTarget::Planeswalker(w),
                }],
            )
            .unwrap();
            assert!(q.entries.is_empty());
            attack(g, s);
            assert_eq!(g.counter_count(s, PLUS), 0);
            g.player_mut(B).unwrap().life = 14;
            pop(g);
            assert_eq!(g.turn.step, Some(Step::DeclareAttackers));
            assert_eq!(g.counter_count(s, PLUS), 1);
        }
        15084 => {
            for upkeep in [false, true] {
                let g = &mut game();
                let s = put(g, &c.def, BF);
                put(g, &probe(Land, 1), Library);
                if upkeep {
                    stage(g, Step::Upkeep);
                    pop(g);
                } else {
                    effect(g, s, A, Effect::sacrifice_source());
                }
                assert!(!g.battlefield.contains(&s));
                pending(g, s, 1);
                pop(g);
                assert_eq!(life(g, A), 22);
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
            }
        }
        15111 => {
            let x = body(g, A);
            let y = body(g, A);
            let s = put(g, &c.def, BF);
            attach(g, s, x);
            fund(g, "1w");
            activate(g, s, vec![]);
            pop(g);
            attach(g, s, y);
            assert_eq!(g.counter_count(y, PLUS), 0);
            assert_eq!(g.counter_count(x, PLUS), 1);
            die(g, s);
            assert_eq!(g.counter_count(x, PLUS), 1);
        }
        15134 => {
            let s = put(g, &c.def, BF);
            fund(g, "2w");
            activate(g, s, vec![]);
            pop(g);
            die(g, s);
            for n in 1..=2 {
                let x = body(g, A);
                attack(g, x);
                pop(g);
                assert_eq!(tokens(g).len(), 2 * n);
                assert_eq!(g.combat.as_ref().unwrap().attackers.len(), 3);
                g.combat = None;
            }
        }
        _ => unreachable!(),
    }
}
fn damp(c: &Case) {
    let g = &mut game();
    match c.id {
        15151 | 15152 => {
            use ironsmith::special_actions::SpecialAction;
            let s = put(g, &c.def, BF);
            body(g, B);
            let ignore = |g: &GameState| {
                compute_legal_actions(g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::SpecialAction(SpecialAction::IgnoreSourceEffect{source_id,..})if *source_id==s))
            };
            assert!(ignore(g).is_none());
            let victim = body(g, A);
            body(g, A);
            let x = put(g, &probe(Creature, 1), Hand);
            fund(g, "1");
            assert!(offer(g, x).is_none());
            let mut h = g.clone();
            h.push_to_stack(StackEntry::ability(s, B, vec![Effect::draw(1)]));
            let a = ignore(&h).unwrap();
            act(
                &mut h,
                A,
                a,
                &mut Pick {
                    select: Some(victim),
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(h.stack.len(), 1);
            assert!(!h.battlefield.contains(&victim));
            h.stack.clear();
            h.turn.priority_player = Some(A);
            assert!(ignore(&h).is_none());
            assert!(offer(&h, x).is_some());
        }
        15153 | 15154 => {
            let s = put(g, &c.def, BF);
            let x = put(g, &named("ornithopter", "Ornithopter"), BF);
            let y = add(g, Artifact, 1);
            let z = body(g, A);
            for id in [x, y, z] {
                g.tap(id);
            }
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Untap);
            ironsmith::turn::execute_untap_step(g);
            assert_ne!(g.is_tapped(x), g.is_tapped(y));
            assert!(!g.is_tapped(z));
            let t = if g.is_tapped(x) { x } else { y };
            effect(g, s, A, Effect::untap(ChooseSpec::SpecificObject(t)));
            assert!(!g.is_tapped(t));
        }
        15159 => {
            put(g, &c.def, BF);
            put(g, &named("contamination", "Contamination"), BF);
            let x = put(g, &named("ancient-tomb", "Ancient Tomb"), BF);
            for last in [false, true] {
                let mut h = g.clone();
                mana(&mut h, x, last);
                let p = &h.player(A).unwrap().mana_pool;
                assert_eq!(p.total(), 1);
                assert_eq!(p.black, 1);
                assert_eq!(life(&h, A), 18);
            }
        }
        15171 => {
            let x = body(g, A);
            let y = body(g, A);
            let s = put(g, &named("holy-strength", "Holy Strength"), BF);
            attach(g, s, x);
            put(g, &c.def, BF);
            change(g, s, Modification::AddCardTypes(vec![Artifact]));
            assert!(g.current_has_subtype(s, Subtype::Equipment));
            assert_eq!(g.current_power(x), Some(4));
            fund(g, "1");
            activate(g, s, vec![O(y)]);
            pop(g);
            assert_eq!(g.current_power(x), Some(2));
            assert_eq!(g.current_power(y), Some(4));
            change(g, y, Modification::RemoveCardTypes(vec![Creature]));
            sba(g);
            assert!(!g.battlefield.contains(&s));
        }
        _ => unreachable!(),
    }
}
fn dead(c: &Case) {
    let g = &mut game();
    let prot = c.id == 15179;
    let d = if prot {
        named("white-knight", "White Knight")
    } else {
        named("grizzly-bears", "Grizzly Bears")
    };
    let x = put(g, &d, GY);
    let k = g.object(x).unwrap().stable_id;
    let s = put(g, &c.def, Hand);
    let sk = g.object(s).unwrap().stable_id;
    fund(g, "1b");
    play(
        g,
        s,
        &mut Pick {
            target: vec![O(x)],
            ..Default::default()
        },
    );
    pop(g);
    let src = g.find_object_by_stable_id(sk).unwrap();
    pending(g, src, 1);
    pop(g);
    let now = g.find_object_by_stable_id(k).unwrap();
    assert!(g.battlefield.contains(&now) && g.is_tapped(now));
    if prot {
        sba(g);
        assert!(!g.battlefield.contains(&src));
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(g, &mut q).unwrap();
        assert_eq!(q.entries.len(), 1);
        stack(g, q);
        pop(g);
        assert!(!g.battlefield.contains(&now));
    } else {
        assert_eq!(
            g.object(src).unwrap().attached_to,
            Some(AttachmentTarget::Object(now))
        );
        assert_eq!(g.current_power(now), Some(3));
        if c.id == 15180 {
            let y = body(g, A);
            let mover = put(g, &named("crown-of-the-ages", "Crown of the Ages"), BF);
            fund(g, "4");
            activate(g, mover, vec![O(src)]);
            settle(
                g,
                &mut Pick {
                    select: Some(y),
                    ..Default::default()
                },
            );
            assert_eq!(
                g.object(src).unwrap().attached_to,
                Some(AttachmentTarget::Object(now))
            );
        } else {
            // A second copy of the Aura's battlefield abilities on the same creature.
            let second = put(g, &c.def, BF);
            attach(g, second, now);
            assert_eq!(g.current_power(now), Some(4));
            fund(g, "1b");
            stage(g, Step::Upkeep);
            assert_eq!(g.stack.len(), 2);
            settle(
                g,
                &mut Pick {
                    no: true,
                    ..Default::default()
                },
            );
            assert!(g.is_tapped(now));
            pop(g);
            assert!(!g.is_tapped(now));
        }
    }
}
fn calamity(c: &Case) {
    let g = &mut game();
    let cards = match c.id {
        15205 => vec![probe(Land, 0), probe(Creature, 2)],
        15209 => vec![named("holy-strength", "Holy Strength"), probe(Creature, 2)],
        15210 => vec![probe(Creature, 8), probe(Creature, 6)],
        15211 => vec![probe(Creature, 9), probe(Creature, 1)],
        _ => unreachable!(),
    };
    for d in &cards {
        put(g, d, Library);
    }
    let lib = g.player(A).unwrap().library.to_vec();
    g.queue_transcript_library_shuffle_order(A, lib.clone(), lib);
    spell(g, c, vec![]);
    struct Push {
        n: usize,
        seen: Vec<usize>,
        decline: bool,
    }
    impl DecisionMaker for Push {
        fn decide_boolean(&mut self, g: &GameState, b: &BooleanContext) -> bool {
            assert!(self.seen.len() < 10, "repeat did not stop");
            self.seen.push(g.exile.len());
            b.can_accept && g.exile.len() < self.n && !g.player(A).unwrap().library.is_empty()
        }
        fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
            let n = if self.decline {
                c.min
            } else {
                c.max.unwrap_or(2)
            };
            c.candidates
                .iter()
                .filter(|x| x.legal)
                .map(|x| x.id)
                .take(n)
                .collect()
        }
        fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
            if self.decline && c.min == 0 {
                vec![]
            } else {
                First.decide_options(g, c)
            }
        }
    }
    let mut dm = Push {
        n: if c.id == 15211 { 1 } else { 2 },
        seen: vec![],
        decline: c.id == 15205,
    };
    resolve_stack_entry_with(g, &mut dm)
        .unwrap()
        .expect_complete();
    match c.id {
        15205 | 15210 => {
            assert_eq!(g.exile.len(), 2);
            assert!(g.stack.is_empty());
            g.next_turn();
            g.next_turn();
            g.turn.phase = Phase::FirstMain;
            g.turn.step = None;
            g.turn.priority_player = Some(A);
            fund(g, "9");
            for &id in &g.exile {
                assert!(offer(g, id).is_none());
            }
        }
        15209 => {
            assert_eq!(g.stack.len(), 1);
            assert!(g.object_has_card_type(g.stack[0].object_id, Creature));
            assert_eq!(g.exile.len(), 1);
            assert!(g.battlefield.is_empty());
        }
        15211 => {
            assert!(dm.seen.starts_with(&[0, 1]));
            assert_eq!(g.player(A).unwrap().library.len(), 1);
        }
        _ => unreachable!(),
    }
}
fn danse(c: &Case) {
    for roll in [10, 13] {
        let g = &mut game();
        let x = creature(g, "Small", 1, 2);
        let y = body(g, B);
        let k = g.object(y).unwrap().stable_id;
        let extras = if matches!(c.id, 15237 | 15239) {
            body(g, A);
            body(g, B);
            2
        } else {
            0
        };
        if c.id == 15238 {
            g.set_as_commander(y, B);
        }
        g.force_next_die_roll(roll);
        spell(g, c, vec![]);
        let mut dm = Pick {
            prices: if matches!(c.id, 15237 | 15239) {
                vec![x, y]
            } else {
                vec![]
            },
            returned: (roll == 10).then_some(k),
            ..Default::default()
        };
        settle(g, &mut dm);
        assert_eq!(g.turn_store.turn_history.completed_die_roll_count(A), 1);
        assert!(!g.battlefield.contains(&x) && !g.battlefield.contains(&y));
        if matches!(c.id, 15237 | 15239) {
            assert_eq!(dm.seats, vec![A, B]);
        }
        assert_eq!(g.battlefield.len(), extras + if roll == 10 { 1 } else { 2 });
        let id = g.find_object_by_stable_id(k).unwrap();
        assert!(g.battlefield.contains(&id));
        assert_eq!(g.current_controller(id), Some(A));
        if c.id == 15238 {
            sba(g);
            assert!(g.battlefield.contains(&id));
        }
    }
}
fn dance(c: &Case) {
    let g = &mut game();
    match c.id {
        15178..=15180 => dead(c),
        15184 => {
            let s = put(g, &named("soul-warden", "Soul Warden"), BF);
            let x = put(g, &probe(Artifact, 2), GY);
            let k = g.object(x).unwrap().stable_id;
            for n in [5, 6] {
                let mut h = g.clone();
                let id = put(&mut h, &c.def, Zone::Stack);
                h.push_to_stack(StackEntry::new(id, A).with_targets(vec![O(x)]).with_x(n));
                pop(&mut h);
                let t = h.find_object_by_stable_id(k).unwrap();
                assert!(h.battlefield.contains(&t));
                pending(&mut h, s, usize::from(n == 6));
                assert_eq!(h.current_has_card_type(t, Creature), n == 6);
                if n == 6 {
                    assert_eq!(h.current_power(t), Some(4));
                }
            }
        }
        15205 | 15209..=15211 => calamity(c),
        15217 => {
            let mut ids = vec![];
            for _ in 0..2 {
                let s = g.create_object_from_definition(&c.def, B, BF);
                let x = body(g, B);
                attach(g, s, x);
                die(g, x);
                pending(g, s, 1);
                pop(g);
                assert!(g.current_has_card_type(s, Creature));
                ids.push(s);
            }
            let x = put(g, &named("dual-shot", "Dual Shot"), Hand);
            fund(g, "1r");
            play(
                g,
                x,
                &mut Pick {
                    target: ids.into_iter().map(O).collect(),
                    ..Default::default()
                },
            );
            assert_eq!(g.stack.len(), 3);
            settle(
                g,
                &mut Pick {
                    no: true,
                    ..Default::default()
                },
            );
            assert_eq!(g.stack.len(), 1);
        }
        15237..=15240 => danse(c),
        15247..=15250 => {
            let s = put(g, &c.def, BF);
            g.remove_summoning_sickness(s);
            body(g, A);
            activate(g, s, vec![]);
            pop(g);
            attack(g, s);
            for _ in 0..3 {
                put(g, &probe(Land, 0), Library);
            }
            let n = if c.id == 15249 || c.id == 15250 { 2 } else { 1 };
            g.add_counters(s, CounterType::Velocity, n).unwrap();
            pending(g, s, 0);
            assert!(g.battlefield.contains(&s));
            if c.id == 15247 {
                die(g, s);
            }
            stage(g, Step::EndCombat);
            assert_eq!(g.stack.len(), usize::from(c.id != 15247));
            if c.id != 15247 {
                if c.id != 15250 {
                    die(g, s);
                }
                pop(g);
            }
            assert_eq!(g.player(A).unwrap().hand.len(), if n == 2 { 2 } else { 0 });
        }
        _ => unreachable!(),
    }
}
fn loyalty(g: &mut GameState, s: ObjectId, n: usize, x: ObjectId) {
    let i = g
        .current_abilities(s)
        .unwrap()
        .iter()
        .enumerate()
        .filter(|(_, a)| matches!(a.kind, AbilityKind::Activated(_)))
        .nth(n)
        .unwrap()
        .0;
    let a=compute_legal_actions(g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::ActivateAbility{source,ability_index}if *source==s&&*ability_index==i)).unwrap();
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
    assert_eq!(g.stack.last().unwrap().targets, vec![O(x)]);
}
fn daretti(c: &Case) {
    let g = &mut game();
    let s = enter(g, &c.def);
    match c.id {
        15263 => {
            let x = add(g, Artifact, 1);
            g.add_counters(s, CounterType::Loyalty, 6).unwrap();
            loyalty(g, s, 2, x);
            let mut h = g.clone();
            pop(&mut h);
            assert_eq!(tokens(&h).len(), 3);
            die(g, x);
            pop(g);
            assert!(tokens(g).is_empty());
        }
        15264 => {
            let y = body(g, B);
            loyalty(g, s, 1, y);
            let x = add(g, Artifact, 1);
            for no in [true, false] {
                let mut h = g.clone();
                settle(
                    &mut h,
                    &mut Pick {
                        no,
                        ..Default::default()
                    },
                );
                assert_eq!(h.battlefield.contains(&y), no);
                assert_eq!(h.battlefield.contains(&x), no);
            }
        }
        15266 => {
            let g = &mut game();
            let x = put(g, &probe(Artifact, 2), GY);
            let k = g.object(x).unwrap().stable_id;
            let art = add(g, Artifact, 1);
            let d = enter(g, &c.def);
            pending(g, d, 1);
            assert_eq!(g.stack.last().unwrap().targets, vec![O(x)]);
            assert!(g.battlefield.contains(&art));
            for no in [true, false] {
                let mut h = g.clone();
                settle(
                    &mut h,
                    &mut Pick {
                        no,
                        ..Default::default()
                    },
                );
                assert_eq!(h.battlefield.contains(&art), no);
                assert_eq!(
                    h.battlefield
                        .contains(&h.find_object_by_stable_id(k).unwrap()),
                    !no
                );
            }
        }
        15267 => {
            printed(g, s, false, 2, vec![]);
            let x = add(g, Artifact, 1);
            let k = g.object(x).unwrap().stable_id;
            die(g, x);
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(g, &mut q).unwrap();
            stack(g, q);
            pop(g);
            for leave in [true, false] {
                let mut h = g.clone();
                step(&mut h);
                assert_eq!(h.stack.len(), 1);
                if leave {
                    let z = h.find_object_by_stable_id(k).unwrap();
                    let y = h.move_object_by_effect(z, Hand).unwrap();
                    die(&mut h, y);
                }
                pop(&mut h);
                assert_eq!(
                    h.battlefield
                        .contains(&h.find_object_by_stable_id(k).unwrap()),
                    !leave
                );
            }
        }
        15268 => {
            let x = put(g, &probe(Artifact, 3), GY);
            let k = g.object(x).unwrap().stable_id;
            let a = add(g, Artifact, 1);
            let b = add(g, Artifact, 2);
            loyalty(g, s, 1, x);
            assert!(g.battlefield.contains(&a) && g.battlefield.contains(&b));
            die(g, a);
            settle(
                g,
                &mut Pick {
                    no: true,
                    ..Default::default()
                },
            );
            assert!(!g.battlefield.contains(&b));
            assert!(
                g.battlefield
                    .contains(&g.find_object_by_stable_id(k).unwrap())
            );
        }
        _ => unreachable!(),
    }
}
fn dargo(c: &Case) {
    for ty in [Artifact, Creature, Land] {
        let g = &mut game();
        let id = put(g, &c.def, Hand);
        let d = if ty == Land {
            named("ornithopter", "Ornithopter")
        } else {
            probe(ty, 2)
        };
        if c.id == 15272 {
            let ids = (0..4).map(|_| put(g, &d, BF)).collect::<Vec<_>>();
            let mut h = g.clone();
            fund(&mut h, "9");
            assert!(offer(&h, id).is_none());
            fund(g, "r");
            play(
                g,
                id,
                &mut Pick {
                    optional: true,
                    ..Default::default()
                },
            );
            assert!(ids.iter().all(|x| !g.battlefield.contains(x)));
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        } else {
            let x = put(g, &d, BF);
            effect(g, x, A, Effect::sacrifice_source());
            assert!(!g.battlefield.contains(&x));
            fund(g, "3r");
            assert!(offer(g, id).is_none());
            fund(g, "1");
            play(
                g,
                id,
                &mut Pick {
                    no: true,
                    ..Default::default()
                },
            );
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            assert_eq!(g.stack.len(), 1);
        }
    }
}
fn daring(c: &Case) {
    let g = &mut game();
    match c.id {
        15316 | 15322 => {
            let g = &mut three();
            let s = put(g, &c.def, BF);
            let x = body(g, A);
            let y = body(g, B);
            let z = body(g, C);
            let a = add(g, Artifact, 2);
            let b = g.create_object_from_definition(&probe(Artifact, 3), B, BF);
            g.tap(s);
            g.untap(s);
            let mut q = TriggerQueue::new();
            let e = ironsmith::TriggerEvent::new_with_provenance(
                ironsmith::events::PermanentUntappedEvent::new(s),
                Default::default(),
            );
            for t in ironsmith::check_triggers(g, &e) {
                if t.source == s {
                    q.add(t);
                }
            }
            assert_eq!(q.entries.len(), 1, "expected inspired trigger");
            put_triggers_on_stack_with_dm(
                g,
                &mut q,
                &mut Pick {
                    target: vec![O(x), O(y)],
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(
                g.stack
                    .last()
                    .expect("inspired ability rejected legal creature exchange")
                    .targets,
                vec![O(x), O(y)]
            );
            for (first, second, legal) in [(x, z, true), (a, b, true), (x, b, false)] {
                let mut h = g.clone();
                let t = h.stack.last().unwrap().target_id();
                let swap = put(
                    &mut h,
                    &named("deflecting-swat", "Deflecting Swat"),
                    Zone::Stack,
                );
                h.push_to_stack(StackEntry::new(swap, A).with_targets(vec![O(t)]));
                struct Redirect(Vec<Target>, Vec<Target>);
                impl DecisionMaker for Redirect {
                    fn decide_boolean(&mut self, _: &GameState, b: &BooleanContext) -> bool {
                        b.can_accept
                    }
                    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
                        std::mem::replace(&mut self.0, self.1.clone())
                    }
                }
                let mut dm = Redirect(vec![O(first), O(second)], vec![O(x), O(y)]);
                resolve_stack_entry_with(&mut h, &mut dm)
                    .unwrap()
                    .expect_complete();
                assert_eq!(
                    h.stack.last().unwrap().targets,
                    if legal {
                        vec![O(first), O(second)]
                    } else {
                        vec![O(x), O(y)]
                    }
                );
            }
        }
        15324 | 15325 => {
            let d = if c.id == 15324 {
                named("view-from-above", "View from Above")
            } else {
                named("opt", "Opt")
            };
            let x = put(g, &d, GY);
            let k = g.object(x).unwrap().stable_id;
            let y = put(g, &named("savannah-lions", "Savannah Lions"), BF);
            let s = enter(g, &c.def);
            pending(g, s, 1);
            settle(
                g,
                &mut Pick {
                    target: if c.id == 15324 { vec![O(y)] } else { vec![] },
                    ..Default::default()
                },
            );
            assert_eq!(g.stack.len(), 1);
            if c.id == 15324 {
                pop(g);
                let id = g.find_object_by_stable_id(k).unwrap();
                assert!(g.player(A).unwrap().hand.contains(&id));
                die(g, id);
                assert!(
                    g.player(A)
                        .unwrap()
                        .graveyard
                        .contains(&g.find_object_by_stable_id(k).unwrap())
                );
            } else {
                let id = g.stack.last().unwrap().object_id;
                effect(g, s, A, Effect::counter(ChooseSpec::SpecificObject(id)));
                assert!(g.exile.contains(&g.find_object_by_stable_id(k).unwrap()));
            }
        }
        15329 => {
            let s = put(g, &c.def, BF);
            g.remove_summoning_sickness(s);
            fund(g, "9");
            activate(g, s, vec![]);
            pop(g);
            let creature = put(g, &probe(Creature, 1), Hand);
            play(g, creature, &mut Pick::default());
            assert_eq!(g.stack.len(), 1);
            pop(g);
            let x = put(g, &probe(Artifact, 2), Hand);
            put(g, &probe(Creature, 1), Library);
            play(g, x, &mut Pick::default());
            assert_eq!(g.stack.len(), 2);
            pop(g);
            assert_eq!(g.stack.len(), 2);
            assert!(g.object_has_card_type(g.stack.last().unwrap().object_id, Creature));
            pop(g);
            pop(g);
            let z = put(g, &probe(Artifact, 2), Hand);
            play(g, z, &mut Pick::default());
            assert_eq!(g.stack.len(), 1);
        }
        _ => unreachable!(),
    }
}
fn depths(g: &mut GameState, s: ObjectId, n: usize) {
    let (entries, active) = ironsmith::triggers::check_state_triggers(g, &[]);
    *g.effect_store.active_state_trigger_conditions = active;
    let mut q = TriggerQueue::new();
    for e in entries {
        if e.source == s {
            q.add(e)
        }
    }
    assert_eq!(q.entries.len(), n);
    stack(g, q);
}
fn dark(c: &Case) {
    let g = &mut game();
    match c.id {
        15345 | 15346 => {
            let x = body(g, A);
            let y = body(g, A);
            put(g, &probe(Instant, 2), GY);
            let dredge = c.id == 15346;
            if dredge {
                put(g, &named("dakmor-salvage", "Dakmor Salvage"), GY);
                put(g, &probe(CardType::Sorcery, 2), Library);
            }
            put(g, &probe(Land, 0), Library);
            spell(g, c, vec![O(x)]);
            pop(g);
            assert_eq!(g.player(A).unwrap().library.len(), 0);
            if dredge {
                assert!(
                    g.player(A)
                        .unwrap()
                        .hand
                        .iter()
                        .any(|&id| g.current_name(id).unwrap() == "Dakmor Salvage")
                );
            }
            destroy(g, x);
            destroy(g, y);
            assert!(g.battlefield.contains(&x) && g.is_tapped(x));
            assert_eq!(g.battlefield.contains(&y), dredge);
        }
        15350 | 15351 => {
            let x = enter(g, &c.def);
            assert_eq!(g.counter_count(x, CounterType::Ice), 10);
            depths(g, x, 0);
            g.remove_counters(x, CounterType::Ice, 10, None, None)
                .unwrap();
            depths(g, x, 1);
            depths(g, x, 0);
            assert_eq!(g.stack.len(), 1);
            if c.id == 15350 {
                die(g, x);
                pop(g);
                assert!(tokens(g).is_empty());
            } else {
                g.pop_from_stack().unwrap();
                depths(g, x, 1);
                pop(g);
                assert!(!g.battlefield.contains(&x));
                assert_eq!(g.current_power(tokens(g)[0]), Some(20));
            }
        }
        15359 => {
            let defs = super::subject(
                &serde_json::json!({"route":"civilized-scholar-homicidal-brute","faces":["Civilized Scholar","Homicidal Brute"]}),
            );
            for d in &defs {
                g.register_linked_face_definition(d);
            }
            let x = put(g, &defs[0], BF);
            assert!(g.transform_permanent(x).unwrap());
            assert_eq!(g.current_name(x).unwrap(), "Homicidal Brute");
            let s = put(g, &c.def, BF);
            fund(g, "4bb");
            activate(g, s, vec![O(x)]);
            pop(g);
            assert_eq!(g.current_name(g.exile[0]).unwrap(), "Civilized Scholar");
            g.remove_summoning_sickness(s);
            put(g, &probe(Land, 0), Library);
            activate(g, s, vec![]);
            pop(g);
            assert!(g.is_tapped(s));
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
        }
        15362 => {
            let d = named("nicol-bolas-dragon-god", "Nicol Bolas, Dragon-God");
            for n in 0..=2 {
                let g = &mut game();
                for _ in 0..n {
                    put(g, &c.def, GY);
                }
                let x = put(g, &d, Hand);
                fund(g, "ubbbr");
                play(g, x, &mut Pick::default());
                assert_eq!(g.stack.len(), 1 + n);
                for _ in 0..n {
                    pop(g);
                }
                assert_eq!(g.exile.len(), n);
                pop(g);
                assert_eq!(
                    g.counter_count(g.battlefield[0], CounterType::Loyalty),
                    d.card.loyalty.unwrap() as u32 + n as u32
                );
            }
        }
        15379 => {
            for (n, target) in [(0, true), (0, false), (1, false)] {
                let g = &mut game();
                let x = body(g, B);
                sub(g, Subtype::Zombie);
                let s = put(g, &c.def, Zone::Stack);
                g.push_to_stack(StackEntry::new(s, A).with_x(n).with_targets(if target {
                    vec![P(A), O(x)]
                } else {
                    vec![P(A)]
                }));
                pop(g);
                assert_eq!(tokens(g).len(), n as usize);
                assert_eq!(g.current_power(x), Some(if target { 1 } else { 2 }));
            }
        }
        15380 => {
            for (n, want) in [(1, 17), (2, 18)] {
                let g = &mut game();
                let x = body(g, B);
                for _ in 0..n {
                    let s = put(g, &c.def, BF);
                    activate(g, s, vec![]);
                    settle(
                        g,
                        &mut Pick {
                            select: Some(x),
                            target: vec![O(x)],
                            ..Default::default()
                        },
                    );
                }
                effect(
                    g,
                    x,
                    B,
                    Effect::deal_damage(5, ChooseSpec::SpecificPlayer(A)),
                );
                assert_eq!(life(g, A), want);
            }
        }
        15381 | 15382 => {
            for search in [false, true] {
                let g = &mut game();
                let s = put(g, &c.def, BF);
                g.remove_summoning_sickness(s);
                sub(g, Subtype::Cleric);
                sub(g, Subtype::Cleric);
                let x = put(g, &named("scion-of-darkness", "Scion of Darkness"), GY);
                let k = g.object(x).unwrap().stable_id;
                for n in 1..=4 {
                    put(g, &probe(Land, n), Library);
                }
                let order = g.player(A).unwrap().library.to_vec();
                let reversed = order.iter().copied().rev().collect::<Vec<_>>();
                g.queue_transcript_library_shuffle_order(A, order.clone(), reversed.clone());
                activate(g, s, vec![]);
                struct Search(bool, ObjectId);
                impl DecisionMaker for Search {
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        c.can_accept
                            && (self.0 || !c.description.to_lowercase().contains("library"))
                    }
                    fn decide_options(
                        &mut self,
                        _: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        c.options
                            .iter()
                            .filter(|o| {
                                o.legal
                                    && (self.0
                                        || o.description.to_lowercase().contains("graveyard"))
                            })
                            .take(c.max)
                            .map(|o| o.index)
                            .collect()
                    }
                    fn decide_objects(
                        &mut self,
                        g: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        if c.candidates.iter().any(|x| x.id == self.1 && x.legal) {
                            vec![self.1]
                        } else {
                            First.decide_objects(g, c)
                        }
                    }
                }
                resolve_stack_entry_with(g, &mut Search(search, x))
                    .unwrap()
                    .expect_complete();
                assert!(
                    g.battlefield
                        .contains(&g.find_object_by_stable_id(k).unwrap())
                );
                assert_eq!(
                    g.player(A).unwrap().library,
                    if search { reversed } else { order }
                );
            }
        }
        15436 => {
            let s = put(g, &c.def, BF);
            destroy(g, s);
            assert!(g.battlefield.contains(&s));
            effect(g, s, A, Effect::sacrifice_source());
            assert!(!g.battlefield.contains(&s));
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "cyclops" => cyclops(c),
        "damp" => damp(c),
        "dance" => dance(c),
        "daretti" => daretti(c),
        "dargo" => dargo(c),
        "daring" => daring(c),
        "dark" => dark(c),
        _ => unreachable!(),
    }
}
