// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_take_and_exchange_permanents() {
    let spells = [
        "Gain control of two target creatures.",
        "Gain control of up to three target creatures.",
        "Gain control of two target permanents.",
        "Gain control of up to three target permanents.",
        "Exchange control of two target permanents.",
        "Exchange control of two target artifacts.",
    ]
    .map(|text| compile("Take", &format!("Mana cost: {{1}}\nType: Sorcery\n{text}")));
    let types = super::control_tests::cards();
    let p = PlayerId::from_index(0);
    let mut errors = [0; 6];
    let mut examples = vec![];
    let mut count = 0;
    for line in include_str!("take.txt").lines() {
        count += 1;
        let f: Vec<_> = line.split_whitespace().collect();
        let kind = f[0].parse::<usize>().unwrap();
        let mut g = GameState::new(["A", "B", "C"].map(String::from).to_vec(), 20);
        g.turn.active_player = p;
        g.turn.phase = Phase::FirstMain;
        g.turn.turn_number = 7;
        let mut all = vec![];
        for (seat, group) in f[1..4].iter().enumerate() {
            for key in group.bytes().filter(|&c| c != b'-') {
                let index = super::control_tests::card_index(key);
                let obj = g.create_object_from_definition(
                    &types[index],
                    PlayerId::from_index(seat as u8),
                    Zone::Battlefield,
                );
                all.push(Target::Object(obj));
            }
        }
        let id = g.create_object_from_definition(&spells[kind], p, Zone::Hand);
        let mut ai = ForgeController::new(7);
        let ctx = PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
        let play = ai.decide_priority(&g, &ctx) == cast(id);
        let expected = f[4..]
            .iter()
            .map(|v| v.parse::<usize>().unwrap())
            .collect::<Vec<_>>();
        let mut got = vec![];
        if play {
            let program = g.object(id).unwrap().spell_effect.as_ref().unwrap();
            let requirements =
                ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                    &g,
                    program,
                    p,
                    Some(id),
                    None,
                );
            let reqs = requirements
                .into_iter()
                .map(|r| {
                    let mut req = TargetRequirementContext::single(
                        "",
                        r.legal_targets.into_iter().rev().collect(),
                    );
                    req.min_targets = r.min_targets;
                    req.max_targets = r.max_targets;
                    req.legal_target_sets = r.legal_target_sets;
                    req
                })
                .collect();
            let targets = TargetsContext::new(p, id, "", reqs);
            for t in ai.decide_targets(&g, &targets) {
                got.push(all.iter().position(|&a| a == t).unwrap());
            }
        }
        if got != expected || play == expected.is_empty() {
            if errors[kind] < 5 {
                examples.push(format!("{line} got {play} {got:?}"));
            }
            errors[kind] += 1;
        }
    }
    assert_eq!(count, 2088);
    assert_eq!(errors, [0; 6], "{examples:?}");
}
