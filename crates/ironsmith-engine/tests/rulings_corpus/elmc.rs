//! Dominion Saboteur through Dragonfly Swarm.
use super::myriad::{act, fund};
use super::*;
use Target::{Object as O, Player as P};
use Zone::{Battlefield as BF, Exile, Graveyard as GY, Hand, Library, Stack};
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
    last: bool,
    empty: bool,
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
        if self.last
            && let Some(o) = c.options.iter().rev().find(|o| o.legal)
        {
            return vec![o.index];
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
        if self.empty {
            return vec![];
        }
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
        "Bear".into()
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
fn hit(g: &GameState, x: ObjectId, p: PlayerId, n: u32) -> TriggerQueue {
    let e = TriggerEvent::new_with_provenance(
        DamageEvent::with_cause(
            x,
            DamageTarget::Player(p),
            n,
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
fn ability(g: &mut GameState, x: ObjectId, n: usize, ts: Vec<Target>) {
    let (i, p) = g
        .current_abilities(x)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(t) => Some((i, t.effects)),
            _ => None,
        })
        .nth(n)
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
fn permanent(g: &mut GameState, c: &Case) -> ObjectId {
    g.create_object_from_definition(&c.def, A, BF)
}
fn damage(g: &mut GameState, first: bool) {
    g.turn.step = Some(Step::CombatDamage);
    let st = g.combat.clone().unwrap();
    ironsmith::execute_combat_damage_step(g, &st, first);
}
fn anthem(g: &mut GameState, x: ObjectId, dm: &mut Plan) {
    ability(g, x, 2, vec![]);
    resolve(g, dm);
}
fn cast_now(g: &mut GameState, x: ObjectId, dm: &mut Plan) {
    let a = cast(g, x).expect("cast available");
    act(g, A, a, dm).unwrap();
}
fn put_down(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    for pip in d.card.mana_cost.as_ref().unwrap().pips() {
        let (symbol, n) = match pip[0] {
            ironsmith::ManaSymbol::Generic(n) => (ironsmith::ManaSymbol::Colorless, n as u32),
            s => (s, 1),
        };
        g.player_mut(A).unwrap().mana_pool.add(symbol, n);
    }
    g.create_object_from_definition(d, A, Hand)
}
fn early(c: &Case) {
    for alt in [false, true] {
        let (mut g, mut dm) = setup(c);
        match c.id {
            17809 => {
                let y = add(
                    &mut g,
                    if alt {
                        "Arcbound Worker"
                    } else {
                        "Elvish Visionary"
                    },
                    B,
                    BF,
                );
                g.add_counters(y, PLUS, 2).unwrap();
                library(&mut g, A, 3);
                let x = enter(&mut g, &c.def, A);
                assert_eq!(g.current_name(x), g.current_name(y));
                assert_eq!(g.counter_count(x, PLUS), if alt { 3 } else { 2 });
                if !alt {
                    gather(&mut g, &mut dm, 1);
                    resolve(&mut g, &mut dm);
                    assert_eq!(hand(&g, A), 1);
                }
            }
            17818 => {
                let x = permanent(&mut g, c);
                anthem(&mut g, x, &mut dm);
                let y = creature(&mut g, "Trampler", 3, 5);
                let b = add(
                    &mut g,
                    if alt {
                        "Grizzly Bears"
                    } else {
                        "Wall of Stone"
                    },
                    B,
                    BF,
                );
                if !alt {
                    change(
                        &mut g,
                        b,
                        Modification::SetPowerToughness {
                            power: 0.into(),
                            toughness: 5.into(),
                            sublayer: ironsmith::continuous::PtSublayer::Setting,
                        },
                    );
                }
                attack(&mut g, &[y]);
                blockers(&mut g, &[(b, y)]);
                damage(&mut g, true);
                assert_eq!(g.damage_on(b), if alt { 2 } else { 3 });
                ironsmith::apply_state_based_actions(&mut g).unwrap();
                assert_eq!(g.battlefield.contains(&b), !alt);
                damage(&mut g, false);
                assert_eq!(g.player(B).unwrap().life, if alt { 16 } else { 19 });
            }
            17834 => {
                permanent(&mut g, c);
                let y = add(&mut g, "Grizzly Bears", A, BF);
                let k = g.object(y).unwrap().stable_id;
                let a = add(&mut g, "Holy Strength", A, BF);
                let e = add(&mut g, "Bonesplitter", A, BF);
                attach(&mut g, a, y);
                attach(&mut g, e, y);
                g.add_counters(y, PLUS, 2).unwrap();
                dm.targets = vec![O(y)];
                let q = part(&mut g, A, Step::End);
                put(&mut g, &mut dm, q, 1);
                resolve(&mut g, &mut dm);
                ironsmith::apply_state_based_actions(&mut g).unwrap();
                let z = g.find_object_by_stable_id(k).unwrap();
                assert_ne!(z, y);
                assert!(
                    g.battlefield.contains(&z)
                        && g.battlefield.contains(&e)
                        && !g.battlefield.contains(&a)
                );
                assert_eq!(g.counter_count(z, PLUS), 0);
                assert_eq!(g.calculated_power(z), Some(2));
            }
            17835 | 17836 => {
                let x = permanent(&mut g, c);
                add(&mut g, "Bonesplitter", A, BF);
                let twice = c.id == 17835 && alt;
                if c.id == 17836 {
                    add(&mut g, "Thalia, Guardian of Thraben", B, BF);
                }
                for _ in 0..if twice { 2 } else { 1 } {
                    g.untap(x);
                    let q = attack(&mut g, &[x]);
                    put(&mut g, &mut dm, q, 1);
                    resolve(&mut g, &mut dm);
                    g.combat = None;
                }
                g.turn.phase = Phase::NextMain;
                g.turn.step = None;
                g.turn.priority_player = Some(A);
                g.mark_main_phase_started();
                let z = add(&mut g, "Divination", A, Hand);
                let mut control = g.clone();
                fund(&mut control, if c.id == 17836 { "3u" } else { "2u" });
                assert!(
                    cast(&control, z).is_some(),
                    "full printed cost plus any tax must allow casting"
                );
                fund(
                    &mut g,
                    if twice {
                        "u"
                    } else if c.id == 17835 {
                        "1u"
                    } else {
                        "2u"
                    },
                );
                cast_now(&mut g, z, &mut dm);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                assert_eq!(
                    ironsmith::UnifiedObjectSnapshot::from_object_id(&g, g.stack[0].object_id)
                        .unwrap()
                        .mana_value(),
                    3
                );
            }
            17838 => {
                permanent(&mut g, c);
                play(
                    &mut g,
                    Effect::create_tokens_player(
                        named("Grizzly Bears"),
                        1,
                        ironsmith::PlayerFilter::Specific(B),
                    ),
                );
                let t = *g
                    .battlefield
                    .iter()
                    .find(|&&x| g.object(x).unwrap().kind == ObjectKind::Token)
                    .unwrap();
                assert_eq!(g.object(t).unwrap().owner, B);
                change(&mut g, t, Modification::ChangeController(A));
                assert_eq!(g.calculated_power(t), Some(4));
                assert!(g.current_has_subtype(t, Subtype::Pirate));
            }
            17839 => {
                spell(&mut g, &c.def, A, vec![]);
                resolve(&mut g, &mut dm);
                let t = enter(&mut g, &named("Diregraf Ghoul"), B);
                assert!(g.is_tapped(t));
                gather(&mut g, &mut dm, 0);
                let y = add(&mut g, "Grizzly Bears", B, BF);
                play(&mut g, Effect::tap(ChooseSpec::SpecificObject(y)));
                gather(&mut g, &mut dm, 1);
                resolve(&mut g, &mut dm);
                assert!(g.battlefield.contains(&t) && !g.battlefield.contains(&y));
            }
            17849 => {
                let x = permanent(&mut g, c);
                let y = add(&mut g, "Ichor Wellspring", A, BF);
                library(&mut g, A, 1);
                dm.targets = vec![O(y)];
                let q = hit(&g, x, B, 1);
                put(&mut g, &mut dm, q, 1);
                resolve(&mut g, &mut dm);
                assert_eq!(tokens(&g), 1);
                gather(&mut g, &mut dm, 1);
                resolve(&mut g, &mut dm);
                assert_eq!(hand(&g, A), 1);
            }
            17873 => {
                permanent(&mut g, c);
                let q = part(&mut g, A, Step::End);
                put(&mut g, &mut dm, q, 0);
                let y = creature(&mut g, "Actor", 2, 2);
                change(&mut g, y, Modification::AddSubtypes(vec![Subtype::Robot]));
                g.next_turn();
                g.next_turn();
                let q = part(&mut g, A, Step::End);
                put(&mut g, &mut dm, q, 1);
                if alt {
                    kill(&mut g, y);
                }
                dm.last = true;
                resolve(&mut g, &mut dm);
                assert_eq!(tokens(&g), usize::from(!alt));
            }
            17877 | 17878 | 17888 => {
                let y = creature(&mut g, "Partner", 2, 2);
                let x = enter(&mut g, &c.def, A);
                dm.ids = vec![y];
                gather(&mut g, &mut dm, 1);
                resolve(&mut g, &mut dm);
                assert_eq!(g.soulbond_partner(x), Some(y));
                if c.id == 17888 {
                    g.add_counters(y, PLUS, 3).unwrap();
                    library(&mut g, A, 7);
                    kill(&mut g, y);
                    gather(&mut g, &mut dm, 1);
                    resolve(&mut g, &mut dm);
                    assert_eq!(hand(&g, A), 5);
                } else {
                    spell(&mut g, &named("Blasphemous Act"), B, vec![]);
                    resolve(&mut g, &mut dm);
                    ironsmith::apply_state_based_actions(&mut g).unwrap();
                    assert!(g.battlefield.is_empty());
                    dm.targets = vec![P(B)];
                    gather(&mut g, &mut dm, 2);
                    resolve(&mut g, &mut dm);
                    assert_eq!(g.player(B).unwrap().life, 7);
                    resolve(&mut g, &mut dm);
                    assert_eq!(g.player(B).unwrap().life, -6);
                }
            }
            17892 => {
                let x = permanent(&mut g, c);
                let q = part(&mut g, A, Step::End);
                put(&mut g, &mut dm, q, 1);
                resolve(&mut g, &mut dm);
                let y = *g.battlefield.iter().find(|&&t| t != x).unwrap();
                let z = add(&mut g, "Grizzly Bears", B, BF);
                g.remove_summoning_sickness(y);
                assert!(!ironsmith::can_attack(g.object(y).unwrap(), &g));
                assert!(!ironsmith::can_block(
                    g.object(z).unwrap(),
                    g.object(y).unwrap(),
                    &g
                ));
                kill(&mut g, x);
                assert!(ironsmith::can_attack(g.object(y).unwrap(), &g));
                assert!(ironsmith::can_block(
                    g.object(z).unwrap(),
                    g.object(y).unwrap(),
                    &g
                ));
            }
            17896 => {
                add(&mut g, "Forest", B, Hand);
                if alt {
                    add(&mut g, "Grizzly Bears", B, Hand);
                }
                let x = g.create_object_from_definition(&c.def, A, Stack);
                g.push_to_stack(
                    StackEntry::new(x, A)
                        .with_chosen_modes(Some(vec![1]))
                        .with_targets(vec![P(B)]),
                );
                dm.no = true;
                resolve(&mut g, &mut dm);
                assert_eq!(hand(&g, B), 1);
                assert_eq!(g.exile.len(), usize::from(alt));
            }
            17900 => {
                let x = g.create_object_from_definition(&c.def, A, Stack);
                let m = vec![1, 1, 2];
                g.object_mut(x).unwrap().x_value = Some(3);
                g.push_to_stack(
                    StackEntry::new(x, A)
                        .with_x(3)
                        .with_chosen_modes(Some(m.clone())),
                );
                add(&mut g, "Forest", B, Hand);
                play(&mut g, Effect::copy_spell(ChooseSpec::SpecificObject(x)));
                assert_eq!(g.stack[1].chosen_modes.as_ref(), Some(&m));
                resolve(&mut g, &mut dm);
                assert_eq!(tokens(&g), 2);
                assert_eq!(hand(&g, B), 0);
            }
            17904 => {
                library(&mut g, A, if alt { 6 } else { 4 });
                library(&mut g, B, 8);
                let x = g.create_object_from_definition(&c.def, A, Hand);
                fund(&mut g, "bbbbbb");
                cast_now(&mut g, x, &mut dm);
                resolve(&mut g, &mut dm);
                gather(&mut g, &mut dm, 1);
                resolve(&mut g, &mut dm);
                assert_eq!(g.exile.len(), 2);
                assert!(
                    g.exile
                        .iter()
                        .all(|&t| g.object(t).unwrap().owner == B && g.is_face_down(t))
                );
            }
            _ => unreachable!(),
        }
    }
}
fn mid(c: &Case) {
    for alt in [false, true] {
        let (mut g, mut dm) = setup(c);
        match c.id {
            17922 => {
                let mut g = three();
                let x = permanent(&mut g, c);
                library(&mut g, A, 7);
                let mut q = hit(&g, x, B, 1);
                q.entries.extend(hit(&g, x, C, 3).entries);
                put(&mut g, &mut dm, q, 2);
                let mut counts = vec![];
                for _ in 0..2 {
                    dm.offered.clear();
                    resolve(&mut g, &mut dm);
                    counts.push(dm.offered.len());
                }
                counts.sort();
                assert_eq!(counts, vec![1, 3]);
                assert_eq!(hand(&g, A), 2);
            }
            17927 | 17928 => {
                let x = permanent(&mut g, c);
                g.set_chosen_creature_type(
                    x,
                    if alt {
                        Subtype::Human
                    } else {
                        Subtype::Soldier
                    },
                );
                let y = add(&mut g, "Elite Vanguard", A, Hand);
                fund(&mut g, "w");
                cast_now(&mut g, y, &mut dm);
                assert_eq!(g.stack.len(), 2);
                resolve(&mut g, &mut dm);
                assert_eq!(g.counter_count(x, CounterType::Charge), 1);
                assert_eq!(g.battlefield, vec![x]);
                resolve(&mut g, &mut dm);
                let z = *g.battlefield.iter().find(|&&a| a != x).unwrap();
                assert_eq!(g.calculated_power(z), Some(3));
                assert_eq!(g.calculated_toughness(z), Some(2));
            }
            17929 => {
                let x = permanent(&mut g, c);
                library(&mut g, B, 5);
                let y = add(&mut g, "Wall of Stone", A, BF);
                ability(&mut g, x, 0, vec![P(B)]);
                if alt {
                    kill(&mut g, y);
                } else {
                    add(&mut g, "Wall of Frost", A, BF);
                }
                resolve(&mut g, &mut dm);
                assert_eq!(
                    g.player(B).unwrap().graveyard.len(),
                    if alt { 1 } else { 3 }
                );
            }
            17935 => {
                permanent(&mut g, c);
                let x = creature(&mut g, "Attacker", 2, 2);
                for _ in 0..2 {
                    add(
                        &mut g,
                        if alt {
                            "Llanowar Elves"
                        } else {
                            "Dwarven Miner"
                        },
                        A,
                        Library,
                    );
                }
                let q = attack(&mut g, &[x]);
                put(&mut g, &mut dm, q, 1);
                resolve(&mut g, &mut dm);
                let t = g
                    .combat
                    .as_ref()
                    .unwrap()
                    .attackers
                    .iter()
                    .find(|a| a.creature != x)
                    .unwrap()
                    .creature;
                assert!(g.is_tapped(t));
                assert!(g.object_has_ability(
                    t,
                    &if alt {
                        StaticAbility::hexproof()
                    } else {
                        StaticAbility::trample()
                    }
                ));
            }
            17943 => {
                permanent(&mut g, c);
                let (p, t) = if alt { (3, 5) } else { (5, 3) };
                let x = creature(&mut g, "Unequal", p, t);
                let q = attack(&mut g, &[x]);
                put(&mut g, &mut dm, q, 1);
                resolve(&mut g, &mut dm);
                assert_eq!(g.calculated_power(x), Some(p + 2));
                assert_eq!(g.calculated_toughness(x), Some(t + 2));
            }
            17945 | 17946 => {
                g.create_object_from_definition(&c.def, if alt { A } else { B }, BF);
                let t = creature(&mut g, "Charger", 2, 3);
                let y = add(&mut g, "Wall of Frost", B, BF);
                attack(&mut g, &[t]);
                if c.id == 17945 {
                    blockers(&mut g, &[]);
                    damage(&mut g, false);
                    assert_eq!(g.player(B).unwrap().life, 17);
                } else {
                    blockers(&mut g, &[(y, t)]);
                    damage(&mut g, false);
                    assert_eq!(g.damage_on(y), 3);
                    assert_eq!(g.damage_on(t), 7);
                }
            }
            17958 => {
                let mut g = three();
                let y = creature(&mut g, "Attacker", 2, 2);
                let x = g.create_object_from_definition(&c.faces[1], A, BF);
                attach(&mut g, x, y);
                let q = attack(&mut g, &[y]);
                put(&mut g, &mut dm, q, 1);
                dm.last = alt;
                resolve(&mut g, &mut dm);
                let combat = g.combat.as_ref().unwrap();
                let t = combat.attackers.iter().find(|a| a.creature != y).unwrap();
                assert_eq!(t.target, AttackTarget::Player(if alt { C } else { B }));
                assert!(g.is_tapped(t.creature));
            }
            17977 => {
                let mut targets = vec![];
                for i in 0..2 {
                    let s = spell(&mut g, &named("Lightning Bolt"), B, vec![P(A)]);
                    targets.push(O(s));
                    if !alt && i == 0 {
                        resolve(&mut g, &mut dm);
                        targets.clear();
                        assert_eq!(g.player(A).unwrap().life, 17);
                    }
                }
                assert_eq!(targets.len(), if alt { 2 } else { 1 });
                spell(&mut g, &c.def, A, targets);
                resolve(&mut g, &mut dm);
                assert!(g.stack.is_empty());
                assert_eq!(g.player(A).unwrap().life, if alt { 20 } else { 17 });
            }
            17996..=17998 => {
                let d = CardDefinitionBuilder::new(CardId::new(), "Shuffle observer")
                    .card_types(vec![CardType::Enchantment])
                    .with_trigger(
                        ironsmith::triggers::Trigger::player_shuffles_library(
                            ironsmith::PlayerFilter::Specific(A),
                            false,
                            false,
                        ),
                        vec![Effect::gain_life(1)],
                    )
                    .build();
                let s = g.create_object_from_definition(&d, A, BF);
                library(&mut g, A, 5);
                if c.id == 17996 {
                    add(&mut g, "Grizzly Bears", B, BF);
                    let x = enter(&mut g, &named("Clone"), A);
                    assert_eq!(g.current_name(x).as_deref(), Some("Grizzly Bears"));
                    let z = add(&mut g, "Grizzly Bears", A, Library);
                    dm.ids = vec![z];
                    add(&mut g, "Clone", A, Library);
                }
                if c.id == 17998 {
                    let t = add(&mut g, "Forest", A, BF);
                    change(
                        &mut g,
                        t,
                        Modification::SetCardTypes(vec![CardType::Creature, CardType::Land]),
                    );
                    change(
                        &mut g,
                        t,
                        Modification::SetPowerToughness {
                            power: 2.into(),
                            toughness: 2.into(),
                            sublayer: ironsmith::continuous::PtSublayer::Setting,
                        },
                    );
                }
                let n = g.battlefield.len();
                spell(&mut g, &c.def, A, vec![]);
                resolve(&mut g, &mut dm);
                assert_eq!(g.battlefield.len(), n + usize::from(c.id == 17996));
                if c.id == 17996 {
                    assert_eq!(
                        g.current_name(*g.battlefield.last().unwrap()).as_deref(),
                        Some("Grizzly Bears")
                    );
                }
                assert!(pending(&mut g).entries.iter().any(|e| e.source == s));
            }
            18012 => {
                let x = permanent(&mut g, c);
                anthem(&mut g, x, &mut dm);
                let v = [0, 1, 2].map(|_| add(&mut g, "Forest", B, BF));
                for t in v {
                    g.tap(t);
                }
                g.next_turn();
                dm.ids = vec![v[1], v[2]];
                ironsmith::turn::execute_untap_step_with(&mut g, &mut dm).unwrap();
                assert_eq!(dm.order, vec![B]);
                assert!(g.is_tapped(v[0]) && !g.is_tapped(v[1]) && !g.is_tapped(v[2]));
            }
            18013 => {
                let x = permanent(&mut g, c);
                let y = add(&mut g, "Grizzly Bears", B, BF);
                let a = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
                    .unwrap();
                dm.empty = alt;
                dm.targets = vec![O(y)];
                act(&mut g, A, a, &mut dm).unwrap();
                assert_eq!(g.stack[0].targets.len(), usize::from(!alt));
                resolve(&mut g, &mut dm);
                assert_eq!(g.calculated_power(y), Some(if alt { 2 } else { -1 }));
            }
            18015 => {
                g.create_object_from_definition(&c.def, A, if alt { GY } else { BF });
                let s = add(&mut g, "Opt", A, Hand);
                fund(&mut g, "u");
                cast_now(&mut g, s, &mut dm);
                assert_eq!(g.stack.len(), if alt { 1 } else { 2 });
                if !alt {
                    resolve(&mut g, &mut dm);
                }
                assert_eq!(hand(&g, A), usize::from(!alt));
            }
            18036 | 18037 | 18089 => {
                let y = add(&mut g, "Sol Ring", B, BF);
                let k = g.object(y).unwrap().stable_id;
                change(
                    &mut g,
                    y,
                    Modification::AddSubtypes(vec![Subtype::Attraction]),
                );
                if c.id == 18089 {
                    dm.last = true;
                    dm.targets = vec![O(y)];
                    enter(&mut g, &c.def, A);
                    gather(&mut g, &mut dm, 1);
                } else {
                    add(&mut g, "Grizzly Bears", B, Hand);
                    assert!(g.current_has_subtype(y, Subtype::Attraction));
                    let id = put_down(&mut g, &c.def);
                    dm.targets = vec![P(B), O(y)];
                    cast_now(&mut g, id, &mut dm);
                    assert_eq!(g.stack[0].targets, dm.targets);
                    if c.id == 18036 && alt {
                        g.move_object_by_effect(y, Hand).unwrap();
                    }
                }
                resolve(&mut g, &mut dm);
                if c.id != 18089 {
                    assert_eq!(
                        g.player(B).unwrap().graveyard.len(),
                        if c.id == 18036 && alt { 1 } else { 2 }
                    );
                }
                if c.id != 18036 || !alt {
                    assert!(
                        g.player(B)
                            .unwrap()
                            .graveyard
                            .contains(&g.find_object_by_stable_id(k).unwrap())
                    );
                }
            }
            _ => unreachable!(),
        }
    }
}
fn late(c: &Case) {
    for alt in [false, true] {
        let (mut g, mut dm) = setup(c);
        match c.id {
            18061 => {
                permanent(&mut g, c);
                let t = enter(&mut g, &named("Arcbound Worker"), if alt { A } else { B });
                assert_eq!(g.counter_count(t, PLUS), if alt { 2 } else { 1 });
                assert_eq!(g.object_has_ability(t, &StaticAbility::hexproof()), alt);
            }
            18063 => {
                let y = add(&mut g, "Grizzly Bears", A, BF);
                let k = g.object(y).unwrap().stable_id;
                enter(&mut g, &c.def, A);
                dm.last = true;
                dm.targets = vec![O(y)];
                gather(&mut g, &mut dm, 1);
                resolve(&mut g, &mut dm);
                let q = part(&mut g, A, Step::End);
                put(&mut g, &mut dm, q, 0);
                kill(&mut g, y);
                gather(&mut g, &mut dm, 1);
                resolve(&mut g, &mut dm);
                assert!(
                    g.player(A)
                        .unwrap()
                        .graveyard
                        .contains(&g.find_object_by_stable_id(k).unwrap())
                );
                g.next_turn();
                let q = part(&mut g, B, Step::End);
                put(&mut g, &mut dm, q, 1);
                resolve(&mut g, &mut dm);
                let t = g.find_object_by_stable_id(k).unwrap();
                assert!(g.battlefield.contains(&t));
                assert_eq!(g.counter_count(t, PLUS), 1);
            }
            18074 => {
                let x = permanent(&mut g, c);
                let y = add(&mut g, "Grizzly Bears", A, BF);
                g.add_counters(y, PLUS, 2).unwrap();
                if alt {
                    dmg(&mut g, x, A, ChooseSpec::SpecificObject(y), 4);
                    ironsmith::apply_state_based_actions(&mut g).unwrap();
                } else {
                    play(&mut g, Effect::destroy(ChooseSpec::SpecificObject(y)));
                }
                assert!(g.battlefield.contains(&y));
                assert_eq!(g.counter_count(y, PLUS), 0);
                assert_eq!(g.damage_on(y), 0);
                g.add_counters(y, PLUS, 1).unwrap();
                g.push_to_stack(StackEntry::ability(y, A, vec![Effect::sacrifice_source()]));
                resolve(&mut g, &mut dm);
                assert!(!g.battlefield.contains(&y));
            }
            18090 => {
                let x = permanent(&mut g, c);
                let y = add(&mut g, "Grizzly Bears", A, BF);
                attach(&mut g, x, y);
                assert!(g.current_has_subtype(y, Subtype::Bear));
                assert!(g.current_has_subtype(y, Subtype::Dragon));
                if alt {
                    ability(&mut g, y, 0, vec![]);
                    resolve(&mut g, &mut dm);
                    assert_eq!(g.calculated_power(y), Some(4));
                    assert!(g.current_has_subtype(y, Subtype::Dragon));
                }
            }
            18092 => {
                add(&mut g, "Shivan Dragon", A, BF);
                let y = add(&mut g, "Grizzly Bears", B, BF);
                let x = g.create_object_from_definition(&c.def, A, Hand);
                fund(&mut g, "1r");
                dm.targets = vec![O(y)];
                cast_now(&mut g, x, &mut dm);
                assert_eq!(g.stack[0].targets, vec![O(y)]);
                if alt {
                    kill(&mut g, y);
                }
                resolve(&mut g, &mut dm);
                assert_eq!(g.player(B).unwrap().life, if alt { 20 } else { 17 });
            }
            18097 | 18098 => {
                permanent(&mut g, c);
                if c.id == 18097 {
                    add(&mut g, "Mycosynth Lattice", A, BF);
                }
                play(
                    &mut g,
                    Effect::create_tokens(
                        named(if c.id == 18097 {
                            "Grizzly Bears"
                        } else {
                            "Ornithopter"
                        }),
                        2,
                    ),
                );
                assert_eq!(tokens(&g), 2);
                for &t in &g.battlefield {
                    if g.object(t).unwrap().kind == ObjectKind::Token {
                        assert_eq!(g.current_has_subtype(t, Subtype::Dragon), c.id == 18098);
                        assert_eq!(g.object_has_card_type(t, CardType::Artifact), c.id == 18097);
                        assert_eq!(
                            g.calculated_power(t),
                            Some(if c.id == 18097 { 2 } else { 5 })
                        );
                        assert_eq!(
                            g.object_has_ability(t, &StaticAbility::flying()),
                            c.id == 18098
                        );
                    }
                }
            }
            18106 => {
                let x = permanent(&mut g, c);
                let t = add(&mut g, "Phyrexian Fleshgorger", A, Hand);
                fund(&mut g, "1bb");
                cast_now(&mut g, t, &mut dm);
                let y = g.stack[0].object_id;
                assert_eq!(
                    ironsmith::UnifiedObjectSnapshot::from_object_id(&g, y)
                        .unwrap()
                        .mana_value(),
                    3
                );
                ability(&mut g, x, 1, vec![O(y)]);
                resolve(&mut g, &mut dm);
                assert_eq!(g.stack.len(), 2);
                let z = g.stack[1].object_id;
                assert_eq!(
                    ironsmith::UnifiedObjectSnapshot::from_object_id(&g, z)
                        .unwrap()
                        .mana_value(),
                    3
                );
                resolve(&mut g, &mut dm);
                let token = *g
                    .battlefield
                    .iter()
                    .find(|&&t| g.object(t).unwrap().kind == ObjectKind::Token)
                    .unwrap();
                assert_eq!(g.calculated_power(token), Some(3));
                assert_eq!(g.calculated_toughness(token), Some(3));
            }
            18126 => {
                let x = permanent(&mut g, c);
                let t = creature(&mut g, "Offering", 2, 2);
                library(&mut g, A, 4);
                assert!(
                    !ironsmith::compute_legal_actions(&g, A)
                        .unwrap()
                        .iter()
                        .any(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
                );
                if alt {
                    kill(&mut g, t);
                } else {
                    g.push_to_stack(StackEntry::ability(t, A, vec![Effect::sacrifice_source()]));
                    resolve(&mut g, &mut dm);
                }
                gather(&mut g, &mut dm, usize::from(!alt));
                if !alt {
                    resolve(&mut g, &mut dm);
                    assert_eq!(hand(&g, A), 1);
                }
            }
            18147 | 18148 => {
                let y = creature(&mut g, "Small", 2, 2);
                let b = add(&mut g, "Hill Giant", B, BF);
                let s = g.create_object_from_definition(&c.def, A, Hand);
                attack(&mut g, &[y]);
                blockers(&mut g, &[(b, y)]);
                fund(&mut g, "2r");
                assert!(cast(&g, s).is_none());
                let source = creature(&mut g, "Large", 4, 4);
                dm.targets = vec![O(y)];
                cast_now(&mut g, s, &mut dm);
                if alt {
                    kill(&mut g, source);
                }
                resolve(&mut g, &mut dm);
                assert!(g.object_has_ability(y, &StaticAbility::first_strike()));
                damage(&mut g, true);
                assert_eq!(g.damage_on(b), 4);
                assert_eq!(g.damage_on(y), 0);
            }
            18167 => {
                for _ in 0..4 {
                    g.create_object_from_definition(&c.def, A, GY);
                }
                let y = add(&mut g, "Shivan Dragon", A, Library);
                let x = spell(&mut g, &c.def, A, vec![]);
                if alt {
                    play(&mut g, Effect::copy_spell(ChooseSpec::SpecificObject(x)));
                    assert_eq!(g.stack.len(), 2);
                }
                dm.ids = vec![y];
                resolve(&mut g, &mut dm);
                ironsmith::apply_state_based_actions(&mut g).unwrap();
                assert_eq!(g.stack.len(), usize::from(alt));
                assert_eq!(g.exile.len(), if alt { 4 } else { 5 });
                assert!(g.player(A).unwrap().graveyard.is_empty());
                assert_eq!(
                    g.current_name(g.battlefield[0]).as_deref(),
                    Some("Shivan Dragon")
                );
            }
            18170 => {
                permanent(&mut g, c);
                let p = if alt { A } else { B };
                let t = add(&mut g, "Lightning Bolt", p, Hand);
                g.player_mut(p)
                    .unwrap()
                    .mana_pool
                    .add(ironsmith::ManaSymbol::Red, 1);
                g.turn.priority_player = Some(p);
                dm.targets = vec![P(B)];
                let a = ironsmith::compute_legal_actions(&g, p)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==t))
                    .unwrap();
                act(&mut g, p, a, &mut dm).unwrap();
                assert_eq!(g.stack.len(), 2);
                resolve(&mut g, &mut dm);
                assert_eq!(g.player(A).unwrap().life, 21);
            }
            18203 => {
                permanent(&mut g, c);
                let y = creature(&mut g, "Source", 5, 5);
                library(&mut g, A, 2);
                for n in if alt { vec![3, 2] } else { vec![5] } {
                    dmg(&mut g, y, A, ChooseSpec::SpecificPlayer(B), n);
                    gather(&mut g, &mut dm, usize::from(!alt));
                }
                if !alt {
                    resolve(&mut g, &mut dm);
                }
                assert_eq!(hand(&g, A), usize::from(!alt));
            }
            18205 => {
                let x = permanent(&mut g, c);
                library(&mut g, A, 4);
                let l = add(&mut g, "Environmental Sciences", A, GY);
                if alt {
                    g.move_object_by_effect(l, Hand).unwrap();
                }
                kill(&mut g, x);
                gather(&mut g, &mut dm, usize::from(!alt));
                if !alt {
                    let mut h = g.clone();
                    resolve(&mut h, &mut dm);
                    assert_eq!(hand(&h, A), 1);
                    g.move_object_by_effect(l, Exile).unwrap();
                    resolve(&mut g, &mut dm);
                    assert_eq!(hand(&g, A), 0);
                }
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.id {
        ..=17904 => early(c),
        17922..=18037 | 18089 => mid(c),
        _ => late(c),
    }
}
