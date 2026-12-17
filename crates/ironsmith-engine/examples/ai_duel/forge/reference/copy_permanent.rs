// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

const ABILITIES: [(&str, &str); 7] = [
    (
        "Spell",
        "Mana cost: {1}\nType: Instant\nCreate a token that's a copy of target creature.",
    ),
    (
        "Engine",
        "Mana cost: {2}\nType: Enchantment\n{1}: Create a token that's a copy of target nonlegendary creature you control, except it has haste. Sacrifice it at the beginning of the next end step.",
    ),
    (
        "Engine",
        "Mana cost: {2}\nType: Enchantment\n{1}: Create a token that's a copy of target artifact or creature you control, except it's an artifact in addition to its other types. That token gains haste. Exile it at the beginning of the next end step.",
    ),
    (
        "Reflection",
        "Mana cost: {3}\nType: Creature\nPower/Toughness: 2/2\n{1}: Create a token that's a copy of another target nonlegendary creature you control, except it has haste. Sacrifice it at the beginning of the next end step.",
    ),
    (
        "Engine",
        "Mana cost: {2}\nType: Enchantment\n{1}: Create a token that's a copy of target creature you control, except it isn't legendary.",
    ),
    (
        "Spell",
        "Mana cost: {1}\nType: Instant\nChoose a nonlegendary creature on the battlefield. Target creature becomes a copy of that creature until end of turn.",
    ),
    (
        "Engine",
        "Mana cost: {2}\nType: Enchantment\n{1}: Target Shapeshifter becomes a copy of target creature until your next turn.",
    ),
];

struct Cards {
    control: Vec<ironsmith::cards::CardDefinition>,
    legend: ironsmith::cards::CardDefinition,
    reflection: ironsmith::cards::CardDefinition,
}

impl Cards {
    fn new() -> Self {
        Self {
            control: super::control_tests::cards(),
            legend: compile(
                "Legend",
                "Mana cost: {4}\nType: Legendary Creature\nPower/Toughness: 4/4",
            ),
            reflection: compile(
                "Reflection",
                "Mana cost: {4}\nType: Creature\nPower/Toughness: 6/6",
            ),
        }
    }

    // The board codes of CopyPermReference.board.
    fn board(&self, g: &mut GameState, who: PlayerId, group: &str) -> Vec<ObjectId> {
        let mut ids = vec![];
        for ch in group.bytes().filter(|&b| b != b'-') {
            ids.push(match ch {
                b'G' => g.create_object_from_definition(&self.legend, who, Zone::Battlefield),
                b'R' => g.create_object_from_definition(&self.reflection, who, Zone::Battlefield),
                b'T' => g.create_token_object_from_definition(
                    &self.control[super::control_tests::card_index(b'2')],
                    who,
                    Zone::Battlefield,
                ),
                _ => g.create_object_from_definition(
                    &self.control[super::control_tests::card_index(ch)],
                    who,
                    Zone::Battlefield,
                ),
            });
        }
        ids
    }
}

fn window(g: &mut GameState, w: &str, p: PlayerId, q: PlayerId) {
    g.turn.turn_number = 7;
    g.turn.active_player = if w == "3" { q } else { p };
    (g.turn.phase, g.turn.step) = match w {
        "0" => (Phase::FirstMain, None),
        "1" => (Phase::Combat, Some(Step::DeclareAttackers)),
        "2" => (Phase::NextMain, None),
        _ => (Phase::Ending, Some(Step::End)),
    };
}

fn program_of(g: &GameState, id: ObjectId) -> ironsmith::resolution::ResolutionProgram {
    let o = g.object(id).unwrap();
    o.abilities
        .iter()
        .find_map(|a| match &a.kind {
            AbilityKind::Activated(act) if !a.is_mana_ability() => Some(act.effects.clone()),
            AbilityKind::Triggered(t) => Some(t.effects.clone()),
            _ => None,
        })
        .or_else(|| o.spell_effect.as_deref().cloned())
        .unwrap()
}

fn legal(g: &GameState, p: PlayerId, id: ObjectId) -> Vec<TargetRequirementContext> {
    let program = program_of(g, id);
    ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        &program,
        p,
        Some(id),
        None,
    )
    .into_iter()
    .map(|r| TargetRequirementContext::single("", r.legal_targets))
    .collect()
}

fn index(all: &[ObjectId], answer: &[Target], host: Option<ObjectId>) -> i32 {
    match answer {
        [Target::Object(id)] if Some(*id) == host => 99,
        [Target::Object(id)] => all.iter().position(|x| x == id).map_or(-2, |i| i as i32),
        [] => -1,
        _ => -3,
    }
}

