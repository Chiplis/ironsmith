// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::{
    ManaCost,
    effects::{AuraSwapEffect, EffectContext, EffectExecutor},
    object::AttachmentTarget,
};

#[test]
fn java_aura_swap() {
    let mut cloth = compile(
        "Cloth",
        "Mana cost: {1}\nType: Enchantment — Aura\nEnchant creature\nAura swap {1}",
    );
    let mut a = compile(
        "A",
        "Mana cost: {1}\nType: Enchantment — Aura\nEnchant creature",
    );
    let mut b = compile(
        "B",
        "Mana cost: {1}\nType: Enchantment — Aura\nEnchant creature you control",
    );
    let mut plain_b = compile(
        "B",
        "Mana cost: {1}\nType: Enchantment — Aura\nEnchant creature",
    );
    let body = creature("Wearer", (3, 3)).build();
    let mut count = 0;
    let mut errors = 0;
    for line in include_str!("weave.txt").lines() {
        let f: Vec<u32> = line
            .split_whitespace()
            .map(|v| v.parse().unwrap())
            .collect();
        let (mut g, p, q, _) = setup();
        cloth.card.mana_cost = Some(ManaCost::from_generic(f[0]));
        let source = g.create_object_from_definition(&cloth, p, Zone::Battlefield);
        if f[1] & 2 != 0 {
            g.object_mut(source).unwrap().owner = q;
        }
        let wearer = g.create_object_from_definition(
            &body,
            if f[1] & 1 == 0 { p } else { q },
            Zone::Battlefield,
        );
        assert!(g.attach_object_to_target(source, AttachmentTarget::Object(wearer)));
        let mut options = Vec::new();
        let second = if f[4] == 0 { &mut plain_b } else { &mut b };
        for (def, n) in [(&mut a, f[2]), (second, f[3])] {
            if n == 0 {
                continue;
            }
            def.card.mana_cost = Some(ManaCost::from_generic(n));
            let id = g.create_object_from_definition(def, p, Zone::Hand);
            if n == f[3] && def.card.name == "B" && f[4] == 1 && f[1] & 1 != 0 {
                continue;
            }
            options.push(SelectableObject::new(id, "Aura"));
        }
        let ability_index = g
            .object(source)
            .unwrap()
            .abilities
            .iter()
            .position(|a| matches!(a.kind, AbilityKind::Activated(_)))
            .unwrap();
        let action = LegalAction::ActivateAbility {
            source,
            ability_index,
        };
        let c =
            PriorityContext::new(&g, p, vec![action.clone(), LegalAction::PassPriority]).unwrap();
        let mut m = Memory::new(7);
        let will = priority(&g, &c, || 0, &mut m, &[]) == Some(action);
        let mut choice = 0;
        if will {
            let prompt = SelectObjectsContext::new(p, Some(source), "", options, 0, Some(1));
            let ids = choices::objects(&g, &prompt, &mut m).unwrap();
            if let Some(&id) = ids.first() {
                choice = if g.object(id).unwrap().name == "A" {
                    1
                } else {
                    2
                };
            }
        }
        let result = [u32::from(will), choice, m.roll(100) as u32];
        if result != f[5..] {
            if errors < 4 {
                eprintln!("{line} {result:?}");
            }
            errors += 1;
        }
        count += 1;
    }
    assert_eq!(count, 1440);
    assert_eq!(errors, 0);
}

#[test]
fn first_legal_aura_resolves() {
    let (mut g, p, q, _) = setup();
    let cloth = compile(
        "Cloth",
        "Mana cost: {1}\nType: Enchantment — Aura\nEnchant creature\n{1}: Exchange this Aura with an Aura card in your hand.",
    );
    let source = g.create_object_from_definition(&cloth, p, Zone::Battlefield);
    let host =
        g.create_object_from_definition(&creature("Wearer", (3, 3)).build(), q, Zone::Battlefield);
    let target = AttachmentTarget::Object(host);
    assert!(g.attach_object_to_target(source, target));
    for (name, cost, kind) in [
        ("Restricted", 3, "creature you control"),
        ("First", 2, "creature"),
        ("Last", 4, "creature"),
    ] {
        let def = compile(
            name,
            &format!("Mana cost: {{{cost}}}\nType: Enchantment — Aura\nEnchant {kind}"),
        );
        g.create_object_from_definition(&def, p, Zone::Hand);
    }
    let mut dm = ForgeController::new(7);
    dm.set_seat(p, Profile::Default, &[]);
    let mut ctx = EffectContext::new(source, p, &mut dm);
    AuraSwapEffect::exchange_source_with_hand_aura()
        .execute(&mut g, &mut ctx)
        .unwrap();
    assert!(g.battlefield.iter().any(|&x| {
        g.object(x)
            .is_some_and(|o| o.name == "First" && o.attached_to == Some(target))
    }));
    assert!(
        g.players[p.index()]
            .hand
            .iter()
            .any(|&id| g.object(id).unwrap().name == "Cloth")
    );
}
