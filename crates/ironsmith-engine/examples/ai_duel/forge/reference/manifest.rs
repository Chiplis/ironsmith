// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_top_card_visibility() {
    let candidates = [
        creature("Body", (2, 2)).mana_cost(mana(2)).build(),
        compile("Flash", "Mana cost: {2}\nType: Instant\nDraw a card."),
        compile("Rock", "Mana cost: {2}\nType: Artifact"),
        compile(
            "Variable",
            "Mana cost: {X}{G}\nType: Creature\nPower/Toughness: 2/2",
        ),
        creature("Empty", (0, 0)).mana_cost(mana(2)).build(),
        compile(
            "Reader",
            "Mana cost: {2}\nType: Creature\nPower/Toughness: 2/2\nWhen this creature enters, draw a card.",
        ),
    ];
    let spells = ["Manifest", "Cloak"].map(|keyword| {
        ["Sorcery", "Instant"].map(|kind| {
            compile(
                "Mystery",
                &format!("Mana cost: {{2}}\nType: {kind}\n{keyword} the top card of your library."),
            )
        })
    });
    let mut rows = 0;
    let mut errors = [[0; 6]; 2];
    let (mut g, p, q, _) = setup();
    for line in include_str!("manifest.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<usize>().unwrap();
        let kind = usize::from(f[0] == "Cloak");
        let (candidate, phase) = (n(1), n(2));
        if rows % 3 == 0 {
            g = setup().0;
            g.turn.turn_number = 6;
            g.turn.active_player = if phase < 2 { p } else { q };
            (g.turn.phase, g.turn.step) = match phase {
                0 | 2 => (Phase::FirstMain, None),
                1 => (Phase::NextMain, None),
                3 => (Phase::Combat, Some(Step::DeclareAttackers)),
                4 => (Phase::Combat, Some(Step::DeclareBlockers)),
                _ => (Phase::Ending, Some(Step::End)),
            };
            for _ in 0..n(3) {
                g.create_object_from_definition(&candidates[candidate], p, Zone::Library);
            }
            if n(4) > 0
                && let Some(&top) = g.players[p.index()].library.last()
            {
                g.remember_library_group(p, p, &[top], false);
            }
            g.create_object_from_definition(&spells[kind][usize::from(phase > 1)], p, Zone::Hand);
        }
        let id = g.players[p.index()].hand[0];
        let mut m = Memory::new(n(5) as u64);
        let (score, _) = spell::cast(
            &g,
            p,
            id,
            g.object(id).unwrap(),
            &ironsmith::CastingMethod::Normal,
            &mut m,
        );
        let got = (score > 0, m.percent_roll() as usize);
        if got != (n(6) == 1, n(7)) {
            if errors[kind][phase] < 3 {
                eprintln!("{line} {got:?}")
            }
            errors[kind][phase] += 1;
        }
        rows += 1;
    }
    assert_eq!(rows, 1728);
    assert_eq!(errors, [[0; 6]; 2]);
}
