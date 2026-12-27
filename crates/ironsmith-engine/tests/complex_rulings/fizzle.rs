use super::*;
use ironsmith::continuous::EffectTarget;
use ironsmith::decision::SelectFirstDecisionMaker;
use ironsmith::effects::ApplyContinuousEffect;
use ironsmith::game_loop::{
    build_target_assignments, extract_target_requirements_from_program_with_modes,
    resolve_stack_entry_with,
};
use ironsmith::{
    EffectContext, EffectExecutor, Modification, StackEntry, StaticAbility, Target, Until,
};

// Announce all targets while legal, then respond before resolving. Giving shroud
// in place lets us inspect even the illegal target for accidental damage or buffs.
fn stage(g: &mut GameState, id: usize, chosen: &[ObjectId]) {
    let def = card(id);
    let spell = g.create_object_from_definition(&def, A, Zone::Stack);
    let reqs = extract_target_requirements_from_program_with_modes(
        g,
        def.spell_effect.as_ref().unwrap(),
        A,
        Some(spell),
        None,
    );
    let mut entry = StackEntry::new(spell, A);
    entry.targets = chosen.iter().copied().map(Target::Object).collect();
    // Comma-then programs can declare the damage recipient first.
    // Assign the same two creatures in the engine's prompt order.
    if chosen.len() == 2
        && reqs.len() == 2
        && !reqs[0].legal_targets.contains(&entry.targets[0])
        && reqs[0].legal_targets.contains(&entry.targets[1])
        && reqs[1].legal_targets.contains(&entry.targets[0])
    {
        entry.targets.swap(0, 1);
    }
    entry.target_assignments =
        build_target_assignments(&reqs, &entry.targets, 0).unwrap_or_else(|e| {
            panic!(
                "targets {:?} rejected by {:?}: {e:?}",
                entry.targets,
                reqs.iter()
                    .map(|r| (&r.legal_targets, r.min_targets, r.max_targets))
                    .collect::<Vec<_>>()
            )
        });
    if id == 12435 {
        assert!(
            build_target_assignments(&reqs, &entry.targets[1..], 0).is_err(),
            "Combo Attack requires two sources"
        );
    }
    g.push_to_stack(entry);
}

fn grant(g: &mut GameState, target: ObjectId, ability: StaticAbility) {
    ApplyContinuousEffect::new(
        EffectTarget::Specific(target),
        Modification::AddAbility(ability.clone()),
        Until::EndOfTurn,
    )
    .execute(g, &mut EffectContext::new_default(target, B))
    .unwrap();
    g.refresh_continuous_state().unwrap();
    assert!(g.object_has_ability(target, &ability));
}

fn resolve(base: &GameState, illegal: &[ObjectId]) -> GameState {
    let mut g = base.clone();
    for &id in illegal {
        grant(&mut g, id, StaticAbility::shroud());
    }
    resolve_stack_entry_with(&mut g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
    assert!(g.stack.is_empty());
    g
}

fn opponent(g: &mut GameState) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Defender")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(3, 12))
        .build();
    g.create_object_from_definition(&d, B, Zone::Battlefield)
}

fn library(g: &mut GameState) {
    let d = CardDefinitionBuilder::new(CardId::new(), "Canary")
        .card_types(vec![CardType::Land])
        .build();
    g.create_object_from_definition(&d, A, Zone::Library);
}

fn single(id: usize, draw: usize, life: i32, opponent_life: i32) {
    let mut base = game();
    library(&mut base);
    let target = if id == 47033 {
        creature(&mut base, "Ally", 3, 12)
    } else {
        opponent(&mut base)
    };
    if id == 49977 {
        base.tap(target);
    }
    if id == 12918 {
        grant(&mut base, target, StaticAbility::indestructible());
    }
    stage(&mut base, id, &[target]);
    // Compare the same spell with a legal target, a newly shrouded target,
    // and a target that left the battlefield.
    for state in ["legal", "shroud", "gone"] {
        let g = match state {
            "shroud" => resolve(&base, &[target]),
            "gone" => {
                let mut gone = base.clone();
                gone.move_object_by_effect(target, Zone::Exile).unwrap();
                resolve(&gone, &[])
            }
            _ => resolve(&base, &[]),
        };
        let valid = state == "legal";
        let a = g.player(A).unwrap();
        assert_eq!(
            (a.hand.len(), a.life, g.player(B).unwrap().life),
            if valid {
                (draw, 20 + life, 20 + opponent_life)
            } else {
                (0, 20, 20)
            },
            "{state}"
        );
        if id == 56482 {
            assert_eq!(a.land_plays_per_turn, if valid { 2 } else { 1 }, "{state}");
        }
        if id == 12918 && valid {
            assert!(g.battlefield.contains(&target));
        }
        if state == "shroud" {
            assert!(g.battlefield.contains(&target));
            assert_eq!(g.damage_on(target), 0);
            assert_eq!(g.calculated_power(target), Some(3));
        }
    }
}

