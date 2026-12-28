//! Check which values are inherited by later copies and which expire.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, CombatState, DecisionMaker, LegalAction,
    ObjectKind, StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue,
    combat_state::is_attacking,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        generate_and_queue_step_triggers, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    rules::state_based::{apply_state_based_actions_with, get_legend_rule_specs},
    turn::execute_cleanup_step,
};
const BF: Zone = Zone::Battlefield;
const P: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct Pick {
    choice: Option<ObjectId>,
    target: Option<Target>,
    decline: bool,
}
impl Pick {
    fn choose(x: ObjectId) -> Self {
        Self {
            choice: Some(x),
            ..Default::default()
        }
    }
    fn target(t: Target) -> Self {
        Self {
            target: Some(t),
            ..Default::default()
        }
    }
}
impl DecisionMaker for Pick {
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
                    v.description == "Don't copy"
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
fn same(g: &GameState, x: ObjectId, n: &str) {
    assert_eq!(g.current_name(x).as_deref(), Some(n));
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
fn clone_of(g: &mut GameState, x: ObjectId) -> ObjectId {
    let y = play(g, &d("Clone"), &[], Pick::choose(x));
    assert_eq!(g.current_name(y), g.current_name(x));
    y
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
fn count(g: &GameState, x: ObjectId, active: bool) -> usize {
    g.current_abilities(x)
        .unwrap()
        .iter()
        .filter(|a| match &a.kind {
            AbilityKind::Activated(_) => active,
            AbilityKind::Triggered(_) => !active,
            _ => false,
        })
        .count()
}
fn legend(g: &mut GameState, x: ObjectId, y: ObjectId) {
    let s = get_legend_rule_specs(g);
    assert_eq!(s.len(), 1);
    assert!(s[0].1.legends.contains(&x) && s[0].1.legends.contains(&y));
    ironsmith::rules::state_based::apply_legend_rule_choice(g, y).unwrap();
    assert_eq!(g.players[0].graveyard.len(), 1);
}
const BEAR: &str = "Runeclaw Bear";
const DOG: &str = "Isamaru, Hound of Konda";
fn decline(c: &Case) {
    let mut g = game();
    let n = match c.id {
        13250 => "Glorious Anthem",
        13257 => "Forest",
        56915 => "Sol Ring",
        35653 => "Joraga Bard",
        _ => BEAR,
    };
    add(&mut g, n, if c.id == 40574 { B } else { A });
    let x = play(
        &mut g,
        &c.def,
        &[],
        Pick {
            decline: true,
            ..Default::default()
        },
    );
    same(&g, x, &c.name);
    match c.id {
        13250 | 13257 | 56915 => assert_eq!(
            g.current_card_types(x).unwrap(),
            vec![if c.id == 56915 {
                CardType::Artifact
            } else {
                CardType::Enchantment
            }]
        ),
        _ => {
            let pt = match c.id {
                9486 => 3,
                31736 | 51313 => 7,
                73297 => 2,
                _ => 0,
            };
            assert_eq!(
                (g.current_power(x), g.current_toughness(x)),
                (Some(pt), Some(pt))
            );
            if c.id == 9486 {
                assert_eq!(count(&g, x, false), 0);
            }
            apply_state_based_actions_with(&mut g, &mut First).unwrap();
            assert_eq!(g.battlefield.contains(&x), pt != 0);
            assert_eq!(g.players[0].graveyard.len(), usize::from(pt == 0));
        }
    }
}
fn inherit(c: &Case) {
    let mut g = game();
    let p = if matches!(c.id, 43102 | 43103) { B } else { A };
    let n = match c.id {
        35650 | 35651 => "Joraga Bard",
        49198 => "Slippery Bogle",
        _ => BEAR,
    };
    let token = c.scenario == "token";
    let y = if token {
        g.create_token_object_from_definition(&d(n), p, BF)
    } else if c.scenario == "copy" {
        let z = add(&mut g, n, p);
        let w = add(&mut g, "Llanowar Elves", p);
        super::prepare::copy_as(&mut g, w, z);
        g.move_object_by_effect(z, Zone::Exile).unwrap();
        w
    } else {
        add(&mut g, n, if c.id == 49198 { B } else { p })
    };
    if token {
        g.add_counters(y, P, 3).unwrap();
    }
    let x = play(&mut g, &c.def, &[], Pick::choose(y));
    same(&g, x, n);
    assert_ne!(g.object(x).unwrap().kind, ObjectKind::Token);
    assert_eq!(g.counter_count(x, P), 0);
    let pt = match c.id {
        51311 | 51312 => (7, 7),
        35650 | 35651 => (1, 4),
        49198 => (1, 1),
        _ => (2, 2),
    };
    if matches!(c.id, 40114 | 40115) {
        assert_eq!(g.current_card_types(x).unwrap(), vec![CardType::Artifact]);
        assert_eq!(count(&g, x, true), 1);
    } else {
        assert_eq!(
            (g.current_power(x), g.current_toughness(x)),
            (Some(pt.0), Some(pt.1))
        );
    }
    match c.id {
        9483..=9485 => {
            assert!(g.is_tapped(x));
            assert_eq!(count(&g, x, false), 1);
            if c.id == 9485 {
                let z = clone_of(&mut g, x);
                assert_eq!(count(&g, z, false), 1);
            }
        }
        14829 | 14833 => {
            assert!(g.object_has_ability(x, &StaticAbility::haste()));
            assert_eq!(count(&g, x, true), 0);
            let z = clone_of(&mut g, x);
            execute_cleanup_step(&mut g);
            g.refresh_continuous_state().unwrap();
            same(&g, x, &c.name);
            assert_eq!(count(&g, x, true), 1);
            same(&g, z, n);
            assert!(g.object_has_ability(z, &StaticAbility::haste()));
        }
        21770 | 41732 => {
            let z = clone_of(&mut g, x);
            assert_eq!(count(&g, z, true), 1);
        }
        49191 => {
            let z = clone_of(&mut g, x);
            assert!(g.current_subtypes(z).unwrap().contains(&Subtype::Pirate));
            assert_eq!(count(&g, z, false), 1);
        }
        55720 => {
            let z = clone_of(&mut g, x);
            g.move_object_by_effect(x, Zone::Exile).unwrap();
            let a = add(&mut g, DOG, A);
            let b = add(&mut g, DOG, A);
            assert!(get_legend_rule_specs(&g).is_empty());
            g.move_object_by_effect(z, Zone::Exile).unwrap();
            legend(&mut g, a, b);
        }
        55758 | 55759 => assert!(g.current_subtypes(x).unwrap().contains(&Subtype::Ninja)),
        42664 | 42665 => assert!(g.current_subtypes(x).unwrap().contains(&Subtype::Spirit)),
        43102 | 43103 => {
            assert!(g.current_abilities(x).unwrap().len() > g.current_abilities(y).unwrap().len())
        }
        _ => {}
    }
}
fn artifact(c: &Case) {
    let mut g = game();
    let h = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let key = g.object(h).unwrap().stable_id;
    g.push_to_stack(StackEntry::new(h, A));
    let y = if c.id == 13235 {
        None
    } else {
        Some(add(&mut g, "Memnite", B))
    };
    resolve(
        &mut g,
        Pick {
            choice: y,
            ..Default::default()
        },
    );
    let x = g.find_object_by_stable_id(key).unwrap();
    let types = g.current_card_types(x).unwrap();
    assert!(types.contains(&CardType::Enchantment));
    if let Some(y) = y {
        same(&g, x, "Memnite");
        assert!(types.contains(&CardType::Creature) && types.contains(&CardType::Artifact));
        assert_eq!(g.current_colors(x), g.current_colors(y));
    } else {
        same(&g, x, &c.name);
        assert_eq!(types, vec![CardType::Enchantment]);
    }
}
fn sakashima(c: &Case) {
    for commander in [true, false] {
        let mut g = game();
        let a = add(&mut g, DOG, A);
        let h = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let key = g.object(h).unwrap().stable_id;
        if c.id == 55718 {
            g.set_as_commander(if commander { h } else { a }, A);
        }
        g.push_to_stack(StackEntry::new(h, A));
        resolve(&mut g, Pick::choose(a));
        let x = g.find_object_by_stable_id(key).unwrap();
        same(&g, x, DOG);
        if c.id == 55718 {
            assert_eq!(g.is_commander(x), commander);
            assert_eq!(g.is_commander(a), !commander);
            continue;
        }
        let b = add(&mut g, DOG, A);
        assert!(get_legend_rule_specs(&g).is_empty());
        apply_state_based_actions_with(&mut g, &mut First).unwrap();
        assert!([x, a, b].iter().all(|id| g.battlefield.contains(id)));
        g.move_object_by_effect(x, Zone::Exile).unwrap();
        legend(&mut g, a, b);
        break;
    }
}
fn reflection(c: &Case) {
    let mut g = game();
    let w = add(&mut g, "Serra Angel", A);
    let y = add(&mut g, BEAR, A);
    if c.id == 44211 {
        add(&mut g, "Urabrask the Hidden", B);
    }
    if c.id == 44213 {
        g.tap(y);
        boost(&mut g, y);
        g.add_counters(y, P, 1).unwrap();
        play(&mut g, &d("Giant Strength"), &[y], Pick::default());
    }
    play(&mut g, &c.def, &[y], Pick::default());
    if c.id == 44206 {
        g.move_object_by_effect(y, Zone::Exile).unwrap();
    }
    if c.id == 44210 {
        super::prepare::copy_as(&mut g, y, w);
    }
    let x = if c.id == 44212 {
        play(&mut g, &d("Gather Specimens"), &[], Pick::default());
        let h = g.create_object_from_definition(&d("Phantom Nishoba"), B, Zone::Stack);
        let key = g.object(h).unwrap().stable_id;
        g.push_to_stack(StackEntry::new(h, B));
        pop(&mut g);
        g.find_object_by_stable_id(key).unwrap()
    } else {
        play(
            &mut g,
            &d(match c.id {
                44207 => "Clone",
                44211 => "Phantom Nishoba",
                _ => "Lone Missionary",
            }),
            &[],
            Pick::choose(w),
        )
    };
    same(&g, x, if c.id == 44210 { "Serra Angel" } else { BEAR });
    assert_eq!(g.current_controller(x), Some(A));
    assert_eq!(g.counter_count(x, P), 0);
    assert_eq!(g.current_power(x), Some(if c.id == 44210 { 4 } else { 2 }));
    assert!(g.object(x).unwrap().attachments.is_empty());
    assert_eq!(g.is_tapped(x), c.id == 44211);
    let z = play(&mut g, &d("Lone Missionary"), &[], Pick::default());
    same(&g, z, "Lone Missionary");
}
fn born(g: &GameState, old: &[ObjectId]) -> ObjectId {
    let v: Vec<_> = g
        .battlefield
        .iter()
        .copied()
        .filter(|x| !old.contains(x) && g.object(*x).unwrap().kind == ObjectKind::Token)
        .collect();
    assert_eq!(v.len(), 1);
    v[0]
}
fn mythos(c: &Case) {
    for paid in [false, true] {
        let mut g = game();
        let y = match c.id {
            44272 => g.create_token_object_from_definition(&d(BEAR), A, BF),
            44274 => add(&mut g, "Forest", A),
            _ => add(&mut g, BEAR, A),
        };
        let foe = add(&mut g, "Wall of Wood", B);
        if matches!(c.id, 44272 | 44278) {
            g.tap(y);
            boost(&mut g, y);
            g.add_counters(y, P, 1).unwrap();
            play(&mut g, &d("Giant Strength"), &[y], Pick::default());
        }
        let old = g.battlefield.clone();
        let h = g.create_object_from_definition(&c.def, A, Zone::Hand);
        fund(&mut g, if paid { "rguu" } else { "2uu" });
        let a = ironsmith::compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==h))
            .unwrap();
        act(&mut g, A, a, &mut Pick::target(Target::Object(y))).unwrap();
        pop(&mut g);
        let x = born(&g, &old);
        assert_eq!(g.current_name(x), g.current_name(y));
        assert_eq!(g.counter_count(x, P), 0);
        assert!(!g.is_tapped(x));
        assert!(g.object(x).unwrap().attachments.is_empty());
        let creature = c.id != 44274;
        assert_eq!(g.current_is_creature(x), creature);
        if creature {
            assert_eq!(g.current_power(x), Some(2));
        }
        assert_eq!(count(&g, x, false), usize::from(paid));
        let q = pending(&mut g);
        stack(
            &mut g,
            q,
            x,
            usize::from(paid && creature),
            Some(Target::Object(foe)),
        );
        if paid && creature {
            if c.id == 44273 {
                g.move_object_by_effect(x, Zone::Exile).unwrap();
            }
            pop(&mut g);
            assert_eq!(g.damage_on(foe), if c.id == 44273 { 0 } else { 2 });
            if c.id == 44275 {
                let z = clone_of(&mut g, x);
                assert_eq!(count(&g, z, false), 1);
                let q = pending(&mut g);
                stack(&mut g, q, z, 1, Some(Target::Object(foe)));
                pop(&mut g);
                assert_eq!(g.damage_on(foe), 4);
            }
        }
    }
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
fn skin(c: &Case) {
    let mut g = game();
    let x = g.create_object_from_definition(&c.def, A, BF);
    let n = match c.id {
        68602 => "Goblin Guide",
        68606 => "Mutavault",
        _ => BEAR,
    };
    let mut y = add(&mut g, n, A);
    if c.id == 68603 {
        y = clone_of(&mut g, y);
    }
    if c.id == 68606 {
        fund(&mut g, "1");
        let a = ironsmith::compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==y))
            .unwrap();
        act(&mut g, A, a, &mut Pick::default()).unwrap();
        pop(&mut g);
        assert!(g.current_is_creature(y));
    }
    if c.id == 68604 {
        boost(&mut g, x);
    }
    if c.id == 68608 {
        boost(&mut g, y);
        g.add_counters(y, P, 2).unwrap();
    }
    g.remove_summoning_sickness(y);
    let q = attack(&mut g, &[x, y]);
    if c.id == 68602 {
        assert!(q.entries.iter().any(|e| e.source == y));
    }
    stack(&mut g, q, x, 1, Some(Target::Object(y)));
    if c.id == 68605 {
        g.move_object_by_effect(y, Zone::Exile).unwrap();
    }
    pop(&mut g);
    if c.id == 68607 {
        boost(&mut g, y);
        g.move_object_by_effect(y, Zone::Exile).unwrap();
    }
    same(&g, x, if c.id == 68605 { &c.name } else { n });
    if c.id == 68606 {
        assert!(!g.current_is_creature(x));
        apply_state_based_actions_with(&mut g, &mut First).unwrap();
    }
    assert_eq!(is_attacking(g.combat.as_ref().unwrap(), x), c.id != 68606);
    if c.id == 68602 {
        assert_eq!(count(&g, x, false), 1);
        assert!(!pending(&mut g).entries.iter().any(|e| e.source == x));
    }
    if c.id == 68605 {
        assert_eq!(
            (g.current_power(x), g.current_toughness(x)),
            (Some(0), Some(1))
        );
    } else if c.id != 68606 {
        assert_eq!(g.current_power(x), Some(if c.id == 68604 { 5 } else { 2 }));
    }
    if c.id == 68609 {
        g.mark_damage(x, 1);
        g.turn.phase = Phase::Ending;
        g.turn.step = Some(Step::End);
        same(&g, x, n);
        assert_eq!(g.damage_on(x), 1);
        execute_cleanup_step(&mut g);
        g.refresh_continuous_state().unwrap();
        apply_state_based_actions_with(&mut g, &mut First).unwrap();
        same(&g, x, &c.name);
        assert_eq!(g.damage_on(x), 0);
        assert!(g.battlefield.contains(&x));
    }
}
fn brudiclad(c: &Case) {
    let mut g = game();
    let s = g.create_object_from_definition(&c.def, A, BF);
    let t = g.create_token_object_from_definition(&d("Sol Ring"), A, BF);
    let opp = g.create_token_object_from_definition(&d("Sol Ring"), B, BF);
    let y = g.create_token_object_from_definition(&d(BEAR), A, BF);
    if c.id == 8857 {
        g.tap(y);
        boost(&mut g, y);
        g.add_counters(y, P, 1).unwrap();
        play(&mut g, &d("Giant Strength"), &[y], Pick::default());
    }
    if c.id == 8858 {
        let z = add(&mut g, "Serra Angel", A);
        super::prepare::copy_as(&mut g, y, z);
    }
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::BeginCombat);
    let old = g.battlefield.clone();
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(&mut g, &mut q);
    stack(&mut g, q, s, 1, None);
    resolve(&mut g, Pick::choose(y));
    let x = born(&g, &old);
    same(&g, opp, "Sol Ring");
    for id in [x, t] {
        same(&g, id, if c.id == 8858 { "Serra Angel" } else { BEAR });
        assert_eq!(g.current_power(id), Some(if c.id == 8858 { 4 } else { 2 }));
        assert_eq!(g.counter_count(id, P), 0);
        assert!(!g.is_tapped(id));
        assert!(g.object(id).unwrap().attachments.is_empty());
    }
    if c.id == 8861 {
        assert!(g.object_has_ability(x, &StaticAbility::haste()));
        attack(&mut g, &[x]);
        assert!(is_attacking(g.combat.as_ref().unwrap(), x));
    }
    g.move_object_by_effect(s, Zone::Exile).unwrap();
    g.refresh_continuous_state().unwrap();
    if c.id == 8861 {
        assert!(!g.object_has_ability(x, &StaticAbility::haste()));
        apply_state_based_actions_with(&mut g, &mut First).unwrap();
        assert!(is_attacking(g.combat.as_ref().unwrap(), x));
    }
    if c.id == 8859 {
        execute_cleanup_step(&mut g);
        g.refresh_continuous_state().unwrap();
        same(&g, x, BEAR);
        same(&g, t, BEAR);
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "token" | "copy" | "exception" => inherit(c),
        "decline" => decline(c),
        "artifact" => artifact(c),
        "skin" => skin(c),
        "legend" => sakashima(c),
        "brudiclad" => brudiclad(c),
        "reflection" => reflection(c),
        "mythos" => mythos(c),
        _ => unreachable!(),
    }
}
