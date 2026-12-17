// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::game_state::StackEntry;

pub(super) fn named() -> Vec<(&'static str, ironsmith::cards::CardDefinition)> {
    [
        (
            "Goblin Bangchuckers",
            "Mana cost: {2}{R}{R}\nType: Creature — Goblin Warrior\nPower/Toughness: 2/2\n{T}: Flip a coin. If you win the flip, Goblin Bangchuckers deals 2 damage to any target. If you lose the flip, Goblin Bangchuckers deals 2 damage to itself.",
        ),
        (
            "Orcish Captain",
            "Mana cost: {R}\nType: Creature — Orc Warrior\nPower/Toughness: 1/1\n{1}: Flip a coin. If you win the flip, target Orc creature gets +2/+0 until end of turn. If you lose the flip, it gets -0/-2 until end of turn.",
        ),
        (
            "Frenetic Efreet",
            "Mana cost: {1}{U}{R}\nType: Creature — Efreet\nPower/Toughness: 2/1\nFlying\n{0}: Flip a coin. If you win the flip, Frenetic Efreet phases out. If you lose the flip, sacrifice Frenetic Efreet. (While it's phased out, it's treated as though it doesn't exist. It phases in before you untap during your next untap step.)",
        ),
        (
            "Ground Pounder",
            "Mana cost: {1}{G}\nType: Creature — Goblin Warrior\nPower/Toughness: 2/2\n{3}{G}: Roll a six-sided die. Ground Pounder gets +X/+X until end of turn, where X is the result.\nWhenever you roll a 5 or higher on a die, Ground Pounder gains trample until end of turn.",
        ),
        (
            "Delina, Wild Mage",
            "Mana cost: {3}{R}\nType: Legendary Creature — Elf Shaman\nPower/Toughness: 3/2\nWhenever Delina attacks, choose target creature you control, then roll a d20.\n1—14 | Create a tapped and attacking token that's a copy of that creature, except it's not legendary and it has \"At end of combat, exile this token.\"\n15—20 | Create one of those tokens. You may roll again.",
        ),
        (
            "Mages' Contest",
            "Mana cost: {1}{R}{R}\nType: Instant\nYou and target spell's controller bid life. You start the bidding with a bid of 1. In turn order, each player may top the high bid. The bidding ends if the high bid stands. The high bidder loses life equal to the high bid. If you win the bidding, counter that spell.",
        ),
        (
            "Illicit Auction",
            "Mana cost: {3}{R}{R}\nType: Sorcery\nEach player may bid life for control of target creature. You start the bidding with a bid of 0. In turn order, each player may top the high bid. The bidding ends if the high bid stands. The high bidder loses life equal to the high bid and gains control of the creature. (This effect lasts indefinitely.)",
        ),
        (
            "Pain's Reward",
            "Mana cost: {2}{B}\nType: Sorcery\nEach player may bid life. You start the bidding with a bid of any number. In turn order, each player may top the high bid. The bidding ends if the high bid stands. The high bidder loses life equal to the high bid and draws four cards.",
        ),
        (
            "Volcano Hellion",
            "Mana cost: {2}{R}{R}\nType: Creature — Hellion\nPower/Toughness: 6/5\nVolcano Hellion has echo {X}, where X is your life total.\nWhen Volcano Hellion enters, it deals an amount of damage of your choice to you and target creature. The damage can't be prevented.",
        ),
        (
            "Power Leak",
            "Mana cost: {1}{U}\nType: Enchantment — Aura\nEnchant enchantment\nAt the beginning of the upkeep of enchanted enchantment's controller, that player may pay any amount of mana. Power Leak deals 2 damage to that player. Prevent X of that damage, where X is the amount of mana that player paid this way.",
        ),
        (
            "Shapeshifter",
            "Mana cost: {6}\nType: Artifact Creature — Shapeshifter\nPower/Toughness: */7-*\nAs Shapeshifter enters, choose a number between 0 and 7.\nAt the beginning of your upkeep, you may choose a number between 0 and 7.\nShapeshifter's power is equal to the last chosen number and its toughness is equal to 7 minus that number.",
        ),
        (
            "Yusri, Fortune's Flame",
            "Mana cost: {1}{U}{R}\nType: Legendary Creature — Efreet\nPower/Toughness: 2/3\nFlying\nWhenever Yusri attacks, choose a number between 1 and 5. Flip that many coins. For each flip you win, draw a card. For each flip you lose, Yusri deals 2 damage to you. If you won five flips this way, you may cast spells from your hand this turn without paying their mana costs.",
        ),
        (
            "Expert-Level Safe",
            "Mana cost: {2}\nType: Artifact\nWhen Expert-Level Safe enters, exile the top two cards of your library face down.\n{1}, {T}: You and target opponent each secretly choose 1, 2, or 3. Then those choices are revealed. If they match, sacrifice Expert-Level Safe and put all cards exiled with it into their owners' hands. Otherwise, exile the top card of your library face down.",
        ),
        (
            "Walker",
            "Mana cost: {3}\nType: Planeswalker — Dicer\nLoyalty: 3\n+1: Roll a d20.\n1—11 | You gain 1 life.\n12—20 | Draw a card.",
        ),
        (
            "Dicer",
            "Mana cost: {3}\nType: Planeswalker — Dicer\nLoyalty: 3\n0: Roll a six-sided die.\n1—3 | You gain 1 life.\n4—6 | Draw a card.",
        ),
        (
            "Mana Idol",
            "Mana cost: {2}\nType: Artifact\n{2}: Roll a d20.\n1—9 | You gain 1 life.\n10—20 | Draw a card.",
        ),
        (
            "Tap Idol",
            "Mana cost: {2}\nType: Artifact\n{T}: Roll a d20.\n1—9 | You gain 1 life.\n10—20 | Draw a card.",
        ),
        (
            "Sac Idol",
            "Mana cost: {2}\nType: Artifact\nSacrifice Sac Idol: Roll a d20.\n1—9 | You gain 1 life.\n10—20 | Draw a card.",
        ),
        (
            "Glyph",
            "Mana cost: {2}\nType: Enchantment",
        ),
        (
            "Burn",
            "Mana cost: {R}\nType: Instant\nBurn deals 2 damage to any target.",
        ),
        (
            "Orc",
            "Mana cost: {2}\nType: Creature — Orc\nPower/Toughness: 2/2",
        ),
        (
            "Threat1",
            "Mana cost: {1}\nType: Creature\nPower/Toughness: 1/1",
        ),
        (
            "Threat2",
            "Mana cost: {2}\nType: Creature\nPower/Toughness: 2/2",
        ),
        (
            "Threat4",
            "Mana cost: {4}\nType: Creature\nPower/Toughness: 4/4",
        ),
        (
            "Removal",
            "Mana cost: {1}{B}\nType: Instant\nDestroy target creature.",
        ),
    ]
    .into_iter()
    .map(|(name, text)| (name, compile(name, text)))
    .collect()
}

