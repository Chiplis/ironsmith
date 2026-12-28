//! Ruling probes from Exploration Broodship through Fatal Frenzy.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    ChooseSpec, CombatState, DecisionMaker, Effect, LegalAction, ManaCost, StackEntry, Step,
    Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        build_target_assignments, drain_pending_trigger_events_with_dm,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with,
    },
    object::AttachmentTarget::Object,
};
fn real(name: &str) -> CardDefinition {
    subject(&json!({"route":name.to_lowercase().replace('\'',"-").replace(',',"").replace(' ',"-"),"faces":[name]}))
        .remove(0)
}
fn piece(types: &[CardType]) -> CardDefinition {
    let b = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(types.to_vec())
        .mana_cost(ManaCost::from_generic(1));
    if types.contains(&Creature) {
        b.power_toughness(PowerToughness::fixed(1, 4)).build()
    } else {
        b.build()
    }
}
fn add(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, p, Zone::Battlefield)
}
fn unit(g: &mut GameState, p: PlayerId) -> ObjectId {
    add(g, p, &piece(&[Creature]))
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let id = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(id, A, EffectTarget::Specific(x), m).until(Until::Forever),
    );
    g.refresh_continuous_state().unwrap();
}
fn ability(g: &mut GameState, x: ObjectId, act: bool, index: usize, ts: Vec<Target>) {
    let (i, p) = g
        .current_abilities(x)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(t) if act => Some((i, t.effects)),
            AbilityKind::Triggered(t) if !act => Some((i, t.effects)),
            _ => None,
        })
        .nth(index)
        .unwrap();
    let mut e = StackEntry::ability(x, A, p.clone())
        .with_ability_index(i)
        .with_source_info(
            g.object(x).unwrap().stable_id,
            g.object(x).unwrap().name.to_string(),
        );
    if !ts.is_empty() {
        let req = requirements(g, &p, A, Some(x), None);
        e.target_assignments = build_target_assignments(&req, &ts, 0).unwrap();
        e.targets = ts;
    }
    g.push_to_stack(e);
}
fn place(g: &mut GameState, d: &CardDefinition, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, p, z)
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    // Duration-end returns need a decision maker for entry choices.
    drain_pending_trigger_events_with_dm(g, &mut q, &mut Choose(true)).unwrap();
    q
}
fn hits(q: &TriggerQueue, x: ObjectId) -> usize {
    q.entries.iter().filter(|e| e.source == x).count()
}
fn top(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    place(g, d, p, Zone::Library)
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
struct Choose(bool);
impl DecisionMaker for Choose {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 && c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|i| i.legal)
            .map(|i| i.id)
            .take(c.min.max(usize::from(self.0)))
            .collect()
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        c.options
            .iter()
            .filter(|i| i.legal)
            .map(|i| i.index)
            .take(c.min.max(usize::from(self.0)))
            .collect()
    }
}
fn choose(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(g, &mut Choose(yes))
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}

fn finish(g: &mut GameState) {
    for _ in 0..10 {
        if g.stack.is_empty() {
            return;
        }
        resolve(g);
    }
    panic!("undrained stack");
}
fn cast(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) -> ObjectId {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    let mut e = StackEntry::new(id, p).with_targets(ts);
    if !e.targets.is_empty() {
        let req = requirements(g, d.spell_effect.as_ref().unwrap(), p, Some(id), None);
        e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
    }
    g.push_to_stack(e);
    id
}

