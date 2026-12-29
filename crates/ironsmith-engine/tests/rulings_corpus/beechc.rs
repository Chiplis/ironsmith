//! Bazaar of Baghdad to Biovisionary.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    CombatState, DecisionMaker, LegalAction, ObjectKind, StackEntry, StaticAbility, Step, Subtype,
    Target, TriggerEvent, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::BlockerDeclaration,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::TargetsContext,
    decisions::context::{BooleanContext, SelectObjectsContext, SelectOptionsContext},
    events::{DamageEvent, DamageTarget, EventCause},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
        validate_stack_entry_targets,
    },
    object::AttachmentTarget,
};
use ironsmith::{ChooseSpec, Effect, decisions::context::NumberContext};
const BF: Zone = Zone::Battlefield;
fn named(n: &str) -> CardDefinition {
    super::subject(&json!({"route":n.to_lowercase().replace(',',"").replace([' ',char::from(39)],"-"),"faces":[n]})).remove(0)
}
fn solve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn spell(g: &mut GameState, c: &Case, targets: Vec<Target>) {
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A).with_targets(targets));
}
fn stage(g: &mut GameState, id: ObjectId, trigger: bool, n: usize, targets: Vec<Target>) {
    let (i, p) = g
        .object(id)
        .unwrap()
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(t) if !trigger => Some((i, t.effects.clone())),
            AbilityKind::Triggered(t) if trigger => Some((i, t.effects.clone())),
            _ => None,
        })
        .nth(n)
        .expect("printed ability");
    g.push_to_stack(
        StackEntry::ability(id, A, p)
            .with_ability_index(i)
            .with_targets(targets),
    );
}
fn place(g: &mut GameState, d: &CardDefinition, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, p, z)
}
fn test(g: &mut GameState, p: PlayerId, t: CardType) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Control")
        .card_types(vec![t])
        .power_toughness(PowerToughness::fixed(3, 6))
        .build();
    place(g, &d, p, BF)
}
fn attach(g: &mut GameState, x: ObjectId, y: ObjectId) {
    assert!(g.attach_object_to_target(x, AttachmentTarget::Object(y)));
    g.refresh_continuous_state().unwrap();
}
fn pend(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn at(g: &mut GameState, s: Step) {
    g.turn.phase = match s {
        Step::End => Phase::Ending,
        Step::Upkeep => Phase::Beginning,
        _ => Phase::Combat,
    };
    g.turn.step = Some(s);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    stack(g, q);
}
fn enter(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let id = place(g, d, p, Zone::Hand);
    let k = g.object(id).unwrap().stable_id;
    let moved = g
        .move_object_with_etb_processing_with_dm(id, BF, &mut First)
        .unwrap();
    assert!(!moved.pending);
    let x = g.find_object_by_stable_id(k).unwrap();
    assert!(g.battlefield.contains(&x));
    x
}
fn triggers(g: &mut GameState, id: ObjectId, n: usize) {
    let mut q = pend(g);
    q.entries.retain(|t| t.source == id);
    assert_eq!(q.entries.len(), n, "triggers");
    stack(g, q);
}
fn stats(g: &GameState, x: ObjectId, p: i32, t: i32) {
    assert!(g.current_is_creature(x));
    assert_eq!(
        (g.current_power(x), g.current_toughness(x)),
        (Some(p), Some(t))
    );
}
fn put(g: &mut GameState, n: &str) -> ObjectId {
    place(g, &named(n), A, BF)
}
fn activate(g: &mut GameState, src: ObjectId, i: usize, x: Option<ObjectId>) {
    stage(
        g,
        src,
        false,
        i,
        x.into_iter().map(Target::Object).collect(),
    );
    solve(g);
}
fn activate_action(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==id))
}
#[derive(Default)]
struct Pick {
    adventure: bool,
    number: u32,
    last: bool,
    limit: Option<usize>,
}
impl DecisionMaker for Pick {
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        self.number.clamp(c.min, c.max)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.limit != Some(0) && c.can_accept
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if self.adventure
            && let Some(choice) = c.options.iter()
                .find(|o| o.legal && o.description.contains("Exile this Adventure"))
        {
            return vec![choice.index];
        }
        if self.last && c.max == 1 && c.options.len() > 1 {
            return vec![c.options.iter().rev().find(|o| o.legal).unwrap().index];
        }
        First.decide_options(g, c)
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut ids: Vec<_> = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect();
        if self.last {
            ids.reverse();
        }
        ids.truncate(
            self.limit
                .unwrap_or(ids.len())
                .max(c.min)
                .min(c.max.unwrap_or(ids.len())),
        );
        ids
    }
}
fn choose(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn valid(g: &GameState) -> bool {
    !validate_stack_entry_targets(g, g.stack.last().unwrap())
        .unwrap()
        .2
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ObjectKind::Token)
        .collect()
}
fn remove(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, Zone::Exile).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn sba(g: &mut GameState) {
    for _ in 0..6 {
        if !ironsmith::rules::state_based::apply_state_based_actions_with(g, &mut First).unwrap() {
            return;
        }
    }
    panic!("attachments not stable")
}
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.turn_number = 2;
    g
}
struct Aim(ObjectId);
impl DecisionMaker for Aim {
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        // Copy-as-enters alternatives are option rows with a source object.
        if let Some(row) = c.options.iter().find(|o| o.legal && o.object_id == Some(self.0)) {
            return vec![row.index];
        }
        First.decide_options(g, c)
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        let t = Target::Object(self.0);
        assert!(c.requirements.iter().any(|r| r.legal_targets.contains(&t)));
        vec![t]
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if c.candidates.iter().any(|o| o.id == self.0 && o.legal) {
            vec![self.0]
        } else {
            First.decide_objects(g, c)
        }
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
}
fn spell_named(g: &mut GameState, n: &str, t: Vec<Target>) {
    let s = place(g, &named(n), A, Zone::Stack);
    g.push_to_stack(StackEntry::new(s, A).with_targets(t));
    solve(g);
}
fn offered(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
}
fn fill(g: &mut GameState, p: PlayerId, z: Zone, n: usize) {
    for _ in 0..n {
        place(g, &named("Forest"), p, z);
    }
}
fn direct(g: &mut GameState, s: ObjectId, e: Effect) {
    g.push_to_stack(StackEntry::ability(s, A, vec![e]));
    solve(g);
}
fn declare(g: &mut GameState, a: ObjectId) -> (CombatState, TriggerQueue) {
    g.remove_summoning_sickness(a);
    g.mark_combat_phase_started();
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    ironsmith::apply_attacker_declarations(
        g,
        &mut combat,
        &mut q,
        &[AttackerDeclaration {
            creature: a,
            target: AttackTarget::Player(B),
        }],
    )
    .unwrap();
    (combat, q)
}
fn blocks(g: &mut GameState, a: ObjectId, bs: &[ObjectId]) -> TriggerQueue {
    let (mut combat, mut q) = declare(g, a);
    g.turn.step = Some(Step::DeclareBlockers);
    let ds = bs
        .iter()
        .map(|&b| BlockerDeclaration {
            blocker: b,
            blocking: a,
        })
        .collect::<Vec<_>>();
    ironsmith::apply_blocker_declarations(g, &mut combat, &mut q, &ds, B).unwrap();
    g.combat = Some(combat);
    q
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
const GY: Zone = Zone::Graveyard;
const H: Zone = Zone::Hand;
const L: Zone = Zone::Library;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn die(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, GY).unwrap();
}
fn filtered(g: &mut GameState, mut q: TriggerQueue, s: ObjectId, n: usize) {
    q.entries.retain(|t| t.source == s);
    assert_eq!(q.entries.len(), n);
    stack(g, q);
}
fn sub(g: &mut GameState, t: Subtype) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Creature])
        .subtypes(vec![t])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    place(g, &d, A, BF)
}
fn opening(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let mut dm = Pick::default();
        match c.id {
            5685 => {
                let s = place(&mut g, &c.def, A, BF);
                fill(&mut g, A, H, if alt { 2 } else { 1 });
                place(&mut g, &named("Lightning Bolt"), A, L);
                place(&mut g, &named("Elvish Spirit Guide"), A, L);
                fund(&mut g, "r");
                let a = activate_action(&g, s).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                assert!(g.is_tapped(s));
                solve(&mut g);
                assert!(g.stack.is_empty());
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(alt));
                assert_eq!(g.player(A).unwrap().graveyard.len(), 3);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
            }
            5689 => {
                let x = test(&mut g, B, Creature);
                for z in [GY, Zone::Exile] {
                    place(&mut g, &named("Lightning Bolt"), A, z);
                    if alt {
                        place(&mut g, &named("Divination"), A, z);
                    }
                    place(&mut g, &named("Forest"), A, z);
                }
                spell(&mut g, c, vec![Target::Object(x)]);
                solve(&mut g);
                assert_eq!(g.damage_on(x), if alt { 4 } else { 2 });
            }
            5702 | 5703 => {
                let s = place(&mut g, &c.def, A, BF);
                die(&mut g, s);
                triggers(&mut g, s, 1);
                assert!(g.stack.last().unwrap().targets.is_empty());
                solve(&mut g);
                let t = tokens(&g)[0];
                assert!(
                    g.current_has_card_type(t, Artifact)
                        && g.current_has_subtype(t, Subtype::Lander)
                );
                if c.id == 5703 {
                    let x = test(&mut g, A, Creature);
                    let z = place(&mut g, &named("Emergency Eject"), A, Zone::Stack);
                    g.push_to_stack(StackEntry::new(z, A).with_targets(vec![Target::Object(x)]));
                    if alt {
                        die(&mut g, x);
                    }
                    solve(&mut g);
                    assert_eq!(tokens(&g).len(), if alt { 1 } else { 2 });
                } else {
                    let land = place(&mut g, &named(if alt { "Island" } else { "Forest" }), A, L);
                    let k = g.object(land).unwrap().stable_id;
                    fund(&mut g, "2");
                    let a = activate_action(&g, t).unwrap();
                    act(&mut g, A, a, &mut First).unwrap();
                    assert!(!g.battlefield.contains(&t));
                    choose(&mut g, &mut dm);
                    let y = g.find_object_by_stable_id(k).unwrap();
                    assert!(g.battlefield.contains(&y) && g.is_tapped(y));
                }
            }
            5709 => {
                let s = place(&mut g, &c.def, A, BF);
                let spare = test(&mut g, A, Creature);
                let y = put(
                    &mut g,
                    if alt {
                        "Silver Knight"
                    } else {
                        "Grizzly Bears"
                    },
                );
                let bolt = place(&mut g, &named("Lightning Bolt"), A, H);
                fund(&mut g, "r");
                let a = offered(&g, bolt).unwrap();
                act(&mut g, A, a, &mut Aim(s)).unwrap();
                assert_eq!(g.stack.len(), 2);
                let id = g.stack[0].object_id;
                change(
                    &mut g,
                    id,
                    Modification::SetColors(ironsmith::ColorSet::BLUE),
                );
                remove(&mut g, spare);
                assert!(ironsmith::can_target_object(&g, y, id, A).is_legal());
                resolve_stack_entry_with(&mut g, &mut Aim(y))
                    .unwrap()
                    .expect_complete();
                assert_eq!(g.stack.len(), if alt { 1 } else { 2 });
            }
            5750 | 5751 => {
                let x = test(&mut g, B, Creature);
                change(&mut g, x, Modification::AddAbility(StaticAbility::shroud()));
                let id = place(&mut g, &c.def, A, H);
                fund(&mut g, "3b");
                let a = offered(&g, id).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                assert_eq!(g.stack.len(), 2);
                assert_eq!(g.stack.last().unwrap().targets, vec![Target::Player(B)]);
                assert!(g.battlefield.contains(&x));
                if !alt {
                    dm.limit = Some(0);
                }
                choose(&mut g, &mut dm);
                assert_eq!(g.stack.len(), 1);
                assert_eq!(g.battlefield.contains(&x), !alt);
            }
            5784 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, A, Creature);
                let y = put(&mut g, "Bonesplitter");
                if alt {
                    change(&mut g, y, Modification::AddCardTypes(vec![Creature]));
                }
                stage(&mut g, s, true, 0, vec![Target::Object(x)]);
                choose(&mut g, &mut dm);
                assert_eq!(
                    g.object(y).unwrap().attached_to,
                    (!alt).then_some(AttachmentTarget::Object(x))
                );
            }
            5795 => {
                fill(&mut g, A, L, 3);
                let beck = c
                    .faces
                    .iter()
                    .find(|d| d.card.name == "Beck")
                    .unwrap_or(&c.def);
                let s = place(&mut g, beck, A, Zone::Stack);
                g.push_to_stack(StackEntry::new(s, A));
                solve(&mut g);
                enter(&mut g, &named("Grizzly Bears"), if alt { B } else { A });
                let q = pend(&mut g);
                stack(&mut g, q);
                choose(&mut g, &mut dm);
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
            }
            5807 => {
                let x = place(&mut g, &named("Forest"), if alt { A } else { B }, GY);
                spell(&mut g, c, vec![Target::Object(x)]);
                solve(&mut g);
                assert_eq!(g.current_controller(tokens(&g)[0]), Some(A));
            }
            5820 => {
                let x = put(&mut g, "Grizzly Bears");
                if alt {
                    g.set_current_controller(x, B).unwrap();
                }
                fill(&mut g, A, L, 2);
                spell(&mut g, c, vec![Target::Object(x)]);
                solve(&mut g);
                assert_eq!(g.battlefield.len(), 3);
                for &z in &g.battlefield {
                    assert!(g.is_cloaked(z) && g.is_tapped(z));
                    assert!(g.can_player_look_at_face_down_permanent(z, A));
                    assert!(!g.can_player_look_at_face_down_permanent(z, B));
                }
            }
            5828 => {
                let mut g = three();
                let s = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, B, Creature);
                attach(&mut g, s, x);
                change(&mut g, x, Modification::AddAbility(StaticAbility::haste()));
                assert_eq!(g.current_controller(x), Some(A));
                let b = test(&mut g, if alt { B } else { PlayerId(2) }, Creature);
                let target = if alt {
                    let w = place(&mut g, &named("Jace Beleren"), B, BF);
                    AttackTarget::Planeswalker(w)
                } else {
                    AttackTarget::Player(PlayerId(2))
                };
                g.remove_summoning_sickness(x);
                // Creating the blocker and planeswalker invalidates the
                // continuous control layer before the low-level declaration.
                g.refresh_continuous_state().unwrap();
                assert_eq!(g.current_controller(x), Some(A));
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                // Exercise both permanent attack destinations on a separate
                // board so the declaration below still tests the block rule.
                use ironsmith::combat_state::{CombatError, declare_attackers};
                let mut probe = g.clone();
                let siege = CardDefinitionBuilder::new(CardId::new(), "Fort")
                    .card_types(vec![Battle])
                    .subtypes(vec![Subtype::Siege])
                    .defense(5)
                    .build();
                let fort = place(&mut probe, &siege, A, BF);
                assert!(probe.set_battle_protector(fort, B));
                probe.refresh_continuous_state().unwrap();
                for invalid in [AttackTarget::Planeswalker(b), AttackTarget::Battle(b)] {
                    let result = declare_attackers(
                        &mut probe,
                        &mut CombatState::default(),
                        vec![(x, invalid.clone())],
                    );
                    assert_eq!(result, Err(CombatError::InvalidAttackTarget(invalid)));
                }
                declare_attackers(
                    &mut probe,
                    &mut CombatState::default(),
                    vec![(x, AttackTarget::Battle(fort))],
                )
                .expect("the enchanted creature can attack a protected Siege");
                let mut co = CombatState::default();
                let mut q = TriggerQueue::new();
                ironsmith::apply_attacker_declarations(
                    &mut g,
                    &mut co,
                    &mut q,
                    &[AttackerDeclaration {
                        creature: x,
                        target,
                    }],
                )
                .unwrap();
                g.combat = Some(co);
                assert_eq!(
                    ironsmith::can_block(g.object(x).unwrap(), g.object(b).unwrap(), &g),
                    alt
                );
            }
            5844 => {
                let x = test(&mut g, B, Land);
                spell(&mut g, c, vec![Target::Object(x)]);
                assert!(valid(&g));
                change(
                    &mut g,
                    x,
                    Modification::SetCardTypes(vec![if alt { Creature } else { Artifact }]),
                );
                assert_eq!(valid(&g), alt);
                solve(&mut g);
                assert_eq!(g.battlefield.contains(&x), !alt);
            }
            5863 | 5864 => {
                let x = place(&mut g, &named("Grizzly Bears"), B, BF);
                let s = enter(&mut g, &c.def, A);
                triggers(&mut g, s, 1);
                solve(&mut g);
                die(&mut g, s);
                triggers(&mut g, s, 1);
                assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(x)]);
                assert_eq!(g.player(A).unwrap().counter_count(CounterType::Energy), 4);
                if !alt {
                    dm.limit = Some(0);
                }
                choose(&mut g, &mut dm);
                assert!(g.battlefield.contains(&x));
                let q = pend(&mut g);
                stack(&mut g, q);
                assert_eq!(g.stack.len(), usize::from(alt));
                if alt {
                    assert!(g.stack[0].targets.is_empty());
                    solve(&mut g);
                    assert!(!g.battlefield.contains(&x));
                }
            }
            5879 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, B, Creature);
                stage(&mut g, s, true, 0, vec![]);
                let y = test(&mut g, A, Creature);
                if alt {
                    g.set_current_controller(y, B).unwrap();
                }
                solve(&mut g);
                if !alt {
                    g.set_current_controller(y, B).unwrap();
                }
                stats(&g, x, 1, 6);
                stats(&g, y, if alt { 1 } else { 3 }, 6);
            }
            _ => unreachable!(),
        }
    }
}
fn combat_damage(g: &mut GameState, co: &CombatState) {
    g.turn.step = Some(Step::CombatDamage);
    g.combat = Some(co.clone());
    ironsmith::game_loop::execute_combat_damage_step(g, co, false);
}
fn bell(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let mut dm = Pick::default();
        match c.id {
            5895 | 5898 | 5899 => {
                let earlier = put(&mut g, "Serra Angel");
                remove(&mut g, earlier);
                pend(&mut g);
                let s = enter(&mut g, &c.def, A);
                pend(&mut g);
                assert_eq!(g.current_power(s), Some(0));
                let x = put(&mut g, "Grizzly Bears");
                if alt {
                    assert!(g.set_face_down(x));
                    g.set_manifested(x);
                }
                direct(&mut g, s, Effect::exile(ChooseSpec::SpecificObject(x)));
                pend(&mut g);
                assert_eq!(g.current_power(s), Some(2));
                let y = put(&mut g, "Forest");
                direct(&mut g, s, Effect::exile(ChooseSpec::SpecificObject(y)));
                pend(&mut g);
                assert_eq!(g.current_power(s), Some(2));
            }
            5902 => {
                let s = place(&mut g, &c.def, A, BF);
                fill(&mut g, A, L, 5);
                for i in 1..=if alt { 5 } else { 4 } {
                    direct(&mut g, s, Effect::create_tokens(named("Grizzly Bears"), 1));
                    triggers(&mut g, s, 1);
                    solve(&mut g);
                    assert_eq!(g.player(A).unwrap().life, 21);
                    assert_eq!(g.player(A).unwrap().hand.len(), usize::from(i >= 2));
                    assert_eq!(g.counter_count(s, PLUS), u32::from(i >= 3));
                }
            }
            5923 => {
                place(&mut g, &c.def, A, BF);
                let x = put(&mut g, "Thran Dynamo");
                let e = put(&mut g, "Bonesplitter");
                attach(&mut g, e, x);
                stats(&g, x, 6, 4);
                if alt {
                    g.turn.active_player = B;
                    put(&mut g, "Forest");
                } else {
                    g.turn.phase = Phase::Ending;
                }
                sba(&mut g);
                assert_eq!(g.object(e).unwrap().attached_to.is_none(), alt);
            }
            5941 => {
                let x = enter(&mut g, &named("Grizzly Bears"), A);
                if alt {
                    die(&mut g, x);
                }
                let s = enter(&mut g, &c.def, A);
                assert!(g.object_has_ability(s, &StaticAbility::trample()));
                assert!(g.object_has_ability(s, &StaticAbility::indestructible()));
            }
            6033 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = put(&mut g, "Colossal Dreadmaw");
                let (mut co, _) = declare(&mut g, x);
                co.blocked_attackers.insert(x);
                g.combat = Some(co.clone());
                if alt {
                    activate(&mut g, s, 0, Some(x));
                }
                combat_damage(&mut g, &co);
                assert_eq!(g.player(B).unwrap().life, if alt { 20 } else { 14 });
            }
            6045 => {
                for mask in 0..4 {
                    let mut g = game();
                    for n in [
                        if mask & 1 > 0 {
                            "Grizzly Bears"
                        } else {
                            "Forest"
                        },
                        if mask & 2 > 0 { "Pacifism" } else { "Forest" },
                    ] {
                        place(&mut g, &named(n), A, L);
                    }
                    fill(&mut g, A, L, 3);
                    spell(&mut g, c, vec![]);
                    if alt {
                        dm.limit = Some(0);
                    }
                    choose(&mut g, &mut dm);
                    let n = if alt {
                        0
                    } else {
                        usize::from(mask & 1 > 0) + usize::from(mask & 2 > 0)
                    };
                    assert_eq!(
                        (
                            g.player(A).unwrap().hand.len(),
                            g.player(A).unwrap().graveyard.len()
                        ),
                        (n, 6 - n)
                    );
                }
            }
            6046..=6048 => {
                let x = test(&mut g, A, Creature);
                let y = test(&mut g, B, Creature);
                fill(&mut g, A, L, 10);
                let n = if c.id == 6047 { 2 } else { 1 };
                let early = alt || c.id == 6047;
                let (mut co, mut q) = declare(&mut g, x);
                g.combat = Some(co.clone());
                if early {
                    for _ in 0..n {
                        spell(&mut g, c, vec![]);
                        solve(&mut g);
                    }
                }
                g.turn.step = Some(Step::DeclareBlockers);
                ironsmith::apply_blocker_declarations(
                    &mut g,
                    &mut co,
                    &mut q,
                    &[BlockerDeclaration {
                        blocker: y,
                        blocking: x,
                    }],
                    B,
                )
                .unwrap();
                g.combat = Some(co);
                if !early {
                    spell(&mut g, c, vec![]);
                    solve(&mut g);
                }
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                stack(&mut g, q);
                assert_eq!(g.stack.len(), if early { n } else { 0 });
                while !g.stack.is_empty() {
                    solve(&mut g);
                }
                assert_eq!(
                    g.player(A).unwrap().hand.len(),
                    if early { 2 * n } else { 1 }
                );
                for p in [A, B] {
                    g.turn.priority_player = Some(p);
                    let card = place(&mut g, &named("Giant Growth"), p, H);
                    g.player_mut(p)
                        .unwrap()
                        .mana_pool
                        .add(ironsmith::ManaSymbol::Green, 1);
                    assert!(ironsmith::compute_legal_actions(&g, p).unwrap().iter().any(
                        |a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==card)
                    ));
                }
                assert_eq!(g.damage_on(x), 0);
            }
            6049 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, A, Creature);
                let bs = [test(&mut g, B, Creature), test(&mut g, B, Creature)];
                blocks(&mut g, x, &bs);
                let co = g.combat.clone().unwrap();
                if alt {
                    activate(&mut g, s, 0, Some(x));
                }
                combat_damage(&mut g, &co);
                assert_eq!(g.damage_on(x), if alt { 5 } else { 6 });
            }
            _ => unreachable!(),
        }
    }
}
fn benthic(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let mut dm = Pick::default();
        match c.id {
            6076 => {
                let mut d = named("Grizzly Bears");
                d.card.is_token = true;
                let x = place(&mut g, &d, B, BF);
                if alt {
                    g.add_counters(x, PLUS, 2).unwrap();
                    g.tap(x);
                }
                let s = place(&mut g, &c.def, A, Zone::Stack);
                stage(&mut g, s, true, 0, vec![]);
                choose(&mut g, &mut dm);
                let y = tokens(&g).into_iter().find(|&v| v != x).unwrap();
                assert!(g.current_has_subtype(y, Subtype::Eldrazi));
                assert_eq!(g.counter_count(y, PLUS), 0);
                assert!(!g.is_tapped(y));
                let n = if alt { 4 } else { 2 };
                stats(&g, y, n, n);
            }
            6084 | 6089 => {
                let s = place(&mut g, &c.def, A, BF);
                g.remove_summoning_sickness(s);
                let x = place(&mut g, &named("Forest"), B, BF);
                change(&mut g, x, Modification::AddAbility(StaticAbility::shroud()));
                if alt {
                    put(&mut g, "Contamination");
                }
                g.tap(x);
                use ironsmith::ability::ActivatedAbilityRuntimeExt;
                let idx=g.current_abilities(s).unwrap().iter().position(|a|matches!(&a.kind,AbilityKind::Activated(t) if t.is_runtime_mana_ability(&g,s,A))).expect("untapping a land is a cost of a nontargeted mana ability");
                ironsmith::special_actions::perform_activate_mana_ability(
                    &mut g, A, s, idx, &mut dm,
                )
                .unwrap();
                assert!(g.stack.is_empty());
                assert!(!g.is_tapped(x));
                let m = &g.player(A).unwrap().mana_pool;
                assert_eq!((m.green, m.black), if alt { (0, 1) } else { (1, 0) });
            }
            6116 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = place(&mut g, &named("Grizzly Bears"), B, BF);
                if alt {
                    fill(&mut g, B, H, 1);
                }
                die(&mut g, x);
                triggers(&mut g, s, 1);
                solve(&mut g);
                assert!(g.player(B).unwrap().hand.is_empty());
                assert_eq!(g.player(B).unwrap().graveyard.len(), 1 + usize::from(alt));
            }
            6126 => {
                let x = test(&mut g, A, Creature);
                spell(&mut g, c, vec![Target::Object(x)]);
                solve(&mut g);
                if alt {
                    declare(&mut g, x);
                }
                change(&mut g, x, Modification::SetCardTypes(vec![Artifact]));
                at(&mut g, Step::End);
                while !g.stack.is_empty() {
                    solve(&mut g);
                }
                assert_eq!(g.battlefield.contains(&x), !alt);
            }
            6129 | 6133 | 6139 => {
                let x = put(&mut g, "Serra Angel");
                let y = test(&mut g, B, Creature);
                let high = if alt { 19 } else { 8 };
                g.force_next_die_roll(if c.id == 6133 { high } else { 2 });
                g.force_next_die_roll(high);
                spell(&mut g, c, vec![]);
                choose(&mut g, &mut dm);
                assert_eq!(g.turn_store.turn_history.completed_die_roll_count(A), 1);
                let (mut co, mut q) = declare(&mut g, x);
                assert_eq!(g.combat_choice_controller_for_blockers(), alt.then_some(A));
                g.turn.step = Some(Step::DeclareBlockers);
                assert!(
                    ironsmith::apply_blocker_declarations(
                        &mut g,
                        &mut co,
                        &mut q,
                        &[BlockerDeclaration {
                            blocker: y,
                            blocking: x
                        }],
                        B
                    )
                    .is_err()
                );
            }
            6190 => {
                let s = enter(&mut g, &c.def, A);
                if alt {
                    change(&mut g, s, Modification::AddCardTypes(vec![Creature]));
                }
                let a = activate_action(&g, s);
                assert_eq!(a.is_some(), !alt);
                if let Some(a) = a {
                    act(&mut g, A, a, &mut First).unwrap();
                    assert!(g.is_tapped(s));
                    solve(&mut g);
                    assert_eq!(g.player(A).unwrap().counter_count(CounterType::Energy), 2);
                }
            }
            6201 => {
                let x = test(&mut g, B, Creature);
                let s = place(&mut g, &c.def, A, BF);
                let k = g.object(s).unwrap().stable_id;
                attach(&mut g, s, x);
                if alt {
                    g.set_current_controller(x, A).unwrap();
                }
                sba(&mut g);
                assert_eq!(
                    g.object(g.find_object_by_stable_id(k).unwrap())
                        .unwrap()
                        .zone,
                    if alt { GY } else { BF }
                );
            }
            _ => unreachable!(),
        }
    }
}
fn bilbo(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let mut dm = Pick::default();
        match c.id {
            6251 | 6257 | 6309 => {
                let faces = super::subject(
                    &json!({"route":"curious-pair-treats-to-share","faces":["Curious Pair","Treats to Share"]}),
                );
                for d in &faces {
                    g.register_linked_face_definition(d);
                }
                let s = place(&mut g, &c.def, A, BF);
                let witness = place(&mut g, &faces[0], A, if c.id == 6309 { GY } else { L });
                let k = g.object(witness).unwrap().stable_id;
                if c.id == 6309 {
                    fund(&mut g, "gg");
                    let (co, q) = declare(&mut g, s);
                    g.combat = Some(co);
                    filtered(&mut g, q, s, 1);
                    choose(&mut g, &mut dm);
                    assert_eq!(g.stack.len(), 1);
                    let id = g.stack[0].object_id;
                    assert!(g.current_has_subtype(id, Subtype::Adventure));
                    if alt {
                        spell_named(&mut g, "Counterspell", vec![Target::Object(id)]);
                    } else {
                        // Adventure and Bilbo both offer exile. Only the
                        // Adventure replacement permits the later cast.
                        dm.adventure = true;
                        choose(&mut g, &mut dm);
                    }
                    let ex = g.find_object_by_stable_id(k).unwrap();
                    assert!(g.exile.contains(&ex));
                    g.turn.phase = Phase::NextMain;
                    g.turn.step = None;
                    g.turn.priority_player = Some(A);
                    fund(&mut g, "2g");
                    assert_eq!(offered(&g, ex).is_some(), !alt);
                } else {
                    let x = test(&mut g, A, Artifact);
                    attach(&mut g, s, x);
                    let a = activate_action(&g, x).unwrap();
                    act(&mut g, A, a, &mut First).unwrap();
                    solve(&mut g);
                    assert_eq!(g.player(A).unwrap().mana_pool.total(), 2);
                    if alt {
                        remove(&mut g, s);
                    }
                    let y = place(&mut g, &named("Serra Angel"), A, H);
                    fund(&mut g, "3ww");
                    let a = offered(&g, y).unwrap();
                    act(&mut g, A, a, &mut First).unwrap();
                    assert_eq!(g.stack.len(), 2);
                    dm.last = alt;
                    choose(&mut g, &mut dm);
                    assert_eq!(g.stack.len(), 2);
                    let z = g.stack.last().unwrap().object_id;
                    assert_eq!(g.find_object_by_stable_id(k), Some(z));
                    assert!(
                        g.current_has_subtype(z, Subtype::Adventure) || g.current_is_creature(z)
                    );
                }
            }
            6275 => {
                let x = place(&mut g, &named("Grizzly Bears"), B, Zone::Stack);
                g.push_to_stack(StackEntry::new(x, B));
                let id = place(&mut g, &c.def, A, Zone::Stack);
                let mut paid = ironsmith::OptionalCostsPaid::from_costs(&c.def.optional_costs);
                if alt {
                    paid.pay_times(
                        c.def
                            .optional_costs
                            .iter()
                            .position(|o| o.kind == ironsmith_core::OptionalCostKind::Gift)
                            .unwrap(),
                        1,
                    );
                    g.set_chosen_player(id, B);
                }
                g.object_mut(id).unwrap().optional_costs_paid = paid;
                g.push_to_stack(
                    StackEntry::new(id, A)
                        .with_targets(vec![Target::Object(x)])
                        .with_chosen_player(alt.then_some(B)),
                );
                solve(&mut g);
                assert_eq!(tokens(&g).len(), usize::from(alt));
                if alt {
                    let t = tokens(&g)[0];
                    assert!(g.current_has_subtype(t, Subtype::Treasure));
                    assert_eq!(g.current_controller(t), Some(B));
                }
            }
            6322 | 6323 => {
                let s = place(&mut g, &c.def, A, BF);
                let h = sub(&mut g, Subtype::Horse);
                let mut bs = vec![test(&mut g, B, Creature)];
                if alt {
                    bs.push(test(&mut g, B, Creature));
                }
                let mut q = blocks(&mut g, s, &bs);
                q.entries.retain(|t| t.source == s);
                assert_eq!(q.entries.len(), 1);
                dm.last = c.id == 6322;
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
                choose(&mut g, &mut dm);
                assert!(g.is_tapped(s));
                if c.id == 6322 {
                    assert_eq!(g.current_controller(h), Some(B));
                    assert!(
                        !g.combat
                            .as_ref()
                            .unwrap()
                            .attackers
                            .iter()
                            .any(|v| v.creature == s)
                    );
                    assert_eq!(tokens(&g).len(), 3);
                } else {
                    assert_eq!(tokens(&g).len(), 1);
                }
            }
            6366..=6368 => {
                for d in &c.faces {
                    g.register_linked_face_definition(d);
                }
                let egg = place(&mut g, &c.def, A, BF);
                if c.id == 6368 {
                    assert!(g.transform_permanent(egg).unwrap());
                    put(&mut g, "Hallowed Fountain");
                    put(&mut g, if alt { "Breeding Pool" } else { "Forest" });
                    let a = activate_action(&g, egg);
                    assert_eq!(a.is_some(), alt);
                    if let Some(a) = a {
                        act(&mut g, A, a, &mut First).unwrap();
                        assert_eq!(g.player(A).unwrap().graveyard.len(), 2);
                    }
                } else {
                    let s = if c.id == 6366 && alt {
                        let card = place(&mut g, &named("Clone"), A, Zone::Stack);
                        let key = g.object(card).unwrap().stable_id;
                        g.push_to_stack(StackEntry::new(card, A));
                        resolve_stack_entry_with(&mut g, &mut Aim(egg))
                            .unwrap()
                            .expect_complete();
                        g.refresh_continuous_state().unwrap();
                        let x = g.find_object_by_stable_id(key).unwrap();
                        assert_eq!(g.current_name(x).unwrap(), "Biolume Egg");
                        remove(&mut g, egg);
                        x
                    } else {
                        egg
                    };
                    let k = g.object(s).unwrap().stable_id;
                    assert!(activate_action(&g, s).is_none());
                    g.take_pending_trigger_events();
                    direct(
                        &mut g,
                        s,
                        Effect::sacrifice(ironsmith::ObjectFilter::creature(), 1),
                    );
                    triggers(&mut g, s, 1);
                    solve(&mut g);
                    at(&mut g, Step::End);
                    while !g.stack.is_empty() {
                        solve(&mut g);
                    }
                    let y = g.find_object_by_stable_id(k).unwrap();
                    assert_eq!(
                        g.object(y).unwrap().zone,
                        if c.id == 6366 && alt { GY } else { BF }
                    );
                    if g.battlefield.contains(&y) {
                        assert_eq!(g.object(y).unwrap().name, "Biolume Serpent");
                    }
                }
            }
            _ => unreachable!(),
        }
    }
}
fn bio(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let mut dm = Pick::default();
        match c.id {
            6375 => {
                let x = test(&mut g, A, Creature);
                let y = test(&mut g, B, Creature);
                let s = place(&mut g, &c.def, A, Zone::Stack);
                let n = if alt { 2 } else { 0 };
                g.object_mut(s).unwrap().x_value = Some(n);
                g.push_to_stack(StackEntry::new(s, A).with_x(n));
                solve(&mut g);
                stats(&g, x, n as i32, n as i32);
                sba(&mut g);
                assert_eq!(g.battlefield.contains(&x), alt);
                stats(&g, y, 3, 6);
            }
            6377 => {
                let s = place(&mut g, &c.def, A, BF);
                let n = if alt { 4 } else { 2 };
                fill(&mut g, A, H, n);
                place(&mut g, &named("Maro"), A, L);
                let p = g.current_power(s).unwrap();
                let t = g.current_toughness(s).unwrap();
                let (co, q) = declare(&mut g, s);
                g.combat = Some(co);
                filtered(&mut g, q, s, 1);
                solve(&mut g);
                stats(&g, s, p + n as i32, t + n as i32);
            }
            6381 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, A, Creature);
                let y = test(&mut g, A, Creature);
                attach(&mut g, s, x);
                fill(&mut g, A, L, 5);
                let ev = TriggerEvent::new_with_provenance(
                    DamageEvent::with_cause(
                        x,
                        DamageTarget::Player(B),
                        5,
                        true,
                        EventCause::combat_damage(x),
                    ),
                    Default::default(),
                );
                let mut q = TriggerQueue::new();
                q.entries.extend(ironsmith::check_triggers(&g, &ev));
                stack(&mut g, q);
                if alt {
                    g.add_counters(y, PLUS, 1).unwrap();
                }
                solve(&mut g);
                assert_eq!(g.player(A).unwrap().hand.len(), 1 + usize::from(alt));
            }
            6386 => {
                let x = test(&mut g, A, Creature);
                let y = test(&mut g, A, Creature);
                g.add_counters(x, PLUS, 1).unwrap();
                spell(&mut g, c, vec![Target::Object(x), Target::Object(y)]);
                g.add_counters(x, PLUS, 3).unwrap();
                dm.number = if alt { 4 } else { 2 };
                choose(&mut g, &mut dm);
                assert_eq!(
                    (g.counter_count(x, PLUS), g.counter_count(y, PLUS)),
                    (4 - dm.number, dm.number)
                );
            }
            6387 => {
                put(&mut g, "Root Maze");
                if alt {
                    place(&mut g, &c.def, A, BF);
                }
                let x = enter(&mut g, &named("Grizzly Bears"), A);
                assert_eq!(g.current_has_card_type(x, Artifact), alt);
                assert_eq!(g.is_tapped(x), alt);
            }
            6388 | 6390 => {
                let s = place(&mut g, &c.def, A, BF);
                for _ in 0..2 {
                    place(&mut g, &c.def, A, BF);
                }
                direct(
                    &mut g,
                    s,
                    Effect::create_token_copy(ChooseSpec::SpecificObject(s)),
                );
                let x = tokens(&g)[0];
                at(&mut g, Step::End);
                assert_eq!(g.stack.len(), 4);
                if alt {
                    remove(&mut g, x);
                }
                solve(&mut g);
                assert_eq!(g.player(B).unwrap().has_lost, !alt);
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "opening" => opening(c),
        "bell" => bell(c),
        "benthic" => benthic(c),
        "bilbo" => bilbo(c),
        "bio" => bio(c),
        _ => unreachable!(),
    }
}
