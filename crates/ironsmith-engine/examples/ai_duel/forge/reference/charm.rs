// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::game_loop::extract_target_requirements_from_program_with_modes;
#[test]
fn java_modal_counts_and_targets() {
    let spells=["one","two","three"].map(|n|compile("Decision",&format!("Mana cost: {{1}}\nType: Sorcery\nChoose {n} —\n• Destroy target creature.\n• Destroy target artifact.\n• Destroy target enchantment.")));
    let permanents = [
        creature("Giant", (7, 7)).mana_cost(mana(8)).build(),
        compile("Relic", "Mana cost: {8}\nType: Artifact"),
        compile("Field", "Mana cost: {8}\nType: Enchantment"),
    ];
    let mut count = 0;
    let mut errors = vec![];
    for line in include_str!("charm.txt").lines() {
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
        let id = g.create_object_from_definition(&spells[num - 1], p, Zone::Hand);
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
            (0..3).map(|i| SelectableOption::new(i, "")).collect(),
            num,
            num,
        );
        let modes = agent.decide_options(&g, &prompt);
        let chosen = modes.iter().fold(0usize, |mask, &i| mask | (1 << i));
        assert_eq!(chosen.count_ones() as usize, num, "{line} {modes:?}");
        assert_eq!(chosen & n(4), chosen, "{line} {modes:?}");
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
        assert_eq!(selected.len(), num, "{line} {modes:?}");
        assert!(
            selected
                .iter()
                .all(|t| matches!(t,Target::Object(id) if g.current_controller(*id)==Some(q))),
            "{line} {modes:?}"
        );
    }
    assert_eq!(count, 768);
    assert!(
        errors.is_empty(),
        "{} mismatches {:?}",
        errors.len(),
        &errors[..errors.len().min(14)]
    );
}