fn die(g: &mut GameState, x: ObjectId) -> ObjectId {
    g.move_object_by_effect(x, Zone::Graveyard).unwrap()
}
fn sba(g: &mut GameState) {
    for _ in 0..6 {
        if !ironsmith::apply_state_based_actions(g).unwrap() {
            return;
        }
    }
    panic!("state-based actions failed to settle")
}
fn attach(g: &mut GameState, id: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(id, Object(x)));
    g.refresh_continuous_state().unwrap();
}
fn arrive(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    let x = place(g, d, p, Zone::Hand);
    let k = g.object(x).unwrap().stable_id;
    let e = g
        .move_object_with_etb_processing(x, Zone::Battlefield)
        .unwrap();
    assert!(!e.pending && e.programs.is_empty());
    g.refresh_continuous_state().unwrap();
    let y = g.find_object_by_stable_id(k).unwrap();
    assert!(g.battlefield.contains(&y));
    y
}
fn action(g: &GameState, p: PlayerId, id: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| {
            matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id)
                || matches!(a,LegalAction::PlayLand{land_id} if *land_id==id)
        })
}
fn legal(g: &GameState, id: ObjectId) -> bool {
    action(g, A, id).is_some()
}
struct Aim(Target);
impl DecisionMaker for Aim {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        assert!(
            c.requirements
                .iter()
                .any(|r| r.legal_targets.contains(&self.0)),
            "target not offered"
        );
        vec![self.0]
    }
}
fn target(g: &mut GameState, t: Target) {
    let mut q = pending(g);
    put_triggers_on_stack_with_dm(g, &mut q, &mut Aim(t)).unwrap();
    assert_eq!(g.stack.last().unwrap().targets, vec![t]);
}
fn mutate(g: &mut GameState, y: ObjectId, n: i32) {
    change(
        g,
        y,
        Modification::ModifyPowerToughness {
            power: n,
            toughness: n,
        },
    );
}
fn key(g: &GameState, id: ObjectId) -> ironsmith::ids::StableId {
    g.object(id).unwrap().stable_id
}
fn get(g: &GameState, k: ironsmith::ids::StableId, z: Zone) -> ObjectId {
    let x = g.find_object_by_stable_id(k).unwrap();
    assert_eq!(g.object(x).unwrap().zone, z);
    x
}
fn play(g: &mut GameState, x: ObjectId) {
    let a = action(g, A, x).expect("expected permission to play");
    act(g, A, a, &mut First).unwrap();
}
use CounterType::PlusOnePlusOne as Plus;
use Zone::{Battlefield as F, Exile as X, Graveyard as G, Hand as H, Stack as S};
fn stat(g: &GameState, x: ObjectId, p: i32, t: i32) {
    assert_eq!(
        (g.current_power(x), g.current_toughness(x)),
        (Some(p), Some(t))
    );
}
fn step(g: &mut GameState, end: bool) {
    g.turn.phase = if end { Phase::Ending } else { Phase::Beginning };
    g.turn.step = Some(if end { Step::End } else { Step::Upkeep });
    let ev = ironsmith::generate_step_trigger_events(g).unwrap();
    let mut q = TriggerQueue::new();
    q.entries.extend(ironsmith::check_triggers(g, &ev));
    q.entries
        .extend(ironsmith::triggers::check_delayed_triggers(g, &ev));
    stack(g, q);
}
fn declare(g: &mut GameState, ids: &[ObjectId], target: AttackTarget) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    let mut q = TriggerQueue::new();
    let mut combat = CombatState::default();
    let ds = ids
        .iter()
        .map(|&creature| {
            g.remove_summoning_sickness(creature);
            AttackerDeclaration {
                creature,
                target: target.clone(),
            }
        })
        .collect::<Vec<_>>();
    g.refresh_continuous_state().unwrap();
    ironsmith::apply_attacker_declarations(g, &mut combat, &mut q, &ds).unwrap();
    g.combat = Some(combat);
    ironsmith::put_triggers_on_stack(g, &mut q).unwrap();
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ironsmith::ObjectKind::Token)
        .collect()
}
struct Select(Vec<ObjectId>);
impl DecisionMaker for Select {
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(o) = c.options.iter().find(|o| {
            o.legal
                && (o.object_id.is_some_and(|x| self.0.contains(&x))
                    || o.description.to_lowercase().contains("kicker")
                    || o.description.to_lowercase().contains("casualty"))
        }) {
            return vec![o.index];
        }
        First.decide_options(g, c)
    }
    fn decide_counters(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::CountersContext,
    ) -> Vec<(CounterType, u32)> {
        assert!(c.available_counters.iter().any(|v| v.0 == Plus));
        vec![(Plus, 1)]
    }

    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let ids = self
            .0
            .iter()
            .copied()
            .filter(|&x| c.candidates.iter().any(|d| d.legal && d.id == x))
            .take(c.max.unwrap_or(3))
            .collect::<Vec<_>>();
        if ids.is_empty() {
            First.decide_objects(g, c)
        } else {
            ids
        }
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        self.0
            .iter()
            .copied()
            .map(Target::Object)
            .filter(|t| c.requirements.iter().any(|r| r.legal_targets.contains(t)))
            .collect()
    }
}
fn decide(g: &mut GameState, dm: &mut impl DecisionMaker) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn attack_one(g: &mut GameState, x: ObjectId) {
    declare(g, &[x], AttackTarget::Player(B));
}
fn effect(g: &mut GameState, x: ObjectId, e: Effect) {
    g.push_to_stack(StackEntry::ability(x, A, vec![e]));
    resolve(g);
}
const C: PlayerId = PlayerId(2);
fn three() -> GameState {
    let mut g = GameState::new(vec!["Alice".into(), "Bob".into(), "Carol".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn deal(g: &mut GameState, t: &CombatState) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    g.combat = Some(t.clone());
    let events = ironsmith::execute_combat_damage_step(g, t, false);
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::queue_combat_damage_triggers(g, &events, &mut q);
    ironsmith::game_loop::try_drain_pending_trigger_events(g, &mut q).unwrap();
    stack(g, q);
}
fn ability_targets(g: &GameState, x: ObjectId, index: usize) -> Vec<Target> {
    let p = g
        .current_abilities(x)
        .unwrap()
        .into_iter()
        .filter_map(|a| match a.kind {
            AbilityKind::Activated(t) => Some(t.effects),
            _ => None,
        })
        .nth(index)
        .unwrap();
    requirements(g, &p, A, Some(x), None)[0]
        .legal_targets
        .clone()
}
fn block_many(g: &mut GameState, x: ObjectId, ids: &[ObjectId]) -> TriggerQueue {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut co = g.combat.take().unwrap();
    let mut q = TriggerQueue::new();
    let ds = ids
        .iter()
        .map(|&blocker| ironsmith::decision::BlockerDeclaration {
            blocker,
            blocking: x,
        })
        .collect::<Vec<_>>();
    ironsmith::game_loop::apply_blocker_declarations(g, &mut co, &mut q, &ds, B).unwrap();
    g.combat = Some(co);
    q
}
fn mana(g: &GameState, x: ObjectId) -> LegalAction {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateManaAbility{source,..} if *source==x))
        .unwrap()
}
fn basic(g: &mut GameState, p: PlayerId) -> ObjectId {
    add(g, p, &real("Forest"))
}
fn first(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        match c.id {
            22069 => {
                let x = add(&mut g, A, &c.def);
                g.add_counters(x, CounterType::Charge, 8).unwrap();
                let y = place(&mut g, &real("Grizzly Bears"), A, G);
                fund(&mut g, "1g");
                assert!(!legal(&g, y));
                let z = basic(&mut g, A);
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::BeginCombat);
                assert!(!legal(&g, y));
                g.turn.phase = Phase::FirstMain;
                g.turn.step = None;
                play(&mut g, y);
                assert!(!g.battlefield.contains(&z));
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            }
            22072 => {
                let x = add(&mut g, A, &c.def);
                g.add_counters(x, CounterType::Quest, if alt { 5 } else { 4 })
                    .unwrap();
                top(&mut g, A, &real("Grizzly Bears"));
                let land = place(&mut g, &real("Forest"), A, H);
                effect(
                    &mut g,
                    x,
                    Effect::move_to_zone(ChooseSpec::SpecificObject(land), F, false),
                );
                pending_to_stack(&mut g);
                assert_eq!(g.stack.len(), 1);
                die(&mut g, x);
                resolve(&mut g);
                assert_eq!(
                    g.player(A).unwrap().mana_pool.total(),
                    if alt { 2 } else { 0 }
                );
            }
            22115 => {
                let ids = (0..9).map(|_| unit(&mut g, A)).collect::<Vec<_>>();
                let s = place(&mut g, &c.def, A, H);
                fund(&mut g, "r");
                assert!(!legal(&g, s));
                fund(&mut g, "r");
                let a = action(&g, A, s).unwrap();
                act(&mut g, A, a, &mut Many).unwrap();
                assert_eq!(g.stack.last().unwrap().optional_costs_paid.times_paid(0), 1);
                assert!(ids.iter().all(|&x| g.is_tapped(x)));
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            }
            22134 => {
                let a = add(&mut g, A, &real("Bubble Smuggler"));
                let b = add(&mut g, A, &real("Museum Nightwatch"));
                let keys = [key(&g, a), key(&g, b)];
                let s = place(&mut g, &c.def, A, S);
                g.push_to_stack(StackEntry::new(s, A).with_chosen_modes(Some(vec![1])));
                decide(&mut g, &mut Select(vec![a, b]));
                for k in keys {
                    let x = get(&g, k, F);
                    assert!(g.is_face_down(x));
                    assert!(g.can_player_look_at_face_down_permanent(x, A));
                    assert!(!g.can_player_look_at_face_down_permanent(x, B));
                }
            }
            22190 => {
                let y = place(&mut g, &real("Think Twice"), A, G);
                let s = place(&mut g, &c.def, A, H);
                fund(&mut g, "2ub");
                assert!(legal(&g, s));
                play(&mut g, y);
                assert!(!legal(&g, s));
            }
            22197 => {
                let a = unit(&mut g, B);
                let b = unit(&mut g, B);
                let small = add(&mut g, B, &real("Ornithopter"));
                place(&mut g, &real("Craw Wurm"), A, G);
                let s = place(&mut g, &c.def, A, H);
                fund(&mut g, "1b");
                let action = action(&g, A, s).unwrap();
                act(&mut g, A, action, &mut Choose(true)).unwrap();
                assert!(g.player(A).unwrap().graveyard.is_empty());
                decide(&mut g, &mut Select(vec![if alt { a } else { b }]));
                assert_eq!(g.battlefield.contains(&a), !alt);
                assert_eq!(g.battlefield.contains(&b), alt);
                assert!(g.battlefield.contains(&small));
            }
            22202 => {
                let y = place(&mut g, &piece(&[Creature]), B, H);
                let s = place(&mut g, &c.def, A, S);
                g.push_to_stack(
                    StackEntry::new(s, A)
                        .with_chosen_modes(Some(vec![0]))
                        .with_targets(vec![Target::Player(B)]),
                );
                choose(&mut g, alt);
                assert_eq!(g.player(B).unwrap().hand.contains(&y), !alt);
            }
            22203 => {
                add(&mut g, A, &c.def);
                let x = add(&mut g, A, &piece(&[Artifact, Creature]));
                let y = unit(&mut g, B);
                let z = unit(&mut g, B);
                attack_one(&mut g, x);
                let q = block_many(&mut g, x, &[y, z]);
                assert_eq!(hits(&q, x), 2);
                stack(&mut g, q);
                finish(&mut g);
                for b in [y, z] {
                    stat(&g, b, 0, 3);
                }
            }
            22204 => {
                let x = add(&mut g, A, &c.def);
                let y = place(&mut g, &piece(&[Creature]), A, G);
                let k = key(&g, y);
                ability(&mut g, x, false, 0, vec![Target::Object(y)]);
                if alt {
                    die(&mut g, x);
                }
                resolve(&mut g);
                let z = get(&g, k, F);
                g.remove_summoning_sickness(z);
                assert_eq!(g.can_attack(z), alt);
                assert_eq!(g.can_block(z), alt);
                if !alt {
                    die(&mut g, x);
                    g.refresh_continuous_state().unwrap();
                    assert!(g.can_attack(z) && g.can_block(z));
                }
            }
            22205 | 22206 => {
                let x = add(&mut g, A, &c.def);
                let y = unit(&mut g, B);
                let p = if alt { A } else { B };
                for _ in 0..2 {
                    top(&mut g, p, &real("Forest"));
                }
                if c.id == 22205 {
                    cast(&mut g, &real("Wrath of God"), A, vec![]);
                    resolve(&mut g);
                    assert!(!g.battlefield.contains(&x));
                } else {
                    die(&mut g, y);
                }
                target(&mut g, Target::Player(p));
                choose(&mut g, true);
                assert!(g.player(p).unwrap().library.is_empty());
            }
            22207 => {
                let x = add(&mut g, A, &c.def);
                let y = place(&mut g, &piece(&[Creature]), A, X);
                let e = g.move_object_with_etb_processing(y, F).unwrap();
                assert!(!e.pending);
                let q = pending(&mut g);
                assert_eq!(hits(&q, x), 1);
                top(&mut g, A, &real("Forest"));
                stack(&mut g, q);
                resolve(&mut g);
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
            }
            _ => unreachable!(),
        }
    }
}
struct Partition(bool, usize);
impl DecisionMaker for Partition {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 && c.can_accept
    }
    fn decide_partition(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::PartitionContext,
    ) -> Vec<ObjectId> {
        self.1 += c.cards.len();
        c.cards
            .iter()
            .take(usize::from(self.0))
            .map(|v| v.0)
            .collect()
    }
}
struct Many;
impl DecisionMaker for Many {
    fn decide_options(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectOptionsContext,
    ) -> Vec<usize> {
        // A Boolean "yes" does not opt into an optional casting cost.
        if c.description == "Choose optional costs for Explosive Singularity" {
            return vec![c.options.iter().find(|option| option.legal).expect("additional cost offered").index];
        }
        First.decide_options(g, c)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|v| v.legal)
            .take(c.max.unwrap_or(20))
            .map(|v| v.id)
            .collect()
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        First.decide_targets(g, c)
    }
    fn decide_number(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::NumberContext,
    ) -> u32 {
        c.max.min(10)
    }
}
fn avatar(c: &Case) {
    let mut g = three();
    for f in &c.faces {
        g.register_linked_face_definition(f);
    }
    if [22215, 22224].contains(&c.id) {
        if c.id == 22215 {
            unit(&mut g, B);
            unit(&mut g, C);
        }
        cast(&mut g, &c.faces[1], A, vec![]);
        resolve(&mut g);
        assert_eq!(tokens(&g).len(), 1);
        assert_eq!(g.battlefield.len(), 1);
        stat(&g, tokens(&g)[0], 3, 6);
        return;
    }
    let cmd = c.id == 22221;
    let s = place(&mut g, &c.def, A, if cmd { Zone::Command } else { H });
    if cmd {
        g.set_as_commander(s, A);
        for _ in 0..3 {
            g.record_commander_cast_from_command_zone_by(s, A);
        }
    }
    for _ in 0..4 {
        unit(&mut g, A);
    }
    let option = |g: &GameState| {
        let a = if cmd {
            ironsmith::decision::compute_commander_actions(g, A).unwrap()
        } else {
            ironsmith::compute_legal_actions(g, A).unwrap()
        };
        a.into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method,..}if *spell_id==s&&matches!(casting_method.origin_method(),ironsmith::CastingMethod::SplitOtherHalf)))
    };
    fund(&mut g, if cmd { "3br" } else { "b" });
    assert!(option(&g).is_none());
    fund(&mut g, if cmd { "1" } else { "r" });
    let a = option(&g).unwrap();
    act(&mut g, A, a, &mut Many).unwrap();
    assert!(g.battlefield.is_empty());
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    resolve(&mut g);
    assert_eq!(tokens(&g).len(), 1);
}
fn eyes(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        match c.id {
            22231 => {
                let y = unit(&mut g, A);
                change(&mut g, y, Modification::AddSubtypes(vec![Subtype::Cyclops]));
                let observer = add(&mut g, A, &real("Kheru Bloodsucker"));
                if alt {
                    mutate(&mut g, y, 1);
                }
                let k = key(&g, y);
                cast(&mut g, &c.def, A, vec![Target::Object(y)]);
                resolve(&mut g);
                get(&g, k, G);
                assert_eq!(hits(&pending(&mut g), observer), usize::from(alt));
            }
            22232 | 22233 => {
                let y = add(&mut g, B, &real("Vampire Nighthawk"));
                let dmg = |g: &mut GameState| {
                    g.push_to_stack(StackEntry::ability(
                        y,
                        B,
                        vec![Effect::deal_damage(3, ChooseSpec::SpecificPlayer(A))],
                    ));
                    resolve(g);
                };
                if alt {
                    dmg(&mut g);
                }
                cast(&mut g, &c.def, A, vec![]);
                decide(&mut g, &mut Select(vec![y]));
                if !alt {
                    dmg(&mut g);
                }
                assert_eq!(g.player(A).unwrap().life, 17);
                assert_eq!(g.player(B).unwrap().life, if alt { 23 } else { 20 });
            }
            22237..=22239 => {
                let x = add(&mut g, A, &c.def);
                let y = top(
                    &mut g,
                    A,
                    &real(if c.id == 22237 {
                        "Stonecoil Serpent"
                    } else {
                        "Grizzly Bears"
                    }),
                );
                let k = key(&g, y);
                g.push_to_stack(StackEntry::ability(x, A, vec![Effect::surveil(1)]));
                let buried = c.id != 22239 || alt;
                decide(&mut g, &mut Partition(buried, 0));
                if !buried {
                    effect(&mut g, x, Effect::mill(1));
                }
                let z = get(&g, k, G);
                fund(&mut g, "3gg");
                assert_eq!(legal(&g, z), buried);
                if buried {
                    let a = action(&g, A, z).unwrap();
                    act(&mut g, A, a, &mut Many).unwrap();
                    assert_eq!(g.stack.last().unwrap().x_value.unwrap_or(0), 0);
                    assert_eq!(
                        g.player(A).unwrap().life,
                        if c.id == 22237 { 20 } else { 18 }
                    );
                    assert_eq!(g.player(A).unwrap().mana_pool.total(), 5);
                }
            }
            22271 => {
                for _ in 0..2 {
                    top(&mut g, A, &real("Forest"));
                }
                let src = g.new_object_id();
                effect(&mut g, src, Effect::draw(if alt { 2 } else { 1 }));
                let x = arrive(&mut g, A, &c.def);
                stat(&g, x, if alt { 3 } else { 1 }, 2);
            }
            22291 => {
                for _ in 0..2 {
                    top(&mut g, A, &real("Forest"));
                }
                let x = add(&mut g, A, &c.def);
                ability(&mut g, x, false, 0, vec![]);
                fund(&mut g, "1");
                let mut dm = Partition(alt, 0);
                decide(&mut g, &mut dm);
                assert_eq!(dm.1, if alt { 2 } else { 0 });
                assert_eq!(g.player(A).unwrap().mana_pool.total(), u32::from(!alt));
            }
            22300 => {
                let x = add(&mut g, A, &c.def);
                attack_one(&mut g, x);
                let co = g.combat.clone().unwrap();
                deal(&mut g, &co);
                g.player_mut(B).unwrap().life = if alt { 10 } else { 11 };
                fund(&mut g, "wubrg");
                choose(&mut g, true);
                let q = pending(&mut g);
                stack(&mut g, q);
                assert_eq!(g.stack.len(), usize::from(alt));
                g.player_mut(B).unwrap().life = 20;
                finish(&mut g);
                assert_eq!(g.player(B).unwrap().has_lost, alt);
            }
            22303 => {
                let y = add(&mut g, A, &real("Elvish Visionary"));
                let z = die(&mut g, y);
                let s = cast(&mut g, &c.def, A, vec![]);
                let k = key(&g, s);
                decide(&mut g, &mut Select(vec![z]));
                let x = get(&g, k, F);
                assert_eq!(g.current_name(x).as_deref(), Some(c.name.as_str()));
                assert!(
                    g.current_subtypes(x)
                        .unwrap()
                        .iter()
                        .any(|t| t.to_string() == "Trill")
                );
                assert_eq!(hits(&pending(&mut g), x), 1);
            }
            22317 => {
                let x = add(&mut g, A, &c.def);
                let y = add(&mut g, A, &real("Llanowar Elves"));
                let ts = ability_targets(&g, x, 0);
                assert!(ts.contains(&Target::Object(y)) && !ts.contains(&Target::Object(x)));
                ability(&mut g, x, true, 1, vec![]);
                resolve(&mut g);
                stat(&g, x, 5, 5);
            }
            22350 => {
                let x = add(&mut g, A, &c.def);
                let y = unit(&mut g, A);
                for _ in 0..if alt { 2 } else { 1 } {
                    effect(&mut g, x, Effect::energy_counters(if alt { 1 } else { 2 }));
                    target(&mut g, Target::Object(y));
                    resolve(&mut g);
                    assert!(g.stack.is_empty());
                }
                assert_eq!(g.counter_count(y, Plus), if alt { 2 } else { 1 });
            }
            22364 | 22365 => {
                let y = add(&mut g, B, &real("Soul Warden"));
                unit(&mut g, B);
                g.tap(y);
                g.add_counters(y, Plus, 2).unwrap();
                mutate(&mut g, y, 2);
                cast(&mut g, &c.def, A, vec![Target::Player(B)]);
                resolve(&mut g);
                let z = tokens(&g)
                    .into_iter()
                    .find(|&x| g.current_name(x) == g.current_name(y))
                    .unwrap();
                stat(&g, z, 1, 1);
                assert!(!g.is_tapped(z));
                assert_eq!(hits(&pending(&mut g), z), 1);
            }
            _ => unreachable!(),
        }
    }
}
fn ring(c: &Case) {
    let mut g = game();
    let a = add(&mut g, A, &c.def);
    let b = arrive(&mut g, A, &c.def);
    target(&mut g, Target::Object(a));
    resolve(&mut g);
    assert!(!g.battlefield.contains(&a));
    pending_to_stack(&mut g);
    finish(&mut g);
    let z = arrive(&mut g, A, &c.def);
    let mut cur = z;
    let mut other = b;
    // Walk the mandatory trigger loop without asking a priority bot to break it.
    for _ in 0..6 {
        let q = pending(&mut g);
        stack(&mut g, q);
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].targets, vec![Target::Object(other)]);
        resolve(&mut g);
        assert!(!g.battlefield.contains(&other));
        pending_to_stack(&mut g);
        assert_eq!(g.stack.len(), 1);
        resolve(&mut g);
        assert_eq!(g.battlefield.len(), 2);
        other = cur;
        cur = *g.battlefield.iter().find(|&&v| v != other).unwrap();
    }
}
fn middle(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        match c.id {
            22389 => {
                let y = unit(&mut g, A);
                let l = basic(&mut g, A);
                cast(&mut g, &c.def, A, vec![]);
                choose(&mut g, true);
                assert!(g.battlefield.contains(&y) && g.battlefield.contains(&l) && g.is_tapped(l));
            }
            22393 => {
                add(&mut g, A, &c.def);
                if alt {
                    add(&mut g, A, &real("Academy Manufactor"));
                }
                for d in [piece(&[Creature]), piece(&[Artifact])] {
                    let x = place(&mut g, &d, A, H);
                    fund(&mut g, "1");
                    play(&mut g, x);
                    resolve(&mut g);
                }
                step(&mut g, true);
                resolve(&mut g);
                let ts = tokens(&g);
                for ty in [Subtype::Clue, Subtype::Food, Subtype::Treasure] {
                    assert_eq!(
                        ts.iter()
                            .filter(|&&t| g.current_subtypes(t).unwrap().contains(&ty))
                            .count(),
                        if alt { 3 } else { 1 }
                    );
                }
            }
            22412 => {
                let x = add(&mut g, A, &c.def);
                g.remove_summoning_sickness(x);
                g.refresh_continuous_state().unwrap();
                stat(&g, x, 2, 2);
                let a = mana(&g, x);
                act(&mut g, A, a, &mut First).unwrap();
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 2);
                let s = place(&mut g, &real("Watchwolf"), A, H);
                assert!(legal(&g, s));
            }
            22424 => {
                let y = unit(&mut g, B);
                let x = alt.then(|| add(&mut g, A, &real("Cloud Sprite")));
                let s = place(&mut g, &c.def, A, H);
                fund(&mut g, "b");
                let a = action(&g, A, s).unwrap();
                act(&mut g, A, a, &mut Aim(Target::Object(y))).unwrap();
                if let Some(x) = x {
                    die(&mut g, x);
                }
                resolve(&mut g);
                stat(&g, y, if alt { -2 } else { 1 }, if alt { 1 } else { 4 });
            }
            22503 => {
                let x = add(&mut g, A, &c.def);
                fund(&mut g, "3");
                ability(&mut g, x, false, 0, vec![]);
                choose(&mut g, true);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 2);
                assert_eq!(g.player(A).unwrap().life, 22);
                assert_eq!(g.player(B).unwrap().life, 18);
            }
            22505 => {
                let x = add(&mut g, A, &c.def);
                let y = add(&mut g, A, &real("Llanowar Elves"));
                g.remove_summoning_sickness(y);
                attach(&mut g, x, y);
                assert!(!g.can_attack(y));
                let a = mana(&g, y);
                act(&mut g, A, a, &mut First).unwrap();
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
            }
            22509 => {
                let y = unit(&mut g, A);
                let l = key(&g, y);
                die(&mut g, y);
                let s = cast(&mut g, &piece(&[Creature]), A, vec![]);
                let k = key(&g, s);
                let source = g.new_object_id();
                effect(
                    &mut g,
                    source,
                    Effect::counter(ChooseSpec::SpecificObject(s)),
                );
                get(&g, k, G);
                cast(&mut g, &c.def, A, vec![]);
                resolve(&mut g);
                get(&g, k, G);
                get(&g, l, F);
            }
            22588 => {
                let x = add(&mut g, A, &c.def);
                for p in [A, B] {
                    for _ in 0..2 {
                        top(&mut g, p, &real("Forest"));
                    }
                }
                ability(&mut g, x, false, 0, vec![Target::Player(B)]);
                if alt {
                    cast(&mut g, &real("Blossoming Calm"), B, vec![]);
                    resolve(&mut g);
                }
                resolve(&mut g);
                for p in [A, B] {
                    assert_eq!(g.player(p).unwrap().hand.len(), if alt { 0 } else { 2 });
                }
            }
            22597 | 22601 | 22602 => {
                let x = add(&mut g, A, &c.def);
                let y = add(&mut g, B, &real("Black Knight"));
                let z = add(&mut g, B, &real("Grizzly Bears"));
                let big = add(&mut g, A, &real("Craw Wurm"));
                ability(&mut g, x, false, 1, vec![Target::Player(B)]);
                let t = if alt && c.id != 22601 { z } else { y };
                let k = key(&g, t);
                decide(&mut g, &mut Select(vec![t]));
                get(&g, k, X);
                assert!(g.battlefield.contains(&big));
            }
            22636 => {
                let x = add(&mut g, A, &c.def);
                let y = unit(&mut g, B);
                ability(
                    &mut g,
                    x,
                    true,
                    0,
                    vec![if alt {
                        Target::Player(B)
                    } else {
                        Target::Object(y)
                    }],
                );
                resolve(&mut g);
                assert_eq!(
                    g.player(B).unwrap().counter_count(CounterType::Poison),
                    u32::from(alt)
                );
                assert_eq!(
                    g.counter_count(y, CounterType::MinusOneMinusOne),
                    u32::from(!alt)
                );
            }
            22647 => {
                unit(&mut g, A);
                unit(&mut g, B);
                let land = basic(&mut g, A);
                fund(&mut g, "2g");
                let s = place(&mut g, &c.def, A, H);
                let a = action(&g, A, s).unwrap();
                act(&mut g, A, a, &mut Choose(alt)).unwrap();
                assert_eq!(
                    g.stack.last().unwrap().targets.len(),
                    if alt { 2 } else { 1 }
                );
                assert_eq!(g.battlefield.contains(&land), !alt);
            }
            22658 => {
                let l = basic(&mut g, A);
                top(&mut g, A, &real("Forest"));
                cast(&mut g, &c.def, A, vec![]);
                resolve(&mut g);
                assert_eq!(g.current_subtypes(l).unwrap(), vec![Subtype::Forest]);
                let a = mana(&g, l);
                act(&mut g, A, a, &mut First).unwrap();
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
            }
            22660 => {
                let x = unit(&mut g, A);
                let b = add(&mut g, B, &real("Wall of Tears"));
                attack_one(&mut g, x);
                let q = block_many(&mut g, x, &[b]);
                assert_eq!(hits(&q, b), 1);
                stack(&mut g, q);
                cast(&mut g, &c.def, A, vec![Target::Object(b)]);
                choose(&mut g, false);
                assert_eq!(g.stack.len(), 1);
                assert_eq!(g.stack[0].object_id, b);
            }
            22661 => {
                let x = add(&mut g, A, &c.def);
                let y = unit(&mut g, B);
                let k = key(&g, x);
                let l = key(&g, y);
                die(&mut g, x);
                pending_to_stack(&mut g);
                resolve(&mut g);
                get(&g, k, G);
                get(&g, l, X);
            }
            _ => unreachable!(),
        }
    }
}
struct EndPick(bool);
impl DecisionMaker for EndPick {
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        let opts = c.options.iter().filter(|v| v.legal).collect::<Vec<_>>();
        if opts.len() == 2 && c.min == 1 {
            return vec![opts[usize::from(self.0)].index];
        }
        First.decide_options(g, c)
    }
}
fn late(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        match c.id {
            22674 => {
                add(&mut g, A, &c.def);
                let y = add(&mut g, A, &real("Colossal Dreadmaw"));
                top(&mut g, A, &real("Forest"));
                attack_one(&mut g, y);
                resolve(&mut g);
                assert_eq!(g.counter_count(y, CounterType::Shield), 1);
                if alt {
                    let b = unit(&mut g, B);
                    block_many(&mut g, y, &[b]);
                }
                let co = g.combat.clone().unwrap();
                deal(&mut g, &co);
                assert_eq!(g.counter_count(y, CounterType::Shield), u32::from(!alt));
                finish(&mut g);
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(!alt));
            }
            22681 => {
                let x = add(&mut g, A, &c.def);
                for _ in 0..18 {
                    top(&mut g, A, &real("Forest"));
                }
                ability(&mut g, x, false, 0, vec![]);
                if alt {
                    mutate(&mut g, x, 2);
                }
                let n = g.current_power(x).unwrap() as usize;
                decide(&mut g, &mut Many);
                assert_eq!(g.battlefield.len(), n + 1);
                assert_eq!(g.player(A).unwrap().library.len(), 18 - n);
            }
            22709 => {
                let mut g = three();
                let x = add(&mut g, A, &c.def);
                for _ in 0..2 {
                    place(&mut g, &real("Opt"), A, G);
                }
                let y = unit(&mut g, B);
                let z = g.create_token_object_from_definition(&piece(&[Creature]), C, F);
                ability(&mut g, x, false, 1, vec![]);
                choose(&mut g, true);
                assert!(!g.battlefield.contains(&y));
                assert!(g.battlefield.contains(&z));
                assert_eq!(g.player(B).unwrap().life, 20);
                assert_eq!(g.player(C).unwrap().life, 16);
            }
            22784 | 22787 => {
                add(&mut g, A, &c.def);
                g.increase_speed(A, 4);
                assert!(g.has_max_speed(A));
                let y = add(&mut g, A, &real("Vampire Nighthawk"));
                if c.id == 22784 {
                    add(&mut g, A, &real("Furnace of Rath"));
                }
                let mut amounts = vec![];
                for rev in [false, true] {
                    let mut h = g.clone();
                    h.push_to_stack(StackEntry::ability(
                        y,
                        A,
                        vec![Effect::deal_damage(2, ChooseSpec::SpecificPlayer(B))],
                    ));
                    decide(&mut h, &mut EndPick(rev));
                    let n = 20 - h.player(B).unwrap().life;
                    assert_eq!(h.player(A).unwrap().life, 20 + n);
                    amounts.push(n);
                }
                amounts.sort();
                assert_eq!(
                    amounts,
                    if c.id == 22784 {
                        vec![5, 6]
                    } else {
                        vec![3, 3]
                    }
                );
            }
            22800 => {
                add(&mut g, A, &c.def);
                let x = add(&mut g, A, &real("Isamaru, Hound of Konda"));
                g.set_as_commander(x, A);
                let y = unit(&mut g, A);
                let k = key(&g, y);
                let a = add(&mut g, A, &real("Pacifism"));
                let b = add(&mut g, A, &real("Bonesplitter"));
                let l = key(&g, a);
                attach(&mut g, a, y);
                attach(&mut g, b, y);
                g.tap(y);
                g.add_counters(y, Plus, 1).unwrap();
                g.refresh_continuous_state().unwrap();
                g.turn.phase = Phase::Ending;
                g.turn.step = Some(Step::End);
                let mut q = TriggerQueue::new();
                ironsmith::game_loop::generate_and_queue_step_triggers(&mut g, &mut q);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Aim(Target::Object(y))).unwrap();
                resolve(&mut g);
                sba(&mut g);
                let z = get(&g, k, F);
                assert_ne!(z, y);
                assert_eq!(g.counter_count(z, Plus), 0);
                assert!(g.object(b).unwrap().attached_to.is_none());
                get(&g, l, G);
            }
            22805 => {
                let x = add(&mut g, A, &c.def);
                let pw = add(&mut g, A, &real("Jace Beleren"));
                top(&mut g, A, &real("Forest"));
                step(&mut g, true);
                assert_eq!(g.stack[0].object_id, x);
                resolve(&mut g);
                g.next_turn();
                g.turn.active_player = B;
                g.turn.priority_player = Some(B);
                let y = unit(&mut g, B);
                declare(
                    &mut g,
                    &[y],
                    if alt {
                        AttackTarget::Player(A)
                    } else {
                        AttackTarget::Planeswalker(pw)
                    },
                );
                step(&mut g, true);
                finish(&mut g);
                assert_eq!(tokens(&g).len(), if alt { 3 } else { 0 });
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(!alt));
            }
            22811 => {
                let x = arrive(&mut g, A, &c.def);
                pending_to_stack(&mut g);
                assert_eq!(g.stack[0].targets, vec![Target::Object(x)]);
                let p = g.current_power(x).unwrap();
                resolve(&mut g);
                assert_eq!(g.current_power(x), Some(p - 2));
            }
            22815 => {
                add(&mut g, A, &c.def);
                let y = add(&mut g, A, &piece(&[Artifact]));
                die(&mut g, y);
                pending_to_stack(&mut g);
                resolve(&mut g);
                let z = tokens(&g)[0];
                assert_eq!(g.current_name(z).as_deref(), Some("Scrap"));
                // The engine uses an internal MakeColorless marker on Scrap.
                // Test whether game rules actually count it as an ability.
                add(&mut g, A, &real("Muraganda Petroglyphs"));
                change(
                    &mut g,
                    z,
                    Modification::SetCardTypes(vec![Creature, Artifact]),
                );
                change(
                    &mut g,
                    z,
                    Modification::SetPowerToughness {
                        power: 1.into(),
                        toughness: 1.into(),
                        sublayer: ironsmith::continuous::PtSublayer::Setting,
                    },
                );
                stat(&g, z, 3, 3);
            }
            22883 => {
                let y = unit(&mut g, A);
                cast(&mut g, &c.def, A, vec![Target::Object(y)]);
                resolve(&mut g);
                if alt {
                    change(&mut g, y, Modification::ChangeController(B));
                }
                step(&mut g, true);
                finish(&mut g);
                assert_eq!(g.battlefield.contains(&y), alt);
            }
            _ => unreachable!(),
        }
    }
}
fn zeal(c: &Case) {
    let mut g = if c.id == 22842 { three() } else { game() };
    let aura = c.id <= 22840;
    let x = if aura {
        let s = add(&mut g, if c.id == 22836 { B } else { A }, &c.def);
        let y = add(&mut g, A, &real("Grizzly Bears"));
        attach(&mut g, s, y);
        y
    } else {
        add(&mut g, A, &c.def)
    };
    let y = match c.id {
        22840 | 22843 => x,
        22842 => unit(&mut g, C),
        _ => add(&mut g, A, &real("Grizzly Bears")),
    };
    if [22839, 22844].contains(&c.id) {
        declare(&mut g, &[x, y], AttackTarget::Player(B));
    } else {
        attack_one(&mut g, x);
    }
    let mut q = block_many(&mut g, x, &[]);
    if c.id == 22840 {
        stack(&mut g, q);
        assert!(g.stack.is_empty());
    } else {
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Aim(Target::Object(y))).unwrap();
        assert_eq!(g.stack[0].targets, vec![Target::Object(y)]);
        struct Yes;
        impl DecisionMaker for Yes {
            fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                assert_eq!(c.player, A);
                c.can_accept
            }
        }
        decide(&mut g, &mut Yes);
        assert!(g.damage_on(y) >= 3);
        sba(&mut g);
        if [22839, 22844].contains(&c.id) {
            assert!(!g.battlefield.contains(&y));
        }
    }
    let co = g.combat.clone().unwrap();
    deal(&mut g, &co);
    assert_eq!(
        g.player(B).unwrap().life,
        if c.id == 22840 { 18 } else { 20 }
    );
}
fn extra(c: &Case) {
    if c.id == 22182 {
        let mut g = three();
        add(&mut g, A, &c.def);
        let y = unit(&mut g, B);
        let z = unit(&mut g, C);
        for _ in 0..2 {
            top(&mut g, A, &real("Forest"));
        }
        let s = place(&mut g, &real("Into the Roil"), A, H);
        fund(&mut g, "2uu");
        let a = action(&g, A, s).unwrap();
        act(&mut g, A, a, &mut Select(vec![y])).unwrap();
        assert_eq!(
            g.player(A).unwrap().mana_pool.total(),
            0,
            "original spell must be kicked"
        );
        if g.stack.len() == 1 {
            pending_to_stack(&mut g);
        }
        decide(&mut g, &mut Select(vec![z]));
        assert_eq!(g.stack.len(), 2);
        assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(z)]);
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().hand.len(), 2);
    } else {
        let mut g = game();
        let x = add(&mut g, A, &c.def);
        let y = add(&mut g, A, &real("Grizzly Bears"));
        g.add_counters(y, Plus, 1).unwrap();
        let z = top(&mut g, A, &real("Join the Maestros"));
        fund(&mut g, "4b");
        let a = action(&g, A, z).unwrap();
        act(&mut g, A, a, &mut Select(vec![y])).unwrap();
        assert!(!g.battlefield.contains(&y));
        assert!(g.battlefield.contains(&x));
        if g.stack.len() == 1 {
            pending_to_stack(&mut g);
        }
        finish(&mut g);
        assert_eq!(tokens(&g).len(), 2);
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "first" => first(c),
        "avatar" => avatar(c),
        "eyes" => eyes(c),
        "ring" => ring(c),
        "middle" => middle(c),
        "late" => late(c),
        "zeal" => zeal(c),
        "extra" => extra(c),
        _ => unreachable!(),
    }
}

fn pending_to_stack(g: &mut GameState) {
    let q = pending(g);
    stack(g, q);
}
