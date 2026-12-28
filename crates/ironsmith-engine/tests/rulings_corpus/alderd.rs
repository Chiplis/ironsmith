use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, CombatState, DecisionMaker, Effect,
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
        if c.description.contains("prevention shield")
            && let Some(y) = self.choice
            && let Some(n) = g.current_name(y)
        {
            return if c.description.ends_with(&n) {
                c.max
            } else {
                c.min
            };
        }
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
use ironsmith::ObjectKind;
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
use ironsmith::StaticAbility;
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
fn attackers_ready(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    for &x in ids {
        g.remove_summoning_sickness(x);
    }
    attack(g, ids)
}
use Target::{Object as O, Player as Pl};
use Zone::Hand;
use ironsmith::{ChooseSpec, Subtype};
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ObjectKind::Token)
        .collect()
}
fn all(g: &mut GameState) {
    for _ in 0..16 {
        if g.stack.is_empty() {
            break;
        }
        pop(g);
    }
    assert!(g.stack.is_empty());
}
fn queue(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut Pick::default()).unwrap();
}
fn leave(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, GY).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn angel(c: &Case) {
    let g = &mut game();
    match c.id {
        2398 => {
            // Marshal grants vigilance, not a triggered ability. Use a second lieutenant
            // to exercise the same commander's loss after both bonuses have applied.
            let x = permanent(g, c);
            let leader = add(g, "Isamaru, Hound of Konda", A);
            g.set_as_commander(leader, A);
            let y = add(g, "Tyrant's Familiar", A);
            let z = add(g, "Craw Wurm", B);
            let q = attackers_ready(g, &[x, y]);
            stack(g, q, y, 1, Some(O(z)));
            assert!(!g.is_tapped(y));
            out(g, leader);
            assert!(!g.object_has_ability(y, &StaticAbility::vigilance()));
            pop(g);
            assert_eq!(g.damage_on(z), 7);
        }
        2404 | 2405 => {
            let x = permanent(g, c);
            let y = add(g, "Soul Warden", A);
            g.refresh_continuous_state().unwrap();
            assert!(g.object_has_ability(x, &StaticAbility::indestructible()));
            if c.id == 2404 {
                simple(g, &d("Wrath of God"), &[]);
                sba(g);
                assert!(!g.battlefield.contains(&y) && g.battlefield.contains(&x));
            } else {
                g.mark_damage(x, 6);
                sba(g);
                assert_eq!(g.damage_on(x), 6);
                out(g, y);
                sba(g);
                assert!(!g.battlefield.contains(&x));
            }
        }
        2414 => {
            let x = permanent(g, c);
            combat(g, x, None);
            assert!(!g.object_has_ability(x, &StaticAbility::vigilance()));
            let mut h = g.clone();
            resolve(&mut h, word("lifelink"));
            assert!(h.object_has_ability(x, &StaticAbility::lifelink()));
            resolve(g, word("vigilance"));
            begin(g, x);
            assert!(!g.is_tapped(x));
        }
        2420 => {
            let s = g.create_object_from_definition(&c.def, A, Hand);
            fund(g, "3br");
            assert!(!can(g, s));
            let y = bear(g);
            assert!(can(g, s));
            let r = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                g,
                c.def.spell_effect.as_ref().unwrap(),
                A,
                Some(s),
                None,
            );
            assert_eq!(r.len(), 2);
            assert!(r.iter().all(|a| a.min_targets == 1));
            assert!(r.iter().any(|a| a.legal_targets.contains(&O(y))));
            assert!(r.iter().any(|a| a.legal_targets.contains(&Pl(B))));
        }
        2431..=2434 => {
            let x = permanent(g, c);
            let y = add(
                g,
                match c.id {
                    2431 => "Llanowar Elves",
                    2432 => "Darien, King of Kjeldor",
                    2433 => "Zulaport Cutthroat",
                    _ => "Darksteel Myr",
                },
                B,
            );
            let z = add(g, "Craw Wurm", B);
            if c.id == 2431 {
                change(
                    g,
                    y,
                    Modification::SetPowerToughness {
                        power: (-2).into(),
                        toughness: 2.into(),
                        sublayer: ironsmith::continuous::PtSublayer::Setting,
                    },
                );
            }
            if c.id == 2434 {
                boost(g, y);
            }
            let sum = g.current_power(y).unwrap() + g.current_power(z).unwrap();
            if c.id == 2433 {
                g.player_mut(B).unwrap().life = sum;
            }
            let before = life(g, B);
            g.push_to_stack(ability(g, x, false, 2).with_targets(vec![Pl(B)]));
            pop(g);
            assert_eq!(life(g, B), before - sum);
            assert!(!g.battlefield.contains(&z));
            assert_eq!(g.battlefield.contains(&y), c.id == 2434);
            if c.id == 2432 {
                put(g, y, 0);
            }
            if c.id == 2433 {
                let q = pending(g);
                assert_eq!(q.entries.iter().filter(|e| e.source == y).count(), 2);
                assert!(g.stack.is_empty());
                sba(g);
                assert!(g.player(B).unwrap().has_lost);
            }
        }
        2437 => {
            for high in [false, true] {
                let g = &mut game();
                let x = permanent(g, c);
                let y = add(g, if high { BEAR } else { "Craw Wurm" }, B);
                let z = add(g, if high { "Craw Wurm" } else { BEAR }, A);
                start(g, x, false, 1, &[y]);
                pop(g);
                assert_eq!(g.current_controller(y), Some(A));
                g.turn.phase = Phase::Ending;
                g.turn.step = Some(Step::End);
                let mut q = TriggerQueue::new();
                generate_and_queue_step_triggers(g, &mut q);
                assert_eq!(
                    q.entries.len(),
                    1,
                    "delayed sacrifice must trigger even at mana value six"
                );
                queue(g, q);
                play(g, &d("Cytoshape"), &[y], pick(z));
                assert_eq!(g.current_name(y), g.current_name(z));
                pop(g);
                assert_eq!(g.battlefield.contains(&y), high);
            }
        }
        2453 => {
            let x = bear(g);
            let s = permanent(g, c);
            attach(g, s, x);
            for _ in 0..3 {
                let a = add(g, "Holy Strength", A);
                attach(g, a, x);
            }
            let watcher = add(g, "Overseer of Vault 76", A);
            attackers(g, x, &[x]);
            pop(g);
            let t = tokens(g)[0];
            assert_eq!(g.counter_count(t, P), 3);
            pt(g, t, 4, 4);
            put(g, watcher, 1);
            pop(g);
            assert_eq!(g.counter_count(watcher, CounterType::Quest), 1);
        }
        2462 | 2463 => {
            let pro = c.id == 2462;
            let x = give(g, if pro { "White Knight" } else { BEAR }, GY);
            let k = g.object(x).unwrap().stable_id;
            let s = simple(g, &c.def, &[x]);
            put(g, s, 1);
            pop(g);
            let y = g.find_object_by_stable_id(k).unwrap();
            assert!(g.battlefield.contains(&y));
            if pro {
                sba(g);
                assert!(!g.battlefield.contains(&s));
                put(g, s, 1);
                pop(g);
                assert!(!g.battlefield.contains(&y));
            } else {
                let z = bear(g);
                simple(g, &d("Aura Finesse"), &[s, z]);
                assert_eq!(
                    g.object(s).unwrap().attached_to,
                    Some(AttachmentTarget::Object(y))
                );
            }
        }
        2549 => {
            let x = give(g, "Street Wraith", Hand);
            assert!(action(g, x, 0).is_some());
            let s = permanent(g, c);
            g.set_chosen_named_option(s, "Street Wraith".into());
            g.refresh_continuous_state().unwrap();
            assert!(action(g, x, 0).is_none());
            fund(g, "2");
            assert!(action(g, x, 0).is_some());
        }
        2560 | 2561 => {
            let n = if c.id == 2560 {
                add(g, "Anointed Procession", A);
                2
            } else {
                1
            };
            let x = g.create_object_from_definition(&c.def, A, GY);
            activate(g, x, 0, "3w", None);
            pop(g);
            let ids = tokens(g);
            assert_eq!(ids.len(), n);
            let q = pending(g);
            for x in ids {
                assert_eq!(q.entries.iter().filter(|e| e.source == x).count(), n);
            }
            queue(g, q);
            all(g);
            assert_eq!(life(g, A), 20 + (n * n) as i32);
        }
        2578 => {
            let x = permanent(g, c);
            let y = add(g, "Vampire Nighthawk", B);
            upkeep(g, x, 1);
            pop(g);
            assert!(g.battlefield.contains(&x) && g.battlefield.contains(&y));
            out(g, y);
            upkeep(g, x, 1);
            pop(g);
            assert!(g.battlefield.contains(&x));
        }
        _ => unreachable!(),
    }
}
fn cast(g: &mut GameState, x: ObjectId, dm: &mut impl DecisionMaker) {
    g.turn.priority_player = Some(A);
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
        .expect("castable");
    act(g, A, a, dm).unwrap();
}
fn anthro(c: &Case) {
    let g = &mut game();
    match c.id {
        2584 | 2585 => {
            let x = permanent(g, c);
            let y = give(
                g,
                if c.id == 2584 {
                    "Walking Ballista"
                } else {
                    "Sol Ring"
                },
                Hand,
            );
            fund(g, "4");
            attackers(g, x, &[x]);
            let mut r = pick(y);
            r.number = Some(3);
            resolve(g, r);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].x_value.unwrap_or(0), 0);
            assert_eq!(life(g, A), if c.id == 2584 { 20 } else { 19 });
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 4);
        }
        2586 | 2587 => {
            let x = simple(g, &c.def, &[]);
            simple(g, &d(BEAR), &[]);
            put(g, x, 1);
            pop(g);
            pt(g, x, 3, 3);
            assert_eq!(life(g, A), 21);
            if c.id == 2586 {
                assert!(g.is_summoning_sick(x));
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                for sick in [true, false] {
                    if !sick {
                        g.remove_summoning_sickness(x);
                    }
                    assert_eq!(
                        ironsmith::apply_attacker_declarations(
                            g,
                            &mut CombatState::default(),
                            &mut TriggerQueue::new(),
                            &[AttackerDeclaration {
                                creature: x,
                                target: AttackTarget::Player(B)
                            }]
                        )
                        .is_ok(),
                        !sick
                    );
                }
            } else {
                simple(g, &d(BEAR), &[]);
                put(g, x, 1);
                pop(g);
                assert_eq!(life(g, A), 22);
                pt(g, x, 3, 3);
            }
        }
        2588 => {
            for hit_first in [true, false] {
                let g = &mut game();
                if hit_first {
                    let y = bear(g);
                    begin(g, y);
                    block(g, &[]);
                    hit(g, false);
                    assert_eq!(life(g, B), 18);
                    g.combat = None;
                }
                let s = permanent(g, c);
                g.turn.phase = Phase::Ending;
                g.turn.step = Some(Step::End);
                let mut q = TriggerQueue::new();
                generate_and_queue_step_triggers(g, &mut q);
                if !hit_first {
                    assert!(q.entries.iter().any(|e| e.source == s));
                }
                queue(g, q);
                all(g);
                assert_eq!(life(g, A), if hit_first { 20 } else { 18 });
            }
        }
        2592 => {
            for hell in [true, false] {
                let g = &mut game();
                if !hell {
                    fill(g, A, Hand, 1);
                }
                let x = permanent(g, c);
                let y = bear(g);
                attackers(g, x, &[y]);
                pop(g);
                pt(g, y, 4, 2);
                assert_eq!(life(g, A), if hell { 18 } else { 19 });
            }
        }
        2598 => {
            let x = simple(g, &c.def, &[]);
            pt(g, x, 2, 2);
            g.remove_summoning_sickness(x);
            fund(g, "3");
            let a = action(g, x, 0).unwrap();
            act(
                g,
                A,
                a,
                &mut Pick {
                    number: Some(3),
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(g.stack.last().unwrap().x_value, Some(3));
            pop(g);
            sba(g);
            pt(g, x, 3, 3);
        }
        2600 => {
            for n in [2, 3] {
                let g = &mut game();
                let x = permanent(g, c);
                g.add_counters(x, CounterType::Quest, n).unwrap();
                fill(g, A, LIB, 1);
                let s = give(g, "Sol Ring", Hand);
                fund(g, "1");
                cast(g, s, &mut Pick::default());
                assert_eq!(g.stack.last().unwrap().object_id, x);
                out(g, x);
                pop(g);
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(n == 3));
            }
        }
        2629 => {
            let x = add(g, "Sol Ring", A);
            leave(g, x);
            let y = g.create_token_object_from_definition(&d("Ornithopter"), A, BF);
            leave(g, y);
            sba(g);
            let z = add(g, "Sol Ring", B);
            fill(g, A, LIB, 5);
            simple(g, &c.def, &[]);
            assert!(!g.battlefield.contains(&z));
            assert_eq!(g.player(A).unwrap().library.len(), 2);
            assert_eq!(g.exile.len(), 3);
        }
        2631 | 2633 => {
            let x = permanent(g, c);
            let y = add(g, BEAR, B);
            let z = add(g, "Craw Wurm", B);
            if c.id == 2633 {
                activate(g, x, 0, "3rrgg", None);
                pop(g);
            }
            begin(g, x);
            if c.id == 2633 {
                let mut h = g.clone();
                h.turn.step = Some(Step::DeclareBlockers);
                let mut co = h.combat.take().unwrap();
                assert!(
                    apply_blocker_declarations(&mut h, &mut co, &mut TriggerQueue::new(), &[], B)
                        .is_err()
                );
                let mut h = g.clone();
                let q = block(&mut h, &[(y, x)]);
                stack(&mut h, q, x, 1, None);
            }
            let q = block(g, &[(y, x), (z, x)]);
            stack(g, q, x, 1, None);
            pop(g);
            assert!(!g.is_tapped(x));
        }
        2634 => {
            let y = bear(g);
            let x = permanent(g, c);
            attach(g, x, y);
            fill(g, A, Hand, 1);
            assert!(!g.is_tapped(y));
            upkeep(g, x, 1);
            pop(g);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            assert!(!g.is_tapped(y));
        }
        2657 => {
            fill(g, A, LIB, 16);
            let s = g.create_object_from_definition(&c.def, A, Hand);
            fund(g, "7rrr");
            cast(g, s, &mut Pick::default());
            let x = g.stack.last().unwrap().object_id;
            let src = bear(g);
            g.push_to_stack(StackEntry::ability(
                src,
                A,
                vec![Effect::copy_spell(ChooseSpec::SpecificObject(x))],
            ));
            pop(g);
            assert_eq!(g.stack.len(), 2);
            pop(g);
            assert_eq!(g.exile.len(), 7);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            pop(g);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 10);
        }
        2658 => {
            let s = permanent(g, c);
            let x = add(g, "Ohran Viper", A);
            change(
                g,
                x,
                Modification::SetPowerToughness {
                    power: 3.into(),
                    toughness: 3.into(),
                    sublayer: ironsmith::continuous::PtSublayer::Setting,
                },
            );
            fill(g, A, LIB, 2);
            g.player_mut(B).unwrap().life = 12;
            activate(g, s, 0, "4b", None);
            pop(g);
            begin(g, x);
            block(g, &[]);
            let q = hit(g, false);
            assert_eq!(life(g, B), 9);
            stack(g, q, s, 1, None);
            pop(g);
            assert_eq!(life(g, B), 4);
        }
        2659 | 2660 => {
            let s = permanent(g, c);
            let h = give(g, "Pacifism", GY);
            let z = give(g, "Holy Strength", GY);
            step(g, s, Step::End, None);
            assert!(g.stack.last().unwrap().targets.is_empty());
            if c.id == 2660 {
                let y = g.move_object_by_effect(s, GY).unwrap();
                resolve(g, pick(y));
                assert!(
                    g.player(A).unwrap().graveyard.contains(&h)
                        && g.player(A).unwrap().graveyard.contains(&z)
                );
            } else {
                resolve(
                    g,
                    Pick {
                        all: true,
                        ..Default::default()
                    },
                );
            }
            assert_eq!(g.exile.len(), 1);
            assert_eq!(tokens(g).len(), 1);
        }
        2661 => {
            #[derive(Default)]
            struct Order {
                chosen: bool,
                seen: bool,
            }
            impl DecisionMaker for Order {
                fn decide_text(&mut self, _: &GameState, _: &TextInputContext) -> String {
                    self.chosen = true;
                    "Bear".into()
                }
                fn decide_options(
                    &mut self,
                    g: &GameState,
                    c: &SelectOptionsContext,
                ) -> Vec<usize> {
                    if let Some(o) = c
                        .options
                        .iter()
                        .find(|o| o.legal && o.description == "Bear")
                    {
                        self.chosen = true;
                        return vec![o.index];
                    }
                    First.decide_options(g, c)
                }
                fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
                    assert!(self.chosen);
                    self.seen = true;
                    let ts = &c.requirements[0].legal_targets;
                    assert_eq!(ts.len(), 1);
                    ts.clone()
                }
            }
            let x = give(g, BEAR, GY);
            give(g, "Llanowar Elves", GY);
            let s = g.create_object_from_definition(&c.def, A, Hand);
            fund(g, "3b");
            let mut dm = Order::default();
            cast(g, s, &mut dm);
            assert!(dm.seen);
            assert_eq!(g.stack.last().unwrap().targets, vec![O(x)]);
        }
        2682 => {
            let x = permanent(g, c);
            let y = add(g, "Krovod Haunch", A);
            g.remove_summoning_sickness(x);
            fund(g, "w");
            let a = action(g, x, 0).unwrap();
            let mut dm = pick(y);
            dm.number = Some(1);
            act(g, A, a, &mut dm).unwrap();
            assert!(g.is_tapped(y));
            pop(g);
            assert_eq!(tokens(g).len(), 1);
        }
        _ => unreachable!(),
    }
}
fn arch(c: &Case) {
    let g = &mut game();
    match c.id {
        2771 | 2775 => {
            #[derive(Default)]
            struct Types(Vec<String>);
            impl DecisionMaker for Types {
                fn decide_options(
                    &mut self,
                    g: &GameState,
                    c: &SelectOptionsContext,
                ) -> Vec<usize> {
                    let labels: Vec<_> = c
                        .options
                        .iter()
                        .filter(|o| o.legal)
                        .map(|o| o.description.to_lowercase())
                        .collect();
                    if let Some(o) = c
                        .options
                        .iter()
                        .find(|o| o.legal && o.description.eq_ignore_ascii_case("land"))
                    {
                        self.0 = labels;
                        return vec![o.index];
                    }
                    First.decide_options(g, c)
                }
            }
            let mut dm = Types::default();
            let y = g.create_object_from_definition(&c.def, A, Hand);
            let x = g
                .move_object_with_etb_processing_with_dm(y, BF, &mut dm)
                .unwrap()
                .original
                .into_result()
                .unwrap()
                .new_id;
            assert_eq!(g.chosen_card_type(x), Some(CardType::Land));
            if c.id == 2771 {
                for t in [
                    "artifact",
                    "battle",
                    "enchantment",
                    "instant",
                    "kindred",
                    "planeswalker",
                    "sorcery",
                ] {
                    assert!(dm.0.iter().any(|k| k == t), "missing {t} in {:?}", dm.0);
                }
            } else {
                for t in ["creature", "spider", "hero", "treasure", "food", "aura"] {
                    assert!(!dm.0.iter().any(|k| k == t));
                }
            }
        }
        2777 | 2779 => {
            struct Search(bool);
            impl DecisionMaker for Search {
                fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                    c.can_accept
                }
                fn decide_objects(
                    &mut self,
                    g: &GameState,
                    c: &SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    if let Some(o) = c.candidates.iter().find(|o| {
                        o.legal && g.current_name(o.id).is_some_and(|s| s == "Arachnus Web")
                    }) {
                        return if self.0 { vec![o.id] } else { vec![] };
                    }
                    First.decide_objects(g, c)
                }
                fn decide_options(
                    &mut self,
                    g: &GameState,
                    c: &SelectOptionsContext,
                ) -> Vec<usize> {
                    if let Some(o) = c
                        .options
                        .iter()
                        .find(|o| o.legal && o.description.to_lowercase().contains("both"))
                    {
                        return vec![o.index];
                    }
                    First.decide_options(g, c)
                }
            }
            let s = permanent(g, c);
            let y = bear(g);
            let both = c.id == 2779;
            fill(g, A, LIB, 2);
            give(g, "Arachnus Web", LIB);
            if both {
                give(g, "Arachnus Web", GY);
            }
            let before = g.player(A).unwrap().library.clone();
            let mut after = before.clone();
            after.reverse();
            g.queue_transcript_library_shuffle_order(A, before.to_vec(), after.to_vec());
            activate(g, s, 0, "", Some(y));
            resolve_stack_entry_with(g, &mut Search(both))
                .unwrap()
                .expect_complete();
            let webs: Vec<_> = g
                .battlefield
                .iter()
                .copied()
                .filter(|&id| g.current_name(id).unwrap() == "Arachnus Web")
                .collect();
            assert_eq!(webs.len(), usize::from(both));
            if both {
                assert_eq!(
                    g.object(webs[0]).unwrap().attached_to,
                    Some(AttachmentTarget::Object(y))
                );
            } else {
                assert_eq!(g.player(A).unwrap().library, after);
            }
        }
        2785 => {
            let s = permanent(g, c);
            let x = add(g, "Soul Warden", A);
            attach(g, s, x);
            assert!(!g.can_attack(x));
            simple(g, &d(BEAR), &[]);
            put(g, x, 1);
            pop(g);
            assert_eq!(life(g, A), 21);
        }
        2798 | 2799 => {
            let x = permanent(g, c);
            g.remove_summoning_sickness(x);
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            let y = add(g, "Craw Wurm", A);
            boost(g, x);
            fill(g, A, LIB, 1);
            let pay = c.id == 2799;
            if pay {
                g.remove_summoning_sickness(y);
            } else {
                g.tap(y);
            }
            let mut co = CombatState::default();
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::apply_attacker_declarations_with_dm(
                g,
                &mut co,
                &mut q,
                &[AttackerDeclaration {
                    creature: x,
                    target: AttackTarget::Player(B),
                }],
                &mut pick(y),
            )
            .unwrap();
            g.combat = Some(co);
            if !pay {
                assert!(!q.entries.iter().any(|e| e.source == x));
            } else {
                assert!(g.is_tapped(y));
                assert!(!q.entries.is_empty());
                queue(g, q);
                out(g, y);
                all(g);
                assert!(g.object_has_ability(x, &StaticAbility::double_strike()));
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
            }
        }
        2805 | 2808 => {
            let x = permanent(g, c);
            let y = bear(g);
            g.next_turn();
            g.next_turn();
            begin(g, y);
            block(g, &[]);
            if c.id == 2805 {
                // Use the actual runner. The one-step damage helper does not retain the first-strike snapshot.
                use ironsmith::TurnRunnerState::*;
                let mut r = ironsmith::TurnRunner::from_state_for_sync(DeclareBlockersPriority);
                let mut q = TriggerQueue::new();
                for _ in 0..8 {
                    if matches!(r.state(), CombatDamageFirstStrikePriority) {
                        break;
                    }
                    r.advance(g, &mut q).unwrap();
                }
                assert!(matches!(r.state(), CombatDamageFirstStrikePriority));
                assert_eq!(life(g, B), 18);
                try_drain_pending_trigger_events(g, &mut q).unwrap();
                queue(g, q);
                all(g);
                out(g, x);
                assert!(!g.object_has_ability(y, &StaticAbility::first_strike()));
                let mut q = TriggerQueue::new();
                for _ in 0..8 {
                    if matches!(r.state(), CombatDamageRegularPriority) {
                        break;
                    }
                    r.advance(g, &mut q).unwrap();
                }
                assert!(matches!(r.state(), CombatDamageRegularPriority));
                assert_eq!(life(g, B), 18);
            } else {
                let q = hit(g, true);
                assert_eq!(life(g, B), 18);
                assert!(!q.entries.iter().any(|e| e.source == x));
                queue(g, q);
                all(g);
                assert_eq!(g.counter_count(y, P), 1);
                assert!(g.is_renowned(y));
            }
        }
        2869 | 2870 => {
            let s = permanent(g, c);
            let w = add(g, "Eidolon of Blossoms", A);
            fill(g, A, LIB, 1);
            let y = give(g, BEAR, LIB);
            let k = g.object(y).unwrap().stable_id;
            g.tap(s);
            g.push_to_stack(StackEntry::ability(
                w,
                A,
                vec![Effect::untap(ChooseSpec::SpecificObject(s))],
            ));
            pop(g);
            put(g, s, 1);
            pop(g);
            let x = g.find_object_by_stable_id(k).unwrap();
            assert!(g.battlefield.contains(&x));
            if c.id == 2869 {
                let m = CounterType::Manifestation;
                assert_eq!(g.counter_count(x, m.clone()), 1);
                g.remove_counters(x, m, 1, None, None).unwrap();
                g.refresh_continuous_state().unwrap();
            } else {
                put(g, w, 1);
                pop(g);
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
            }
            assert!(
                g.current_has_card_type(x, CardType::Enchantment)
                    && g.current_has_card_type(x, CardType::Creature)
            );
        }
        2874 => {
            let s = permanent(g, c);
            let x = add(g, "Llanowar Elves", A);
            let y = add(g, "Elvish Mystic", A);
            let t = g.create_token_object_from_definition(&d(BEAR), A, BF);
            attackers(g, s, &[x, y]);
            resolve(g, pick(t));
            assert_eq!(tokens(g).len(), 2);
        }
        2875 => {
            let s = entry(g, c, None);
            pop(g);
            let t = tokens(g)[0];
            pt(g, t, 0, 0);
            assert!(g.current_has_subtype(t, Subtype::Treefolk));
            sba(g);
            assert!(!g.battlefield.contains(&t));
            assert!(g.battlefield.contains(&s));
        }
        _ => unreachable!(),
    }
}
fn arc(c: &Case) {
    let g = &mut game();
    match c.id {
        2889..=2891 => {
            g.turn.active_player = B;
            g.turn.priority_player = Some(B);
            permanent(g, c);
            let y = bear(g);
            let z = add(g, "Jace Beleren", B);
            g.add_counters(z, CounterType::Loyalty, 3).unwrap();
            if c.id == 2890 {
                let x = g.create_object_from_definition(&d(BEAR), B, Hand);
                let a = g.move_object_by_effect(x, BF).unwrap();
                leave(g, a);
            }
            if c.id == 2891 {
                // B puts Xantcha under A's control with an activated ability, without casting.
                let a = add(g, "Quicksilver Amulet", B);
                let x = g.create_object_from_definition(&d("Xantcha, Sleeper Agent"), B, Hand);
                let k = g.object(x).unwrap().stable_id;
                let mut entry = ability(g, a, false, 0);
                entry.controller = B;
                g.push_to_stack(entry);
                resolve(g, pick(x));
                let w = g.find_object_by_stable_id(k).unwrap();
                assert!(g.battlefield.contains(&w));
                assert_eq!(g.current_controller(w), Some(A));
            }
            g.next_turn();
            assert_eq!(g.turn.active_player, A);
            g.remove_summoning_sickness(y);
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            g.refresh_continuous_state().unwrap();
            let can =
                |t| ironsmith::rules::combat::can_attack_target(g.object(y).unwrap(), B, &t, g);
            assert!(can(AttackTarget::Planeswalker(z)));
            assert_eq!(can(AttackTarget::Player(B)), c.id != 2889);
        }
        2892 => {
            let x = permanent(g, c);
            let y = add(g, "Concordant Crossroads", A);
            sba(g);
            assert!(!g.battlefield.contains(&x) && g.battlefield.contains(&y));
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
        }
        2918 => {
            let x = permanent(g, c);
            pt(g, x, 7, 9);
            g.tap(x);
            pt(g, x, 7, 7);
            g.untap(x);
            change(g, x, Modification::AddAbility(StaticAbility::vigilance()));
            begin(g, x);
            assert!(!g.is_tapped(x));
            pt(g, x, 7, 7);
        }
        2938 => {
            for n in 0..=2 {
                let g = &mut game();
                fill(g, B, LIB, 4);
                fill(g, A, LIB, 4);
                let x = g.create_object_from_definition(&d(BEAR), B, Zone::Stack);
                g.push_to_stack(StackEntry::new(x, B));
                simple(g, &c.def, &[x]);
                assert!(g.stack.is_empty());
                assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
                g.next_turn();
                g.turn.phase = Phase::Beginning;
                g.turn.step = Some(Step::Upkeep);
                let mut q = TriggerQueue::new();
                generate_and_queue_step_triggers(g, &mut q);
                assert_eq!(q.entries.len(), 2);
                queue(g, q);
                assert!(g.player(B).unwrap().hand.is_empty());
                while !g.stack.is_empty() {
                    resolve(
                        g,
                        Pick {
                            number: Some(n),
                            decline: n == 0,
                            ..Default::default()
                        },
                    );
                }
                assert_eq!(g.player(B).unwrap().hand.len(), n as usize);
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
            }
        }
        2960 => {
            struct Encode(ObjectId, ObjectId, bool);
            impl DecisionMaker for Encode {
                fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                    c.can_accept && c.description.to_lowercase().contains("encode")
                }
                fn decide_objects(
                    &mut self,
                    g: &GameState,
                    c: &SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    if c.description.to_lowercase().contains("encode") {
                        self.2 = true;
                        assert!(c.candidates.iter().any(|o| o.legal && o.id == self.0));
                        assert!(!c.candidates.iter().any(|o| o.legal && o.id == self.1));
                        return vec![self.0];
                    }
                    First.decide_objects(g, c)
                }
            }
            let mut dm = Encode(bear(g), add(g, "Sol Ring", A), false);
            bear(g); // Force the recipient prompt instead of auto-selecting the sole legal creature.
            let y = g.create_object_from_definition(&d("Opt"), B, GY);
            let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(s, A).with_targets(vec![O(y)]));
            resolve_stack_entry_with(g, &mut dm)
                .unwrap()
                .expect_complete();
            assert!(dm.2);
            assert_eq!(g.exile.len(), 1);
        }
        3020 | 3021 => {
            let x = bear(g);
            let s = permanent(g, c);
            attach(g, s, x);
            let bad = c.id == 3020;
            let y = give(g, if bad { "Wild Growth" } else { "Holy Strength" }, Hand);
            let k = g.object(y).unwrap().stable_id;
            let a = g.object(s).unwrap().stable_id;
            activate(g, s, 0, "2u", None);
            assert!(g.battlefield.contains(&s) && g.player(A).unwrap().hand.contains(&y));
            resolve(g, pick(y));
            let n = g.find_object_by_stable_id(if bad { a } else { k }).unwrap();
            assert!(g.battlefield.contains(&n));
            assert_eq!(
                g.object(n).unwrap().attached_to,
                Some(AttachmentTarget::Object(x))
            );
            assert!(
                g.player(A)
                    .unwrap()
                    .hand
                    .contains(&g.find_object_by_stable_id(if bad { k } else { a }).unwrap())
            );
        }
        3023..=3025 => {
            let x = creature(g, "Source", 3, if c.id == 3025 { 3 } else { 8 });
            let y = creature(g, "Other", 2, 7);
            if c.id == 3024 {
                change(g, x, Modification::AddAbility(StaticAbility::lifelink()));
            }
            simple(g, &c.def, &[x]);
            if c.id == 3023 {
                simple(g, &c.def, &[y]);
            }
            simple(g, &d("Lightning Bolt"), &[x]);
            sba(g);
            assert_eq!(g.battlefield.contains(&x), c.id != 3025);
            let q = pending(g);
            assert_eq!(q.entries.len(), 1);
            queue(g, q);
            pop(g);
            assert_eq!(g.damage_on(y), 3);
            assert_eq!(life(g, B), 17);
            assert_eq!(life(g, A), if c.id == 3024 { 26 } else { 17 });
            if c.id == 3023 {
                for expected in [14, 11, 8, 5, 2] {
                    sba(g);
                    let q = pending(g);
                    assert_eq!(q.entries.len(), 1);
                    queue(g, q);
                    pop(g);
                    assert_eq!(life(g, B), expected);
                }
                sba(g);
                assert!(!g.battlefield.contains(&x) && !g.battlefield.contains(&y));
                assert!(
                    pending(g).entries.is_empty(),
                    "no more damaged creatures remain"
                );
            }
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "angel" => angel(c),
        "anthro" => anthro(c),
        "arch" => arch(c),
        "arc" => arc(c),
        _ => unreachable!(),
    }
}
