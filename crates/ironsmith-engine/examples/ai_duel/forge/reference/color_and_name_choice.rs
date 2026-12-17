// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::{
    AttackerInfo, Color, CombatState,
    cards::CardDefinition,
    decisions::context::{SelectOptionsContext, SelectableOption},
};
use std::collections::BTreeMap;

const BOARDS: [&str; 12] = [
    "G,G,G|G|G,G|R,R|R",
    "U,U,W,W|U|W|B,B,G|B",
    "R,R,G,G|R|G|W,W,W,U|U",
    "B,B,B||B,R|G,G|G,W",
    "WU,WU,W|U||R,BR|B",
    "||||",
    "G,G,G,G,R|G|G|eU,eU|G",
    "2R,2R,3R|W|W|5G,1G|",
    "W,W,W|W|W,W|W,U,U|",
    "G,G|R,R,R|G|B|",
    "1B,1B,4G,2U|R|2W,3W|4U,1U,1W|5R",
    "L,L,4G,G,5U|eB|L,aB|L,3R,3G,G|L",
];

// The Oracle text of the scripts the Java reference loads.
fn script(key: &str) -> CardDefinition {
    let (name, text) = match key {
        "Iona" => (
            "Iona, Shield of Emeria",
            "Mana cost: {6}{W}{W}{W}\nType: Legendary Creature — Angel\nPower/Toughness: 7/7\nFlying\nAs Iona, Shield of Emeria enters, choose a color.\nYour opponents can't cast spells of the chosen color.",
        ),
        "Voice" => (
            "Voice of All",
            "Mana cost: {2}{W}{W}\nType: Creature — Angel\nPower/Toughness: 2/2\nFlying\nAs Voice of All enters, choose a color.\nVoice of All has protection from the chosen color.",
        ),
        "Blessing" => (
            "Benevolent Blessing",
            "Mana cost: {1}{W}\nType: Enchantment — Aura\nFlash\nEnchant creature\nAs Benevolent Blessing enters, choose a color.\nEnchanted creature has protection from the chosen color. This effect doesn't remove Auras and Equipment you control that are already attached to it.",
        ),
        "Painter" => (
            "Painter's Servant",
            "Mana cost: {2}\nType: Artifact Creature — Scarecrow\nPower/Toughness: 1/3\nAs Painter's Servant enters, choose a color.\nAll cards that aren't on the battlefield, spells, and permanents are the chosen color in addition to their other colors.",
        ),
        "Quirion" => (
            "Quirion Elves",
            "Mana cost: {1}{G}\nType: Creature — Elf Druid\nPower/Toughness: 1/1\nAs Quirion Elves enters, choose a color.\n{T}: Add {G}.\n{T}: Add one mana of the chosen color.",
        ),
        "Heath" => (
            "Thriving Heath",
            "Type: Land\nThriving Heath enters tapped.\nAs Thriving Heath enters, choose a color other than white.\n{T}: Add {W} or one mana of the chosen color.",
        ),
        "Banner" => (
            "Heraldic Banner",
            "Mana cost: {3}\nType: Artifact\nAs Heraldic Banner enters, choose a color.\nCreatures you control of the chosen color get +1/+0.\n{T}: Add one mana of the chosen color.",
        ),
        "Moat" => (
            "Teferi's Moat",
            "Mana cost: {3}{W}{U}\nType: Enchantment\nAs Teferi's Moat enters, choose a color.\nCreatures of the chosen color without flying can't attack you.",
        ),
        "Tablet" => (
            "Tablet of the Guilds",
            "Mana cost: {2}\nType: Artifact\nAs Tablet of the Guilds enters, choose two colors.\nWhenever you cast a spell, if it's at least one of the chosen colors, you gain 1 life for each of the chosen colors it is.",
        ),
        "Hall" => (
            "Hall of Gemstone",
            "Mana cost: {1}{G}{G}\nType: World Enchantment\nAt the beginning of each player's upkeep, that player chooses a color. Until end of turn, lands tapped for mana produce mana of the chosen color instead of any other color.",
        ),
        "Akroma" => (
            "Akroma's Blessing",
            "Mana cost: {2}{W}\nType: Instant\nChoose a color. Creatures you control gain protection from the chosen color until end of turn.\nCycling {W}",
        ),
        "Wash" => (
            "Wash Out",
            "Mana cost: {3}{U}\nType: Sorcery\nReturn all permanents of the color of your choice to their owners' hands.",
        ),
        "Mage" => (
            "Meddling Mage",
            "Mana cost: {W}{U}\nType: Creature — Human Wizard\nPower/Toughness: 2/2\nAs Meddling Mage enters, choose a nonland card name.\nSpells with the chosen name can't be cast.",
        ),
        "Conundrum" => (
            "Conundrum Sphinx",
            "Mana cost: {2}{U}{U}\nType: Creature — Sphinx\nPower/Toughness: 4/4\nFlying\nWhenever Conundrum Sphinx attacks, each player chooses a card name. Then each player reveals the top card of their library. If the card a player revealed has the name they chose, that player puts it into their hand. If it doesn't, that player puts it on the bottom of their library.",
        ),
        "Ambassador" => (
            "Sphinx Ambassador",
            "Mana cost: {5}{U}{U}\nType: Creature — Sphinx\nPower/Toughness: 5/5\nFlying\nWhenever Sphinx Ambassador deals combat damage to a player, search that player's library for a card, then that player chooses a card name. If you searched for a creature card that doesn't have that name, you may put it onto the battlefield under your control. Then that player shuffles.",
        ),
        _ => panic!("unknown card {key}"),
    };
    compile(name, text)
}

