// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::game_state::StackEntry;

fn named() -> Vec<(&'static str, ironsmith::cards::CardDefinition)> {
    [
        (
            "Pongify",
            "Mana cost: {U}\nType: Instant\nDestroy target creature. It can't be regenerated. Its controller creates a 3/3 green Ape creature token.",
        ),
        (
            "Rapid Hybridization",
            "Mana cost: {U}\nType: Instant\nDestroy target creature. It can't be regenerated. That creature's controller creates a 3/3 green Frog Lizard creature token.",
        ),
        (
            "Crib Swap",
            "Mana cost: {2}{W}\nType: Kindred Instant — Shapeshifter\nChangeling\nExile target creature. Its controller creates a 1/1 colorless Shapeshifter creature token with changeling.",
        ),
        (
            "Polymorph",
            "Mana cost: {3}{U}\nType: Sorcery\nDestroy target creature. It can't be regenerated. Its controller reveals cards from the top of their library until they reveal a creature card. The player puts that card onto the battlefield, then shuffles all other cards revealed this way into their library.",
        ),
        (
            "Birthing Pod",
            "Mana cost: {3}{G/P}\nType: Artifact\n{1}{G/P}, {T}, Sacrifice a creature: Search your library for a creature card with mana value equal to 1 plus the sacrificed creature's mana value, put that card onto the battlefield, then shuffle. Activate only as a sorcery.",
        ),
        (
            "Natural Order",
            "Mana cost: {2}{G}{G}\nType: Sorcery\nAs an additional cost to cast this spell, sacrifice a green creature.\nSearch your library for a green creature card, put it onto the battlefield, then shuffle.",
        ),
        (
            "Recurring Nightmare",
            "Mana cost: {2}{B}\nType: Enchantment\nSacrifice a creature, Return Recurring Nightmare to its owner's hand: Return target creature card from your graveyard to the battlefield. Activate only as a sorcery.",
        ),
        (
            "Removal",
            "Mana cost: {1}{B}\nType: Instant\nDestroy target creature.",
        ),
        (
            "Useless",
            "Mana cost: {2}\nType: Creature\nPower/Toughness: 2/2\nThis creature can't attack or block.",
        ),
    ]
    .into_iter()
    .map(|(name, text)| (name, compile(name, text)))
    .collect()
}

// PongifyReference.cards: Threats 1-5, a 2/2 indestructible (I), a 2/2
// that can't attack or block (U), a tapped Threat5 (T) and green k/k
// creatures of mana value k (a-e).
struct Cards {
    types: Vec<ironsmith::cards::CardDefinition>,
    // The curriculum creatures are green; CurveReference's are colorless.
    threats: Vec<ironsmith::cards::CardDefinition>,
    useless: ironsmith::cards::CardDefinition,
    green: Vec<ironsmith::cards::CardDefinition>,
}

impl Cards {
    fn put(&self, g: &mut GameState, who: PlayerId, group: &str, zone: Zone) -> Vec<ObjectId> {
        let mut out = vec![];
        for ch in group.bytes().filter(|&b| b != b'-') {
            let def = match ch {
                b'U' => &self.useless,
                b'T' => &self.threats[4],
                b'1'..=b'5' => &self.threats[usize::from(ch - b'1')],
                b'a'..=b'e' => &self.green[usize::from(ch - b'a')],
                _ => &self.types[super::control_tests::card_index(ch)],
            };
            let id = g.create_object_from_definition(def, who, zone);
            if zone == Zone::Battlefield {
                g.remove_summoning_sickness(id);
                if ch == b'T' {
                    g.tap(id);
                }
            }
            out.push(id);
        }
        out
    }
}

fn ability(g: &GameState, id: ObjectId) -> usize {
    g.object(id)
        .unwrap()
        .abilities
        .iter()
        .position(|a| matches!(&a.kind, AbilityKind::Activated(_)) && !a.is_mana_ability())
        .unwrap()
}

fn removal(
    f: &[&str],
    card: &dyn Fn(&str) -> &'static ironsmith::cards::CardDefinition,
    cards: &Cards,
) -> i32 {
    let (source, theirs, ours) = (f[2], f[3], f[4]);
    let window: u8 = f[5].parse().unwrap();
    let (mut g, p, q, _) = setup();
    g.turn.turn_number = 7;
    let foes = cards.put(&mut g, q, theirs, Zone::Battlefield);
    let mine = cards.put(&mut g, p, ours, Zone::Battlefield);
    let all: Vec<_> = foes.iter().chain(&mine).copied().collect();
    let host = g.create_object_from_definition(
        card(match source {
            "P" => "Pongify",
            "R" => "Rapid Hybridization",
            "C" => "Crib Swap",
            _ => "Polymorph",
        }),
        p,
        Zone::Hand,
    );
    g.turn.active_player = if matches!(window, 0 | 2) { p } else { q };
    g.turn.phase = if window == 2 {
        Phase::NextMain
    } else {
        Phase::FirstMain
    };
    g.turn.step = None;
    if window == 3 {
        let spell = g.create_object_from_definition(card("Removal"), q, Zone::Stack);
        let mut entry = StackEntry::new(spell, q);
        entry.targets.push(Target::Object(mine[0]));
        g.stack.push(entry);
    }
    let action = cast(host);
    let mut ai = ForgeController::new(f[6].parse().unwrap());
    ai.set_seat(p, java_profile(f[1]), &[]);
    let ctx = PriorityContext::new(&g, p, vec![action.clone(), LegalAction::PassPriority]).unwrap();
    if ai.decide_priority(&g, &ctx) != action {
        return -1;
    }
    let program = g
        .object(host)
        .unwrap()
        .spell_effect
        .as_deref()
        .unwrap()
        .clone();
    let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        &g,
        &program,
        p,
        Some(host),
        None,
    );
    let Some(req) = reqs.first() else { return -2 };
    let prompt = TargetsContext::new(
        p,
        host,
        "",
        vec![TargetRequirementContext::single(
            "",
            req.legal_targets.clone(),
        )],
    );
    match ai.decide_targets(&g, &prompt).as_slice() {
        [Target::Object(id)] => all.iter().position(|v| v == id).map_or(-3, |i| i as i32),
        _ => -4,
    }
}

