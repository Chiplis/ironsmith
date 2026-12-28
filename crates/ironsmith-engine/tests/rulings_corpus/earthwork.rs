//! Land entry, play and zone movement with intervening changes.
use super::myriad::{act, fund};
use super::*;
use Subtype::{Island, Mountain};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    CombatState, DecisionMaker, LegalAction, ObjectKind, StackEntry, StaticAbility, Step, Subtype,
    Supertype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::TargetsContext,
    decisions::context::{BooleanContext, SelectObjectsContext, SelectOptionsContext},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
        validate_stack_entry_targets,
    },
    object::AttachmentTarget,
    special_actions::{SpecialAction, perform},
};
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
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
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
fn use_mana(g: &mut GameState, x: ObjectId) {
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateManaAbility{source,..} if *source==x))
        .expect("mana action");
    super::myriad::act(g, A, a, &mut First).unwrap();
    assert!(g.is_tapped(x));
}
fn count(g: &GameState, p: PlayerId) -> usize {
    g.battlefield
        .iter()
        .filter(|&&x| g.current_controller(x) == Some(p) && g.current_has_card_type(x, Land))
        .count()
}
fn activate_action(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==id))
}
#[derive(Default)]
struct Pick {
    last: bool,
    limit: Option<usize>,
    second: bool,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.limit != Some(0) && c.can_accept
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(o) = c.options.iter().find(|o| {
            o.legal
                && o.description.eq_ignore_ascii_case(if self.second {
                    "Island"
                } else {
                    "Mountain"
                })
        }) {
            self.second = true;
            return vec![o.index];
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
fn play(g: &mut GameState, d: &CardDefinition, dm: &mut impl DecisionMaker) -> ObjectId {
    let x = place(g, d, A, Zone::Hand);
    let k = g.object(x).unwrap().stable_id;
    perform(SpecialAction::PlayLand { card_id: x }, g, A, dm).unwrap();
    let id = g.find_object_by_stable_id(k).unwrap();
    assert!(g.battlefield.contains(&id));
    id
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
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.object_id == Some(self.0))
        {
            return vec![o.index];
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
fn allowed(g: &GameState, x: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .contains(&LegalAction::PlayLand { land_id: x })
}
fn offered(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
}
fn lands(g: &mut GameState, p: PlayerId, n: usize) {
    for _ in 0..n {
        place(g, &named("Island"), p, BF);
    }
}
fn plays(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        match c.id {
            10138 | 10140 | 10142 | 10146 | 10148 => {
                // These five Eldraine castle rulings name Mystic Sanctuary explicitly.
                let castle = enter(&mut g, &c.def, A);
                assert!(g.is_tapped(castle));
                lands(&mut g, A, if alt { 3 } else { 2 });
                place(&mut g, &named("Opt"), A, Zone::Graveyard);
                let x = play(&mut g, &named("Mystic Sanctuary"), &mut First);
                assert_eq!(g.is_tapped(x), !alt);
                triggers(&mut g, x, usize::from(alt));
                if !alt {
                    g.push_to_stack(StackEntry::ability(
                        castle,
                        A,
                        vec![ironsmith::Effect::untap(
                            ironsmith::ChooseSpec::SpecificObject(x),
                        )],
                    ));
                    solve(&mut g);
                    assert!(!g.is_tapped(x));
                    triggers(&mut g, x, 0);
                }
            }
            11547 | 22871 | 22872 | 30911 | 30945 | 54371 => {
                let src = place(
                    &mut g,
                    &c.def,
                    if matches!(c.id, 30911 | 30945) { B } else { A },
                    BF,
                );
                if matches!(c.id, 22871 | 22872) {
                    play(&mut g, &named("Island"), &mut First);
                    triggers(&mut g, src, 0);
                }
                if alt {
                    play(&mut g, &named("Wasteland"), &mut First);
                } else {
                    enter(&mut g, &named("Wasteland"), A);
                }
                if c.id == 54371 {
                    use_mana(&mut g, src);
                    let pool = &g.player(A).unwrap().mana_pool;
                    assert_eq!((pool.blue, pool.black), if alt { (0, 1) } else { (1, 0) });
                } else {
                    triggers(&mut g, src, usize::from(alt));
                    if alt {
                        solve(&mut g);
                    }
                    match c.id {
                        11547 => assert_eq!(g.battlefield.contains(&src), !alt),
                        22871 | 22872 => {
                            assert_eq!(g.player(A).unwrap().life, if alt { 19 } else { 20 })
                        }
                        _ => assert_eq!(g.current_is_creature(src), alt),
                    }
                }
            }
            12799 => {
                let old = put(&mut g, "Forest");
                let src = place(&mut g, &c.def, B, BF);
                enter(&mut g, &named("Island"), A);
                triggers(&mut g, src, 0);
                let x = enter(&mut g, &named("Mountain"), A);
                triggers(&mut g, src, 1);
                let y = if alt { old } else { x };
                let k = g.object(y).unwrap().stable_id;
                resolve_stack_entry_with(&mut g, &mut Aim(y))
                    .unwrap()
                    .expect_complete();
                assert!(
                    g.player(A)
                        .unwrap()
                        .hand
                        .contains(&g.find_object_by_stable_id(k).unwrap())
                );
            }
            15439 => {
                let x = place(&mut g, &c.def, A, Zone::Hand);
                if alt {
                    play(&mut g, &named("Island"), &mut First);
                }
                assert!(offered(&g, x).is_none());
                assert_eq!(allowed(&g, x), !alt);
                if !alt {
                    perform(
                        SpecialAction::PlayLand { card_id: x },
                        &mut g,
                        A,
                        &mut First,
                    )
                    .unwrap();
                    assert!(g.stack.is_empty());
                    assert_eq!(count(&g, A), 1);
                }
            }
            19137 => {
                let src = place(&mut g, &c.def, A, BF);
                g.tap(src);
                play(&mut g, &named("Darksteel Citadel"), &mut First);
                triggers(&mut g, src, 0);
                assert!(g.is_tapped(src));
                if alt {
                    let id = place(&mut g, &named("Ornithopter"), A, Zone::Hand);
                    let a = offered(&g, id).unwrap();
                    act(&mut g, A, a, &mut First).unwrap();
                    assert_eq!(g.stack.len(), 2);
                    solve(&mut g);
                    assert!(!g.is_tapped(src));
                }
            }
            66471 | 71707 => {
                let x = place(&mut g, &named("Forest"), A, Zone::Hand);
                if c.id == 66471 {
                    let s = place(&mut g, &c.def, A, BF);
                    if alt {
                        play(&mut g, &named("Island"), &mut First);
                    }
                    place(&mut g, &named("Forest"), A, Zone::Library);
                    activate(&mut g, s, 0, None);
                    assert_eq!(count(&g, A), 2 + usize::from(alt));
                } else {
                    if alt {
                        g.turn.active_player = B;
                    }
                    for _ in 0..3 {
                        place(&mut g, &named("Island"), A, Zone::Library);
                    }
                    spell(&mut g, c, vec![]);
                    solve(&mut g);
                    assert_eq!(g.player(A).unwrap().hand.len(), 4);
                }
                g.turn.priority_player = Some(A);
                assert_eq!(allowed(&g, x), !alt);
            }
            _ => unreachable!(),
        }
    }
}
fn entries(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let mut dm = Pick::default();
        match c.id {
            4969 | 30214 | 56688 | 75822 => {
                let num = if c.id == 56688 { 2 } else { 1 };
                if alt {
                    for _ in 0..num {
                        put(&mut g, if c.id == 4969 { "Mountain" } else { "Forest" });
                    }
                }
                let watcher = put(&mut g, "Tireless Tracker");
                let original = place(&mut g, &c.def, A, Zone::Hand);
                let k = g.object(original).unwrap().stable_id;
                let result = g
                    .move_object_with_etb_processing_with_dm(original, BF, &mut dm)
                    .unwrap();
                assert!(!result.pending);
                let x = g.find_object_by_stable_id(k).unwrap();
                if c.id == 75822 {
                    let n = if alt { 1 } else { 0 };
                    stats(&g, x, n, n);
                    assert_eq!(count(&g, A), 0);
                } else {
                    assert_eq!(
                        g.object(x).unwrap().zone,
                        if alt { BF } else { Zone::Graveyard }
                    );
                    assert_eq!(count(&g, A), usize::from(alt));
                    triggers(&mut g, watcher, usize::from(alt));
                }
            }
            14108 | 50975 => {
                let x = put(&mut g, "Forest");
                if alt {
                    g.tap(x);
                }
                if c.id == 50975 {
                    put(&mut g, "Island");
                }
                let src = enter(&mut g, &c.def, A);
                triggers(&mut g, src, 1);
                choose(&mut g, &mut dm);
                assert!(g.battlefield.contains(&src));
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
                if c.id == 50975 {
                    // The "when you do" damage is a separate reflexive trigger.
                    if g.stack.is_empty() {
                        triggers(&mut g, src, 1);
                    }
                    solve(&mut g);
                    assert_eq!(g.player(B).unwrap().life, 18);
                } else {
                    assert!(!g.battlefield.contains(&x));
                }
            }
            19454 | 19455 => {
                let n = if alt { "Bojuka Bog" } else { "Gemstone Mine" };
                let grave = place(&mut g, &named(n), A, Zone::Graveyard);
                let x = play(&mut g, &c.def, &mut Aim(grave));
                g.refresh_continuous_state().unwrap();
                assert_eq!(g.current_name(x).as_deref(), Some(n));
                assert!(g.current_has_subtype(x, Subtype::Cave));
                assert!(g.is_tapped(x));
                if alt {
                    triggers(&mut g, x, 1);
                } else {
                    assert_eq!(g.counter_count(x, CounterType::Mining), 3);
                }
            }
            20373 | 20374 | 22064 => {
                let watch = put(&mut g, "Soul Warden");
                if alt {
                    enter(&mut g, &named("Island"), A);
                }
                if c.id != 22064 || alt {
                    place(&mut g, &named("Forest"), A, Zone::Library);
                }
                if c.id == 22064 {
                    put(&mut g, "Mountain");
                }
                spell(
                    &mut g,
                    c,
                    if c.id == 22064 {
                        vec![Target::Player(B)]
                    } else {
                        vec![]
                    },
                );
                choose(&mut g, &mut dm);
                if c.id == 22064 {
                    assert_eq!(g.player(B).unwrap().life, if alt { 17 } else { 19 });
                } else {
                    triggers(&mut g, watch, 0);
                    let x = *g
                        .battlefield
                        .iter()
                        .find(|&&x| g.current_has_subtype(x, Subtype::Forest))
                        .unwrap();
                    assert!(g.current_is_creature(x));
                    assert_eq!(
                        g.counter_count(x, CounterType::PlusOnePlusOne),
                        if alt { 2 } else { 1 }
                    );
                }
            }
            22606 => {
                let s = place(&mut g, &c.def, A, BF);
                for p in [A, B] {
                    place(&mut g, &named("Forest"), p, Zone::Graveyard);
                }
                stage(&mut g, s, true, 1, vec![]);
                choose(&mut g, &mut dm);
                assert_eq!(count(&g, A), 1);
                assert_eq!(count(&g, B), 1);
            }
            47546 => {
                let x = put(&mut g, "Island");
                let y = put(&mut g, "Forest");
                if alt {
                    g.tap(x);
                }
                spell(&mut g, c, vec![]);
                solve(&mut g);
                assert!(!g.battlefield.contains(&x) && !g.battlefield.contains(&y));
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            }
            65452 => {
                let s = place(&mut g, &c.def, A, BF);
                lands(&mut g, A, if alt { 6 } else { 5 });
                let x = enter(&mut g, &named("Forest"), A);
                let mut q = pend(&mut g);
                q.entries.retain(|a| a.source == s);
                assert_eq!(q.entries.len(), usize::from(alt));
                if alt {
                    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Aim(x)).unwrap();
                    solve(&mut g);
                    stats(&g, x, 3, 3);
                }
            }
            76011 => {
                let y = put(&mut g, "Dryad Arbor");
                let s = place(&mut g, &c.def, A, BF);
                let watch = put(&mut g, "Soul Warden");
                if alt {
                    remove(&mut g, s);
                }
                let id = place(&mut g, &named("Clone"), A, Zone::Stack);
                let k = g.object(id).unwrap().stable_id;
                g.push_to_stack(StackEntry::new(id, A));
                resolve_stack_entry_with(&mut g, &mut Aim(y))
                    .unwrap()
                    .expect_complete();
                assert_eq!(
                    g.object(g.find_object_by_stable_id(k).unwrap())
                        .unwrap()
                        .zone,
                    if alt { BF } else { Zone::Graveyard }
                );
                triggers(&mut g, watch, usize::from(alt));
            }
            _ => unreachable!(),
        }
    }
}
fn destroy(c: &Case) {
    for alt in [false, true] {
        let mut g = three();
        let mut dm = Pick::default();
        let third = PlayerId(2);
        match c.id {
            9098 | 9100 | 9101 | 9102 => {
                let x = put(&mut g, "Forest");
                lands(&mut g, A, 2);
                lands(&mut g, B, 4);
                lands(&mut g, third, 4);
                let z = test(&mut g, third, Creature);
                let keep = place(&mut g, &named("Darksteel Citadel"), B, BF);
                spell(&mut g, c, vec![Target::Player(B)]);
                put(&mut g, "Mountain");
                if alt {
                    // Install the actual one-shot replacement, not the
                    // independent legacy shield-count bookkeeping.
                    g.push_to_stack(StackEntry::ability(
                        x,
                        A,
                        vec![ironsmith::Effect::regenerate(
                            ironsmith::ChooseSpec::SpecificObject(x),
                            Until::EndOfTurn,
                        )],
                    ));
                    solve(&mut g);
                    assert_eq!(g.regenerated_this_turn_count(x), 0);
                }
                choose(&mut g, &mut dm);
                assert_eq!(count(&g, A), usize::from(alt));
                assert_eq!(g.battlefield.contains(&x), alt);
                assert!(g.battlefield.contains(&keep));
                assert_eq!(count(&g, B), 1);
                assert_eq!(count(&g, third), 4);
                assert_eq!(g.damage_on(z), 4);
            }
            13812 | 13813 | 29909 | 29910 | 12889 => {
                let x = put(&mut g, "Island");
                let k = g.object(x).unwrap().stable_id;
                let s = place(&mut g, &c.def, A, BF);
                attach(&mut g, s, x);
                if matches!(c.id, 13813 | 29910 | 12889) && alt {
                    g.push_to_stack(StackEntry::ability(
                        s,
                        A,
                        vec![ironsmith::Effect::sacrifice(
                            ironsmith::ObjectFilter::land(),
                            1,
                        )],
                    ));
                    solve(&mut g);
                    assert_eq!(
                        g.object(g.find_object_by_stable_id(k).unwrap())
                            .unwrap()
                            .zone,
                        Zone::Graveyard
                    );
                } else {
                    if alt {
                        g.mark_damage(x, 6);
                        sba(&mut g);
                    } else {
                        spell_named(&mut g, "Stone Rain", vec![Target::Object(x)]);
                    }
                    assert!(g.battlefield.contains(&x));
                    assert_eq!(g.battlefield.contains(&s), c.id == 12889);
                    // Verify the protection by trying to destroy the surviving land again.
                    spell_named(&mut g, "Stone Rain", vec![Target::Object(x)]);
                    assert!(
                        g.battlefield.contains(&x),
                        "land should still be indestructible"
                    );
                }
            }
            15443 => {
                let x = put(&mut g, "Great Furnace");
                let src = place(&mut g, &c.def, A, BF);
                if alt {
                    attach(&mut g, src, x);
                }
                spell_named(&mut g, "Shatterstorm", vec![]);
                assert!(!g.battlefield.contains(&src));
                assert_eq!(g.battlefield.contains(&x), alt);
            }
            33473 => {
                let id = place(&mut g, &c.def, A, Zone::Hand);
                fund(&mut g, "4rr");
                test(&mut g, B, if alt { Land } else { Creature });
                assert!(offered(&g, id).is_none());
                test(&mut g, B, if alt { Creature } else { Land });
                assert!(offered(&g, id).is_some());
            }
            50721 | 62588 | 62589 => {
                let x = put(&mut g, "Island");
                let src = place(&mut g, &c.def, A, BF);
                let k = g.object(src).unwrap().stable_id;
                attach(&mut g, src, x);
                let y = if alt {
                    let y = put(&mut g, "Forest");
                    change(&mut g, y, Modification::AddAbility(StaticAbility::shroud()));
                    Some(y)
                } else {
                    None
                };
                if alt {
                    spell_named(&mut g, "Twiddle", vec![Target::Object(x)]);
                } else {
                    ironsmith::special_actions::perform_activate_mana_ability(
                        &mut g, A, x, 0, &mut First,
                    )
                    .unwrap();
                }
                triggers(&mut g, src, 1);
                choose(&mut g, &mut dm);
                sba(&mut g);
                if c.id == 50721 {
                    assert_eq!(g.player(A).unwrap().life, 18);
                } else {
                    assert!(!g.battlefield.contains(&x));
                    if let Some(y) = y {
                        assert_eq!(
                            g.object(src).unwrap().attached_to,
                            Some(AttachmentTarget::Object(y))
                        );
                    } else {
                        assert_eq!(
                            g.object(g.find_object_by_stable_id(k).unwrap())
                                .unwrap()
                                .zone,
                            Zone::Graveyard
                        );
                    }
                }
            }
            54702 | 64798 => {
                let x = place(
                    &mut g,
                    &named(if alt { "Island" } else { "Darksteel Citadel" }),
                    B,
                    BF,
                );
                if c.id == 54702 {
                    place(&mut g, &named("Island"), B, Zone::Graveyard);
                    spell(&mut g, c, vec![Target::Object(x)]);
                    solve(&mut g);
                    assert_eq!(g.player(B).unwrap().life, if alt { 18 } else { 19 });
                } else {
                    let y = place(&mut g, &named("Forest"), third, BF);
                    let s = place(&mut g, &c.def, A, BF);
                    for _ in 0..3 {
                        place(&mut g, &named("Forest"), A, Zone::Library);
                    }
                    stage(
                        &mut g,
                        s,
                        true,
                        0,
                        vec![Target::Object(x), Target::Object(y)],
                    );
                    choose(&mut g, &mut dm);
                    assert_eq!(count(&g, A), 1 + usize::from(alt));
                }
                assert_eq!(g.battlefield.contains(&x), !alt);
            }
            73699 => {
                // Fix X before extracting the target requirements. Check the
                // empty assignment directly, without searching all possible X.
                if alt {
                    put(&mut g, "Mountain");
                }
                let s = place(&mut g, &c.def, A, Zone::Stack);
                g.object_mut(s).unwrap().x_value = Some(0);
                let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                    &g,
                    c.def.spell_effect.as_ref().unwrap(),
                    A,
                    Some(s),
                    None,
                );
                let mut e = StackEntry::new(s, A).with_x(0);
                e.target_assignments =
                    ironsmith::game_loop::build_target_assignments(&req, &[], 0).unwrap();
                g.push_to_stack(e);
                solve(&mut g);
                assert_eq!(g.player(A).unwrap().life, 20);
                assert_eq!(count(&g, A), usize::from(alt));
            }
            _ => unreachable!(),
        }
    }
}
fn grant(c: &Case) {
    if c.id >= 76811 {
        let cases: &[(usize, bool)] = match c.id {
            76812 => &[
                (36, false),
                (37, true),
                (41, true),
                (43, true),
                (47, true),
                (49, false),
                (53, true),
                (59, true),
                (61, true),
                (67, true),
                (71, true),
                (73, true),
                (79, true),
                (83, true),
                (89, true),
                (91, false),
                (97, true),
            ],
            76813 => &[(100, false), (101, true), (102, false), (103, true)],
            _ => &[(3, true), (4, false)],
        };
        let d = named("Island");
        for &(n, prime) in cases {
            let mut g = game();
            place(&mut g, &c.def, A, BF);
            for _ in 1..n {
                place(&mut g, &d, A, BF);
            }
            enter(&mut g, &d, A);
            at(&mut g, Step::End);
            assert_eq!(g.stack.len(), usize::from(prime), "lands={n}");
            if prime {
                if c.id == 76811 {
                    let mut h = g.clone();
                    put(&mut h, "Island");
                    solve(&mut h);
                    assert!(tokens(&h).is_empty());
                }
                solve(&mut g);
                assert_eq!(
                    g.counter_count(tokens(&g)[0], CounterType::PlusOnePlusOne),
                    n as u32
                );
            }
        }
        return;
    }
    for alt in [false, true] {
        let mut g = game();
        let mut dm = Pick::default();
        match c.id {
            13395 | 13397 => {
                put(&mut g, "Swamp");
                let x = test(&mut g, B, Creature);
                spell(&mut g, c, vec![Target::Object(x)]);
                put(&mut g, "Snow-Covered Swamp");
                if alt {
                    g.push_to_stack(StackEntry::ability(
                        x,
                        A,
                        vec![ironsmith::Effect::prevent_all_damage(Until::EndOfTurn)],
                    ));
                    solve(&mut g);
                }
                solve(&mut g);
                assert_eq!(g.damage_on(x), if alt { 0 } else { 2 });
                assert_eq!(g.player(A).unwrap().life, if alt { 20 } else { 22 });
            }
            16710 => {
                for _ in 0..if alt { 2 } else { 1 } {
                    place(&mut g, &c.def, A, BF);
                }
                for _ in 0..3 {
                    let x = put(&mut g, "Island");
                    use_mana(&mut g, x);
                }
                at(&mut g, Step::End);
                assert_eq!(g.stack.len(), if alt { 2 } else { 1 });
                while !g.stack.is_empty() {
                    choose(&mut g, &mut dm);
                }
                assert_eq!(count(&g, A), if alt { 1 } else { 2 });
            }
            16850 => {
                if alt {
                    put(&mut g, "Glorious Anthem");
                }
                let w = put(&mut g, "Soul Warden");
                fund(&mut g, "r");
                let id = place(&mut g, &c.def, A, Zone::Hand);
                let a = offered(&g, id).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                solve(&mut g);
                assert_eq!(tokens(&g).len(), 2);
                let q = pend(&mut g);
                assert_eq!(q.entries.iter().filter(|e| e.source == w).count(), 2);
                sba(&mut g);
                assert_eq!(tokens(&g).len(), if alt { 2 } else { 0 });
            }
            24467 => {
                let src = place(&mut g, &c.def, A, BF);
                let x = put(&mut g, "Forest");
                let k = g.object(x).unwrap().stable_id;
                fund(&mut g, "2");
                let a = activate_action(&g, src).unwrap();
                act(&mut g, A, a, &mut Aim(x)).unwrap();
                assert!(
                    g.player(A)
                        .unwrap()
                        .hand
                        .contains(&g.find_object_by_stable_id(k).unwrap())
                );
                assert_eq!(g.stack.last().unwrap().targets, [Target::Object(x)]);
                assert!(!valid(&g));
                solve(&mut g);
            }
            26991 | 26992 => {
                let x = place(&mut g, &c.def, A, BF);
                g.remove_summoning_sickness(x);
                assert!(!ironsmith::can_attack(g.object(x).unwrap(), &g));
                let m = place(&mut g, &named("Mountain"), if alt { A } else { B }, BF);
                assert!(ironsmith::can_attack(g.object(x).unwrap(), &g));
                let (co, _) = declare(&mut g, x);
                g.combat = Some(co);
                remove(&mut g, m);
                assert!(ironsmith::combat_state::is_attacking(
                    g.combat.as_ref().unwrap(),
                    x
                ));
            }
            27595 => {
                let x = place(
                    &mut g,
                    &named(if alt { "Mountain" } else { "Island" }),
                    B,
                    BF,
                );
                let s = place(&mut g, &c.def, A, BF);
                attach(&mut g, s, x);
                let y = put(&mut g, "Goblin Guide");
                stats(&g, y, 2, if alt { 4 } else { 2 });
            }
            27634 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = put(&mut g, "Forest");
                g.move_object_by_effect(s, Zone::Graveyard).unwrap();
                triggers(&mut g, s, 1);
                assert_eq!(g.stack.last().unwrap().targets, [Target::Object(x)]);
                solve(&mut g);
                assert!(!g.battlefield.contains(&x));
            }
            29975 => {
                lands(&mut g, A, if alt { 2 } else { 1 });
                let x = place(&mut g, &c.def, A, Zone::Hand);
                fund(&mut g, "2g");
                for _ in 0..4 {
                    place(&mut g, &named("Forest"), A, Zone::Library);
                }
                let a = offered(&g, x).unwrap();
                act(&mut g, A, a, &mut dm).unwrap();
                assert_eq!(count(&g, A), usize::from(alt));
                assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
                choose(&mut g, &mut dm);
                assert_eq!(count(&g, A), 2 + usize::from(alt));
            }
            35412 | 35414 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = put(&mut g, "Forest");
                stage(&mut g, s, false, 0, vec![Target::Player(A)]);
                let y = place(&mut g, &named("Island"), if alt { A } else { B }, BF);
                solve(&mut g);
                let z = put(&mut g, "Swamp");
                stats(&g, x, 3, 3);
                assert_eq!(g.current_is_creature(y), alt);
                assert!(!g.current_is_creature(z));
                g.remove_summoning_sickness(x);
                use_mana(&mut g, x);
                assert_eq!(g.player(A).unwrap().mana_pool.green, 1);
            }
            43512 | 43513 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = put(&mut g, "Snow-Covered Island");
                let y = put(&mut g, "Island");
                stage(&mut g, s, false, 0, vec![Target::Object(x)]);
                choose(&mut g, &mut dm);
                assert!(g.current_has_subtype(x, Mountain) && g.current_has_subtype(y, Island));
                assert_eq!(g.current_name(x).as_deref(), Some("Snow-Covered Island"));
                assert!(
                    g.current_has_supertype(x, Supertype::Snow)
                        && g.current_has_supertype(x, Supertype::Basic)
                );
            }
            44381 => {
                lands(&mut g, A, 3);
                for _ in 0..3 {
                    place(&mut g, &named("Forest"), A, Zone::Library);
                }
                spell(&mut g, c, vec![]);
                let n = if alt { 2 } else { 1 };
                g.stack.last_mut().unwrap().x_value = Some(n);
                assert_eq!(count(&g, A), 3);
                choose(&mut g, &mut dm);
                assert_eq!(count(&g, A), 3 - n as usize);
                assert_eq!(g.player(A).unwrap().hand.len(), n as usize);
            }
            45542 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, A, Creature);
                let l = put(&mut g, "Forest");
                stage(&mut g, s, false, 2, vec![]);
                if alt {
                    put(&mut g, "Forest");
                }
                solve(&mut g);
                remove(&mut g, l);
                let y = test(&mut g, A, Creature);
                stats(&g, y, 3, 6);
                let n = if alt { 2 } else { 1 };
                stats(&g, x, 3 + n, 6 + n);
            }
            46293..=46295 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = put(&mut g, "Forest");
                let y = put(&mut g, "Island");
                activate(&mut g, s, 0, Some(x));
                let blaze = CounterType::Named("blaze".into());
                assert_eq!(g.counter_count(x, blaze.clone()), 1);
                remove(&mut g, s);
                if alt {
                    g.add_counters(x, blaze.clone(), 1).unwrap();
                }
                if c.id == 46295 {
                    let n = g.counter_count(x, blaze.clone());
                    g.remove_counters(x, blaze.clone(), n, None, None).unwrap();
                    g.add_counters(y, blaze, n).unwrap();
                }
                at(&mut g, Step::Upkeep);
                if c.id == 46295 {
                    assert!(g.stack.is_empty());
                } else {
                    assert_eq!(g.stack.len(), 1);
                    solve(&mut g);
                    assert_eq!(g.player(A).unwrap().life, 19);
                }
            }
            50679 => {
                place(
                    &mut g,
                    &named(if alt { "Island" } else { "Grizzly Bears" }),
                    B,
                    Zone::Hand,
                );
                spell(&mut g, c, vec![Target::Player(B)]);
                solve(&mut g);
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(alt));
                assert_eq!(g.player(A).unwrap().graveyard.len(), usize::from(!alt));
            }
            51656 => {
                let x = put(&mut g, "Forest");
                if alt {
                    g.tap(x);
                }
                spell(&mut g, c, vec![]);
                solve(&mut g);
                let a = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .rev()
                    .find(|a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==x))
                    .unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                assert_eq!(g.player(A).unwrap().mana_pool.black, 1);
                assert!(!g.battlefield.contains(&x));
            }
            64048 => {
                let x = put(&mut g, "Island");
                let y = place(&mut g, &named("Forest"), B, BF);
                let l = place(
                    &mut g,
                    &named("Forest"),
                    A,
                    if alt { Zone::Library } else { Zone::Graveyard },
                );
                spell(&mut g, c, vec![]);
                solve(&mut g);
                assert!(!g.battlefield.contains(&x) && !g.battlefield.contains(&y));
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
                assert_eq!(g.player(B).unwrap().hand.len(), 1);
                assert!(g.object(l).is_some());
            }
            69004 => {
                let s = place(&mut g, &c.def, A, BF);
                if alt {
                    lands(&mut g, A, 3);
                }
                fund(&mut g, "2bb");
                let a = activate_action(&g, s).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                assert_eq!(count(&g, A), 0);
                assert!(tokens(&g).is_empty());
                solve(&mut g);
                stats(&g, tokens(&g)[0], 5, 5);
            }
            71953 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = put(&mut g, "Mountain");
                for _ in 0..4 {
                    put(&mut g, "Mountain");
                }
                let y = enter(&mut g, &named("Mountain"), A);
                triggers(&mut g, s, 1);
                g.stack.last_mut().unwrap().targets = vec![Target::Player(B)];
                remove(&mut g, if alt { y } else { x });
                solve(&mut g);
                assert_eq!(g.player(B).unwrap().life, if alt { 17 } else { 20 });
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "play" => plays(c),
        "entry" => entries(c),
        "destroy" => destroy(c),
        "grant" => grant(c),
        _ => unreachable!(),
    }
}
