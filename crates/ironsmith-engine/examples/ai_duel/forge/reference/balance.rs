// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_equalization() {
    let spells = [
        compile(
            "Fair Division",
            "Mana cost: {2}\nType: Sorcery\nEach player chooses a number of lands they control equal to the number of lands controlled by the player who controls the fewest, then sacrifices the rest. Players discard cards and sacrifice creatures the same way.",
        ),
        compile(
            "Universal Reduction",
            "Mana cost: {2}\nType: Sorcery\nEach player chooses a number of permanents they control equal to the number of permanents controlled by the player who controls the fewest, then sacrifices the rest. Each player discards cards the same way.",
        ),
        compile(
            "Second Reckoning",
            "Mana cost: {2}\nType: Sorcery\nEach player chooses a number of lands they control equal to the number of lands controlled by the player who controls the fewest, then sacrifices the rest. Players sacrifice creatures and discard cards the same way.",
        ),
    ];
    let forest = compile("Forest", "Type: Basic Land — Forest");
    let rock = compile("Rock", "Mana cost: {2}\nType: Artifact");
    let bear = creature("Probe", (2, 2)).mana_cost(mana(3)).build();
    let mut count = 0;
    let mut misses = [0; 3];
    for line in include_str!("balance.txt").lines() {
        let f: Vec<_> = line
            .split_whitespace()
            .map(|v| v.parse::<usize>().unwrap())
            .collect();
        let seats = f.len() - 5;
        let mut g = GameState::new((0..seats).map(|i| format!("P{i}")).collect(), 20);
        let p = PlayerId::from_index(0);
        g.turn.active_player = p;
        g.turn.turn_number = 8;
        g.turn.phase = if f[1] == 1 {
            Phase::FirstMain
        } else {
            Phase::NextMain
        };
        g.turn.step = None;
        for (i, &code) in f[5..].iter().enumerate() {
            let who = PlayerId::from_index(i as u8);
            for (def, n, zone) in [
                (&forest, code % 6, Zone::Battlefield),
                (&bear, (code / 6) % 6, Zone::Battlefield),
                (&rock, (code / 36) % 3, Zone::Battlefield),
                (&bear, code / 108, Zone::Hand),
            ] {
                for _ in 0..n {
                    g.create_object_from_definition(def, who, zone);
                }
            }
        }
        g.players[seats - 1].life = 9;
        let k = if f[0] == 0 && count % 4 == 2 { 2 } else { f[0] };
        let id = g.create_object_from_definition(&spells[k], p, Zone::Hand);
        let mut m = Memory::new(f[2] as u64);
        let (score, _) = spell::cast(
            &g,
            p,
            id,
            g.object(id).unwrap(),
            &ironsmith::CastingMethod::Normal,
            &mut m,
        );
        let got = (score > 0, m.percent_roll() as usize);
        if got != (f[3] == 1, f[4]) {
            if misses[k] < 3 {
                eprintln!("{line} {k} {got:?}")
            }
            misses[k] += 1;
        }
        count += 1;
    }
    assert_eq!(count, 1920);
    assert_eq!(misses, [0; 3]);
}
