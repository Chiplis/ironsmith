// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::game_state::StackEntry;

#[test]
fn java_threats_and_counterspell_stack() {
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
    let mut count = 0;
    let mut errors = vec![];
    for line in include_str!("danger.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let profile = PROFILES
            .iter()
            .find(|(v, _)| format!("{v:?}") == f[0])
            .unwrap()
            .0;
        let (mut g, p, q, _) = setup();
        g.turn.active_player = q;
        g.turn.phase = Phase::NextMain;
        g.turn.turn_number = 5;
        let n = f[2].parse().unwrap();
        let card = creature("Unit", (n, n)).mana_cost(mana(3));
        let unit = if f[3] == "1" {
            card.indestructible()
        } else {
            card
        }
        .build();
        let victim = g.create_object_from_definition(&unit, p, Zone::Battlefield);
        if f[3] == "2" {
            g.add_counters(victim, ironsmith::object::CounterType::Shield, 1);
        }
        let actor = if f[4] == "1" { q } else { p };
        let original = g.create_object_from_definition(
            &spells[f[1].parse::<usize>().unwrap()],
            actor,
            Zone::Stack,
        );
        let mut entry = StackEntry::new(original, actor);
        entry.targets.push(Target::Object(victim));
        g.stack.push(entry);
        if f[5] == "1" {
            let id = g.create_object_from_definition(&spells[9], p, Zone::Stack);
            let mut counter = StackEntry::new(id, p);
            counter.targets.push(Target::Object(original));
            g.stack.push(counter);
        }
        let got = [
            spell::threat::on_board(&g, victim, Role::Other),
            spell::threat::dying(&g, victim, profile, Role::Other),
            spell::threat::dying(&g, victim, profile, Role::Destroy),
            spell::threat::on_board(&g, victim, Role::Exile),
        ];
        if got.iter().enumerate().any(|(i, &v)| v != (f[6 + i] == "1")) {
            errors.push(format!("{line} got {got:?}"));
        }
        count += 1;
    }
    assert_eq!(count, 1296);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(8)]
    );
}
