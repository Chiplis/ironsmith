// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::cards::CardDefinition;

fn prohibitors() -> Vec<CardDefinition> {
    vec![
        compile(
            "Grafdigger's Cage",
            "Mana cost: {1}\nType: Artifact\nCreature cards in graveyards and libraries can't enter the battlefield.\nPlayers can't cast spells from graveyards or libraries.",
        ),
        compile(
            "Containment Priest",
            "Mana cost: {1}{W}\nType: Creature — Human Cleric\nPower/Toughness: 2/2\nFlash\nIf a nontoken creature would enter and it wasn't cast, exile it instead.",
        ),
        compile(
            "Soulless Jailer",
            "Mana cost: {2}\nType: Artifact Creature — Phyrexian Golem\nPower/Toughness: 0/4\nPermanent cards in graveyards can't enter the battlefield.\nPlayers can't cast noncreature spells from graveyards or exile.",
        ),
        compile(
            "Worms of the Earth",
            "Mana cost: {2}{B}{B}{B}\nType: Enchantment\nPlayers can't play lands.\nLands can't enter the battlefield.\nAt the beginning of each upkeep, any player may sacrifice two lands or have Worms of the Earth deal 5 damage to that player. If a player does either, destroy Worms of the Earth.",
        ),
    ]
}

// The prohibitor of fixture index k: none, Cage (theirs), Cage (ours),
// Containment Priest, Soulless Jailer or Worms of the Earth.
fn prohibit(g: &mut GameState, p: PlayerId, q: PlayerId, k: usize, cards: &[CardDefinition]) {
    if k == 0 {
        return;
    }
    let def = &cards[[0, 0, 0, 1, 2, 3][k]];
    let id = g.create_object_from_definition(def, if k == 2 { p } else { q }, Zone::Battlefield);
    g.remove_summoning_sickness(id);
}

#[test]
fn java_manifest_and_cloak_prevented() {
    let tops = [
        creature("Candidate", (2, 2)).mana_cost(mana(2)).build(),
        compile("Candidate", "Mana cost: {2}\nType: Artifact"),
        compile("Candidate", "Mana cost: {2}\nType: Instant\nDraw a card."),
        compile("Candidate", "Type: Basic Land — Forest"),
    ];
    let spells = ["Manifest", "Cloak"].map(|keyword| {
        compile(
            "Mystery",
            &format!("Mana cost: {{2}}\nType: Sorcery\n{keyword} the top card of your library."),
        )
    });
    let cards = prohibitors();
    let mut rows = 0;
    let mut diff = vec![];
    for line in include_str!("etb_prevented.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        if f[0] != "M" {
            continue;
        }
        rows += 1;
        let n = |i: usize| f[i].parse::<usize>().unwrap();
        let (k, top, known) = (n(2), n(3), n(4));
        let (mut g, p, q, _) = setup();
        g.turn.turn_number = 6;
        (g.turn.phase, g.turn.step) = (Phase::NextMain, None);
        prohibit(&mut g, p, q, k, &cards);
        for _ in 0..8 {
            g.create_object_from_definition(&tops[3], p, Zone::Library);
        }
        let id = g.create_object_from_definition(&tops[top], p, Zone::Library);
        if known > 0 {
            g.remember_library_group(p, p, &[id], false);
        }
        let spell =
            g.create_object_from_definition(&spells[usize::from(f[1] == "Cloak")], p, Zone::Hand);
        g.update_cant_effects();
        let mut m = Memory::new(n(5) as u64);
        let (score, _) = spell::cast(
            &g,
            p,
            spell,
            g.object(spell).unwrap(),
            &ironsmith::CastingMethod::Normal,
            &mut m,
        );
        let got = (score > 0, m.percent_roll() as usize);
        if got != (n(6) == 1, n(7)) {
            diff.push(format!("{line} got {got:?}"));
        }
    }
    assert_eq!(rows, 2 * 6 * 4 * 2);
    assert!(diff.is_empty(), "{} differences {:#?}", diff.len(), diff);
}

#[test]
fn java_return_to_battlefield_prevented() {
    let cards = prohibitors();
    let skeleton = compile(
        "Reassembling Skeleton",
        "Mana cost: {1}{B}\nType: Creature — Skeleton Warrior\nPower/Toughness: 1/1\n{1}{B}: Return this card from your graveyard to the battlefield tapped.",
    );
    let reanimate = compile(
        "Reanimate",
        "Mana cost: {B}\nType: Sorcery\nPut target creature card from a graveyard onto the battlefield under your control. You lose life equal to its mana value.",
    );
    let swamp = compile("Swamp", "Type: Basic Land — Swamp");
    let five = creature("Probe5", (5, 5)).mana_cost(mana(5)).build();
    let mut rows = 0;
    let mut diff = vec![];
    for line in include_str!("etb_prevented.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        if f[0] != "Z" {
            continue;
        }
        rows += 1;
        let n = |i: usize| f[i].parse::<usize>().unwrap();
        let (ability, k, w) = (n(2), n(3), n(4));
        let (mut g, p, q, _) = setup();
        g.turn.turn_number = 7;
        g.turn.active_player = if w < 2 { p } else { q };
        (g.turn.phase, g.turn.step) = match w {
            0 | 2 => (Phase::FirstMain, None),
            1 => (Phase::NextMain, None),
            _ => (Phase::Ending, Some(Step::End)),
        };
        for _ in 0..2 {
            let id = g.create_object_from_definition(&swamp, p, Zone::Battlefield);
            g.remove_summoning_sickness(id);
        }
        prohibit(&mut g, p, q, k, &cards);
        let bones = g.create_object_from_definition(&skeleton, p, Zone::Graveyard);
        g.create_object_from_definition(&five, p, Zone::Graveyard);
        for who in [p, q] {
            for _ in 0..4 {
                g.create_object_from_definition(&swamp, who, Zone::Library);
            }
        }
        let host =
            (ability == 1).then(|| g.create_object_from_definition(&reanimate, p, Zone::Hand));
        g.update_cant_effects();
        let action = match host {
            Some(id) => cast(id),
            None => LegalAction::ActivateAbility {
                source: bones,
                ability_index: 0,
            },
        };
        let mut ai = ForgeController::new(n(5) as u64);
        ai.set_seat(p, java_profile(f[1]), &[]);
        let mut got = (0, "-".to_string());
        if f[7] != "CantPlaySa" {
            let ctx = PriorityContext::new(&g, p, vec![action.clone(), LegalAction::PassPriority])
                .unwrap();
            if ai.decide_priority(&g, &ctx) == action {
                got.0 = 1;
                if let Some(host) = host {
                    let program = g.object(host).unwrap().spell_effect.clone().unwrap();
                    let reqs =
                        ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                            &g,
                            &program,
                            p,
                            Some(host),
                            None,
                        )
                        .into_iter()
                        .map(|r| TargetRequirementContext::single("", r.legal_targets))
                        .collect();
                    let c = TargetsContext::new(p, host, "", reqs);
                    got.1 = match ai.decide_targets(&g, &c).as_slice() {
                        [Target::Object(id)] if *id == bones => "R".into(),
                        [Target::Object(id)] => g
                            .object(*id)
                            .unwrap()
                            .name
                            .trim_start_matches("Probe")
                            .to_string(),
                        other => format!("{other:?}"),
                    };
                }
            }
        }
        if (got.0, got.1.as_str()) != (n(6), f[8]) {
            diff.push(format!("{line} got {got:?}"));
        }
    }
    assert_eq!(rows, 4 * 2 * 6 * 4 * 2);
    assert!(diff.is_empty(), "{} differences {:#?}", diff.len(), diff);
}
