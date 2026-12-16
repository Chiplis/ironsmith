// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_earthbend() {
    let lands = [
        compile("Forest", "Type: Basic Land — Forest"),
        compile("Island", "Type: Basic Land — Island"),
        crate::finishers::tests::land("Coast", ironsmith::Subtype::Island),
        {
            let mut c = creature("Hills", (1, 1)).build();
            c.card.card_types.push(CardType::Land);
            c
        },
        compile(
            "Grove",
            "Type: Land\n{T}, Sacrifice this land: Draw a card.",
        ),
        compile("Delta", "Type: Land\nSacrifice this land: Draw a card."),
    ];
    let aura = compile(
        "Charm",
        "Type: Enchantment — Aura\nEnchant land\nEnchanted land has indestructible.",
    );
    let spell = compile("Probe", "Mana cost: {1}\nType: Sorcery\nEarthbend 3.");
    let mut misses = 0;
    for line in include_str!("earth.txt").lines() {
        let (mut g, p, q, mut ai) = setup();
        let mut f = line.split_whitespace();
        let row = f.next().unwrap().parse::<usize>().unwrap();
        g.turn.phase = if row % 2 == 0 {
            Phase::FirstMain
        } else {
            Phase::NextMain
        };
        g.turn.turn_number = 4;
        let mut offered = Vec::new();
        for _ in 0..row % 9 {
            let code = f.next().unwrap().parse::<usize>().unwrap();
            let id = g.create_object_from_definition(&lands[code / 10], p, Zone::Battlefield);
            if code % 10 == 1 {
                g.tap(id);
            }
            offered.push(id);
        }
        for &id in &offered {
            let n = f.next().unwrap().parse::<usize>().unwrap();
            for _ in 0..n {
                let enchantment = g.create_object_from_definition(&aura, q, Zone::Battlefield);
                assert!(g.attach_object_to_target(
                    enchantment,
                    ironsmith::object::AttachmentTarget::Object(id)
                ));
            }
        }
        let expected = f.next().unwrap().parse::<i32>().unwrap();
        assert!(f.next().is_none());
        let source = g.create_object_from_definition(&spell, p, Zone::Hand);
        let ctx =
            PriorityContext::new(&g, p, vec![cast(source), LegalAction::PassPriority]).unwrap();
        let answer = if ai.decide_priority(&g, &ctx) == cast(source) {
            let legal = offered.iter().copied().map(Target::Object).collect();
            let menu = TargetsContext::new(
                p,
                source,
                "",
                vec![TargetRequirementContext::single("", legal)],
            );
            match ai.decide_targets(&g, &menu).as_slice() {
                [Target::Object(land)] => offered.iter().position(|id| id == land).unwrap() as i32,
                _ => panic!("{line}"),
            }
        } else {
            -1
        };
        if answer != expected {
            misses += 1;
            if misses <= 10 {
                eprintln!("{line} picked {answer}");
            }
        }
    }
    assert_eq!(misses, 0);
}
