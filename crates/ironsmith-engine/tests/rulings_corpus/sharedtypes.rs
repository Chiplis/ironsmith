//! Party and creature subtypes before and after trigger and resolution checkpoints.
use super::myriad::fund;
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, AttackerInfo,
    CardType::*,
    CombatState, LegalAction, ManaCost, StackEntry, StaticAbility, Step, Subtype, Supertype,
    Target, TriggerQueue, Until, apply_attacker_declarations, compute_legal_actions,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    game_loop::{
        build_target_assignments, execute_combat_damage_step,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, queue_combat_damage_triggers, resolve_stack_entry_with,
        try_drain_pending_trigger_events, validate_stack_entry_targets,
    },
    ids::StableId,
    resolution::ResolutionProgram as Program,
};
fn fixture(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace(',',"").replace(' ',"-"),"faces":[n]}))
        .remove(0)
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn trigger(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn ability(d: &CardDefinition, index: usize) -> Program {
    d.abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Triggered(t) => Some(t.effects.clone()),
            AbilityKind::Activated(t) => Some(t.effects.clone()),
            _ => None,
        })
        .nth(index)
        .unwrap()
}
fn aim(g: &mut GameState, mut entry: StackEntry, p: &Program, targets: Vec<Target>) {
    let req = requirements(
        g,
        p,
        entry.controller,
        Some(entry.object_id),
        entry.chosen_modes.as_deref(),
    );
    entry.target_assignments = build_target_assignments(&req, &targets, 0).unwrap();
    entry.targets = targets;
    g.push_to_stack(entry);
    assert!(
        !validate_stack_entry_targets(g, g.stack.last().unwrap())
            .unwrap()
            .2
    );
}
fn attack(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    let list: Vec<_> = ids
        .iter()
        .map(|&creature| {
            g.remove_summoning_sickness(creature);
            AttackerDeclaration {
                creature,
                target: AttackTarget::Player(B),
            }
        })
        .collect();
    apply_attacker_declarations(g, &mut combat, &mut q, &list).unwrap();
    g.combat = Some(combat);
    q
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn key(g: &GameState, id: ObjectId) -> StableId {
    g.object(id).unwrap().stable_id
}
fn now(g: &GameState, s: StableId) -> ObjectId {
    g.find_object_by_stable_id(s).unwrap()
}
fn put(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, A, Zone::Battlefield)
}
fn spell(g: &mut GameState, d: &CardDefinition, ts: Vec<Target>) {
    let x = g.create_object_from_definition(d, A, Zone::Stack);
    let e = StackEntry::new(x, A);
    if ts.is_empty() {
        g.push_to_stack(e)
    } else {
        aim(g, e, d.spell_effect.as_ref().unwrap(), ts)
    }
    resolve(g)
}
fn use_ability(g: &mut GameState, c: &Case, x: ObjectId, i: usize, ts: Vec<Target>) {
    let p = ability(&c.def, i);
    let e = StackEntry::ability(x, A, p.clone());
    if ts.is_empty() {
        g.push_to_stack(e)
    } else {
        aim(g, e, &p, ts)
    }
}
fn card(types: &[Subtype]) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Artifact, Creature])
        .subtypes(types.to_vec())
        .power_toughness(PowerToughness::fixed(2, 6))
        .build()
}
fn unit(g: &mut GameState, types: &[Subtype]) -> ObjectId {
    put(g, &card(types))
}
fn has(g: &GameState, x: ObjectId, t: Subtype) -> bool {
    g.current_has_subtype(x, t)
}
fn enter(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let x = g.create_object_from_definition(d, A, Zone::Stack);
    let k = key(g, x);
    g.push_to_stack(StackEntry::new(x, A));
    resolve(g);
    g.refresh_continuous_state().unwrap();
    let x = now(g, k);
    assert!(g.battlefield.contains(&x));
    x
}
fn sba(g: &mut GameState) {
    ironsmith::game_loop::check_and_apply_sbas_with(g, &mut TriggerQueue::new(), &mut First)
        .unwrap();
    g.refresh_continuous_state().unwrap();
}
fn make(n: &str, types: &[CardType], ts: &[Subtype], legend: bool) -> CardDefinition {
    let mut b = CardDefinitionBuilder::new(CardId::new(), n)
        .card_types(types.to_vec())
        .subtypes(ts.to_vec());
    if legend {
        b = b.supertypes(vec![Supertype::Legendary]);
    }
    if types.contains(&Creature) {
        b = b.power_toughness(PowerToughness::fixed(2, 3));
    }
    if types.contains(&Planeswalker) {
        b = b.loyalty(4);
    }
    b.build()
}
fn upkeep(g: &mut GameState, p: PlayerId) -> TriggerQueue {
    g.turn.active_player = p;
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn from(g: &mut GameState, mut q: TriggerQueue, x: ObjectId, n: usize) {
    q.entries.retain(|e| e.source == x);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn cast_action(g: &GameState, s: ObjectId) -> Option<LegalAction> {
    let menu = if g.object(s).unwrap().zone == Zone::Command {
        ironsmith::decision::compute_commander_actions(g, A)
    } else {
        compute_legal_actions(g, A)
    };
    menu.unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==s))
}
const BF: Zone = Zone::Battlefield;
const GY: Zone = Zone::Graveyard;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn use_on(g: &mut GameState, c: &Case, x: ObjectId, i: usize, y: ObjectId) {
    use_ability(g, c, x, i, vec![Target::Object(y)]);
    resolve(g);
    g.refresh_continuous_state().unwrap();
}
fn inert(ts: &[CardType]) -> CardDefinition {
    make("Typed", ts, &[], false)
}
fn stock(g: &mut GameState, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&inert(&[Land]), A, Zone::Library);
    }
}
fn combat_damage(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    let mut co = CombatState::default();
    for &x in ids {
        co.attackers.push(AttackerInfo {
            creature: x,
            target: AttackTarget::Player(B),
        });
    }
    g.combat = Some(co.clone());
    let ev = execute_combat_damage_step(g, &co, false);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(g, &ev, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn step(g: &mut GameState, x: ObjectId, n: usize) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::BeginCombat);
    g.mark_combat_phase_started();
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    from(g, q, x, n);
}
fn can(g: &GameState, b: ObjectId, x: ObjectId) -> bool {
    ironsmith::combat_state::declare_blockers(g, &mut g.combat.clone().unwrap(), vec![(b, x)])
        .is_ok()
}
const PARTY: [Subtype; 4] = [
    Subtype::Rogue,
    Subtype::Cleric,
    Subtype::Wizard,
    Subtype::Warrior,
];
fn full(c: &Case) {
    for mode in 0..4 {
        let mut g = game();
        let x = put(&mut g, &c.def);
        let mut rest = PARTY
            .into_iter()
            .filter(|&t| !has(&g, x, t))
            .collect::<Vec<_>>();
        assert_eq!(rest.len(), 3);
        let missing = rest.pop().unwrap();
        let y = unit(&mut g, &rest);
        unit(&mut g, &[rest[0]]);
        let block = g.create_object_from_definition(&card(&[]), B, BF);
        let fourth = (mode != 0).then(|| unit(&mut g, &[missing]));
        step(&mut g, x, usize::from(mode != 0));
        if mode == 0 {
            assert!(g.stack.is_empty());
            continue;
        }
        let t = fourth.unwrap();
        let live = mode != 1;
        if mode != 3 {
            g.move_object_by_effect(t, Zone::Exile).unwrap();
        }
        if mode == 2 {
            unit(&mut g, &[missing]);
        }
        let target = g.stack.last().unwrap().targets.first().copied();
        resolve(&mut g);
        if mode == 3 {
            g.move_object_by_effect(t, Zone::Exile).unwrap();
        }
        g.refresh_continuous_state().unwrap();
        match c.id {
            3266 | 3269 => {
                let Some(Target::Object(z)) = target else {
                    panic!("expected Archpriest target")
                };
                assert_eq!(g.object_has_ability(z, &StaticAbility::flying()), live);
                assert_eq!(
                    g.current_toughness(z),
                    Some((if z == x { 2 } else { 6 }) + i32::from(live))
                );
            }
            39101 => {
                attack(&mut g, &[y]);
                assert_eq!(can(&g, block, y), !live);
            }
            44449 | 44452 | 44455 => {
                assert_eq!(g.counter_count(y, PLUS), u32::from(live));
                assert_eq!(g.object_has_ability(y, &StaticAbility::deathtouch()), live);
            }
            45425 => {
                stock(&mut g, 1);
                let q = combat_damage(&mut g, &[y]);
                from(&mut g, q, y, usize::from(live));
                if live {
                    resolve(&mut g);
                    assert_eq!(g.player(A).unwrap().hand.len(), 1);
                }
            }
            62134 => {
                assert_eq!(g.current_power(y), Some(2 + i32::from(live)));
                assert_eq!(
                    g.object_has_ability(y, &StaticAbility::indestructible()),
                    live
                );
            }
            _ => unreachable!(),
        }
    }
}
fn counted(c: &Case) {
    let mut g = game();
    let y = unit(&mut g, &[Subtype::Cleric]);
    let x = put(&mut g, &c.def);
    let n = g.current_power(x).unwrap();
    if c.id == 35707 {
        use_ability(&mut g, c, x, 0, vec![Target::Object(y)]);
    } else {
        let q = attack(&mut g, &[x]);
        from(&mut g, q, x, 1);
    }
    let z = unit(&mut g, &[Subtype::Wizard]);
    resolve(&mut g);
    g.move_object_by_effect(z, Zone::Exile).unwrap();
    if c.id == 35707 {
        assert_eq!(
            (g.current_power(y), g.current_toughness(y)),
            (Some(5), Some(9))
        );
    } else {
        assert_eq!(g.current_power(x), Some(n + 3));
    }
}
fn party(c: &Case) {
    for full in [true, false] {
        let mut g = game();
        let x = (c.id != 13740).then(|| put(&mut g, &c.def));
        stock(&mut g, 5);
        for t in [Subtype::Cleric, Subtype::Warrior] {
            unit(&mut g, &[t]);
        }
        if c.id == 13740 {
            unit(&mut g, &[Subtype::Rogue]);
        }
        if full {
            unit(&mut g, &[Subtype::Wizard]);
        }
        if c.id == 13740 {
            let y = g.create_object_from_definition(&fixture("Grizzly Bears"), A, Zone::Hand);
            let k = key(&g, y);
            spell(&mut g, &c.def, vec![]);
            assert_eq!(
                g.object(now(&g, k)).unwrap().zone,
                if full { Zone::Stack } else { Zone::Hand }
            );
        } else {
            let x = x.unwrap();
            let q = combat_damage(&mut g, &[x]);
            from(&mut g, q, x, 1);
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), if full { 3 } else { 0 });
            assert_eq!(g.player(A).unwrap().graveyard.len(), usize::from(!full));
        }
    }
}
fn everywhere(c: &Case) {
    for z in [
        BF,
        Zone::Command,
        Zone::Exile,
        GY,
        Zone::Hand,
        Zone::Library,
        Zone::Stack,
    ] {
        let mut g = game();
        let x = g.create_object_from_definition(&c.def, A, z);
        for t in PARTY {
            assert!(has(&g, x, t), "{z:?} {t:?}");
        }
        assert!(!has(&g, x, Subtype::Goblin));
    }
}
fn team(c: &Case) {
    for i in 0..3 {
        let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
        g.enable_two_headed_giant(vec![vec![A, PlayerId(2)], vec![B, PlayerId(3)]])
            .unwrap();
        g.turn.active_player = A;
        g.turn.priority_player = Some(A);
        g.turn.turn_number = 2;
        let x = put(&mut g, &c.def);
        let n = g.current_power(x).unwrap();
        let y = g.create_object_from_definition(
            &card(&[Subtype::Warrior]),
            if i == 0 { B } else { PlayerId(2) },
            BF,
        );
        let q = attack(&mut g, &[x]);
        from(&mut g, q, x, usize::from(i != 0));
        if i == 0 {
            continue;
        }
        if i == 1 {
            g.move_object_by_effect(y, Zone::Exile).unwrap();
        }
        resolve(&mut g);
        if i == 2 {
            g.move_object_by_effect(y, Zone::Exile).unwrap();
        }
        assert_eq!(g.current_power(x), Some(n + i32::from(i == 2)));
    }
}
fn attack_counts(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let n = g.current_power(x).unwrap();
    let ty = if matches!(c.id, 8961 | 54074) {
        Subtype::Aurochs
    } else {
        Subtype::Goblin
    };
    let y = unit(&mut g, &[ty, Subtype::Elf]);
    let z = unit(&mut g, &[ty]);
    let idle = unit(&mut g, &[ty]);
    let no = unit(&mut g, &[Subtype::Elf]);
    let q = attack(&mut g, &[x, y, z, no]);
    from(&mut g, q, x, 1);
    if c.id == 27690 {
        g.move_object_by_effect(y, Zone::Exile).unwrap();
    }
    resolve(&mut g);
    if c.id == 44078 {
        g.move_object_by_effect(idle, Zone::Exile).unwrap();
    }
    assert_eq!(
        g.current_power(x),
        Some(n + if c.id == 44078 { 3 } else { 2 })
    );
}
fn coven(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    creature(&mut g, "Small", 1, 2);
    creature(&mut g, "Huge", 8, 8);
    creature(&mut g, "Middle", 4, 4);
    let small = g.create_object_from_definition(&card(&[]), B, BF);
    let big = g.create_object_from_definition(&fixture("Craw Wurm"), B, BF);
    step(&mut g, x, 1);
    resolve(&mut g);
    attack(&mut g, &[x]);
    assert!(!can(&g, small, x));
    assert!(can(&g, big, x));
    let mut co = g.combat.clone().unwrap();
    ironsmith::combat_state::declare_blockers(&g, &mut co, vec![(big, x)]).unwrap();
    g.combat = Some(co);
    change(
        &mut g,
        big,
        Modification::SetPowerToughness {
            power: 1.into(),
            toughness: 1.into(),
            sublayer: ironsmith::continuous::PtSublayer::Setting,
        },
    );
    sba(&mut g);
    assert_eq!(g.current_power(big), Some(1));
    assert!(g.combat.as_ref().unwrap().blockers.contains_key(&x));
}
fn tribe(c: &Case) {
    let mut g = game();
    match c.id {
        15904 => {
            put(&mut g, &c.def);
            let x = unit(
                &mut g,
                &[Subtype::Zombie, Subtype::Skeleton, Subtype::Vampire],
            );
            let y = unit(&mut g, &[Subtype::Elf]);
            assert_eq!(
                (g.current_power(x), g.current_toughness(x)),
                (Some(3), Some(7))
            );
            assert_eq!(g.current_power(y), Some(2));
        }
        28150 => {
            let x = put(&mut g, &c.def);
            let y = g.create_object_from_definition(
                &make(
                    "Hybrid",
                    &[Artifact, Creature],
                    &[Subtype::Food, Subtype::Elf, Subtype::Warrior],
                    true,
                ),
                B,
                BF,
            );
            let q = attack(&mut g, &[x]);
            from(&mut g, q, x, 1);
            resolve(&mut g);
            assert!(
                has(&g, y, Subtype::Coward)
                    && !has(&g, y, Subtype::Warrior)
                    && !has(&g, y, Subtype::Elf)
            );
            assert!(
                g.current_has_supertype(y, Supertype::Legendary)
                    && g.current_has_card_type(y, Artifact)
                    && has(&g, y, Subtype::Food)
            );
        }
        4317 => {
            put(&mut g, &c.def);
            let x = unit(&mut g, &[Subtype::Elf]);
            g.add_counters(x, CounterType::Gold, 1).unwrap();
            g.refresh_continuous_state().unwrap();
            assert!(has(&g, x, Subtype::Wall) && has(&g, x, Subtype::Elf));
            assert!(g.object_has_ability(x, &StaticAbility::defender()));
        }
        11644 => {
            put(&mut g, &c.def);
            let t = unit(&mut g, &[Subtype::Spirit]);
            let y = enter(&mut g, &card(&[]));
            let q = pending(&mut g);
            from(&mut g, q, y, 1);
            assert_eq!(g.stack[0].targets, vec![Target::Object(t)]);
            resolve(&mut g);
            assert_eq!(g.damage_on(t), 3);
        }
        1093 => {
            let y = g.create_object_from_definition(&c.def, B, BF);
            let x = unit(&mut g, &[]);
            let mut q = attack(&mut g, &[x]);
            let mut co = g.combat.clone().unwrap();
            ironsmith::game_loop::apply_blocker_declarations(
                &mut g,
                &mut co,
                &mut q,
                &[ironsmith::decision::BlockerDeclaration {
                    blocker: y,
                    blocking: x,
                }],
                B,
            )
            .unwrap();
            g.combat = Some(co);
            from(&mut g, q, y, 1);
            resolve(&mut g);
            assert!(
                has(&g, y, Subtype::Giant)
                    && has(&g, y, Subtype::Bird)
                    && !has(&g, y, Subtype::Wall)
            );
        }
        19352 => {
            let x = put(&mut g, &c.def);
            let y = put(&mut g, &fixture("Serra Angel"));
            use_on(&mut g, c, x, 1, y);
            assert!(has(&g, y, Subtype::Bird) && !has(&g, y, Subtype::Angel));
            assert!(g.object_has_ability(y, &StaticAbility::vigilance()));
        }
        59892 => {
            let y = put(&mut g, &c.def);
            let x = put(&mut g, &fixture("Aven Brigadier"));
            assert!(has(&g, y, Subtype::Bird));
            assert_eq!(g.current_power(y), Some(2));
            g.move_object_by_effect(x, Zone::Exile).unwrap();
            assert_eq!(g.current_power(y), Some(1));
        }
        31239 => {
            let x = put(&mut g, &c.def);
            let y = enter(&mut g, &card(&[Subtype::Goblin]));
            enter(&mut g, &card(&[Subtype::Goblin]));
            enter(&mut g, &card(&[Subtype::Elf]));
            g.move_object_by_effect(y, GY).unwrap();
            use_ability(&mut g, c, x, 0, vec![Target::Player(B)]);
            resolve(&mut g);
            assert_eq!(g.player(B).unwrap().life, 18);
        }
        28784 => {
            for t in [Subtype::Elf, Subtype::Vampire, Subtype::Merfolk] {
                g.create_object_from_definition(&card(&[t]), A, GY);
            }
            spell(&mut g, &c.def, vec![]);
            let h = &g.player(A).unwrap().hand;
            assert_eq!(h.len(), 2);
            assert!(h.iter().all(|&x| !has(&g, x, Subtype::Elf)));
        }
        68462 => {
            let x = g.create_object_from_definition(&card(&[Subtype::Elf]), A, GY);
            let y = g.create_object_from_definition(&card(&[Subtype::Cleric]), A, GY);
            spell(&mut g, &c.def, vec![Target::Object(x), Target::Object(y)]);
            assert_eq!(g.battlefield.len(), 2);
        }
        66734 => {
            put(&mut g, &c.def);
            let d = CardDefinitionBuilder::new(CardId::new(), "All four")
                .card_types(vec![Creature])
                .subtypes(PARTY.to_vec())
                .mana_cost(ManaCost::from_generic(3))
                .power_toughness(PowerToughness::fixed(1, 1))
                .build();
            let x = g.create_object_from_definition(&d, A, Zone::Hand);
            fund(&mut g, "1");
            assert!(cast_action(&g, x).is_none());
            fund(&mut g, "1");
            assert!(cast_action(&g, x).is_some());
        }
        72213 => {
            let x = put(&mut g, &c.def);
            let y = g.create_object_from_definition(&card(&[Subtype::Survivor]), B, BF);
            let b = g.create_object_from_definition(&card(&[Subtype::Elf]), B, BF);
            attack(&mut g, &[x]);
            assert!(!can(&g, y, x) && can(&g, b, x));
            g.move_object_by_effect(x, GY).unwrap();
            trigger(&mut g);
            resolve(&mut g);
            assert_eq!(g.current_controller(y), Some(A));
            assert_eq!(g.current_controller(b), Some(B));
        }
        _ => unreachable!(),
    }
}
fn spawn(c: &Case) {
    let mut g = game();
    match c.id {
        27689 => {
            let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.object_mut(x).unwrap().x_value = Some(2);
            let mut e = StackEntry::new(x, A);
            e.x_value = Some(2);
            g.push_to_stack(e);
            resolve(&mut g);
        }
        27724 | 27761 => spell(&mut g, &c.def, vec![]),
        27745 | 68951 => {
            let x = put(&mut g, &c.def);
            use_ability(&mut g, c, x, 0, vec![]);
            resolve(&mut g);
        }
        31818 => {
            enter(&mut g, &c.def);
            trigger(&mut g);
            resolve(&mut g);
        }
        17893 => {
            let x = put(&mut g, &c.def);
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(Step::End);
            let mut q = TriggerQueue::new();
            ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
            from(&mut g, q, x, 1);
            resolve(&mut g);
        }
        _ => unreachable!(),
    }
    let tokens: Vec<_> = g
        .battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ironsmith::ObjectKind::Token)
        .collect();
    assert_eq!(
        tokens.len(),
        match c.id {
            31818 | 27724 => 3,
            68951 | 17893 => 1,
            _ => 2,
        }
    );
    for x in tokens {
        let (n, t) = match c.id {
            27689 => ("Goblin Token", Subtype::Goblin),
            27724 => ("Goblin Scout Token", Subtype::Scout),
            27745 => ("Goblin Soldier Token", Subtype::Soldier),
            27761 => ("Goblin Wizard Token", Subtype::Wizard),
            68951 => ("Voja", Subtype::Wolf),
            17893 => ("Sculpture Token", Subtype::Sculpture),
            _ => ("Knight Token", Subtype::Knight),
        };
        assert_eq!(g.current_name(x).as_deref(), Some(n));
        assert!(has(&g, x, t));
        if matches!(c.id, 27689 | 27724 | 27745 | 27761) {
            assert!(has(&g, x, Subtype::Goblin));
        }
        if c.id == 31818 {
            assert_eq!(g.current_colors(x), Some(ironsmith::ColorSet::WHITE));
            assert!(g.object_has_ability(x, &StaticAbility::first_strike()));
            assert!(!g.object_has_ability(
                x,
                &StaticAbility::protection(ironsmith::ability::ProtectionFrom::Color(
                    ironsmith::ColorSet::BLACK
                ))
            ));
        }
        if c.id == 17893 {
            change(&mut g, x, Modification::SetSubtypes(vec![Subtype::Elf]));
            assert!(!has(&g, x, Subtype::Sculpture));
        }
    }
}
fn check_type(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        match c.id {
            46966 | 67855 => {
                let x = put(&mut g, &c.def);
                let t = if c.id == 46966 {
                    Subtype::Snake
                } else {
                    Subtype::Thopter
                };
                unit(&mut g, &[if yes { t } else { Subtype::Elf }]);
                let q = upkeep(&mut g, A);
                from(&mut g, q, x, usize::from(!yes));
                if !yes {
                    resolve(&mut g);
                    assert_eq!(
                        g.battlefield.iter().filter(|&&z| has(&g, z, t)).count(),
                        if c.id == 46966 { 1 } else { 5 }
                    );
                }
            }
            61874 => {
                let printed = if yes { Subtype::Otter } else { Subtype::Elf };
                let x = unit(&mut g, &[printed]);
                change(
                    &mut g,
                    x,
                    Modification::SetSubtypes(vec![if yes { Subtype::Elf } else { Subtype::Bird }]),
                );
                let k = key(&g, x);
                stock(&mut g, 1);
                spell(&mut g, &c.def, vec![Target::Object(x)]);
                assert!(has(&g, now(&g, k), printed));
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(yes));
            }
            45428 => {
                let t = enter(
                    &mut g,
                    &card(&[if yes { Subtype::Wizard } else { Subtype::Elf }]),
                );
                if yes {
                    g.move_object_by_effect(t, GY).unwrap();
                } else {
                    change(&mut g, t, Modification::AddSubtypes(vec![Subtype::Wizard]));
                }
                let x = put(&mut g, &c.def);
                let b = g.create_object_from_definition(&card(&[]), B, BF);
                attack(&mut g, &[x]);
                assert_eq!(can(&g, b, x), !yes);
            }
            53215 | 61174 => {
                let y = unit(&mut g, &[]);
                let t = if yes {
                    vec![Subtype::Elf, Subtype::Human]
                } else {
                    vec![]
                };
                let b = g.create_object_from_definition(&card(&t), B, BF);
                spell(&mut g, &c.def, vec![]);
                if c.id == 53215 {
                    g.push_to_stack(StackEntry::ability(
                        b,
                        B,
                        vec![ironsmith::Effect::deal_damage(
                            2,
                            ironsmith::ChooseSpec::SpecificPlayer(A),
                        )],
                    ));
                    resolve(&mut g);
                    assert_eq!(g.player(A).unwrap().life, if yes { 18 } else { 20 });
                } else {
                    attack(&mut g, &[y]);
                    assert_eq!(can(&g, b, y), yes);
                }
            }
            _ => unreachable!(),
        }
    }
}
fn descendants(c: &Case) {
    let mut g = game();
    let s = put(&mut g, &c.def);
    let ts = if c.id == 16657 {
        vec![]
    } else {
        vec![Subtype::Goblin, Subtype::Wizard]
    };
    let x = unit(&mut g, &ts);
    let found = c.id == 16659;
    let y = g.create_object_from_definition(&card(&[Subtype::Wizard]), A, Zone::Library);
    let k = key(&g, y);
    if !found && c.id != 16657 {
        g.move_object_by_effect(y, Zone::Exile).unwrap();
    }
    g.create_object_from_definition(&card(&[Subtype::Elf]), A, Zone::Library);
    let n = g.player(A).unwrap().library.len();
    let q = combat_damage(&mut g, &[x]);
    from(&mut g, q, s, 1);
    resolve(&mut g);
    assert!(!g.battlefield.contains(&x));
    assert_eq!(g.player(A).unwrap().library.len(), n - usize::from(found));
    assert_eq!(g.battlefield.contains(&now(&g, k)), found);
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "full" => full(c),
        "counted" => counted(c),
        "party" => party(c),
        "everywhere" => everywhere(c),
        "team" => team(c),
        "attack_counts" => attack_counts(c),
        "coven" => coven(c),
        "tribe" => tribe(c),
        "spawn" => spawn(c),
        "check_type" => check_type(c),
        "descendants" => descendants(c),
        _ => unreachable!(),
    }
}
