// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_temporary_and_permanent_control() {
    let spells = [
        "Gain control of target creature.",
        "Gain control of target creature until end of turn.",
        "Gain control of target permanent.",
        "Gain control of target permanent until end of turn.",
    ]
    .map(|text| compile("Steal", &format!("Mana cost: {{1}}\nType: Instant\n{text}")));
    let types = cards();
    let mut errors = [0; 4];
    let mut diff = vec![];
    let mut count = 0;
    let mut boards = std::collections::HashMap::new();
    for line in include_str!("control.txt").lines() {
        count += 1;
        let f: Vec<_> = line.split_whitespace().collect();
        let kind = f[0].parse::<usize>().unwrap();
        let p = PlayerId::from_index(0);
        let (mut g, all, id) = boards
            .entry((kind, f[1], f[2]))
            .or_insert_with(|| {
                let mut g = GameState::new(["A", "B", "C"].map(String::from).to_vec(), 20);
                let mut all = vec![];
                for (seat, group) in ["5P", f[1], f[2]].iter().enumerate() {
                    for ch in group.bytes().filter(|&ch| ch != b'-') {
                        let i = card_index(ch);
                        let obj = g.create_object_from_definition(
                            &types[i],
                            PlayerId::from_index(seat as u8),
                            Zone::Battlefield,
                        );
                        if seat > 0 {
                            all.push(Target::Object(obj));
                        }
                    }
                }
                let id = g.create_object_from_definition(&spells[kind], p, Zone::Hand);
                (g, all, id)
            })
            .clone();
        g.turn.active_player = PlayerId::from_index(f[4].parse().unwrap());
        g.turn.turn_number = 7;
        (g.turn.phase, g.turn.step) = match f[3] {
            "0" => (Phase::FirstMain, None),
            "1" => (Phase::Combat, Some(Step::BeginCombat)),
            "2" => (Phase::Combat, Some(Step::DeclareAttackers)),
            "3" => (Phase::Combat, Some(Step::DeclareBlockers)),
            _ => (Phase::NextMain, None),
        };
        let mut ai = ForgeController::new(7);
        let ctx = PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
        let mut got = -1;
        if ai.decide_priority(&g, &ctx) == cast(id) {
            let req = TargetRequirementContext::single("", all.iter().rev().copied().collect());
            let c = TargetsContext::new(p, id, "", vec![req]);
            let answer = ai.decide_targets(&g, &c);
            got = all
                .iter()
                .position(|t| answer.as_slice() == [*t])
                .map_or(-2, |i| i as i32);
        }
        if got != f[5].parse::<i32>().unwrap() {
            if errors[kind] < 5 {
                diff.push(format!("{line} got {got}"));
            }
            errors[kind] += 1;
        }
    }
    assert_eq!(count, 3840);
    assert_eq!(errors, [0; 4], "{diff:?}");
}

pub(super) fn card_index(key: u8) -> usize {
    b"12345DITVBHWPAE0FL"
        .iter()
        .position(|&a| a == key)
        .unwrap()
}

pub(super) fn cards() -> Vec<ironsmith::cards::CardDefinition> {
    let mut types = super::fight_tests::fighters();
    for (key, text) in [
        ("B", "Mana cost: {1}\nType: Artifact"),
        ("H", "Mana cost: {11}\nType: Artifact"),
        ("W", "Mana cost: {3}\nType: Planeswalker\nLoyalty: 5"),
        ("P", "Mana cost: {5}\nType: Planeswalker\nLoyalty: 2"),
        ("A", "Mana cost: {7}\nType: Artifact"),
        ("E", "Mana cost: {8}\nType: Enchantment"),
        ("0", "Mana cost: {5}\nType: Creature\nPower/Toughness: 0/6"),
        (
            "F",
            "Mana cost: {3}\nType: Creature\nPower/Toughness: 5/5\nDefender",
        ),
        ("L", "Type: Basic Land — Forest"),
    ] {
        types.push(compile(&format!("Probe{key}"), text));
    }
    types
}