fn upgrade(
    f: &[&str],
    card: &dyn Fn(&str) -> &'static ironsmith::cards::CardDefinition,
    cards: &Cards,
) -> [i32; 4] {
    let (source, ours, library, grave) = (f[2], f[3], f[4], f[5]);
    let window: u8 = f[6].parse().unwrap();
    let seed: u64 = f[7].parse().unwrap();
    let (mut g, p, _, _) = setup();
    g.turn.turn_number = 7;
    let mut mine = cards.put(&mut g, p, ours, Zone::Battlefield);
    cards.put(&mut g, p, library, Zone::Library);
    let host = match source {
        "N" => g.create_object_from_definition(card("Natural Order"), p, Zone::Hand),
        name => {
            let name = if name == "B" {
                "Birthing Pod"
            } else {
                "Recurring Nightmare"
            };
            let id = g.create_object_from_definition(card(name), p, Zone::Battlefield);
            mine.push(id);
            id
        }
    };
    let dead = cards.put(&mut g, p, grave, Zone::Graveyard);
    let all: Vec<_> = mine.iter().chain(&dead).copied().collect();
    g.turn.active_player = p;
    g.turn.phase = if window == 0 {
        Phase::FirstMain
    } else {
        Phase::NextMain
    };
    g.turn.step = None;
    let (action, program, activation) = if source == "N" {
        let program = g
            .object(host)
            .unwrap()
            .spell_effect
            .as_deref()
            .unwrap()
            .clone();
        (cast(host), program, None)
    } else {
        let index = ability(&g, host);
        let AbilityKind::Activated(act) = &g.object(host).unwrap().abilities[index].kind else {
            unreachable!()
        };
        (
            LegalAction::ActivateAbility {
                source: host,
                ability_index: index,
            },
            act.effects.clone(),
            Some(act.clone()),
        )
    };
    let mut ai = ForgeController::new(seed);
    ai.set_seat(p, java_profile(f[1]), &[]);
    let ctx = PriorityContext::new(&g, p, vec![action.clone(), LegalAction::PassPriority]).unwrap();
    if ai.decide_priority(&g, &ctx) != action {
        return [0, -1, -1, -1];
    }
    let mut memory = Memory::new(seed);
    let (score, plan) = spell::program_score(
        &g,
        p,
        host,
        &program,
        false,
        activation.as_ref(),
        &mut memory,
    );
    assert!(score > 0, "{f:?}");
    let index = |id: ObjectId| all.iter().position(|&v| v == id).map_or(-3, |i| i as i32);
    let (cmc, sacrificed) = plan.sacrifice.map_or((-1, -2), |id| {
        (mana_value(g.object(id).unwrap()), index(id))
    });
    let target = match plan.announcement.targets.as_deref() {
        Some([Target::Object(id)]) => index(*id),
        _ => -2,
    };
    [1, cmc, sacrificed, target]
}

#[test]
fn java_pongify_polymorph_and_sacrifice_upgrades() {
    let named: &'static _ = Box::leak(Box::new(named()));
    let card = |name: &str| -> &'static ironsmith::cards::CardDefinition {
        &named
            .iter()
            .find(|(n, _): &&(&str, _)| *n == name)
            .unwrap()
            .1
    };
    let cards = Cards {
        types: super::control_tests::cards(),
        threats: (1..=5)
            .map(|n| {
                let haste = if n == 3 { "\nHaste" } else { "" };
                compile(
                    &format!("Threat{n}"),
                    &format!("Mana cost: {{{n}}}\nType: Creature\nPower/Toughness: {n}/{n}{haste}"),
                )
            })
            .collect(),
        useless: card("Useless").clone(),
        green: (1..=5)
            .map(|n| {
                let cost = if n > 1 {
                    format!("{{{}}}{{G}}", n - 1)
                } else {
                    "{G}".into()
                };
                compile(
                    &format!("Green{n}"),
                    &format!("Mana cost: {cost}\nType: Creature\nPower/Toughness: {n}/{n}"),
                )
            })
            .collect(),
    };
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("pongify_upgrade.txt").lines() {
        cases += 1;
        let f: Vec<_> = line.split_whitespace().collect();
        let (got, want): (Vec<i32>, Vec<i32>) = if f[0] == "S" {
            (
                vec![removal(&f, &card, &cards)],
                vec![f[7].parse().unwrap()],
            )
        } else {
            (
                upgrade(&f, &card, &cards).to_vec(),
                f[8..].iter().map(|x| x.parse().unwrap()).collect(),
            )
        };
        if got != want {
            eprintln!("DIFF {line} got {got:?}");
            errors.push(format!("{line} got {got:?}"));
        }
    }
    assert_eq!(cases, 14624);
    assert!(
        errors.is_empty(),
        "{} differences {:#?}",
        errors.len(),
        &errors[..errors.len().min(40)]
    );
}
