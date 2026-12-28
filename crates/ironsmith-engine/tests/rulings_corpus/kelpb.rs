//! Alphabetical card-specific cases. Preserve identity across zone changes
//! and resolve the printed abilities on the actual card under test.
use super::myriad::{act, fund};
use super::*;
use Target::{Object as O, Player as P};
use Zone::{Battlefield as F, Exile as X, Graveyard as G, Hand as H, Library as L, Stack as S};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, AttackerInfo,
    CardType::*,
    ChooseSpec, CombatState, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol,
    OptionalCostsPaid, StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, NumberContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
        ViewCardsContext,
    },
    game_loop::{
        apply_attacker_declarations_with_dm, build_target_assignments, execute_combat_damage_step,
        extract_target_requirements_from_program_with_modes as reqs,
        generate_and_queue_step_triggers, put_triggers_on_stack_with_dm,
        queue_combat_damage_triggers, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    ids::StableId,
    object::AttachmentTarget,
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
    parts: Vec<usize>,
    choices: Vec<PlayerId>,
    flying: bool,
    divided: Vec<(Target, u32)>,
}
impl DecisionMaker for D {
    fn decide_partition(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::PartitionContext,
    ) -> Vec<ObjectId> {
        self.parts.push(c.cards.len());
        vec![]
    }
    fn decide_distribute(
        &mut self,
        _: &GameState,
        _: &ironsmith::decisions::context::DistributeContext,
    ) -> Vec<(Target, u32)> {
        self.divided.clone()
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.yes && c.can_accept
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        self.x.clamp(c.min, c.max)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.targets.is_empty() {
            First.decide_targets(g, c)
        } else {
            self.targets.clone()
        }
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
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
        self.choices.push(c.player);
        if self.flying
            && let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.description.to_ascii_lowercase().contains("flying"))
        {
            return vec![o.index];
        }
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
    let act = matches!(
        c.id,
        39868 | 39869 | 39935 | 40160 | 40217..=40220 | 40250 | 40251
    );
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
fn combat(g: &mut GameState, ds: &[(ObjectId, PlayerId)]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    let mut co = CombatState::default();
    for &(i, p) in ds {
        co.attackers.push(AttackerInfo {
            creature: i,
            target: AttackTarget::Player(p),
        });
    }
    g.combat = Some(co.clone());
    let ev = execute_combat_damage_step(g, &co, false);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(g, &ev, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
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
fn sba(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    ironsmith::check_and_apply_sbas(g, &mut q).unwrap();
    stack(g, q);
}
fn aimed(g: &GameState, c: &Case, s: ObjectId, a: bool) -> Vec<Target> {
    let e = c
        .def
        .abilities
        .iter()
        .find_map(|v| match &v.kind {
            AbilityKind::Activated(t) if a => Some(&t.effects),
            AbilityKind::Triggered(t) if !a => Some(&t.effects),
            _ => None,
        })
        .unwrap();
    reqs(g, e, A, Some(s), None)[0].legal_targets.clone()
}
fn ludevic(c: &Case) {
    let mut g = game();
    let delver = c.id != 39851;
    let source = if delver {
        serde_json::json!({"route":"delver-of-secrets-insectile-aberration","faces":["Delver of Secrets","Insectile Aberration"]})
    } else {
        serde_json::json!({"route":"tavern-ruffian-tavern-smasher","faces":["Tavern Ruffian","Tavern Smasher"]})
    };
    let faces = super::subject(&source);
    for f in c.faces.iter().chain(&faces) {
        g.register_linked_face_definition(f);
    }
    g.set_daytime(true);
    let s = enter(&mut g, c);
    let x = g.create_object_from_definition(&faces[0], A, G);
    let k = key(&g, x);
    fund(&mut g, "1uubb");
    let a = acts(&g, s).remove(0);
    act(
        &mut g,
        A,
        a,
        &mut D {
            x: 1,
            prefer: Some(x),
            ..yes()
        },
    )
    .unwrap();
    assert_eq!(zone(&g, k), X);
    done(&mut g);
    assert!(
        g.current_name(s)
            .unwrap()
            .eq_ignore_ascii_case("Olag, Ludevic's Hubris")
    );
    assert_eq!(g.counter_count(s, PLUS), 1);
    assert_eq!(g.current_power(s), Some(5));
    if c.id == 39851 {
        g.set_daytime(false);
        g.apply_day_nightbound_transformations();
        assert!(
            g.current_name(s)
                .unwrap()
                .eq_ignore_ascii_case("Olag, Ludevic's Hubris")
        );
        assert_eq!(g.current_power(s), Some(5));
        return;
    }
    if c.id == 39852 {
        let i = now(&g, k);
        g.move_object_by_effect(i, G).unwrap();
    }
    assert!(g.current_has_subtype(s, Subtype::Human));
    if c.id == 39849 {
        play(&mut g, s, Effect::transform(ChooseSpec::Source));
        assert!(
            g.current_name(s)
                .unwrap()
                .eq_ignore_ascii_case("Olag, Ludevic's Hubris")
        );
        assert_eq!(g.current_power(s), Some(5));
    } else {
        step(&mut g, Step::Upkeep);
        assert_eq!(g.stack.len(), 1, "copied Delver upkeep");
    }
}
fn lunar(c: &Case) {
    let mut g = game();
    let s = enter(&mut g, c);
    match c.id {
        39859 => {
            let x = make(&mut g, A, F, Creature);
            let y = make(&mut g, B, F, Creature);
            let z = make(&mut g, B, F, Creature);
            let a = acts(&g, s).into_iter().last().unwrap();
            let mut h = g.clone();
            let mut bad = D {
                targets: vec![O(x), O(y), O(z)],
                divided: vec![(O(x), 1), (O(y), 1), (O(z), 0)],
                ..yes()
            };
            let illegal = act(&mut h, A, a.clone(), &mut bad);
            assert!(illegal.is_err() || h.stack.last().is_none_or(|e| e.targets.len() < 3));
            let mut dm = D {
                targets: vec![O(y), O(z)],
                divided: vec![(O(y), 1), (O(z), 1)],
                ..yes()
            };
            act(&mut g, A, a, &mut dm).unwrap();
            assert_eq!(g.stack[0].target_distributions[0].allocations, dm.divided);
            done(&mut g);
            assert_eq!((g.damage_on(y), g.damage_on(z)), (1, 1));
        }
        39868 | 39869 => {
            for counter in [false, true] {
                let mut h = g.clone();
                let t = make(&mut h, A, F, Creature);
                let j = h.create_object_from_definition(&fixture("Shock", "shock"), B, S);
                let k = key(&h, j);
                h.push_to_stack(StackEntry::new(j, B).with_targets(vec![O(t)]));
                if counter {
                    program(&mut h, c, s, vec![O(j)]);
                } else {
                    h.move_object_by_effect(t, X).unwrap();
                }
                done(&mut h);
                assert_eq!(zone(&h, k), G);
                queued(&mut h);
                assert_eq!(h.stack.len(), usize::from(counter));
                if counter {
                    done(&mut h);
                    assert_eq!(h.battlefield.len(), 3);
                }
            }
        }
        39888 => {
            let walker =
                g.create_object_from_definition(&body(vec![Planeswalker]).loyalty(4).build(), A, F);
            let x = make(&mut g, B, F, Creature);
            g.remove_summoning_sickness(x);
            g.turn.active_player = B;
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            for direct in [false, true] {
                let mut h = g.clone();
                let mut q = TriggerQueue::new();
                let mut co = CombatState::default();
                let t = if direct {
                    AttackTarget::Player(A)
                } else {
                    AttackTarget::Planeswalker(walker)
                };
                apply_attacker_declarations_with_dm(
                    &mut h,
                    &mut co,
                    &mut q,
                    &[AttackerDeclaration {
                        creature: x,
                        target: t,
                    }],
                    &mut First,
                )
                .unwrap();
                assert_eq!(
                    q.entries.iter().filter(|e| e.source == s).count(),
                    usize::from(direct)
                );
            }
        }
        39923 => {
            let mut g = three();
            let i = g.create_object_from_definition(&c.def, A, H);
            let x = make(&mut g, B, F, Creature);
            let y = make(&mut g, C, F, Creature);
            move_to(&mut g, i, F);
            let q = drain(&mut g);
            for n in 0..=2 {
                let mut h = g.clone();
                let mut r = q.clone();
                let ts = vec![O(x), O(y)][..n].to_vec();
                let mut dm = D {
                    targets: ts.clone(),
                    ..yes()
                };
                if n == 0 {
                    struct NoneChosen;
                    impl DecisionMaker for NoneChosen {
                        fn decide_targets(
                            &mut self,
                            _: &GameState,
                            _: &TargetsContext,
                        ) -> Vec<Target> {
                            vec![]
                        }
                    }
                    put_triggers_on_stack_with_dm(&mut h, &mut r, &mut NoneChosen).unwrap();
                } else {
                    put_triggers_on_stack_with_dm(&mut h, &mut r, &mut dm).unwrap();
                }
                assert_eq!(h.stack[0].targets, ts, "target per opponent");
                done(&mut h);
                assert_eq!(h.exile.len(), n, "exile each announced target");
            }
        }
        39935 => {
            g.add_counters(s, PLUS, 2).unwrap();
            let a = acts(&g, s).remove(0);
            act(&mut g, A, a, &mut First).unwrap();
            assert!(!g.object_has_ability(s, &StaticAbility::flying()));
            resolve(
                &mut g,
                &mut D {
                    flying: true,
                    ..yes()
                },
            );
            assert!(g.object_has_ability(s, &StaticAbility::flying()));
        }
        39940 | 39995 => {
            if c.id == 39995 {
                g.create_object_from_definition(&body(vec![Creature, Artifact]).build(), A, L);
            }
            g.players[1].mana_pool.add(ManaSymbol::Colorless, 1);
            let cast = cast_as(
                &mut g,
                B,
                &body(vec![Instant])
                    .with_spell_effect(vec![Effect::gain_life(1)])
                    .build(),
                &mut yes(),
            );
            let id = key(&g, cast);
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g, &mut D::default());
            if c.id == 39940 {
                assert!(!g.battlefield.contains(&s));
                assert_eq!(zone(&g, id), G);
            } else {
                assert_eq!(g.battlefield.len(), 2);
                assert!(g.players[0].library.is_empty());
            }
        }
        39951 => {
            stock(&mut g, A, L, 3);
            fund(&mut g, "1");
            cast_as(
                &mut g,
                A,
                &body(vec![Instant])
                    .with_spell_effect(vec![Effect::gain_life(1)])
                    .build(),
                &mut yes(),
            );
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.players[0].mana_pool.total(), 0);
            fund(&mut g, "1");
            done(&mut g);
            assert_eq!(g.players[0].hand.len(), 1);
            assert_eq!(g.players[0].mana_pool.total(), 0);
        }
        39974 | 39991 | 39992 => {
            g.players[1].life = 9;
            let (events, _) = ironsmith::triggers::check_state_triggers(&g, &[]);
            if c.id == 39974 {
                assert!(g.chosen_color(s).is_none());
                assert!(events.iter().all(|e| e.source != s));
                assert!(g.battlefield.contains(&s));
            } else {
                let mut q = TriggerQueue::new();
                for e in events {
                    q.add(e);
                }
                stack(&mut g, q);
                done(&mut g);
                g.players[1].life = 20;
                g.refresh_continuous_state().unwrap();
                assert!(g.current_has_card_type(s, Creature));
                assert!(!g.current_has_card_type(s, Enchantment));
            }
        }
        39985 => {
            let y = make(&mut g, B, F, Creature);
            let land = make(&mut g, A, L, Land);
            let id = key(&g, land);
            play(&mut g, s, Effect::explore(ChooseSpec::SpecificObject(s)));
            assert_eq!(zone(&g, id), H);
            assert!(g.stack.is_empty());
            queued(&mut g);
            assert_eq!(g.stack[0].targets, vec![O(y)]);
        }
        39986 => {
            for life in [-2, 0] {
                let mut h = g.clone();
                h.create_object_from_definition(&fixture("Platinum Angel", "platinum-angel"), A, F);
                h.players[0].life = life;
                h.refresh_continuous_state().unwrap();
                let a = acts(&h, s).remove(0);
                act(&mut h, A, a, &mut First).unwrap();
                done(&mut h);
                assert_eq!(h.players[0].life, life);
                assert_eq!(h.current_power(s), Some(4));
            }
        }
        _ => unreachable!(),
    }
}

fn spells(c: &Case) {
    let mut g = game();
    match c.id {
        39893 => {
            let t = make(&mut g, A, F, Creature);
            fund(&mut g, "1g");
            cast_as(
                &mut g,
                A,
                &c.def,
                &mut D {
                    targets: vec![O(t)],
                    ..yes()
                },
            );
            assert_eq!(g.stack.len(), 2);
            let mut h = g.clone();
            done(&mut h);
            assert_eq!(h.stack.len(), 1);
            let src = g.new_object_id();
            play(&mut g, src, Effect::gain_life(1));
            done(&mut g);
            assert_eq!(g.stack.len(), 2);
        }
        39972 => {
            g.next_turn();
            g.turn.phase = Phase::FirstMain;
            g.turn.step = None;
            g.turn.priority_player = Some(A);
            fund(&mut g, "2gg");
            let i = g.create_object_from_definition(&c.def, A, H);
            assert!(casts(&g, i).is_empty());
            g.players[1].mana_pool.add(ManaSymbol::Colorless, 1);
            cast_as(
                &mut g,
                B,
                &body(vec![Creature, Artifact]).build(),
                &mut yes(),
            );
            g.turn.priority_player = Some(A);
            assert!(!casts(&g, i).is_empty());
        }
        40007 => {
            for t in [Instant, Sorcery, Artifact, Creature] {
                let d = body(vec![t]).mana_cost(ManaCost::from_generic(9)).build();
                assert_eq!(
                    g.validate_companion_definition(&c.def, &[d], 1).is_ok(),
                    matches!(t, Instant | Sorcery)
                );
            }
        }
        40026 => {
            let x = make(&mut g, B, F, Creature);
            let y = make(&mut g, B, F, Creature);
            fund(&mut g, "3rruu");
            let mut dm = D {
                targets: vec![O(x), O(y)],
                divided: vec![(O(x), 2), (O(y), 3)],
                ..yes()
            };
            let spell = cast_as(
                &mut g,
                A,
                &fixture("Mythos of Vadrok", "mythos-of-vadrok"),
                &mut dm,
            );
            let expected = g.stack[0].target_distributions[0].allocations.clone();
            assert_eq!(expected, dm.divided);
            cast_as(&mut g, A, &c.def, &mut yes());
            done(&mut g);
            let mut q = drain(&mut g);
            put_triggers_on_stack_with_dm(
                &mut g,
                &mut q,
                &mut D {
                    targets: vec![O(spell)],
                    ..yes()
                },
            )
            .unwrap();
            resolve(&mut g, &mut D::default());
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack[1].target_distributions[0].allocations, expected);
        }
        40055 => {
            stock(&mut g, A, L, 5);
            enter(&mut g, c);
            step(&mut g, Step::End);
            for _ in 0..2 {
                let t = g.create_object_from_definition(
                    &body(vec![Creature])
                        .subtypes(vec![Subtype::Assassin])
                        .build(),
                    A,
                    F,
                );
                g.tap(t);
            }
            let mut dm = yes();
            resolve(&mut g, &mut dm);
            assert_eq!(dm.parts, vec![2]);
        }
        40070 => {
            let x = enter(&mut g, c);
            g.create_object_from_definition(&fixture("Furnace of Rath", "furnace-of-rath"), B, F);
            let other = make(&mut g, B, F, Creature);
            g.refresh_continuous_state().unwrap();
            g.push_to_stack(StackEntry::ability(
                other,
                B,
                vec![Effect::deal_damage(2, ChooseSpec::SpecificObject(x))],
            ));
            let mut dm = yes();
            resolve(&mut g, &mut dm);
            assert!(dm.choices.contains(&A) && !dm.choices.contains(&B));
            assert!([2, 3].contains(&g.damage_on(x)));
        }
        40072 => {
            let mut g = three();
            let s = enter(&mut g, c);
            let t = g.create_object_from_definition(
                &fixture("Curse of Opulence", "curse-of-opulence"),
                A,
                F,
            );
            let k = key(&g, t);
            assert!(g.attach_object_to_target(t, AttachmentTarget::Player(B)));
            g.leave_game(B).unwrap();
            sba(&mut g);
            queued(&mut g);
            assert_eq!(zone(&g, k), G);
            assert!(g.stack.iter().any(|e| e.object_id == s));
        }
        40084 => {
            fund(&mut g, "2");
            let d = body(vec![Instant])
                .with_spell_effect(vec![Effect::gain_life(1)])
                .build();
            for _ in 0..2 {
                cast_as(&mut g, A, &d, &mut yes());
                done(&mut g);
            }
            let x = enter(&mut g, c);
            assert!(g.object_has_ability(x, &StaticAbility::double_strike()));
        }
        40105 => {
            let a = make(&mut g, A, G, Creature);
            let b = make(&mut g, A, G, Creature);
            spell(&mut g, c, vec![O(a), O(b)]);
            done(&mut g);
            assert_eq!(g.players[0].hand.len(), 1);
            assert_eq!(g.players[0].graveyard.len(), 2);
        }
        _ => unreachable!(),
    }
}
fn madame(c: &Case) {
    let mut g = game();
    match c.id {
        40123 => {
            let i = enter(&mut g, c);
            let other = enter(&mut g, c);
            let k = g.create_object_from_definition(
                &body(vec![Artifact, Kindred])
                    .subtypes(vec![Subtype::Goblin])
                    .build(),
                A,
                F,
            );
            let targets = aimed(&g, c, i, true);
            assert!(!targets.contains(&O(i)));
            assert!(targets.contains(&O(other)) && targets.contains(&O(k)));
        }
        40128 => {
            enter(&mut g, c);
            let x = make(&mut g, A, H, Creature);
            let t = move_to(&mut g, x, F);
            queued(&mut g);
            g.add_counters(t, PLUS, 2).unwrap();
            let mut h = g.clone();
            h.move_object_by_effect(t, X).unwrap();
            done(&mut h);
            assert_eq!(h.players[0].life, 16);
            done(&mut g);
            assert_eq!(g.players[0].life, 16);
            assert_eq!(g.counter_count(t, PLUS), 6);
        }
        40130 => {
            let s = enter(&mut g, c);
            let x = g.create_object_from_definition(
                &body(vec![Creature])
                    .power_toughness(PowerToughness::fixed(10, 1))
                    .build(),
                B,
                F,
            );
            let mut co = CombatState::default();
            co.attackers.push(AttackerInfo {
                creature: s,
                target: AttackTarget::Player(B),
            });
            co.blockers.insert(s, vec![x]);
            co.block_declaration_complete = true;
            co.remember_blocked_attackers();
            g.combat = Some(co.clone());
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::CombatDamage);
            let mut q = TriggerQueue::new();
            let hits = execute_combat_damage_step(&mut g, &co, false);
            queue_combat_damage_triggers(&mut g, &hits, &mut q);
            ironsmith::check_and_apply_sbas(&mut g, &mut q).unwrap();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            stack(&mut g, q);
            assert!(g.battlefield.is_empty());
            done(&mut g);
            for sub in [Subtype::Clue, Subtype::Food] {
                assert!(g.battlefield.iter().any(|&i| g.current_has_subtype(i, sub)));
            }
        }
        40138 => {
            enter(&mut g, c);
            fund(&mut g, "1");
            let sorcery = make(&mut g, A, L, Sorcery);
            assert!(!casts(&g, sorcery).is_empty());
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            assert!(casts(&g, sorcery).is_empty());
            let instant = make(&mut g, A, L, Instant);
            assert!(!casts(&g, instant).is_empty());
        }
        40141 => {
            let a = make(&mut g, A, L, Artifact);
            let id = key(&g, a);
            stock(&mut g, A, L, 3);
            spell(&mut g, c, vec![]);
            done(&mut g);
            assert_eq!(g.players[0].life, 16);
            assert_eq!(zone(&g, id), F);
            assert_eq!(g.players[0].library.len(), 3);
            assert!(g.stack.is_empty());
        }
        40153 => {
            let s = enter(&mut g, c);
            assert!(g.attach_object_to_target(s, AttachmentTarget::Player(B)));
            g.players[1].mana_pool.add(ManaSymbol::Colorless, 1);
            cast_as(
                &mut g,
                B,
                &body(vec![Instant])
                    .with_spell_effect(vec![Effect::gain_life(1)])
                    .build(),
                &mut yes(),
            );
            g.force_next_die_roll(3);
            done(&mut g);
            assert_eq!(g.players[1].life, 17);
            assert_eq!(
                g.object(s).unwrap().attached_to,
                Some(AttachmentTarget::Player(B))
            );
        }
        40160 => {
            let s = enter(&mut g, c);
            g.turn.active_player = B;
            g.turn.phase = Phase::FirstMain;
            let x = make(&mut g, B, F, Creature);
            let k = key(&g, x);
            g.tap(x);
            program(&mut g, c, s, vec![]);
            done(&mut g);
            step(&mut g, Step::End);
            done(&mut g);
            assert_eq!(zone(&g, k), G);
        }
        40162 | 40163 | 40165 => {
            let s = enter(&mut g, c);
            let d = if c.id == 40163 {
                fixture("Endless One", "endless-one")
            } else {
                body(vec![Sorcery])
                    .mana_cost(ManaCost::from_generic(5))
                    .with_spell_effect(vec![Effect::gain_life(5)])
                    .build()
            };
            let i = g.create_object_from_definition(&d, A, H);
            let id = key(&g, i);
            let q = combat(&mut g, &[(s, B)]);
            stack(&mut g, q);
            done(&mut g);
            assert_eq!(zone(&g, id), S);
            assert_eq!(g.turn.step, Some(Step::CombatDamage));
            let t = now(&g, id);
            if c.id == 40163 {
                assert_eq!(g.stack[0].x_value.unwrap_or(0), 0);
                done(&mut g);
                assert_eq!(g.current_power(now(&g, id)), Some(0));
            } else if c.id == 40162 {
                play(&mut g, s, Effect::counter(ChooseSpec::SpecificObject(t)));
                assert_eq!(zone(&g, id), G);
            } else {
                done(&mut g);
                assert_eq!(g.players[0].life, 25);
            }
        }
        _ => unreachable!(),
    }
}

