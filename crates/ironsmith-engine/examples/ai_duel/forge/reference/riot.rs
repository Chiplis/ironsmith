// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_riot_haste_or_counter() {
    let mut definitions = std::collections::HashMap::new();
    let mut cases = 0;
    for line in include_str!("riot.txt").lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        let power = fields[0];
        let abilities = if fields[1] == "true" {
            "Haste, riot"
        } else {
            "Riot"
        };
        let card=definitions.entry((power,abilities)).or_insert_with(||compile("Runner",
            &format!("Mana cost: {{1}}\nType: Creature\nPower/Toughness: {power}/{power}\n{abilities}")));
        let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
        let p = PlayerId::from_index(0);
        let phase = fields[4];
        g.turn.active_player = PlayerId::from_index(u8::from(phase == "4"));
        (g.turn.phase, g.turn.step) = match phase {
            "1" => (Phase::Combat, Some(Step::BeginCombat)),
            "2" => (Phase::Combat, Some(Step::DeclareAttackers)),
            "3" => (Phase::NextMain, None),
            _ => (Phase::FirstMain, None),
        };
        g.players[1].life = fields[2].parse().unwrap();
        g.players[2].life = fields[3].parse().unwrap();
        let id = g.create_object_from_definition(card, p, Zone::Battlefield);
        let c = SelectOptionsContext::new(
            p,
            Some(id),
            "Choose one",
            vec![
                SelectableOption::new(0, "This creature enters with a +1/+1 counter on it"),
                SelectableOption::new(1, "This creature gains haste"),
            ],
            1,
            1,
        );
        assert_eq!(
            ForgeController::new(7).decide_options(&g, &c),
            vec![usize::from(fields[5] == "true")],
            "{line}"
        );
        cases += 1;
    }
    assert_eq!(cases, 900);
}
