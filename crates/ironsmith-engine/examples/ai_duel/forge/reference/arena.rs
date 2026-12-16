// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
#[test]
fn java_arena_choosing_a_fighter() {
    let arena = compile(
        "Contest",
        "Type: Land\n{3}, {T}: Tap target creature you control and target creature of an opponent's choice they control. Those creatures fight each other.",
    );
    let creatures = super::fight_tests::fighters();
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("arena.txt").lines() {
        cases += 1;
        let f: Vec<_> = line.split_whitespace().collect();
        let mut g = GameState::new(vec![String::from("Player"); 3], 20);
        let turn = f[3].parse::<u8>().unwrap();
        let p = PlayerId::from_index(0);
        g.turn.active_player = PlayerId::from_index(turn.min(2));
        g.turn.turn_number = 8;
        g.turn.phase = if turn == 3 {
            Phase::NextMain
        } else {
            Phase::Ending
        };
        g.turn.step = (turn != 3).then_some(Step::End);
        let mut own = vec![];
        for (i, pattern) in f[..3].iter().enumerate() {
            for ch in pattern.bytes().filter(|&ch| ch != b'-') {
                let def = &creatures[b"12345DITV".iter().position(|&b| b == ch).unwrap()];
                let unit = g.create_object_from_definition(
                    def,
                    PlayerId::from_index(i as u8),
                    Zone::Battlefield,
                );
                if i == 0 {
                    own.push(unit);
                }
            }
        }
        let id = g.create_object_from_definition(&arena, p, Zone::Battlefield);
        let act = LegalAction::ActivateAbility {
            source: id,
            ability_index: 0,
        };
        let mut ai = ForgeController::new(7);
        let ctx =
            PriorityContext::new(&g, p, vec![act.clone(), LegalAction::PassPriority]).unwrap();
        let got = if ai.decide_priority(&g, &ctx) == act {
            let legal = own.iter().rev().copied().map(Target::Object).collect();
            let c =
                TargetsContext::new(p, id, "", vec![TargetRequirementContext::single("", legal)]);
            let chosen = ai.decide_targets(&g, &c);
            // The first opponent can kill us and the second cannot.
            // The delegated choice must survive selecting our fighter,
            // even when all three players have the same display name.
            if line == "4 5 21 2 0" {
                use ironsmith::decisions::{DecisionSpec, specs::ChoiceSpec};
                let spec =
                    ChoiceSpec::player(id, &g, &[PlayerId::from_index(1), PlayerId::from_index(2)]);
                let DecisionContext::SelectOptions(menu) = spec.build_context(p, Some(id), &g)
                else {
                    panic!()
                };
                assert_eq!(ai.decide_options(&g, &menu), vec![1]);
            }
            match chosen.as_slice() {
                [Target::Object(obj)] => own.iter().position(|v| v == obj).unwrap() as i32,
                _ => -2,
            }
        } else {
            -1
        };
        if got != f[4].parse::<i32>().unwrap() {
            errors.push(format!("{line} got {got}"))
        }
    }
    assert_eq!(cases, 2704);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(10)]
    );
}
