// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_optional_exile_choices() {
    let lens = compile(
        "Beacon",
        "Mana cost: {3}\nType: Artifact\nImprint — When this artifact enters, you may exile target land you control.\nWhenever a land with the same name as the exiled card is tapped for mana, its controller adds one mana of any type that land produced.",
    );
    let scavenger = compile(
        "Hunter",
        "Mana cost: {2}{G}\nType: Creature — Dinosaur\nPower/Toughness: 3/2\nWhen this creature enters or attacks, you may exile target card from a graveyard. If a creature card is exiled this way, you gain 2 life. If a noncreature card is exiled this way, this creature gets +1/+1 until end of turn.",
    );
    let lands = ["Plains", "Island", "Swamp", "Mountain", "Forest"]
        .map(|name| compile(name, &format!("Type: Basic Land — {name}")));
    let mut cards = vec![lands[0].clone()];
    for i in 1..=5 {
        let c = creature(&format!("Threat{i}"), (i, i)).mana_cost(mana(i as _));
        cards.push(if i == 3 { c.haste() } else { c }.build());
    }
    for i in 6..=8 {
        cards.push(compile(
            &format!("Relic{i}"),
            &format!("Mana cost: {{{i}}}\nType: Artifact"),
        ));
    }
    let mut errors = vec![];
    let mut count = 0;
    for line in include_str!("imprint.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let imprint = f[0] == "L";
        let variant = f[4].parse::<usize>().unwrap();
        let expected = f[5].parse::<isize>().unwrap();
        let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
        let p = PlayerId::from_index(0);
        let mut ai = ForgeController::new(7);
        let mut menu = vec![];
        for (seat, pattern) in f[1..4].iter().enumerate() {
            let owner = PlayerId::from_index(seat as u8);
            for (i, x) in pattern.bytes().filter(|&x| x != b'-').enumerate() {
                let n = (x - b'0') as usize;
                let id = if imprint {
                    g.create_object_from_definition(&lands[n], owner, Zone::Battlefield)
                } else {
                    g.create_object_from_definition(&cards[n], owner, Zone::Graveyard)
                };
                if imprint && seat == 0 && variant == 1 && i % 2 == 1 {
                    g.tap(id);
                }
                if seat == 0 || !imprint {
                    menu.push(Target::Object(id));
                }
            }
        }
        let source = g.create_object_from_definition(
            if imprint { &lens } else { &scavenger },
            p,
            Zone::Battlefield,
        );
        g.turn.active_player = p;
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        g.players[0].life = if variant >= 2 { 5 } else { 6 };
        let mut combat = ironsmith::CombatState::default();
        if !imprint && variant % 2 == 1 {
            combat.attackers.push(ironsmith::AttackerInfo {
                creature: source,
                target: AttackTarget::Player(PlayerId::from_index(1)),
            })
        }
        g.combat = Some(combat);
        let accept = ai.decide_boolean(&g, &BooleanContext::new(p, Some(source), "Exile?"));
        let actual = if accept && !menu.is_empty() {
            let prompt = TargetsContext::new(
                p,
                source,
                "",
                vec![TargetRequirementContext::single("", menu.clone())],
            );
            ai.decide_targets(&g, &prompt)
                .first()
                .and_then(|t| menu.iter().position(|v| v == t))
                .map_or(-2, |i| i as isize)
        } else if accept {
            -2
        } else {
            -1
        };
        if actual != expected {
            errors.push((line, actual));
        }
        count += 1;
    }
    assert_eq!(count, 1926);
    assert!(
        errors.is_empty(),
        "{} differences, first {:?}",
        errors.len(),
        &errors[..errors.len().min(8)]
    );
}
