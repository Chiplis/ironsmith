// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_reveal_until() {
    let hunt = compile(
        "Hunt",
        "Mana cost: {1}\nType: Sorcery\nReveal cards from the top of your library until you reveal a nonland card, then put all cards revealed this way into your hand.",
    );
    let druid = compile(
        "Druid",
        "Mana cost: {2}\nType: Creature\nPower/Toughness: 2/2\n{G}, {T}: Reveal cards from the top of your library until you reveal a basic land card. Put that card into your hand and all other cards revealed this way into your graveyard.",
    );
    let oath = compile(
        "Oath",
        "Mana cost: {2}\nType: Enchantment\nAt the beginning of each player's upkeep, that player chooses target player who controls more creatures than they do and is their opponent. The first player may reveal cards from the top of their library until they reveal a creature card. If the first player does, that player puts that card onto the battlefield and all other cards revealed this way into their graveyard.",
    );
    let forest = compile("Forest", "Type: Basic Land — Forest");
    let unit = creature("Unit", (3, 3)).mana_cost(mana(3)).build();
    let p = PlayerId::from_index(0);
    let q = PlayerId::from_index(1);
    let mut errors = 0;
    let mut count = 0;
    for line in include_str!("consult.txt").lines() {
        let f: Vec<_> = line
            .split_whitespace()
            .map(|s| s.parse::<usize>().unwrap())
            .collect();
        let mut g = GameState::new(vec!["Seat".into(); f[0]], 20);
        g.turn.active_player = if f[4] == 0 { p } else { q };
        (g.turn.phase, g.turn.step) = if f[4] == 2 {
            (Phase::Ending, Some(Step::End))
        } else {
            (Phase::FirstMain, None)
        };
        let mut deck = vec![hunt.clone(), oath.clone()];
        let trigger = g.create_object_from_definition(&oath, p, Zone::Battlefield);
        let source = g.create_object_from_definition(&hunt, p, Zone::Hand);
        let activation = (f[3] & 1 != 0).then(|| {
            deck.push(druid.clone());
            g.create_object_from_definition(&druid, p, Zone::Battlefield)
        });
        if f[3] & 2 != 0 {
            deck.push(forest.clone());
            g.create_object_from_definition(&forest, p, Zone::Hand);
        }
        for i in 0..f[1] {
            let d = if i < f[2] { &unit } else { &forest };
            deck.push(d.clone());
            g.create_object_from_definition(d, p, Zone::Library);
        }
        for _ in 0..2 {
            let mut m = Memory::new(7);
            m.register_deck(&deck);
            let c = BooleanContext::new(p, Some(trigger), "");
            let confirm = choices::boolean(&g, &c, &mut m);
            let (score, plan) = if let Some(id) = activation {
                let act = g
                    .object(id)
                    .unwrap()
                    .abilities
                    .iter()
                    .find_map(|a| match &a.kind {
                        AbilityKind::Activated(a) => Some(a),
                        _ => None,
                    })
                    .unwrap();
                spell::program_score(&g, p, id, &act.effects, false, Some(act), &mut m)
            } else {
                spell::cast(
                    &g,
                    p,
                    source,
                    g.object(source).unwrap(),
                    &ironsmith::CastingMethod::Normal,
                    &mut m,
                )
            };
            let got = [
                usize::from(confirm),
                usize::from(score > 0),
                m.roll(100) as usize,
            ];
            if got != f[5..] {
                if errors < 6 {
                    eprintln!(
                        "{line} {got:?} {:?} {:?}",
                        plan.consult,
                        Plan::current(&g, trigger, &m).consult
                    );
                }
                errors += 1;
            }
            g.players[p.index()].library.reverse();
        }
        count += 1;
    }
    assert_eq!(count, 552);
    assert_eq!(errors, 0);
}
