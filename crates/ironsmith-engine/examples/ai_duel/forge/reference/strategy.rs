// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::game_state::StackEntry;

#[test]
fn java_multi_zone_and_previous_turn_decisions() {
    let wheel = compile(
        "Renewal",
        "Mana cost: {2}{U}\nType: Sorcery\nEach player shuffles their hand and graveyard into their library, then draws seven cards.",
    );
    let exchange = compile(
        "Exchange",
        "Mana cost: {3}{B}{B}\nType: Sorcery\nEach player exiles all creature cards from their graveyard, then sacrifices all creatures they control, then puts all cards they exiled this way onto the battlefield.",
    );
    let brooch = compile(
        "Ward",
        "Mana cost: {4}\nType: Artifact\n{2}, {T}, Discard your hand: Counter target noncreature spell.",
    );
    let bargain = compile(
        "Knowledge",
        "Mana cost: {4}{B}{B}\nType: Enchantment\nSkip your draw step.\nPay 1 life: Draw a card.",
    );
    let unit = creature("Probe", (3, 3)).mana_cost(mana(3)).build();
    let mut cases = 0;
    let mut errors = std::collections::BTreeMap::<&str, Vec<&str>>::new();
    for line in include_str!("strategy.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<usize>().unwrap();
        let mp = matches!(f[0], "wheel" | "exchange");
        let count = if mp { n(1) } else { 2 };
        let mut g = GameState::new((0..count).map(|i| format!("P{i}")).collect(), 20);
        let [p, q, r] = [0, 1, 2].map(PlayerId::from_index);
        let mut ai = ForgeController::new(7);
        g.turn.active_player = p;
        g.turn.phase = Phase::NextMain;
        g.turn.step = None;
        g.turn.turn_number = 5;
        let fill = |g: &mut GameState, owner, zone, total| {
            for _ in 0..total {
                g.create_object_from_definition(&unit, owner, zone);
            }
        };
        let action = match f[0] {
            "exchange" => {
                for (who, board, grave) in [(p, n(2), n(3)), (q, n(4), n(5)), (r, 1, 2)]
                    .into_iter()
                    .take(count)
                {
                    fill(&mut g, who, Zone::Battlefield, board);
                    fill(&mut g, who, Zone::Graveyard, grave);
                }
                cast(g.create_object_from_definition(&exchange, p, Zone::Hand))
            }
            "wheel" => {
                fill(&mut g, p, Zone::Hand, n(2) - 1);
                fill(&mut g, q, Zone::Hand, n(3));
                if count == 3 {
                    fill(&mut g, r, Zone::Hand, 8)
                }
                cast(g.create_object_from_definition(&wheel, p, Zone::Hand))
            }
            "brooch" => {
                // The fixture records NullBrooch.consider alone, which reads
                // only the hand size. The full pipeline then asks
                // willPayCosts' checkDiscardCost to discard the hand, so the
                // hand holds lands with six lands in play: every card has a
                // DiscardCost preference and only consider decides.
                let forest = crate::finishers::tests::land("Forest", ironsmith::Subtype::Forest);
                for zone in [Zone::Battlefield, Zone::Hand] {
                    let count = if zone == Zone::Hand { n(1) } else { 6 };
                    for _ in 0..count {
                        g.create_object_from_definition(&forest, p, zone);
                    }
                }
                g.turn.active_player = q;
                let id = g.create_object_from_definition(&wheel, q, Zone::Stack);
                g.stack.push(StackEntry::new(id, q));
                let source = g.create_object_from_definition(&brooch, p, Zone::Battlefield);
                let ability_index = g
                    .object(source)
                    .unwrap()
                    .abilities
                    .iter()
                    .position(|a| matches!(a.kind, AbilityKind::Activated(_)))
                    .unwrap();
                LegalAction::ActivateAbility {
                    source,
                    ability_index,
                }
            }
            "bargain" => {
                fill(&mut g, p, Zone::Hand, n(1));
                fill(&mut g, p, Zone::Library, n(2));
                if n(3) != 0 {
                    g.turn.active_player = q
                }
                if n(3) == 2 {
                    g.turn.phase = Phase::Ending;
                    g.turn.step = Some(Step::End)
                }
                let source = g.create_object_from_definition(&bargain, p, Zone::Battlefield);
                let ability_index = g
                    .object(source)
                    .unwrap()
                    .abilities
                    .iter()
                    .position(|a| matches!(a.kind, AbilityKind::Activated(_)))
                    .unwrap();
                LegalAction::ActivateAbility {
                    source,
                    ability_index,
                }
            }
            _ => panic!("{line}"),
        };
        let ctx =
            PriorityContext::new(&g, p, vec![action.clone(), LegalAction::PassPriority]).unwrap();
        let actual = ai.decide_priority(&g, &ctx) == action;
        if actual != (*f.last().unwrap() == "true") {
            errors.entry(f[0]).or_default().push(line);
        }
        cases += 1;
    }
    for (kind, v) in &errors {
        eprintln!("{kind} {} differences {:?}", v.len(), &v[..v.len().min(6)])
    }
    assert_eq!(cases, 482);
    assert!(errors.is_empty());
}