type Card = &'static ironsmith::cards::CardDefinition;

struct Cards(Vec<(&'static str, ironsmith::cards::CardDefinition)>);

impl Cards {
    fn get(&'static self, name: &str) -> Card {
        &self.0.iter().find(|(n, _)| *n == name).unwrap().1
    }

    // ChanceNumberReference.foes: 2 and 4 are Threats, o is a 2/2 Orc.
    fn foes(&'static self, g: &mut GameState, q: PlayerId, group: &str) -> Vec<ObjectId> {
        group
            .chars()
            .filter(|&c| c != '-')
            .map(|c| {
                let name = match c {
                    'o' => "Orc",
                    '2' => "Threat2",
                    _ => "Threat4",
                };
                let id = g.create_object_from_definition(self.get(name), q, Zone::Battlefield);
                g.remove_summoning_sickness(id);
                id
            })
            .collect()
    }
}

fn spell_on_stack(g: &mut GameState, card: Card, owner: PlayerId, target: ObjectId) {
    let spell = g.create_object_from_definition(card, owner, Zone::Stack);
    let mut entry = StackEntry::new(spell, owner);
    entry.targets.push(Target::Object(target));
    g.stack.push(entry);
}

fn forests(g: &mut GameState, p: PlayerId, n: usize) {
    let forest = land("Forest", ironsmith::Subtype::Forest);
    for _ in 0..n {
        g.create_object_from_definition(&forest, p, Zone::Battlefield);
    }
}

fn label(g: &GameState, all: &[ObjectId], p: PlayerId, targets: &[Target]) -> String {
    match targets {
        [Target::Player(x)] => if *x == p { "P" } else { "Q" }.into(),
        [Target::Object(id)] => all.iter().position(|v| v == id).map_or_else(
            || {
                if g.object(*id).is_some_and(|o| o.zone == Zone::Stack) {
                    "S".into()
                } else {
                    "?".into()
                }
            },
            |i| i.to_string(),
        ),
        [] => "-".into(),
        _ => "?".into(),
    }
}

fn decide(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    action: LegalAction,
    program: &ironsmith::resolution::ResolutionProgram,
    profile: Profile,
    seed: u64,
    all: &[ObjectId],
) -> (bool, String) {
    let mut ai = Agent::new([Seat::Forge(profile); 2], seed, false);
    let menu = PriorityContext::new(g, p, vec![action.clone(), LegalAction::PassPriority]).unwrap();
    if ai.decide_priority(g, &menu) != action {
        return (false, "-".into());
    }
    let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        program,
        p,
        Some(id),
        None,
    );
    let target = match reqs.as_slice() {
        [] => "-".into(),
        [req] => {
            let menu = TargetsContext::new(
                p,
                id,
                "",
                vec![TargetRequirementContext::single(
                    "",
                    req.legal_targets.clone(),
                )],
            );
            label(g, all, p, &ai.decide_targets(g, &menu))
        }
        _ => "?".into(),
    };
    (true, target)
}

fn activation(cards: &'static Cards, f: &[&str]) -> (bool, String) {
    let card = match f[2] {
        "B" => "Goblin Bangchuckers",
        "O" => "Orcish Captain",
        "E" => "Frenetic Efreet",
        "G" => "Ground Pounder",
        "M" => "Mana Idol",
        "K" => "Tap Idol",
        "S" => "Sac Idol",
        "D" => "Walker",
        _ => "Dicer",
    };
    let window: u8 = f[4].parse().unwrap();
    let life: i32 = f[5].parse().unwrap();
    let (mut g, p, q, _) = setup();
    g.turn.turn_number = 7;
    for who in [p, q] {
        g.players[who.index()].life = life;
    }
    let host = g.create_object_from_definition(cards.get(card), p, Zone::Battlefield);
    g.remove_summoning_sickness(host);
    if g.calculated_card_types(host).contains(&CardType::Planeswalker) {
        let loyalty = ironsmith::object::CounterType::Loyalty;
        let n = g.counter_count(host, loyalty);
        g.remove_counters(host, loyalty, n, None, None);
        g.add_counters(host, loyalty, 3);
    }
    forests(&mut g, p, 4);
    let foes = cards.foes(&mut g, q, f[3]);
    let mut all = foes.clone();
    all.push(host);
    g.turn.active_player = if matches!(window, 1..=3 | 7 | 8) { p } else { q };
    (g.turn.phase, g.turn.step) = match window {
        0 | 1 => (Phase::Ending, Some(Step::End)),
        2..=4 => (Phase::Combat, Some(Step::DeclareBlockers)),
        8 => (Phase::NextMain, None),
        _ => (Phase::FirstMain, None),
    };
    if matches!(window, 2..=4) {
        let mut c = ironsmith::CombatState::default();
        c.block_declaration_complete = true;
        let pair = if window == 4 {
            foes.first()
                .map(|&a| (a, AttackTarget::Player(p), Some(host)))
        } else {
            Some((
                host,
                AttackTarget::Player(q),
                foes.first().copied().filter(|_| window == 3),
            ))
        };
        if let Some((attacker, target, blocker)) = pair {
            c.attackers.push(ironsmith::AttackerInfo {
                creature: attacker,
                target,
            });
            if let Some(b) = blocker {
                c.blockers.insert(attacker, vec![b]);
                c.blocked_attackers.insert(attacker);
            }
        }
        g.combat = Some(c);
    }
    if window == 5 {
        spell_on_stack(&mut g, cards.get("Removal"), q, host);
    }
    if window == 6 {
        spell_on_stack(&mut g, cards.get("Burn"), q, host);
    }
    let index = g
        .object(host)
        .unwrap()
        .abilities
        .iter()
        .position(|a| matches!(&a.kind, AbilityKind::Activated(_)) && !a.is_mana_ability())
        .unwrap();
    let AbilityKind::Activated(act) = &g.object(host).unwrap().abilities[index].kind else {
        unreachable!()
    };
    let program = act.effects.clone();
    let action = LegalAction::ActivateAbility {
        source: host,
        ability_index: index,
    };
    // Loyalty abilities are sorcery speed, an engine restriction.
    if act.is_loyalty_ability
        && !ironsmith::decision::compute_legal_actions(&g, p)
            .is_ok_and(|actions| actions.contains(&action))
    {
        return (false, "-".into());
    }
    decide(
        &g,
        p,
        host,
        action,
        &program,
        java_profile(f[1]),
        f[6].parse().unwrap(),
        &all,
    )
}

fn bid_card(c: &str) -> &'static str {
    match c {
        "M" => "Mages' Contest",
        "I" => "Illicit Auction",
        _ => "Pain's Reward",
    }
}

