use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, ChooseSpec, CombatState, DecisionMaker, Effect,
    LegalAction, StackEntry, Step, Target, TriggerQueue, Until,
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
    all: bool,
    reverse: bool,
    word: Option<&'static str>,
    choice: Option<ObjectId>,
    target: Option<Target>,
    decline: bool,
    number: Option<u32>,
}
impl DecisionMaker for Pick {
    fn decide_counters(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::CountersContext,
    ) -> Vec<(CounterType, u32)> {
        if self.word == Some("vigilance") {
            assert!(c.available_counters.iter().any(|&(kind, n)| kind == CounterType::Vigilance && n > 0));
            return vec![(CounterType::Vigilance, 1)];
        }
        Vec::new()
    }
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
        if self.all && c.max.unwrap_or(2) > 1 {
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
use ironsmith::{ObjectKind, static_abilities::StaticAbilityId as K};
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
use ironsmith::{CastingMethod, ColorSet, StaticAbility};
fn start(g: &mut GameState, x: ObjectId, trig: bool, i: usize, ts: &[ObjectId]) {
    let mut e = ability(g, x, trig, i);
    e.targets = ts.iter().copied().map(Target::Object).collect();
    g.push_to_stack(e);
}
fn attach(g: &mut GameState, x: ObjectId, y: ObjectId) {
    assert!(g.attach_object_to_target(x, AttachmentTarget::Object(y)));
    g.refresh_continuous_state().unwrap();
}
fn upkeep(g: &mut GameState, x: ObjectId, n: usize) {
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    g.mark_upkeep_began(A);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    stack(g, q, x, n, None);
}
fn energy(g: &GameState) -> u32 {
    g.player(A).unwrap().counter_count(CounterType::Energy)
}
fn attackers_ready(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    for &x in ids {
        g.remove_summoning_sickness(x);
    }
    attack(g, ids)
}
fn early(c: &Case) {
    for flag in [false, true] {
        let mut g = game();
        match c.id {
            587 | 595 => {
                let ad = permanent(&mut g, c);
                if c.id == 587 {
                    let y = add(&mut g, "Hill Giant", B);
                    let z = add(&mut g, BEAR, B);
                    let x = simple(&mut g, &d("Oblivion Ring"), &[]);
                    let q = pending(&mut g);
                    stack(&mut g, q, x, 1, Some(Target::Object(y)));
                    let id = g.stack[0].target_id();
                    start(&mut g, ad, false, 0, &[id]);
                    resolve(&mut g, pick(z));
                    assert_eq!(g.stack.len(), 2);
                    pop(&mut g);
                    pop(&mut g);
                    assert!(!g.battlefield.contains(&y) && !g.battlefield.contains(&z));
                    assert_eq!(g.exile.len(), 2);
                    out(&mut g, x);
                    put(&mut g, x, 1);
                    pop(&mut g);
                    assert_eq!(
                        g.battlefield
                            .iter()
                            .filter(|&&id| g.object(id).unwrap().owner == B)
                            .count(),
                        2
                    );
                } else {
                    let watcher = add(&mut g, "Harsh Mentor", B);
                    let x = add(&mut g, "Jayemdae Tome", A);
                    fill(&mut g, A, LIB, 3);
                    activate(&mut g, x, 0, "4", None);
                    assert_eq!(g.stack.len(), 2);
                    assert_eq!(g.stack.last().unwrap().object_id, watcher);
                    pop(&mut g);
                    assert_eq!(g.player(A).unwrap().life, 18);
                    let id = g.stack[0].target_id();
                    start(&mut g, ad, false, 0, &[id]);
                    pop(&mut g);
                    assert_eq!(g.stack.len(), 2);
                    put(&mut g, watcher, 0);
                    pop(&mut g);
                    pop(&mut g);
                    assert_eq!(g.player(A).unwrap().hand.len(), 2);
                }
            }
            979 | 980 => {
                let x = permanent(&mut g, c);
                let y = add(&mut g, "Serra Angel", B);
                g.add_player_counters_with_source(A, CounterType::Energy, 2, Some(x), Some(A))
                    .unwrap();
                let q = attackers_ready(&mut g, &[x]);
                stack(&mut g, q, x, 1, Some(Target::Object(y)));
                assert_eq!(g.turn.step, Some(Step::DeclareAttackers));
                if flag {
                    out(&mut g, y);
                }
                pop(&mut g);
                assert_eq!(energy(&g), if flag { 2 } else { 0 });
                assert_eq!(g.counter_count(x, P), u32::from(!flag));
                if !flag {
                    assert!(g.is_tapped(y));
                    let mut cs = g.combat.clone().unwrap();
                    assert!(
                        ironsmith::combat_state::declare_blockers(&g, &mut cs, vec![(y, x)])
                            .is_err()
                    );
                }
            }
            1017 | 1018 => {
                let module = add(&mut g, "Fabrication Module", A);
                let y = bear(&mut g);
                if flag {
                    bear(&mut g);
                }
                let n = 2 + u32::from(flag);
                let x = entry(&mut g, c, None);
                pop(&mut g);
                assert_eq!(energy(&g), n);
                let q = pending(&mut g);
                stack(&mut g, q, module, 1, Some(Target::Object(y)));
                pop(&mut g);
                assert_eq!(g.counter_count(y, P), 1);
                attackers(&mut g, x, &[x]);
                pop(&mut g);
                assert_eq!(energy(&g), n * 2);
            }
            1053 | 1054 => {
                for d in &c.faces {
                    g.register_linked_face_definition(d);
                }
                let x = permanent(&mut g, c);
                let y = add(
                    &mut g,
                    if c.id == 1054 && flag {
                        "Darksteel Myr"
                    } else {
                        "Sol Ring"
                    },
                    B,
                );
                g.push_to_stack(StackEntry::ability(
                    x,
                    A,
                    vec![Effect::transform(ChooseSpec::Source)],
                ));
                pop(&mut g);
                assert_eq!(g.transform_count(x), 1);
                let q = pending(&mut g);
                stack(&mut g, q, x, 1, Some(Target::Object(y)));
                assert_eq!(g.stack[0].targets, vec![Target::Object(y)]);
                resolve(
                    &mut g,
                    Pick {
                        decline: !flag,
                        ..Default::default()
                    },
                );
                let destroyed = flag && c.id == 1053;
                assert_eq!(g.battlefield.contains(&y), !destroyed);
                assert_eq!(g.player(B).unwrap().life, if destroyed { 17 } else { 20 });
            }
            1055 => {
                let x = simple(&mut g, &c.def, &[]);
                let y = add(&mut g, BEAR, B);
                upkeep(&mut g, x, 1);
                assert_eq!(g.stack[0].targets, vec![Target::Object(y)]);
                pop(&mut g);
                assert_eq!(g.counter_count(y, P), 1);
                assert_eq!(g.counter_count(x, P), 2);
            }
            1148 => {
                let s = permanent(&mut g, c);
                g.add_counters(s, CounterType::Vigilance, 1).unwrap();
                let x = simple(&mut g, &d(BEAR), &[]);
                put(&mut g, s, 1);
                resolve(
                    &mut g,
                    Pick {
                        word: Some("vigilance"),
                        decline: flag,
                        ..Default::default()
                    },
                );
                assert_eq!(g.counter_count(x, CounterType::Vigilance), u32::from(!flag));
                assert_eq!(g.counter_count(s, CounterType::Vigilance), u32::from(flag));
            }
            1159 => {
                let x = permanent(&mut g, c);
                let y = bear(&mut g);
                let z = add(&mut g, BEAR, B);
                for v in [y, z] {
                    g.tap(v);
                }
                g.turn.phase = if flag {
                    Phase::NextMain
                } else {
                    Phase::FirstMain
                };
                activate(&mut g, x, 0, "3rr", None);
                pop(&mut g);
                assert!(!g.is_tapped(y));
                assert!(g.is_tapped(z));
            }
            1160 => {
                let x = permanent(&mut g, c);
                let y = bear(&mut g);
                let z = bear(&mut g);
                attach(&mut g, x, y);
                step(&mut g, x, Step::End, None);
                if flag {
                    attach(&mut g, x, z);
                }
                pop(&mut g);
                assert!(!g.battlefield.contains(&y));
                assert!(g.battlefield.contains(&z));
            }
            1176 => {
                let x = add(&mut g, "Benalish Cavalry", A);
                let y = add(&mut g, "Hill Giant", B);
                if flag {
                    let a = permanent(&mut g, c);
                    attach(&mut g, a, x);
                }
                begin(&mut g, x);
                let q = block(&mut g, &[(y, x)]);
                let n = 1 + usize::from(flag);
                stack(&mut g, q, x, n, None);
                for _ in 0..n {
                    pop(&mut g);
                }
                pt(&mut g, y, 3 - n as i32, 3 - n as i32);
            }
            1178 => {
                let a = permanent(&mut g, c);
                let b = permanent(&mut g, c);
                let x = bear(&mut g);
                let y = bear(&mut g);
                start(&mut g, a, false, 1, &[x, y]);
                if flag {
                    out(&mut g, b);
                }
                pop(&mut g);
                for t in [x, y] {
                    assert!(g.current_has_static_ability_id(t, K::Haste));
                }
            }
            1204 => {
                let x = add(&mut g, "Hill Giant", A);
                let y = add(&mut g, BEAR, B);
                let a = permanent(&mut g, c);
                attach(&mut g, a, x);
                begin(&mut g, x);
                block(&mut g, &[(y, x)]);
                if flag {
                    activate(&mut g, a, 0, "2u", None);
                    pop(&mut g);
                }
                hit(&mut g, false);
                assert_eq!(g.damage_on(y), if flag { 3 } else { 0 });
                assert_eq!(g.damage_on(x), 2);
            }
            1220 => {
                let x = permanent(&mut g, c);
                let y = permanent(&mut g, c);
                let mut q = TriggerQueue::new();
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                let mut co = CombatState::default();
                for v in [x, y] {
                    g.remove_summoning_sickness(v);
                }
                let ds = [x, y].map(|creature| AttackerDeclaration {
                    creature,
                    target: AttackTarget::Player(B),
                });
                ironsmith::game_loop::apply_attacker_declarations_with_dm(
                    &mut g,
                    &mut co,
                    &mut q,
                    &ds,
                    &mut Pick::default(),
                )
                .unwrap();
                g.combat = Some(co);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Pick::default()).unwrap();
                assert!(g.is_tapped(x) && g.is_tapped(y));
                for _ in 0..6 {
                    if g.stack.is_empty() {
                        break;
                    }
                    pop(&mut g);
                    let mut q = pending(&mut g);
                    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Pick::default()).unwrap();
                }
                assert!(!g.is_tapped(x) && !g.is_tapped(y));
            }
            1239 => {
                fill(&mut g, B, Zone::Hand, if flag { 1 } else { 3 });
                let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
                let mut e = StackEntry::new(s, A).with_targets(vec![Target::Player(B)]);
                e.chosen_modes = Some(vec![1]);
                g.push_to_stack(e);
                pop(&mut g);
                assert_eq!(g.exile.len(), if flag { 1 } else { 2 });
                assert_eq!(g.player(B).unwrap().hand.len(), usize::from(!flag));
            }
            1264 => {
                let y = bear(&mut g);
                let a = add(&mut g, "Pacifism", A);
                let b = add(&mut g, "Bonesplitter", A);
                attach(&mut g, a, y);
                attach(&mut g, b, y);
                g.add_counters(y, P, 2).unwrap();
                let key = g.object(y).unwrap().stable_id;
                let x = permanent(&mut g, c);
                g.add_counters(x, CounterType::Quest, 4).unwrap();
                step(&mut g, x, Step::End, Some(y));
                pop(&mut g);
                sba(&mut g);
                let z = g.find_object_by_stable_id(key).unwrap();
                assert_ne!(z, y);
                assert!(g.battlefield.contains(&z));
                assert_eq!(g.counter_count(z, P), 0);
                assert!(g.battlefield.contains(&b) && g.object(b).unwrap().attached_to.is_none());
                assert!(!g.battlefield.contains(&a));
            }
            1285..=1287 => {
                let x = permanent(&mut g, c);
                let y = add(&mut g, "Hill Giant", B);
                if c.id == 1285 {
                    change(
                        &mut g,
                        x,
                        Modification::AddAbility(StaticAbility::protection(
                            ironsmith_core::ProtectionFrom::Color(ColorSet::GREEN),
                        )),
                    );
                }
                begin(&mut g, x);
                let q = block(&mut g, &[(y, x)]);
                stack(&mut g, q, x, 1, None);
                assert_eq!(g.current_colors(y), Some(ColorSet::RED));
                pop(&mut g);
                assert_eq!(g.current_colors(y), Some(ColorSet::GREEN));
                if c.id == 1287 {
                    out(&mut g, x);
                    ironsmith::turn::execute_cleanup_step(&mut g);
                    g.refresh_continuous_state().unwrap();
                    assert_eq!(g.current_colors(y), Some(ColorSet::GREEN));
                } else {
                    hit(&mut g, false);
                    assert_eq!(g.damage_on(x), if c.id == 1285 { 0 } else { 3 });
                }
            }
            _ => unreachable!(),
        }
    }
}
fn walkers(c: &Case) {
    for flag in [false, true] {
        let mut g = game();
        let s = permanent(&mut g, c);
        match c.id {
            1291 => {
                let x = add(&mut g, "Ajani's Sunstriker", A);
                let y = add(&mut g, "Ajani's Sunstriker", A);
                let initial = g.counter_count(s, CounterType::Loyalty);
                attackers_ready(&mut g, &[x, y]);
                let q = hit(&mut g, false);
                stack(&mut g, q, s, 2, None);
                pop(&mut g);
                pop(&mut g);
                assert_eq!(g.counter_count(s, CounterType::Loyalty), initial + 2);
                assert_eq!(g.player(A).unwrap().life, 24);
            }
            1295 => {
                start(&mut g, s, false, 2, &[]);
                pop(&mut g);
                add(&mut g, "Dictate of the Twin Gods", B);
                let x = g.create_object_from_definition(&d("Lightning Bolt"), B, Zone::Stack);
                g.push_to_stack(StackEntry::new(x, B).with_targets(vec![Target::Player(A)]));
                resolve(&mut g, word(if flag { "dictate" } else { "ajani" }));
                assert_eq!(g.player(A).unwrap().life, if flag { 19 } else { 18 });
            }
            1302 => {
                let y = add(&mut g, "Forest", B);
                if flag {
                    g.tap(y);
                }
                start(&mut g, s, false, 0, &[y]);
                pop(&mut g);
                assert_eq!(g.is_tapped(y), flag);
                g.tap(y);
                let z = add(&mut g, "Forest", B);
                g.tap(z);
                g.turn.active_player = B;
                g.turn.turn_number += 1;
                g.turn.phase = Phase::Beginning;
                g.turn.step = Some(Step::Untap);
                ironsmith::turn::execute_untap_step(&mut g);
                assert!(g.is_tapped(y));
                assert!(!g.is_tapped(z));
            }
            1303 => {
                let x = bear(&mut g);
                let y = add(&mut g, "Hill Giant", A);
                attackers_ready(&mut g, &[x, y]);
                start(&mut g, s, false, 0, &[]);
                assert!(g.stack[0].targets.is_empty());
                resolve(&mut g, pick(if flag { x } else { y }));
                hit(&mut g, false);
                assert_eq!(g.player(B).unwrap().life, if flag { 17 } else { 18 });
            }
            1347 | 1349 => {
                let y = if c.id == 1349 {
                    Some(add(&mut g, "Gladecover Scout", B))
                } else {
                    None
                };
                let a = give(&mut g, "Pacifism", LIB);
                let k = g.object(a).unwrap().stable_id;
                let b = give(&mut g, BEAR, LIB);
                let kb = g.object(b).unwrap().stable_id;
                start(&mut g, s, false, 2, &[]);
                resolve(
                    &mut g,
                    Pick {
                        all: true,
                        choice: y,
                        ..Default::default()
                    },
                );
                let aura = g.object(g.find_object_by_stable_id(k).unwrap()).unwrap();
                let z = g.find_object_by_stable_id(kb).unwrap();
                assert!(g.battlefield.contains(&z));
                if let Some(y) = y {
                    assert_eq!(aura.attached_to, Some(AttachmentTarget::Object(y)));
                } else {
                    assert_eq!(aura.zone, LIB);
                }
            }
            1366 => {
                if flag {
                    animate(&mut g, s);
                }
                let y = bear(&mut g);
                let l = g.counter_count(s, CounterType::Loyalty);
                start(&mut g, s, false, 1, &[]);
                pop(&mut g);
                assert_eq!(g.counter_count(s, P), u32::from(flag));
                assert_eq!(g.counter_count(y, P), 1);
                assert_eq!(g.counter_count(s, CounterType::Loyalty), l);
            }
            1369 => {
                fill(&mut g, A, LIB, 2);
                let x = simple(&mut g, &d("Sol Ring"), &[]);
                if flag {
                    out(&mut g, x);
                }
                step(&mut g, s, Step::End, None);
                pop(&mut g);
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
                assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            }
            1456 | 1457 | 1458 => {
                let x = if c.id == 1458 {
                    add(
                        &mut g,
                        if flag {
                            "Alena, Kessig Trapper"
                        } else {
                            "Abdel Adrian, Gorion's Ward"
                        },
                        A,
                    )
                } else {
                    add(&mut g, "Ornithopter", A)
                };
                if c.id == 1456 {
                    change(&mut g, x, Modification::AddAbility(StaticAbility::flying()));
                }
                if c.id == 1457 {
                    change(&mut g, x, Modification::AddAbility(StaticAbility::haste()));
                }
                let (p, t) = stats(&g, x);
                combat(&mut g, s, None);
                pop(&mut g);
                let n = match c.id {
                    1456 => 1,
                    1457 => 2,
                    _ if flag => 2,
                    _ => 0,
                };
                pt(&mut g, x, p + n, t + n);
            }
            1467 => {
                let y = permanent(&mut g, c);
                let a = bear(&mut g);
                let b = add(&mut g, "Ornithopter", A);
                for x in [s, y, a, b] {
                    g.remove_summoning_sickness(x);
                }
                g.refresh_continuous_state().unwrap();
                for x in [s, y, a, b] {
                    assert_eq!(ironsmith::can_attack(g.object(x).unwrap(), &g), x != a);
                }
            }
            1485 => {
                let second = permanent(&mut g, c);
                let y = bear(&mut g);
                fill(&mut g, A, LIB, 6);
                let original = g.player(A).unwrap().library.clone();
                for source in [s, second].into_iter().take(if flag { 2 } else { 1 }) {
                    let e = ability(&g, source, false, 0).with_x(2);
                    g.push_to_stack(e);
                    pop(&mut g);
                }
                simple(&mut g, &d("Defiant Strike"), &[y]);
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
                let lib = &g.player(A).unwrap().library;
                assert_eq!(lib.len(), 5);
                // X = 2, so each replacement puts one additional card on the bottom.
                assert_eq!(lib.last(), Some(&original[if flag { 2 } else { 3 }]));
            }
            1487 => {
                fill(&mut g, A, LIB, 8);
                simple(&mut g, &d("Concentrate"), &[]);
                put(&mut g, s, 1);
                pop(&mut g);
                let before = stats(&g, s);
                if flag {
                    out(&mut g, s);
                }
                simple(&mut g, &d("Concentrate"), &[]);
                put(&mut g, s, usize::from(!flag));
                if !flag {
                    pop(&mut g);
                    pt(&mut g, s, before.0 + 6, before.1 + 6);
                }
            }
            1518 => {
                let x = give(&mut g, BEAR, Zone::Hand);
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::BeginCombat);
                fund(&mut g, "1g");
                assert!(!can(&g, x));
                activate(&mut g, s, 1, "gu", None);
                pop(&mut g);
                assert!(can(&g, x));
            }
            1533 => {
                let x = g.create_object_from_definition(
                    &CardDefinitionBuilder::new(CardId::new(), "Witness")
                        .card_types(vec![CardType::Artifact, CardType::Enchantment])
                        .mana_cost(ironsmith::ManaCost::from_pips(vec![vec![
                            ironsmith::ManaSymbol::Generic(1),
                        ]]))
                        .build(),
                    A,
                    Zone::Hand,
                );
                fund(&mut g, "1");
                let a = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
                    .unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                assert_eq!(g.stack.len(), 2);
                pop(&mut g);
                assert_eq!(
                    g.battlefield
                        .iter()
                        .filter(|&&id| g.object(id).unwrap().kind == ObjectKind::Token)
                        .count(),
                    1
                );
            }
            1536 | 1540 => {
                g.remove_summoning_sickness(s);
                let low = simple(&mut g, &d(BEAR), &[]);
                let v = simple(&mut g, &d("Bomat Bazaar Barge"), &[]);
                let _ = pending(&mut g);
                animate(&mut g, v);
                boost(&mut g, v);
                if c.id == 1540 {
                    out(&mut g, v);
                }
                let a = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==s))
                    .unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                assert_eq!(
                    g.player(A).unwrap().mana_pool.total(),
                    if c.id == 1540 { 2 } else { 6 }
                );
                assert_eq!(g.current_power(low), Some(2));
            }
            1546 => {
                let y = add(&mut g, "Serra Angel", A);
                step(&mut g, s, Step::End, None);
                if flag {
                    out(&mut g, y);
                }
                pop(&mut g);
                assert_eq!(g.player(A).unwrap().life, if flag { 21 } else { 22 });
            }
            1592 => {
                g.lose_life(A, 18);
                if flag {
                    simple(&mut g, &d("Murder"), &[s]);
                }
                let bolt = give(&mut g, "Earthquake", Zone::Stack);
                g.object_mut(bolt).unwrap().x_value = Some(4);
                g.push_to_stack(StackEntry::new(bolt, A).with_x(4));
                pop(&mut g);
                assert_eq!(g.player(A).unwrap().life, if flag { -2 } else { 1 });
            }
            _ => unreachable!(),
        }
    }
}
fn end(c: &Case) {
    for flag in [false, true] {
        let mut g = game();
        match c.id {
            1392 => {
                let x = g.create_object_from_definition(&c.def, A, GY);
                let key = g.object(x).unwrap().stable_id;
                let land = give(&mut g, "Forest", Zone::Hand);
                let src = g.new_object_id();
                g.push_to_stack(StackEntry::ability(
                    src,
                    A,
                    vec![Effect::move_to_zone(
                        ChooseSpec::SpecificObject(land),
                        BF,
                        false,
                    )],
                ));
                pop(&mut g);
                put(&mut g, x, 1);
                if flag {
                    out(&mut g, x);
                }
                fund(&mut g, "4rr");
                pop(&mut g);
                let y = g.find_object_by_stable_id(key).unwrap();
                assert_eq!(
                    g.object(y).unwrap().zone,
                    if flag { Zone::Exile } else { BF }
                );
            }
            1452 => {
                let x = bear(&mut g);
                choice(&mut g, c, 1, &[], Pick::default());
                for n in [
                    "Lightning Bolt",
                    "Giant Growth",
                    "Unsummon",
                    "Murder",
                    "Swords to Plowshares",
                ] {
                    let d = d(n);
                    let y = g.create_object_from_definition(&d, B, Zone::Stack);
                    let r =
                        ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                            &g,
                            d.spell_effect.as_ref().unwrap(),
                            B,
                            Some(y),
                            None,
                        );
                    assert!(!r[0].legal_targets.contains(&Target::Object(x)));
                }
            }
            1455 => {
                let x = g.create_object_from_definition(&c.def, A, Zone::Command);
                let key = g.object(x).unwrap().stable_id;
                g.set_as_commander(x, A);
                let id = g.commander_identity(x).unwrap();
                if flag {
                    g.record_commander_cast_from_command_zone_by(x, A);
                }
                fund(&mut g, if flag { "4" } else { "2" });
                let option = |g: &GameState| {
                    ironsmith::decision::compute_commander_actions(g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method:CastingMethod::FaceDown,..} if *spell_id==x))
                };
                assert!(option(&g).is_none());
                fund(&mut g, "1");
                let a = option(&g).expect("face-down commander cast including tax");
                act(&mut g, A, a, &mut First).unwrap();
                pop(&mut g);
                let y = g.find_object_by_stable_id(key).unwrap();
                assert!(g.is_face_down(y));
                begin(&mut g, y);
                hit(&mut g, false);
                assert_eq!(g.player(B).unwrap().commander_damage_from(id), 2);
            }
            1473 => {
                let x = permanent(&mut g, c);
                let key = g.object(x).unwrap().stable_id;
                if flag {
                    change(&mut g, x, Modification::ChangeController(B));
                }
                simple(&mut g, &d("Murder"), &[x]);
                put(&mut g, x, 1);
                pop(&mut g);
                let y = g.find_object_by_stable_id(key).unwrap();
                assert!(g.player(A).unwrap().library.contains(&y));
                assert!(g.player(B).unwrap().library.is_empty());
            }
            1502 => {
                let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
                let k = g.object(x).unwrap().stable_id;
                g.push_to_stack(StackEntry::new(x, A));
                if flag {
                    simple(&mut g, &d("Counterspell"), &[x]);
                } else {
                    pop(&mut g);
                }
                assert_eq!(
                    g.object(g.find_object_by_stable_id(k).unwrap())
                        .unwrap()
                        .zone,
                    if flag { GY } else { Zone::Exile }
                );
            }
            1563 => {
                let x = bear(&mut g);
                let a = simple(&mut g, &d("Pacifism"), &[x]);
                let b = simple(&mut g, &c.def, &[x]);
                sba(&mut g);
                assert!(g.current_has_static_ability_id(x, K::Shroud));
                for y in [a, b] {
                    assert_eq!(
                        g.object(y).unwrap().attached_to,
                        Some(AttachmentTarget::Object(x))
                    );
                }
            }
            1598 => {
                let x = g.create_object_from_definition(&c.def, A, GY);
                bear(&mut g);
                fill(&mut g, A, Zone::Hand, 1);
                fund(&mut g, "7bbb");
                assert!(can(&g, x));
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::BeginCombat);
                assert!(!can(&g, x));
            }
            1634 => {
                for n in 0..=2 {
                    let mut h = g.clone();
                    let x = permanent(&mut h, c);
                    for i in 0..n {
                        let y = give(
                            &mut h,
                            if i == 1 && flag { BEAR } else { "Forest" },
                            Zone::Exile,
                        );
                        h.add_exiled_with_source_link(x, y);
                    }
                    // Enqueue the actual chapter. A synthetic StackEntry
                    // containing only the program drops the condition.
                    h.add_counters(x, CounterType::Lore, 3).unwrap();
                    h.take_pending_trigger_events();
                    let mut q = TriggerQueue::new();
                    ironsmith::game_loop::add_lore_counters_and_check_chapters(&mut h, x, 1, &mut q).unwrap();
                    put_triggers_on_stack_with_dm(&mut h, &mut q, &mut First).unwrap();
                    if !(flag && n == 2) {
                        assert_eq!(h.stack.len(), 1);
                    }
                    if !h.stack.is_empty() {
                        pop(&mut h);
                    }
                    assert!(h.stack.is_empty());
                    assert_eq!(
                        h.player(A).unwrap().life,
                        if flag && n == 2 { 20 } else { 30 }
                    );
                }
            }
            1636..=1639 => {
                let x = simple(&mut g, &c.def, &[]);
                let key = g.object(x).unwrap().stable_id;
                assert_eq!(g.object(x).unwrap().zone, Zone::Exile);
                assert_eq!(g.counter_count(x, CounterType::Scream), 2);
                assert!(g.stack.is_empty());
                upkeep(&mut g, x, 1);
                pop(&mut g);
                assert_eq!(g.counter_count(x, CounterType::Scream), 1);
                if c.id == 1637 && flag {
                    g.remove_counters(x, CounterType::Scream, 1, None, None);
                    upkeep(&mut g, x, 0);
                } else {
                    g.turn.turn_number += 1;
                    upkeep(&mut g, x, 1);
                    let y = bear(&mut g);
                    let z = add(&mut g, "Hill Giant", B);
                    let keys = [
                        g.object(y).unwrap().stable_id,
                        g.object(z).unwrap().stable_id,
                    ];
                    for t in [y, z] {
                        g.move_object_by_effect(t, GY).unwrap();
                    }
                    pop(&mut g);
                    for (k, p) in keys.into_iter().zip([A, B]) {
                        let id = g.find_object_by_stable_id(k).unwrap();
                        assert!(g.battlefield.contains(&id));
                        assert_eq!(g.current_controller(id).unwrap(), p);
                    }
                    assert_eq!(
                        g.object(g.find_object_by_stable_id(key).unwrap())
                            .unwrap()
                            .zone,
                        GY
                    );
                }
            }
            1643 => {
                let x = add(&mut g, "Darksteel Myr", A);
                let y = add(&mut g, BEAR, B);
                change(
                    &mut g,
                    y,
                    Modification::AddAbility(StaticAbility::indestructible()),
                );
                simple(&mut g, &c.def, &[]);
                assert!(g.battlefield.contains(&x));
                assert!(!g.battlefield.contains(&y));
                assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
            }
            _ => unreachable!(),
        }
    }
}
fn draft(c: &Case) {
    use super::limited::{basic, pick, start, step};
    let mut d = start(
        vec![c.def.clone(), basic(), basic()],
        vec![basic(), basic(), basic()],
    );
    step(&mut d);
    assert!(d.drafted_view(A, A)[0].face_up);
    assert!(c.def.abilities.iter().any(|a|matches!(&a.kind,AbilityKind::Static(s) if s.draft_rule().is_some_and(|r|r.draft_actions().any(|a|a==ironsmith_core::DraftAction::DraftWholeBoosterPack)))));
    let mut all = pick(&d, A);
    all.card_ids = d.current_pack_view(A, A).iter().map(|x| x.id).collect();
    assert!(all.card_ids.len() > 1);
    let other = pick(&d, B);
    assert!(
        d.draft_step(vec![all, other]).is_err(),
        "implemented draft-pack action needs full second-use test"
    );
}
fn search(c: &Case) {
    struct Observe(ObjectId, ObjectId, Vec<ObjectId>, bool);
    impl DecisionMaker for Observe {
        fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
            if c.description == "Choose zones to search" {
                return c
                    .options
                    .iter()
                    .filter(|v| v.legal)
                    .map(|v| v.index)
                    .collect();
            }
            First.decide_options(g, c)
        }
        fn decide_boolean(&mut self, _: &GameState, b: &BooleanContext) -> bool {
            b.can_accept
        }
        fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
            if c.candidates.iter().any(|v| v.legal && v.id == self.0) {
                return vec![self.0];
            }
            if c.candidates.iter().any(|v| v.legal && v.id == self.1) {
                let cards = g
                    .player(A)
                    .unwrap()
                    .library
                    .iter()
                    .copied()
                    .filter(|&x| x != self.0)
                    .collect::<Vec<_>>();
                assert_eq!(cards, self.2);
                self.3 = true;
                return vec![self.1];
            }
            First.decide_objects(g, c)
        }
    }
    let mut g = game();
    let y = bear(&mut g);
    let id = give(&mut g, "Village Rites", LIB);
    fill(&mut g, A, LIB, 10);
    let original = g
        .player(A)
        .unwrap()
        .library
        .iter()
        .copied()
        .filter(|&x| x != id)
        .collect();
    g.record_draft_noted_name(A, &c.name, "Village Rites");
    entry(&mut g, c, None);
    let mut dm = Observe(id, y, original, false);
    resolve_stack_entry_with(&mut g, &mut dm)
        .unwrap()
        .expect_complete();
    assert!(dm.3);
    assert!(!g.battlefield.contains(&y));
    assert_eq!(g.stack.len(), 1);
    assert_eq!(
        g.current_name(g.stack[0].object_id).as_deref(),
        Some("Village Rites")
    );
}
fn distribute(c: &Case) {
    struct Split(ObjectId, ObjectId, bool);
    impl DecisionMaker for Split {
        fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
            vec![Target::Object(self.0), Target::Object(self.1)]
        }
        fn decide_distribute(
            &mut self,
            _: &GameState,
            _: &ironsmith::decisions::context::DistributeContext,
        ) -> Vec<(Target, u32)> {
            self.2 = true;
            vec![(Target::Object(self.0), 1), (Target::Object(self.1), 2)]
        }
    }
    let mut g = game();
    let s = permanent(&mut g, c);
    let x = bear(&mut g);
    let y = bear(&mut g);
    let mut dm = Split(x, y, false);
    let a = action(&g, s, 0).unwrap();
    act(&mut g, A, a, &mut dm).unwrap();
    assert!(dm.2);
    assert_eq!(
        g.stack[0].target_distributions[0].allocations,
        vec![(Target::Object(x), 1), (Target::Object(y), 2)]
    );
    out(&mut g, x);
    pop(&mut g);
    assert_eq!(g.counter_count(y, P), 2);
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "early" => early(c),
        "walkers" => walkers(c),
        "end" => end(c),
        "unsupported:wholepack" => draft(c),
        "search" => search(c),
        "distribute" => distribute(c),
        _ => unreachable!(),
    }
}
