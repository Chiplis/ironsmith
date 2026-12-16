// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::{
    ColorSet, ManaCost, ManaSymbol as M,
    costs::PaymentReason,
    mana_payment::{
        ManaPaymentRequest, ManaPaymentResponse, ManaPaymentSourceKind as Kind,
        plan_first_mana_payment,
    },
};

#[test]
fn java_keyword_payment_sources() {
    let tapper = compile(
        "Tapper",
        "Type: Creature\nPower/Toughness: 2/2\n{T}: Add {G}.",
    );
    for row in include_str!("payment.txt").lines() {
        let f: Vec<_> = row.split_whitespace().collect();
        let (mut g, p, q, _) = setup();
        g.turn.active_player = if f[0] == "0" || f[0] == "1" { p } else { q };
        g.turn.phase = if f[0] == "0" || f[0] == "2" {
            Phase::FirstMain
        } else {
            Phase::NextMain
        };
        let generic = f[1].parse().unwrap();
        let cost = ManaCost::from_symbols(vec![M::Generic(generic), M::Blue, M::Green, M::Blue]);
        let id = g.create_object_from_definition(&creature("Spell", (1, 1)).build(), p, Zone::Hand);
        let req = ManaPaymentRequest::new(p, id, PaymentReason::CastSpell, cost);
        let mut field = Vec::new();
        let mut grave = Vec::new();
        for c in f[2].as_bytes().chunks_exact(3) {
            let color = match c[2] {
                b'0' | b'3' => ColorSet::BLUE,
                b'2' => ColorSet::RED,
                _ => ColorSet::GREEN,
            };
            let b = creature("Unit", (i32::from(c[0] - b'0'), i32::from(c[1] - b'0')))
                .mana_cost(mana(3))
                .color_indicator(color);
            let mut unit = if c[2] == b'3' { b.flying() } else { b }.build();
            if c[2] == b'1' {
                unit.card.card_types = vec![CardType::Artifact];
            }
            grave.push(g.create_object_from_definition(&unit, p, Zone::Graveyard));
            if c[2] == b'2' {
                unit.card.card_types.push(CardType::Artifact);
            }
            if c[2] == b'4' {
                unit.abilities.extend(tapper.abilities.clone());
            }
            let cid = g.create_object_from_definition(&unit, p, Zone::Battlefield);
            g.remove_summoning_sickness(cid);
            field.push(cid);
        }
        for (kind, ids, want) in [
            (Kind::Delve, &grave, f[3]),
            (Kind::Convoke, &field, f[4]),
            (Kind::Improvise, &field, f[5]),
        ] {
            let mut choices: Vec<_> = payment::select(&g, &req, kind, &mut Memory::default())
                .into_iter()
                .map(|id| ids.iter().position(|x| *x == id).unwrap())
                .collect();
            if kind != Kind::Delve {
                choices.sort_unstable();
            }
            let expected: Vec<_> = want
                .trim_matches('-')
                .bytes()
                .map(|b| usize::from(b - b'0'))
                .collect();
            assert_eq!(choices, expected, "{row} {kind:?}");
        }
    }
}

#[test]
fn delve_replans_once_before_confirming() {
    let (mut g, p, _, mut ai) = setup();
    let spell = compile(
        "Probe",
        "Mana cost: {2}{U}\nType: Sorcery\nDelve\nDraw two cards.",
    );
    let id = g.create_object_from_definition(&spell, p, Zone::Hand);
    let mut req = ManaPaymentRequest::new(
        p,
        id,
        PaymentReason::CastSpell,
        spell.card.mana_cost.clone().unwrap(),
    );
    let valuable =
        g.create_object_from_definition(&creature("Large", (8, 8)).build(), p, Zone::Graveyard);
    let weak =
        g.create_object_from_definition(&creature("Small", (1, 1)).build(), p, Zone::Graveyard);
    let land = g.create_object_from_definition(
        &crate::finishers::tests::land("Forest", ironsmith::Subtype::Forest),
        p,
        Zone::Graveyard,
    );
    g.players[p.index()].mana_pool.add(M::Blue, 3);
    for attempt in 0..=1 {
        let plan = plan_first_mana_payment(&g, &req).unwrap();
        let c = ManaPaymentContext::new(p, id, "Probe", req.clone(), plan);
        match ai.decide_mana_payment(&g, &c) {
            ManaPaymentResponse::Replan { preferences } if attempt == 0 => {
                req.preferences = preferences
            }
            ManaPaymentResponse::Confirm { .. } => {
                let selected: Vec<_> = c
                    .plan
                    .allocations
                    .iter()
                    .filter_map(|x| match x.payment {
                        ironsmith::mana_payment::PlannedPipPayment::Delve(id) => Some(id),
                        _ => None,
                    })
                    .collect();
                assert!(
                    selected.contains(&weak)
                        && selected.contains(&land)
                        && !selected.contains(&valuable)
                );
                return;
            }
            other => panic!("{other:?}"),
        }
    }
    unreachable!()
}

#[test]
fn preserve_mana_creatures_when_lands_can_cover_cost() {
    let dork = compile(
        "Tapper",
        "Mana cost: {1}\nType: Creature\nPower/Toughness: 1/1\n{T}: Add {G}.",
    );
    let land = compile("Forest", "Type: Basic Land — Forest");
    let spell = compile("Probe", "Mana cost: {2}\nType: Sorcery\nDraw a card.");
    for n in [1, 2] {
        let (mut g, p, _, mut ai) = setup();
        let id = g.create_object_from_definition(&spell, p, Zone::Hand);
        let creature = g.create_object_from_definition(&dork, p, Zone::Battlefield);
        g.remove_summoning_sickness(creature);
        for _ in 0..n {
            g.create_object_from_definition(&land, p, Zone::Battlefield);
        }
        let mut req = ManaPaymentRequest::new(
            p,
            id,
            PaymentReason::CastSpell,
            spell.card.mana_cost.clone().unwrap(),
        );
        let mut paid = false;
        for _ in 0..2 {
            let plan = plan_first_mana_payment(&g, &req).unwrap();
            let c = ManaPaymentContext::new(p, id, "Probe", req.clone(), plan);
            match ai.decide_mana_payment(&g, &c) {
                ManaPaymentResponse::Confirm { .. } => {
                    assert_eq!(
                        c.plan
                            .mana_ability_steps
                            .iter()
                            .any(|s| s.source == creature),
                        n == 1
                    );
                    paid = true;
                    break;
                }
                ManaPaymentResponse::Replan { preferences } => req.preferences = preferences,
                _ => panic!("declined a payable spell"),
            }
        }
        assert!(paid);
    }
}
