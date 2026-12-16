// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::game_state::StackEntry;

#[test]
fn java_protection_timing() {
    let response = compile(
        "Canopy",
        "Mana cost: {G}\nType: Instant\nDraw a card if an opponent has cast a blue or black spell this turn. Spells you control can't be countered this turn. You and permanents you control gain hexproof from blue and from black until end of turn.",
    );
    let unit = creature("Unit", (2, 2)).build();
    let draw = compile("Sight", "Mana cost: {2}\nType: Instant\nDraw two cards.");
    let actions = [
        "Draw a card.",
        "Response deals 1 damage to target player.",
        "Destroy target creature.",
        "Counter target spell.",
    ];
    let spells = ["W", "U", "B", "R", "G"].map(|symbol| {
        actions.map(|text| {
            compile(
                "Response",
                &format!("Mana cost: {{{symbol}}}\nType: Instant\n{text}"),
            )
        })
    });
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("protection.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let (mut g, p, q, mut agent) = setup();
        g.turn.phase = Phase::NextMain;
        g.turn.turn_number = 5;
        let actor = if f[1] == "0" { p } else { q };
        let target: usize = f[2].parse().unwrap();
        let victim = if target % 2 == 1 { p } else { q };
        let card = &spells["WUBRG".find(f[0]).unwrap()][target.div_ceil(2)];
        let top = g.create_object_from_definition(card, actor, Zone::Stack);
        let mut entry = StackEntry::new(top, actor);
        match target {
            0 => (),
            1 | 2 => entry.targets.push(Target::Player(victim)),
            3 | 4 => entry
                .targets
                .push(Target::Object(g.create_object_from_definition(
                    &unit,
                    victim,
                    Zone::Battlefield,
                ))),
            _ => {
                let id = g.create_object_from_definition(&draw, victim, Zone::Stack);
                g.stack.push(StackEntry::new(id, victim));
                entry.targets.push(Target::Object(id));
            }
        }
        g.stack.push(entry);
        let id = g.create_object_from_definition(&response, p, Zone::Hand);
        let menu = PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
        if (agent.decide_priority(&g, &menu) == cast(id)) != (f[3] == "true") {
            errors.push(line);
        }
        cases += 1;
    }
    assert_eq!(cases, 70);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        errors
    );
}
