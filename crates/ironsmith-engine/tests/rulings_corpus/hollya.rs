//! Named rulings from Gods Willing through Grasp of the Hieromancer.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, ColorSet, CombatState, DecisionMaker,
    LegalAction, StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, NumberContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        execute_combat_damage_step, generate_and_queue_step_triggers,
        put_triggers_on_stack_with_dm, queue_combat_damage_triggers, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    rules::state_based::apply_state_based_actions_with,
};
const BF: Zone = Zone::Battlefield;
const P: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct Pick {
    observe: Option<ObjectId>,
    scried: bool,
    all: bool,
    skip: bool,
    keyword: Option<&'static str>,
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
    fn decide_colors(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::ColorsContext,
    ) -> Vec<ironsmith::Color> {
        if self.observe.is_some() {
            vec![ironsmith::Color::Green]
        } else {
            First.decide_colors(g, c)
        }
    }
    fn decide_partition(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::PartitionContext,
    ) -> Vec<ObjectId> {
        if let Some(t) = self.observe {
            assert!(g.object_has_ability(
                t,
                &StaticAbility::protection(ironsmith_core::ProtectionFrom::Color(ColorSet::GREEN))
            ));
            assert_eq!(c.cards.len(), 1);
            self.scried = true;
        }
        vec![]
    }
    fn decide_number(&mut self, g: &GameState, c: &NumberContext) -> u32 {
        self.number
            .map_or_else(|| First.decide_number(g, c), |n| n.clamp(c.min, c.max))
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.decline && c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if self.all {
            return c
                .candidates
                .iter()
                .filter(|v| v.legal)
                .map(|v| v.id)
                .collect();
        }
        if let Some(id) = self.choice
            && c.candidates.iter().any(|v| v.legal && v.id == id)
        {
            return vec![id];
        }
        First.decide_objects(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.skip {
            return vec![];
        }
        if let Some(t) = self.target.clone() {
            assert!(c.requirements[0].legal_targets.contains(&t));
            vec![t]
        } else {
            First.decide_targets(g, c)
        }
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(w) = self.keyword
            && let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.description.to_lowercase().contains(w))
        {
            return vec![o.index];
        }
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
fn boost(g: &mut GameState, x: ObjectId) {
    play(g, &d("Giant Growth"), &[x], Pick::default());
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
fn attackers(g: &mut GameState, x: ObjectId, ids: &[ObjectId]) {
    for &id in ids {
        g.remove_summoning_sickness(id);
        g.untap(id);
    }
    let q = attack(g, ids);
    stack(g, q, x, 1, None);
}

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
use ironsmith::{ChooseSpec, Effect, ManaCost, ManaSymbol};
fn effect(g: &mut GameState, s: ObjectId, p: PlayerId, e: Effect) {
    g.push_to_stack(StackEntry::ability(s, p, vec![e]));
    pop(g);
}
fn unit(st: Subtype) -> CardDefinition {
    let mut d = d(BEAR);
    d.card.subtypes = vec![st];
    d
}
fn artifact(n: u32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Gear")
        .card_types(vec![CardType::Artifact])
        .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Generic(n as _)]))
        .build()
}
fn block(g: &mut GameState, att: ObjectId, b: ObjectId) -> TriggerQueue {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut combat = g.combat.take().unwrap();
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::apply_blocker_declarations(
        g,
        &mut combat,
        &mut q,
        &[ironsmith::decision::BlockerDeclaration {
            blocker: b,
            blocking: att,
        }],
        B,
    )
    .unwrap();
    g.combat = Some(combat);
    q
}
fn protect(g: &mut GameState, x: ObjectId) {
    change(
        g,
        x,
        Modification::AddAbility(StaticAbility::protection(
            ironsmith_core::ProtectionFrom::Color(ColorSet::WHITE),
        )),
    );
}
fn gold(c: &Case) {
    let mut g = game();
    for face in &c.faces {
        g.register_linked_face_definition(face);
    }
    let x = permanent(&mut g, c);
    match c.id {
        27845 => {
            let a = bear(&mut g);
            let b = add(&mut g, BEAR, B);
            protect(&mut g, b);
            assert!(g.attach_object_to_target(x, AttachmentTarget::Object(a)));
            begin(&mut g, a);
            let q = block(&mut g, a, b);
            stack(&mut g, q, x, 1, None);
            assert!(g.stack.last().unwrap().targets.is_empty());
            pop(&mut g);
            assert!(!g.battlefield.contains(&b));
            assert_eq!(g.exile.len(), 1);
        }
        27865 | 27868 => {
            let a = add(
                &mut g,
                "Isamaru, Hound of Konda",
                if c.id == 27868 { B } else { A },
            );
            let t = if c.id == 27868 {
                play(
                    &mut g,
                    &d("Clone"),
                    &[],
                    Pick {
                        choice: Some(a),
                        ..Default::default()
                    },
                )
            } else {
                a
            };
            assert!(g.current_has_subtype(t, Subtype::Dog));
            step(&mut g, x, Step::BeginCombat, Some(t));
            pop(&mut g);
            assert!(g.current_name(x).unwrap().eq_ignore_ascii_case(&c.name));
            assert!(g.current_has_supertype(x, ironsmith::Supertype::Legendary));
            assert!(g.current_has_subtype(x, Subtype::Dog));
            assert_eq!(g.current_power(x), Some(4));
            if c.id == 27865 {
                sba(&mut g);
                assert!(g.battlefield.contains(&a) && g.battlefield.contains(&x));
            }
        }
        27870 => {
            let y = give(&mut g, BEAR, Zone::Graveyard);
            for _ in 0..3 {
                g.create_object_from_definition(&artifact(1), A, BF);
            }
            let mut h = g.clone();
            h.turn.phase = Phase::Ending;
            h.turn.step = Some(Step::End);
            let mut q = TriggerQueue::new();
            generate_and_queue_step_triggers(&mut h, &mut q);
            assert!(q.entries.is_empty());
            let a = g.create_object_from_definition(&artifact(1), A, BF);
            step(&mut g, x, Step::End, Some(y));
            let mut h = g.clone();
            out(&mut h, a);
            pop(&mut h);
            assert!(h.player(A).unwrap().hand.is_empty());
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        27875 => {
            let a = bear(&mut g);
            g.add_counters(a, P, 3).unwrap();
            let w = add(&mut g, "Wildwood Scourge", A);
            g.add_counters(w, P, 1).unwrap();
            g.remove_summoning_sickness(x);
            activate(&mut g, x, 0, "", Some(a));
            pop(&mut g);
            assert_eq!(g.counter_count(a, P), 2);
            assert_eq!(g.counter_count(x, P), 1);
            let q = pending(&mut g);
            stack(&mut g, q, w, 1, None);
            pop(&mut g);
            assert_eq!(g.counter_count(w, P), 2);
        }
        27881 | 27888 => {
            let a = g.create_object_from_definition(&unit(Subtype::Human), A, BF);
            let b = add(&mut g, BEAR, B);
            begin(&mut g, a);
            block(&mut g, a, b);
            let mut h = g.clone();
            hit(&mut h, false);
            assert_eq!(h.damage_on(a), 0);
            if c.id == 27881 {
                g.move_object_by_effect(x, Zone::Graveyard).unwrap();
            } else {
                assert!(g.transform_permanent(x).unwrap());
            }
            hit(&mut g, false);
            assert_eq!(g.damage_on(a), 2);
        }
        27904 | 27905 => {
            let a = bear(&mut g);
            activate(&mut g, x, 0, "2", Some(a));
            let mut h = g.clone();
            out(&mut h, a);
            pop(&mut h);
            assert_eq!(h.damage_on(x), 0);
            let mut h = g.clone();
            pop(&mut h);
            assert_eq!(h.damage_on(x), 2);
            g.move_object_by_effect(x, Zone::Graveyard).unwrap();
            pop(&mut g);
            assert_eq!(g.damage_on(a), 0);
            assert_eq!(g.battlefield.len(), 1);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
        }
        27948 => {
            let b = add(&mut g, BEAR, B);
            for n in 1..=3 {
                if n > 1 {
                    permanent(&mut g, c);
                }
                let mut h = g.clone();
                effect(
                    &mut h,
                    b,
                    B,
                    Effect::deal_damage(1, ChooseSpec::SpecificPlayer(A)),
                );
                assert_eq!(h.player(A).unwrap().life, 20 - (1 << n));
                effect(
                    &mut h,
                    b,
                    B,
                    Effect::deal_damage(1, ChooseSpec::SpecificObject(x)),
                );
                assert_eq!(h.damage_on(x), 2);
            }
        }
        27949 => {
            let a = play(&mut g, &d(BEAR), &[], Pick::default());
            let q = pending(&mut g);
            stack(&mut g, q, x, 1, None);
            pt(&mut g, a, 2, 2);
            pop(&mut g);
            pt(&mut g, a, 3, 3);
            ironsmith::turn::execute_cleanup_step(&mut g);
            pt(&mut g, a, 2, 2);
        }
        27960 => {
            let a = add(&mut g, "Ornithopter", A);
            activate(&mut g, x, 1, "2", Some(a));
            let mut h = g.clone();
            resolve(
                &mut h,
                Pick {
                    keyword: Some("trample"),
                    ..Default::default()
                },
            );
            assert!(h.object_has_ability(a, &StaticAbility::trample()));
            resolve(
                &mut g,
                Pick {
                    keyword: Some("haste"),
                    ..Default::default()
                },
            );
            assert!(g.object_has_ability(a, &StaticAbility::haste()));
        }
        _ => unreachable!(),
    }
}
fn poison(c: &Case) {
    let mut g = game();
    let x = permanent(&mut g, c);
    g.player_mut(B).unwrap().poison_counters = 3;
    for _ in 0..5 {
        give(&mut g, BEAR, Zone::Library);
    }
    let a = bear(&mut g);
    let b = bear(&mut g);
    change(&mut g, a, Modification::AddAbility(StaticAbility::toxic(2)));
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    g.mark_upkeep_began(A);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(&mut g, &mut q);
    stack(&mut g, q, x, 1, None);
    assert!(g.stack.last().unwrap().targets.is_empty());
    let mut h = g.clone();
    out(&mut h, a);
    out(&mut h, b);
    pop(&mut h);
    assert!(h.player(A).unwrap().hand.is_empty());
    for (choice, more, n) in [(a, true, 3), (a, false, 2), (b, false, 0)] {
        let mut h = g.clone();
        if more {
            change(&mut h, a, Modification::AddAbility(StaticAbility::toxic(1)));
        }
        resolve(
            &mut h,
            Pick {
                choice: Some(choice),
                ..Default::default()
            },
        );
        assert_eq!(h.player(A).unwrap().hand.len(), n);
    }
}
fn gollum(c: &Case) {
    let mut g = game();
    if c.id == 28021 {
        let y = g.create_object_from_definition(&d(BEAR), B, Zone::Graveyard);
        let x = play(&mut g, &c.def, &[], Pick::default());
        let q = pending(&mut g);
        let mut h = g.clone();
        let mut none = q.clone();
        none.entries.retain(|e| e.source == x);
        put_triggers_on_stack_with_dm(
            &mut h,
            &mut none,
            &mut Pick {
                skip: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(h.stack.last().unwrap().targets.is_empty());
        pop(&mut h);
        assert_eq!(h.player(B).unwrap().life, 18);
        stack(&mut g, q, x, 1, Some(Target::Object(y)));
        out(&mut g, y);
        pop(&mut g);
        assert_eq!(g.player(B).unwrap().life, 20);
    } else {
        let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
        let p = if c.id == 28029 { PlayerId(2) } else { A };
        g.turn.active_player = p;
        g.turn.priority_player = Some(p);
        let x = g.create_object_from_definition(&c.def, p, BF);
        begin(&mut g, x);
        hit(&mut g, false);
        let life = g.player(B).unwrap().life;
        assert!(life < 20);
        out(&mut g, x);
        g.turn.active_player = A;
        g.turn.priority_player = Some(A);
        let s = permanent(&mut g, c);
        effect(&mut g, s, A, Effect::gain_life(3));
        effect(&mut g, s, A, Effect::lose_life(3));
        step(&mut g, s, Step::End, None);
        pop(&mut g);
        assert_eq!(g.player(B).unwrap().life, life - 3);
        assert_eq!(g.player(PlayerId(2)).unwrap().life, 20);
    }
}
fn cast_action(g: &mut GameState, p: PlayerId, s: ObjectId, dm: &mut Pick) {
    g.turn.priority_player = Some(p);
    let menu = if g.object(s).unwrap().zone == Zone::Command {
        ironsmith::decision::compute_commander_actions(g, p)
    } else {
        ironsmith::compute_legal_actions(g, p)
    };
    let a = menu
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==s))
        .unwrap();
    act(g, p, a, dm).unwrap();
}
fn spells(c: &Case) {
    let mut g = game();
    match c.id {
        27839 => {
            let a = bear(&mut g);
            give(&mut g, BEAR, Zone::Library);
            give(&mut g, BEAR, Zone::Library);
            let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(x, A).with_targets(vec![Target::Object(a)]));
            let mut dm = Pick {
                observe: Some(a),
                keyword: Some("green"),
                ..Default::default()
            };
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            assert!(dm.scried);
        }
        27958 => {
            let a = add(&mut g, "Bonesplitter", A);
            play(
                &mut g,
                &c.def,
                &[],
                Pick {
                    choice: Some(a),
                    ..Default::default()
                },
            );
            assert_eq!(g.battlefield.len(), 6);
            let mut powers: Vec<_> = g
                .battlefield
                .iter()
                .filter_map(|&x| g.current_power(x))
                .collect();
            powers.sort();
            assert_eq!(powers, [2, 2, 2, 2, 4]);
        }
        27962 => {
            permanent(&mut g, c);
            for p in [A, B] {
                g.turn.active_player = p;
                let x = g.create_object_from_definition(&artifact(0), p, Zone::Hand);
                cast_action(&mut g, p, x, &mut Pick::default());
                assert_eq!(g.stack.len(), 2);
                pop(&mut g);
                pop(&mut g);
            }
            assert_eq!(g.player(A).unwrap().life, 22);
        }
        28000 => {
            permanent(&mut g, c);
            let x = g.create_object_from_definition(&d("Healing Salve"), A, Zone::Hand);
            let mut def = CardDefinitionBuilder::new(CardId::new(), "Gift")
                .card_types(vec![CardType::Instant])
                .mana_cost(ManaCost::new())
                .with_spell_effect(vec![Effect::gain_life(4)])
                .build();
            def.card.name = "Gift".into();
            let y = g.create_object_from_definition(&def, A, Zone::Hand);
            cast_action(&mut g, A, y, &mut Pick::default());
            assert_eq!(g.stack.len(), 2);
            pop(&mut g);
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().life, 24);
            assert_eq!(g.exile.len(), 1);
            assert_eq!(g.counter_count(g.exile[0], CounterType::Dream), 1);
            assert!(g.player(A).unwrap().hand.contains(&x));
        }
        28115 | 28116 => {
            let tax = c.id == 28116;
            let x = g.create_object_from_definition(
                &c.def,
                A,
                if tax { Zone::Command } else { Zone::Hand },
            );
            if tax {
                g.set_as_commander(x, A);
                for _ in 0..3 {
                    g.record_commander_cast_from_command_zone_by(x, A);
                }
            }
            for _ in 0..4 {
                give(&mut g, BEAR, Zone::Graveyard);
            }
            if tax {
                let mut full = g.clone();
                fund(&mut full, "66bb");
                assert!(
                    ironsmith::decision::compute_commander_actions(&full, A)
                        .unwrap()
                        .iter()
                        .any(|v| matches!(v,LegalAction::CastSpell{spell_id,..}if *spell_id==x)),
                    "control with full commander tax"
                );
            }
            fund(&mut g, if tax { "4bb" } else { "bb" });
            cast_action(
                &mut g,
                A,
                x,
                &mut Pick {
                    all: true,
                    ..Default::default()
                },
            );
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.exile.len(), 4);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        }
        28200 => {
            let a = bear(&mut g);
            let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let mut e = StackEntry::new(s, A).with_targets(vec![Target::Player(B)]);
            e.chosen_modes = Some(vec![1]);
            g.push_to_stack(e);
            out(&mut g, a);
            let mut h = g.clone();
            pop(&mut h);
            assert_eq!(h.player(B).unwrap().life, 20);
            let b = creature(&mut g, "Late", 4, 4);
            resolve(
                &mut g,
                Pick {
                    decline: true,
                    ..Default::default()
                },
            );
            assert!(!g.battlefield.contains(&b));
            assert_eq!(g.player(B).unwrap().life, 16);
        }
        28219 => {
            let a = bear(&mut g);
            let b = add(&mut g, BEAR, B);
            for gone in [Some(a), Some(b), None] {
                let mut h = g.clone();
                let s = h.create_object_from_definition(&c.def, A, Zone::Stack);
                let mut e =
                    StackEntry::new(s, A).with_targets(vec![Target::Object(a), Target::Object(b)]);
                let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                    &h,
                    c.def.spell_effect.as_ref().unwrap(),
                    A,
                    Some(s),
                    None,
                );
                e.target_assignments =
                    ironsmith::game_loop::build_target_assignments(&req, &e.targets, 0).unwrap();
                h.push_to_stack(e);
                if let Some(y) = gone {
                    out(&mut h, y);
                }
                pop(&mut h);
                assert_eq!(h.damage_on(a), 0);
                assert_eq!(h.damage_on(b), if gone.is_none() { 2 } else { 0 });
            }
        }
        _ => unreachable!(),
    }
}
fn legal(g: &GameState, b: ObjectId, a: ObjectId) -> bool {
    ironsmith::combat_state::declare_blockers(g, &mut g.combat.clone().unwrap(), vec![(b, a)])
        .is_ok()
}
fn later(c: &Case) {
    let mut g = game();
    let x = permanent(&mut g, c);
    match c.id {
        28059 => {
            let a = creature(&mut g, "Other", 3, 3);
            let b = add(&mut g, BEAR, B);
            let w = g.create_object_from_definition(&unit(Subtype::Warrior), A, BF);
            for t in [a, x, w] {
                g.remove_summoning_sickness(t);
            }
            let q = attack(&mut g, &[x, a]);
            stack(&mut g, q, x, 1, Some(Target::Object(b)));
            assert!(legal(&g, b, a));
            pop(&mut g);
            assert!(!legal(&g, b, a) && !legal(&g, b, x));
        }
        28060 | 28061 => {
            let b = add(&mut g, BEAR, B);
            g.remove_summoning_sickness(x);
            activate(&mut g, x, 0, "", None);
            pop(&mut g);
            assert!(g.battlefield.contains(&b));
            assert!(!g.battlefield.contains(&x));
            assert_eq!(g.player(A).unwrap().library.len(), 1);
            assert!(g.player(B).unwrap().library.is_empty());
        }
        28099 => {
            for (kind, n) in [(Subtype::Salamander, 0), (Subtype::Human, 1)] {
                let y = g.create_object_from_definition(&unit(kind), B, BF);
                effect(
                    &mut g,
                    y,
                    B,
                    Effect::deal_damage(1, ChooseSpec::SpecificObject(x)),
                );
                assert_eq!(g.damage_on(x), n);
            }
        }
        28101 => {
            let a = g.create_object_from_definition(&unit(Subtype::Goblin), A, BF);
            give(&mut g, BEAR, Zone::Library);
            begin(&mut g, a);
            let q = hit(&mut g, false);
            stack(&mut g, q, x, 1, None);
            assert!(g.stack.last().unwrap().chosen_modes.is_none());
            pop(&mut g);
            assert!(!g.battlefield.contains(&a));
            let q = pending(&mut g);
            stack(&mut g, q, x, 1, None);
            assert!(g.stack.last().unwrap().chosen_modes.is_some());
            assert!(g.player(A).unwrap().hand.is_empty());
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        28127 => {
            for n in 0..3 {
                let mut h = g.clone();
                let b = h.create_object_from_definition(&artifact(n), B, BF);
                fund(&mut h, ["1", "3", "5"][n as usize]);
                let a = action(&h, x, 0).unwrap();
                act(
                    &mut h,
                    A,
                    a,
                    &mut Pick {
                        number: Some(n),
                        target: Some(Target::Object(b)),
                        ..Default::default()
                    },
                )
                .unwrap();
                assert_eq!(h.player(A).unwrap().mana_pool.total(), 0);
                pop(&mut h);
                assert!(!h.battlefield.contains(&b));
            }
        }
        28149 | 28152 => {
            let b = add(&mut g, BEAR, B);
            let q = attack(&mut g, &[x]);
            stack(&mut g, q, x, 1, Some(Target::Object(b)));
            let base = g.current_power(x).unwrap();
            pop(&mut g);
            assert!(g.current_has_subtype(b, Subtype::Coward));
            assert_eq!(g.current_power(x), Some(base + 1));
            let z = g.create_object_from_definition(&unit(Subtype::Coward), B, BF);
            assert_eq!(g.current_power(x), Some(base + 2));
            out(&mut g, z);
            assert_eq!(g.current_power(x), Some(base + 1));
            g.combat = None;
            ironsmith::turn::execute_cleanup_step(&mut g);
            g.next_turn();
            out(&mut g, x);
            assert!(g.current_has_subtype(b, Subtype::Coward));
        }
        28163 => {
            let a = bear(&mut g);
            begin(&mut g, a);
            g.turn.step = Some(Step::DeclareBlockers);
            g.combat.as_mut().unwrap().block_declaration_complete = true;
            activate(&mut g, x, 0, "", Some(a));
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            assert_eq!(g.stack.len(), 1);
            pop(&mut g);
            hit(&mut g, false);
            assert_eq!(g.player(B).unwrap().life, 20);
        }
        28170 | 28172 | 28173 => {
            let a = bear(&mut g);
            let b = bear(&mut g);
            let y = add(&mut g, BEAR, B);
            if c.id == 28173 {
                change(
                    &mut g,
                    a,
                    Modification::AddAbility(StaticAbility::double_strike()),
                );
            }
            g.set_class_level(x, if c.id == 28172 { 2 } else { 3 });
            for t in [a, b] {
                g.remove_summoning_sickness(t);
            }
            let q = attack(&mut g, &[a, b]);
            stack(&mut g, q, x, 1, Some(Target::Object(a)));
            if c.id == 28172 {
                let mut h = g.clone();
                boost(&mut h, a);
                pop(&mut h);
                assert!(legal(&h, y, a));
                pop(&mut g);
                boost(&mut g, a);
                assert!(!legal(&g, y, a));
            } else {
                pop(&mut g);
                let first = c.id == 28173;
                let q = hit(&mut g, first);
                stack(&mut g, q, x, if first { 1 } else { 2 }, None);
                pop(&mut g);
                assert_eq!(
                    [a, b]
                        .into_iter()
                        .filter(|i| g.battlefield.contains(i))
                        .count(),
                    1
                );
                if first {
                    assert!(!g.battlefield.contains(&a));
                    hit(&mut g, false);
                    assert_eq!(g.player(B).unwrap().life, 16);
                } else {
                    resolve(
                        &mut g,
                        Pick {
                            decline: true,
                            ..Default::default()
                        },
                    );
                    assert_eq!(
                        [a, b]
                            .into_iter()
                            .filter(|i| g.battlefield.contains(i))
                            .count(),
                        1
                    );
                }
            }
        }
        28192 => {
            bear(&mut g);
            let mut h = g.clone();
            g.set_class_level(x, 3);
            effect(&mut g, x, A, Effect::gain_life(1));
            let q = pending(&mut g);
            stack(&mut g, q, x, 2, None);
            effect(&mut h, x, A, Effect::gain_life(1));
            h.set_class_level(x, 3);
            effect(&mut h, x, A, Effect::gain_life(1));
            let q = pending(&mut h);
            stack(&mut h, q, x, 0, None);
        }
        28258 => {
            g.add_counters(x, P, 3).unwrap();
            let a = bear(&mut g);
            g.add_counters(a, P, 4).unwrap();
            g.move_object_by_effect(a, Zone::Graveyard).unwrap();
            let q = pending(&mut g);
            stack(&mut g, q, x, 1, None);
            pop(&mut g);
            assert_eq!(g.counter_count(x, P), 4);
        }
        28293 => {
            let n = g.counter_count(x, CounterType::Loyalty);
            if n == 0 {
                g.add_counters(x, CounterType::Loyalty, 3).unwrap();
            }
            let initial = g.counter_count(x, CounterType::Loyalty);
            give(&mut g, BEAR, Zone::Library);
            activate(&mut g, x, 1, "", None);
            assert_eq!(g.counter_count(x, CounterType::Loyalty), initial + 1);
            pop(&mut g);
            assert!(g.player(A).unwrap().hand.is_empty());
        }
        28294 | 28295 => {
            let a = bear(&mut g);
            attackers(&mut g, x, &[x, a]);
            out(&mut g, a);
            for _ in 0..2 {
                let t = bear(&mut g);
                g.combat
                    .as_mut()
                    .unwrap()
                    .attackers
                    .push(ironsmith::AttackerInfo {
                        creature: t,
                        target: AttackTarget::Player(B),
                    });
            }
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 2);
            let s = g.create_object_from_definition(&d("Lightning Bolt"), A, Zone::Hand);
            fund(&mut g, "r");
            cast_action(&mut g, A, s, &mut Pick::target(Target::Player(B)));
            pop(&mut g);
            assert_eq!(g.turn.step, Some(Step::DeclareAttackers));
            assert_eq!(g.player(B).unwrap().life, 17);
        }
        28335 | 28336 => {
            let a = bear(&mut g);
            let b = add(&mut g, BEAR, B);
            protect(&mut g, b);
            assert!(g.attach_object_to_target(x, AttachmentTarget::Object(a)));
            g.remove_summoning_sickness(a);
            let q = attack(&mut g, &[a]);
            stack(&mut g, q, a, 1, Some(Target::Object(b)));
            assert!(!g.is_tapped(b));
            pop(&mut g);
            assert!(g.is_tapped(b));
            assert!(!legal(&g, b, a));
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "gold" => gold(c),
        "spells" => spells(c),
        "later" => later(c),
        "poison" => poison(c),
        "gollum" => gollum(c),
        _ => unreachable!(),
    }
}
