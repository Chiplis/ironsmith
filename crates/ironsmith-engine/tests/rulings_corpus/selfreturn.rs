//! Graveyard location, timing, costs and changed object identities.
use super::myriad::{act, fund};
use super::*;
use Zone::{Battlefield as F, Exile as X, Graveyard as G, Hand as H};
use ironsmith::{
    Ability, AbilityKind, AttackTarget, AttackerDeclaration, ChooseSpec, ColorSet, CombatState,
    DecisionMaker, Effect, EffectContext, EffectExecutor, LegalAction, ObjectFilter, ObjectKind,
    StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, NumberContext, SelectObjectsContext, TargetsContext},
    effects::DestroyEffect,
    game_loop::{
        check_and_apply_sbas, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    ids::StableId,
};
use ironsmith::{
    ManaCost, ManaSymbol,
    grant_registry::{GrantSource, PlayFromConstraints},
    object::AttachmentTarget::Object,
};
fn pop(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn finish(g: &mut GameState) {
    for _ in 0..g.stack.len() {
        pop(g)
    }
}
fn drain(g: &mut GameState) -> usize {
    let mut q = TriggerQueue::new();
    check_and_apply_sbas(g, &mut q).unwrap();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    let n = q.entries.len();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    n
}
fn end(g: &mut GameState) {
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::End);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn fixture(route: &str, name: &str) -> CardDefinition {
    subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn body() -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .color_indicator(ColorSet::WHITE)
        .power_toughness(PowerToughness::fixed(3, 5))
}
fn put(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(d, p, F)
}
fn key(g: &GameState, x: ObjectId) -> StableId {
    g.object(x).unwrap().stable_id
}
fn at(g: &GameState, k: StableId, z: Zone) -> ObjectId {
    let id = g.find_object_by_stable_id(k).unwrap();
    assert_eq!(g.object(id).unwrap().zone, z);
    id
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn destroy(g: &mut GameState, x: ObjectId) {
    DestroyEffect::with_spec(ChooseSpec::SpecificObject(x))
        .execute(g, &mut EffectContext::new_default(x, A))
        .unwrap();
}
fn declare(g: &mut GameState, ds: &[(ObjectId, AttackTarget)]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    let ds = ds
        .iter()
        .map(|(id, target)| {
            g.remove_summoning_sickness(*id);
            AttackerDeclaration {
                creature: *id,
                target: target.clone(),
            }
        })
        .collect::<Vec<_>>();
    g.refresh_continuous_state().unwrap();
    ironsmith::game_loop::apply_attacker_declarations_with_dm(
        g,
        &mut combat,
        &mut q,
        &ds,
        &mut First,
    )
    .unwrap();
    g.combat = Some(combat);
    q
}
fn three() -> GameState {
    let mut g = GameState::new(vec!["Alice".into(), "Bob".into(), "Carol".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn execute(g: &mut GameState, p: PlayerId, e: Effect) {
    let s = g.new_object_id();
    g.push_to_stack(StackEntry::ability(s, p, vec![e]));
    pop(g);
}
fn batch(g: &mut GameState) {
    execute(g, A, Effect::destroy_all(ObjectFilter::creature()));
}
fn spell(g: &mut GameState, d: &CardDefinition, ts: Vec<Target>) -> StableId {
    let id = g.create_object_from_definition(d, A, Zone::Stack);
    let k = key(g, id);
    g.push_to_stack(StackEntry::new(id, A).with_targets(ts));
    pop(g);
    k
}
fn start(g: &mut GameState) {
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn program(g: &mut GameState, c: &Case, s: ObjectId, x: ObjectId) {
    let p = c
        .def
        .abilities
        .iter()
        .find_map(|a| match &a.kind {
            AbilityKind::Activated(t) => Some(t.effects.clone()),
            _ => None,
        })
        .unwrap();
    g.push_to_stack(StackEntry::ability(s, A, p).with_targets(vec![Target::Object(x)]));
    pop(g);
}
fn tokens(g: &GameState, sub: Subtype) -> usize {
    g.battlefield
        .iter()
        .filter(|&&i| {
            g.object(i).unwrap().kind == ObjectKind::Token && g.current_has_subtype(i, sub)
        })
        .count()
}
fn permit(g: &mut GameState, x: ObjectId) {
    let src = g.new_object_id();
    let z = g.object(x).unwrap().zone;
    g.effect_store.grant_registry.grant_play_from_to_card(
        x,
        z,
        A,
        PlayFromConstraints::default(),
        GrantSource::Effect {
            source_id: src,
            expires_end_of_turn: g.turn.turn_number,
        },
    );
}
fn offer(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
}
fn cast(g: &mut GameState, x: ObjectId) -> ObjectId {
    let k = key(g, x);
    let a = offer(g, x).expect("permitted and payable spell");
    act(g, A, a, &mut First).unwrap();
    let s = at(g, k, Zone::Stack);
    assert!(g.stack.iter().any(|e| e.object_id == s && !e.is_ability));
    s
}
fn mana(g: &mut GameState, d: &CardDefinition) {
    for p in d.card.mana_cost.as_ref().unwrap().pips() {
        let pool = &mut g.player_mut(A).unwrap().mana_pool;
        match p[0] {
            ManaSymbol::Generic(n) => pool.add(ManaSymbol::Colorless, n as u32),
            ManaSymbol::X => {}
            s => pool.add(s, 1),
        }
    }
}
#[derive(Default)]
struct Pick {
    no: bool,
    x: u32,
    object: Option<ObjectId>,
    target: Option<ObjectId>,
    seen: Vec<Target>,
}
impl DecisionMaker for Pick {
    fn decide_options(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectOptionsContext,
    ) -> Vec<usize> {
        if let Some(id) = self.object
            && let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.object_id == Some(id))
        {
            return vec![o.index];
        }
        First.decide_options(g, c)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.no && c.can_accept
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        self.x.clamp(c.min, c.max)
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if let Some(x) = self.object {
            if c.candidates.iter().any(|o| o.id == x && o.legal) {
                return vec![x];
            }
        }
        First.decide_objects(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        self.seen = c.requirements[0].legal_targets.clone();
        if let Some(x) = self.target {
            assert!(self.seen.contains(&Target::Object(x)));
            return vec![Target::Object(x)];
        }
        First.decide_targets(g, c)
    }
}
fn choose(g: &mut GameState, no: bool) {
    resolve_stack_entry_with(
        g,
        &mut Pick {
            no,
            ..Default::default()
        },
    )
    .unwrap()
    .expect_complete();
}
fn add(g: &mut GameState, d: &CardDefinition, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, A, z)
}
fn grave(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    add(g, d, G)
}
fn options(g: &GameState, x: ObjectId) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
        .collect()
}
fn activate(g: &mut GameState, x: ObjectId) {
    let a = options(g, x)
        .into_iter()
        .next()
        .expect("activation available");
    act(g, A, a, &mut Pick::default()).unwrap();
    assert_eq!(g.stack.last().unwrap().object_id, x);
}
fn upkeep(c: &Case) {
    for good in [false, true] {
        let mut g = game();
        let d = body().build();
        let forest = fixture("forest", "Forest");
        if matches!(c.id, 3805 | 44941 | 44943) && !good {
            grave(&mut g, &d);
        }
        let x = grave(&mut g, &c.def);
        let k = key(&g, x);
        match c.id {
            3805 | 44941 | 44943 => {
                for _ in 0..if good { 3 } else { 2 } {
                    grave(&mut g, &d);
                }
                grave(&mut g, &forest);
                start(&mut g);
                if c.id == 3805 {
                    fund(&mut g, "b");
                    assert_eq!(options(&g, x).len(), usize::from(good));
                    if good {
                        activate(&mut g, x);
                    }
                }
                assert_eq!(g.stack.len(), usize::from(good));
                if good {
                    assert!(g.stack[0].is_ability);
                    pop(&mut g);
                }
                at(&g, k, if good { F } else { G });
            }
            15865 | 37631 => {
                if !good {
                    grave(&mut g, &forest);
                }
                grave(&mut g, &d);
                grave(&mut g, &forest);
                if c.id == 15865 {
                    start(&mut g);
                    fund(&mut g, "1");
                } else {
                    end(&mut g);
                }
                assert_eq!(g.stack.len(), usize::from(good));
                if good {
                    pop(&mut g);
                }
                at(&g, k, if good { H } else { G });
            }
            32186 | 32187 => {
                let y = grave(&mut g, &c.def);
                let z = grave(&mut g, &body().color_indicator(ColorSet::BLACK).build());
                start(&mut g);
                assert_eq!(g.stack.len(), 2);
                let source = g.stack.last().unwrap().object_id;
                let other = if source == x { y } else { x };
                let ok = key(&g, other);
                resolve_stack_entry_with(
                    &mut g,
                    &mut Pick {
                        object: Some(if good { z } else { other }),
                        ..Default::default()
                    },
                )
                .unwrap()
                .expect_complete();
                pop(&mut g);
                assert_eq!(g.battlefield.len(), 1);
                at(&g, ok, if good { G } else { X });
            }
            44948 | 44950 => {
                if !good && c.id == 44950 {
                    grave(&mut g, &c.def);
                }
                start(&mut g);
                if !good && c.id == 44948 {
                    assert_eq!(g.stack.len(), 1);
                    grave(&mut g, &d);
                }
                if !good && c.id == 44950 {
                    assert!(g.stack.is_empty());
                }
                finish(&mut g);
                at(&g, k, if good { F } else { G });
            }
            _ => unreachable!(),
        }
    }
}
fn unearth(c: &Case) {
    let mut g = game();
    let d = match c.id {
        9092 | 41969 | 57333 => fixture("fatestitcher", "Fatestitcher"),
        11560 | 39447 => c.def.clone(),
        _ => body()
            .card_types(vec![CardType::Artifact, CardType::Creature])
            .build(),
    };
    let x = grave(&mut g, &d);
    let k = key(&g, x);
    let s = if matches!(c.id, 11560 | 39447) {
        None
    } else {
        Some(put(&mut g, &c.def, A))
    };
    if c.id == 26476 {
        let src = s.unwrap();
        let p = c
            .def
            .abilities
            .iter()
            .find_map(|a| match &a.kind {
                AbilityKind::Triggered(t) => Some(t.effects.clone()),
                _ => None,
            })
            .unwrap();
        g.push_to_stack(StackEntry::ability(src, A, p));
        let late = grave(&mut g, &d);
        pop(&mut g);
        let later = grave(&mut g, &d);
        fund(&mut g, "3");
        assert_eq!(options(&g, late).len(), 1);
        assert!(options(&g, later).is_empty());
    } else {
        fund(
            &mut g,
            match c.id {
                11560 => "8",
                39447 => "5bbb",
                42822 => "1br",
                57330 => "2b",
                57333 => "2bu",
                _ => "u",
            },
        );
    }
    assert_eq!(options(&g, x).len(), if c.id == 57333 { 2 } else { 1 });
    let mut h = g.clone();
    h.turn.phase = Phase::Combat;
    h.turn.step = Some(Step::BeginCombat);
    assert!(options(&h, x).is_empty());
    activate(&mut g, x);
    assert_eq!(g.stack.len(), 1);
    assert!(g.stack[0].is_ability);
    pop(&mut g);
    let y = at(&g, k, F);
    assert!(g.object_has_ability(y, &StaticAbility::haste()));
    let n = drain(&mut g);
    match c.id {
        11560 => {
            assert_eq!(n, 0);
            put(&mut g, &body().build(), B);
            let q = declare(&mut g, &[(y, AttackTarget::Player(B))]);
            assert_eq!(q.entries.iter().filter(|e| e.source == y).count(), 1);
        }
        39447 => {
            assert_eq!(n, 1);
            finish(&mut g);
            at(&g, k, X);
        }
        41969 => {
            program(&mut g, c, s.unwrap(), y);
            at(&g, k, H);
        }
        _ => {
            assert_eq!(n, 0);
            end(&mut g);
            finish(&mut g);
            at(&g, k, X);
        }
    }
}
fn activated(c: &Case) {
    let mut g = game();
    match c.id {
        7862 => {
            let x = grave(&mut g, &c.def);
            let k = key(&g, x);
            for _ in 0..4 {
                add(&mut g, &body().build(), Zone::Library);
            }
            fund(&mut g, "2g");
            activate(&mut g, x);
            let mut h = g.clone();
            h.move_object_by_effect(x, X).unwrap();
            pop(&mut h);
            at(&h, k, X);
            pop(&mut g);
            assert_eq!(at(&g, k, Zone::Library), g.player(A).unwrap().library[2]);
        }
        21724 | 21726 | 21727 => {
            let x = grave(&mut g, &c.def);
            let k = key(&g, x);
            let n = if c.id == 21727 { 2 } else { 0 };
            if n == 2 {
                add(
                    &mut g,
                    &fixture("curse-of-opulence", "Curse of Opulence"),
                    H,
                );
            }
            fund(&mut g, if n == 2 { "2ww" } else { "ww" });
            let a = options(&g, x).remove(0);
            act(
                &mut g,
                A,
                a,
                &mut Pick {
                    x: n,
                    ..Default::default()
                },
            )
            .unwrap();
            pop(&mut g);
            at(&g, k, X);
            assert_eq!(g.player(A).unwrap().hand.len(), usize::from(n == 2));
        }
        28434 => {
            let x = put(&mut g, &c.def, A);
            let k = key(&g, x);
            let y = add(&mut g, &body().build(), Zone::Library);
            let yk = key(&g, y);
            fund(&mut g, "1");
            activate(&mut g, x);
            at(&g, k, G);
            pop(&mut g);
            at(&g, k, H);
            at(&g, yk, G);
        }
        43815 | 50038 | 68986 => {
            let x = put(&mut g, &c.def, A);
            let k = key(&g, x);
            g.remove_summoning_sickness(x);
            let d = body()
                .subtypes(vec![if c.id == 43815 {
                    Subtype::Griffin
                } else {
                    Subtype::Zombie
                }])
                .build();
            if c.id == 43815 {
                start(&mut g);
                fund(&mut g, "w");
            }
            if c.id == 68986 {
                fund(&mut g, "2b");
                grave(&mut g, &d);
                grave(&mut g, &d);
            }
            assert!(options(&g, x).is_empty());
            let y = grave(&mut g, &d);
            assert!(!options(&g, x).is_empty());
            if c.id != 68986 {
                activate(&mut g, x);
                assert_eq!(g.stack[0].targets, vec![Target::Object(y)]);
                pop(&mut g);
                at(&g, k, if c.id == 43815 { H } else { G });
            }
        }
        59760 => {
            for z in [F, G] {
                let mut h = game();
                let t = put(&mut h, &body().build(), A);
                let x = add(&mut h, &c.def, z);
                let k = key(&h, x);
                if z == F {
                    assert!(h.attach_object_to_target(x, Object(t)));
                }
                fund(&mut h, "2w");
                activate(&mut h, x);
                let dest = if z == F { G } else { F };
                h.move_object_by_effect(x, dest).unwrap();
                pop(&mut h);
                at(&h, k, dest);
            }
        }
        _ => unreachable!(),
    }
}
fn timing(c: &Case) {
    for ok in [false, true] {
        let mut g = three();
        let mut x = grave(&mut g, &c.def);
        let k = key(&g, x);
        match c.id {
            4268 | 4269 | 50963 => {
                let mut combat = CombatState::default();
                for p in [B, PlayerId(2)]
                    .into_iter()
                    .take(if c.id == 50963 { 2 } else { 1 })
                {
                    let y = put(&mut g, &body().subtypes(vec![Subtype::Goblin]).build(), A);
                    combat.attackers.push(ironsmith::AttackerInfo {
                        creature: y,
                        target: AttackTarget::Player(p),
                    });
                }
                combat.block_declaration_complete = true;
                g.combat = Some(combat.clone());
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::CombatDamage);
                ironsmith::execute_combat_damage_step(&mut g, &combat, false);
                assert_eq!(drain(&mut g), if c.id == 50963 { 2 } else { 1 });
                if !ok {
                    g.move_object_by_effect(x, X).unwrap();
                    finish(&mut g);
                    at(&g, k, X);
                    continue;
                }
                if c.id == 50963 {
                    fund(&mut g, "6");
                    pop(&mut g);
                    let t = at(&g, k, H);
                    g.move_object_by_effect(t, G).unwrap();
                    pop(&mut g);
                    at(&g, k, G);
                } else {
                    pop(&mut g);
                    let t = at(&g, k, H);
                    if c.id == 4268 {
                        g.turn.phase = Phase::FirstMain;
                        g.turn.step = None;
                        fund(&mut g, "1b");
                        cast(&mut g, t);
                    }
                }
            }
            7226 | 7228 => {
                if !ok && c.id == 7226 {
                    x = g.move_object_by_effect(x, H).unwrap();
                }
                let d = CardDefinitionBuilder::new(CardId::new(), "Burn")
                    .card_types(vec![CardType::Instant])
                    .with_spell_effect(vec![Effect::deal_damage(2, ChooseSpec::SpecificPlayer(B))])
                    .build();
                spell(&mut g, &d, vec![]);
                if !ok && c.id == 7226 {
                    g.move_object_by_effect(x, G).unwrap();
                    assert_eq!(drain(&mut g), 0);
                    continue;
                }
                assert_eq!(drain(&mut g), 1);
                fund(&mut g, "r");
                choose(&mut g, !ok);
                let t = at(&g, k, if ok { F } else { G });
                if ok {
                    assert!(g.object_has_ability(t, &StaticAbility::haste()));
                }
            }
            24876 | 41130 => {
                let d = if c.id == 41130 {
                    body().mana_cost(ManaCost::new()).build()
                } else {
                    CardDefinitionBuilder::new(CardId::new(), "Crime")
                        .card_types(vec![CardType::Instant])
                        .mana_cost(ManaCost::new())
                        .with_spell_effect(vec![Effect::deal_damage(
                            1,
                            ChooseSpec::target(ChooseSpec::Player(
                                ironsmith::PlayerFilter::Opponent,
                            )),
                        )])
                        .build()
                };
                if !ok && c.id == 41130 {
                    x = g.move_object_by_effect(x, H).unwrap();
                }
                let t = add(&mut g, &d, H);
                cast(&mut g, t);
                drain(&mut g);
                if c.id == 41130 && !ok {
                    g.move_object_by_effect(x, G).unwrap();
                    assert_eq!(g.stack.len(), 1);
                    continue;
                }
                assert_eq!(g.stack.len(), 2);
                fund(&mut g, if c.id == 41130 { "gg" } else { "b" });
                choose(&mut g, !ok);
                at(
                    &g,
                    k,
                    if !ok {
                        G
                    } else if c.id == 41130 {
                        H
                    } else {
                        F
                    },
                );
            }
            27966 => {
                if !ok {
                    x = g.move_object_by_effect(x, X).unwrap();
                }
                g.move_object_by_effect(x, H).unwrap();
                assert_eq!(drain(&mut g), usize::from(ok));
                finish(&mut g);
                assert_eq!(g.player(A).unwrap().life, if ok { 22 } else { 20 });
            }
            38895..=38897 => {
                x = g.move_object_by_effect(x, H).unwrap();
                execute(
                    &mut g,
                    A,
                    Effect::deal_damage(if ok { 3 } else { 2 }, ChooseSpec::SpecificPlayer(B)),
                );
                g.gain_life(B, 5);
                if c.id == 38895 {
                    g.leave_game(B).unwrap();
                }
                g.move_object_by_effect(x, G).unwrap();
                fund(&mut g, "r");
                end(&mut g);
                assert_eq!(g.stack.len(), usize::from(ok));
                finish(&mut g);
                at(&g, k, if ok { F } else { G });
            }
            50792 | 50794 => {
                execute(&mut g, B, Effect::gain_life(1));
                assert_eq!(drain(&mut g), 1);
                fund(&mut g, "r");
                if c.id == 50792 {
                    let t = g.move_object_by_effect(x, X).unwrap();
                    if ok {
                        g.move_object_by_effect(t, G).unwrap();
                    }
                    pop(&mut g);
                    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                    at(&g, k, if ok { G } else { X });
                } else {
                    choose(&mut g, !ok);
                    at(&g, k, if ok { H } else { G });
                }
            }
            59293 => {
                if !ok {
                    x = g.move_object_by_effect(x, H).unwrap();
                }
                execute(&mut g, A, Effect::gain_life(3));
                end(&mut g);
                if !ok {
                    g.move_object_by_effect(x, G).unwrap();
                }
                assert_eq!(g.stack.len(), usize::from(ok));
                finish(&mut g);
                at(&g, k, if ok { F } else { G });
            }
            62094 => {
                execute(&mut g, A, Effect::gain_life(1));
                end(&mut g);
                assert_eq!(g.stack.len(), 1);
                if ok {
                    fund(&mut g, "6gg");
                }
                choose(&mut g, false);
                at(&g, k, if ok { Zone::Stack } else { G });
            }
            _ => unreachable!(),
        }
    }
}
fn permissions(c: &Case) {
    let mut g = game();
    match c.id {
        28443 | 28444 => {
            let x = grave(&mut g, &c.def);
            let k = key(&g, x);
            fund(&mut g, "b");
            assert!(offer(&g, x).is_none());
            let s = put(&mut g, &body().subtypes(vec![Subtype::Zombie]).build(), A);
            let mut h = g.clone();
            h.turn.phase = Phase::Combat;
            h.turn.step = Some(Step::BeginCombat);
            assert!(offer(&h, x).is_none());
            cast(&mut g, x);
            g.move_object_by_effect(s, X).unwrap();
            pop(&mut g);
            at(&g, k, F);
        }
        45751 | 45752 => {
            put(&mut g, c.faces.last().unwrap(), A);
            let x = grave(
                &mut g,
                &body()
                    .mana_cost(ManaCost::from_symbols(vec![
                        ManaSymbol::Generic(1),
                        ManaSymbol::Black,
                    ]))
                    .build(),
            );
            fund(&mut g, "1");
            assert!(offer(&g, x).is_none());
            permit(&mut g, x);
            assert!(offer(&g, x).is_none());
            fund(&mut g, "b");
            cast(&mut g, x);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
        }
        62167 => {
            for z in [G, H, X] {
                let mut h = game();
                let x = add(&mut h, &c.def, z);
                let k = key(&h, x);
                mana(&mut h, &c.def);
                cast(&mut h, x);
                pop(&mut h);
                at(&h, k, F);
            }
        }
        _ => unreachable!(),
    }
}
fn selftrigger(c: &Case) {
    for yes in [true, false] {
        let mut g = game();
        let s = add(
            &mut g,
            &c.def,
            if c.id == 44504 {
                Zone::Library
            } else if c.id == 8514 || c.id == 8515 && yes {
                G
            } else {
                F
            },
        );
        let k = key(&g, s);
        match c.id {
            2394 | 2409 | 2410 => {
                let x = if c.id == 2409 && !yes {
                    g.create_token_object_from_definition(&body().build(), A, F)
                } else if c.id == 2410 {
                    let y = put(&mut g, &fixture("forest", "Forest"), A);
                    change(
                        &mut g,
                        y,
                        Modification::AddCardTypes(vec![CardType::Creature]),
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
                    y
                } else {
                    put(&mut g, &body().build(), A)
                };
                let xk = key(&g, x);
                if c.id == 2394 {
                    assert!(g.attach_object_to_target(s, Object(x)));
                }
                destroy(&mut g, x);
                assert_eq!(drain(&mut g), 1);
                if c.id == 2394 && !yes {
                    let z = at(&g, k, G);
                    g.move_object_by_effect(z, X).unwrap();
                }
                pop(&mut g);
                if c.id == 2394 {
                    at(&g, k, if yes { H } else { X });
                } else {
                    at(&g, k, G);
                    if c.id == 2409 && !yes {
                        assert!(g.find_object_by_stable_id(xk).is_none());
                    } else {
                        let y = at(&g, xk, F);
                        if c.id == 2410 {
                            assert!(!g.current_has_card_type(y, CardType::Creature));
                        }
                    }
                }
            }
            4582 | 15376 | 44504 | 48983 => {
                if c.id == 44504 {
                    execute(&mut g, A, Effect::mill(1));
                } else {
                    destroy(&mut g, s);
                }
                assert_eq!(drain(&mut g), 1);
                let x = at(&g, k, G);
                if c.id == 48983 {
                    pop(&mut g);
                    g.next_turn();
                    g.next_turn();
                    assert_eq!(g.turn.active_player, A);
                    let mut q = TriggerQueue::new();
                    ironsmith::TurnRunner::from_state_for_sync(ironsmith::TurnRunnerState::Upkeep)
                        .advance(&mut g, &mut q)
                        .unwrap();
                    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                    assert_eq!(g.stack.len(), 1, "Phytotitan delayed trigger");
                }
                if !yes {
                    let t = g.move_object_by_effect(x, X).unwrap();
                    g.move_object_by_effect(t, G).unwrap();
                }
                choose(&mut g, c.id == 15376);
                let y = at(
                    &g,
                    k,
                    if !yes {
                        G
                    } else if c.id == 44504 || c.id == 48983 {
                        F
                    } else {
                        Zone::Library
                    },
                );
                if c.id == 48983 && yes {
                    assert!(g.is_tapped(y));
                }
            }
            8514 | 8515 => {
                let x = put(
                    &mut g,
                    &body().build(),
                    if c.id == 8514 && yes { B } else { A },
                );
                if c.id == 8514 {
                    g.object_mut(x).unwrap().owner = if yes { A } else { B };
                }
                destroy(&mut g, x);
                assert_eq!(drain(&mut g), usize::from(c.id == 8514 || yes));
                finish(&mut g);
                assert_eq!(tokens(&g, Subtype::Zombie), usize::from(yes));
                if c.id == 8514 && !yes {
                    at(&g, k, X);
                }
            }
            29153 => {
                if !yes {
                    put(&mut g, &fixture("rest-in-peace", "Rest in Peace"), A);
                }
                destroy(&mut g, s);
                assert_eq!(drain(&mut g), usize::from(yes));
                at(&g, k, if yes { G } else { X });
            }
            42916 | 64779 => {
                let x = grave(&mut g, &body().build());
                let xk = key(&g, x);
                destroy(&mut g, s);
                drain(&mut g);
                if c.id == 64779 {
                    assert_eq!(g.stack[0].targets, vec![Target::Object(x)]);
                } else if !yes {
                    let z = at(&g, k, G);
                    g.move_object_by_effect(z, X).unwrap();
                }
                pop(&mut g);
                at(&g, xk, if c.id == 64779 { H } else { F });
            }
            49362 => {
                let x = put(&mut g, &fixture("doomed-traveler", "Doomed Traveler"), A);
                let xk = key(&g, x);
                destroy(&mut g, x);
                at(&g, xk, G);
                assert_eq!(drain(&mut g), 2);
                finish(&mut g);
                at(&g, xk, X);
                assert_eq!(tokens(&g, Subtype::Spirit), 1);
            }
            52955 => {
                destroy(&mut g, s);
                drain(&mut g);
                finish(&mut g);
                assert_eq!(tokens(&g, Subtype::Elemental), 1);
                if !yes {
                    let t = at(&g, k, G);
                    g.move_object_by_effect(t, X).unwrap();
                }
                start(&mut g);
                finish(&mut g);
                assert_eq!(tokens(&g, Subtype::Elemental), usize::from(!yes));
                at(&g, k, if yes { F } else { X });
            }
            57783 | 75989 => {
                let watch = CardDefinitionBuilder::new(CardId::new(), "Watcher")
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
                let w = put(&mut g, &watch, A);
                for _ in 0..3 {
                    add(&mut g, &body().build(), Zone::Library);
                }
                let t = g.move_object_by_effect(s, G).unwrap();
                drain(&mut g);
                at(&g, k, G);
                if !yes {
                    g.move_object_by_effect(t, X).unwrap();
                }
                finish(&mut g);
                at(&g, k, if yes { Zone::Library } else { X });
                drain(&mut g);
                assert!(g.stack.iter().any(|e| e.object_id == w));
            }
            58634 | 58635 => {
                let x = put(&mut g, &body().build(), A);
                let xk = key(&g, x);
                if c.id == 58635 {
                    change(&mut g, x, Modification::ChangeController(B));
                }
                if yes {
                    g.add_counters(x, CounterType::MinusOneMinusOne, 2).unwrap();
                }
                destroy(&mut g, x);
                assert_eq!(drain(&mut g), usize::from(yes));
                finish(&mut g);
                end(&mut g);
                finish(&mut g);
                at(&g, xk, if yes { F } else { G });
            }
            68477 => {
                let a = put(&mut g, &fixture("pacifism", "Pacifism"), A);
                assert!(g.attach_object_to_target(a, Object(s)));
                destroy(&mut g, s);
                assert_eq!(drain(&mut g), 0);
                assert!(g.player(A).unwrap().graveyard.len() == 2);
            }
            71093 => {
                let x = add(&mut g, &c.def, H);
                let y = g.move_object_by_effect(x, F).unwrap();
                drain(&mut g);
                if yes {
                    destroy(&mut g, y);
                }
                pop(&mut g);
                assert_eq!(tokens(&g, Subtype::Zombie), usize::from(yes));
            }
            74730 => {
                if yes {
                    change(
                        &mut g,
                        s,
                        Modification::AddCardTypes(vec![CardType::Creature]),
                    );
                    change(
                        &mut g,
                        s,
                        Modification::SetPowerToughness {
                            power: 5.into(),
                            toughness: 5.into(),
                            sublayer: ironsmith::continuous::PtSublayer::Setting,
                        },
                    );
                }
                destroy(&mut g, s);
                drain(&mut g);
                finish(&mut g);
                at(&g, k, if yes { H } else { G });
            }
            76310 | 76311 => {
                let mut keys = vec![];
                for _ in 0..if c.id == 76310 { 2 } else { 1 } {
                    let x = put(&mut g, &body().build(), A);
                    keys.push(key(&g, x));
                    assert!(g.set_face_down(x));
                    g.set_manifested(x);
                }
                batch(&mut g);
                assert_eq!(drain(&mut g), keys.len());
                if !yes {
                    let t = at(&g, keys[0], G);
                    g.move_object_by_effect(t, X).unwrap();
                }
                finish(&mut g);
                for (i, k) in keys.into_iter().enumerate() {
                    if !yes && i == 0 {
                        at(&g, k, X);
                    } else {
                        let x = at(&g, k, F);
                        assert!(!g.is_face_down(x));
                    }
                }
            }
            _ => unreachable!(),
        }
    }
}
fn values(c: &Case) {
    let mut g = game();
    if c.id == 21518 {
        let t = grave(&mut g, &c.def);
        let k = spell(
            &mut g,
            &fixture("reanimate", "Reanimate"),
            vec![Target::Object(t)],
        );
        let x = at(&g, k, G);
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        put_triggers_on_stack_with_dm(
            &mut g,
            &mut q,
            &mut Pick {
                target: Some(x),
                ..Default::default()
            },
        )
        .unwrap();
        pop(&mut g);
        at(&g, k, H);
        return;
    }
    if c.id == 52468 {
        let src = put(&mut g, &fixture("ornithopter", "Ornithopter"), A);
        let y = grave(&mut g, &fixture("clone", "Clone"));
        let k = key(&g, y);
        let s = add(&mut g, &c.def, Zone::Stack);
        g.push_to_stack(StackEntry::new(s, A).with_targets(vec![Target::Object(y)]));
        resolve_stack_entry_with(
            &mut g,
            &mut Pick {
                object: Some(src),
                ..Default::default()
            },
        )
        .unwrap()
        .expect_complete();
        assert_eq!(g.current_name(at(&g, k, F)), g.current_name(src));
        assert_eq!(g.player(A).unwrap().life, 16);
        return;
    }
    if c.id == 53657 {
        for n in 0..=2 {
            let mut h = game();
            let s = put(&mut h, &c.def, A);
            let d = body().power_toughness(PowerToughness::fixed(2, 2)).build();
            let a = grave(&mut h, &d);
            let b = grave(&mut h, &d);
            let bad = grave(&mut h, &body().build());
            let p = c
                .def
                .abilities
                .iter()
                .find_map(|a| match &a.kind {
                    AbilityKind::Triggered(t) => Some(t.effects.clone()),
                    _ => None,
                })
                .unwrap();
            let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                &h,
                &p,
                A,
                Some(s),
                None,
            );
            assert_eq!(req[0].min_targets, 0);
            assert_eq!(req[0].max_targets, Some(2));
            assert!(!req[0].legal_targets.contains(&Target::Object(bad)));
            let ts = vec![Target::Object(a), Target::Object(b)][..n].to_vec();
            h.push_to_stack(StackEntry::ability(s, A, p).with_targets(ts));
            h.move_object_by_effect(s, G).unwrap();
            pop(&mut h);
            assert_eq!(h.battlefield.len(), n);
        }
        return;
    }
    let s = put(&mut g, &c.def, A);
    let d = match c.id {
        63994 => fixture("forest", "Forest"),
        76453 | 76454 => body()
            .with_ability(Ability::static_ability(StaticAbility::defender()))
            .with_trigger(
                ironsmith::triggers::Trigger::this_attacks(),
                vec![Effect::gain_life(1)],
            )
            .build(),
        _ => body()
            .mana_cost(ManaCost::from_symbols(vec![
                ManaSymbol::X,
                ManaSymbol::Blue,
                ManaSymbol::Blue,
            ]))
            .build(),
    };
    let t = grave(&mut g, &d);
    let k = key(&g, t);
    let bad = grave(&mut g, &body().mana_cost(ManaCost::from_generic(5)).build());
    let mut q = declare(&mut g, &[(s, AttackTarget::Player(B))]);
    let mut dm = Pick {
        target: Some(t),
        ..Default::default()
    };
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
    if matches!(c.id, 16879 | 16881) && g.stack.last().is_some_and(|e| e.targets.is_empty()) {
        choose(&mut g, false);
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
    }
    assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(t)]);
    if c.id < 70000 {
        assert!(!dm.seen.contains(&Target::Object(bad)));
    }
    pop(&mut g);
    let y = at(&g, k, F);
    if c.id >= 70000 {
        assert!(
            g.combat
                .as_ref()
                .unwrap()
                .attackers
                .iter()
                .any(|a| a.creature == y)
        );
        assert!(g.is_tapped(y));
        assert_eq!(drain(&mut g), 0);
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "upkeep" => upkeep(c),
        "unearth" => unearth(c),
        "activated" => activated(c),
        "timing" => timing(c),
        "cast" => permissions(c),
        "selftrigger" => selftrigger(c),
        "values" => values(c),
        _ => unreachable!(),
    }
}
