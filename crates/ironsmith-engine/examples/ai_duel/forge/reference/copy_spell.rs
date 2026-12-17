// SPDX-License-Identifier: GPL-3.0-or-later
// CopyAbilityReference: copies of activated and triggered abilities, copies
// of spells whose value depends on the mana spent (AINoCopy) and casualty
// for Grisly Sigil (AINoCasualtyPayment).
use super::*;
use ironsmith::{ManaCost, game_state::StackEntry};

const COPIERS: [(&str, &str); 4] = [
    (
        "Tawnos, Urza's Apprentice",
        "Mana cost: {U}{R}\nType: Legendary Creature — Human Artificer\nPower/Toughness: 1/3\nHaste\n{U}{R}, {T}: Copy target activated or triggered ability you control from an artifact source. You may choose new targets for the copy. (Mana abilities can't be targeted.)",
    ),
    (
        "Abstruse Archaic",
        "Mana cost: {4}\nType: Creature — Avatar\nPower/Toughness: 3/4\nVigilance\n{1}, {T}: Copy target activated or triggered ability you control from a colorless source. You may choose new targets for the copy. (Mana abilities can't be targeted.)",
    ),
    (
        "Vantress Visions",
        "Mana cost: {1}{U}\nType: Instant\nCopy target activated or triggered ability you control. You may choose new targets for the copy.",
    ),
    (
        "Weaver of Harmony",
        "Mana cost: {1}{G}\nType: Enchantment Creature — Snake Druid\nPower/Toughness: 2/2\nOther enchantment creatures you control get +1/+1.\n{G}, {T}: Copy target activated or triggered ability you control from an enchantment source. You may choose new targets for the copy. (Mana abilities can't be targeted.)",
    ),
];

fn relic(harmful: bool) -> ironsmith::cards::CardDefinition {
    let trigger = if harmful {
        "When Relic enters, each opponent loses 2 life."
    } else {
        "When Relic enters, draw a card."
    };
    compile(
        "Relic",
        &format!("Mana cost: {{3}}\nType: Artifact Enchantment\n{{1}}: Draw a card.\n{trigger}"),
    )
}

fn ability(
    g: &GameState,
    id: ObjectId,
    triggered: bool,
) -> (usize, ironsmith::resolution::ResolutionProgram) {
    g.object(id)
        .unwrap()
        .abilities
        .iter()
        .enumerate()
        .find_map(|(i, a)| match &a.kind {
            AbilityKind::Triggered(t) if triggered => Some((i, t.effects.clone())),
            AbilityKind::Activated(act) if !triggered && !a.is_mana_ability() => {
                Some((i, act.effects.clone()))
            }
            _ => None,
        })
        .unwrap()
}