// [generic][e|a]colors, or L for a colorless land, as in the Java token().
fn token(t: &str) -> CardDefinition {
    if t == "L" {
        return compile("LandProbe", "Type: Land");
    }
    let digits = t.chars().take_while(|c| c.is_ascii_digit()).count();
    let generic: u32 = t[..digits].parse().unwrap_or(0);
    let mut rest = &t[digits..];
    let kind = match rest.chars().next() {
        Some('e') => {
            rest = &rest[1..];
            "Enchantment"
        }
        Some('a') => {
            rest = &rest[1..];
            "Artifact"
        }
        _ => "Creature",
    };
    let mut cost = String::new();
    if generic > 0 || rest.is_empty() {
        cost.push_str(&format!("{{{generic}}}"));
    }
    for c in rest.chars() {
        cost.push_str(&format!("{{{c}}}"));
    }
    let size = (generic + rest.len() as u32).max(1);
    let body = if kind == "Creature" {
        format!("\nPower/Toughness: {size}/{size}")
    } else {
        String::new()
    };
    compile(
        &format!("Card{t}"),
        &format!("Mana cost: {cost}\nType: {kind}{body}"),
    )
}

struct Board {
    g: GameState,
    p: PlayerId,
    source: ObjectId,
    deck: Vec<CardDefinition>,
}

fn board(
    tokens: &mut BTreeMap<String, CardDefinition>,
    spec: &str,
    source_def: &CardDefinition,
    theirs: bool,
    combat: bool,
) -> Board {
    let (mut g, p, q, _) = setup();
    let parts: Vec<Vec<CardDefinition>> = spec
        .split('|')
        .map(|part| {
            part.split(',')
                .filter(|t| !t.is_empty())
                .map(|t| tokens.entry(t.into()).or_insert_with(|| token(t)).clone())
                .collect()
        })
        .collect();
    let owner = if theirs { q } else { p };
    let source = g.create_object_from_definition(source_def, owner, Zone::Battlefield);
    g.remove_summoning_sickness(source);
    for (cards, who, zone) in [
        (&parts[0], p, Zone::Library),
        (&parts[1], p, Zone::Hand),
        (&parts[2], p, Zone::Battlefield),
        (&parts[3], q, Zone::Battlefield),
        (&parts[4], q, Zone::Graveyard),
    ] {
        for card in cards {
            let id = g.create_object_from_definition(card, who, zone);
            if zone == Zone::Battlefield {
                g.remove_summoning_sickness(id);
            }
        }
    }
    if combat {
        g.turn.active_player = q;
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareBlockers);
        let mut c = CombatState::default();
        for &id in &g.battlefield {
            if g.current_controller(id) == Some(q)
                && g.calculated_card_types(id).contains(&CardType::Creature)
            {
                c.attackers.push(AttackerInfo {
                    creature: id,
                    target: AttackTarget::Player(p),
                });
            }
        }
        g.combat = Some(c);
    }
    // Visible cards first, so the library estimate keeps the Java order.
    let mut deck = parts[1].clone();
    if !theirs {
        deck.push(source_def.clone());
    }
    deck.extend(parts[2].iter().cloned());
    deck.extend(parts[0].iter().cloned());
    Board { g, p, source, deck }
}

