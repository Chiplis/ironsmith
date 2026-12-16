// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::game_state::StackEntry;

#[test]
fn java_responses_to_removal() {
    let spells = [
        "Destroy target creature.",
        "Probe deals 3 damage to target creature.",
        "Exile target creature.",
        "Return target creature to its owner's hand.",
        "Gain control of target creature.",
        "Tap target creature.",
        "Target creature gets -3/-3 until end of turn.",
        "Target creature gets +3/+3 until end of turn.",
        "Put three -1/-1 counters on target creature.",
        "Counter target spell.",
    ]
    .map(|text| compile("Probe", &format!("Mana cost: {{1}}\nType: Instant\n{text}")));
    let answers = [
        "gets +3/+3",
        "gets +1/+1",
        "gets +3/+0",
        "gains indestructible",
        "gains hexproof",
        "gains shroud",
        "gains flying",
    ]
    .map(|what| {
        compile(
            "Rescue",
            &format!("Mana cost: {{1}}\nType: Instant\nTarget creature {what} until end of turn."),
        )
    });
    let mut count = 0;
    let mut errors = vec![];
    for line in include_str!("rescue.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let (mut g, p, q, _) = setup();
        g.turn.active_player = q;
        g.turn.phase = Phase::NextMain;
        g.turn.turn_number = 5;
        let n = f[1].parse().unwrap();
        let card = creature("Unit", (n, n)).mana_cost(mana(3));
        let unit = if f[2] == "1" {
            card.indestructible()
        } else {
            card
        }
        .build();
        let victim = g.create_object_from_definition(&unit, p, Zone::Battlefield);
        if f[2] == "2" {
            g.add_counters(victim, ironsmith::object::CounterType::Shield, 1);
        }
        let actor = if f[3] == "1" { q } else { p };
        let original = g.create_object_from_definition(
            &spells[f[0].parse::<usize>().unwrap()],
            actor,
            Zone::Stack,
        );
        let mut entry = StackEntry::new(original, actor);
        entry.targets.push(Target::Object(victim));
        g.stack.push(entry);
        if f[4] == "1" {
            let id = g.create_object_from_definition(&spells[9], p, Zone::Stack);
            let mut counter = StackEntry::new(id, p);
            counter.targets.push(Target::Object(original));
            g.stack.push(counter);
        }
        for (answer, expected) in answers.iter().zip(f[5].bytes()) {
            let id = g.create_object_from_definition(answer, p, Zone::Hand);
            let plan = Plan::from_program(g.object(id).unwrap().spell_effect.as_deref().unwrap());
            if spell::threat::saves(&g, victim, &plan) != (expected == b'1') {
                errors.push(format!(
                    "{line} {:?} {:?} {:?}",
                    plan.primary, plan.boost, plan.grant
                ));
            }
            if actor == q {
                let mut ai = ForgeController::new(7);
                let ctx =
                    PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
                if (ai.decide_priority(&g, &ctx) == cast(id)) != (expected == b'1') {
                    errors.push(format!(
                        "{line} priority {:?} {:?} {:?}",
                        plan.primary, plan.boost, plan.grant
                    ));
                }
            }
        }
        count += 1;
    }
    assert_eq!(count, 540);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(8)]
    );
}
