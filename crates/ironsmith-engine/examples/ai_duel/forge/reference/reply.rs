// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::{ManaCost, game_state::StackEntry};

#[test]
fn java_stack_priority() {
    let mut spells = ["Draw two cards.", "You gain 2 life."]
        .map(|text| compile("Spell", &format!("Mana cost: {{2}}\nType: Instant\n{text}")));
    let copy = compile(
        "Reply",
        "Mana cost: {2}\nType: Instant\nCopy target instant or sorcery spell. You may choose new targets for the copy.",
    );
    let ping = compile(
        "Source",
        "Mana cost: {3}\nType: Creature\nPower/Toughness: 1/1\n{T}: This creature deals 1 damage to any target.",
    );
    let (mut base, p, q, _) = setup();
    let forest = land("Forest", ironsmith::Subtype::Forest);
    for _ in 0..2 {
        base.create_object_from_definition(&forest, p, Zone::Battlefield);
    }
    for who in [p, q] {
        for _ in 0..20 {
            base.create_object_from_definition(&forest, who, Zone::Library);
        }
    }
    base.turn.turn_number = 8;
    base.turn.phase = Phase::NextMain;
    let mut errors = [[0; 2]; 8];
    let mut count = 0;
    for line in include_str!("reply.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let mut m = Memory::new(7);
        m.profile = java_profile(f[0]);
        let mut g = base.clone();
        let caster = if f[1] == "0" { p } else { q };
        g.turn.active_player = caster;
        g.players[q.index()].life = f[5].parse().unwrap();
        let mut actions = Vec::new();
        if f[3] == "1" {
            actions.push(cast(g.create_object_from_definition(&copy, p, Zone::Hand)));
        }
        if f[4] == "1" {
            let source = g.create_object_from_definition(&ping, p, Zone::Battlefield);
            g.remove_summoning_sickness(source);
            actions.push(LegalAction::ActivateAbility {
                source,
                ability_index: 0,
            });
        }
        actions.push(LegalAction::PassPriority);
        let spell = &mut spells[f[6].parse::<usize>().unwrap()];
        spell.card.mana_cost = Some(ManaCost::from_generic(f[2].parse().unwrap()));
        let id = g.create_object_from_definition(spell, caster, Zone::Stack);
        g.stack.push(StackEntry::new(id, caster));
        let ctx = PriorityContext::new(&g, p, actions).unwrap();
        let choice = match priority(&g, &ctx, || 0, &mut m, &[]).unwrap() {
            LegalAction::ActivateAbility { .. } => "DealDamage",
            LegalAction::CastSpell { .. } => "CopySpellAbility",
            LegalAction::PassPriority => "pass",
            _ => unreachable!(),
        };
        let roll = m.roll(100);
        let k =
            4 * usize::from(p != caster) + 2 * usize::from(f[3] == "1") + usize::from(f[4] == "1");
        for (i, bad) in [choice != f[7], roll != f[8].parse::<u64>().unwrap()]
            .into_iter()
            .enumerate()
        {
            if bad {
                if errors[k][i] < 3 {
                    eprintln!("{line} {choice} {roll}");
                }
                errors[k][i] += 1;
            }
        }
        count += 1;
    }
    assert_eq!(count, 1024);
    assert_eq!(errors, [[0; 2]; 8]);
}
