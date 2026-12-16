// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::{
    Subtype,
    costs::PaymentReason,
    mana_payment::{ManaPaymentRequest, ManaPaymentResponse, plan_first_mana_payment},
};
#[test]
fn java_reserve_one_shot_mana() {
    let source = compile(
        "Petal",
        "Mana cost: {0}\nType: Artifact\n{T}, Sacrifice Petal: Add three mana of any one color.",
    );
    let forest = land("Forest", Subtype::Forest);
    let units = (1..=6)
        .map(|n| {
            creature(&format!("Threat{n}"), (n, n))
                .mana_cost(mana(n as _))
                .build()
        })
        .collect::<Vec<_>>();
    let mut errors = vec![];
    let mut count = 0;
    let mut memory = Memory::new(7);
    let mut prev = None;
    for line in include_str!("lotus.txt").lines() {
        count += 1;
        let f: Vec<_> = line
            .split_whitespace()
            .map(|n| n.parse::<usize>().unwrap())
            .collect();
        if prev != Some((f[0], f[1])) {
            let mut deck = vec![source.clone()];
            deck.extend((0..f[0]).map(|i| units[i % 3].clone()));
            deck.extend((0..f[1]).map(|i| units[4 + i % 2].clone()));
            memory.register_deck(&deck);
            prev = Some((f[0], f[1]));
        }
        let (mut g, p, _, _) = setup();
        let id = g.create_object_from_definition(&source, p, Zone::Battlefield);
        for i in 0..f[2] {
            let obj = g.create_object_from_definition(&forest, p, Zone::Battlefield);
            if i < f[3] {
                g.tap(obj);
            }
        }
        let spell = g.create_object_from_definition(&units[f[4] - 1], p, Zone::Hand);
        let req = ManaPaymentRequest::new(p, spell, PaymentReason::CastSpell, mana(f[4] as _));
        let willing = lotus::spend(&g, &req, f[4] as u32, &memory);
        if willing != (f[5] == 1) {
            errors.push(format!("{line} got {willing}"));
        }
        if f[2] == 0 && f[4] <= 3 && f[0] == 0 && f[1] == 0 {
            let plan = plan_first_mana_payment(&g, &req).unwrap();
            assert!(plan.mana_ability_steps.iter().any(|s| s.source == id));
            let c = ManaPaymentContext::new(p, spell, "", req, plan);
            let mut ai = ForgeController::new(7);
            assert_eq!(
                matches!(
                    ai.decide_mana_payment(&g, &c),
                    ManaPaymentResponse::Confirm { .. }
                ),
                willing
            );
            assert_eq!(
                ordering::payment_decision(&g, p, spell, &c.request.cost, &mut memory).1,
                !willing
            );
        }
    }
    assert_eq!(count, 2700);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(16)]
    );
}
