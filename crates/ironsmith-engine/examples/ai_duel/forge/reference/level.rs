// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_level_rewards() {
    let classes=[
        "draw two cards",
        "return target creature card from your graveyard to the battlefield",
        "return target instant or sorcery card from your graveyard to your hand",
        "return up to one target nonland permanent to its owner's hand",
        "create a token that's a copy of target token you control",
        "you gain 3 life",
        "put two +1/+1 counters on target creature you control",
        "destroy target creature an opponent controls",
        "draw a card",
    ].map(|reward|{
        let def=compile("Study",&format!("Mana cost: {{W}}\nType: Enchantment — Class\n(Gain the next level as a sorcery to add its ability.)\nYou have no maximum hand size.\n{{2}}{{W}}: Level 2\nWhen this Class becomes level 2, {reward}.\n{{5}}{{W}}: Level 3\nCreatures you control get +1/+1."));
        let index=def.abilities.iter().position(|a|matches!(&a.kind,AbilityKind::Activated(act) if act.keyword==Some(ironsmith_core::ActivatedAbilityKeyword::ClassLevel(2)))).expect(reward);
        (def,index)
    });
    let body = [2, 3, 4].map(|size| creature("Probe", (size, size)).mana_cost(mana(3)).build());
    let instant = compile("Page", "Mana cost: {1}\nType: Instant\nDraw a card.");
    let mut count = 0;
    let mut errors = [[0; 2]; 9];
    for line in include_str!("level.txt").lines() {
        let f: Vec<_> = line
            .split_whitespace()
            .map(|s| s.parse::<usize>().unwrap())
            .collect();
        let (mut g, p, q, _) = setup();
        g.turn.turn_number = 6;
        g.turn.phase = if f[1] == 1 {
            Phase::FirstMain
        } else {
            Phase::NextMain
        };
        let (class, idx) = &classes[f[0]];
        let source = g.create_object_from_definition(class, p, Zone::Battlefield);
        if f[2] & 1 != 0 {
            g.create_object_from_definition(&body[0], p, Zone::Battlefield);
        }
        if f[2] & 2 != 0 {
            g.create_token_object_from_definition(&body[1], p, Zone::Battlefield);
        }
        if f[2] & 4 != 0 {
            g.create_object_from_definition(&body[2], q, Zone::Battlefield);
        }
        if f[2] & 8 != 0 {
            g.create_object_from_definition(&body[1], p, Zone::Graveyard);
            g.create_object_from_definition(&instant, p, Zone::Graveyard);
        }
        for _ in 0..f[3] {
            g.create_object_from_definition(&body[0], p, Zone::Library);
        }
        let mut m = Memory::new(7);
        let action = LegalAction::ActivateAbility {
            source,
            ability_index: *idx,
        };
        let menu =
            PriorityContext::new(&g, p, vec![action.clone(), LegalAction::PassPriority]).unwrap();
        let play = priority(&g, &menu, || 20, &mut m, &[]) == Some(action);
        let got = (play, m.percent_roll() as usize);
        for (j, miss) in [play != (f[4] == 1), got.1 != f[5]].into_iter().enumerate() {
            if miss {
                if errors[f[0]][j] < 2 {
                    eprintln!("{line} {got:?}");
                }
                errors[f[0]][j] += 1;
            }
        }
        count += 1;
    }
    assert_eq!(count, 1440);
    assert_eq!(errors, [[0; 2]; 9]);
}
