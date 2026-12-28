//! Disciple of Bolas through Dominion Infiltration.
use super::myriad::{act, fund};
use super::*;
use Target::{Object as O, Player as P};
use Zone::{Battlefield as BF, Graveyard as GY, Hand, Library, Stack};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, ChooseSpec, CombatState, DecisionMaker, Effect,
    LegalAction, ObjectKind, StackEntry, StaticAbility, Step, Subtype, Target, TriggerEvent,
    TriggerQueue, Until, apply_attacker_declarations, check_triggers,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, NumberContext, OrderContext, PartitionContext, SelectObjectsContext,
        TargetsContext,
    },
    events::{DamageEvent, DamageTarget, EventCause},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct Plan {
    targets: Vec<Target>,
    ids: Vec<ObjectId>,
    no: bool,
    check_turn_order: bool,
    order: Vec<PlayerId>,
    booleans: Vec<PlayerId>,
    legal: Vec<Target>,

    offered: Vec<ObjectId>,
}
impl DecisionMaker for Plan {
    fn decide_options(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectOptionsContext,
    ) -> Vec<usize> {
        if let Some(o) = c.options.iter().find(|o| {
            o.legal
                && o.object_id.is_some_and(|x| self.ids.contains(&x))
                && c.options.iter().any(|v| v.description == "Don't copy")
        }) {
            return vec![o.index];
        }
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.object_id.is_some_and(|x| self.ids.contains(&x)))
        {
            return vec![o.index];
        }
        if c.options.iter().any(|o| o.description == "Don't copy")
            && let Some(o) = c.options.iter().find(|o| o.legal && o.object_id.is_some())
        {
            return vec![o.index];
        }
        if let Some(i) = c
            .soulbond_partners
            .iter()
            .position(|x| self.ids.contains(x))
        {
            return vec![i];
        }
        First.decide_options(g, c)
    }
    fn decide_order(&mut self, _: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        c.items.iter().map(|o| o.0).collect()
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        {
            self.booleans.push(c.player);
            !self.no && c.can_accept
        }
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        self.legal.extend(
            c.requirements
                .iter()
                .flat_map(|r| r.legal_targets.iter().cloned()),
        );
        if self.targets.is_empty() {
            return First.decide_targets(g, c);
        }
        for t in &self.targets {
            assert!(
                c.requirements.iter().any(|r| r.legal_targets.contains(t)),
                "missing {t:?} in {:?}",
                c.requirements
            );
        }
        self.targets.clone()
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.order.push(c.player);
        let legal: Vec<_> = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect();
        self.offered.extend(legal.iter().copied());
        let wanted: Vec<_> = self
            .ids
            .iter()
            .copied()
            .filter(|x| legal.contains(x))
            .collect();
        if !wanted.is_empty() {
            return wanted;
        }
        legal
            .into_iter()
            .take(if self.no { c.min } else { c.min.max(1) })
            .collect()
    }
    fn decide_text(
        &mut self,
        _: &GameState,
        _: &ironsmith::decisions::context::TextInputContext,
    ) -> String {
        "Fire".into()
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        2u32.clamp(c.min, c.max)
    }
    fn decide_partition(&mut self, _: &GameState, _: &PartitionContext) -> Vec<ObjectId> {
        vec![]
    }
}
fn resolve(g: &mut GameState, dm: &mut Plan) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn put(g: &mut GameState, dm: &mut Plan, mut q: TriggerQueue, n: usize) {
    let before = g.stack.len();
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
    assert_eq!(g.stack.len(), before + n);
}
fn gather(g: &mut GameState, dm: &mut Plan, n: usize) {
    let q = pending(g);
    put(g, dm, q, n);
}
fn add(g: &mut GameState, name: &str, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(&named(name), p, z)
}
fn play(g: &mut GameState, e: Effect) {
    let y = g.new_object_id();
    g.push_to_stack(StackEntry::ability(y, A, vec![e]));
    resolve(g, &mut Plan::default());
}
fn enter(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Hand);
    let k = g.object(x).unwrap().stable_id;
    play(
        g,
        Effect::move_to_zone(ChooseSpec::SpecificObject(x), BF, false),
    );
    g.find_object_by_stable_id(k).unwrap()
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn tokens(g: &GameState) -> usize {
    g.battlefield
        .iter()
        .filter(|&&x| g.object(x).unwrap().kind == ObjectKind::Token)
        .count()
}
fn named(name: &str) -> CardDefinition {
    super::subject(&json!({"route":name.to_lowercase().split(|c:char|!c.is_ascii_alphanumeric()).filter(|x|!x.is_empty()).collect::<Vec<_>>().join("-"),"faces":[name]})).remove(0)
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn attack(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    let v = ids
        .iter()
        .map(|&x| {
            g.remove_summoning_sickness(x);
            AttackerDeclaration {
                creature: x,
                target: AttackTarget::Player(B),
            }
        })
        .collect::<Vec<_>>();
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut q = TriggerQueue::new();
    let mut state = CombatState::default();
    apply_attacker_declarations(g, &mut state, &mut q, &v).unwrap();
    g.combat = Some(state);
    q
}
fn hit(g: &GameState, x: ObjectId, p: PlayerId) -> TriggerQueue {
    let e = TriggerEvent::new_with_provenance(
        DamageEvent::with_cause(
            x,
            DamageTarget::Player(p),
            1,
            true,
            EventCause::combat_damage(x),
        ),
        Default::default(),
    );
    let mut q = TriggerQueue::new();
    q.entries.extend(check_triggers(g, &e));
    q
}
fn part(g: &mut GameState, p: PlayerId, step: Step) -> TriggerQueue {
    g.turn.active_player = p;
    g.turn.priority_player = Some(p);
    g.turn.phase = if step == Step::End {
        Phase::Ending
    } else {
        Phase::Beginning
    };
    g.turn.step = Some(step);
    if step == Step::Upkeep {
        g.mark_upkeep_began(p);
    }
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn setup(c: &Case) -> (GameState, Plan) {
    let mut g = game();
    for f in &c.faces {
        g.register_linked_face_definition(f);
    }
    (g, Plan::default())
}
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Stack);
    g.push_to_stack(StackEntry::new(x, p).with_targets(ts));
    x
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let a = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(a, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn library(g: &mut GameState, p: PlayerId, n: usize) {
    for _ in 0..n {
        add(g, "Forest", p, Library);
    }
}
fn kill(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, GY).unwrap();
}
fn attach(g: &mut GameState, x: ObjectId, t: ObjectId) {
    assert!(g.attach_object_to_target(x, AttachmentTarget::Object(t)));
    g.refresh_continuous_state().unwrap();
}
fn ability(g: &mut GameState, x: ObjectId, ts: Vec<Target>) {
    let (i, p) = g
        .current_abilities(x)
        .unwrap()
        .into_iter()
        .enumerate()
        .find_map(|(i, a)| match a.kind {
            AbilityKind::Activated(t) => Some((i, t.effects)),
            _ => None,
        })
        .unwrap();
    g.push_to_stack(
        StackEntry::ability(x, A, p)
            .with_ability_index(i)
            .with_targets(ts),
    );
}
fn dmg(g: &mut GameState, x: ObjectId, p: PlayerId, t: ChooseSpec, n: i32) {
    g.push_to_stack(StackEntry::ability(x, p, vec![Effect::deal_damage(n, t)]));
    resolve(g, &mut Plan::default());
}
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g
}
const C: PlayerId = PlayerId(2);
fn linked(g: &mut GameState, route: &str, names: [&str; 2], p: PlayerId, z: Zone) -> ObjectId {
    let ds = subject(&json!({"route":route,"faces":names}));
    for d in &ds {
        g.register_linked_face_definition(d);
    }
    g.create_object_from_definition(&ds[0], p, z)
}
fn fire(g: &mut GameState, z: Zone) -> ObjectId {
    linked(g, "fire-ice", ["Fire", "Ice"], A, z)
}
fn cast(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
}
fn assigned(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>, n: u32) {
    let x = g.create_object_from_definition(d, p, Stack);
    let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        d.spell_effect.as_ref().unwrap(),
        p,
        Some(x),
        None,
    );
    let mut e = StackEntry::new(x, p).with_x(n).with_targets(ts);
    e.target_assignments =
        ironsmith::game_loop::build_target_assignments(&req, &e.targets, 0).unwrap();
    g.push_to_stack(e);
}
fn early(c: &Case) {
    for alt in [false, true] {
        let (mut g, mut dm) = setup(c);
        match c.id {
            17262 => {
                library(&mut g, A, 6);
                let y = creature(&mut g, "Offering", 3, 3);
                let s = enter(&mut g, &c.def, A);
                gather(&mut g, &mut dm, 1);
                if alt {
                    kill(&mut g, y);
                }
                dm.no = true;
                resolve(&mut g, &mut dm);
                assert_eq!(g.battlefield, vec![s]);
                assert_eq!(
                    (hand(&g, A), g.player(A).unwrap().life),
                    if alt { (0, 20) } else { (3, 23) }
                );
            }
            17265 => {
                let t = add(&mut g, "Grizzly Bears", B, BF);
                let x = enter(&mut g, &named("Banisher Priest"), A);
                dm.targets = vec![O(t)];
                gather(&mut g, &mut dm, 1);
                resolve(&mut g, &mut dm);
                assert_eq!(g.exile.len(), 1);
                dm.targets.clear();
                if alt {
                    kill(&mut g, x);
                    gather(&mut g, &mut dm, 0);
                    assert!(g.exile.is_empty());
                } else {
                    dm.no = true;
                    enter(&mut g, &c.def, A);
                    gather(&mut g, &mut dm, 1);
                    resolve(&mut g, &mut dm);
                    assert!(g.is_phased_out(x));
                    assert_eq!(g.exile.len(), 1);
                }
            }
            17278 => {
                let x = g.create_object_from_definition(&c.def, A, BF);
                let d = fire(&mut g, Hand);
                let y = add(&mut g, "Hill Giant", A, Library);
                let z = add(&mut g, "Grizzly Bears", A, Library);
                g.tap(x);
                play(&mut g, Effect::untap(ChooseSpec::SpecificObject(x)));
                gather(&mut g, &mut dm, 1);
                dm.ids = vec![d, y];
                resolve(&mut g, &mut dm);
                assert!(dm.offered.contains(&y) && !dm.offered.contains(&z));
                assert_eq!(hand(&g, A), 1);
                assert_eq!(
                    g.current_name(g.player(A).unwrap().hand[0]).unwrap(),
                    "Hill Giant"
                );
            }
            17305 => {
                add(&mut g, "Multani's Presence", B, BF);
                let x = spell(&mut g, &named("Divination"), B, vec![]);
                let k = g.object(x).unwrap().stable_id;
                spell(&mut g, &c.def, A, vec![]);
                resolve(&mut g, &mut dm);
                assert!(g.stack.is_empty());
                assert!(g.exile.contains(&g.find_object_by_stable_id(k).unwrap()));
                assert_eq!(hand(&g, B), 0);
                gather(&mut g, &mut dm, 0);
            }
            17311 | 17313 => {
                let mut g = three();
                for f in &c.faces {
                    g.register_linked_face_definition(f);
                }
                if alt {
                    g.turn.active_player = C;
                }
                for p in [B, C] {
                    add(&mut g, "Forest", p, BF);
                    add(&mut g, "Island", p, Hand);
                    if c.id == 17311 {
                        add(&mut g, "Hill Giant", p, BF);
                        add(&mut g, "Hill Giant", p, BF);
                        add(&mut g, "Grizzly Bears", p, BF);
                    }
                }
                let x = g.create_object_from_definition(&c.def, A, Stack);
                g.object_mut(x).unwrap().apply_definition_face(&c.faces[1]);
                g.push_to_stack(
                    StackEntry::new(x, A)
                        .with_casting_method(ironsmith::CastingMethod::SplitOtherHalf),
                );
                resolve(&mut g, &mut dm);
                for p in [B, C] {
                    assert_eq!(hand(&g, p), usize::from(c.id == 17311));
                    assert_eq!(g.player(p).unwrap().graveyard.len(), 1);
                }
                if c.id == 17311 {
                    assert_eq!(
                        dm.order,
                        if alt {
                            vec![C, B, C, B]
                        } else {
                            vec![B, C, B, C]
                        }
                    );
                    assert_eq!(
                        g.battlefield
                            .iter()
                            .filter(|&&x| g.current_name(x).as_deref() == Some("Hill Giant"))
                            .count(),
                        2
                    );
                } else {
                    assert_eq!(g.battlefield.len(), 2);
                }
            }
            17329 => {
                let y = add(
                    &mut g,
                    if alt { "Sol Ring" } else { "Glorious Anthem" },
                    B,
                    BF,
                );
                spell(&mut g, &c.def, A, vec![O(y)]);
                change(
                    &mut g,
                    y,
                    Modification::SetCardTypes(vec![if alt {
                        CardType::Enchantment
                    } else {
                        CardType::Artifact
                    }]),
                );
                resolve(&mut g, &mut dm);
                assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
            }
            17330 => {
                let y = add(
                    &mut g,
                    if alt { "Ornithopter" } else { "Dryad Arbor" },
                    A,
                    GY,
                );
                let x = g.create_object_from_definition(&c.def, A, Hand);
                fund(&mut g, "b");
                dm.targets = vec![O(y)];
                let a = cast(&g, x).unwrap();
                act(&mut g, A, a, &mut dm).unwrap();
                resolve(&mut g, &mut dm);
                assert_eq!(hand(&g, A), 1);
                assert_eq!(
                    g.current_name(g.player(A).unwrap().hand[0]).unwrap(),
                    if alt { "Ornithopter" } else { "Dryad Arbor" }
                );
            }
            17331 | 17332 => {
                let watcher = add(&mut g, "Wake Thrasher", A, BF);
                let y = add(
                    &mut g,
                    if alt { "Serra Angel" } else { "Grizzly Bears" },
                    A,
                    BF,
                );
                attack(&mut g, &[y]);
                assert_eq!(g.is_tapped(y), !alt);
                spell(&mut g, &c.def, B, vec![O(y)]);
                resolve(&mut g, &mut dm);
                assert!(!g.is_tapped(y));
                assert_eq!(g.current_controller(y), Some(B));
                if c.id == 17332 {
                    let q = pending(&mut g);
                    assert_eq!(
                        q.entries.iter().filter(|e| e.source == watcher).count(),
                        usize::from(!alt),
                        "untap while still controlled by the attacker"
                    );
                }
                assert!(!ironsmith::combat_state::is_attacking(
                    g.combat.as_ref().unwrap(),
                    y
                ));
            }
            17337 => {
                g.create_object_from_definition(&c.def, A, if alt { GY } else { BF });
                library(&mut g, A, 1);
                play(&mut g, Effect::surveil(1));
                gather(&mut g, &mut dm, usize::from(!alt));
                if !alt {
                    resolve(&mut g, &mut dm);
                }
                assert_eq!(hand(&g, A), usize::from(!alt));
            }
            17339 => {
                add(&mut g, "Blood Artist", B, BF);
                let y = add(&mut g, "Grizzly Bears", B, BF);
                let k = g.object(y).unwrap().stable_id;
                if alt {
                    let a = add(&mut g, "Hill Giant", A, BF);
                    dmg(&mut g, a, A, ChooseSpec::SpecificObject(y), 2);
                } else {
                    let x = g.create_object_from_definition(&c.def, A, Stack);
                    g.push_to_stack(StackEntry::new(x, A).with_x(2).with_targets(vec![O(y)]));
                    resolve(&mut g, &mut dm);
                }
                ironsmith::apply_state_based_actions(&mut g).unwrap();
                gather(&mut g, &mut dm, usize::from(alt));
                assert_eq!(
                    g.exile.contains(&g.find_object_by_stable_id(k).unwrap()),
                    !alt
                );
            }
            17343 | 17344 => {
                let x = add(&mut g, "Sol Ring", B, BF);
                let y = add(&mut g, "Bonesplitter", A, BF);
                g.add_counters(x, CounterType::Charge, 5).unwrap();
                g.add_counters(x, PLUS, 2).unwrap();
                dm.ids = vec![y];
                spell(&mut g, &c.def, A, vec![O(x)]);
                resolve(&mut g, &mut dm);
                assert!(!g.battlefield.contains(&x));
                assert_eq!(g.counter_count(y, PLUS), 7);
                if c.id == 17344 {
                    change(
                        &mut g,
                        y,
                        Modification::SetCardTypes(vec![CardType::Artifact, CardType::Creature]),
                    );
                    change(
                        &mut g,
                        y,
                        Modification::SetPowerToughness {
                            power: 2.into(),
                            toughness: 2.into(),
                            sublayer: ironsmith::continuous::PtSublayer::Setting,
                        },
                    );
                    assert_eq!(g.calculated_power(y), Some(9));
                }
            }
            17356 => {
                for _ in 0..3 {
                    add(&mut g, "Elite Vanguard", B, BF);
                }
                add(&mut g, "Grizzly Bears", A, BF);
                spell(&mut g, &c.def, A, vec![]);
                resolve(&mut g, &mut dm);
                assert_eq!(
                    (g.player(A).unwrap().life, g.player(B).unwrap().life),
                    (20, 18)
                );
            }
            17358 => {
                let mut g = three();
                let y = add(&mut g, "Sol Ring", B, BF);
                let z = add(&mut g, "Bonesplitter", C, BF);
                if alt {
                    g.turn.active_player = C;
                }
                assigned(&mut g, &c.def, A, vec![O(y), O(z)], 0);
                resolve(&mut g, &mut dm);
                assert_eq!(dm.booleans, if alt { vec![C, B] } else { vec![B, C] });
                assert_eq!(g.exile.len(), 2);
            }
            17359 => {
                let x = g.create_object_from_definition(&c.def, A, BF);
                add(&mut g, "Ainok Bond-Kin", A, BF);
                assert!(!g.object_has_ability(x, &StaticAbility::first_strike()));
                if alt {
                    g.add_counters(x, PLUS, 1).unwrap();
                } else {
                    ability(&mut g, x, vec![]);
                    resolve(&mut g, &mut dm);
                }
                assert!(g.object_has_ability(x, &StaticAbility::first_strike()));
            }
            17361 => {
                let watcher = add(&mut g, "Verity Circle", A, BF);
                let y = add(&mut g, "Grizzly Bears", B, BF);
                let k = g.object(y).unwrap().stable_id;
                for _ in 0..2 {
                    add(&mut g, "Sol Ring", A, BF);
                }
                spell(&mut g, &c.def, A, vec![O(y)]);
                if alt {
                    add(&mut g, "Sol Ring", A, BF);
                }
                resolve(&mut g, &mut dm);
                assert_eq!(
                    g.exile.contains(&g.find_object_by_stable_id(k).unwrap()),
                    alt
                );
                let q = pending(&mut g);
                assert!(
                    q.entries.iter().any(|e| e.source == watcher),
                    "tap event before exile"
                );
                if !alt {
                    assert!(g.is_tapped(y));
                }
            }
            17367 => {
                let y = add(&mut g, "Grizzly Bears", A, BF);
                let z = add(&mut g, "Hill Giant", A, BF);
                attack(&mut g, &[y, z]);
                spell(&mut g, &c.def, B, vec![P(A)]);
                dm.ids = vec![if alt { y } else { z }];
                resolve(&mut g, &mut dm);
                assert_eq!(dm.order, vec![A]);
                assert_eq!(g.battlefield.contains(&y), !alt);
                assert_eq!(g.battlefield.contains(&z), alt);
            }
            17370 => {
                g.create_object_from_definition(&c.def, A, BF);
                add(&mut g, "Garruk's Packleader", A, BF);
                let x = enter(&mut g, &named("Sol Ring"), A);
                assert_eq!(g.calculated_power(x), Some(7));
                assert!(g.current_has_subtype(x, Subtype::Dinosaur));
                gather(&mut g, &mut dm, 1);
            }
            _ => unreachable!(),
        }
    }
}
fn mid(c: &Case) {
    let (mut g, mut dm) = setup(c);
    match c.id {
        17391 => {
            let z = spell(&mut g, &named("Divination"), B, vec![]);
            let x = spell(&mut g, &c.def, A, vec![O(z)]);
            play(&mut g, Effect::copy_spell(ChooseSpec::SpecificObject(x)));
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g, &mut dm);
            assert_eq!(g.stack.len(), 2);
            let y = g.create_object_from_definition(&c.def, A, GY);
            spell(&mut g, &named("Mizzix's Mastery"), A, vec![O(y)]);
            dm.targets = vec![O(z)];
            resolve(&mut g, &mut dm);
            assert_eq!(g.stack.len(), 3);
            assert_eq!(
                g.current_name(g.stack[2].object_id).as_deref(),
                Some("Display of Power")
            );
        }
        17407 => {
            let x = g.create_object_from_definition(&c.def, A, BF);
            add(&mut g, "Forest", A, Hand);
            fund(&mut g, "3");
            dm.targets = vec![P(A)];
            let a = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
                .unwrap();
            act(&mut g, A, a, &mut dm).unwrap();
            assert_eq!(g.stack[0].targets, vec![P(A)]);
            resolve(&mut g, &mut dm);
            assert_eq!(hand(&g, A), 0);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
        }
        17411 | 17412 => {
            for correct in [true, false] {
                let (mut g, mut dm) = setup(c);
                let x = g.create_object_from_definition(&c.def, A, BF);
                let y = add(
                    &mut g,
                    if c.id == 17411 {
                        "Chalice of the Void"
                    } else {
                        "Etherium Sculptor"
                    },
                    A,
                    BF,
                );
                attach(&mut g, x, y);
                if c.id == 17412 {
                    fund(&mut g, if correct { "1u" } else { "2" });
                }
                let q = part(&mut g, A, Step::Upkeep);
                put(&mut g, &mut dm, q, 1);
                resolve(&mut g, &mut dm);
                assert_eq!(g.battlefield.contains(&y), c.id == 17411 || correct);
            }
        }
        17426 => {
            let y = fire(&mut g, Hand);
            let x = g.create_object_from_definition(&c.def, A, Hand);
            let k = g.object(x).unwrap().stable_id;
            let a = g.new_object_id();
            g.push_to_stack(StackEntry::ability(
                a,
                A,
                vec![Effect::move_to_zone(
                    ChooseSpec::SpecificObject(x),
                    BF,
                    false,
                )],
            ));
            resolve(&mut g, &mut dm);
            let f = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(g.chosen_named_option(f), Some("Fire"));
            add(&mut g, "Forest", A, BF);
            fund(&mut g, "ur");
            let options = |g: &GameState| {
                ironsmith::compute_legal_actions(g, A)
                    .unwrap()
                    .into_iter()
                    .filter_map(|a| match a {
                        LegalAction::CastSpell {
                            spell_id,
                            casting_method,
                            ..
                        } if spell_id == y => Some(casting_method),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            };
            assert_eq!(options(&g), vec![ironsmith::CastingMethod::SplitOtherHalf]);
            fund(&mut g, "3");
            assert_eq!(options(&g).len(), 2);
        }
        17436 => {
            struct Decrease;
            impl DecisionMaker for Decrease {
                fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                    c.can_accept
                }
                fn decide_options(
                    &mut self,
                    _: &GameState,
                    _: &ironsmith::decisions::context::SelectOptionsContext,
                ) -> Vec<usize> {
                    vec![1]
                }
            }
            add(&mut g, "Night Shift of the Living Dead", A, BF);
            g.force_next_die_roll(1);
            enter(&mut g, &c.def, A);
            gather(&mut g, &mut dm, 1);
            resolve_stack_entry_with(&mut g, &mut Decrease)
                .unwrap()
                .expect_complete();
            assert_eq!(
                g.player(A).unwrap().life,
                19,
                "only the adjustment costs life"
            );
        }
        17468 => {
            let y = add(&mut g, "Grizzly Bears", A, Library);
            let k = g.object(y).unwrap().stable_id;
            library(&mut g, A, 6);
            dm.ids = vec![y];
            dm.no = true;
            spell(&mut g, &c.def, A, vec![]);
            resolve(&mut g, &mut dm);
            assert_eq!(hand(&g, A), 3);
            assert!(g.exile.contains(&g.find_object_by_stable_id(k).unwrap()));
        }
        17485 | 17494 => {
            for n in ["Grizzly Bears", "Hill Giant"] {
                let (mut g, mut dm) = setup(c);
                add(&mut g, n, B, Hand);
                add(&mut g, "Forest", B, Hand);
                if c.id == 17494 {
                    add(
                        &mut g,
                        if n == "Hill Giant" {
                            "Grizzly Bears"
                        } else {
                            "Hill Giant"
                        },
                        B,
                        Hand,
                    );
                }
                let x = g.create_object_from_definition(&c.def, A, Hand);
                fund(&mut g, "8");
                dm.targets = vec![P(B)];
                let a = cast(&g, x).unwrap();
                act(&mut g, A, a, &mut dm).unwrap();
                assert_eq!(g.stack.len(), 2);
                dm.no = true;
                resolve(&mut g, &mut dm);
                assert_eq!(hand(&g, B), 1);
                assert_eq!(
                    g.current_name(g.player(B).unwrap().hand[0]).as_deref(),
                    Some("Forest")
                );
                assert_eq!(
                    g.player(B).unwrap().graveyard.len(),
                    if c.id == 17494 { 2 } else { 1 }
                );
            }
        }
        17495 => {
            let x = enter(&mut g, &c.def, A);
            gather(&mut g, &mut dm, 0);
            let t = enter(&mut g, &named("Grizzly Bears"), A);
            gather(&mut g, &mut dm, 1);
            resolve(&mut g, &mut dm);
            assert_eq!(g.player(A).unwrap().life, 21);
            ability(&mut g, x, vec![O(t)]);
            resolve(&mut g, &mut dm);
            assert!(!g.battlefield.contains(&t));
            gather(&mut g, &mut dm, 1);
            resolve(&mut g, &mut dm);
            assert_eq!(g.player(A).unwrap().life, 22);
        }
        17508 => {
            let mut g = three();
            let x = g.create_object_from_definition(&c.def, A, BF);
            let y = add(&mut g, "Grizzly Bears", A, BF);
            let b = add(&mut g, "Hill Giant", B, BF);
            let z = add(&mut g, "Hill Giant", C, BF);
            let ds = [(x, B), (y, C)].map(|(creature, p)| {
                g.remove_summoning_sickness(creature);
                AttackerDeclaration {
                    creature,
                    target: AttackTarget::Player(p),
                }
            });
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            let mut q = TriggerQueue::new();
            let mut state = CombatState::default();
            apply_attacker_declarations(&mut g, &mut state, &mut q, &ds).unwrap();
            g.combat = Some(state);
            dm.targets = vec![O(b)];
            put(&mut g, &mut dm, q, 1);
            assert!(!dm.legal.contains(&O(z)));
            resolve(&mut g, &mut dm);
            assert!(g.is_tapped(b) && !g.is_tapped(z));
        }
        17532 => {
            library(&mut g, A, 4);
            let x = enter(&mut g, &c.def, A);
            gather(&mut g, &mut dm, 1);
            resolve(&mut g, &mut dm);
            assert!(g.battlefield.contains(&x));
            assert_eq!(hand(&g, A), 0);
            assert!(
                !ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
            );
            let y = enter(&mut g, &c.def, A);
            dm.ids = vec![x];
            gather(&mut g, &mut dm, 1);
            resolve(&mut g, &mut dm);
            assert_eq!(g.battlefield, vec![y]);
            assert_eq!(hand(&g, A), 2);
            gather(&mut g, &mut dm, 1);
        }
        17573 => {
            for front in [true, false] {
                let (mut g, mut dm) = setup(c);
                let t = add(&mut g, "Grizzly Bears", B, BF);
                let y = if front {
                    linked(
                        &mut g,
                        "akoum-warrior-akoum-teeth",
                        ["Akoum Warrior", "Akoum Teeth"],
                        B,
                        Hand,
                    )
                } else {
                    linked(
                        &mut g,
                        "bala-ged-recovery-bala-ged-sanctuary",
                        ["Bala Ged Recovery", "Bala Ged Sanctuary"],
                        B,
                        Hand,
                    )
                };
                dm.ids = vec![y];
                spell(&mut g, &c.def, A, vec![O(t)]);
                resolve(&mut g, &mut dm);
                assert_eq!(hand(&g, B), usize::from(!front));
                assert_eq!(g.battlefield.len(), usize::from(front));
                if front {
                    assert_eq!(
                        g.current_name(g.battlefield[0]).as_deref(),
                        Some("Akoum Warrior")
                    );
                }
            }
        }
        17574 | 17576 => {
            for p in [A, B] {
                let (mut g, mut dm) = setup(c);
                let x = enter(&mut g, &c.def, A);
                let ct = CounterType::Intervention;
                assert_eq!(g.counter_count(x, ct), 2);
                let src = add(&mut g, "Sol Ring", p, BF);
                for i in 0..2 {
                    let (_, ev) = g.remove_counters(x, ct, 1, Some(src), Some(p)).unwrap();
                    let mut q = TriggerQueue::new();
                    q.entries.extend(check_triggers(&g, &ev));
                    put(&mut g, &mut dm, q, usize::from(i == 1 && p == A));
                }
                if p == A && c.id == 17576 {
                    resolve(&mut g, &mut dm);
                    assert!(
                        !g.player(A).unwrap().is_in_game() && !g.player(B).unwrap().is_in_game()
                    );
                }
            }
        }
        _ => unreachable!(),
    }
}
fn blockers(g: &mut GameState, v: &[(ObjectId, ObjectId)]) {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut state = g.combat.take().unwrap();
    let ds = v
        .iter()
        .map(|&(blocker, blocking)| ironsmith::decision::BlockerDeclaration { blocker, blocking })
        .collect::<Vec<_>>();
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::apply_blocker_declarations(g, &mut state, &mut q, &ds, B).unwrap();
    g.combat = Some(state);
}
fn late(c: &Case) {
    let (mut g, mut dm) = setup(c);
    match c.id {
        17561 | 17567 => {
            let a = creature(&mut g, "First", 2, 2);
            let b = creature(&mut g, "Second", 3, 3);
            let y = add(&mut g, "Wall of Frost", B, BF);
            attack(&mut g, &[a, b]);
            let pair = [(y, a)];
            blockers(&mut g, if c.id == 17567 { &pair } else { &[] });
            let x = g.create_object_from_definition(&c.def, B, Stack);
            g.push_to_stack(StackEntry::new(x, B).with_targets(vec![P(A)]).with_x(3));
            resolve(&mut g, &mut dm);
            g.turn.step = Some(Step::CombatDamage);
            let co = g.combat.clone().unwrap();
            ironsmith::game_loop::execute_combat_damage_step(&mut g, &co, false);
            assert_eq!(g.player(A).unwrap().life, 17);
            assert_eq!(20 - g.player(B).unwrap().life + g.damage_on(y) as i32, 2);
        }
        17606 => {
            g.create_object_from_definition(&c.def, A, BF);
            add(&mut g, "March of the Machines", A, BF);
            play(&mut g, Effect::create_tokens(named("Sol Ring"), 1));
            assert_eq!(tokens(&g), 1);
            let t = *g
                .battlefield
                .iter()
                .find(|&&id| g.object(id).unwrap().kind == ObjectKind::Token)
                .unwrap();
            assert_eq!(g.current_name(t).as_deref(), Some("Sol Ring"));
            assert!(g.current_is_creature(t));
            assert_eq!(g.calculated_power(t), Some(1));
        }
        17608 => {
            library(&mut g, A, 5);
            let x = g.create_object_from_definition(&c.def, A, BF);
            let q = hit(&g, x, A);
            put(&mut g, &mut dm, q, 1);
            resolve(&mut g, &mut dm);
            assert_eq!((hand(&g, A), hand(&g, B)), (2, 0));
        }
        17644 => {
            let t = add(&mut g, "Grizzly Bears", B, BF);
            let x = g.create_object_from_definition(&c.def, A, Hand);
            fund(&mut g, "r");
            assert!(cast(&g, x).is_none());
            let y = add(&mut g, "Hill Giant", A, BF);
            dm.targets = vec![O(y)];
            let a = cast(&g, x).unwrap();
            act(&mut g, A, a, &mut dm).unwrap();
            assert!(!dm.legal.contains(&O(t)));
            resolve(&mut g, &mut dm);
            assert_eq!(g.battlefield.len(), 3);
            change(&mut g, y, Modification::ChangeController(B));
            ironsmith::apply_state_based_actions(&mut g).unwrap();
            assert_eq!(g.battlefield.len(), 2);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
        }
        17648 => {
            let t = add(&mut g, "Grizzly Bears", A, BF);
            let x = g.create_object_from_definition(&c.def, A, Hand);
            fund(&mut g, "w");
            dm.targets = vec![O(t)];
            let a = cast(&g, x).unwrap();
            act(&mut g, A, a, &mut dm).unwrap();
            resolve(&mut g, &mut dm);
            let y = add(&mut g, "Hill Giant", B, BF);
            dmg(&mut g, y, B, ChooseSpec::SpecificObject(t), 3);
            assert_eq!(g.damage_on(t), 0);
        }
        17651 | 17652 => {
            struct Rep(bool);
            impl DecisionMaker for Rep {
                fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
                    if c.is_x_value {
                        2
                    } else {
                        1u32.clamp(c.min, c.max)
                    }
                }
                fn decide_options(
                    &mut self,
                    g: &GameState,
                    c: &ironsmith::decisions::context::SelectOptionsContext,
                ) -> Vec<usize> {
                    if let Some(o) = c
                        .options
                        .iter()
                        .find(|o| o.legal && o.description.to_lowercase().contains("replicate"))
                    {
                        if self.0 {
                            return vec![];
                        }
                        self.0 = true;
                        return vec![o.index];
                    }
                    First.decide_options(g, c)
                }
            }
            g.create_object_from_definition(&c.def, A, BF);
            let x = add(
                &mut g,
                if c.id == 17651 {
                    "Train of Thought"
                } else {
                    "Mind Spring"
                },
                A,
                Hand,
            );
            fund(&mut g, if c.id == 17651 { "2uu" } else { "4uuuu" });
            let a = cast(&g, x).unwrap();
            act(&mut g, A, a, &mut Rep(false)).unwrap();
            let s = g.stack[0].object_id;
            let costs = &g.object(s).unwrap().optional_costs;
            assert_eq!(
                costs
                    .iter()
                    .filter(|o| o.kind == ironsmith_core::OptionalCostKind::Replicate)
                    .count(),
                if c.id == 17651 { 2 } else { 1 }
            );
            if c.id == 17652 {
                assert_eq!(g.stack[0].x_value, Some(2));
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                assert_eq!(g.stack.len(), 2);
                resolve(&mut g, &mut dm);
                assert_eq!(g.stack[1].x_value, Some(2));
            }
        }
        17677 => {
            let y = add(&mut g, "Deep Analysis", A, GY);
            fund(&mut g, "u");
            assert!(cast(&g, y).is_none());
            g.create_object_from_definition(&c.def, A, BF);
            let a = cast(&g, y).unwrap();
            dm.targets = vec![P(A)];
            act(&mut g, A, a, &mut dm).unwrap();
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            let s = g.stack[0].object_id;
            assert_eq!(
                ironsmith::UnifiedObjectSnapshot::from_object_id(&g, s)
                    .unwrap()
                    .mana_value(),
                4
            );
        }
        17687 => {
            let x = add(&mut g, "Prodigal Sorcerer", A, BF);
            let y = add(&mut g, "Grizzly Bears", A, BF);
            g.create_object_from_definition(&c.faces[1], A, BF);
            assert_eq!(g.calculated_power(x), Some(3));
            assert_eq!(g.calculated_toughness(x), Some(2));
            assert!(g.object_has_ability(x, &StaticAbility::flying()));
            assert!(!g.object_has_ability(y, &StaticAbility::flying()));
        }
        17701 => {
            for same in [true, false] {
                let (mut g, mut dm) = setup(c);
                let y = g.create_object_from_definition(&c.def, A, Hand);
                let k = g.object(y).unwrap().stable_id;
                add(&mut g, "Creeping Dread", B, BF);
                add(
                    &mut g,
                    if same { "Grizzly Bears" } else { "Forest" },
                    B,
                    Hand,
                );
                let q = part(&mut g, B, Step::Upkeep);
                put(&mut g, &mut dm, q, 1);
                resolve(&mut g, &mut dm);
                let t = g.find_object_by_stable_id(k).unwrap();
                assert!(g.battlefield.contains(&t));
                assert_eq!(g.counter_count(t, PLUS), 2);
                assert_eq!(g.player(A).unwrap().life, if same { 17 } else { 20 });
            }
        }
        17719 => {
            let x = g.create_object_from_definition(&c.def, A, BF);
            let y = add(&mut g, "Grizzly Bears", A, BF);
            attach(&mut g, x, y);
            g.remove_summoning_sickness(y);
            assert!(ironsmith::can_attack(g.object(y).unwrap(), &g));
            change(&mut g, x, Modification::ChangeController(B));
            assert!(!ironsmith::can_attack(g.object(y).unwrap(), &g));
            change(&mut g, x, Modification::ChangeController(A));
            assert!(ironsmith::can_attack(g.object(y).unwrap(), &g));
        }
        17761 => {
            for no in [true, false] {
                let (mut g, mut dm) = setup(c);
                let x = g.create_object_from_definition(&c.def, A, BF);
                let y = add(&mut g, "Grizzly Bears", B, BF);
                add(&mut g, "Hill Giant", A, Hand);
                let q = hit(&g, x, B);
                put(&mut g, &mut dm, q, 1);
                assert!(g.stack[0].targets.is_empty());
                dm.no = no;
                resolve(&mut g, &mut dm);
                dm.targets = vec![O(y)];
                gather(&mut g, &mut dm, usize::from(!no));
                if !no {
                    assert_eq!(g.stack[0].targets, vec![O(y)]);
                    resolve(&mut g, &mut dm);
                }
                assert_eq!(g.battlefield.contains(&y), no);
            }
        }
        17803 => {
            let a = creature(&mut g, "First", 2, 2);
            let b = creature(&mut g, "Second", 3, 3);
            let v = [0, 1, 2].map(|_| add(&mut g, "Grizzly Bears", A, BF));
            attack(&mut g, &[a, b]);
            assigned(&mut g, &c.def, A, vec![P(B), O(v[0]), O(v[1]), O(v[2])], 0);
            resolve(&mut g, &mut dm);
            assert!(v.iter().all(|&x| g.current_controller(x) == Some(B)));
            for (y, z) in [(a, b), (b, a)] {
                let mut h = g.clone();
                blockers(&mut h, &[(v[0], y), (v[1], z), (v[2], z)]);
                assert_eq!(
                    ironsmith::combat_state::get_blockers(h.combat.as_ref().unwrap(), y),
                    &[v[0]]
                );
            }
        }
        17804 | 17807 | 17808 => {
            let y = match c.id {
                17804 => {
                    library(&mut g, A, 2);
                    add(&mut g, "Elvish Visionary", B, BF)
                }
                17807 => {
                    play(
                        &mut g,
                        Effect::create_tokens_player(
                            named("Grizzly Bears"),
                            1,
                            ironsmith::PlayerFilter::Specific(B),
                        ),
                    );
                    let x = g.battlefield[0];
                    g.add_counters(x, PLUS, 3).unwrap();
                    x
                }
                _ => {
                    let t = add(&mut g, "Grizzly Bears", B, BF);
                    let x = spell(&mut g, &named("Clone"), B, vec![]);
                    let k = g.object(x).unwrap().stable_id;
                    dm.ids = vec![t];
                    resolve(&mut g, &mut dm);
                    let y = g.find_object_by_stable_id(k).unwrap();
                    assert_eq!(g.current_name(y).as_deref(), Some("Grizzly Bears"));
                    y
                }
            };
            let x = g.create_object_from_definition(&c.def, A, Stack);
            g.object_mut(x).unwrap().x_value = Some(1);
            g.push_to_stack(StackEntry::new(x, A).with_targets(vec![O(y)]).with_x(1));
            resolve(&mut g, &mut dm);
            let t = *g
                .battlefield
                .iter()
                .find(|&&t| {
                    g.current_controller(t) == Some(A)
                        && g.object(t).unwrap().kind == ObjectKind::Token
                })
                .unwrap();
            assert!(g.current_has_subtype(t, Subtype::Dinosaur));
            assert_eq!(g.current_name(t), g.current_name(y));
            if c.id == 17804 {
                gather(&mut g, &mut dm, 1);
                resolve(&mut g, &mut dm);
                assert_eq!(hand(&g, A), 1);
            } else {
                assert_eq!(g.calculated_power(t), Some(2));
            }
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.id {
        ..=17370 => early(c),
        17391..=17532 | 17573..=17576 => mid(c),
        _ => late(c),
    }
}
