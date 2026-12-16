// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
#[test]
fn java_random_hand_damage_and_name() {
    let scroll = compile(
        "Device",
        "Mana cost: {1}\nType: Artifact\n{3}, {T}: Choose a card name, then reveal a card at random from your hand. If that card has the chosen name, this artifact deals 2 damage to any target.",
    );
    let cards = ["Grizzly Bears", "Llanowar Elves", "Serra Angel"]
        .map(|name| creature(name, (2, 2)).mana_cost(mana(1)).build());
    let mut cases = 0;
    for line in include_str!("scroll.txt").lines() {
        let mut tokens = line.splitn(4, ' ');
        let n = tokens.next().unwrap().parse::<usize>().unwrap();
        let mut state = tokens.next().unwrap().parse::<usize>().unwrap();
        let play = tokens.next().unwrap() == "true";
        let expected = tokens.next().unwrap();
        let (mut g, p, _, mut ai) = setup();
        g.turn.phase = Phase::NextMain;
        let source = g.create_object_from_definition(&scroll, p, Zone::Battlefield);
        for _ in 0..n {
            g.create_object_from_definition(&cards[state % 3], p, Zone::Hand);
            state /= 3;
        }
        let act = LegalAction::ActivateAbility {
            source,
            ability_index: 0,
        };
        let ctx =
            PriorityContext::new(&g, p, vec![act.clone(), LegalAction::PassPriority]).unwrap();
        assert_eq!(ai.decide_priority(&g, &ctx) == act, play, "{line}");
        // The hand can change between the decision and the prompt.
        if n > 0 {
            let mut c = TextInputContext::new(p, Some(source), "");
            c.require_known_value = true;
            assert_eq!(ai.decide_text(&g, &c), expected, "{line}");
        }
        cases += 1;
    }
    assert_eq!(cases, 364);
}
