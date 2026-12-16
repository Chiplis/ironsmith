// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::game_loop::extract_target_requirements_from_program_with_modes;
#[test]
fn java_pawprint_modes_and_targets() {
    let spells=["three","four","five","six"].map(|n|compile("Decision",&format!("Mana cost: {{1}}\nType: Sorcery\nChoose up to {n} {{P}} worth of modes. You may choose the same mode more than once.\n{{P}} — Destroy target creature.\n{{P}}{{P}} — Destroy target artifact.\n{{P}}{{P}}{{P}} — Destroy target enchantment.")));
    let permanents = [
        creature("Giant", (7, 7)).mana_cost(mana(8)).build(),
        compile("Relic", "Mana cost: {8}\nType: Artifact"),
        compile("Field", "Mana cost: {8}\nType: Enchantment"),
    ];
    let mut count = 0;
    let mut errors = vec![];
    for line in include_str!("paw.txt").lines() {
        count += 1;
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<usize>().unwrap();
        let profile = match f[0] {
            "Default" => Profile::Default,
            "Cautious" => Profile::Cautious,
            "Reckless" => Profile::Reckless,
            "Experimental" => Profile::Experimental,
            _ => panic!(),
        };
        let (mut g, p, q, mut agent) = setup_profile(profile);
        g.turn.turn_number = 7;
        g.turn.phase = Phase::NextMain;
        for (owner, mask) in [(p, n(1)), (q, n(2))] {
            for (i, permanent) in permanents.iter().enumerate() {
                if mask & (1 << i) != 0 {
                    g.create_object_from_definition(permanent, owner, Zone::Battlefield);
                }
            }
        }
        let num = n(3);
        let id = g.create_object_from_definition(&spells[num - 3], p, Zone::Hand);
        let ctx = PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
        let played = agent.decide_priority(&g, &ctx) == cast(id);
        if played != (n(4) > 0) {
            errors.push((line, played));
            continue;
        }
        if !played {
            continue;
        }
        let stack = g.move_object_by_game_rule(id, Zone::Stack).unwrap();
        let prompt = SelectOptionsContext::new(
            p,
            Some(stack),
            "",
            (0..3)
                .map(|i| {
                    SelectableOption::new(i, "")
                        .with_repeatability(true, None)
                        .with_point_cost(1 + i as u32)
                })
                .collect(),
            0,
            num,
        );
        let modes = agent.decide_options(&g, &prompt);
        let chosen = modes.iter().fold(0usize, |mask, &i| mask | (1 << i));
        assert_eq!(chosen, n(4), "{line} {modes:?}");
        assert_eq!(
            chosen.count_ones() as usize,
            modes.len(),
            "{line} {modes:?}"
        );
        let program = g.object(stack).unwrap().spell_effect.as_ref().unwrap();
        let reqs = extract_target_requirements_from_program_with_modes(
            &g,
            program,
            p,
            Some(stack),
            Some(&modes),
        );
        let targets = TargetsContext::new(
            p,
            stack,
            "",
            reqs.iter()
                .map(|r| TargetRequirementContext::single("", r.legal_targets.clone()))
                .collect(),
        );
        let selected = agent.decide_targets(&g, &targets);
        assert_eq!(selected.len(), modes.len(), "{line} {modes:?}");
        assert!(
            selected
                .iter()
                .all(|t| matches!(t,Target::Object(id) if g.current_controller(*id)==Some(q))),
            "{line} {modes:?}"
        );
    }
    assert_eq!(count, 1024);
    assert!(
        errors.is_empty(),
        "{} mismatches {:?}",
        errors.len(),
        &errors[..errors.len().min(14)]
    );
}