fn color_name(c: Color) -> &'static str {
    match c {
        Color::White => "white",
        Color::Blue => "blue",
        Color::Black => "black",
        Color::Red => "red",
        Color::Green => "green",
    }
}

// Tapping a Thriving land for its chosen color is a mana prompt, not the
// as-enters ChooseColor: it keeps PlayerControllerAi.chooseColor's hand
// prominence (white here) instead of MostProminentInComputerDeck (red).
#[test]
fn chosen_color_mana_prompt_keeps_hand_prominence() {
    let mut tokens = BTreeMap::new();
    let def = script("Heath");
    let Board {
        mut g,
        p,
        source,
        deck,
    } = board(&mut tokens, "U,U,R,R,R|W|R|B|", &def, false, false);
    g.set_chosen_color(source, Color::Red);
    let mana = ColorsContext::restricted(
        p,
        Some(source),
        1,
        true,
        false,
        vec![Color::White, Color::Red],
    );
    let mut plain = mana.clone();
    plain.description = ironsmith::decisions::context::plain_colors_description(1, true, false);
    let mut memory = Memory::default();
    memory.register_deck(&deck);
    assert_eq!(color_choice::colors(&g, &mana, &memory), None);
    assert_eq!(
        color_choice::colors(&g, &plain, &memory),
        Some(vec![Color::Red])
    );
    let mut ai = ForgeController::new(7);
    ai.set_seat(p, Profile::Default, &deck);
    assert_eq!(ai.decide_colors(&g, &mana), vec![Color::White]);
}

#[test]
fn java_color_and_name_choices() {
    let mut tokens = BTreeMap::new();
    let mut scripts = BTreeMap::new();
    let mut scripts_kw = BTreeMap::new();
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("color_and_name_choice.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        if f[0] == "C" {
            let (card, b, combat) = (f[1], f[2].parse::<usize>().unwrap(), f[3] == "1");
            let def = scripts.entry(card).or_insert_with(|| script(card)).clone();
            let Board { g, p, source, deck } = board(&mut tokens, BOARDS[b], &def, false, combat);
            let mut ai = ForgeController::new(7);
            ai.set_seat(p, Profile::Default, &deck);
            let mut got: Vec<&str> = if card == "Wash" {
                let options = Color::ALL
                    .iter()
                    .enumerate()
                    .map(|(i, c)| SelectableOption::new(i, color_name(*c)))
                    .collect();
                let ctx = SelectOptionsContext::new(p, Some(source), "", options, 1, 1);
                ai.decide_options(&g, &ctx)
                    .into_iter()
                    .map(|i| color_name(Color::ALL[i]))
                    .collect()
            } else {
                let count = if card == "Tablet" { 2 } else { 1 };
                let options: Vec<_> = Color::ALL
                    .into_iter()
                    .filter(|&c| card != "Heath" || c != Color::White)
                    .collect();
                // The as-enters prompt, built as the engine builds it:
                // a color choice that adds no mana.
                let mut ctx = ColorsContext::restricted(
                    p,
                    Some(source),
                    count,
                    count == 1,
                    count > 1,
                    options,
                );
                ctx.description = ironsmith::decisions::context::plain_colors_description(
                    count,
                    count == 1,
                    count > 1,
                );
                ai.decide_colors(&g, &ctx)
                    .into_iter()
                    .map(color_name)
                    .collect()
            };
            let mut want: Vec<&str> = f[4].split(',').collect();
            got.sort();
            want.sort();
            if got != want {
                errors.push(format!("{line} -> {got:?}"));
            }
        } else if f[0] == "K" {
            if let Some(e) = keyword_row(&f, &mut scripts_kw) {
                errors.push(format!("{line} -> {e}"));
            }
        } else {
            assert_eq!(f[0], "N");
            let (profile, card) = (java_profile(f[1]), f[2]);
            let (b, seed) = (f[3].parse::<usize>().unwrap(), f[4].parse::<u64>().unwrap());
            let (name, next) = f[5].split_once('|').unwrap();
            let def = scripts.entry(card).or_insert_with(|| script(card)).clone();
            let theirs = card == "Ambassador";
            let Board { g, p, source, deck } = board(&mut tokens, BOARDS[b], &def, theirs, false);
            let mut ai = ForgeController::new(seed);
            ai.set_seat(p, profile, &deck);
            let mut ctx = TextInputContext::new(p, Some(source), "");
            ctx.require_known_value = true;
            let got = ai.decide_text(&g, &ctx);
            let roll = ai.next_random(100);
            if got != name || roll.to_string() != next {
                errors.push(format!("{line} -> {got}|{roll}"));
            }
        }
        cases += 1;
    }
    assert_eq!(cases, 3104);
    assert!(errors.is_empty(), "{} differences {:#?}", errors.len(), {
        let mut by = BTreeMap::<String, usize>::new();
        for e in &errors {
            let f: Vec<_> = e.split_whitespace().collect();
            *by.entry(format!(
                "{} {}",
                f[0],
                if f[0] == "C" { f[1] } else { f[2] }
            ))
            .or_default() += 1;
        }
        (by, &errors[..errors.len().min(30)])
    });
}