#[test]
fn java_copy_abilities_and_mana_spent_spells() {
    let copiers = COPIERS.map(|(name, text)| compile(name, text));
    let [mine, theirs] = [false, true].map(relic);
    let reply = compile(
        "Reply",
        "Mana cost: {2}\nType: Instant\nCopy target instant or sorcery spell. You may choose new targets for the copy.",
    );
    let spells = [
        compile(
            "Memory Deluge",
            "Mana cost: {2}{U}{U}\nType: Instant\nLook at the top X cards of your library, where X is the amount of mana spent to cast this spell. Put two of them into your hand and the rest on the bottom of your library in a random order.\nFlashback {5}{U}{U}",
        ),
        compile(
            "Dawnglow Infusion",
            "Mana cost: {X}{G/W}\nType: Sorcery\nYou gain X life if {G} was spent to cast this spell and X life if {W} was spent to cast this spell. (Do both if {G}{W} was spent.)",
        ),
        {
            let mut draw = compile("Spell", "Mana cost: {4}\nType: Instant\nDraw two cards.");
            draw.card.mana_cost = Some(ManaCost::from_generic(4));
            draw
        },
        {
            // Mana spent is checked only in the second clause, so Forge
            // copies it like the plain draw spell.
            let mut draw = compile(
                "Verdant Study",
                "Mana cost: {4}\nType: Instant\nDraw two cards. If {G} was spent to cast this spell, you gain 2 life.",
            );
            draw.card.mana_cost = Some(ManaCost::from_generic(4));
            draw
        },
        compile(
            "Graven Lore",
            "Mana cost: {3}{U}{U}\nType: Snow Instant\nScry X, where X is the amount of {S} spent to cast this spell, then draw three cards. ({S} is mana from a snow source.)",
        ),
    ];
    let sigil = compile(
        "Grisly Sigil",
        "Mana cost: {B}\nType: Sorcery\nCasualty 1\nChoose target creature or planeswalker. If it was dealt noncombat damage this turn, Grisly Sigil deals 3 damage to it and you gain 3 life. Otherwise, Grisly Sigil deals 1 damage to it and you gain 1 life.",
    );
    let unit = creature("Probe", (3, 3)).mana_cost(mana(3)).build();
    let mut failures = Vec::new();
    let mut cases = 0;
    for line in include_str!("copy_spell.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let profile = java_profile(f[1]);
        let n = |i: usize| f[i].parse::<usize>().unwrap();
        let (mut g, p, q, _) = setup();
        let got = match f[0] {
            "A" => {
                let (c, top, seed) = (n(2), n(3), n(4));
                let mut ai = Agent::new([Seat::Forge(profile); 2], seed as u64, false);
                g.turn.turn_number = 6;
                let ours = g.create_object_from_definition(&mine, p, Zone::Battlefield);
                let foe = g.create_object_from_definition(&theirs, q, Zone::Battlefield);
                let (zone, action) = if c == 2 {
                    (Zone::Hand, None)
                } else {
                    (Zone::Battlefield, Some(()))
                };
                let copier = g.create_object_from_definition(&copiers[c], p, zone);
                g.remove_summoning_sickness(copier);
                let entry = match top {
                    0 => {
                        let (index, program) = ability(&g, ours, false);
                        let mut e = StackEntry::ability(ours, p, program);
                        e.ability_index = Some(index);
                        e
                    }
                    1 => StackEntry::ability(ours, p, ability(&g, ours, true).1),
                    _ => StackEntry::ability(foe, q, ability(&g, foe, true).1),
                };
                g.push_to_stack(entry);
                let act = match action {
                    None => cast(copier),
                    Some(()) => LegalAction::ActivateAbility {
                        source: copier,
                        ability_index: ability(&g, copier, false).0,
                    },
                };
                let ctx = PriorityContext::new(&g, p, vec![act.clone(), LegalAction::PassPriority])
                    .unwrap();
                if ai.decide_priority(&g, &ctx) == act {
                    "copy"
                } else {
                    "CantPlayAi"
                }
            }
            "C" => {
                let (s, which, seed) = (n(2), n(3), n(4));
                let mut ai = Agent::new([Seat::Forge(profile); 2], seed as u64, false);
                let caster = if which == 0 { p } else { q };
                g.turn.phase = Phase::NextMain;
                g.turn.turn_number = 8;
                g.turn.active_player = caster;
                for who in [p, q] {
                    for _ in 0..20 {
                        g.create_object_from_definition(&unit, who, Zone::Library);
                    }
                }
                let id = g.create_object_from_definition(&reply, p, Zone::Hand);
                let spell = g.create_object_from_definition(&spells[s], caster, Zone::Stack);
                g.stack.push(StackEntry::new(spell, caster));
                let ctx =
                    PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
                if ai.decide_priority(&g, &ctx) == cast(id) {
                    "copy"
                } else {
                    "CantPlayAi"
                }
            }
            _ => {
                let seed = n(2);
                let mut ai = Agent::new([Seat::Forge(profile); 2], seed as u64, false);
                g.turn.turn_number = 6;
                g.create_object_from_definition(&unit, p, Zone::Battlefield);
                let id = g.create_object_from_definition(&sigil, p, Zone::Hand);
                let menu = SelectOptionsContext::new(
                    p,
                    Some(id),
                    "Choose optional costs for Grisly Sigil",
                    vec![SelectableOption::new(0, "Casualty 1: special")],
                    0,
                    1,
                );
                if ai.decide_options(&g, &menu).is_empty() {
                    "0"
                } else {
                    "1"
                }
            }
        };
        if got != *f.last().unwrap() {
            failures.push(line);
        }
        cases += 1;
    }
    assert_eq!(cases, 4 * (48 + 40 + 4));
    assert!(
        failures.is_empty(),
        "{} mismatches starting with {:?}",
        failures.len(),
        failures.iter().take(8).collect::<Vec<_>>()
    );
}