fn bid_cast(cards: &'static Cards, f: &[&str]) -> (bool, String) {
    let stack: u8 = f[4].parse().unwrap();
    let (mut g, p, q, _) = setup();
    g.turn.turn_number = 7;
    let foes = cards.foes(&mut g, q, f[3]);
    let ours = g.create_object_from_definition(cards.get("Threat1"), p, Zone::Battlefield);
    g.remove_summoning_sickness(ours);
    let mut all = foes.clone();
    all.push(ours);
    g.turn.active_player = if stack == 1 { q } else { p };
    (g.turn.phase, g.turn.step) = (Phase::FirstMain, None);
    if stack == 1 {
        spell_on_stack(&mut g, cards.get("Removal"), q, ours);
    }
    if stack == 2 {
        let victim = foes.first().copied().unwrap_or(ours);
        spell_on_stack(&mut g, cards.get("Removal"), p, victim);
    }
    let host = g.create_object_from_definition(cards.get(bid_card(f[2])), p, Zone::Hand);
    let program = g
        .object(host)
        .unwrap()
        .spell_effect
        .as_deref()
        .unwrap()
        .clone();
    decide(
        &g,
        p,
        host,
        cast(host),
        &program,
        java_profile(f[1]),
        f[5].parse().unwrap(),
        &all,
    )
}