fn ashes(id: usize) {
    let mut base = game();
    let targets = [creature(&mut base, "Ally", 2, 12), opponent(&mut base)];
    stage(&mut base, id, &targets);
    let masks: &[u8] = if id == 3815 { &[0, 3] } else { &[0, 1, 2] };
    for &mask in masks {
        let illegal: Vec<_> = targets
            .iter()
            .enumerate()
            .filter(|(i, _)| mask & (1 << i) != 0)
            .map(|(_, id)| *id)
            .collect();
        let g = resolve(&base, &illegal);
        assert_eq!(g.player(A).unwrap().life, if mask == 3 { 20 } else { 15 });
        assert_eq!(g.exile.len(), 2 - illegal.len());
        for t in targets {
            assert_eq!(g.battlefield.contains(&t), illegal.contains(&t));
        }
    }
}

fn blink(id: usize) {
    let mut base = game();
    library(&mut base);
    let targets = [
        creature(&mut base, "Ally", 2, 12),
        creature(&mut base, "Friend", 3, 12),
    ];
    stage(&mut base, id, &targets);
    let cases: &[&[ObjectId]] = if id == 32406 {
        &[&[], &targets]
    } else {
        &[&[], &targets[..1], &targets[1..]]
    };
    for &illegal in cases {
        let g = resolve(&base, illegal);
        assert_eq!(
            g.player(A).unwrap().hand.len(),
            usize::from(illegal.len() != 2)
        );
        for t in targets {
            let now = g
                .find_object_by_stable_id(base.object(t).unwrap().stable_id)
                .unwrap();
            assert!(g.battlefield.contains(&now));
            assert_eq!(
                t == now,
                illegal.contains(&t),
                "only legal targets change zones"
            );
        }
    }
}

fn cone(id: usize) {
    let mut base = game();
    let targets = [
        creature(&mut base, "First", 2, 12),
        creature(&mut base, "Second", 3, 12),
        opponent(&mut base),
    ];
    stage(&mut base, id, &targets);
    for mask in 0..8 {
        let illegal: Vec<_> = targets
            .iter()
            .enumerate()
            .filter(|(i, _)| mask & (1 << i) != 0)
            .map(|(_, id)| *id)
            .collect();
        let g = resolve(&base, &illegal);
        for (i, t) in targets.iter().enumerate() {
            assert_eq!(
                g.damage_on(*t),
                if illegal.contains(t) { 0 } else { i as u32 + 1 },
                "mask {mask}, target {i}"
            );
        }
    }
}

fn team(id: usize) {
    let mut base = game();
    let x = creature(&mut base, "First", 2, 12);
    let y = creature(&mut base, "Second", 4, 12);
    let z = opponent(&mut base);
    stage(&mut base, id, &[x, y, z]);
    let cases: &[(&[ObjectId], u32)] = match id {
        5060 => &[(&[], 6), (&[x, y], 0), (&[z], 0)],
        _ => &[(&[], 6), (&[x], 4), (&[y], 2), (&[z], 0)],
    };
    for &(illegal, damage) in cases {
        let g = resolve(&base, illegal);
        assert_eq!(g.damage_on(z), damage, "illegal: {illegal:?}");
        assert_eq!((g.damage_on(x), g.damage_on(y)), (0, 0));
    }
    if id == 13221 {
        base.tap(x);
        let g = resolve(&base, &[]);
        assert_eq!(g.damage_on(z), 4);
        assert!(g.is_tapped(y));
    }
}

// The positive branch is essential: a spell that never deals damage
// would otherwise satisfy every prohibition in the fight and bite rulings.
fn duel(id: usize, reciprocal: bool, power: i32, toughness: i32, counter: u32) {
    let mut base = game();
    let source = creature(&mut base, "Source", 2, 12);
    let victim = opponent(&mut base);
    stage(&mut base, id, &[source, victim]);
    for illegal in [vec![], vec![source], vec![victim], vec![source, victim]] {
        // Distinct companion rulings on Hunter's Edge and Swift Kick
        // exercise loss of controller eligibility while both objects stay in play.
        let g = if matches!(id, 31830 | 64608) {
            let mut switched = base.clone();
            for &obj in &illegal {
                let other = if obj == source { B } else { A };
                switched.set_current_controller(obj, other).unwrap();
                assert_eq!(switched.current_controller(obj), Some(other));
            }
            resolve(&switched, &[])
        } else {
            resolve(&base, &illegal)
        };
        let deals = illegal.is_empty();
        let buff = !illegal.contains(&source);
        assert_eq!(
            g.damage_on(source),
            if deals && reciprocal { 3 } else { 0 },
            "illegal: {illegal:?}"
        );
        assert_eq!(
            g.damage_on(victim),
            if deals { power as u32 } else { 0 },
            "illegal: {illegal:?}"
        );
        assert_eq!(
            g.calculated_power(source),
            Some(if buff { power } else { 2 }),
            "illegal: {illegal:?}"
        );
        assert_eq!(
            g.calculated_toughness(source),
            Some(if buff { toughness } else { 12 }),
            "illegal: {illegal:?}"
        );
        assert_eq!(
            g.counter_count(source, CounterType::PlusOnePlusOne),
            if buff { counter } else { 0 },
            "illegal: {illegal:?}"
        );
    }
}

