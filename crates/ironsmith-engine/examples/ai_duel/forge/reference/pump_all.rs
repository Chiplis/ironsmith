// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::game_state::StackEntry;

const SPELLS: [&str; 10] = [
    "Mana cost: {G}\nType: Sorcery\nCreatures you control get +3/+3 and gain trample until end of turn.",
    "Mana cost: {G}\nType: Instant\nNonwhite creatures get -1/-1 until end of turn.",
    "Mana cost: {G}\nType: Sorcery\nAll creatures get -2/-2 until end of turn.",
    "Mana cost: {G}\nType: Instant\nCreatures you control get +1/+1 until end of turn. Untap them.",
    "Mana cost: {G}\nType: Instant\nCreatures target player controls get -2/-0 until end of turn.",
    "Mana cost: {G}\nType: Instant\nCreatures your opponents control get -2/-0 until end of turn.",
    "Mana cost: {G}\nType: Instant\nCreatures target player controls get +1/+1 until end of turn.",
    "Mana cost: {G}\nType: Sorcery\nCreatures you control get +1/+0 and gain haste until end of turn.",
    "Mana cost: {G}\nType: Instant\nCreatures you control get +1/+0 and gain haste until end of turn.",
    "Mana cost: {G}\nType: Instant\nCreatures you control get +1/+1 until end of turn. Untap all lands you control.",
];
const OURS: [&str; 4] = ["2", "33", "123", "1122"];
const THEIRS: [&str; 5] = ["-", "1", "3", "123", "1111"];

#[test]
fn java_mass_pumps_and_curses() {
    let spells = SPELLS.map(|text| compile("Probe Spell", text));
    let sweeper = compile(
        "Pyroclasm",
        "Mana cost: {1}{R}\nType: Sorcery\nPyroclasm deals 2 damage to each creature.",
    );
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let tappers = [1, 2, 3, 4].map(|n| {
        compile(
            "Probe",
            &format!("Mana cost: {{3}}\nType: Creature\nPower/Toughness: {n}/{n}\n{{T}}: You gain 1 life."),
        )
    });
    let mut errors = [0; 10];
    let mut diff = vec![];
    let mut count = 0;
    for line in include_str!("pump_all.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<i64>().unwrap();
        let (spell, ours, theirs, window, stack, seed) = (
            n(1) as usize,
            n(2) as usize,
            n(3) as usize,
            n(4),
            n(5) == 1,
            n(6) as u64,
        );
        let (mut g, p, q, _) = setup();
        g.turn.turn_number = 7;
        g.players[p.index()].life = 7;
        let own = matches!(window, 0 | 1 | 4);
        g.turn.active_player = if own { p } else { q };
        (g.turn.phase, g.turn.step) = match window {
            0 => (Phase::FirstMain, None),
            1 | 3 => (Phase::Combat, Some(Step::DeclareBlockers)),
            2 => (Phase::Combat, Some(Step::DeclareAttackers)),
            _ => (Phase::NextMain, None),
        };
        for _ in 0..5 {
            g.create_object_from_definition(&forest, p, Zone::Battlefield);
        }
        // The haste spells: our creatures are summoning sick and the first
        // has a tap ability on odd boards.
        let haste = matches!(spell, 7 | 8);
        let mut army = |who: PlayerId, board: &str, sick: bool, tap: bool| -> Vec<ObjectId> {
            board
                .bytes()
                .filter(|&k| k != b'-')
                .enumerate()
                .map(|(i, k)| {
                    let size = (k - b'0') as i32;
                    let def = if tap && i == 0 {
                        tappers[size as usize - 1].clone()
                    } else {
                        creature("Probe", (size, size)).mana_cost(mana(3)).build()
                    };
                    let id = g.create_object_from_definition(&def, who, Zone::Battlefield);
                    if sick {
                        g.set_summoning_sick(id);
                    } else {
                        g.remove_summoning_sickness(id);
                    }
                    id
                })
                .collect()
        };
        let us = army(p, OURS[ours], haste, haste && ours % 2 == 1);
        let them = army(q, THEIRS[theirs], false, false);
        if (1..=3).contains(&window) {
            let mut c = ironsmith::CombatState::default();
            let (attackers, blockers, defender) = if own {
                (&us, &them, q)
            } else {
                (&them, &us, p)
            };
            for (i, &a) in attackers.iter().enumerate() {
                c.attackers.push(ironsmith::AttackerInfo {
                    creature: a,
                    target: AttackTarget::Player(defender),
                });
                g.tap(a);
                if window != 2
                    && let Some(&b) = blockers.get(i)
                {
                    c.blockers.insert(a, vec![b]);
                    c.blocked_attackers.insert(a);
                }
            }
            if window == 2 {
                g.tap(us[0]);
            }
            g.combat = Some(c);
        }
        if stack {
            let id = g.create_object_from_definition(&sweeper, q, Zone::Stack);
            g.stack.push(StackEntry::new(id, q));
        }
        let id = g.create_object_from_definition(&spells[spell], p, Zone::Hand);
        let action = cast(id);
        let mut ai = ForgeController::new(seed);
        ai.set_seat(p, java_profile(f[0]), &[]);
        let ctx =
            PriorityContext::new(&g, p, vec![action.clone(), LegalAction::PassPriority]).unwrap();
        let mut got = (0, 0);
        if ai.decide_priority(&g, &ctx) == action {
            got.0 = 1;
            if matches!(spell, 4 | 6) {
                let req = TargetRequirementContext::single(
                    "",
                    vec![Target::Player(p), Target::Player(q)],
                );
                let c = TargetsContext::new(p, id, "", vec![req]);
                got.1 = match ai.decide_targets(&g, &c).as_slice() {
                    [Target::Player(who)] if *who == p => 1,
                    [Target::Player(who)] if *who == q => 2,
                    _ => -1,
                };
            }
        }
        let program = g.object(id).unwrap().spell_effect.clone().unwrap();
        let trigger = i64::from(spell::pump_all::trigger_shortcut(&program) || got.0 == 1);
        if (got.0, got.1, trigger) != (n(7), n(8), n(9)) {
            if errors[spell] < 8 {
                diff.push(format!("{line} got {got:?} {trigger}"));
            }
            errors[spell] += 1;
        }
        count += 1;
    }
    assert_eq!(count, 22400);
    assert_eq!(errors, [0; 10], "{diff:#?}");
}
