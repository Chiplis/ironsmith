// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_conditional_damage_and_attachments() {
    let aura = compile(
        "Karma",
        "Mana cost: {W}\nType: Enchantment — Aura\nEnchant creature\nWhenever enchanted creature deals damage, Karma deals that much damage to that creature.",
    );
    let drain = compile(
        "Brand",
        "Mana cost: {B}\nType: Sorcery\nChoose target creature or planeswalker. If it was dealt noncombat damage this turn, Brand deals 3 damage to it and you gain 3 life. Otherwise, Brand deals 1 damage to it and you gain 1 life.",
    );
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("backlash.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
        let p = PlayerId::from_index(0);
        g.turn.active_player = p;
        g.turn.turn_number = 8;
        g.turn.phase = Phase::NextMain;
        g.turn.step = None;
        let mut board = vec![];
        for (seat, s) in f[..3].iter().enumerate() {
            for ch in s.bytes().filter(|&c| c != b'-') {
                let n = match ch {
                    b'D' => 0,
                    b'T' => 2,
                    b'I' => 5,
                    b'0'..=b'9' => (ch - b'0').into(),
                    _ => 3,
                };
                let name = match ch {
                    b'D' => "Stuffy Doll",
                    b'R' => "Boros Reckoner",
                    b'S' => "Spitemare",
                    _ => "Unit",
                };
                let card = creature(
                    name,
                    (
                        n,
                        match ch {
                            b'T' => 5,
                            b'D' => 1,
                            _ => n,
                        },
                    ),
                )
                .mana_cost(mana(3));
                // The Java fixture names the three cards. IronSmith
                // recognizes them by their damage-reflection triggers.
                let reflect = |to: &str| {
                    let (size, extra) = if ch == b'D' {
                        ("0/1", "Indestructible\n")
                    } else {
                        ("3/3", "")
                    };
                    compile(
                        name,
                        &format!("Mana cost: {{3}}\nType: Creature\nPower/Toughness: {size}\n{extra}Whenever {name} is dealt damage, it deals that much damage to {to}."),
                    )
                };
                let def = match ch {
                    b'D' => reflect("the chosen player"),
                    b'R' | b'S' => reflect("any target"),
                    b'I' => card.indestructible().build(),
                    _ => card.build(),
                };
                board.push(g.create_object_from_definition(
                    &def,
                    PlayerId::from_index(seat as u8),
                    Zone::Battlefield,
                ));
            }
        }
        for (index, def) in [&aura, &drain].into_iter().enumerate() {
            cases += 1;
            let mut ai = ForgeController::new(7);
            let id = g.create_object_from_definition(def, p, Zone::Hand);
            if cases == 1 {
                assert!(backlash::reflected(g.object(id).unwrap()));
            }
            if cases == 2 {
                assert_eq!(
                    Plan::current(&g, id, &Memory::new(7)).strategy,
                    special::Sequence::ConditionalDrain
                );
            }
            let ctx =
                PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
            let got = if ai.decide_priority(&g, &ctx) == cast(id) {
                let legal = board.iter().copied().map(Target::Object).collect();
                let prompt = TargetsContext::new(
                    p,
                    id,
                    "",
                    vec![TargetRequirementContext::single("", legal)],
                );
                match ai.decide_targets(&g, &prompt).as_slice() {
                    [Target::Object(id)] => board.iter().position(|v| v == id).unwrap() as i32,
                    _ => -2,
                }
            } else {
                -1
            };
            if got != f[3 + index].parse::<i32>().unwrap() {
                errors.push(format!("{line} #{index} got {got}"))
            }
        }
    }
    assert_eq!(cases, 1210);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(16)]
    );
}
