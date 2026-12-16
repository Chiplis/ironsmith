// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::object::{AttachmentTarget, ObjectKind};

#[test]
fn java_repeat_each() {
    let rule=[
        "Type: Sorcery\nEach player loses 1 life for each creature they control.",
        "Type: Creature\nPower/Toughness: 2/2\n{T}: Each player loses 1 life for each Swamp they control.",
        "Type: Sorcery\nFor each creature token on the battlefield, its controller creates a token that's a copy of that creature.",
        "Type: Creature\nPower/Toughness: 2/2\n{1}{W}: Attach all Equipment you control to this creature.",
        "Type: Sorcery\nEach player who controls six or more lands chooses five lands they control and sacrifices the rest. Each player who controls four or fewer lands may search their library for up to X basic land cards and put them onto the battlefield, where X is five minus the number of lands they control. Then each player who searched their library this way shuffles.",
        "Type: Creature\nPower/Toughness: 2/2\nExile this creature: Each opponent chooses two cards in their graveyard and exiles the rest."
    ].map(|t|compile("Process",&format!("Mana cost: {{2}}\n{t}")));
    let land = compile("Swamp", "Type: Basic Land — Swamp");
    let gear = compile(
        "Blade",
        "Mana cost: {1}\nType: Artifact — Equipment\nEquip {1}",
    );
    let token = compile("Token", "Type: Artifact");
    let unit = creature("Unit", (1, 1)).build();
    let mut count = 0;
    let mut errors = [0; 6];
    let seats = [0, 1, 2].map(PlayerId::from_index);
    let p = seats[0];
    for line in include_str!("process.txt").lines() {
        let f: Vec<_> = line
            .split_whitespace()
            .map(|v| v.parse::<usize>().unwrap())
            .collect();
        let k = f[0];
        let mut g = GameState::new(vec!["Seat".into(); 3], 20);
        g.turn.active_player = if f[4] == 2 { seats[1] } else { p };
        g.turn.phase = if f[4] == 1 {
            Phase::NextMain
        } else {
            Phase::FirstMain
        };
        g.turn.step = None;
        g.turn.turn_number = 6;
        g.players[0].life = f[5] as i32;
        let field = matches!(k, 1 | 3 | 5);
        let id = g.create_object_from_definition(
            &rule[k],
            p,
            if field { Zone::Battlefield } else { Zone::Hand },
        );
        for (seat, who) in seats.into_iter().enumerate() {
            for i in 0..f[seat + 1] {
                let card = match k {
                    1 | 4 => &land,
                    2 if i == 1 && f[3] == 1 => &token,
                    3 => &gear,
                    _ => &unit,
                };
                let zone = if k == 5 && who != p {
                    Zone::Graveyard
                } else {
                    Zone::Battlefield
                };
                let item = g.create_object_from_definition(card, who, zone);
                if k == 2 {
                    g.object_mut(item).unwrap().kind = ObjectKind::Token;
                }
                if k == 3 && seat == 0 && i == 0 && f[3] != 0 {
                    assert!(g.attach_object_to_target(item, AttachmentTarget::Object(id)));
                }
            }
        }
        let o = g.object(id).unwrap();
        let act = o.abilities.iter().find_map(|a| match &a.kind {
            AbilityKind::Activated(act) => Some(act),
            _ => None,
        });
        let program = if field {
            &act.unwrap().effects
        } else {
            o.spell_effect.as_deref().unwrap()
        };
        let mut m = Memory::new(7);
        let (score, plan) = spell::program_score(&g, p, id, program, field, act, &mut m);
        let got = [usize::from(score > 0), m.roll(100) as usize];
        if got != f[6..] {
            if errors[k] < 3 {
                eprintln!("{line} {got:?} {:?}", plan.kind);
            }
            errors[k] += 1;
        }
        count += 1;
    }
    assert_eq!(count, 6804);
    assert_eq!(errors, [0; 6]);
}
