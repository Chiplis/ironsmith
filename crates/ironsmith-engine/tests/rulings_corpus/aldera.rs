use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, ChooseSpec, CombatState, DecisionMaker, Effect,
    LegalAction, StackEntry, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::{BlockerDeclaration, SelectFirstDecisionMaker as First},
    decisions::context::{
        BooleanContext, NumberContext, OrderContext, SelectObjectsContext, SelectOptionsContext,
        TargetsContext, TextInputContext,
    },
    game_loop::{
        apply_blocker_declarations, execute_combat_damage_step, generate_and_queue_step_triggers,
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
    reverse: bool,
    word: Option<&'static str>,
    choice: Option<ObjectId>,
    target: Option<Target>,
    decline: bool,
    number: Option<u32>,
}
impl DecisionMaker for Pick {
    fn decide_text(&mut self, _: &GameState, _: &TextInputContext) -> String {
        self.word.unwrap_or("Bear").to_owned()
    }
    fn decide_order(&mut self, _: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        let mut ids = c.items.iter().map(|v| v.0).collect::<Vec<_>>();
        if self.reverse {
            ids.reverse();
        }
        ids
    }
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
        if let Some(t) = self.target.clone()
            && c.requirements.len() == 1
            && c.requirements[0].legal_targets.contains(&t)
        {
            assert!(c.requirements[0].legal_targets.contains(&t));
            vec![t]
        } else {
            First.decide_targets(g, c)
        }
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(word) = self.word
            && let Some(v) = c
                .options
                .iter()
                .find(|v| v.legal && v.description.to_lowercase().contains(&word.to_lowercase()))
        {
            return vec![v.index];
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
fn animate(g: &mut GameState, x: ObjectId) {
    for m in [
        Modification::AddCardTypes(vec![CardType::Creature]),
        Modification::SetPowerToughness {
            power: 3.into(),
            toughness: 3.into(),
            sublayer: ironsmith::continuous::PtSublayer::Setting,
        },
    ] {
        let src = g.new_object_id();
        g.effect_store.continuous_effects.add_effect(
            ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
        );
    }
    g.refresh_continuous_state().unwrap();
    assert!(g.object_has_card_type(x, CardType::Creature));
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
fn typ(g: &mut GameState, x: ObjectId, t: Subtype) {
    change(g, x, Modification::AddSubtypes(vec![t]));
}
fn give(g: &mut GameState, n: &str, z: Zone) -> ObjectId {
    g.create_object_from_definition(&d(n), A, z)
}
fn stats(g: &GameState, x: ObjectId) -> (i32, i32) {
    (g.current_power(x).unwrap(), g.current_toughness(x).unwrap())
}
fn entry(g: &mut GameState, c: &Case, t: Option<ObjectId>) -> ObjectId {
    let x = play(g, &c.def, &[], Pick::default());
    let q = pending(g);
    stack(g, q, x, 1, t.map(Target::Object));
    x
}
fn combat(g: &mut GameState, x: ObjectId, t: Option<ObjectId>) {
    step(g, x, Step::BeginCombat, t)
}
fn attackers(g: &mut GameState, x: ObjectId, ids: &[ObjectId]) {
    for &id in ids {
        g.remove_summoning_sickness(id);
        g.untap(id);
    }
    let q = attack(g, ids);
    stack(g, q, x, 1, None);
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
fn harm(g: &mut GameState, x: ObjectId, y: ObjectId, n: i32) {
    g.push_to_stack(StackEntry::ability(
        x,
        A,
        vec![Effect::deal_damage(n, ChooseSpec::SpecificObject(y))],
    ));
    pop(g);
}
fn ability(g: &GameState, x: ObjectId, trigger: bool, n: usize) -> StackEntry {
    let (i, p) = g
        .current_abilities(x)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(t) if !trigger => Some((i, t.effects)),
            AbilityKind::Triggered(t) if trigger => Some((i, t.effects)),
            _ => None,
        })
        .nth(n)
        .unwrap();
    let obj = g.object(x).unwrap();
    StackEntry::ability(x, A, p)
        .with_ability_index(i)
        .with_source_info(obj.stable_id, obj.name.to_string())
}
use ironsmith::{ObjectKind, Supertype, static_abilities::StaticAbilityId as K};
const GY: Zone = Zone::Graveyard;
const LIB: Zone = Zone::Library;
fn pick(x: ObjectId) -> Pick {
    Pick {
        choice: Some(x),
        target: Some(Target::Object(x)),
        ..Default::default()
    }
}
fn word(n: &'static str) -> Pick {
    Pick {
        word: Some(n),
        ..Default::default()
    }
}
fn simple(g: &mut GameState, d: &CardDefinition, ts: &[ObjectId]) -> ObjectId {
    play(g, d, ts, Pick::default())
}
fn can(g: &GameState, x: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .any(|a| {
            matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x)
                || matches!(a,LegalAction::PlayLand{land_id} if *land_id==x)
        })
}
fn fill(g: &mut GameState, p: PlayerId, z: Zone, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&d("Island"), p, z);
    }
}
fn put(g: &mut GameState, x: ObjectId, n: usize) {
    let q = pending(g);
    stack(g, q, x, n, None);
}
fn choice(g: &mut GameState, c: &Case, mode: usize, ts: &[ObjectId], dm: Pick) {
    let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let mut e = StackEntry::new(s, A);
    e.chosen_modes = Some(vec![mode]);
    e.targets = ts.iter().copied().map(Target::Object).collect();
    let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        c.def.spell_effect.as_ref().unwrap(),
        A,
        Some(s),
        e.chosen_modes.as_deref(),
    );
    e.target_assignments =
        ironsmith::game_loop::build_target_assignments(&req, &e.targets, 0).unwrap();
    g.push_to_stack(e);
    resolve(g, dm);
}
fn core(c: &Case) {
    for flag in [false, true] {
        let mut g = game();
        match c.id {
            183 => {
                let x = creature(&mut g, "Switch", 9, 4);
                if flag {
                    simple(&mut g, &d("Disorient"), &[x]);
                }
                simple(&mut g, &c.def, &[x]);
                if !flag {
                    simple(&mut g, &d("Disorient"), &[x]);
                }
                pt(&mut g, x, 4, 2);
                ironsmith::turn::execute_cleanup_step(&mut g);
                pt(&mut g, x, 9, 4);
            }
            248 => {
                permanent(&mut g, c);
                for n in ["Forest", "Island", "Swamp"] {
                    give(&mut g, n, LIB);
                }
                let x = bear(&mut g);
                let before = g.player(A).unwrap().library.clone();
                play(
                    &mut g,
                    &d("Defiant Strike"),
                    &[x],
                    Pick {
                        word: Some("nonland"),
                        reverse: flag,
                        decline: false,
                        ..Default::default()
                    },
                );
                assert!(g.player(A).unwrap().hand.is_empty());
                assert_eq!(g.player(A).unwrap().library.len(), 3);
                for id in before.iter() {
                    assert!(g.player(A).unwrap().library.contains(id));
                }
            }
            272 | 360 | 744 => {
                if c.id == 272 {
                    add(&mut g, BEAR, B);
                }
                let s = entry(&mut g, c, None);
                let key = g.object(s).unwrap().stable_id;
                if c.id == 744 {
                    assert_eq!(g.stack[0].targets, vec![Target::Object(s)]);
                }
                pop(&mut g);
                assert!(g.battlefield.is_empty());
                assert_eq!(
                    g.object(g.find_object_by_stable_id(key).unwrap())
                        .unwrap()
                        .zone,
                    if c.id == 744 { Zone::Hand } else { GY }
                );
                if c.id == 272 {
                    assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
                }
            }
            321 => {
                let x = bear(&mut g);
                play(
                    &mut g,
                    &c.def,
                    &[x],
                    Pick {
                        decline: !flag,
                        ..Default::default()
                    },
                );
                assert_eq!(g.current_has_static_ability_id(x, K::Reach), flag);
            }
            339 => {
                let s = g.create_object_from_definition(&c.def, B, BF);
                fill(&mut g, A, LIB, 2);
                g.turn.phase = Phase::Beginning;
                g.turn.step = Some(Step::Draw);
                let mut q = TriggerQueue::new();
                generate_and_queue_step_triggers(&mut g, &mut q);
                stack(&mut g, q, s, 1, None);
                pop(&mut g);
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
                g.turn.phase = Phase::FirstMain;
                g.turn.step = None;
                for _ in 0..if flag { 7 } else { 6 } {
                    bear(&mut g);
                }
                let x = give(&mut g, "Argivian Phalanx", Zone::Hand);
                fund(&mut g, "w");
                assert_eq!(can(&g, x), flag);
            }
            359 => {
                if flag {
                    for p in [A, B] {
                        g.create_object_from_definition(&c.def, p, GY);
                    }
                }
                fill(&mut g, A, LIB, 5);
                simple(&mut g, &c.def, &[]);
                assert_eq!(g.player(A).unwrap().hand.len(), if flag { 3 } else { 1 });
            }
            393 => {
                for face in &c.faces {
                    g.register_linked_face_definition(face);
                }
                let x = permanent(&mut g, c);
                assert!(g.transform_permanent(x).unwrap());
                g.untap(x);
                activate(&mut g, x, 1, "2b", None);
                for p in [A, B] {
                    fill(&mut g, p, Zone::Hand, if flag { 3 } else { 1 });
                }
                pop(&mut g);
                assert_eq!(
                    g.current_name(x).as_deref(),
                    Some("Aclazotz, Deepest Betrayal")
                );
            }
            394 => {
                let s = permanent(&mut g, c);
                let y = add(
                    &mut g,
                    if flag { "Darksteel Myr" } else { "Ornithopter" },
                    B,
                );
                add(&mut g, "Rest in Peace", A);
                fill(&mut g, B, LIB, 1);
                let e = ability(&g, s, true, 0).with_targets(vec![Target::Object(y)]);
                g.push_to_stack(e);
                pop(&mut g);
                assert_eq!(g.player(B).unwrap().hand.len(), usize::from(!flag));
                assert_eq!(g.battlefield.contains(&y), flag);
                assert_eq!(g.objects_in_zone(Zone::Exile).len(), usize::from(!flag));
            }
            423 => {
                let sat = add(&mut g, "Satyr Firedancer", A);
                let w = add(&mut g, "Savannah Lions", A);
                let victim = bear(&mut g);
                let enemy = add(&mut g, BEAR, B);
                let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
                let mut e = StackEntry::new(s, A)
                    .with_targets(vec![Target::Object(victim), Target::Player(B)]);
                let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                    &g,
                    c.def.spell_effect.as_ref().unwrap(),
                    A,
                    Some(s),
                    None,
                );
                assert_eq!(
                    req.len(),
                    2,
                    "Acolyte’s Reward requires the protected creature and damage recipient"
                );
                // The declaration pass may enumerate the independently
                // targeted rider first. Bind each choice to its actual slot.
                if req[0].legal_targets.contains(&Target::Player(B)) {
                    e.targets.swap(0, 1);
                }
                e.target_assignments =
                    ironsmith::game_loop::build_target_assignments(&req, &e.targets, 0).unwrap();
                g.push_to_stack(e);
                pop(&mut g);
                harm(&mut g, w, victim, 1);
                assert_eq!(g.damage_on(victim), 0);
                assert_eq!(g.player(B).unwrap().life, 19);
                let q = pending(&mut g);
                stack(&mut g, q, sat, 1, Some(Target::Object(enemy)));
                pop(&mut g);
                assert_eq!(g.damage_on(enemy), 1);
            }
            477 => {
                let y = add(&mut g, "Sol Ring", B);
                let s = permanent(&mut g, c);
                let e = ability(&g, s, true, 1).with_targets(vec![Target::Object(y)]);
                g.push_to_stack(e);
                resolve(
                    &mut g,
                    Pick {
                        decline: !flag,
                        ..Default::default()
                    },
                );
                assert_eq!(g.battlefield.contains(&y), !flag);
                assert_eq!(g.current_controller(s).unwrap(), if flag { B } else { A });
            }
            490 | 491 => {
                let y = add(
                    &mut g,
                    if flag {
                        "Arcbound Worker"
                    } else {
                        "Elvish Visionary"
                    },
                    B,
                );
                g.move_object_by_effect(y, GY).unwrap();
                let dead = g.player(B).unwrap().graveyard[0];
                let copy = c.id == 490;
                let s = play(
                    &mut g,
                    &c.def,
                    &[],
                    if copy {
                        pick(dead)
                    } else {
                        Pick {
                            decline: true,
                            ..Default::default()
                        }
                    },
                );
                if copy {
                    assert_eq!(g.current_name(s), g.current_name(dead));
                    assert!(g.current_has_subtype(s, Subtype::Phyrexian));
                    if flag {
                        assert_eq!(g.counter_count(s, P), 1);
                    } else {
                        put(&mut g, s, 1);
                    }
                } else {
                    pt(&mut g, s, 0, 0);
                    let key = g.object(s).unwrap().stable_id;
                    sba(&mut g);
                    assert_eq!(
                        g.object(g.find_object_by_stable_id(key).unwrap())
                            .unwrap()
                            .zone,
                        GY
                    );
                }
            }
            500 | 501 => {
                let s = permanent(&mut g, c);
                g.add_counters(s, CounterType::Charge, 12).unwrap();
                g.refresh_continuous_state().unwrap();
                let host = add(&mut g, "Gladecover Scout", B);
                let y = add(&mut g, if c.id == 500 { "Pacifism" } else { "Sol Ring" }, A);
                if c.id == 500 {
                    let b = bear(&mut g);
                    assert!(g.attach_object_to_target(y, AttachmentTarget::Object(b)));
                }
                let e = ability(&g, s, false, 2).with_targets(vec![Target::Object(y)]);
                g.push_to_stack(e);
                resolve(&mut g, pick(host));
                sba(&mut g);
                let t = g
                    .battlefield
                    .iter()
                    .copied()
                    .find(|&t| g.object(t).unwrap().kind == ObjectKind::Token)
                    .unwrap();
                assert_eq!(g.current_name(t), g.current_name(y));
                assert!(g.current_has_supertype(t, Supertype::Legendary));
                assert!(g.battlefield.contains(&y));
                if c.id == 500 {
                    assert_eq!(
                        g.object(t).unwrap().attached_to,
                        Some(AttachmentTarget::Object(host))
                    );
                }
            }
            512 => {
                let x = add(&mut g, "Ornithopter", A);
                typ(&mut g, x, Subtype::Construct);
                let y = bear(&mut g);
                let s = play(
                    &mut g,
                    &c.def,
                    &[],
                    word(if flag { "Construct" } else { "Bear" }),
                );
                assert!(g.current_has_subtype(s, Subtype::Construct));
                assert_eq!(g.current_power(x), Some(i32::from(flag)));
                assert_eq!(g.current_power(y), Some(2 + i32::from(!flag)));
            }
            552 => {
                let s = permanent(&mut g, c);
                let p = give(&mut g, "Sailor of Means", GY);
                add(&mut g, "Glorious Anthem", A);
                combat(&mut g, s, Some(p));
                pop(&mut g);
                let x = g
                    .battlefield
                    .iter()
                    .copied()
                    .find(|&x| g.current_name(x).as_deref() == Some("Sailor of Means"))
                    .unwrap();
                if flag {
                    g.add_counters(x, P, 1).unwrap();
                }
                let n = 5 + i32::from(flag);
                pt(&mut g, x, n, n);
            }
            _ => unreachable!(),
        }
    }
}
fn appropriation(c: &Case) {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    let y = add(&mut g, BEAR, B);
    if c.id == 228 {
        let land = add(&mut g, "Forest", A);
        animate(&mut g, land);
        play(&mut g, &d("Cytoshape"), &[land], pick(y));
        assert!(!g.current_has_card_type(land, CardType::Land));
        let key = g.object(land).unwrap().stable_id;
        simple(&mut g, &c.def, &[land]);
        let id = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(g.object(id).unwrap().zone, Zone::Exile);
        assert!(g.current_has_card_type(id, CardType::Land));
        assert!(!can(&g, id));
        let z = give(&mut g, "Forest", Zone::Hand);
        assert!(can(&g, z));
    } else {
        let key = g.object(y).unwrap().stable_id;
        simple(&mut g, &c.def, &[y]);
        let id = g.find_object_by_stable_id(key).unwrap();
        fund(&mut g, "1g");
        assert!(can(&g, id));
        let mut h = g.clone();
        assert!(h.leave_game(B).unwrap());
        assert!(h.find_object_by_stable_id(key).is_none());
        let mut left = g.clone();
        assert!(left.leave_game(A).unwrap());
        assert_eq!(left.object(id).unwrap().zone, Zone::Exile);
        let a = ironsmith::compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
            .unwrap();
        act(&mut g, A, a, &mut First).unwrap();
        pop(&mut g);
        assert_eq!(
            g.current_controller(g.find_object_by_stable_id(key).unwrap())
                .unwrap(),
            A
        );
        assert!(g.leave_game(A).unwrap());
        assert_eq!(
            g.object(g.find_object_by_stable_id(key).unwrap())
                .unwrap()
                .zone,
            Zone::Exile
        );
    }
}
fn battles(c: &Case) {
    for flag in [false, true] {
        let mut g = game();
        match c.id {
            387 => {
                let s = permanent(&mut g, c);
                let x = creature(&mut g, "Dagger wielder", 2, 4);
                let y = add(&mut g, "Hill Giant", B);
                activate(&mut g, s, 0, "4", Some(x));
                pop(&mut g);
                begin(&mut g, x);
                block(&mut g, &[(y, x)]);
                if flag {
                    simple(&mut g, &d("Fog"), &[]);
                }
                let q = hit(&mut g, false);
                assert_eq!(g.damage_on(y), if flag { 0 } else { 2 });
                stack(&mut g, q, s, usize::from(!flag), None);
                if !flag {
                    pop(&mut g);
                }
                assert_eq!(g.battlefield.contains(&y), flag);
            }
            652 | 653 => {
                let x = add(&mut g, "Bomat Bazaar Barge", A);
                animate(&mut g, x);
                let y = g.create_object_from_definition(
                    &c.def,
                    A,
                    if c.id == 652 && flag { Zone::Hand } else { GY },
                );
                let key = g.object(y).unwrap().stable_id;
                begin(&mut g, x);
                let q = hit(&mut g, false);
                assert_eq!(g.player(B).unwrap().life, 17);
                if c.id == 652 && flag {
                    g.move_object_by_effect(y, GY).unwrap();
                    stack(&mut g, q, y, 0, None);
                } else {
                    stack(&mut g, q, y, 1, None);
                    if c.id == 653 && flag {
                        let o = g.move_object_by_effect(y, Zone::Exile).unwrap();
                        g.move_object_by_effect(o, GY).unwrap();
                    }
                    pop(&mut g);
                }
                assert_eq!(
                    g.object(g.find_object_by_stable_id(key).unwrap())
                        .unwrap()
                        .zone,
                    if flag { GY } else { Zone::Hand }
                );
            }
            660 => {
                let y = bear(&mut g);
                let x = entry(&mut g, c, Some(y));
                pop(&mut g);
                if flag {
                    out(&mut g, x);
                }
                simple(&mut g, &d("Wrath of God"), &[]);
                assert_eq!(g.battlefield.contains(&y), !flag);
                assert!(!g.battlefield.contains(&x));
            }
            663 => {
                let gear = permanent(&mut g, c);
                let x = add(&mut g, "Hill Giant", A);
                let y = bear(&mut g);
                let other = bear(&mut g);
                assert!(g.attach_object_to_target(gear, AttachmentTarget::Object(x)));
                g.remove_summoning_sickness(x);
                g.remove_summoning_sickness(y);
                let q = attack(&mut g, &[x, y]);
                stack(&mut g, q, x, 1, Some(Target::Object(y)));
                if flag {
                    assert!(g.attach_object_to_target(gear, AttachmentTarget::Object(other)));
                }
                pop(&mut g);
                assert_eq!(g.counter_count(y, P), 1);
                put(&mut g, gear, usize::from(!flag));
                if !flag {
                    pop(&mut g);
                }
                assert_eq!(g.counter_count(y, CounterType::Shield), u32::from(!flag));
            }
            689 => {
                let target = add(&mut g, "Footlight Fiend", B);
                g.tap(target);
                if flag {
                    add(&mut g, "Ornithopter", A);
                }
                simple(&mut g, &c.def, &[target]);
                assert_eq!(g.player(A).unwrap().life, 20 + i32::from(flag));
                let q = pending(&mut g);
                assert_eq!(q.entries.len(), 1);
            }
            690 => {
                let t = add(&mut g, "Ornithopter", A);
                let s = g.create_object_from_definition(&d("Banisher Priest"), B, Zone::Stack);
                let key = g.object(s).unwrap().stable_id;
                g.push_to_stack(StackEntry::new(s, B));
                pop(&mut g);
                let y = g.find_object_by_stable_id(key).unwrap();
                let q = pending(&mut g);
                stack(&mut g, q, y, 1, Some(Target::Object(t)));
                pop(&mut g);
                assert!(!g.battlefield.contains(&t));
                g.tap(y);
                simple(&mut g, &c.def, &[y]);
                assert_eq!(g.player(A).unwrap().life, 21);
            }
            715 => {
                let x = permanent(&mut g, c);
                let key = g.object(x).unwrap().stable_id;
                let y = add(&mut g, "Serra Angel", B);
                if flag {
                    g.add_counters(x, M, 1).unwrap();
                }
                activate(&mut g, x, 0, "", Some(y));
                assert_eq!(g.stack.len(), if flag { 1 } else { 2 });
                if !flag {
                    pop(&mut g);
                    let z = g.find_object_by_stable_id(key).unwrap();
                    assert!(g.battlefield.contains(&z));
                    assert_ne!(z, x);
                    assert_eq!(g.counter_count(z, M), 1);
                }
                pop(&mut g);
                assert_eq!(g.damage_on(y), if flag { 2 } else { 3 });
            }
            733 => {
                let x = bear(&mut g);
                let y = bear(&mut g);
                choice(&mut g, c, 1, &[x, y], pick(if flag { x } else { y }));
                assert!(g.is_tapped(x) && g.is_tapped(y));
                assert_eq!(g.counter_count(x, CounterType::Stun), u32::from(flag));
                assert_eq!(g.counter_count(y, CounterType::Stun), u32::from(!flag));
            }
            760 => {
                let s = permanent(&mut g, c);
                let x = simple(&mut g, &d(if flag { "Blastoderm" } else { BEAR }), &[]);
                put(&mut g, s, 1);
                assert!(g.stack[0].targets.is_empty());
                pop(&mut g);
                assert_eq!(g.damage_on(x), 2);
            }
            763 => {
                let x = add(&mut g, BEAR, B);
                let k = g.object(x).unwrap().stable_id;
                fill(&mut g, B, LIB, 1);
                play(
                    &mut g,
                    &c.def,
                    &[x],
                    word(if flag { "top" } else { "bottom" }),
                );
                assert_eq!(
                    g.player(B).unwrap().library[usize::from(flag)],
                    g.find_object_by_stable_id(k).unwrap()
                );
            }
            851 => {
                let x = bear(&mut g);
                let y = add(&mut g, "Kami of Ancient Law", B);
                choice(&mut g, c, usize::from(flag), &[], Pick::default());
                assert_eq!(g.is_tapped(x), flag);
                assert_eq!(g.is_tapped(y), !flag);
            }
            862 | 863 => {
                let s = g.create_object_from_definition(&d("Sprout"), B, Zone::Stack);
                g.push_to_stack(StackEntry::new(s, B));
                let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.push_to_stack(StackEntry::new(x, A).with_targets(vec![Target::Object(s)]));
                assert_eq!(g.player(A).unwrap().counter_count(CounterType::Energy), 0);
                resolve(
                    &mut g,
                    Pick {
                        number: Some(u32::from(flag)),
                        decline: false,
                        ..Default::default()
                    },
                );
                assert_eq!(
                    g.player(A).unwrap().counter_count(CounterType::Energy),
                    2 - u32::from(flag)
                );
                assert_eq!(g.stack.len(), usize::from(!flag));
                if !flag {
                    pop(&mut g);
                    assert_eq!(g.battlefield.len(), 1);
                }
            }
            897 => {
                let y = bear(&mut g);
                g.add_counters(y, P, 1).unwrap();
                g.mark_damage(y, 2);
                let x = entry(&mut g, c, None);
                resolve(
                    &mut g,
                    if flag {
                        pick(y)
                    } else {
                        Pick {
                            decline: true,
                            number: Some(0),
                            ..Default::default()
                        }
                    },
                );
                assert_eq!(g.counter_count(x, P), u32::from(flag));
                assert_eq!(g.damage_on(y), 2);
                sba(&mut g);
                assert_eq!(g.battlefield.contains(&y), !flag);
            }
            932 => {
                fill(&mut g, A, LIB, 3);
                let t = give(&mut g, BEAR, LIB);
                play(&mut g, &c.def, &[], pick(t));
                let y = g.battlefield[0];
                let z = play(&mut g, &d("Clone"), &[], pick(y));
                assert_eq!(g.current_name(z), g.current_name(y));
                step(&mut g, y, Step::End, None);
                pop(&mut g);
                assert!(!g.battlefield.contains(&y));
                assert!(g.battlefield.contains(&z));
            }
            945 => {
                let s = permanent(&mut g, c);
                animate(&mut g, s);
                g.add_player_counters_with_source(A, CounterType::Energy, 2, Some(s), Some(A))
                    .unwrap();
                for _ in 0..if flag { 2 } else { 1 } {
                    activate(&mut g, s, 0, "", None);
                    pop(&mut g);
                }
                begin(&mut g, s);
                hit(&mut g, false);
                assert_eq!(g.player(A).unwrap().life, 23);
                assert_eq!(g.player(B).unwrap().life, 17);
            }
            967 | 968 => {
                let x = bear(&mut g);
                let y = add(&mut g, "Hill Giant", A);
                let keys = [
                    g.object(x).unwrap().stable_id,
                    g.object(y).unwrap().stable_id,
                ];
                for v in [x, y] {
                    g.remove_summoning_sickness(v);
                }
                attack(&mut g, &[x, y]);
                fill(&mut g, A, LIB, 1);
                let marker = g.player(A).unwrap().library[0];
                let mut h = g.clone();
                for (state, rev) in [(&mut g, false), (&mut h, true)] {
                    play(
                        state,
                        &c.def,
                        &[],
                        Pick {
                            word: Some(if flag { "top" } else { "bottom" }),
                            reverse: rev,
                            ..Default::default()
                        },
                    );
                    let l = &state.player(A).unwrap().library;
                    assert_eq!(l.len(), 3);
                    assert_eq!(l[if flag { 0 } else { 2 }], marker);
                }
                if c.id == 967 {
                    let pos = |state: &GameState| {
                        state
                            .player(A)
                            .unwrap()
                            .library
                            .iter()
                            .position(|&v| state.object(v).unwrap().stable_id == keys[0])
                            .unwrap()
                    };
                    assert_ne!(pos(&g), pos(&h));
                }
            }
            _ => unreachable!(),
        }
    }
}
fn commander(c: &Case) {
    let mut g = game();
    g.set_commander_damage_loss_enabled(true);
    let d = CardDefinitionBuilder::new(CardId::new(), "Stolen leader")
        .supertypes(vec![Supertype::Legendary])
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(11, 11))
        .build();
    let id = g.create_object_from_definition(&d, B, BF);
    g.set_as_commander(id, B);
    let identity = g.commander_identity(id).unwrap();
    let key = g.object(id).unwrap().stable_id;
    g.record_commander_damage(B, id, 10);
    let old = g.move_object_by_effect(id, Zone::Hand).unwrap();
    let st = g.move_object_by_effect(old, Zone::Stack).unwrap();
    g.push_to_stack(StackEntry::new(st, B));
    simple(&mut g, &c.def, &[st]);
    pop(&mut g);
    let x = g.find_object_by_stable_id(key).unwrap();
    assert_eq!(g.current_controller(x).unwrap(), A);
    assert_eq!(g.object(x).unwrap().owner, B);
    if c.id == 939 {
        begin(&mut g, x);
        hit(&mut g, false);
        assert_eq!(g.player(B).unwrap().commander_damage_from(identity), 21);
        sba(&mut g);
        assert!(g.player(B).unwrap().has_lost);
    } else {
        struct Owner(bool);
        impl DecisionMaker for Owner {
            fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                assert_eq!(c.player, B);
                self.0 = true;
                true
            }
        }
        g.move_object_by_effect(x, GY).unwrap();
        let mut dm = Owner(false);
        apply_state_based_actions_with(&mut g, &mut dm).unwrap();
        assert!(dm.0);
        assert_eq!(
            g.object(g.find_object_by_stable_id(key).unwrap())
                .unwrap()
                .zone,
            Zone::Command
        );
    }
}
fn detail(c: &Case) {
    for flag in [false, true] {
        let mut g = game();
        match c.id {
            218 => {
                struct View(bool, bool);
                impl DecisionMaker for View {
                    fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
                        if c.player == B {
                            let hidden: Vec<_> = g
                                .objects_in_zone(Zone::Exile)
                                .into_iter()
                                .filter(|&x| g.is_face_down(x))
                                .collect();
                            assert_eq!(hidden.len(), 4);
                            for x in hidden {
                                for p in [A, B] {
                                    assert!(!g.can_player_look_at_face_down_exiled_card(x, p));
                                }
                            }
                            self.0 = true;
                        }
                        self.1
                    }
                    fn decide_options(
                        &mut self,
                        g: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        if c.player == B {
                            let hidden: Vec<_> = g
                                .objects_in_zone(Zone::Exile)
                                .into_iter()
                                .filter(|&x| g.is_face_down(x))
                                .collect();
                            assert_eq!(hidden.len(), 4);
                            for x in hidden {
                                for p in [A, B] {
                                    assert!(!g.can_player_look_at_face_down_exiled_card(x, p));
                                }
                            }
                            self.0 = true;
                        }
                        First.decide_options(g, c)
                    }
                }
                fill(&mut g, A, LIB, 8);
                let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.push_to_stack(StackEntry::new(s, A));
                let mut dm = View(false, flag);
                resolve_stack_entry_with(&mut g, &mut dm)
                    .unwrap()
                    .expect_complete();
                assert!(dm.0);
                assert_eq!(g.player(A).unwrap().graveyard.len(), 5);
            }
            458 => {
                struct Observe(usize);
                impl DecisionMaker for Observe {
                    fn decide_objects(
                        &mut self,
                        g: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        if c.player == B {
                            self.0 = c.min;
                        }
                        First.decide_objects(g, c)
                    }
                }
                fill(&mut g, B, Zone::Hand, 4);
                let x = simple(&mut g, &c.def, &[]);
                let q = pending(&mut g);
                stack(&mut g, q, x, 1, Some(Target::Player(B)));
                add(&mut g, "Soul Warden", A);
                if flag {
                    out(&mut g, x);
                }
                let mut dm = Observe(0);
                resolve_stack_entry_with(&mut g, &mut dm)
                    .unwrap()
                    .expect_complete();
                assert_eq!(dm.0, if flag { 1 } else { 2 });
                assert_eq!(g.player(B).unwrap().hand.len(), 3);
            }
            604 => {
                let s = permanent(&mut g, c);
                assert!(g.set_class_level(s, 3));
                add(&mut g, "Thorn of Amethyst", A);
                g.refresh_continuous_state().unwrap();
                let x = give(&mut g, "Think Twice", GY);
                fund(&mut g, if flag { "1u" } else { "u" });
                assert_eq!(can(&g, x), flag);
                assert_eq!(
                    ironsmith::UnifiedObjectSnapshot::from_object(g.object(x).unwrap(), &g)
                        .mana_value(),
                    2
                );
            }
            818 => {
                struct Order(bool, bool);
                impl DecisionMaker for Order {
                    fn decide_options(
                        &mut self,
                        g: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        let v: Vec<_> = c.options.iter().filter(|v| v.legal).collect();
                        if v.len() == 2 {
                            self.1 = true;
                            assert_eq!(c.player, A);
                            vec![v[usize::from(self.0)].index]
                        } else {
                            First.decide_options(g, c)
                        }
                    }
                }
                let s = permanent(&mut g, c);
                add(&mut g, "Winding Constrictor", A);
                g.refresh_continuous_state().unwrap();
                let mut values = vec![];
                for order in [flag, !flag] {
                    let mut h = g.clone();
                    let mut dm = Order(order, false);
                    h.add_player_counters_with_source_with_dm(
                        A,
                        CounterType::Energy,
                        1,
                        Some(s),
                        Some(A),
                        &mut dm,
                    )
                    .unwrap();
                    assert!(dm.1);
                    values.push(h.player(A).unwrap().counter_count(CounterType::Energy));
                }
                values.sort();
                assert_eq!(values, vec![3, 4]);
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "core" => core(c),
        "battles" => battles(c),
        "appropriation" => appropriation(c),
        "commander" => commander(c),
        "detail" => detail(c),
        _ => unreachable!(),
    }
}
