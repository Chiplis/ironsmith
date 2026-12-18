// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::game_state::StackEntry;

fn definition(kind: char) -> ironsmith::cards::CardDefinition {
    let (name, text) = match kind {
        'a' => (
            "Hard",
            "Mana cost: {U}{U}\nType: Instant\nCounter target spell.",
        ),
        'b' => (
            "Leak",
            "Mana cost: {1}{U}\nType: Instant\nCounter target spell unless its controller pays {3}.",
        ),
        'c' => (
            "Daze",
            "Mana cost: {1}{U}\nType: Instant\nYou may return an Island you control to its owner's hand rather than pay this spell's mana cost.\nCounter target spell unless its controller pays {1}.",
        ),
        'd' => (
            "Negate",
            "Mana cost: {1}{U}\nType: Instant\nCounter target noncreature spell.",
        ),
        'g' => (
            "Disallow",
            "Mana cost: {1}{U}{U}\nType: Instant\nCounter target spell, activated ability, or triggered ability.",
        ),
        'e' => (
            "Warden",
            "Mana cost: {1}{U}\nType: Creature — Human Wizard\nPower/Toughness: 1/1\n{U}, {T}: Counter target spell.",
        ),
        'f' => (
            "Brooch",
            "Mana cost: {4}\nType: Artifact\n{2}, {T}, Discard your hand: Counter target noncreature spell.",
        ),
        's' => (
            "Snake",
            "Mana cost: {3}{U}\nType: Creature — Snake\nPower/Toughness: 2/2\nFlash\nWhen this creature enters, counter target spell.",
        ),
        'h' => (
            "Stifle",
            "Mana cost: {U}\nType: Instant\nCounter target activated or triggered ability.",
        ),
        't' => (
            "Binder",
            "Mana cost: {2}{U}\nType: Creature — Merfolk Wizard\nPower/Toughness: 3/2\nFlash\nWhen this creature enters, counter target activated or triggered ability.",
        ),
        _ => unreachable!(),
    };
    compile(name, text)
}

#[test]
fn java_counter_spell_choice() {
    let spells = [
        compile(
            "Spell",
            "Mana cost: {4}\nType: Creature — Beast\nPower/Toughness: 4/4",
        ),
        compile("Spell", "Mana cost: {4}\nType: Sorcery\nDraw two cards."),
    ];
    // Kind 2: the {4}, {T} draw ability of an opposing Seer.
    let seer = compile(
        "Seer",
        "Mana cost: {2}{U}\nType: Creature — Human Wizard\nPower/Toughness: 1/1\n{4}, {T}: Draw a card.",
    );
    let cards: std::collections::HashMap<char, ironsmith::cards::CardDefinition> =
        "abcdgefsht".chars().map(|k| (k, definition(k))).collect();
    let island = land("Island", ironsmith::Subtype::Island);
    let plains = land("Plains", ironsmith::Subtype::Plains);
    let (mut base, p, q, _) = setup();
    for who in [p, q] {
        for _ in 0..20 {
            base.create_object_from_definition(&plains, who, Zone::Library);
        }
    }
    for _ in 0..4 {
        base.create_object_from_definition(&island, p, Zone::Battlefield);
    }
    base.turn.turn_number = 8;
    base.turn.active_player = q;
    base.turn.phase = Phase::NextMain;
    let letters = |s: &str| if s == "-" { String::new() } else { s.into() };
    let mut errors = 0;
    let mut count = 0;
    for line in include_str!("counter_choice_pick.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let mut m = Memory::new(7);
        m.profile = java_profile(f[0]);
        let mut g = base.clone();
        for k in letters(f[2]).chars() {
            let id = g.create_object_from_definition(&cards[&k], p, Zone::Battlefield);
            g.remove_summoning_sickness(id);
        }
        for _ in 0..f[5].parse().unwrap() {
            g.create_object_from_definition(&island, q, Zone::Battlefield);
        }
        for k in letters(f[1]).chars() {
            g.create_object_from_definition(&cards[&k], p, Zone::Hand);
        }
        for _ in 0..f[4].parse().unwrap() {
            g.create_object_from_definition(&plains, p, Zone::Hand);
        }
        for k in letters(f[3]).chars() {
            g.create_object_from_definition(&cards[&k], p, Zone::Graveyard);
        }
        let entry = match f[6].parse::<usize>().unwrap() {
            2 => {
                let id = g.create_object_from_definition(&seer, q, Zone::Battlefield);
                g.remove_summoning_sickness(id);
                let program = g
                    .object(id)
                    .unwrap()
                    .abilities
                    .iter()
                    .find_map(|a| match &a.kind {
                        AbilityKind::Activated(t) if !a.is_mana_ability() => Some(t.effects.clone()),
                        _ => None,
                    })
                    .unwrap();
                StackEntry::ability(id, q, program)
            }
            kind => {
                let id = g.create_object_from_definition(&spells[kind], q, Zone::Stack);
                StackEntry::new(id, q)
            }
        };
        g.stack.push(entry);
        let actions = ironsmith::decision::compute_legal_actions(&g, p).unwrap();
        let ctx = PriorityContext::new(&g, p, actions).unwrap();
        let choice = match priority(&g, &ctx, || 0, &mut m, &[]).unwrap() {
            LegalAction::ActivateAbility { source, .. } => {
                g.object(source).unwrap().name.to_string()
            }
            LegalAction::CastSpell {
                spell_id,
                casting_method,
                ..
            } => {
                let name = g.object(spell_id).unwrap().name.to_string();
                if matches!(casting_method, ironsmith::CastingMethod::Alternative(_)) {
                    format!("{name}+alt")
                } else {
                    name
                }
            }
            LegalAction::PassPriority => "pass".into(),
            other => format!("{other:?}"),
        };
        if choice != f[7] {
            if errors < 20 {
                eprintln!("{line} -> {choice}");
            }
            errors += 1;
        }
        count += 1;
    }
    assert_eq!(count, 872);
    assert_eq!(errors, 0);
}