// C rows: the raise confirmations for bids 0 to 11 against an opposing high
// bidder, the raise and Pain's Reward's opening bid. IronSmith never asks
// the high bidder, so the Java answer for that case is not compared.
fn raise(cards: &'static Cards, f: &[&str]) -> Vec<String> {
    let (mut g, p, _, _) = setup();
    g.players[p.index()].life = f[2].parse().unwrap();
    let host = g.create_object_from_definition(cards.get(bid_card(f[1])), p, Zone::Stack);
    let mut m = Memory::new(0);
    let bits: String = (0..12)
        .map(|bid| {
            let ask =
                BooleanContext::new(p, Some(host), format!("Top the high bid of {bid} life?"));
            if boolean(&g, &ask, &mut m) { '1' } else { '0' }
        })
        .collect();
    let menu = NumberContext::new(
        p,
        Some(host),
        2,
        u32::MAX,
        "Choose a life bid greater than 1",
    );
    let raise = number(&g, &menu, &mut m) - 1;
    let opening = if f[1] == "R" {
        let menu = NumberContext::new(p, Some(host), 0, u32::MAX, "Choose your opening life bid");
        number(&g, &menu, &mut m).to_string()
    } else {
        f[6].into()
    };
    vec![bits, f[4].into(), raise.to_string(), opening]
}

