//! Conjurer’s Ban and the Crown through Cycle of Life rulings.
use super::myriad::{act, fund};
use super::*;
use CardType::{Artifact, Creature, Enchantment, Instant, Land};
use Target::{Object as O, Player as P};
use Zone::{Battlefield as BF, Graveyard as GY, Hand, Library};
use ironsmith::{
    Ability, AbilityKind, AttackTarget, AttackerDeclaration, AttackerInfo, ChooseSpec, CombatState,
    DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, ObjectKind, StackEntry,
    StaticAbility, Step, Subtype, Target, TriggerQueue, compute_legal_actions,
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
    game_loop::{execute_combat_damage_step, queue_combat_damage_triggers},
    object::AttachmentTarget,
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
const C: PlayerId = PlayerId(2);
#[derive(Default)]
struct Pick {
    no: bool,
    optional: bool,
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
        "Opt".into()
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        let choices: Vec<_> = c.options.iter().filter(|o| o.legal).collect();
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
fn damage_step(g: &mut GameState, t: CombatState) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    g.combat = Some(t.clone());
    let ev = execute_combat_damage_step(g, &t, false);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(g, &ev, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn blocked(x: ObjectId, y: ObjectId) -> CombatState {
    let mut t = combat(x);
    t.blockers.insert(x, vec![y]);
    t.blocked_attackers.insert(x);
    t
}
fn combat(id: ObjectId) -> CombatState {
    let mut t = CombatState::default();
    t.attackers.push(AttackerInfo {
        creature: id,
        target: AttackTarget::Player(B),
    });
    t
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
    ColorSet, Until,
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
fn link(c: &Case) {
    for broken in [false, true] {
        let g = &mut game();
        let x = put(g, &c.def, BF);
        let snoop = c.id == 12920;
        let donor = named("izzet-chemister", "Izzet Chemister");
        let y = put(g, &donor, if snoop { Library } else { BF });
        if !snoop {
            printed(g, x, true, 0, vec![O(y)]);
            assert_eq!(g.current_name(x).unwrap(), "Izzet Chemister");
        }
        g.remove_summoning_sickness(x);
        let opt = put(g, &named("opt", "Opt"), GY);
        fund(g, "2rrr");
        activate(g, x, vec![O(opt)]);
        pop(g);
        assert_eq!(g.exile.len(), 1);
        if broken {
            if snoop {
                let z = put(g, &probe(Land, 0), Library);
                g.refresh_continuous_state().unwrap();
                assert!(ready(g, x).is_none());
                g.move_object_by_effect(z, Hand).unwrap();
            } else {
                let z = add(g, Artifact, 2);
                printed(g, x, true, 0, vec![O(z)]);
                assert_eq!(g.current_name(x).unwrap(), "Test 2");
                printed(g, x, true, 0, vec![O(y)]);
            }
        }
        g.untap(x);
        g.refresh_continuous_state().unwrap();
        activate(g, x, vec![]);
        pop(g);
        assert_eq!(g.stack.len(), usize::from(!broken), "link broken={broken}");
        assert_eq!(g.exile.len(), usize::from(broken));
    }
}
fn old(c: &Case) {
    let g = &mut game();
    match c.id {
        12826 => {
            // Historical text refers to cards. Current Oracle prohibits *spells* with
            // the chosen name, so disagreement on the copy requires a ruling review.
            let d = named("opt", "Opt");
            let x = put(g, &d, Hand);
            let y = put(g, &d, Zone::Exile);
            let s = body(g, A);
            put(g, &probe(Land, 0), Library);
            fund(g, "u");
            assert!(offer(g, x).is_some());
            let mut h = g.clone();
            effect(&mut h, s, A, Effect::cast_encoded_card_copy(y));
            assert_eq!(h.stack.len(), 1);
            spell(g, c, vec![]);
            pop(g);
            assert!(offer(g, x).is_none());
            effect(g, s, A, Effect::cast_encoded_card_copy(y));
            assert!(g.stack.is_empty(), "the named spell is banned even as a copy");
        }
        12920 | 14454 => link(c),
        12933 | 12938 => {
            let double = c.id == 12938;
            let s = put(g, &named("evidence-examiner", "Evidence Examiner"), BF);
            put(g, &c.def, BF);
            let d = if double {
                named("crimestopper-sprite", "Crimestopper Sprite")
            } else {
                named("analyze-the-pollen", "Analyze the Pollen")
            };
            let x = put(g, &d, Hand);
            let witness = body(g, B);
            let proof = put(g, &probe(Creature, 10), GY);
            if double {
                put(g, &probe(Creature, 6), GY);
            }
            let card = put(g, &probe(Creature, 3), Library);
            let k = g.object(card).unwrap().stable_id;
            play(
                g,
                x,
                &mut Pick {
                    optional: double,
                    no: !double,
                    target: if double { vec![O(witness)] } else { vec![] },
                    select: Some(proof),
                    ..Default::default()
                },
            );
            assert_eq!(g.exile.len(), if double { 2 } else { 1 });
            if double {
                assert_eq!(g.stack.iter().filter(|e| e.object_id == s).count(), 2);
                pop(g);
                pop(g);
                assert_eq!(tokens(g).len(), 2);
            } else {
                while g.stack.len() > 1 {
                    pop(g);
                }
                pop(g);
                assert_eq!(g.find_object_by_stable_id(k), Some(card));
                assert!(g.player(A).unwrap().hand.is_empty());
            }
        }
        12994 => {
            // Crumbling Sanctuary changes damage to library exile. Applying Surveillance
            // first instead consumes no library cards.
            let x = body(g, B);
            let s = enter(g, &c.def);
            pending(g, s, 1);
            pop(g);
            add(g, Land, 0);
            for _ in 0..3 {
                put(g, &probe(Land, 1), Library);
            }
            let a = ready(g, s).unwrap();
            act(g, A, a, &mut First).unwrap();
            settle(
                g,
                &mut Pick {
                    select: Some(x),
                    target: vec![O(x)],
                    ..Default::default()
                },
            );
            let mut h = g.clone();
            effect(
                &mut h,
                x,
                B,
                Effect::deal_damage(2, ChooseSpec::SpecificPlayer(A)),
            );
            assert_eq!(life(&h, A), 20);
            put(g, &named("crumbling-sanctuary", "Crumbling Sanctuary"), BF);
            let mut counts = vec![];
            for last in [false, true] {
                let mut h = g.clone();
                h.push_to_stack(StackEntry::ability(
                    x,
                    B,
                    vec![Effect::deal_damage(2, ChooseSpec::SpecificPlayer(A))],
                ));
                settle(
                    &mut h,
                    &mut Pick {
                        last,
                        ..Default::default()
                    },
                );
                assert_eq!(life(&h, A), 20);
                counts.push(h.exile.len());
            }
            counts.sort();
            assert_eq!(counts, [0, 2]);
        }
        13429 => {
            for (route, front, back, transformed) in [
                (
                    "delver-of-secrets-insectile-aberration",
                    "Delver of Secrets",
                    "Insectile Aberration",
                    true,
                ),
                (
                    "barkchannel-pathway-tidechannel-pathway",
                    "Barkchannel Pathway",
                    "Tidechannel Pathway",
                    false,
                ),
            ] {
                let g = &mut game();
                let s = put(g, &c.def, BF);
                let defs = super::subject(&serde_json::json!({"route":route,"faces":[front,back]}));
                for d in &defs {
                    g.register_linked_face_definition(d);
                }
                let x = enter(g, &defs[1]);
                assert_eq!(g.current_name(x).unwrap(), back);
                pending(g, s, usize::from(transformed));
            }
        }
        _ => unreachable!(),
    }
}
fn crown(c: &Case) {
    let g = &mut game();
    match c.id {
        13727 => {
            let g = &mut GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
            g.enable_two_headed_giant(vec![vec![A, C], vec![B, PlayerId(3)]])
                .unwrap();
            g.turn.active_player = A;
            g.turn.priority_player = Some(A);
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            let s = g.create_object_from_definition(&c.def, B, BF);
            let mut ds = vec![];
            for p in [A, C] {
                let x = body(g, p);
                g.remove_summoning_sickness(x);
                ds.push(AttackerDeclaration {
                    creature: x,
                    target: AttackTarget::Player(B),
                });
                for _ in 0..4 {
                    g.create_object_from_definition(&probe(Land, 0), p, Library);
                }
            }
            let mut t = CombatState::default();
            let mut q = TriggerQueue::new();
            ironsmith::apply_attacker_declarations(g, &mut t, &mut q, &ds).unwrap();
            g.turn.step = Some(Step::DeclareBlockers);
            ironsmith::apply_blocker_declarations(g, &mut t, &mut q, &[], B).unwrap();
            q.entries.retain(|e| e.source == s);
            assert_eq!(q.entries.len(), 2);
            stack(g, q);
            pop(g);
            let first = g.current_controller(s).unwrap();
            assert!([A, C].contains(&first));
            assert_eq!(g.player(first).unwrap().hand.len(), 3);
            g.tap(s);
            pop(g);
            assert!(!g.is_tapped(s));
            assert_ne!(g.current_controller(s), Some(first));
            for p in [A, C] {
                assert_eq!(g.player(p).unwrap().hand.len(), 3);
            }
        }
        14149 => {
            let g = &mut three();
            let s = put(g, &c.def, BF);
            fund(g, "2");
            activate(g, s, vec![P(B)]);
            pop(g);
            assert_eq!(g.current_controller(s), Some(B));
            g.turn.active_player = B;
            g.turn.priority_player = Some(B);
            g.player_mut(B)
                .unwrap()
                .mana_pool
                .add(ManaSymbol::Colorless, 2);
            let i = g
                .current_abilities(s)
                .unwrap()
                .iter()
                .position(|a| matches!(&a.kind, AbilityKind::Activated(_)))
                .unwrap();
            struct Legal;
            impl DecisionMaker for Legal {
                fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
                    let t = &c.requirements[0].legal_targets;
                    assert!(!t.contains(&P(A)));
                    assert!(t.contains(&P(C)));
                    vec![P(C)]
                }
            }
            act(
                g,
                B,
                LegalAction::ActivateAbility {
                    source: s,
                    ability_index: i,
                },
                &mut Legal,
            )
            .unwrap();
            pop(g);
            assert_eq!(g.current_controller(s), Some(C));
        }
        14150 => {
            let s = put(g, &c.def, BF);
            let a = put(g, &named("scepter-of-empires", "Scepter of Empires"), BF);
            let b = put(g, &named("throne-of-empires", "Throne of Empires"), BF);
            let x = body(g, B);
            fund(g, "3");
            activate(g, s, vec![O(x)]);
            for id in [None, Some(a), Some(b)] {
                let mut h = g.clone();
                if let Some(y) = id {
                    change(&mut h, y, Modification::AddCardTypes(vec![Enchantment]));
                    change(&mut h, y, Modification::RemoveCardTypes(vec![Artifact]));
                    assert!(!h.current_has_card_type(y, Artifact));
                }
                pop(&mut h);
                assert_eq!(
                    h.current_controller(x),
                    Some(if id.is_none() { A } else { B })
                );
                assert_eq!(h.is_tapped(x), id.is_some());
            }
        }
        14159 => {
            let s = put(g, &c.def, BF);
            let x = body(g, A);
            let y = g.create_object_from_definition(
                &named("gladecover-scout", "Gladecover Scout"),
                B,
                BF,
            );
            let z = put(g, &named("holy-strength", "Holy Strength"), BF);
            attach(g, z, x);
            fund(g, "4");
            activate(g, s, vec![O(z)]);
            assert_eq!(g.stack.last().unwrap().targets, vec![O(z)]);
            settle(
                g,
                &mut Pick {
                    select: Some(y),
                    ..Default::default()
                },
            );
            assert_eq!(
                g.object(z).unwrap().attached_to,
                Some(AttachmentTarget::Object(y))
            );
        }
        14167 | 14168 => {
            let s = put(g, &c.def, BF);
            g.add_counters(s, CounterType::Storage, 1).unwrap();
            let mut d = probe(Creature, 1);
            d.card.subtypes.push(Subtype::Dragon);
            let a = put(g, &d, Hand);
            let b = put(g, &probe(Creature, 1), Hand);
            put(g, &d, Library);
            effect(
                g,
                s,
                A,
                Effect::manifest_top_card_of_library(ironsmith::PlayerFilter::You),
            );
            let y = *g.battlefield.iter().find(|&&x| x != s).unwrap();
            struct One;
            impl DecisionMaker for One {
                fn decide_number(
                    &mut self,
                    _: &GameState,
                    c: &ironsmith::decisions::context::NumberContext,
                ) -> u32 {
                    1u32.clamp(c.min, c.max)
                }
            }
            let index = compute_legal_actions(g, A)
                .unwrap()
                .into_iter()
                .filter_map(|a| match a {
                    LegalAction::ActivateManaAbility {
                        source,
                        ability_index,
                    } if source == s => Some(ability_index),
                    _ => None,
                })
                .max()
                .unwrap();
            perform_activate_mana_ability(g, A, s, index, &mut One).unwrap();
            assert_eq!(g.counter_count(s, CounterType::Storage), 0);
            assert!(offer(g, a).is_some());
            assert!(offer(g, b).is_none());
            use ironsmith::special_actions::{SpecialAction, TurnFaceUpMethod, can_perform};
            let turn = SpecialAction::TurnFaceUp {
                permanent_id: y,
                method: TurnFaceUpMethod::PrintedManaCost,
            };
            assert!(can_perform(&turn, g, A, &mut First).is_err());
            fund(g, "1");
            assert!(can_perform(&turn, g, A, &mut First).is_ok());
        }
        14245 => {
            let d = named("wasteland", "Wasteland");
            let x = g.create_object_from_definition(&d, B, BF);
            for z in [Hand, GY, Library] {
                g.create_object_from_definition(&d, B, z);
            }
            spell(g, c, vec![O(x)]);
            for no in [true, false] {
                let mut h = g.clone();
                settle(
                    &mut h,
                    &mut Pick {
                        no,
                        ..Default::default()
                    },
                );
                assert_eq!(h.exile.len(), if no { 1 } else { 4 });
            }
        }
        14246 => {
            let s = put(g, &c.def, BF);
            let x = body(g, A);
            let m = CounterType::MinusOneMinusOne;
            g.add_counters(x, m.clone(), 1).unwrap();
            stage(g, Step::Upkeep);
            assert_eq!(g.stack.last().unwrap().object_id, s);
            let mut h = g.clone();
            pop(&mut h);
            assert!(!h.battlefield.contains(&x));
            g.remove_counters(x, m, 1, None, None).unwrap();
            pop(g);
            assert!(g.battlefield.contains(&x));
        }
        14249 => {
            let s = put(g, &c.def, BF);
            attack(g, s);
            pop(g);
            stage(g, Step::EndCombat);
            let mut h = g.clone();
            pop(&mut h);
            assert!(!h.battlefield.contains(&s));
            g.set_current_controller(s, B).unwrap();
            pop(g);
            assert_eq!(g.current_controller(s), Some(B));
        }
        14250 | 14251 => {
            let s = put(g, &c.def, BF);
            for p in [A, B] {
                for n in [0, 1, 3] {
                    let mut h = g.clone();
                    for _ in 0..n {
                        h.create_object_from_definition(&probe(Land, 1), p, Library);
                    }
                    effect(
                        &mut h,
                        s,
                        A,
                        Effect::deal_damage(2, ChooseSpec::SpecificPlayer(p)),
                    );
                    assert_eq!(life(&h, p), 20);
                    assert_eq!(h.exile.len(), n.min(2));
                }
            }
        }
        14266 => {
            let x = body(g, B);
            let y = sub(g, Subtype::Giant);
            fund(g, "1r");
            let t = put(g, &c.def, Hand);
            play(
                g,
                t,
                &mut Pick {
                    target: vec![O(x)],
                    ..Default::default()
                },
            );
            assert_eq!(g.stack.last().unwrap().targets, vec![O(x)]);
            g.move_object_by_effect(y, Hand).unwrap();
            let mut h = g.clone();
            pop(&mut h);
            assert_eq!(h.damage_on(x), 0);
            let z = sub(g, Subtype::Giant);
            g.add_counters(z, PLUS, 2).unwrap();
            pop(g);
            assert_eq!(g.damage_on(x), 4);
        }
        14270 => {
            let ring = put(g, &named("ornithopter", "Ornithopter"), Hand);
            play(g, ring, &mut Pick::default());
            pop(g);
            put(g, &named("doubling-season", "Doubling Season"), BF);
            let s = put(g, &c.def, Hand);
            fund(g, "3uu");
            play(g, s, &mut Pick::default());
            pop(g);
            assert_eq!(tokens(g).len(), 1);
            assert_eq!(g.current_power(tokens(g)[0]), Some(8));
            assert_eq!(g.player(A).unwrap().hand.len(), 2);
        }
        14296 => {
            let mut d = probe(Creature, 2);
            d.abilities
                .push(Ability::static_ability(StaticAbility::trample()));
            let x = put(g, &d, BF);
            g.add_counters(x, PLUS, 5).unwrap();
            let y = body(g, B);
            effect(
                g,
                x,
                A,
                Effect::deal_damage(1, ChooseSpec::SpecificObject(y)),
            );
            let s = put(g, &c.def, BF);
            attach(g, s, y);
            let q = damage_step(g, blocked(x, y));
            assert_eq!(g.damage_on(y), 5);
            assert_eq!(life(g, B), 17);
            assert!(q.entries.iter().any(|e| e.source == s));
        }
        14301 => {
            let s = put(g, &c.def, GY);
            let x = body(g, B);
            g.tap(x);
            fund(g, "3u");
            activate(g, s, vec![O(x)]);
            pop(g);
            assert!(g.is_tapped(x));
            assert_eq!(g.counter_count(x, CounterType::Stun), 1);
        }
        14323 => {
            let s = put(g, &c.def, BF);
            g.remove_summoning_sickness(s);
            let x = put(g, &named("ornithopter", "Ornithopter"), BF);
            let k = g.object(x).unwrap().stable_id;
            fund(g, "1b");
            activate(g, s, vec![O(x)]);
            pop(g);
            for late in [false, true] {
                let mut h = g.clone();
                if late {
                    ironsmith::turn::execute_cleanup_step(&mut h);
                    h.next_turn();
                }
                h.move_object_by_effect(x, GY).unwrap();
                let mut q = TriggerQueue::new();
                try_drain_pending_trigger_events(&mut h, &mut q).unwrap();
                assert_eq!(q.entries.len(), usize::from(!late));
                if !late {
                    stack(&mut h, q);
                    pop(&mut h);
                    let y = h.find_object_by_stable_id(k).unwrap();
                    assert!(h.battlefield.contains(&y) && h.is_tapped(y));
                }
            }
        }
        14335 => {
            put(g, &probe(Land, 0), Library);
            let s = enter(g, &c.def);
            pending(g, s, 1);
            pop(g);
            let host = *g.battlefield.iter().find(|&&x| x != s).unwrap();
            assert_eq!(
                g.object(s).unwrap().attached_to,
                Some(AttachmentTarget::Object(host))
            );
            body(g, A);
            fund(g, "9uu");
            let all = compute_legal_actions(g, A)
                .unwrap()
                .into_iter()
                .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==s))
                .count();
            assert_eq!(all, 1);
            activate(g, s, vec![]);
            pop(g);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        _ => unreachable!(),
    }
}
fn crystal(c: &Case) {
    let g = &mut game();
    match c.id {
        14377 | 14379 => {
            let x = put(g, &c.def, BF);
            let key = g.object(x).unwrap().stable_id;
            let colors = ColorSet::RED.union(ColorSet::GREEN);
            g.set_deck_construction_chosen_colors(key, colors);
            let y = if c.id == 14377 {
                effect(
                    g,
                    x,
                    A,
                    Effect::create_token_copy(ChooseSpec::SpecificObject(x)),
                );
                let id = tokens(g)[0];
                g.untap(id);
                id
            } else {
                let mut d = probe(Land, 0);
                d.abilities.extend(
                    c.def
                        .abilities
                        .iter()
                        .filter(|a| matches!(a.kind, AbilityKind::Activated(_)))
                        .cloned(),
                );
                put(g, &d, BF)
            };
            for last in [true, false] {
                let mut h = g.clone();
                mana(&mut h, x, last);
                let p = &h.player(A).unwrap().mana_pool;
                assert_eq!(p.green + p.red, 1);
                let mut t = g.clone();
                mana(&mut t, y, last);
                let z = &t.player(A).unwrap().mana_pool;
                if c.id == 14379 {
                    assert_eq!(z.total(), 0)
                } else {
                    assert_eq!((z.green, z.red), (p.green, p.red));
                }
            }
        }
        14435 => {
            for (cost, n) in [("4", 0), ("1wug", 3), ("wubr", 4)] {
                let g = &mut game();
                let x = put(g, &c.def, Hand);
                fund(g, cost);
                play(g, x, &mut Pick::default());
                pop(g);
                assert_eq!(g.counter_count(g.battlefield[0], PLUS), n);
            }
        }
        14437..=14439 => {
            use CounterType::{
                Deathtouch, FirstStrike, Flying, Hexproof, Lifelink, Menace, Reach, Trample,
                Vigilance,
            };
            let s = put(g, &c.def, BF);
            for t in [
                FirstStrike,
                Deathtouch,
                Hexproof,
                Lifelink,
                Menace,
                Reach,
                Trample,
                Vigilance,
                PLUS,
            ] {
                g.add_counters(s, t, 1).unwrap();
            }
            if c.id == 14438 {
                change(g, s, Modification::AddAbility(StaticAbility::flying()));
                assert!(g.object_has_ability(s, &StaticAbility::flying()));
            }
            for full in [false, true] {
                let mut h = g.clone();
                if full {
                    h.add_counters(s, Flying, 1).unwrap();
                }
                stage(&mut h, Step::BeginCombat);
                assert_eq!(h.stack.len(), 1);
                assert_eq!(h.counter_count(s, Flying), u32::from(full));
                pop(&mut h);
                assert_eq!(h.counter_count(s, Flying), 1);
                assert!(h.stack.is_empty());
                for t in [
                    FirstStrike,
                    Deathtouch,
                    Hexproof,
                    Lifelink,
                    Menace,
                    Reach,
                    Trample,
                    Vigilance,
                    PLUS,
                ] {
                    assert_eq!(h.counter_count(s, t), 1);
                }
            }
        }
        14441 => {
            for bestow in [false, true] {
                let g = &mut game();
                let y = body(g, A);
                let x = put(g, &c.def, Hand);
                let k = g.object(x).unwrap().stable_id;
                fund(g, "7uuuw");
                let a=compute_legal_actions(g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method,..}if *spell_id==x&&matches!(casting_method,ironsmith::CastingMethod::Normal)!=bestow)).unwrap();
                act(
                    g,
                    A,
                    a,
                    &mut Pick {
                        target: if bestow { vec![O(y)] } else { vec![] },
                        ..Default::default()
                    },
                )
                .unwrap();
                pop(g);
                let id = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.current_has_card_type(id, Creature), !bestow);
                let t = put(g, &named("disenchant", "Disenchant"), Hand);
                play(
                    g,
                    t,
                    &mut Pick {
                        target: vec![O(id)],
                        ..Default::default()
                    },
                );
                assert_eq!(g.stack.len(), 2);
                pop(g);
                assert!(!g.battlefield.contains(&id));
            }
        }
        14450 => {
            let s = put(g, &c.def, BF);
            let x = body(g, B);
            printed(g, s, true, 0, vec![O(x)]);
            assert!(g.current_has_card_type(s, Creature));
            g.next_turn();
            assert_eq!(g.turn.active_player, B);
            assert!(g.current_has_card_type(s, Creature));
            g.next_turn();
            g.refresh_continuous_state().unwrap();
            assert!(!g.current_has_card_type(s, Creature));
        }
        14493 | 14494 => {
            let d = named("izzet-charm", "Izzet Charm");
            let watcher = g.create_object_from_definition(
                &named("darien-king-of-kjeldor", "Darien, King of Kjeldor"),
                B,
                BF,
            );
            // Darien has one trigger per damage event, irrespective of its size.
            let n = if c.id == 14493 { 1 } else { 3 };
            for _ in 0..n {
                put(g, &probe(Land, 0), Library);
            }
            for _ in 0..n {
                put(g, &d, Library);
            }
            let x = put(g, &c.def, Zone::Stack);
            g.push_to_stack(StackEntry::new(x, A).with_x(n));
            pop(g);
            assert_eq!(g.exile.len(), n as usize);
            assert!(
                g.exile
                    .iter()
                    .all(|&id| g.current_name(id).unwrap() == "Izzet Charm")
            );
            assert_eq!(life(g, B), 20 - n as i32);
            assert_eq!(g.player(A).unwrap().hand.len(), n as usize);
            pending(g, watcher, 1);
        }
        14504 => {
            let s = enter(g, &c.def);
            pending(g, s, 1);
            assert_eq!(g.stack.last().unwrap().targets, vec![O(s)]);
            pop(g);
            assert_eq!(g.counter_count(s, CounterType::MinusOneMinusOne), 1);
        }
        14526 => {
            let s = enter(g, &c.def);
            g.set_summoning_sick(s);
            assert!(!g.current_has_card_type(s, Creature));
            let mut h = g.clone();
            change(&mut h, s, Modification::AddCardTypes(vec![Creature]));
            assert!(
                !compute_legal_actions(&h, A)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a,LegalAction::ActivateManaAbility{source,..} if *source==s))
            );
            mana(g, s, false);
            assert!(g.is_tapped(s));
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
        }
        14570 => {
            let x = put(g, &c.def, Hand);
            fund(g, "uu");
            play(g, x, &mut Pick::default());
            let t = g.stack.last().unwrap().object_id;
            let s = body(g, B);
            effect(g, s, B, Effect::counter(ChooseSpec::SpecificObject(t)));
            assert!(g.stack.is_empty());
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
        }
        14575 | 14577 => {
            let s = g.create_object_from_definition(&c.def, B, BF);
            let d = if c.id == 14575 {
                probe(Creature, 2)
            } else {
                named("village-rites", "Village Rites")
            };
            let x = put(g, &d, Library);
            let k = g.object(x).unwrap().stable_id;
            let y = body(g, A);
            attack(g, y);
            assert_eq!(g.stack.last().unwrap().object_id, s);
            pop(g);
            let ex = g.find_object_by_stable_id(k).unwrap();
            assert!(g.exile.contains(&ex));
            g.turn.phase = Phase::FirstMain;
            g.turn.step = None;
            g.turn.active_player = B;
            g.turn.priority_player = Some(B);
            let can = |g: &GameState| {
                compute_legal_actions(g, B)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==ex))
            };
            assert!(can(g).is_none());
            g.player_mut(B).unwrap().mana_pool.add(ManaSymbol::Red, 2);
            if c.id == 14577 {
                assert!(can(g).is_none());
                body(g, B);
            }
            let a = can(g).unwrap();
            act(g, B, a, &mut First).unwrap();
            if c.id == 14575 {
                pop(g);
                let id = g.find_object_by_stable_id(k).unwrap();
                let z = g.move_object_by_effect(id, Zone::Exile).unwrap();
                g.player_mut(B).unwrap().mana_pool.add(ManaSymbol::Red, 2);
                g.turn.priority_player = Some(B);
                assert!(
                    !compute_legal_actions(g, B)
                        .unwrap()
                        .iter()
                        .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==z))
                );
            } else {
                assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
                assert_eq!(g.player(B).unwrap().mana_pool.total(), 1);
            }
        }
        _ => unreachable!(),
    }
}
fn curious(c: &Case) {
    let g = &mut game();
    match c.id {
        14604 => {
            for stays in [false, true] {
                let g = &mut game();
                for _ in 0..2 {
                    put(g, &probe(Land, 0), Library);
                }
                let s = enter(g, &c.def);
                pending(g, s, 1);
                if !stays {
                    g.move_object_by_effect(s, Hand).unwrap();
                }
                pop(g);
                let id = *g
                    .battlefield
                    .iter()
                    .find(|&&id| g.is_face_down(id))
                    .unwrap();
                assert_eq!(g.current_controller(id), Some(A));
                assert_eq!(g.counter_count(id, PLUS), if stays { 2 } else { 0 });
            }
        }
        14625 => {
            for empty in [false, true] {
                let g = &mut game();
                let s = put(g, &c.def, BF);
                if !empty {
                    put(g, &probe(Land, 1), Library);
                    put(g, &probe(Creature, 2), Library);
                }
                effect(g, s, A, Effect::discover(3));
                pending(g, s, 1);
                if !empty {
                    assert_eq!(g.player(A).unwrap().library.len(), 1);
                }
                pop(g);
                pending(g, s, 0);
            }
        }
        14652 => {
            let x = put(g, &probe(Land, 0), GY);
            let food = put(g, &named("gingerbrute", "Gingerbrute"), BF);
            let s = enter(g, &c.def);
            pending(g, s, 1);
            assert!(g.battlefield.contains(&food));
            pop(g);
            assert!(!g.battlefield.contains(&food));
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(g, &mut q).unwrap();
            put_triggers_on_stack_with_dm(
                g,
                &mut q,
                &mut Pick {
                    target: vec![O(x)],
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(g.stack.last().unwrap().targets, vec![O(x)]);
            pop(g);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        14659 => {
            for d in &c.faces {
                g.register_linked_face_definition(d);
            }
            let s = put(g, &c.def, BF);
            g.remove_summoning_sickness(s);
            for _ in 0..3 {
                put(g, &probe(Instant, 1), GY);
            }
            let t = put(g, &probe(Instant, 2), Hand);
            let z = put(g, &probe(CardType::Sorcery, 2), Hand);
            stage(g, Step::Upkeep);
            assert_eq!(g.stack.len(), 1);
            mana(g, s, false);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
            pop(g);
            assert_eq!(g.current_name(s).unwrap(), "Voracious Reader");
            assert!(offer(g, t).is_some());
            assert!(offer(g, z).is_none());
            g.empty_mana_pools().unwrap();
            g.turn.step = Some(Step::Draw);
            assert!(offer(g, t).is_none());
        }
        14667 => {
            let s = put(g, &c.def, BF);
            let x = body(g, A);
            attach(g, s, x);
            let y = body(g, A);
            let mut h = g.clone();
            step(&mut h);
            pop(&mut h);
            assert!(!h.battlefield.contains(&s));
            attack(g, y);
            assert!(!g.is_tapped(x));
            step(g);
            assert!(g.stack.is_empty() && g.battlefield.contains(&s));
        }
        14707 => {
            let s = put(g, &c.def, BF);
            assert!(g.attach_object_to_target(s, AttachmentTarget::Player(A)));
            let x = put(g, &named("abzan-charm", "Abzan Charm"), Hand);
            fund(g, "wbg");
            struct Mode;
            impl DecisionMaker for Mode {
                fn decide_options(
                    &mut self,
                    g: &GameState,
                    c: &SelectOptionsContext,
                ) -> Vec<usize> {
                    if c.options.len() == 3
                        && c.options[1].description.to_lowercase().contains("draw")
                    {
                        vec![1]
                    } else {
                        First.decide_options(g, c)
                    }
                }
            }
            let a = offer(g, x).unwrap();
            act(g, A, a, &mut Mode).unwrap();
            assert_eq!(g.stack.len(), 2);
            pop(g);
            assert_eq!(g.stack.len(), 2);
            for e in &g.stack {
                assert_eq!(e.chosen_modes.as_deref(), Some(&[1usize][..]));
            }
        }
        14731 => {
            for d in &c.faces {
                g.register_linked_face_definition(d);
            }
            for p in [A, B] {
                g.create_object_from_definition(
                    &named("leyline-of-sanctity", "Leyline of Sanctity"),
                    p,
                    BF,
                );
            }
            g.set_daytime(false);
            let s = put(g, &c.faces[1], BF);
            g.set_daytime(true);
            g.apply_day_nightbound_transformations();
            // The day/night pass queues "as transforms" choices until the next SBA check.
            ironsmith::game_loop::check_and_apply_sbas_with(g, &mut ironsmith::TriggerQueue::new(), &mut First)
                .unwrap();
            assert_eq!(g.current_name(s).unwrap(), "Curse of Leeches");
            assert!(matches!(
                g.object(s).unwrap().attached_to,
                Some(AttachmentTarget::Player(_))
            ));
        }
        14765 => {
            let g = &mut three();
            let s = put(g, &c.def, BF);
            assert!(g.attach_object_to_target(s, AttachmentTarget::Player(B)));
            g.add_counters(s, CounterType::Named("spite".into()), 3)
                .unwrap();
            for _ in 0..4 {
                put(g, &probe(Land, 0), Library);
            }
            g.player_mut(B).unwrap().life = 0;
            g.player_mut(A).unwrap().life = 0;
            sba(g);
            assert!(g.player(A).unwrap().has_lost && g.player(B).unwrap().has_lost);
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(g, &mut q).unwrap();
            stack(g, q);
            assert!(!g.stack.iter().any(|e| e.controller == A));
        }
        14796 => {
            let g = &mut three();
            let s = put(g, &c.def, BF);
            assert!(g.attach_object_to_target(s, AttachmentTarget::Player(A)));
            let x = body(g, A);
            g.remove_summoning_sickness(x);
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            let w = g.create_object_from_definition(
                &CardDefinitionBuilder::new(CardId::new(), "Walker")
                    .card_types(vec![CardType::Planeswalker])
                    .loyalty(5)
                    .build(),
                B,
                BF,
            );
            for target in [
                AttackTarget::Player(B),
                AttackTarget::Player(C),
                AttackTarget::Planeswalker(w),
            ] {
                ironsmith::apply_attacker_declarations(
                    &mut g.clone(),
                    &mut CombatState::default(),
                    &mut TriggerQueue::new(),
                    &[AttackerDeclaration {
                        creature: x,
                        target,
                    }],
                )
                .unwrap();
            }
            assert!(!super::myriad::attacks(g, &[]));
        }
        14828 => {
            for together in [false, true] {
                let g = &mut game();
                let x = put(g, &c.def, GY);
                let k = g.object(x).unwrap().stable_id;
                put(
                    g,
                    &named("grizzly-bears", "Grizzly Bears"),
                    if together { GY } else { BF },
                );
                let z = put(g, &named("open-the-vaults", "Open the Vaults"), Zone::Stack);
                // Use an artifact creature so both cards are returned by the same instruction.
                if together {
                    put(g, &named("ornithopter", "Ornithopter"), GY);
                }
                g.push_to_stack(StackEntry::new(z, A));
                pop(g);
                assert_eq!(g.battlefield.len(), 2);
                let s = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.current_has_card_type(s, Creature), !together);
            }
        }
        14840 => {
            let s = put(g, &c.def, BF);
            activate(g, s, vec![]);
            pop(g);
            let x = put(g, &named("opt", "Opt"), Hand);
            put(g, &probe(Land, 1), Library);
            put(g, &probe(Land, 1), Library);
            fund(g, "u");
            play(g, x, &mut Pick::default());
            assert_eq!(g.stack.len(), 3);
            let mut copied = false;
            for _ in 0..3 {
                copied |= g.stack.iter().filter(|e| e.object_id != s).count() == 2;
                if g.stack.len() == 2 && g.stack.iter().all(|e| e.object_id != s) {
                    break;
                }
                pop(g);
            }
            assert!(copied || g.stack.iter().filter(|e| e.object_id != s).count() == 2);
            assert_eq!(g.turn_store.turn_history.spells_cast_by_player(A), 1);
            pending(g, s, 0);
            assert_eq!(g.counter_count(s, CounterType::Time), 1);
        }
        14865 => {
            let s = put(g, &c.def, BF);
            let x = add(g, Artifact, 2);
            for id in [s, x] {
                effect(
                    g,
                    s,
                    A,
                    Effect::put_counters(PLUS, 1, ChooseSpec::SpecificObject(id)),
                );
                pending(g, id, 1);
                pop(g);
                assert_eq!(g.counter_count(id, PLUS), 2);
                pending(g, id, 0);
            }
        }
        14874 => {
            let x = put(g, &named("devoted-retainer", "Devoted Retainer"), BF);
            attack(g, x);
            g.turn.step = Some(Step::DeclareBlockers);
            let mut t = g.combat.take().unwrap();
            ironsmith::game_loop::apply_multiplayer_blocker_declarations(g, &mut t, &mut TriggerQueue::new(), &[])
                .unwrap();
            g.combat = Some(t);
            put(g, &probe(Land, 0), Library);
            assert!(ironsmith::is_unblocked(g.combat.as_ref().unwrap(), x));
            spell(g, c, vec![O(x)]);
            pop(g);
            pending(g, x, 1);
            pop(g);
            assert_eq!(g.current_power(x), Some(2));
        }
        14890 => {
            let g = &mut three();
            let s = put(g, &c.def, BF);
            let x = body(g, A);
            let z = put(g, &probe(Creature, 2), GY);
            let k = g.object(z).unwrap().stable_id;
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            let mut q = TriggerQueue::new();
            let mut t = CombatState::default();
            for id in [s, x] {
                g.remove_summoning_sickness(id);
            }
            ironsmith::apply_attacker_declarations(
                g,
                &mut t,
                &mut q,
                &[
                    AttackerDeclaration {
                        creature: s,
                        target: AttackTarget::Player(B),
                    },
                    AttackerDeclaration {
                        creature: x,
                        target: AttackTarget::Player(C),
                    },
                ],
            )
            .unwrap();
            g.combat = Some(t);
            stack(g, q);
            assert!(g.stack.iter().any(|e| e.targets == vec![O(z)]));
            g.move_object_by_effect(x, GY).unwrap();
            g.move_object_by_effect(s, GY).unwrap();
            for _ in 0..2 {
                pop(g);
            }
            assert!(
                g.battlefield
                    .contains(&g.find_object_by_stable_id(k).unwrap())
            );
        }
        _ => unreachable!(),
    }
}
fn cyber(c: &Case) {
    let g = &mut game();
    match c.id {
        14920..=14922 => {
            let x = enter(g, &named("karn-living-legacy", "Karn, Living Legacy"));
            let t = put(g, &c.def, Hand);
            fund(g, "2w");
            assert!(offer(g, t).is_none());
            if c.id == 14921 {
                // Resolve the emblem program directly, keeping Karn's activation log empty.
                printed(g, x, false, 2, vec![]);
                let e = *g
                    .command_zone
                    .iter()
                    .find(|&&o| g.object(o).unwrap().kind == ObjectKind::Emblem)
                    .unwrap();
                add(g, Artifact, 2);
                activate(g, e, vec![P(B)]);
                assert!(offer(g, t).is_none());
                pop(g);
                assert_eq!(life(g, B), 19);
                g.turn.priority_player = Some(A);
            }
            activate(g, x, vec![]);
            assert!(offer(g, t).is_some());
            if c.id == 14922 {
                change(g, x, Modification::RemoveAllAbilities);
            }
            let mut h = g.clone();
            h.stack.pop();
            h.turn.priority_player = Some(A);
            assert!(offer(&h, t).is_some());
            pop(g);
            play(
                g,
                t,
                &mut Pick {
                    target: vec![O(x)],
                    ..Default::default()
                },
            );
            pop(g);
            assert!(!g.battlefield.contains(&x));
        }
        14957 | 14959 => {
            let g = &mut GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
            g.turn.active_player = A;
            g.turn.turn_number = 2;
            g.turn.priority_player = Some(A);
            let mut d = named("soul-warden", "Soul Warden");
            d.card.card_types.push(Artifact);
            let x = put(g, &d, BF);
            put(g, &c.def, BF);
            if c.id == 14957 {
                put(g, &c.def, BF);
            }
            attack(g, x);
            assert_eq!(g.stack.len(), if c.id == 14957 { 2 } else { 1 });
            pop(g);
            let ids = tokens(g);
            assert_eq!(ids.len(), 2);
            if c.id == 14957 {
                pop(g);
                assert_eq!(tokens(g).len(), 4);
            } else {
                let mut q = TriggerQueue::new();
                try_drain_pending_trigger_events(g, &mut q).unwrap();
                for id in ids {
                    assert_eq!(q.entries.iter().filter(|e| e.source == id).count(), 1);
                }
            }
        }
        14961 => {
            let s = put(g, &c.def, BF);
            g.remove_summoning_sickness(s);
            put(g, &probe(Land, 0), Library);
            fund(g, "u");
            activate(g, s, vec![P(A), P(B)]);
            assert_eq!(g.stack.last().unwrap().targets, vec![P(A), P(B)]);
            assert!(g.player(A).unwrap().hand.is_empty());
            pop(g);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            assert_eq!(g.current_controller(tokens(g)[0]), Some(B));
        }
        14967 => {
            let s = put(g, &c.def, BF);
            let y = enter(g, &probe(Creature, 1));
            assert!(ready(g, s).is_none());
            let z = put(g, &probe(Creature, 2), Hand);
            let key = g.object(z).unwrap().stable_id;
            fund(g, "2");
            play(g, z, &mut Pick::default());
            pop(g);
            let id = g.find_object_by_stable_id(key).unwrap();
            activate(g, s, vec![O(id)]);
            pop(g);
            assert_eq!(g.current_power(y), Some(2));
            assert_eq!(g.current_power(id), Some(0));
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "old" => old(c),
        "crown" => crown(c),
        "crystal" => crystal(c),
        "curious" => curious(c),
        "cyber" => cyber(c),
        _ => unreachable!(),
    }
}
