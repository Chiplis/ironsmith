//! Compare legal resolutions with a response that invalidates either participant.
//! Keep shrouded creatures in play to detect damage or bonuses leaking onto them.
use super::*;
use ironsmith::{
    Ability, AttackTarget, AttackerInfo, ColorSet, CombatState, EffectContext, EffectExecutor,
    Modification, StackEntry, StaticAbility, Subtype, Supertype, Target, Until,
    continuous::EffectTarget,
    effects::ApplyContinuousEffect,
    game_loop::{
        build_target_assignments, execute_combat_damage_step,
        extract_target_requirements_from_program_with_modes, resolve_stack_entry,
        validate_stack_entry_targets,
    },
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;

fn named(name: &str, route: &str) -> CardDefinition {
    subject(&json!({"route":route, "faces":[name]})).remove(0)
}

fn announce(g: &mut GameState, d: &CardDefinition, ids: &[ObjectId], kind: &str, x: u32) {
    let spell = g.create_object_from_definition(d, A, Zone::Stack);
    let req = extract_target_requirements_from_program_with_modes(
        g,
        d.spell_effect.as_ref().unwrap(),
        A,
        Some(spell),
        None,
    );
    let targets: Vec<_> = ids.iter().copied().map(Target::Object).collect();
    let mut entry = StackEntry::new(spell, A);
    if d.card.name == "Primal Might" {
        entry.x_value = Some(x as _);
    }
    let legal = |ts: &[Target]| build_target_assignments(&req, ts, 0).is_ok();
    if matches!(kind, "require" | "optional" | "same") {
        assert!(!legal(&[]), "spell without targets");
        assert!(!legal(&targets[1..]), "second target alone");
        assert_eq!(
            legal(&targets[..1]),
            kind == "optional",
            "only own creature"
        );
        if kind == "same" {
            assert!(
                !legal(&[targets[0], targets[0]]),
                "Pit Fight cannot target one creature twice"
            );
        }
        if kind == "require" || kind == "optional" {
            assert!(!legal(&[targets[1], targets[0]]), "reversed controllers");
        }
    }
    entry.target_assignments = build_target_assignments(&req, &targets, 0).expect("legal pair");
    entry.targets = targets;
    if kind == "optional" {
        entry.targets.truncate(1);
        entry.target_assignments = build_target_assignments(&req, &entry.targets, 0).unwrap();
    }
    g.push_to_stack(entry);
    assert!(
        !validate_stack_entry_targets(g, g.stack.last().unwrap())
            .unwrap()
            .2
    );
}

fn shroud(g: &mut GameState, id: ObjectId) {
    ApplyContinuousEffect::new(
        EffectTarget::Specific(id),
        Modification::AddAbility(StaticAbility::shroud()),
        Until::EndOfTurn,
    )
    .execute(g, &mut EffectContext::new_default(id, A))
    .unwrap();
}

fn pair(c: &Case, condition: bool) {
    let d = if matches!(c.name.as_str(), "Prepare // Fight" | "Flesh // Blood") {
        &c.faces[1]
    } else {
        &c.def
    };
    let n = d.card.name.as_str();
    let mut base = game();
    let power = if n == "Savage Swipe" && !condition {
        3
    } else {
        2
    };
    let mut first = CardDefinitionBuilder::new(CardId::new(), "Fighter")
        .card_types(vec![CardType::Creature])
        .color_indicator(ColorSet::GREEN)
        .power_toughness(PowerToughness::fixed(power, 9));
    if n == "Ancient Animus" && condition {
        first = first.supertypes(vec![Supertype::Legendary]);
    }
    if n == "Joust" && condition {
        first = first.subtypes(vec![Subtype::Knight]);
    }
    if n == "Horrific Assault" {
        first = first.subtypes(vec![Subtype::Eldrazi]);
    }
    let a = base.create_object_from_definition(
        &first.build(),
        if n == "Mutiny" { B } else { A },
        Zone::Battlefield,
    );
    let second = CardDefinitionBuilder::new(CardId::new(), "Adversary")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(3, 12))
        .color_indicator(ColorSet::GREEN)
        .with_ability(Ability::static_ability(StaticAbility::flying()))
        .build();
    let b = base.create_object_from_definition(
        &second,
        if c.scenario == "same" { A } else { B },
        Zone::Battlefield,
    );
    // Some programs declare the opposing target in a TargetOnlyEffect
    // before processing the friendly creature's conditional bonus.
    let mut targets = if matches!(
        n,
        "Reckless Rage"
            | "Ancient Animus"
            | "Knockout Maneuver"
            | "Outmuscle"
            | "Savage Punch"
            | "Savage Swipe"
            | "Signature Slam"
    ) {
        vec![b, a]
    } else {
        vec![a, b]
    };
    if n == "Betrayal at the Vault" {
        targets.push(base.create_object_from_definition(&second, B, Zone::Battlefield));
    }
    if n == "Mutant's Prey" || n == "Signature Slam" {
        base.add_counters(a, PLUS, 1).unwrap();
    }
    if n == "Signature Slam" {
        let peer = creature(&mut base, "Other modified", 3, 7);
        base.add_counters(peer, PLUS, 1).unwrap();
    }
    if n == "Savage Punch" && condition {
        creature(&mut base, "Ferocious", 4, 5);
    }
    if n == "Duel for Dominance" && condition {
        creature(&mut base, "Third power", 4, 5);
        creature(&mut base, "Second power", 1, 1);
    }
    if n == "Beastie Beatdown" {
        for ty in [
            CardType::Artifact,
            CardType::Land,
            CardType::Creature,
            CardType::Enchantment,
        ] {
            let old = CardDefinitionBuilder::new(CardId::new(), "Past")
                .card_types(vec![ty])
                .build();
            base.create_object_from_definition(&old, A, Zone::Graveyard);
        }
    }
    if n == "Wolf Strike" {
        base.set_daytime(true);
    }
    let x = if condition { 2 } else { 0 };
    announce(&mut base, d, &targets, &c.scenario, x);
    if c.scenario == "require" {
        return;
    }
    if n == "Blizzard Brawl" && condition {
        let snow = CardDefinitionBuilder::new(CardId::new(), "Snowy")
            .card_types(vec![CardType::Land])
            .supertypes(vec![Supertype::Snow])
            .build();
        for _ in 0..3 {
            base.create_object_from_definition(&snow, A, Zone::Battlefield);
        }
    }
    let optional = c.scenario == "optional";
    let masks = if optional || c.scenario == "same" {
        0..=0
    } else if targets.len() == 3 {
        0..=7
    } else {
        0..=3
    };
    for mask in masks {
        // Signature Slam has separate rulings for each missing participant.
        // Pair each with the legal control and both-illegal case.
        if (c.id == 59094 && mask == 2) || (c.id == 59095 && mask == 1) {
            continue;
        }
        let mut g = base.clone();
        let leaves = matches!(n, "Rivals' Duel" | "Betrayal at the Vault" | "Ambuscade");
        for (i, id) in [a, b]
            .into_iter()
            .chain(targets.get(2).copied())
            .enumerate()
        {
            if mask & (1 << i) != 0 {
                if leaves {
                    g.move_object_by_effect(id, Zone::Exile).unwrap();
                } else if id == a && n == "Mutant's Prey" {
                    g.remove_counters(id, PLUS, 1, None, Some(A)).unwrap();
                } else {
                    shroud(&mut g, id);
                }
            }
        }
        g.refresh_continuous_state().unwrap();
        let all = mask == (1 << targets.len()) - 1;
        assert_eq!(
            validate_stack_entry_targets(&g, g.stack.last().unwrap())
                .unwrap()
                .2,
            all,
            "mask {mask}"
        );
        resolve_stack_entry(&mut g).unwrap();
        g.refresh_continuous_state().unwrap();
        let active = mask == 0 && !optional;
        let valid = mask & 1 == 0;
        let (dp, dt, counters) = if valid {
            match n {
                "Ancient Animus" | "Duel for Dominance" if condition => (0, 0, 1),
                "Beastie Beatdown" => (0, 0, 2),
                "Domri's Ambush"
                | "Hunt the Weak"
                | "Savage Stomp"
                | "Felling Blow"
                | "Outmuscle"
                | "Struggle for Skemfar"
                | "Signature Slam" => (0, 0, 1),
                "Ambuscade" | "Assert Perfection" => (1, 0, 0),
                "Blizzard Brawl" if condition => (1, 0, 0),
                "Epic Confrontation" | "Mage Duel" => (1, 2, 0),
                "Bite Down on Crime" => (2, 0, 0),
                "Joust" if condition => (2, 1, 0),
                "Savage Punch" | "Savage Swipe" if condition => (2, 2, 0),
                "Hunt the Hunter" | "Wild Instincts" | "Bridgeworks Battle" | "Savage Smash" => {
                    (2, 2, 0)
                }
                "Primal Might" => (x as i32, x as i32, 0),
                _ => (0, 0, 0),
            }
        } else {
            (0, 0, 0)
        };
        let before = i32::from(n == "Signature Slam" || n == "Mutant's Prey" && valid);
        let expected = power + dp + before + counters;
        if !leaves || valid {
            assert_eq!(
                g.counter_count(a, PLUS),
                (before + counters) as u32,
                "counters, mask {mask}"
            );
            assert_eq!(g.current_power(a), Some(expected), "power, mask {mask}");
            assert_eq!(
                g.current_toughness(a),
                Some(9 + dt + before + counters),
                "toughness, mask {mask}"
            );
            if n == "Nature's Way" {
                for k in [StaticAbility::vigilance(), StaticAbility::trample()] {
                    assert_eq!(g.object_has_ability(a, &k), valid);
                }
            }
            if n == "Blizzard Brawl" {
                assert_eq!(
                    g.object_has_ability(a, &StaticAbility::indestructible()),
                    condition && valid
                );
            }
            if n == "Undercity Uprising" {
                assert_eq!(g.object_has_ability(a, &StaticAbility::deathtouch()), !all);
            }
        }
        if n == "Horrific Assault" {
            assert_eq!(g.player(A).unwrap().life, if all { 20 } else { 23 });
        }
        let fight = matches!(
            n,
            "Ancient Animus"
                | "Blizzard Brawl"
                | "Bridgeworks Battle"
                | "Duel for Dominance"
                | "Epic Confrontation"
                | "Go for Blood"
                | "Hunt the Hunter"
                | "Hunt the Weak"
                | "Joust"
                | "Khalni Ambush"
                | "Mage Duel"
                | "Mutant's Prey"
                | "Outmuscle"
                | "Pit Fight"
                | "Pounce"
                | "Fight"
                | "Primal Might"
                | "Rivals' Duel"
                | "Savage Punch"
                | "Savage Smash"
                | "Savage Stomp"
                | "Savage Swipe"
                | "Struggle for Skemfar"
                | "Titanic Brawl"
                | "Undercity Uprising"
                | "Wild Instincts"
        );
        let (received, dealt) = match n {
            "Reckless Rage" => (if valid { 2 } else { 0 }, if mask & 2 == 0 { 4 } else { 0 }),
            "Grim Contest" if active => (12, 9),
            "Signature Slam" if mask & 2 == 0 => (0, 4 + expected),
            "Betrayal at the Vault" => {
                if mask & 4 == 0 {
                    assert_eq!(g.damage_on(targets[2]), if valid { 2 } else { 0 });
                }
                (0, if mask & 3 == 0 { 2 } else { 0 })
            }
            _ if active => (if fight { 3 } else { 0 }, expected),
            _ => (0, 0),
        };
        if !leaves || valid {
            assert_eq!(g.damage_on(a), received as u32, "first damage, mask {mask}");
        }
        if !leaves || mask & 2 == 0 {
            assert_eq!(g.damage_on(b), dealt as u32, "second damage, mask {mask}");
        }
        assert_eq!(g.player(B).unwrap().life, 20);
    }
}

