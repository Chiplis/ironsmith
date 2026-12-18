// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;

fn definition(kind: char) -> ironsmith::cards::CardDefinition {
    let (name, text) = match kind {
        'F' => (
            "Frantic",
            "Mana cost: {2}{U}\nType: Sorcery\nDraw two cards, then discard two cards. Untap up to three lands.",
        ),
        'S' => (
            "Snap",
            "Mana cost: {1}{U}\nType: Instant\nReturn target creature to its owner's hand. Untap up to two lands.",
        ),
        'C' => (
            "Cloud",
            "Mana cost: {1}{U}\nType: Creature — Faerie\nPower/Toughness: 1/1\nFlying\nWhen this creature enters, untap up to two lands.",
        ),
        'B' => (
            "Emissary",
            "Mana cost: {R/G}{R/G}\nType: Creature — Human Shaman\nPower/Toughness: 2/2\nWhen this creature enters, add {R}{G}.",
        ),
        'U' => (
            "Priest",
            "Mana cost: {2}{R}\nType: Creature — Human Cleric\nPower/Toughness: 2/1\nWhen this creature enters, add {R}{R}{R}.",
        ),
        'H' => (
            "Herbalists",
            "Mana cost: {1}{G}\nType: Creature — Human Druid\nPower/Toughness: 2/2\nRevolt — When this creature enters, if a permanent you controlled left the battlefield this turn, add {G}{G}.",
        ),
        'T' => (
            "Treachery",
            "Mana cost: {3}{U}{U}\nType: Enchantment — Aura\nEnchant creature\nWhen this Aura enters, untap up to five lands.\nYou control enchanted creature.",
        ),
        'M' => (
            "Mox",
            "Mana cost: {0}\nType: Artifact\nIf this artifact would enter, you may discard a land card instead. If you do, put this artifact onto the battlefield. If you don't, put it into its owner's graveyard.\n{T}: Add one mana of any color.",
        ),
        'E' => (
            "Scorch",
            "Mana cost: {X}{R}\nType: Sorcery\nAs an additional cost to cast this spell, discard X land cards.\nDestroy X target lands.",
        ),
        'W' => (
            "Wurm",
            "Mana cost: {2}{G}\nType: Creature — Wurm\nPower/Toughness: 4/4\nWhen this creature enters, sacrifice it unless you discard a land card.",
        ),
        'd' => (
            "Divination",
            "Mana cost: {1}{U}\nType: Sorcery\nDraw two cards.",
        ),
        't' => (
            "Bear3",
            "Mana cost: {3}\nType: Creature — Beast\nPower/Toughness: 3/3",
        ),
        'o' => (
            "Elf",
            "Mana cost: {1}\nType: Creature — Elf\nPower/Toughness: 1/1",
        ),
        'z' => ("Trinket", "Mana cost: {0}\nType: Artifact"),
        _ => unreachable!(),
    };
    compile(name, text)
}

#[test]
fn java_free_spell_and_land_order() {
    use ironsmith::Subtype;
    let cards: std::collections::HashMap<char, ironsmith::cards::CardDefinition> = "FSCBUHTMEWdtoz"
        .chars()
        .map(|k| (k, definition(k)))
        .collect();
    let ours = [
        land("Island", Subtype::Island),
        land("Mountain", Subtype::Mountain),
        land("Forest", Subtype::Forest),
        land("Island", Subtype::Island),
        land("Swamp", Subtype::Swamp),
    ];
    let forest = land("Forest", Subtype::Forest);
    let plains = land("Plains", Subtype::Plains);
    let threat = compile(
        "Threat2",
        "Mana cost: {2}\nType: Creature — Beast\nPower/Toughness: 2/2",
    );
    let (mut base, p, q, _) = setup();
    for who in [p, q] {
        for _ in 0..20 {
            base.create_object_from_definition(&plains, who, Zone::Library);
        }
    }
    for _ in 0..3 {
        base.create_object_from_definition(&plains, q, Zone::Battlefield);
    }
    let id = base.create_object_from_definition(&threat, q, Zone::Battlefield);
    base.remove_summoning_sickness(id);
    base.turn.turn_number = 5;
    base.turn.active_player = p;
    let mut errors = 0;
    let mut count = 0;
    for line in include_str!("free_spell.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let mut m = Memory::new(0);
        m.profile = java_profile(f[0]);
        let mut g = base.clone();
        g.turn.phase = if f[2] == "1" {
            Phase::FirstMain
        } else {
            Phase::NextMain
        };
        for i in 0..f[4].parse().unwrap() {
            g.create_object_from_definition(&ours[i % ours.len()], p, Zone::Battlefield);
        }
        for k in f[3].chars() {
            let card = if k == 'L' { &forest } else { &cards[&k] };
            g.create_object_from_definition(card, p, Zone::Hand);
        }
        let actions = ironsmith::decision::compute_legal_actions(&g, p).unwrap();
        let ctx = PriorityContext::new(&g, p, actions).unwrap();
        let choice = match priority(&g, &ctx, || 0, &mut m, &[]).unwrap() {
            LegalAction::CastSpell { spell_id: id, .. }
            | LegalAction::PlayLand { land_id: id }
            | LegalAction::ActivateAbility { source: id, .. } => {
                g.object(id).unwrap().name.to_string()
            }
            LegalAction::PassPriority => "pass".into(),
            other => format!("{other:?}"),
        };
        if choice != f[5] {
            if errors < 30 {
                eprintln!("{line} -> {choice}");
            }
            errors += 1;
        }
        count += 1;
    }
    assert_eq!(count, 432);
    assert_eq!(errors, 0);
}

#[test]
fn free_spell_recognizers() {
    for k in "FSCBUHT".chars() {
        let o = cards::face(&definition(k));
        assert!(free_spell::free_spell(&o), "{k}");
        assert!(!free_spell::play_before_land(&o), "{k}");
    }
    for k in "MEW".chars() {
        let o = cards::face(&definition(k));
        assert!(free_spell::play_before_land(&o), "{k}");
        assert!(!free_spell::free_spell(&o), "{k}");
    }
    for k in "dtoz".chars() {
        let o = cards::face(&definition(k));
        assert!(
            !free_spell::free_spell(&o) && !free_spell::play_before_land(&o),
            "{k}"
        );
    }
}
