//! Turn-long changes bind to the objects and values at resolution.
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
        generate_and_queue_step_triggers, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    rules::state_based::apply_state_based_actions_with,
    turn::execute_cleanup_step,
};
const BF: Zone = Zone::Battlefield;
const P: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct Pick {
    choice: Option<ObjectId>,
    target: Option<Target>,
    decline: bool,
    number: Option<u32>,
}
impl DecisionMaker for Pick {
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
fn done(g: &mut GameState) {
    execute_cleanup_step(g);
    g.refresh_continuous_state().unwrap();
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
fn grant(g: &mut GameState, x: ObjectId, a: StaticAbility) {
    change(g, x, Modification::AddAbility(a));
}
fn give(g: &mut GameState, n: &str, z: Zone) -> ObjectId {
    g.create_object_from_definition(&d(n), A, z)
}
fn stats(g: &GameState, x: ObjectId) -> (i32, i32) {
    (g.current_power(x).unwrap(), g.current_toughness(x).unwrap())
}
fn announce(g: &mut GameState, c: &Case, t: Option<ObjectId>, mode: Option<usize>) {
    let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let mut e = StackEntry::new(x, A);
    e.targets = t.map(Target::Object).into_iter().collect();
    e.chosen_modes = mode.map(|i| vec![i]);
    g.push_to_stack(e);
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
fn same(g: &GameState, x: ObjectId, y: ObjectId, a: StaticAbility) {
    assert!(g.object_has_ability(x, &a), "missing on original creature");
    assert!(!g.object_has_ability(y, &a), "applied to later creature");
}
fn team(c: &Case) {
    let mut g = game();
    let a = bear(&mut g);
    let b = add(&mut g, BEAR, B);
    let v = add(&mut g, "Sol Ring", A);
    let mut removed = None;
    let mut source = None;
    match c.id {
        3674 | 45215 | 60869 | 64166 | 38399 => {
            let x = permanent(&mut g, c);
            g.remove_summoning_sickness(x);
            if c.id == 3674 {
                change(
                    &mut g,
                    a,
                    Modification::AddCardTypes(vec![CardType::Artifact]),
                );
            }
            if c.id == 45215 {
                add(&mut g, "Gingerbrute", A);
            }
            if c.id == 60869 {
                g.add_counters(x, CounterType::Loyalty, 5).unwrap();
            }
            activate(
                &mut g,
                x,
                0,
                match c.id {
                    3674 => "r",
                    45215 => "5gg",
                    64166 => "gg",
                    _ => "",
                },
                None,
            );
        }
        1465 | 2413 | 35856 | 46398 | 6774 | 62136 => {
            let x = permanent(&mut g, c);
            if c.id == 1465 {
                grant(&mut g, a, StaticAbility::flying());
            }
            if c.id == 46398 {
                removed = Some(add(&mut g, "Serra Angel", A));
            }
            if c.id == 6774 {
                removed = Some(give(&mut g, "Serra Angel", Zone::Graveyard));
            }
            if c.id == 62136 {
                for t in [Subtype::Cleric, Subtype::Rogue, Subtype::Wizard] {
                    let z = bear(&mut g);
                    typ(&mut g, z, t);
                }
            }
            combat(&mut g, x, None);
        }
        38455 => {
            source = Some(entry(&mut g, c, None));
        }
        5370 => {
            let x = permanent(&mut g, c);
            let z = g.create_object_from_definition(&d("Forest"), B, Zone::Hand);
            g.move_object_by_effect(z, BF).unwrap();
            let q = pending(&mut g);
            stack(&mut g, q, x, 1, None);
        }
        _ => {
            if c.id == 33333 {
                g.add_counters(a, P, 1).unwrap();
                give(&mut g, BEAR, Zone::Library);
            }
            if c.id == 24586 {
                g.tap(a);
            }
            if c.id == 9571 {
                give(&mut g, "Lightning Bolt", Zone::Exile);
                give(&mut g, "Giant Growth", Zone::Graveyard);
                give(&mut g, "Opt", Zone::Graveyard);
            }
            if c.id == 71038 {
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::BeginCombat);
            }
            if matches!(c.id, 69887 | 69888) {
                removed = Some(add(&mut g, "Plains", A));
                add(&mut g, "Island", A);
            }
            announce(&mut g, c, None, matches!(c.id, 24897 | 62788).then_some(0));
        }
    }
    let during = bear(&mut g);
    resolve(
        &mut g,
        Pick {
            decline: c.id == 53852,
            ..Default::default()
        },
    );
    if let Some(x) = removed {
        out(&mut g, x);
    }
    if c.id == 1465 {
        change(&mut g, a, Modification::RemoveAllAbilities);
        grant(&mut g, during, StaticAbility::flying());
    }
    if c.id == 38399 {
        boost(&mut g, a);
    }
    let late = bear(&mut g);
    if c.id == 33333 {
        g.add_counters(late, P, 1).unwrap();
    }
    if c.id == 3674 {
        change(
            &mut g,
            late,
            Modification::AddCardTypes(vec![CardType::Artifact]),
        );
    }
    g.refresh_continuous_state().unwrap();
    pt(&mut g, b, 2, 2);
    if c.id != 33333 {
        pt(&mut g, late, 2, 2);
    }
    let (p, t) = match c.id {
        1465 | 5370 | 7621 | 38455 | 45215 | 9571 | 33333 => (3, 3),
        3674 | 60869 | 62136 => (3, 2),
        24897 => (4, 2),
        53852 => (2, 5),
        64166 | 62788 | 69887 | 69888 => (4, 4),
        35856 | 38399 => (5, 5),
        73399 => (9, 9),
        _ => (2, 2),
    };
    if c.id != 71038 {
        pt(&mut g, a, p, t);
    }
    if !matches!(c.id, 1465 | 33333 | 3674 | 38399 | 71038) {
        pt(&mut g, during, p, t);
    }
    match c.id {
        1465 | 3674 => pt(&mut g, during, 2, 2),
        2413 => same(&g, a, late, StaticAbility::first_strike()),
        3464 | 58755 => {
            assert_eq!(count(&g, a, false), 1);
            assert_eq!(count(&g, late, false), 0);
            assert_eq!(count(&g, b, false), 0);
        }
        5370 | 35856 | 69887 | 69888 => {
            same(&g, a, late, StaticAbility::trample());
            animate(&mut g, v);
            pt(&mut g, v, 3, 3);
            assert!(!g.object_has_ability(v, &StaticAbility::trample()));
        }
        6774 | 46398 => {
            same(&g, a, late, StaticAbility::flying());
            same(&g, a, late, StaticAbility::vigilance());
        }
        24586 => {
            assert!(!g.is_tapped(a));
            same(&g, a, late, StaticAbility::flying());
            same(&g, a, late, StaticAbility::double_strike());
        }

        33333 | 38399 | 62136 | 71038 => same(&g, a, late, StaticAbility::indestructible()),
        38455 => {
            let x = source.unwrap();
            let boosted = stats(&g, x);
            done(&mut g);
            let base = stats(&g, x);
            assert_eq!(boosted, (base.0 + 1, base.1 + 1));
        }
        56345 => same(&g, a, late, StaticAbility::first_strike()),
        60869 => same(&g, a, late, StaticAbility::lifelink()),
        _ => {}
    }
}
fn shrink(c: &Case) {
    let mut g = game();
    let x = creature(&mut g, "First", 7, 7);
    let y = add(&mut g, BEAR, B);
    if c.id == 31616 {
        grant(&mut g, x, StaticAbility::indestructible());
    }
    announce(&mut g, c, None, None);
    let z = if c.id == 44070 {
        add(&mut g, "Swamp", A);
        Some(add(&mut g, "Swamp", A))
    } else {
        None
    };
    pop(&mut g);
    if let Some(z) = z {
        out(&mut g, z);
    }
    let late = add(
        &mut g,
        if c.id == 31616 { "Darksteel Myr" } else { BEAR },
        B,
    );
    if c.id == 31616 {
        same(&g, late, x, StaticAbility::indestructible());
        assert_eq!(g.damage_on(x), 5);
    } else {
        pt(&mut g, late, 2, 2);
        let n = if c.id == 58798 { 1 } else { 2 };
        pt(&mut g, x, 7 - n, 7 - n);
        pt(&mut g, y, 2 - n, 2 - n);
    }
    if c.id == 40564 {
        let key = g.object(late).unwrap().stable_id;
        g.mark_damage(late, 2);
        sba(&mut g);
        assert_eq!(
            g.object(g.find_object_by_stable_id(key).unwrap())
                .unwrap()
                .zone,
            Zone::Exile
        );
    }
}
fn combat_pump(c: &Case) {
    let mut g = game();
    let y = bear(&mut g);
    let mut source = y;
    let trigger = matches!(c.id, 72971 | 74302);
    if trigger {
        source = permanent(&mut g, c);
        g.remove_summoning_sickness(source);
    }
    g.remove_summoning_sickness(y);
    let ids = if trigger { vec![source, y] } else { vec![y] };
    if c.id != 72971 {
        let mut early = g.clone();
        early.turn.phase = Phase::Combat;
        early.turn.step = Some(Step::BeginCombat);
        if trigger {
            activate(&mut early, source, 0, "1r", None);
        } else {
            announce(&mut early, c, None, None);
        }
        pop(&mut early);
        attack(&mut early, &ids);
        pt(&mut early, y, 2, 2);
    }
    let q = attack(&mut g, &ids);
    match c.id {
        72971 => stack(&mut g, q, source, 1, None),
        74302 => activate(&mut g, source, 0, "1r", None),
        _ => announce(&mut g, c, None, None),
    }
    pop(&mut g);
    let idle = bear(&mut g);
    g.combat = None;
    g.turn.phase = Phase::NextMain;
    g.turn.step = None;
    let n = match c.id {
        72971 => 0,
        51821 | 74302 => 1,
        _ => 2,
    };
    pt(&mut g, y, 2 + n, 2);
    pt(&mut g, idle, 2, 2);
    match c.id {
        72971 => {
            same(&g, y, idle, StaticAbility::flying());
            same(&g, y, idle, StaticAbility::lifelink());
        }
        51821 => same(&g, y, idle, StaticAbility::first_strike()),
        73707 | 73708 => same(&g, y, idle, StaticAbility::trample()),
        _ => {}
    }
}
fn scaling(c: &Case) {
    let mut g = game();
    let x = permanent(&mut g, c);
    let y = creature(&mut g, "Wing", 5, 4);
    let (p, t) = stats(&g, x);
    let (a, b) = match c.id {
        1433 | 17169 | 28967 | 38132 | 44078 | 70231 => {
            let ty = match c.id {
                17169 => Subtype::Pirate,
                28967 => Subtype::Cleric,
                38132 => Subtype::Elemental,
                44078 => Subtype::Goblin,
                _ => Subtype::Bear,
            };
            typ(&mut g, y, ty);
            attackers(&mut g, x, &[x, y]);
            pop(&mut g);
            match c.id {
                1433 | 28967 | 38132 => (2, 0),
                70231 => (5, 5),
                _ => (1, 1),
            }
        }
        31271 | 52254 => {
            for i in 1..=2 {
                attackers(&mut g, x, &[x]);
                pop(&mut g);
                pt(&mut g, x, p + 2 * i, t);
                g.combat = None;
            }
            (4, 0)
        }
        14002 => {
            typ(&mut g, y, Subtype::Elemental);
            activate(&mut g, x, 0, "2rg", None);
            pop(&mut g);
            (2, 2)
        }
        28469 => {
            let k = g.move_object_by_effect(y, Zone::Graveyard).unwrap();
            activate(&mut g, x, 0, "3b", None);
            pop(&mut g);
            pt(&mut g, x, p + 1, t + 1);
            out(&mut g, k);
            pt(&mut g, x, p + 1, t + 1);
            return;
        }
        38476 | 62294 => {
            bear(&mut g);
            combat(&mut g, x, None);
            let mut h = g.clone();
            out(&mut h, y);
            pop(&mut h);
            pt(&mut h, x, p, t);
            assert_eq!(h.player(A).unwrap().life, 20);
            pop(&mut g);
            if c.id == 38476 {
                assert_eq!(g.player(A).unwrap().life, 21);
            }
            (1, 1)
        }
        _ => unreachable!(),
    };
    pt(&mut g, x, p + a, t + b);
    out(&mut g, y);
    pt(&mut g, x, p + a, t + b);
}
fn single(c: &Case) {
    let mut g = game();
    let y = bear(&mut g);
    match c.id {
        20284 => {
            play(&mut g, &c.def, &[y], Pick::default());
            pt(&mut g, y, 4, 4);
            typ(&mut g, y, Subtype::Wizard);
            pt(&mut g, y, 4, 4);
        }
        24072 => {
            for _ in 0..2 {
                give(&mut g, BEAR, Zone::Library);
            }
            play(&mut g, &c.def, &[y], Pick::default());
            pt(&mut g, y, 3, 2);
            assert_eq!(g.draw_cards(A, 1).len(), 1);
            pt(&mut g, y, 3, 2);
        }
        29045 | 29046 => {
            let x = g.create_object_from_definition(&c.def, A, Zone::Graveyard);
            play(&mut g, &c.def, &[y], Pick::default());
            pt(&mut g, y, 7, 7);
            out(&mut g, x);
            g.create_object_from_definition(&c.def, A, Zone::Graveyard);
            g.create_object_from_definition(&c.def, A, Zone::Graveyard);
            pt(&mut g, y, 7, 7);
        }
        31701 => {
            for before in [true, false] {
                let mut h = g.clone();
                let x = add(&mut h, "Huatli, Warrior Poet", A);
                announce(&mut h, c, Some(y), None);
                if before {
                    out(&mut h, x);
                }
                pop(&mut h);
                if !before {
                    out(&mut h, x);
                } else {
                    add(&mut h, "Huatli, Warrior Poet", A);
                }
                pt(&mut h, y, if before { 4 } else { 6 }, 2);
            }
        }
        42121 => {
            announce(&mut g, c, Some(y), None);
            bear(&mut g);
            pop(&mut g);
            pt(&mut g, y, 4, 4);
        }
        74320 => {
            let x = give(&mut g, BEAR, Zone::Hand);
            play(&mut g, &c.def, &[y], Pick::default());
            pt(&mut g, y, 3, 1);
            out(&mut g, x);
            pt(&mut g, y, 3, 1);
        }
        56898 | 56899 => {
            let x = permanent(&mut g, c);
            g.add_counters(x, CounterType::Lore, 1).unwrap();
            activate(&mut g, x, 0, "3", Some(y));
            g.add_counters(x, CounterType::Lore, 2).unwrap();
            if c.id == 56898 {
                out(&mut g, x);
            }
            pop(&mut g);
            pt(&mut g, y, 5, 5);
            if c.id == 56899 {
                g.add_counters(x, CounterType::Lore, 1).unwrap();
                pt(&mut g, y, 5, 5);
            }
        }
        59070 | 29775 => {
            let x = permanent(&mut g, c);
            assert!(g.attach_object_to_target(x, AttachmentTarget::Object(y)));
            let z = if c.id == 59070 {
                attackers(&mut g, x, &[y]);
                bear(&mut g)
            } else {
                combat(&mut g, x, None);
                give(&mut g, BEAR, Zone::Hand)
            };
            resolve(
                &mut g,
                Pick {
                    choice: Some(y),
                    ..Default::default()
                },
            );
            pt(&mut g, y, 3, 3);
            out(&mut g, z);
            pt(&mut g, y, 3, 3);
        }
        30552 => {
            let x = permanent(&mut g, c);
            assert!(g.attach_object_to_target(x, AttachmentTarget::Object(y)));
            let enemy = add(&mut g, BEAR, B);
            let aura = play(&mut g, &d("Pacifism"), &[enemy], Pick::default());
            assert_eq!(
                g.object(aura).unwrap().attached_to,
                Some(AttachmentTarget::Object(enemy))
            );
            pt(&mut g, y, 3, 3);
            out(&mut g, aura);
            pt(&mut g, y, 2, 2);
        }
        23926 => {
            let a = play(&mut g, &c.def, &[y], Pick::default());
            let z = bear(&mut g);
            activate(&mut g, a, 0, "r", None);
            assert!(g.attach_object_to_target(a, AttachmentTarget::Object(z)));
            pop(&mut g);
            out(&mut g, a);
            pt(&mut g, z, 3, 2);
            pt(&mut g, y, 2, 2);
        }
        4313 => {
            let x = permanent(&mut g, c);
            change(&mut g, y, Modification::SetColors(ColorSet::RED));
            combat(&mut g, x, Some(y));
            pop(&mut g);
            change(&mut g, y, Modification::SetColors(ColorSet::WHITE));
            pt(&mut g, y, 4, 2);
            assert!(g.object_has_ability(y, &StaticAbility::trample()));
            assert!(!g.object_has_ability(y, &StaticAbility::vigilance()));
        }
        3266 | 35707 => {
            let mut party = vec![];
            for ty in [Subtype::Rogue, Subtype::Wizard, Subtype::Warrior] {
                let a = bear(&mut g);
                typ(&mut g, a, ty);
                party.push(a);
            }
            if c.id == 3266 {
                let x = permanent(&mut g, c);
                combat(&mut g, x, Some(y));
            } else {
                entry(&mut g, c, Some(y));
            }
            pop(&mut g);
            for a in party {
                out(&mut g, a);
            }
            let n = if c.id == 3266 {
                assert!(g.object_has_ability(y, &StaticAbility::flying()));
                3
            } else {
                5
            };
            pt(&mut g, y, n, n);
        }
        6639 => {
            let a = add(&mut g, "Sol Ring", A);
            add(&mut g, "Ornithopter", A);
            add(&mut g, "Bonesplitter", A);
            let x = entry(&mut g, c, None);
            let (p, t) = stats(&g, x);
            pop(&mut g);
            out(&mut g, a);
            pt(&mut g, x, p + 3, t + 3);
            assert!(g.object_has_ability(x, &StaticAbility::haste()));
        }
        72940 => {
            let x = permanent(&mut g, c);
            let (p, t) = stats(&g, x);
            let z = play(&mut g, &d(BEAR), &[], Pick::default());
            let q = pending(&mut g);
            stack(&mut g, q, x, 1, None);
            boost(&mut g, z);
            pop(&mut g);
            pt(&mut g, x, p + 2, t);
        }
        16614 => {
            let x = entry(&mut g, c, None);
            pop(&mut g);
            let sq: Vec<_> = g
                .objects_in_zone(BF)
                .into_iter()
                .filter(|&o| g.current_has_subtype(o, Subtype::Squirrel))
                .collect();
            assert_eq!(sq.len(), 4);
            for &z in &sq {
                pt(&mut g, z, 2, 2);
            }
            out(&mut g, x);
            for z in sq {
                pt(&mut g, z, 1, 1);
            }
        }
        36844 => {
            let x = permanent(&mut g, c);
            play(&mut g, &d("Raise the Alarm"), &[], Pick::default());
            let z = g
                .objects_in_zone(BF)
                .into_iter()
                .find(|&o| g.current_has_subtype(o, Subtype::Soldier) && o != x)
                .unwrap();
            pt(&mut g, z, 2, 2);
            let k = g.object(z).unwrap().stable_id;
            g.mark_damage(z, 1);
            activate(&mut g, x, 1, "", None);
            assert_eq!(g.stack.len(), 1);
            sba(&mut g);
            assert!(
                !g.find_object_by_stable_id(k)
                    .is_some_and(|id| g.object(id).unwrap().zone == BF)
            );
        }
        _ => unreachable!(),
    }
}
fn line(c: &Case) {
    struct Aim(ObjectId, ObjectId);
    impl DecisionMaker for Aim {
        fn decide_targets(&mut self, _: &GameState, ctx: &TargetsContext) -> Vec<Target> {
            let targets = [Target::Object(self.0), Target::Object(self.1)];
            ctx.requirements
                .iter()
                .map(|r| {
                    *targets
                        .iter()
                        .find(|t| r.legal_targets.contains(t))
                        .unwrap()
                })
                .collect()
        }
    }
    let mut g = game();
    let x = permanent(&mut g, c);
    let a = bear(&mut g);
    let other = bear(&mut g);
    let b = add(&mut g, BEAR, B);
    let helper = add(&mut g, BEAR, B);
    let unstickered = (c.id == 39074).then(|| g.clone());
    let sticker = g.add_accessible_pt_sticker(A, 0, 4, 3);
    g.apply_pt_sticker(a, sticker).unwrap();
    g.invalidate_continuous_state_public();
    pt(&mut g, a, 4, 3);
    g.remove_summoning_sickness(a);
    g.remove_summoning_sickness(other);
    fund(&mut g, "3g");
    let action = action(&g, x, 0).unwrap();
    act(&mut g, A, action, &mut Aim(b, a)).unwrap();
    assert_eq!(
        g.stack.last().unwrap().targets,
        vec![Target::Object(b), Target::Object(a)]
    );
    let legal = |h: &GameState, pairs| {
        ironsmith::combat_state::declare_blockers(h, &mut h.combat.clone().unwrap(), pairs).is_ok()
    };
    if c.id == 39072 {
        for n in 1..=3 {
            let mut h = g.clone();
            if n & 1 == 1 {
                grant(&mut h, b, StaticAbility::shroud());
            }
            if n & 2 == 2 {
                grant(&mut h, a, StaticAbility::shroud());
            }
            pop(&mut h);
            attack(&mut h, &[a, other]);
            assert!(legal(&h, vec![(b, other)]));
        }
    }
    pop(&mut g);
    if let Some(mut bare) = unstickered {
        // No public operation removes a sticker in place. Keep identical
        // objects and transfer just the actual resolved requirement into
        // the unstickered branch. This isolates declaration legality.
        assert_eq!(bare.object(a).unwrap().stable_id, g.object(a).unwrap().stable_id);
        assert_eq!(g.sticker_characteristic_total(a, false), 4);
        assert_eq!(bare.sticker_characteristic_total(a, false), 0);
        bare.remove_summoning_sickness(a);
        bare.remove_summoning_sickness(other);
        let mut control = bare.clone();
        attack(&mut control, &[a, other]);
        control.turn.step = Some(Step::DeclareBlockers);
        assert!(legal(&control, vec![(b, other)]));
        assert_eq!(g.effect_store.restriction_effects.len(), 1);
        bare.effect_store.restriction_effects = g.effect_store.restriction_effects.clone();
        bare.invalidate_continuous_state_public();
        attack(&mut bare, &[a, other]);
        bare.turn.step = Some(Step::DeclareBlockers);
        assert!(legal(&bare, vec![(b, a)]));
        assert!(!legal(&bare, vec![(b, other)]));
    }
    if c.id == 39069 {
        let mut h = g.clone();
        attack(&mut h, &[other]);
        assert!(legal(&h, vec![]));
    }
    if c.id == 39071 {
        grant(&mut g, a, StaticAbility::menace());
    }
    attack(&mut g, &[a, other]);
    g.turn.step = Some(Step::DeclareBlockers);
    assert!(!legal(&g, vec![]));
    assert!(!legal(&g, vec![(helper, a)]));
    assert!(legal(&g, vec![(b, a), (helper, a)]));
    if c.id == 39071 {
        assert!(!legal(&g, vec![(b, a)]));
        g.tap(helper);
        assert!(legal(&g, vec![]));
        assert!(legal(&g, vec![(b, other)]));
    }
    if c.id == 39073 {
        g.tap(b);
        assert!(legal(&g, vec![]));
        g.untap(b);
        grant(&mut g, a, StaticAbility::flying());
        assert!(legal(&g, vec![(b, other)]));
    }
}
fn gallery(c: &Case) {
    use ironsmith::special_actions::{RoomDoor, SpecialAction, perform};
    let left = matches!(c.id, 17768 | 17769);
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g.turn.turn_number = 2;
    g.turn.step = None;
    for d in &c.faces {
        g.register_linked_face_definition(d);
    }
    let a = bear(&mut g);
    let b = bear(&mut g);
    let z = bear(&mut g);
    if c.id == 17777 {
        play(&mut g, &d("Diminish"), &[a], Pick::default());
        pt(&mut g, a, 1, 1);
    }
    if c.id == 17772 {
        boost(&mut g, a);
        g.add_counters(a, P, 1).unwrap();
    }
    let old = g.create_object_from_definition(&c.faces[0], A, Zone::Hand);
    let key = g.object(old).unwrap().stable_id;
    g.push_to_stack(StackEntry::ability(
        old,
        A,
        vec![ironsmith::Effect::new(
            ironsmith::effects::MoveToZoneEffect::new(
                ironsmith::ChooseSpec::SpecificObject(old),
                BF,
                false,
            ),
        )],
    ));
    pop(&mut g);
    let room = g.find_object_by_stable_id(key).unwrap();
    assert!(g.room_has_no_unlocked_door(room));
    let door = if left {
        RoomDoor::Current
    } else {
        RoomDoor::Linked
    };
    for p in c.faces[usize::from(!left)]
        .card
        .mana_cost
        .as_ref()
        .unwrap()
        .pips()
    {
        use ironsmith::ManaSymbol::*;
        let pool = &mut g.player_mut(A).unwrap().mana_pool;
        match p[0] {
            Generic(n) => pool.add(Colorless, n as u32),
            s => pool.add(s, 1),
        }
    }
    perform(
        SpecialAction::UnlockRoomDoor {
            room_id: room,
            door,
        },
        &mut g,
        A,
        &mut First,
    )
    .unwrap();
    g.refresh_continuous_state().unwrap();
    match c.id {
        17767 => {
            pt(&mut g, a, 3, 3);
            let key = g.object(a).unwrap().stable_id;
            g.mark_damage(a, 2);
            sba(&mut g);
            pt(&mut g, a, 3, 3);
            out(&mut g, z);
            pt(&mut g, a, 2, 2);
            sba(&mut g);
            assert_eq!(
                g.object(g.find_object_by_stable_id(key).unwrap())
                    .unwrap()
                    .zone,
                Zone::Graveyard
            );
        }
        17772 => {
            pt(&mut g, a, 7, 7);
            boost(&mut g, b);
            g.add_counters(b, P, 1).unwrap();
            pt(&mut g, b, 7, 7);
        }
        17777 => {
            pt(&mut g, a, 3, 3);
            play(&mut g, &d("Diminish"), &[a], Pick::default());
            pt(&mut g, a, 1, 1);
            pt(&mut g, b, 3, 3);
        }
        17769 => {
            for toy in [true, false] {
                let mut h = g.clone();
                if toy {
                    typ(&mut h, z, Subtype::Toy);
                }
                h.turn.phase = Phase::Combat;
                h.turn.step = Some(Step::DeclareAttackers);
                let mut co = CombatState::default();
                let mut q = TriggerQueue::new();
                let ds = [a, b, z].map(|x| {
                    h.remove_summoning_sickness(x);
                    AttackerDeclaration {
                        creature: x,
                        target: AttackTarget::Player(if x == z { PlayerId(2) } else { B }),
                    }
                });
                ironsmith::apply_attacker_declarations(&mut h, &mut co, &mut q, &ds).unwrap();
                assert_eq!(
                    q.entries.iter().filter(|e| e.source == room).count(),
                    if toy { 1 } else { 2 }
                );
            }
        }
        17768 => {
            let hero = add(&mut g, "Hero of Bladehold", A);
            g.remove_summoning_sickness(hero);
            typ(&mut g, hero, Subtype::Toy);
            let q = attack(&mut g, &[hero]);
            assert!(q.entries.iter().all(|e| e.source != room));
            stack(&mut g, q, hero, 2, None);
            pop(&mut g);
            pop(&mut g);
            assert_eq!(g.combat.as_ref().unwrap().attackers.len(), 3);
            assert!(pending(&mut g).entries.iter().all(|e| e.source != room));
        }
        _ => unreachable!(),
    }
}
fn special(c: &Case) {
    let mut g = game();
    let x = permanent(&mut g, c);
    match c.id {
        2985 => {
            let y = add(&mut g, BEAR, B);
            grant(&mut g, y, StaticAbility::shroud());
            activate(&mut g, x, 1, "1", None);
            pop(&mut g);
            let z = add(&mut g, "Nimble Mongoose", B);
            same(&g, z, y, StaticAbility::shroud());
        }
        15018 => {
            let y = bear(&mut g);
            let z = g.create_object_from_definition(&c.def, B, BF);
            let (p, t) = stats(&g, z);
            activate(&mut g, x, 0, "rgw", None);
            super::prepare::copy_as(&mut g, x, y);
            assert_eq!(g.current_name(x), g.current_name(y));
            pop(&mut g);
            pt(&mut g, x, 5, 5);
            pt(&mut g, y, 5, 5);
            pt(&mut g, z, p, t);
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "team" => team(c),
        "shrink" => shrink(c),
        "combat" => combat_pump(c),
        "scaling" => scaling(c),
        "single" => single(c),
        "line" => line(c),
        "gallery" => gallery(c),
        "special" => special(c),
        _ => unreachable!(),
    }
}
