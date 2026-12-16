// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::object::CounterType as C;

#[test]
fn java_counter_targets() {
    let spells = ["Double the number of +1/+1 counters on target creature.",
"Double the number of -1/-1 counters on target creature.",
"Double the number of charge counters on target creature.",
"Double the number of each kind of counter on target creature.",
"For each kind of counter on target creature, put another counter of that kind on it or remove one from it.",
"Remove all counters from target creature."].map(|text|compile("Example",&format!("Mana cost: {{1}}\nType: Sorcery\n{text}")));
    let units = [2, 3, 4].map(|power| {
        creature("Probe", (power, power + 3))
            .mana_cost(mana(3))
            .build()
    });
    let mut missed = [0; 6];
    for line in include_str!("counter_target.txt").lines() {
        let mut fields = line.split_whitespace();
        let seed = fields.next().unwrap().parse().unwrap();
        let (mut g, p, q, _) = setup();
        g.turn.turn_number = 5;
        let mut ids = Vec::new();
        for who in [p, q] {
            for unit in &units {
                let id = g.create_object_from_definition(unit, who, Zone::Battlefield);
                ids.push(Target::Object(id));
                for (n, k) in fields.next().unwrap().bytes().zip([
                    C::PlusOnePlusOne,
                    C::Charge,
                    C::MinusOneMinusOne,
                    C::Age,
                ]) {
                    if n > b'0' {
                        g.add_counters(id, k, (n - b'0').into());
                    }
                }
            }
        }
        for phase in [Phase::FirstMain, Phase::NextMain] {
            g.turn.phase = phase;
            for (i, spell) in spells.iter().enumerate() {
                let expected = fields.next().unwrap().parse::<i32>().unwrap();
                let mut g = g.clone();
                let id = g.create_object_from_definition(spell, p, Zone::Hand);
                let mut ai = Agent::new([Seat::Forge(Profile::Default); 2], seed, false);
                let ctx =
                    PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
                let selected = if ai.decide_priority(&g, &ctx) == cast(id) {
                    let menu = TargetsContext::new(
                        p,
                        id,
                        "",
                        vec![TargetRequirementContext::single("", ids.clone())],
                    );
                    let answer = ai.decide_targets(&g, &menu);
                    assert_eq!(answer.len(), 1);
                    ids.iter().position(|x| *x == answer[0]).unwrap() as i32
                } else {
                    -1
                };
                if selected != expected {
                    missed[i] += 1;
                    if missed[i] <= 8 {
                        eprintln!("counter {i} {phase:?} wanted {expected} got {selected}: {line}");
                    }
                }
            }
        }
        assert!(fields.next().is_none());
    }
    assert_eq!(missed, [0; 6]);
}
