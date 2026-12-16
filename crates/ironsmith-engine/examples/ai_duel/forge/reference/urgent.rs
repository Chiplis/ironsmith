// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_prefer_unblockable_threats() {
    let spell = compile(
        "Remove",
        "Mana cost: {3}\nType: Sorcery\nDestroy target creature.",
    );
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("urgent.txt").lines() {
        cases += 1;
        let f: Vec<_> = line.split_whitespace().collect();
        let (mut g, p, q, _) = setup();
        let mut ai = ForgeController::new(f[4].parse().unwrap());
        ai.set_seat(
            p,
            PROFILES
                .iter()
                .find(|(v, _)| format!("{v:?}") == f[0])
                .unwrap()
                .0,
            &[],
        );
        g.turn.phase = Phase::NextMain;
        g.turn.turn_number = 8;
        g.players[p.index()].life = f[3].parse().unwrap();
        let mut board = vec![];
        for ch in f[1].bytes() {
            let n = match ch {
                b'G' => 6,
                b'U' => 3,
                b'I' => 5,
                _ => (ch - b'0').into(),
            };
            let card = creature("Probe", (n, n)).mana_cost(mana(3));
            let def = match ch {
                b'G' => card,
                b'U' => card.unblockable(),
                b'I' => card.indestructible(),
                _ => card.flying(),
            }
            .build();
            let id = g.create_object_from_definition(&def, q, Zone::Battlefield);
            board.push(id);
        }
        if f[2] != "0" {
            let card = creature("Probe", (1, 1)).mana_cost(mana(3));
            let def = match f[2] {
                "3" => card.flying(),
                "4" => card.reach(),
                _ => card,
            }
            .build();
            let id = g.create_object_from_definition(&def, p, Zone::Battlefield);
            if f[2] == "2" {
                g.tap(id);
            }
        }
        let id = g.create_object_from_definition(&spell, p, Zone::Hand);
        let ctx = PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
        let got = if ai.decide_priority(&g, &ctx) == cast(id) {
            let legal = g.battlefield.iter().copied().map(Target::Object).collect();
            let prompt =
                TargetsContext::new(p, id, "", vec![TargetRequirementContext::single("", legal)]);
            match ai.decide_targets(&g, &prompt).as_slice() {
                [Target::Object(id)] => board.iter().position(|v| v == id).unwrap() as i32,
                _ => -2,
            }
        } else {
            -1
        };
        if got != f[5].parse::<i32>().unwrap() {
            errors.push(format!("{line} got {got}"));
        }
    }
    assert_eq!(cases, 2880);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(16)]
    );
}
