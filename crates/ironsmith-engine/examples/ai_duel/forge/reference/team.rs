// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_team_and_free_for_all_damage() {
    let flame = compile(
        "Flame",
        "Mana cost: {1}\nType: Sorcery\nFlame deals 3 damage to any target.",
    );
    let seats = [0, 1, 2, 3].map(PlayerId::from_index);
    let mut cases = 0;
    for line in include_str!("team.txt").lines() {
        let row: Vec<i32> = line
            .split_whitespace()
            .map(|v| v.parse().unwrap())
            .collect();
        let mut g = GameState::new(["A", "B", "C", "D"].map(String::from).to_vec(), 20);
        if row[0] == 1 {
            g.enable_team_vs_team(vec![seats[..2].to_vec(), seats[2..].to_vec()])
                .unwrap();
        }
        let seat = row[1] as usize;
        let p = seats[seat];
        for i in 1..4 {
            g.players[(seat + i) % 4].life = row[i + 1];
        }
        g.turn.active_player = p;
        g.turn.turn_number = 8;
        g.turn.phase = Phase::NextMain;
        g.turn.step = None;
        let id = g.create_object_from_definition(&flame, p, Zone::Hand);
        let mut ai = ForgeController::new(7);
        let ctx = PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
        let chosen = if ai.decide_priority(&g, &ctx) == cast(id) {
            let legal = seats.map(Target::Player).to_vec();
            let c =
                TargetsContext::new(p, id, "", vec![TargetRequirementContext::single("", legal)]);
            match ai.decide_targets(&g, &c).as_slice() {
                [Target::Player(victim)] => victim.index() as i32,
                _ => panic!("invalid damage target {line}"),
            }
        } else {
            -1
        };
        assert_eq!(chosen, row[5], "{line}");
        cases += 1;
    }
    assert_eq!(cases, 360);
}
