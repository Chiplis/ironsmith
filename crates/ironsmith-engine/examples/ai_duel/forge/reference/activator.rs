// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_reusable_abilities() {
    let abilities = [
        "This creature deals 1 damage to any target.",
        "Tap target creature.",
    ]
    .map(|text| {
        compile(
            "Host",
            &format!("Mana cost: {{2}}\nType: Creature\nPower/Toughness: 1/1\n{{T}}: {text}"),
        )
    });
    let ally = creature("Ally", (3, 3)).mana_cost(mana(3)).build();
    let mut errors = [0, 0];
    let mut count = 0;
    let (mut g, p, q, _) = setup_profile(Profile::Default);
    let mut prior = None;
    let mut units = Vec::new();
    let mut host = ObjectId::new();
    for line in include_str!("activator.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<i32>().unwrap();
        let mode = n(1) as usize;
        let key = (mode, f[2], f[3]);
        if prior != Some(key) {
            prior = Some(key);
            g = setup_profile(Profile::Default).0;
            host = g.create_object_from_definition(&abilities[mode], p, Zone::Battlefield);
            g.remove_summoning_sickness(host);
            if n(2) == 1 {
                let id = g.create_object_from_definition(&ally, p, Zone::Battlefield);
                g.remove_summoning_sickness(id);
            }
            units.clear();
            for k in f[3].chars().filter(|&k| k != '-') {
                let size = match k {
                    'C' => 1,
                    'F' => 2,
                    'S' | 'T' | 'D' => 4,
                    _ => k.to_digit(10).unwrap() as i32,
                };
                let card = creature("Other", (size, size)).mana_cost(mana(3));
                let d = match k {
                    'C' => card.deathtouch(),
                    'F' => card.flying(),
                    'D' => card.defender(),
                    _ => card,
                }
                .build();
                let id = g.create_object_from_definition(&d, q, Zone::Battlefield);
                if k == 'S' {
                    g.set_summoning_sick(id);
                } else {
                    g.remove_summoning_sickness(id);
                }
                if k == 'T' {
                    g.tap(id);
                }
                units.push(id);
            }
        }
        g.turn.active_player = if n(4) == 0 { p } else { q };
        (g.turn.phase, g.turn.step) = match n(5) {
            0 => (Phase::Beginning, Some(Step::Upkeep)),
            1 => (Phase::FirstMain, None),
            2 => (Phase::Combat, Some(Step::BeginCombat)),
            3 => (Phase::Combat, Some(Step::DeclareAttackers)),
            4 => (Phase::Combat, Some(Step::DeclareBlockers)),
            5 => (Phase::NextMain, None),
            _ => (Phase::Ending, Some(Step::End)),
        };
        g.combat = (g.turn.phase == Phase::Combat).then(ironsmith::CombatState::default);
        g.players[q.index()].life = n(6);
        let mut m = Memory::new(7);
        m.profile = java_profile(f[0]);
        let act = g
            .object(host)
            .unwrap()
            .abilities
            .iter()
            .find_map(|a| match &a.kind {
                AbilityKind::Activated(a) => Some(a),
                _ => None,
            })
            .unwrap();
        let (score, plan) =
            spell::program_score(&g, p, host, &act.effects, false, Some(act), &mut m);
        let who = if score <= 0 {
            -1
        } else {
            match plan.announcement.targets.as_deref() {
                Some([Target::Player(player)]) if *player == q => 0,
                Some([Target::Object(id)]) => units
                    .iter()
                    .position(|x| x == id)
                    .map_or(-2, |i| i as i32 + 1),
                _ => -3,
            }
        };
        let got = [who, m.roll(100) as i32];
        if got != [n(7), n(8)] {
            if errors[mode] < 6 {
                eprintln!("{line} {got:?} {} {:?}", score, plan.kind);
            }
            errors[mode] += 1;
        }
        count += 1;
    }
    assert_eq!(count, 10752);
    assert_eq!(errors, [0, 0]);
}