fn fight(id: usize) {
    duel(id, true, 2, 12, 0);
}
fn bite(id: usize) {
    duel(id, false, 2, 12, 0);
}
fn clear(id: usize) {
    duel(id, false, 3, 13, 0);
}
fn hunter(id: usize) {
    duel(id, false, 3, 13, 1);
}
fn gnaw(id: usize) {
    duel(id, false, 3, 12, 0);
}
fn kick(id: usize) {
    duel(id, true, 3, 12, 0);
}
#[test]
fn r1175() {
    single(1175, 1, 0, 0);
}
#[test]
fn r1200() {
    single(1200, 0, 3, 0);
}
#[test]
fn r3815() {
    ashes(3815);
}
#[test]
fn r3816() {
    ashes(3816);
}
#[test]
fn r5059() {
    team(5059);
}
#[test]
fn r5060() {
    team(5060);
}
#[test]
fn r5851() {
    single(5851, 1, 0, 0);
}
#[test]
fn r6207() {
    single(6207, 1, 0, 0);
}
#[test]
fn r6463() {
    bite(6463);
}
#[test]
fn r6640() {
    single(6640, 1, 0, 0);
}
#[test]
fn r6913() {
    single(6913, 1, 0, 0);
}
#[test]
fn r7467() {
    single(7467, 0, 0, -2);
}
#[test]
fn r10765() {
    single(10765, 0, 0, -2);
}
#[test]
fn r11646() {
    fight(11646);
}
#[test]
fn r11716() {
    clear(11716);
}
#[test]
fn r12435() {
    team(12435);
}
#[test]
fn r12540() {
    team(12540);
}
#[test]
fn r12753() {
    cone(12753);
}
#[test]
fn r12918() {
    single(12918, 0, 0, -2);
}
#[test]
fn r13221() {
    team(13221);
}
#[test]
fn r13474() {
    bite(13474);
}
#[test]
fn r13925() {
    single(13925, 1, 0, 0);
}
#[test]
fn r15374() {
    single(15374, 0, 3, 0);
}
#[test]
fn r16231() {
    single(16231, 1, 0, 0);
}
#[test]
fn r16253() {
    single(16253, 0, 2, 0);
}
#[test]
fn r16731() {
    single(16731, 0, 2, 0);
}
#[test]
fn r18109() {
    single(18109, 1, 0, 0);
}
#[test]
fn r18329() {
    single(18329, 0, 2, 0);
}
#[test]
fn r21402() {
    single(21402, 0, 3, 0);
}
#[test]
fn r21403() {
    single(21403, 0, 3, 0);
}
#[test]
fn r31829() {
    hunter(31829);
}
#[test]
fn r31830() {
    hunter(31830);
}
#[test]
fn r32406() {
    blink(32406);
}
#[test]
fn r32407() {
    blink(32407);
}
#[test]
fn r37246() {
    hunter(37246);
}
#[test]
fn r38024() {
    single(38024, 0, 2, 0);
}
#[test]
fn r41263() {
    single(41263, 1, 0, 0);
}
#[test]
fn r47033() {
    single(47033, 1, 1, 0);
}
#[test]
fn r47098() {
    single(47098, 1, -3, 0);
}
#[test]
fn r49977() {
    single(49977, 1, 0, 0);
}
#[test]
fn r49985() {
    fight(49985);
}
#[test]
fn r51405() {
    bite(51405);
}
#[test]
fn r51406() {
    gnaw(51406);
}
#[test]
fn r56482() {
    single(56482, 1, 2, 0);
}
#[test]
fn r61002() {
    bite(61002);
}
#[test]
fn r64607() {
    kick(64607);
}
#[test]
fn r64608() {
    kick(64608);
}
#[test]
fn r65062() {
    bite(65062);
}
#[test]
fn r65988() {
    bite(65988);
}
#[test]
fn r74285() {
    single(74285, 0, 4, 0);
}