fn target(g: &mut GameState) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Damage target")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(1, 12))
        .build();
    g.create_object_from_definition(&d, B, Zone::Battlefield)
}
fn power(c: &Case) {
    let mut g = game();
    let permanent = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let (a, p, t) = if c.name == "Streetwise Negotiator" {
        g.add_counters(permanent, PLUS, 2).unwrap();
        (permanent, 2, 4)
    } else {
        let mut builder = CardDefinitionBuilder::new(CardId::new(), "Attacker")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 6));
        if c.name == "Arcades, the Strategist" {
            builder = builder.with_ability(Ability::static_ability(StaticAbility::defender()));
        }
        let d = builder.build();
        (
            g.create_object_from_definition(&d, A, Zone::Battlefield),
            2,
            6,
        )
    };
    g.refresh_continuous_state().unwrap();
    assert_eq!(g.current_power(a), Some(p));
    assert_eq!(g.current_toughness(a), Some(t));
    let mut combat = CombatState::default();
    combat.attackers.push(AttackerInfo {
        creature: a,
        target: AttackTarget::Player(B),
    });
    let mut checkout = g.clone();
    let _ = execute_combat_damage_step(&mut checkout, &combat, false);
    assert_eq!(
        checkout.player(B).unwrap().life,
        20 - t,
        "combat uses toughness"
    );
    let (spell, bonus) = match c.name.as_str() {
        "Huatli, the Sun's Heart" => (named("Domri's Ambush", "domri-s-ambush"), 1),
        "Assault Formation" | "Belligerent Brontodon" => {
            (named("Hunt the Weak", "hunt-the-weak"), 1)
        }
        "High Alert" => (named("Titanic Brawl", "titanic-brawl"), 0),
        "Arcades, the Strategist" => (named("Rabid Bite", "rabid-bite"), 0),
        _ => (named("Pounce", "pounce"), 0),
    };
    let b = target(&mut g);
    announce(&mut g, &spell, &[a, b], "power", 0);
    resolve_stack_entry(&mut g).unwrap();
    assert_eq!(g.damage_on(b), (p + bonus) as u32, "noncombat uses power");
}
fn source(c: &Case) {
    let death = c.name == "Pestilent Spirit";
    let mut g = game();
    g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let a = creature(&mut g, "Dealer", 2, 5);
    let b = target(&mut g);
    for direct in [false, true] {
        let mut state = g.clone();
        if direct {
            announce(
                &mut state,
                &named("Lightning Bolt", "lightning-bolt"),
                &[b],
                "direct",
                0,
            );
        } else {
            announce(&mut state, &named("Pounce", "pounce"), &[a, b], "fight", 0);
        }
        resolve_stack_entry(&mut state).unwrap();
        assert_eq!(state.damage_on(b), if direct { 3 } else { 2 });
        assert_eq!(state.has_deathtouch_damage_since_sba(b), direct && death);
        assert_eq!(
            state.player(A).unwrap().life,
            if direct && !death { 23 } else { 20 }
        );
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "power" => power(c),
        "source" => source(c),
        "require" | "optional" | "same" => pair(c, true),
        "pair" => {
            pair(c, true);
            if matches!(
                c.name.as_str(),
                "Ancient Animus"
                    | "Joust"
                    | "Primal Might"
                    | "Blizzard Brawl"
                    | "Duel for Dominance"
                    | "Savage Swipe"
                    | "Savage Punch"
            ) {
                pair(c, false);
            }
        }
        _ => panic!("unrecognized fight scenario"),
    }
}
