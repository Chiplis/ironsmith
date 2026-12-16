// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_generic_choices() {
    use crate::forge::generic::Policy::*;
    let triggers=[
        (Provision, "create a Food token or a Treasure token."),
        (DrawOrMill, "target opponent may have you draw three cards. If the player doesn't, you mill three cards, then this creature deals damage to that player equal to the total mana value of those cards."),
        (Revealed, "reveal the top card of your library. Any opponent may have you put that card into your graveyard. If a player does, this creature deals damage to that player equal to that card's mana value. Otherwise, put that card into your hand."),
        (Skip, "that player chooses draw step, main phase, or combat phase. The player skips each instance of the chosen step or phase this turn."),
        (PhaseOut, "that player chooses artifact, creature, land, or non-Aura enchantment. All nontoken permanents of that type phase out."),
    ].map(|(expected,text)|{
        let def=compile("Scout",&format!("Mana cost: {{3}}\nType: Creature\nPower/Toughness: 2/2\nWhen this creature enters, {text}"));
        let (mut g,p,_,_)=setup();
        let id=g.create_object_from_definition(&def,p,Zone::Battlefield);
        let plan=Plan::current(&g,id,&Memory::default());
        assert_eq!(plan.generic,Some(expected),"{text}");
        (def,plan)
    });
    let cards = super::control_tests::cards();
    let mut errors = [0; 5];
    let mut count = [0; 5];
    for line in include_str!("generic.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<i32>().unwrap();
        let (kind, seed) = match f[0] {
            "F" => (0, n(5)),
            "G" => (1, 7),
            "P" => (2, n(3)),
            "S" => (3, n(2)),
            "T" => (4, n(1)),
            _ => panic!("{line}"),
        };
        count[kind] += 1;
        let (mut g, p, q, _) = setup();
        g.turn.turn_number = 6;
        let mut m = Memory::new(seed as u64);
        let (def, plan) = &triggers[kind];
        // Keep the synthetic source separate from the tested battlefield.
        let source = g.create_object_from_definition(def, p, Zone::Command);
        m.intent = Some((
            g.object(source).unwrap().stable_id.object_id(),
            plan.clone(),
        ));
        let options = |g: &GameState, p, m: &mut Memory, labels: &[&str]| {
            let menu = SelectOptionsContext::new(
                p,
                Some(source),
                "Choose one",
                labels
                    .iter()
                    .enumerate()
                    .map(|(i, &label)| SelectableOption::new(i, label))
                    .collect(),
                1,
                1,
            );
            choices::options(g, &menu, m).unwrap()[0] as i32
        };
        let answer = |g: &GameState, m: &mut Memory| {
            i32::from(!choices::boolean(
                g,
                &BooleanContext::new(q, Some(source), "Choose"),
                m,
            ))
        };
        let card = |key| &cards[super::control_tests::card_index(key)];
        let got = match kind {
            0 => {
                m.profile = java_profile(f[1]);
                for (seat, army) in [(p, f[2]), (q, f[3])] {
                    for ch in army.bytes().filter(|&b| b != b'-') {
                        g.create_object_from_definition(card(ch), seat, Zone::Battlefield);
                    }
                }
                g.players[p.index()].life = n(4);
                options(
                    &g,
                    p,
                    &mut m,
                    &["Create a Food token", "Create a Treasure token"],
                )
            }
            1 => {
                for ch in f[1].bytes().filter(|&b| b != b'-') {
                    let zone = match ch {
                        b'L' => Zone::Exile,
                        b'0'..=b'9' => Zone::Battlefield,
                        _ => Zone::Graveyard,
                    };
                    g.create_object_from_definition(card(ch), p, zone);
                }
                g.players[q.index()].life = n(2);
                answer(&g, &mut m)
            }
            2 => {
                let id =
                    g.create_object_from_definition(card(f[1].as_bytes()[0]), p, Zone::Library);
                let context = ViewCardsContext::new(q, p, Some(source), Zone::Library, "");
                g.players[q.index()].life = n(2);
                m.view(&g, q, &[id], &context);
                assert_eq!(Revealed.accept(&g, q, source, &mut m), None);
                m.view(&g, q, &[id], &context.with_public(true));
                let result = answer(&g, &mut m);
                g.create_object_from_definition(card(b'L'), p, Zone::Library);
                assert_eq!(Revealed.accept(&g, q, source, &mut m), None);
                result
            }
            3 => {
                if n(1) & 1 != 0 {
                    g.skip_next_step(q, Step::Draw);
                }
                if n(1) & 2 != 0 {
                    g.turn_store.skip_next_combat_phases.insert(q);
                }
                options(&g, q, &mut m, &["draw step", "main phase", "combat phase"])
            }
            4 => {
                // Map compiler option order to the labels in the Java fixture.
                let i = options(
                    &g,
                    q,
                    &mut m,
                    &["Artifact", "Creature", "Land", "Enchantment"],
                );
                [1, 0, 2, 3][i as usize]
            }
            _ => unreachable!(),
        };
        let next = m.roll(100) as i32;
        let expected = n(f.len() - 2);
        let expected = if kind == 3 && expected == -1 {
            0
        } else {
            expected
        };
        if got != expected || next != n(f.len() - 1) {
            if errors[kind] < 5 {
                eprintln!("{line} got {got} {next}");
            }
            errors[kind] += 1;
        }
    }
    assert_eq!(count, [2304, 216, 720, 96, 24]);
    assert_eq!(errors, [0; 5]);
}
