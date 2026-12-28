//! Horizon Explorer through Ice Cave.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, CastingMethod, CombatState, DecisionMaker,
    LegalAction, OptionalCostsPaid, StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue,
    Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::{BlockerDeclaration, SelectFirstDecisionMaker as First},
    decisions::context::{
        BooleanContext, NumberContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        apply_blocker_declarations, execute_combat_damage_step, generate_and_queue_step_triggers,
        put_triggers_on_stack_with_dm, queue_combat_damage_triggers, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    rules::state_based::apply_state_based_actions_with,
};
const BF: Zone = Zone::Battlefield;
const P: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct Pick {
    choice: Option<ObjectId>,
    target: Option<Target>,
    decline: bool,
    number: Option<u32>,
}
impl Pick {
    fn target(t: Target) -> Self {
        Self {
            target: Some(t),
            ..Default::default()
        }
    }
}
impl DecisionMaker for Pick {
    fn decide_number(&mut self, g: &GameState, c: &NumberContext) -> u32 {
        self.number
            .map_or_else(|| First.decide_number(g, c), |n| n.clamp(c.min, c.max))
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.decline && c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if let Some(id) = self.choice
            && c.candidates.iter().any(|v| v.legal && v.id == id)
        {
            return vec![id];
        }
        First.decide_objects(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(t) = self.target.clone() {
            assert!(c.requirements[0].legal_targets.contains(&t));
            vec![t]
        } else {
            First.decide_targets(g, c)
        }
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(v) = c.options.iter().find(|v| {
            v.legal
                && if self.decline {
                    v.description.contains("return")
                } else {
                    self.choice.is_some() && v.object_id == self.choice
                }
        }) {
            return vec![v.index];
        }
        First.decide_options(g, c)
    }
}
fn d(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().split(|c:char|!c.is_ascii_alphanumeric()).filter(|s|!s.is_empty()).collect::<Vec<_>>().join("-"),"faces":[n]})).remove(0)
}
fn add(g: &mut GameState, n: &str, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(&d(n), p, BF)
}
fn resolve(g: &mut GameState, mut dm: Pick) {
    resolve_stack_entry_with(g, &mut dm)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn pop(g: &mut GameState) {
    resolve(g, Pick::default())
}
fn play(g: &mut GameState, def: &CardDefinition, ts: &[ObjectId], dm: Pick) -> ObjectId {
    let x = g.create_object_from_definition(def, A, Zone::Stack);
    let key = g.object(x).unwrap().stable_id;
    let mut e = StackEntry::new(x, A);
    e.targets = ts.iter().copied().map(Target::Object).collect();
    if ts.len() > 1 {
        let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            g,
            def.spell_effect.as_ref().unwrap(),
            A,
            Some(x),
            None,
        );
        e.target_assignments =
            ironsmith::game_loop::build_target_assignments(&req, &e.targets, 0).unwrap();
    }
    g.push_to_stack(e);
    resolve(g, dm);
    g.find_object_by_stable_id(key).unwrap()
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue, x: ObjectId, n: usize, t: Option<Target>) {
    q.entries.retain(|v| v.source == x);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut Pick {
            target: t,
            ..Default::default()
        },
    )
    .unwrap();
}
const BEAR: &str = "Runeclaw Bear";
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let id = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(id, A, EffectTarget::Specific(x), m).until(Until::Forever),
    );
    g.refresh_continuous_state().unwrap();
}
fn permanent(g: &mut GameState, c: &Case) -> ObjectId {
    g.create_object_from_definition(&c.def, A, BF)
}
fn sba(g: &mut GameState) {
    apply_state_based_actions_with(g, &mut First).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn step(g: &mut GameState, x: ObjectId, s: Step, t: Option<ObjectId>) {
    g.turn.phase = if s == Step::End {
        Phase::Ending
    } else {
        Phase::Combat
    };
    g.turn.step = Some(s);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    stack(g, q, x, 1, t.map(Target::Object));
}
fn action(g: &GameState, x: ObjectId, n: usize) -> Option<LegalAction> {
    let i = g
        .current_abilities(x)?
        .iter()
        .enumerate()
        .filter(|(_, a)| matches!(&a.kind, AbilityKind::Activated(_)))
        .nth(n)?
        .0;
    ironsmith::compute_legal_actions(g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::ActivateAbility{source,ability_index,..}if *source==x&&*ability_index==i))
}
fn activate(g: &mut GameState, x: ObjectId, n: usize, cost: &str, t: Option<ObjectId>) {
    fund(g, cost);
    g.turn.priority_player = Some(A);
    g.refresh_continuous_state().unwrap();
    let a = action(g, x, n).expect("expected activation");
    let mut dm = Pick {
        target: t.map(Target::Object),
        ..Default::default()
    };
    act(g, A, a, &mut dm).unwrap();
}
fn attack(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    g.refresh_continuous_state().unwrap();
    let mut q = TriggerQueue::new();
    let mut combat = CombatState::default();
    let attacks: Vec<_> = ids
        .iter()
        .map(|&x| AttackerDeclaration {
            creature: x,
            target: AttackTarget::Player(B),
        })
        .collect();
    ironsmith::apply_attacker_declarations(g, &mut combat, &mut q, &attacks).unwrap();
    g.combat = Some(combat);
    q
}
fn pt(g: &mut GameState, x: ObjectId, a: i32, b: i32) {
    g.refresh_continuous_state().unwrap();
    assert_eq!(
        (g.current_power(x), g.current_toughness(x)),
        (Some(a), Some(b))
    );
}
fn out(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, Zone::Exile).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn bear(g: &mut GameState) -> ObjectId {
    add(g, BEAR, A)
}
fn give(g: &mut GameState, n: &str, z: Zone) -> ObjectId {
    g.create_object_from_definition(&d(n), A, z)
}
fn entry(g: &mut GameState, c: &Case, t: Option<ObjectId>) -> ObjectId {
    let x = play(g, &c.def, &[], Pick::default());
    let q = pending(g);
    stack(g, q, x, 1, t.map(Target::Object));
    x
}

