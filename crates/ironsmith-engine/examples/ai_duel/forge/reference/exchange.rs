// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_three_seat_exchanges() {
    let spells = [
        "Exchange life totals with target opponent.",
        "Exchange control of two target creatures.",
        "Exchange the power of target creature with the power of another target creature until end of turn.",
    ].map(|text| compile("Trade",&format!("Mana cost: {{1}}\nType: Sorcery\n{text}")));
    let fighters = super::fight_tests::fighters();
    let mut count = [0; 3];
    let mut errors = [0; 3];
    let mut diff = vec![];
    for line in include_str!("exchange.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let kind = ["ExchangeLife", "ExchangeControl", "ExchangePower"]
            .iter()
            .position(|&s| s == f[0])
            .unwrap();
        count[kind] += 1;
        let mut g = GameState::new(["A", "B", "C"].map(String::from).to_vec(), 20);
        let p = PlayerId::from_index(0);
        g.turn.active_player = p;
        g.turn.phase = Phase::NextMain;
        g.turn.turn_number = 7;
        g.turn.step = None;
        let mut all = vec![];
        for (i, pattern) in f[1..4].iter().enumerate() {
            let owner = PlayerId::from_index(i as u8);
            if kind == 0 {
                g.players[i].life = pattern.parse().unwrap();
                all.push(Target::Player(owner));
            } else {
                for ch in pattern.bytes().filter(|&ch| ch != b'-') {
                    let creature = &fighters[b"12345DITV".iter().position(|&b| b == ch).unwrap()];
                    all.push(Target::Object(g.create_object_from_definition(
                        creature,
                        owner,
                        Zone::Battlefield,
                    )));
                }
            }
        }
        let id = g.create_object_from_definition(&spells[kind], p, Zone::Hand);
        let mut ai = ForgeController::new(7);
        let ctx = PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
        let expected: Vec<i32> = f[4..].iter().map(|v| v.parse().unwrap()).collect();
        let mut got = vec![-1; expected.len()];
        if ai.decide_priority(&g, &ctx) == cast(id) {
            let mut req = TargetRequirementContext::single("", all.iter().rev().copied().collect());
            req.min_targets = expected.len();
            req.max_targets = Some(expected.len());
            let c = TargetsContext::new(p, id, "", vec![req]);
            got = ai
                .decide_targets(&g, &c)
                .iter()
                .map(|t| all.iter().position(|item| item == t).unwrap() as i32)
                .collect();
        }
        if got != expected {
            if errors[kind] < 6 {
                diff.push(format!("{line} got {got:?}"));
            }
            errors[kind] += 1;
        }
    }
    assert_eq!(count, [384, 676, 676]);
    assert_eq!(errors, [0; 3], "{diff:?}");
}