fn magar(c: &Case) {
    let mut g = game();
    let s = enter(&mut g, c);
    let i = g.create_object_from_definition(&fixture("Shock", "shock"), A, G);
    let id = key(&g, i);
    program(&mut g, c, s, vec![O(i)]);
    done(&mut g);
    let t = now(&g, id);
    assert!(g.battlefield.contains(&t) && g.is_face_down(t));
    assert_eq!(
        (g.current_power(t), g.current_toughness(t)),
        (Some(3), Some(3))
    );
    match c.id {
        40217 => {
            play(
                &mut g,
                s,
                Effect::create_token_copy(ChooseSpec::SpecificObject(t)),
            );
            let copy = *g.battlefield.iter().find(|&&x| x != s && x != t).unwrap();
            assert!(!g.is_face_down(copy));
            assert_eq!(g.current_power(copy), Some(3));
            assert_eq!(g.current_abilities(copy).unwrap().len(), 2);
            let q = combat(&mut g, &[(copy, B)]);
            stack(&mut g, q);
            done(&mut g);
            assert!(g.stack.is_empty());
        }
        40218 => {
            let mut h = g.clone();
            h.reveal_face_down_objects_at_game_end();
            assert!(h.public_card_reveals().any(|r| r.stable_id == id));
            move_to(&mut g, t, G);
            assert!(g.public_card_reveals().any(|r| r.stable_id == id));
        }
        40219 => {
            let j = g.create_object_from_definition(&fixture("Cloudshift", "cloudshift"), A, S);
            g.push_to_stack(StackEntry::new(j, A).with_targets(vec![O(t)]));
            done(&mut g);
            assert_eq!(zone(&g, id), X);
        }
        40220 => {
            assert!(g.current_colors(t).unwrap().is_empty());
            assert!(g.current_subtypes(t).unwrap().is_empty());
            assert!(g.object(t).unwrap().mana_cost.is_none());
            assert_eq!(
                ironsmith::UnifiedObjectSnapshot::from_object(g.object(t).unwrap(), &g)
                    .mana_value(),
                0
            );
            assert_eq!(g.current_abilities(t).unwrap().len(), 2);
            let n = g.current_name(t).unwrap_or_default();
            assert!(n.is_empty() || n == ironsmith::object::FACE_DOWN_DISPLAY_NAME);
        }
        _ => unreachable!(),
    }
}
fn mage(c: &Case) {
    let mut g = game();
    match c.id {
        40225 => {
            let s = enter(&mut g, c);
            let x = g.create_object_from_definition(
                &body(vec![Creature]).subtypes(vec![Subtype::Dwarf]).build(),
                A,
                F,
            );
            assert!(acts(&g, s).is_empty());
            assert!(acts(&g, x).is_empty());
            assert!(!g.is_tapped(x));
            attack(&mut g, x, A, B);
            if g.stack.is_empty() {
                queued(&mut g);
            }
            assert_eq!(g.stack.len(), 1);
            done(&mut g);
            assert!(
                g.battlefield
                    .iter()
                    .any(|&i| g.current_has_subtype(i, Subtype::Treasure))
            );
        }
        40244 => {
            let s = enter(&mut g, c);
            let x = make(&mut g, B, F, Creature);
            attack(&mut g, s, A, B);
            done(&mut g);
            assert_eq!(g.turn.step, Some(Step::DeclareAttackers));
            assert_eq!(g.damage_on(x), 7);
            sba(&mut g);
            assert!(!g.battlefield.contains(&x));
        }
        40250 | 40251 => {
            let s = enter(&mut g, c);
            let i =
                g.create_object_from_definition(&fixture("Heritage Druid", "heritage-druid"), A, F);
            assert!(!aimed(&g, c, s, true).contains(&O(i)));
            let aura = g.create_object_from_definition(
                &fixture("Hypervolt Grasp", "hypervolt-grasp"),
                A,
                F,
            );
            assert!(g.attach_object_to_target(aura, AttachmentTarget::Object(i)));
            g.refresh_continuous_state().unwrap();
            assert!(aimed(&g, c, s, true).contains(&O(i)));
            g.tap(i);
            program(&mut g, c, s, vec![O(i)]);
            done(&mut g);
            assert!(!g.is_tapped(i));
        }
        40264 => {
            for life in [3, 19] {
                let mut g = game();
                let s = enter(&mut g, c);
                g.players[1].life = life;
                program(&mut g, c, s, vec![P(B)]);
                resolve(&mut g, &mut D::default());
                assert_eq!(g.players[1].life, 10);
            }
        }
        40272 => {
            let s = g.create_object_from_definition(&c.def, A, S);
            let mut paid = OptionalCostsPaid::from_costs(&c.def.optional_costs);
            paid.pay_times(0, 1);
            g.object_mut(s).unwrap().optional_costs_paid = paid.clone();
            let r = reqs(&g, c.def.spell_effect.as_ref().unwrap(), A, Some(s), None);
            let repeated = build_target_assignments(&r, &[P(B), P(B)], 0);
            let ts = vec![P(A), P(B)];
            let mut e = StackEntry::new(s, A)
                .with_optional_costs_paid(paid)
                .with_targets(ts.clone());
            e.target_assignments = build_target_assignments(&r, &ts, 0).unwrap();
            g.push_to_stack(e);
            done(&mut g);
            assert_eq!((g.players[0].life, g.players[1].life), (17, 17));
            assert!(
                repeated.is_err(),
                "Magma Burst allowed the same player twice"
            );
        }
        40328 => {
            let x = g.create_object_from_definition(&fixture("Bonesplitter", "bonesplitter"), A, G);
            let k = key(&g, x);
            let s = enter(&mut g, c);
            change(
                &mut g,
                s,
                Modification::AddAbility(StaticAbility::protection(
                    ironsmith::ability::ProtectionFrom::CardType(Artifact),
                )),
            );
            assert!(aimed(&g, c, s, false).contains(&O(x)));
            let (n, p) = c
                .def
                .abilities
                .iter()
                .enumerate()
                .find_map(|(j, a)| match &a.kind {
                    AbilityKind::Triggered(v) => Some((j, v.effects.clone())),
                    _ => None,
                })
                .unwrap();
            g.push_to_stack(
                StackEntry::ability(s, A, p)
                    .with_ability_index(n)
                    .with_targets(vec![O(x)]),
            );
            done(&mut g);
            assert_eq!(zone(&g, k), F);
            assert_eq!(g.object(now(&g, k)).unwrap().attached_to, None);
        }
        40342 => {
            for reverse in [false, true] {
                let mut h = game();
                let i = enter(&mut h, c);
                h.add_counters(i, CounterType::Eon, 1).unwrap();
                let entries: Vec<_> = c
                    .def
                    .abilities
                    .iter()
                    .enumerate()
                    .filter_map(|(n, a)| match &a.kind {
                        AbilityKind::Activated(t) => {
                            Some(StackEntry::ability(i, A, t.effects.clone()).with_ability_index(n))
                        }
                        _ => None,
                    })
                    .collect();
                let n = entries.len();
                for j in if reverse {
                    [n - 1, n - 2]
                } else {
                    [n - 2, n - 1]
                } {
                    h.push_to_stack(entries[j].clone());
                    done(&mut h);
                }
                h.next_turn();
                assert_eq!(h.turn.active_player, B);
                h.next_turn();
                assert_eq!(h.turn.active_player, A);
            }
        }
        40362 | 40363 => {
            let s = enter(&mut g, c);
            let a = g.create_object_from_definition(&body(vec![Creature]).hexproof().build(), B, F);
            let b = g.create_object_from_definition(
                &body(vec![Creature]).indestructible().build(),
                B,
                F,
            );
            g.turn.active_player = B;
            g.turn.priority_player = Some(B);
            step(&mut g, Step::Upkeep);
            assert_eq!(g.stack[0].controller, A);
            assert_eq!(g.stack[0].object_id, s);
            assert_eq!(g.stack[0].targets, vec![O(b)]);
            done(&mut g);
            assert!(g.battlefield.contains(&a) && g.battlefield.contains(&b));
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.id {
        39849..=39853 => ludevic(c),
        39893 | 39972 | 40007..=40105 => spells(c),
        39859..=39995 => lunar(c),
        40123..=40165 => madame(c),
        40217..=40220 => magar(c),
        40225..=40363 => mage(c),
        _ => unreachable!(),
    }
}