fn numbers(cards: &'static Cards, f: &[&str]) -> String {
    let (mut g, p, q, _) = setup();
    g.turn.turn_number = 7;
    g.turn.active_player = p;
    let mut m = Memory::new(0);
    match f[1] {
        "L" => {
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
            let glyph = g.create_object_from_definition(cards.get("Glyph"), p, Zone::Battlefield);
            let lands: u32 = f[3].parse().unwrap();
            forests(&mut g, p, lands as usize);
            let owner = if f[2] == "0" { p } else { q };
            let aura =
                g.create_object_from_definition(cards.get("Power Leak"), owner, Zone::Battlefield);
            assert!(
                g.attach_object_to_target(aura, ironsmith::object::AttachmentTarget::Object(glyph))
            );
            let ask = BooleanContext::new(p, Some(aura), "");
            if !boolean(&g, &ask, &mut m) {
                return "0".into();
            }
            number(&g, &NumberContext::x_value(p, aura, lands), &mut m).to_string()
        }
        "H" => {
            let lands: usize = f[2].parse().unwrap();
            let host =
                g.create_object_from_definition(cards.get("Volcano Hellion"), p, Zone::Battlefield);
            forests(&mut g, p, lands);
            // Forge's ChooseAnyNumber asks announceRequirements, which pays
            // attention only to the mana left over. Compare AILogic Min.
            number(
                &g,
                &NumberContext::new(p, Some(host), 0, u32::MAX, ""),
                &mut m,
            )
            .to_string()
        }
        "S" => {
            let host =
                g.create_object_from_definition(cards.get("Shapeshifter"), p, Zone::Battlefield);
            number(&g, &NumberContext::new(p, Some(host), 0, 7, ""), &mut m).to_string()
        }
        "Y" => {
            let host = g.create_object_from_definition(
                cards.get("Yusri, Fortune's Flame"),
                p,
                Zone::Battlefield,
            );
            number(&g, &NumberContext::new(p, Some(host), 1, 5, ""), &mut m).to_string()
        }
        _ => {
            let host = g.create_object_from_definition(
                cards.get("Expert-Level Safe"),
                p,
                Zone::Battlefield,
            );
            let menu = SelectOptionsContext::new(
                p,
                Some(host),
                "",
                (0..3)
                    .map(|x| SelectableOption::new(x, (x + 1).to_string()))
                    .collect(),
                1,
                1,
            );
            let mut m = Memory::new(f[2].parse().unwrap());
            options(&g, &menu, &mut m)
                .unwrap_or_default()
                .first()
                .map_or(0, |x| x + 1)
                .to_string()
        }
    }
}

#[test]
fn java_chance_bid_and_number_choices() {
    let cards: &'static Cards = Box::leak(Box::new(Cards(named())));
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("chance_and_numbers.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let (got, want): (Vec<String>, Vec<String>) = match f[0] {
            "F" | "B" => {
                let (play, target) = if f[0] == "F" {
                    activation(cards, &f)
                } else {
                    bid_cast(cards, &f)
                };
                let n = f.len();
                (
                    vec![usize::from(play).to_string(), target],
                    vec![f[n - 2].into(), f[n - 1].into()],
                )
            }
            "D" => {
                let (mut g, p, _, _) = setup();
                let host = g.create_object_from_definition(
                    cards.get("Delina, Wild Mage"),
                    p,
                    Zone::Battlefield,
                );
                let ask = BooleanContext::new(p, Some(host), "Repeat this process?");
                let again = boolean(&g, &ask, &mut Memory::new(0));
                (vec![usize::from(again).to_string()], vec![f[2].into()])
            }
            "C" => (
                raise(cards, &f),
                f[3..].iter().map(|x| x.to_string()).collect(),
            ),
            "N" => {
                let want = match f[1] {
                    "H" => f[4],
                    _ => f[f.len() - 1],
                };
                (vec![numbers(cards, &f)], vec![want.into()])
            }
            _ => panic!("{line}"),
        };
        cases += 1;
        if got != want {
            eprintln!("DIFF {line} got {got:?}");
            errors.push(format!("{line} got {got:?}"));
        }
    }
    assert_eq!(cases, 6510);
    assert!(
        errors.is_empty(),
        "{} differences {:#?}",
        errors.len(),
        &errors[..errors.len().min(40)]
    );
}