#[test]
fn java_copy_permanent() {
    let cards = Cards::new();
    let hosts = ABILITIES.map(|(name, text)| compile(name, text));
    let morph = compile(
        "Morph",
        "Mana cost: {3}\nType: Creature\nPower/Toughness: 2/2\nAt the beginning of your upkeep, you may have this creature become a copy of another target creature.",
    );
    let delina = compile(
        "Delina",
        "Mana cost: {3}{R}\nType: Legendary Creature — Elf Shaman\nPower/Toughness: 3/2\nWhenever Delina attacks, choose target creature you control, then roll a d20.\n1—14 | Create a tapped and attacking token that's a copy of that creature, except it's not legendary and it has \"At end of combat, exile this token.\"\n15—20 | Create one of those tokens. You may roll again.",
    );
    let image = compile(
        "Image",
        "Mana cost: {1}{U}\nType: Creature — Illusion\nPower/Toughness: 0/0\nYou may have this creature enter as a copy of any creature on the battlefield, except it's an Illusion in addition to its other types and it has \"When this creature becomes the target of a spell or ability, sacrifice it.\"",
    );
    let harvest = compile(
        "Harvest",
        "Mana cost: {1}\nType: Instant\nFor each token you control, create a token that's a copy of that permanent.",
    );
    let mut count = std::collections::BTreeMap::<&str, usize>::new();
    let mut errors = std::collections::BTreeMap::<&str, usize>::new();
    let mut diff = vec![];
    for line in include_str!("copy_permanent.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        *count.entry(f[0]).or_default() += 1;
        let (mut g, p, q, _) = setup();
        let mut m = Memory::new(f[2].parse().unwrap());
        m.profile = java_profile(f[1]);
        let ok = match f[0] {
            "P" => {
                let k: usize = f[3].parse().unwrap();
                let mut all = cards.board(&mut g, p, f[4]);
                let in_hand = k == 0 || k == 5;
                let host = g.create_object_from_definition(
                    &hosts[k],
                    p,
                    if in_hand {
                        Zone::Hand
                    } else {
                        Zone::Battlefield
                    },
                );
                g.remove_summoning_sickness(host);
                all.extend(cards.board(&mut g, q, f[5]));
                window(&mut g, f[6], p, q);
                let act = if in_hand {
                    cast(host)
                } else {
                    let ability_index = g
                        .object(host)
                        .unwrap()
                        .abilities
                        .iter()
                        .position(|a| matches!(a.kind, AbilityKind::Activated(_)))
                        .unwrap();
                    LegalAction::ActivateAbility {
                        source: host,
                        ability_index,
                    }
                };
                let ctx = PriorityContext::new(&g, p, vec![act.clone(), LegalAction::PassPriority])
                    .unwrap();
                let mut got = -1;
                if priority(&g, &ctx, || 18, &mut m, &[]) == Some(act) {
                    let menu = TargetsContext::new(p, host, "", legal(&g, p, host));
                    got = index(
                        &all,
                        &choices::targets(&g, &menu, &mut m).unwrap_or_default(),
                        None,
                    );
                    if got == -1 {
                        got = -4;
                    }
                }
                got == f[8].parse::<i32>().unwrap()
            }
            "T" | "D" => {
                let mut all = cards.board(&mut g, p, f[3]);
                let host = g.create_object_from_definition(
                    if f[0] == "T" { &morph } else { &delina },
                    p,
                    Zone::Battlefield,
                );
                all.extend(cards.board(&mut g, q, f[4]));
                let reqs = legal(&g, p, host);
                let got = if reqs.iter().all(|r| r.legal_targets.is_empty()) {
                    -1
                } else {
                    let menu = TargetsContext::new(p, host, "", reqs);
                    index(
                        &all,
                        &choices::targets(&g, &menu, &mut m).unwrap_or_default(),
                        Some(host),
                    )
                };
                let mut ok = f[5] == "1" && got == f[6].parse::<i32>().unwrap();
                if f[0] == "T" {
                    let confirm =
                        choices::boolean(&g, &BooleanContext::new(p, Some(host), ""), &mut m);
                    ok &= confirm == (f[7] == "1");
                }
                ok
            }
            "M" => {
                let mut all = cards.board(&mut g, p, f[3]);
                all.extend(cards.board(&mut g, q, f[4]));
                let host = g.create_object_from_definition(&image, p, Zone::Hand);
                let creatures: Vec<_> = all
                    .iter()
                    .copied()
                    .filter(|&id| g.object(id).is_some_and(|o| o.is_creature()))
                    .collect();
                let mut options = vec![SelectableOption::new(0, "")];
                for (i, &id) in creatures.iter().enumerate() {
                    options.push(SelectableOption::new(1 + i, "").with_object(id));
                }
                let menu = SelectOptionsContext::new(
                    p,
                    Some(host),
                    "Choose what to copy as this permanent enters",
                    options,
                    1,
                    1,
                );
                let got = match choices::options(&g, &menu, &mut m).as_deref() {
                    Some([i]) if *i > 0 => {
                        all.iter().position(|&x| x == creatures[i - 1]).unwrap() as i32
                    }
                    _ => -1,
                };
                let will = i32::from(!creatures.is_empty());
                will == f[5].parse::<i32>().unwrap() && got == f[6].parse::<i32>().unwrap()
            }
            "S" => {
                cards.board(&mut g, p, f[3]);
                let host = g.create_object_from_definition(&harvest, p, Zone::Hand);
                window(&mut g, f[4], p, q);
                let ctx = PriorityContext::new(&g, p, vec![cast(host), LegalAction::PassPriority])
                    .unwrap();
                let play = priority(&g, &ctx, || 18, &mut m, &[]) == Some(cast(host));
                play == (f[5] == "cast")
            }
            _ => panic!("{line}"),
        };
        if !ok {
            let e = errors.entry(f[0]).or_default();
            if *e < 8 {
                diff.push(line);
            }
            *e += 1;
        }
    }
    assert_eq!(
        count.into_iter().collect::<Vec<_>>(),
        [("D", 432), ("M", 432), ("P", 12096), ("S", 448), ("T", 432)]
    );
    assert!(errors.is_empty(), "{errors:?} {diff:#?}");
}