const KEYWORDS: [&str; 5] = [
    "flying, trample, or haste",
    "indestructible or lifelink",
    "flying, vigilance, deathtouch, or lifelink",
    "hexproof or indestructible",
    "double strike, protection from red, or vigilance",
];

// K rows: PlayerControllerAi.chooseKeywordForPump for a targeted 2/2.
fn keyword_row(f: &[&str], spells: &mut BTreeMap<usize, CardDefinition>) -> Option<String> {
    let (profile, set) = (java_profile(f[1]), f[2].parse::<usize>().unwrap());
    let (has, foe, seed) = (f[3], f[4], f[5].parse::<u64>().unwrap());
    let (index, next) = f[6].split_once('|').unwrap();
    let spell = spells
        .entry(set)
        .or_insert_with(|| {
            compile(
                "Keyword Choice",
                &format!(
                    "Mana cost: {{1}}\nType: Instant\nTarget creature gains your choice of {} until end of turn.",
                    KEYWORDS[set]
                ),
            )
        })
        .clone();
    let (mut g, p, q, _) = setup();
    let b = creature("Unit", (2, 2)).mana_cost(mana(2));
    let unit = match has {
        "Flying" => b.flying(),
        "Indestructible" => b.indestructible(),
        "Lifelink" => b.lifelink(),
        _ => b,
    }
    .build();
    let unit = g.create_object_from_definition(&unit, p, Zone::Battlefield);
    for k in foe.chars().filter(|&k| k != '-') {
        let def = if k == 'E' {
            compile("FoeE", "Mana cost: {R}\nType: Enchantment")
        } else {
            let b = creature(&format!("Foe{k}"), (2, 2)).mana_cost(mana(2));
            match k {
                'F' => b.flying(),
                'R' => b.reach(),
                _ => b,
            }
            .build()
        };
        let id = g.create_object_from_definition(&def, q, Zone::Battlefield);
        if k == 'T' {
            g.tap(id);
        }
    }
    let id = g.create_object_from_definition(&spell, p, Zone::Stack);
    let mut entry = ironsmith::game_state::StackEntry::new(id, p);
    entry.targets.push(Target::Object(unit));
    g.stack.push(entry);
    let options = (0..[3, 2, 4, 2, 3][set])
        .map(|i| SelectableOption::new(i, ""))
        .collect();
    let ctx = SelectOptionsContext::new(p, Some(id), "", options, 1, 1);
    let mut ai = ForgeController::new(seed);
    ai.set_seat(p, profile, &[]);
    let got = ai.decide_options(&g, &ctx);
    let roll = ai.next_random(100);
    (got != [index.parse::<usize>().unwrap()] || roll.to_string() != next)
        .then(|| format!("{got:?}|{roll}"))
}
