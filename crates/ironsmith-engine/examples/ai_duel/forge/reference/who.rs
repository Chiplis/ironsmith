// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::decisions::{DecisionSpec, specs::ChoiceSpec};
use who::Preference::*;

fn prompt(g: &GameState, p: PlayerId, id: ObjectId, players: &[PlayerId]) -> SelectOptionsContext {
    let spec = ChoiceSpec::player(id, g, players);
    let DecisionContext::SelectOptions(menu) = spec.build_context(p, Some(id), g) else {
        panic!()
    };
    menu
}

#[test]
fn java_choose_player() {
    let unit = creature("Probe", (2, 2)).mana_cost(mana(3)).build();
    let land = crate::finishers::tests::land("Forest", ironsmith::Subtype::Forest);
    let mut missed = [0; 7];
    for line in include_str!("who.txt").lines() {
        let mut fields = line.split_whitespace();
        let [n, teams, actor] =
            std::array::from_fn(|_| fields.next().unwrap().parse::<usize>().unwrap());
        // All display names intentionally collide.
        let mut g = GameState::new(vec!["Player".into(); n], 20);
        let seats: Vec<_> = (0..n as u8).map(PlayerId::from_index).collect();
        if teams == 1 {
            g.enable_team_vs_team(vec![seats[..2].to_vec(), seats[2..].to_vec()])
                .unwrap();
        }
        for &p in &seats {
            let mut stats = fields.next().unwrap().split(',');
            let [life, hand, deck, army, lands] =
                std::array::from_fn(|_| stats.next().unwrap().parse::<i32>().unwrap());
            g.players[p.index()].life = life;
            for (zone, num, card) in [
                (Zone::Hand, hand, &unit),
                (Zone::Library, deck, &unit),
                (Zone::Battlefield, army, &unit),
                (Zone::Battlefield, lands, &land),
            ] {
                for _ in 0..num {
                    g.create_object_from_definition(card, p, zone);
                }
            }
        }
        let offered: Vec<_> = fields
            .next()
            .unwrap()
            .bytes()
            .map(|n| seats[usize::from(n - b'0')])
            .collect();
        let menu = prompt(&g, seats[actor], ObjectId::new(), &offered);
        for (i, rule) in [SelfFirst, Protect, Curse, SelfFirst, Ally, Hand, Fewest]
            .into_iter()
            .enumerate()
        {
            let want = fields.next().unwrap().parse::<usize>().unwrap();
            let answer = who::choose(&g, &menu, rule);
            if answer != Some(want) {
                missed[i] += 1;
                if missed[i] <= 6 {
                    eprintln!("{rule:?} picked {answer:?} instead of {want} in {line}");
                }
            }
        }
        assert!(fields.next().is_none())
    }
    assert_eq!(missed, [0; 7]);
}

#[test]
fn player_preference_follows_the_compiled_source() {
    let mut g = GameState::new(vec!["Player".into(); 4], 20);
    let [p, q, r, s] = [0, 1, 2, 3].map(PlayerId::from_index);
    let unit = creature("Probe", (2, 2)).build();
    g.create_object_from_definition(&unit, s, Zone::Hand);
    g.create_object_from_definition(&unit, q, Zone::Battlefield);
    g.create_object_from_definition(&unit, s, Zone::Battlefield);
    g.players[r.index()].life = 4;
    for (text, want) in [
        (
            "Type: Artifact\nAs this artifact enters, choose an opponent.\nAt the beginning of that player's upkeep, this artifact deals X damage to the chosen player, where X is the number of cards in the chosen player's hand minus 4.",
            2,
        ),
        (
            "Type: Artifact\nAs this artifact enters, choose an opponent.\nThe chosen player's maximum hand size is four.",
            2,
        ),
        (
            "Type: Creature — Horror\nPower/Toughness: 6/6\nAs this creature enters, choose an opponent.\nThis creature enters with a -1/-1 counter on it for each creature that player controls.",
            1,
        ),
        (
            "Type: Artifact Creature — Sphinx\nPower/Toughness: 4/4\nFlying\nWhen this creature enters, choose an opponent. If that player has more cards in hand than you, draw cards equal to the difference.",
            2,
        ),
    ] {
        let id = g.create_object_from_definition(&compile("Probe", text), p, Zone::Battlefield);
        let mut menu = prompt(&g, p, id, &[q, r, s]);
        let mut ai = Agent::new([Seat::Forge(Profile::Default); 2], 7, false);
        assert_eq!(ai.decide_options(&g, &menu), [want], "{text}");
        menu.options[want].legal = false;
        assert!(!ai.decide_options(&g, &menu).contains(&want));
    }
    let mut battle = unit.clone();
    battle.card.card_types = vec![CardType::Battle];
    let id = g.create_object_from_definition(&battle, p, Zone::Battlefield);
    let mut menu = prompt(&g, p, id, &[q, r, s]);
    menu.description = "Choose a player to protect this battle".into();
    assert_eq!(who::option(&g, &menu), Some(1));
}
