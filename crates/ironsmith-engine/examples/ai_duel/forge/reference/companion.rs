// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::{
    Ability, CardBuilder, CardDefinition, CardId, CompanionDeckCondition::*, SpecialAction,
    StaticAbility,
};

#[test]
fn java_companion_choices() {
    let pool = [
        OnlyManaValueParity {
            even: true,
            lands_are_exempt: false,
        },
        NonlandManaValueAtLeast(3),
        UniqueNonlandNames,
        SharedNonlandCardType,
        NoRepeatedManaSymbols,
        CardsAboveMinimumDeckSize(20),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, rule)| {
        let card = CardBuilder::new(CardId::new(), format!("Candidate{i}"))
            .mana_cost(mana(3))
            .card_types(vec![CardType::Creature])
            .build();
        CardDefinition::with_abilities(
            card,
            vec![Ability::static_ability(StaticAbility::companion(
                rule, "Test.",
            ))],
        )
    })
    .collect::<Vec<_>>();
    let cards = super::control_tests::cards();
    let mut count = [0; 2];
    for line in include_str!("companion.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<usize>().unwrap();
        let (mut g, p, _, _) = setup();
        let mut place = |pattern: &str, zone| {
            pattern
                .bytes()
                .filter(|&ch| ch != b'-')
                .map(|ch| {
                    g.create_object_from_definition(
                        &cards[super::control_tests::card_index(ch)],
                        p,
                        zone,
                    )
                })
                .collect::<Vec<_>>()
        };
        if f[0] == "C" {
            count[0] += 1;
            let deck = place(f[1], Zone::Library);
            let candidates = pool
                .iter()
                .map(|card| g.create_object_from_definition(card, p, Zone::OutsideGame))
                .collect::<Vec<_>>();
            let mut ai = ForgeController::new(7);
            assert_eq!(ai.assign_companion(&mut g, p, &deck, &[], 60), None);
            let mut mask = 0;
            for (i, &id) in candidates.iter().enumerate() {
                if ai
                    .assign_companion(&mut g.clone(), p, &deck, &[id], 60)
                    .is_some()
                {
                    mask |= 1 << i;
                }
            }
            assert_eq!(mask, n(2), "{line}");
            let chosen = ai
                .assign_companion(&mut g, p, &deck, &candidates, 60)
                .unwrap();
            assert_eq!(g.players[p.index()].companion, Some(chosen));
            assert_ne!(
                mask & (1 << candidates.iter().position(|&id| id == chosen).unwrap()),
                0
            );
            assert_eq!(ai.next_random(100), n(3) as u64);
            assert_eq!(ai.assign_companion(&mut g, p, &deck, &candidates, 60), None);
            continue;
        }
        count[1] += 1;
        place(f[3], Zone::Hand);
        place(&"L".repeat(n(2)), Zone::Battlefield);
        let mut memory = Memory::new(n(4) as u64);
        g.turn.turn_number = 7;
        g.turn.phase = if n(1) == 0 {
            Phase::FirstMain
        } else {
            Phase::NextMain
        };
        let card_id = g.create_object_from_definition(&pool[0], p, Zone::OutsideGame);
        g.designate_companion(p, card_id, &[], 60).unwrap();
        let action = LegalAction::SpecialAction(SpecialAction::Companion { card_id });
        let prompt =
            PriorityContext::new(&g, p, vec![action.clone(), LegalAction::PassPriority]).unwrap();
        // CompanionReference asks the handler alone (canPlayWithSubs). The
        // full picker would also probe payment for unaffordable hand cards,
        // advancing the random stream, so evaluate the action as a selected play.
        memory.suggestion = Some(action.clone().into());
        assert_eq!(
            priority(&g, &prompt, || n(2), &mut memory, &[]) == Some(action),
            n(5) != 0,
            "{line}"
        );
        assert_eq!(memory.roll(100), n(6) as u64, "{line}");
    }
    assert_eq!(count, [16, 216]);
}