fn attackers(g: &mut GameState, x: ObjectId, ids: &[ObjectId]) {
    for &id in ids {
        g.remove_summoning_sickness(id);
        g.untap(id);
    }
    let q = attack(g, ids);
    stack(g, q, x, 1, None);
}
const M: CounterType = CounterType::MinusOneMinusOne;
fn begin(g: &mut GameState, x: ObjectId) {
    g.remove_summoning_sickness(x);
    attack(g, &[x]);
}
fn hit(g: &mut GameState, first: bool) -> TriggerQueue {
    g.turn.step = Some(Step::CombatDamage);
    let co = g.combat.clone().unwrap();
    let ev = execute_combat_damage_step(g, &co, first);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(g, &ev, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn dies(g: &mut GameState, x: ObjectId) {
    let k = g.object(x).unwrap().stable_id;
    sba(g);
    assert_eq!(
        g.object(g.find_object_by_stable_id(k).unwrap())
            .unwrap()
            .zone,
        Zone::Graveyard
    );
}
fn library(g: &mut GameState) {
    for _ in 0..6 {
        give(g, BEAR, Zone::Library);
    }
}
fn hand(g: &GameState) -> usize {
    g.player(A).unwrap().hand.len()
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
fn actions(g: &GameState, id: ObjectId) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        .collect()
}
fn prototype(a: &LegalAction) -> bool {
    let LegalAction::CastSpell {
        casting_method: m, ..
    } = a
    else {
        unreachable!()
    };
    match m {
        CastingMethod::AlternativePrice { prototype, .. } => prototype.is_some(),
        _ => matches!(
            m.origin_method(),
            CastingMethod::Alternative(_)
                | CastingMethod::PlayFrom {
                    use_alternative: Some(_),
                    ..
                }
        ),
    }
}
fn mana(g: &GameState, id: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::ActivateManaAbility{source,..} if *source==id))
}
fn fresh(g: &mut GameState, s: ObjectId, t: Option<Target>) {
    let q = pending(g);
    stack(g, q, s, 1, t);
}
fn land(g: &GameState, id: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::PlayLand{land_id}if *land_id==id))
}
fn kind(g: &GameState, s: Subtype) -> Vec<ObjectId> {
    g.objects_in_zone(BF)
        .into_iter()
        .filter(|&x| g.current_has_subtype(x, s))
        .collect()
}
fn moved(g: &mut GameState, n: &str) -> ObjectId {
    let z = give(g, n, Zone::Hand);
    g.move_object_by_effect(z, BF).unwrap()
}
fn actual(g: &mut GameState, z: ObjectId, dm: &mut Pick) {
    let a = actions(g, z).into_iter().next().expect("cast available");
    act(g, A, a, dm).unwrap();
}
fn early(c: &Case) {
    let mut g = game();
    match c.id {
        31484 => {
            let x = g.create_object_from_definition(&c.def, A, Zone::Graveyard);
            let key = g.object(x).unwrap().stable_id;
            fund(&mut g, "2g");
            moved(&mut g, "Forest");
            fresh(&mut g, x, None);
            assert_eq!(g.object(x).unwrap().zone, Zone::Graveyard);
            let mut h = g.clone();
            out(&mut h, x);
            pop(&mut h);
            assert_eq!(hand(&h), 0);
            pop(&mut g);
            assert_eq!(
                g.object(g.find_object_by_stable_id(key).unwrap())
                    .unwrap()
                    .zone,
                Zone::Hand
            );
            assert!(g.stack.is_empty());
        }
        31528 => {
            let x = permanent(&mut g, c);
            let b = bear(&mut g);
            g.move_object_by_effect(x, Zone::Graveyard).unwrap();
            fresh(&mut g, x, None);
            assert_eq!(g.stack[0].targets, vec![Target::Object(b)]);
            pop(&mut g);
            pt(&mut g, b, 0, 0);
        }
        31542 => {
            for (n, legal) in [
                ("Mulldrifter", false),
                ("Ingot Chewer", false),
                ("Spitebellows", false),
                ("Shriekmaw", false),
                ("Wispmare", true),
            ] {
                let mut h = game();
                let z = h.create_object_from_definition(&d(n), B, Zone::Stack);
                h.push_to_stack(
                    StackEntry::new(z, B).with_casting_method(CastingMethod::Alternative(0)),
                );
                let s = h.create_object_from_definition(&c.def, A, Zone::Hand);
                fund(&mut h, "1u");
                assert_eq!(!actions(&h, s).is_empty(), legal, "{n}");
            }
        }
        31543 => {
            let x = permanent(&mut g, c);
            library(&mut g);
            for _ in 0..5 {
                give(&mut g, BEAR, Zone::Hand);
            }
            attackers(&mut g, x, &[x]);
            let n = g.current_power(x).unwrap() as usize;
            add(&mut g, "Teferi's Ageless Insight", A);
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().graveyard.len(), n);
            assert_eq!(hand(&g), 5 + n);
        }
        31566 => {
            let x = play(&mut g, &c.def, &[], Pick::default());
            let mut q = pending(&mut g);
            q.entries.retain(|e| e.source == x);
            assert_eq!(q.entries.len(), 1);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            assert!(g.stack.is_empty());
            let b = bear(&mut g);
            let s = play(&mut g, &c.def, &[], Pick::default());
            fresh(&mut g, s, Some(Target::Object(b)));
            pop(&mut g);
            assert!(!g.battlefield.contains(&b));
        }
        31596 => {
            for other in [false, true] {
                let mut h = game();
                let x = h.create_object_from_definition(&c.def, A, Zone::Stack);
                let k = h.object(x).unwrap().stable_id;
                h.push_to_stack(StackEntry::new(x, A));
                if other {
                    let z = give(&mut h, "Lightning Bolt", Zone::Hand);
                    fund(&mut h, "r");
                    actual(&mut h, z, &mut Pick::target(Target::Player(B)));
                    pop(&mut h);
                }
                pop(&mut h);
                let id = h.find_object_by_stable_id(k).unwrap();
                assert_eq!(h.counter_count(id, M), if other { 0 } else { 2 });
            }
        }
        31617 => {
            let a = bear(&mut g);
            change(
                &mut g,
                a,
                Modification::AddAbility(StaticAbility::indestructible()),
            );
            assert!(g.object_has_ability(a, &StaticAbility::indestructible()));
            play(&mut g, &c.def, &[], Pick::default());
            assert!(!g.object_has_ability(a, &StaticAbility::indestructible()));
            assert_eq!(g.damage_on(a), 5);
            dies(&mut g, a);
        }
        31631 | 31854 | 31855 => {
            let desert = c.id == 31631;
            let n = if desert { "Desert" } else { "Forest" };
            if desert {
                add(&mut g, n, A);
            }
            for _ in 0..2 {
                give(&mut g, n, Zone::Library);
            }
            let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let mut e = StackEntry::new(x, A);
            if !desert {
                let mut paid = OptionalCostsPaid::from_costs(&c.def.optional_costs);
                paid.pay_times(0, 1);
                g.object_mut(x).unwrap().optional_costs_paid = paid.clone();
                e = e.with_optional_costs_paid(paid);
            }
            g.push_to_stack(e);
            pop(&mut g);
            if desert {
                assert_eq!(kind(&g, Subtype::Desert).len(), 3);
                assert_eq!(kind(&g, Subtype::Zombie).len(), 2);
            } else {
                let lands = kind(&g, Subtype::Forest);
                assert_eq!(lands.len(), 2);
                for &l in &lands {
                    assert!(g.object_has_ability(l, &StaticAbility::haste()));
                    assert!(ironsmith::can_attack(g.object(l).unwrap(), &g));
                    assert!(mana(&g, l));
                }
                if c.id == 31855 {
                    let l = lands[0];
                    change(&mut g, l, Modification::RemoveAllAbilities);
                    assert!(!ironsmith::can_attack(g.object(l).unwrap(), &g));
                    g.remove_summoning_sickness(l);
                    assert!(ironsmith::can_attack(g.object(l).unwrap(), &g));
                } else {
                    ironsmith::turn::execute_cleanup_step(&mut g);
                    for l in lands {
                        pt(&mut g, l, 3, 3);
                        assert!(g.object_has_ability(l, &StaticAbility::haste()));
                    }
                }
            }
        }
        31674 => {
            let x = permanent(&mut g, c);
            give(&mut g, "Lightning Bolt", Zone::Library);
            g.create_object_from_definition(&d(BEAR), B, Zone::Library);
            fund(&mut g, "r");
            attackers(&mut g, x, &[x]);
            pop(&mut g);
            assert_eq!(g.player(B).unwrap().hand.len(), 1);
            g.turn.priority_player = Some(A);
            let id = g.player(A).unwrap().hand[0];
            actual(&mut g, id, &mut Pick::target(Target::Player(B)));
            pop(&mut g);
            assert_eq!(g.turn.step, Some(Step::DeclareAttackers));
            assert_eq!(g.player(B).unwrap().life, 17);
        }
        _ => unreachable!(),
    }
}
fn h_cards(c: &Case) {
    let mut g = game();
    match c.id {
        31704 => {
            for d in &c.faces {
                g.register_linked_face_definition(d);
            }
            let x = g.create_object_from_definition(&c.faces[1], A, BF);
            let y = bear(&mut g);
            g.remove_summoning_sickness(y);
            assert!(!mana(&g, y));
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::add_lore_counters_and_check_chapters(&mut g, x, 2, &mut q)
                .unwrap();
            q.entries.retain(|e| {
                e.ability
                    .trigger
                    .saga_chapters()
                    .is_some_and(|ns| ns.contains(&2))
            });
            stack(&mut g, q, x, 1, None);
            pop(&mut g);
            assert!(mana(&g, y));
            ironsmith::turn::execute_cleanup_step(&mut g);
            g.turn.phase = Phase::FirstMain;
            g.turn.step = None;
            g.turn.priority_player = Some(A);
            assert!(mana(&g, y));
            out(&mut g, x);
            assert!(!mana(&g, y));
        }
        31720 => {
            let z = give(&mut g, "Forest", Zone::Library);
            let k = g.object(z).unwrap().stable_id;
            let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let key = g.object(s).unwrap().stable_id;
            g.object_mut(s).unwrap().x_value = Some(1);
            g.push_to_stack(StackEntry::new(s, A).with_x(1));
            pop(&mut g);
            let x = g.find_object_by_stable_id(key).unwrap();
            fresh(&mut g, x, None);
            pop(&mut g);
            out(&mut g, x);
            let y = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(g.object(y).unwrap().zone, Zone::Exile);
            assert!(land(&g, y));
        }
        31729 | 31733 => {
            for proto in [false, true] {
                let mut h = game();
                play(&mut h, &d("Raise the Alarm"), &[], Pick::default());
                let t = kind(&h, Subtype::Soldier)[0];
                h.add_counters(t, P, 2).unwrap();
                let x = h.create_object_from_definition(&c.def, A, Zone::Hand);
                let k = h.object(x).unwrap().stable_id;
                fund(&mut h, if proto { "2uu" } else { "9" });
                let a = actions(&h, x)
                    .into_iter()
                    .find(|a| prototype(a) == proto)
                    .unwrap();
                act(&mut h, A, a, &mut First).unwrap();
                resolve(
                    &mut h,
                    Pick {
                        choice: Some(t),
                        ..Default::default()
                    },
                );
                let y = h.find_object_by_stable_id(k).unwrap();
                assert!(h.current_has_subtype(y, Subtype::Soldier));
                assert!(h.object_has_card_type(y, CardType::Artifact));
                assert_eq!(h.counter_count(y, P), 0);
                let n = if proto { 3 } else { 7 };
                pt(&mut h, y, n, n);
            }
        }
        31783 | 31786 | 31787 => {
            let x = permanent(&mut g, c);
            let cat = add(&mut g, "Savannah Lions", A);
            let b = bear(&mut g);
            step(&mut g, x, Step::End, None);
            pop(&mut g);
            let r = kind(&g, Subtype::Rat)[0];
            assert_eq!(g.object(r).unwrap().owner, B);
            assert_eq!(g.current_controller(r), Some(B));
            if c.id == 31786 {
                assert!(ironsmith::can_block(
                    g.object(r).unwrap(),
                    g.object(cat).unwrap(),
                    &g
                ));
                change(
                    &mut g,
                    r,
                    Modification::AddAbility(StaticAbility::unblockable()),
                );
                assert!(!ironsmith::can_block(
                    g.object(r).unwrap(),
                    g.object(cat).unwrap(),
                    &g
                ));
            }
            g.move_object_by_effect(r, Zone::Graveyard).unwrap();
            fresh(&mut g, x, None);
            pop(&mut g);
            for id in [x, cat] {
                assert_eq!(g.counter_count(id, P), 1);
            }
            assert_eq!(g.counter_count(b, P), 0);
        }
        31819 => {
            let a = bear(&mut g);
            let x = play(&mut g, &c.def, &[], Pick::default());
            fresh(&mut g, x, Some(Target::Player(B)));
            pop(&mut g);
            assert_eq!(g.counter_count(a, CounterType::Deathtouch), 0);
            assert_eq!(g.counter_count(x, CounterType::Deathtouch), 0);
        }
        31837 => {
            for mask in 0..4 {
                let mut h = game();
                let a = bear(&mut h);
                let b = add(&mut h, "Hill Giant", B);
                let x = play(&mut h, &c.def, &[], Pick::default());
                fresh(&mut h, x, None);
                assert_eq!(
                    h.stack[0].targets,
                    vec![Target::Object(a), Target::Object(b)]
                );
                for (bit, y) in [(1, a), (2, b)] {
                    if mask & bit != 0 {
                        change(&mut h, y, Modification::AddAbility(StaticAbility::shroud()));
                    }
                }
                pop(&mut h);
                assert_eq!(h.damage_on(b), if mask == 0 { 2 } else { 0 });
            }
        }
        _ => unreachable!(),
    }
}
fn middle(c: &Case) {
    let mut g = game();
    match c.id {
        31843 => {
            let x = permanent(&mut g, c);
            g.remove_summoning_sickness(x);
            let y = add(&mut g, BEAR, B);
            g.remove_summoning_sickness(y);
            g.turn.active_player = B;
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            let mut co = CombatState::default();
            let mut q = TriggerQueue::new();
            ironsmith::apply_attacker_declarations(
                &mut g,
                &mut co,
                &mut q,
                &[AttackerDeclaration {
                    creature: y,
                    target: AttackTarget::Player(A),
                }],
            )
            .unwrap();
            g.combat = Some(co);
            activate(&mut g, x, 0, "1rg", Some(y));
            let mut h = g.clone();
            pop(&mut h);
            assert!(!h.battlefield.contains(&y) && !h.battlefield.contains(&x));
            change(&mut g, y, Modification::AddAbility(StaticAbility::flying()));
            pop(&mut g);
            assert!(g.battlefield.contains(&x) && g.battlefield.contains(&y));
        }
        31852 | 31853 => {
            permanent(&mut g, c);
            let y = bear(&mut g);
            let z = give(&mut g, "Grim Giganotosaurus", Zone::Hand);
            fund(&mut g, "2r");
            for ty in [None, Some(Subtype::Dinosaur), Some(Subtype::Goblin)] {
                let mut h = g.clone();
                if let Some(t) = ty {
                    change(&mut h, y, Modification::AddSubtypes(vec![t]));
                    change(&mut h, z, Modification::AddSubtypes(vec![Subtype::Goblin]));
                }
                begin(&mut h, y);
                hit(&mut h, false);
                assert_eq!(h.player(B).unwrap().life, 18);
                out(&mut h, y);
                h.combat = None;
                h.turn.phase = Phase::NextMain;
                h.turn.step = None;
                h.turn.priority_player = Some(A);
                assert_eq!(!actions(&h, z).is_empty(), ty.is_some());
            }
        }
        31862 => {
            let x = bear(&mut g);
            let y = bear(&mut g);
            let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let mut e = StackEntry::new(s, A).with_casting_method(CastingMethod::Alternative(0));
            e.targets = vec![Target::Object(x)];
            g.push_to_stack(e);
            pop(&mut g);
            fresh(&mut g, x, None);
            pop(&mut g);
            pt(&mut g, y, 3, 3);
            let z = bear(&mut g);
            pt(&mut g, z, 2, 2);
        }
        31865 | 31866 => {
            let a = add(&mut g, "Sol Ring", A);
            let b = add(&mut g, "Sol Ring", B);
            let z = give(&mut g, "Sol Ring", Zone::Graveyard);
            change(&mut g, a, Modification::ChangeController(B));
            change(&mut g, b, Modification::ChangeController(A));
            let k = g.object(a).unwrap().stable_id;
            let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(s, A).with_targets(vec![Target::Player(A)]));
            pop(&mut g);
            assert!(
                g.player(A)
                    .unwrap()
                    .hand
                    .contains(&g.find_object_by_stable_id(k).unwrap())
            );
            assert!(g.battlefield.contains(&b));
            assert_eq!(g.object(z).unwrap().zone, Zone::Graveyard);
        }
        31867 | 31868 => {
            let z = give(&mut g, "Sol Ring", Zone::Hand);
            fund(&mut g, "1");
            actual(&mut g, z, &mut Pick::default());
            pop(&mut g);
            let x = permanent(&mut g, c);
            for n in [
                "Forest",
                "Island",
                "Bonesplitter",
                "Ornithopter",
                "Runeclaw Bear",
            ] {
                give(&mut g, n, Zone::Library);
            }
            step(&mut g, x, Step::End, None);
            pop(&mut g);
            assert_eq!(hand(&g), 1);
            let h = g.player(A).unwrap().hand[0];
            assert!(g.object_has_card_type(h, CardType::Artifact));
        }
        31869 => {
            let x = add(&mut g, "Forest", B);
            let key = g.object(x).unwrap().stable_id;
            change(
                &mut g,
                x,
                Modification::AddCardTypes(vec![CardType::Creature]),
            );
            change(
                &mut g,
                x,
                Modification::SetPowerToughness {
                    power: 2.into(),
                    toughness: 2.into(),
                    sublayer: ironsmith::continuous::PtSublayer::Setting,
                },
            );
            play(&mut g, &c.def, &[x], Pick::default());
            let y = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(g.object(y).unwrap().zone, Zone::Exile);
            assert!(!land(&g, y));
            let z = give(&mut g, "Forest", Zone::Hand);
            assert!(land(&g, z));
        }
        31889 | 31890 | 31923 | 31926 => {
            let hurska = c.id < 31900;
            let x = permanent(&mut g, c);
            let y = bear(&mut g);
            if hurska {
                fund(&mut g, "g");
                g.push_to_stack(StackEntry::ability(
                    y,
                    A,
                    vec![ironsmith::Effect::gain_life(3)],
                ));
                pop(&mut g);
                fresh(&mut g, x, None);
                assert!(g.stack.last().unwrap().targets.is_empty());
                let mut h = g.clone();
                resolve(
                    &mut h,
                    Pick {
                        decline: true,
                        ..Default::default()
                    },
                );
                assert!(pending(&mut h).entries.iter().all(|e| e.source != x));
                pop(&mut g);
            } else {
                g.remove_summoning_sickness(x);
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                let mut co = CombatState::default();
                let mut q = TriggerQueue::new();
                ironsmith::game_loop::apply_attacker_declarations_with_dm(
                    &mut g,
                    &mut co,
                    &mut q,
                    &[AttackerDeclaration {
                        creature: x,
                        target: AttackTarget::Player(B),
                    }],
                    &mut Pick::default(),
                )
                .unwrap();
                g.combat = Some(co);
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                stack(&mut g, q, x, 1, Some(Target::Object(y)));
            }
            if hurska {
                fresh(&mut g, x, Some(Target::Object(y)));
            }
            assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(y)]);
            if !hurska {
                g.add_counters(x, P, 3).unwrap();
            }
            pop(&mut g);
            pt(&mut g, y, 5, 5);
            g.add_counters(x, P, 1).unwrap();
            pt(&mut g, y, 5, 5);
        }
        31930 => {
            let x = permanent(&mut g, c);
            g.tap(x);
            step(&mut g, x, Step::End, None);
            pop(&mut g);
            assert!(!g.current_is_creature(x));
            assert!(mana(&g, x));
            g.next_turn();
            g.next_turn();
            g.turn.priority_player = Some(A);
            g.turn.phase = Phase::FirstMain;
            g.turn.step = None;
            g.refresh_continuous_state().unwrap();
            assert!(g.current_is_creature(x));
            assert!(!mana(&g, x));
        }
        31956 => {
            let x = permanent(&mut g, c);
            let y = add(&mut g, BEAR, B);
            play(&mut g, &d("Twiddle"), &[y], Pick::default());
            assert!(g.is_tapped(y));
            let q = pending(&mut g);
            assert_eq!(q.entries.iter().filter(|e| e.source == x).count(), 1);
            g.untap(y);
            let z = add(&mut g, "Tangle Wire", A);
            g.add_counters(z, CounterType::Fade, 1).unwrap();
            g.turn.active_player = B;
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
            let mut q = TriggerQueue::new();
            generate_and_queue_step_triggers(&mut g, &mut q);
            stack(&mut g, q, z, 1, None);
            resolve(
                &mut g,
                Pick {
                    choice: Some(y),
                    ..Default::default()
                },
            );
            assert!(g.is_tapped(y));
            assert!(pending(&mut g).entries.iter().all(|e| e.source != x));
        }
        _ => unreachable!(),
    }
}
fn hyper(c: &Case) {
    struct Round {
        a: ObjectId,
        b: ObjectId,
        turns: Vec<PlayerId>,
    }
    impl DecisionMaker for Round {
        fn decide_objects(&mut self, _: &GameState, ctx: &SelectObjectsContext) -> Vec<ObjectId> {
            let pick = match (self.turns.len(), ctx.player) {
                (2, B) => self.b,
                (3, A) => self.a,
                _ => panic!("unexpected selection after declining an offer"),
            };
            assert!(ctx.candidates.iter().any(|v| v.legal && v.id == pick));
            vec![pick]
        }
        fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
            // Pass at the optional offer, before the mandatory one-card
            // choice. Both players retain a spare eligible card throughout.
            self.turns.push(c.player);
            assert!(self.turns.len() <= 6 && c.can_accept);
            matches!(self.turns.len(), 2 | 3)
        }
    }
    let mut g = game();
    let a = give(&mut g, "Arcbound Worker", Zone::Hand);
    let b = g.create_object_from_definition(&d("Doubling Season"), B, Zone::Hand);
    let first = g.object(a).unwrap().stable_id;
    let spare = give(&mut g, BEAR, Zone::Hand);
    g.create_object_from_definition(&d(BEAR), B, Zone::Hand);
    let mut dm = Round {
        a,
        b,
        turns: vec![],
    };
    if c.id == 31960 {
        // Put Doubling Season under the same player's control as the later Worker.
        struct Ordered(Vec<ObjectId>);
        impl DecisionMaker for Ordered {
            fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                c.can_accept && !self.0.is_empty()
            }
            fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
                if c.player != A || self.0.is_empty() {
                    vec![]
                } else {
                    vec![self.0.remove(0)]
                }
            }
        }
        let m = give(&mut g, "Doubling Season", Zone::Hand);
        let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(x, A));
        resolve_stack_entry_with(&mut g, &mut Ordered(vec![m, a]))
            .unwrap()
            .expect_complete();
        assert_eq!(
            g.counter_count(g.find_object_by_stable_id(first).unwrap(), P),
            2
        );
    } else {
        let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(x, A));
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        assert_eq!(dm.turns, vec![A, B, A, B, A, B]);
        assert_eq!(
            g.counter_count(g.find_object_by_stable_id(first).unwrap(), P),
            1
        );
        assert_eq!(g.object(spare).unwrap().zone, Zone::Hand);
    }
}
fn later(c: &Case) {
    let mut g = game();
    match c.id {
        31977 => {
            let x = permanent(&mut g, c);
            let y = add(&mut g, "Sol Ring", B);
            g.remove_summoning_sickness(x);
            activate(&mut g, x, 0, "", Some(y));
            let mut h = g.clone();
            g.tap(y);
            struct Untap;
            impl DecisionMaker for Untap {
                fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                    c.can_accept
                }
                fn decide_options(
                    &mut self,
                    _: &GameState,
                    c: &SelectOptionsContext,
                ) -> Vec<usize> {
                    vec![
                        c.options
                            .iter()
                            .find(|v| v.legal && v.description.to_lowercase().contains("untap"))
                            .expect("untap option at resolution")
                            .index,
                    ]
                }
            }
            resolve_stack_entry_with(&mut g, &mut Untap)
                .unwrap()
                .expect_complete();
            pop(&mut h);
            assert!(!g.is_tapped(y));
            assert!(h.is_tapped(y));
        }
        31979 => {
            let z = give(&mut g, "Divination", Zone::Hand);
            let x = add(&mut g, "Bonesplitter", A);
            bear(&mut g);
            fund(&mut g, "2u");
            assert!(action(&g, x, 0).is_some());
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::BeginCombat);
            assert!(actions(&g, z).is_empty());
            permanent(&mut g, c);
            g.refresh_continuous_state().unwrap();
            assert!(!actions(&g, z).is_empty());
            assert!(action(&g, x, 0).is_none());
        }
        31989 => {
            let y = add(&mut g, "Eidolon of Blossoms", B);
            let x = g.create_object_from_definition(&c.def, A, Zone::Hand);
            fund(&mut g, "5uu");
            let a = actions(&g, x).into_iter().find(prototype).unwrap();
            act(&mut g, A, a, &mut Pick::target(Target::Object(y))).unwrap();
            pop(&mut g);
            assert_eq!(g.current_controller(y), Some(A));
            fresh(&mut g, y, None);
            assert_eq!(g.stack.last().unwrap().controller, A);
        }
        32011 => {
            let x = play(&mut g, &c.def, &[], Pick::default());
            assert!(!g.is_tapped(x));
            fresh(&mut g, x, Some(Target::Object(x)));
            g.tap(x);
            pop(&mut g);
            assert!(!g.is_tapped(x));
        }
        32012 => {
            let y = add(&mut g, BEAR, B);
            play(&mut g, &c.def, &[], Pick::default());
            pt(&mut g, y, -2, 2);
            change(&mut g, y, Modification::ChangeController(A));
            pt(&mut g, y, -2, 2);
            assert_eq!(g.current_controller(y), Some(A));
        }
        32039 => {
            let x = permanent(&mut g, c);
            let z = g.create_object_from_definition(&d("Arcum's Astrolabe"), B, Zone::Library);
            let k = g.object(z).unwrap().stable_id;
            for _ in 0..2 {
                g.create_object_from_definition(&d(BEAR), B, Zone::Library);
            }
            let src = g.new_object_id();
            g.push_to_stack(StackEntry::ability(
                src,
                B,
                vec![ironsmith::Effect::draw(2)],
            ));
            pop(&mut g);
            fresh(&mut g, x, None);
            pop(&mut g);
            let card = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(g.object(card).unwrap().zone, Zone::Exile);
            fund(&mut g, "u");
            assert!(actions(&g, card).is_empty());
            add(&mut g, "Snow-Covered Island", A);
            assert!(!actions(&g, card).is_empty());
        }
        32040 => {
            let x = permanent(&mut g, c);
            g.remove_summoning_sickness(x);
            let mut h = g.clone();
            let q = attack(&mut h, &[x]);
            assert!(q.entries.iter().all(|e| e.source != x));
            g.add_counters(x, P, 1).unwrap();
            let q = attack(&mut g, &[x]);
            stack(&mut g, q, x, 1, Some(Target::Player(B)));
            let mut h = g.clone();
            pop(&mut h);
            assert!(h.player(B).unwrap().life < 20);
            g.remove_counters(x, P, 1, None, None).unwrap();
            pop(&mut g);
            assert_eq!(g.player(B).unwrap().life, 20);
        }
        32042 => {
            let x = permanent(&mut g, c);
            let a = add(&mut g, "Raging Goblin", A);
            let b = add(&mut g, BEAR, B);
            begin(&mut g, a);
            let q = block(&mut g, &[(b, a)]);
            stack(&mut g, q, x, 1, None);
            let mut h = g.clone();
            pop(&mut h);
            assert_eq!(h.damage_on(b), 4);
            out(&mut g, a);
            pop(&mut g);
            assert_eq!(g.damage_on(b), 0);
        }
        32075 => {
            let x = permanent(&mut g, c);
            add(&mut g, "Thalia, Guardian of Thraben", B);
            let z = give(&mut g, "Divination", Zone::Hand);
            fund(&mut g, "3u");
            actual(&mut g, z, &mut Pick::default());
            g.player_mut(B)
                .unwrap()
                .mana_pool
                .add(ironsmith::ManaSymbol::Colorless, 2);
            g.player_mut(B)
                .unwrap()
                .mana_pool
                .add(ironsmith::ManaSymbol::Blue, 1);
            // actual() has already transferred cast triggers onto the stack.
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack[1].object_id, x);
            pop(&mut g);
            assert!(g.stack.is_empty());
            assert_eq!(g.player(B).unwrap().mana_pool.total(), 0);
        }
        _ => unreachable!(),
    }
}
fn extras(c: &Case) {
    let mut g = game();
    match c.id {
        31466 => {
            permanent(&mut g, c);
            give(&mut g, "Forest", Zone::Library);
            play(&mut g, &d("Rampant Growth"), &[], Pick::default());
            let l = kind(&g, Subtype::Forest)[0];
            assert!(!g.is_tapped(l));
            struct Order(bool);
            impl DecisionMaker for Order {
                fn decide_options(
                    &mut self,
                    g: &GameState,
                    ctx: &SelectOptionsContext,
                ) -> Vec<usize> {
                    if self.0 && ctx.options.iter().filter(|o| o.legal).count() == 2 {
                        return vec![ctx.options.iter().rev().find(|o| o.legal).unwrap().index];
                    }
                    First.decide_options(g, ctx)
                }
            }
            let mut values = vec![];
            for last in [true, false] {
                let mut h = g.clone();
                let x = give(&mut h, "Azorius Guildgate", Zone::Hand);
                let k = h.object(x).unwrap().stable_id;
                act(
                    &mut h,
                    A,
                    LegalAction::PlayLand { land_id: x },
                    &mut Order(last),
                )
                .unwrap();
                values.push(h.is_tapped(h.find_object_by_stable_id(k).unwrap()));
            }
            assert_ne!(values[0], values[1]);
        }
        31558 => {
            let mut ids = vec![];
            for n in ["Swamp", "Forest", "Mountain", "Island", "Plains"] {
                ids.push(give(&mut g, n, Zone::Library));
            }
            let x = entry(&mut g, c, None);
            assert_eq!(g.current_subtypes(x).unwrap().len(), 2);
            bear(&mut g);
            let id = ids[2];
            resolve(
                &mut g,
                Pick {
                    choice: Some(id),
                    ..Default::default()
                },
            );
            assert_eq!(hand(&g), 1);
            assert_eq!(
                g.current_name(g.player(A).unwrap().hand[0]).as_deref(),
                Some("Mountain")
            );
            assert_eq!(
                g.current_name(g.next_draw_card(A).unwrap()).as_deref(),
                Some("Forest")
            );
        }
        31639 => {
            let z = g.create_object_from_definition(&c.def, A, Zone::Hand);
            let treasure = ironsmith::cards::tokens::treasure_token_definition();
            for _ in 0..3 {
                g.create_token_object_from_definition(&treasure, A, BF);
            }
            for _ in 0..6 {
                bear(&mut g);
            }
            assert!(actions(&g, z).is_empty());
            bear(&mut g);
            actual(&mut g, z, &mut Pick::default());
            assert_eq!(g.battlefield.len(), 7);
            assert_eq!(g.stack.len(), 1);
        }
        31996 => {
            let x = permanent(&mut g, c);
            for _ in 0..2 {
                g.create_object_from_definition(&d(BEAR), B, Zone::Library);
            }
            let a = bear(&mut g);
            let k = give(&mut g, "Harm's Way", Zone::Stack);
            let way = d("Harm's Way");
            let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                &g,
                way.spell_effect.as_ref().unwrap(),
                A,
                Some(k),
                None,
            );
            let mut entry = StackEntry::new(k, A).with_targets(vec![Target::Player(B)]);
            entry.target_assignments =
                ironsmith::game_loop::build_target_assignments(&req, &entry.targets, 0).unwrap();
            g.push_to_stack(entry);
            resolve(
                &mut g,
                Pick {
                    choice: Some(x),
                    ..Default::default()
                },
            );
            g.push_to_stack(StackEntry::ability(
                x,
                A,
                vec![ironsmith::Effect::deal_damage(
                    2,
                    ironsmith::ChooseSpec::SpecificObject(a),
                )],
            ));
            pop(&mut g);
            assert_eq!(g.damage_on(a), 0);
            assert_eq!(g.player(B).unwrap().life, 18);
            fresh(&mut g, x, None);
            pop(&mut g);
            g.push_to_stack(StackEntry::ability(
                x,
                A,
                vec![ironsmith::Effect::prevent_all_damage_to_target(
                    ironsmith::ChooseSpec::SpecificPlayer(B),
                    Until::EndOfTurn,
                )],
            ));
            pop(&mut g);
            g.push_to_stack(StackEntry::ability(
                x,
                A,
                vec![ironsmith::Effect::deal_damage(
                    2,
                    ironsmith::ChooseSpec::SpecificPlayer(B),
                )],
            ));
            pop(&mut g);
            assert_eq!(g.player(B).unwrap().life, 18);
            assert!(pending(&mut g).entries.iter().all(|e| e.source != x));
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "early" => early(c),
        "h_cards" => h_cards(c),
        "middle" => middle(c),
        "hyper" => hyper(c),
        "later" => later(c),
        "extras" => extras(c),
        _ => unreachable!(),
    }
}
