//! CR 601.2f–h: quote a total, plan the payment and commit actual taps.
//! A supplemental price on the card keeps each payment probe to one or two pips.
use super::*;
use ManaSymbol::{Black, Blue, Colorless, Generic, Green, Red, White};
use ironsmith::{
    AbilityKind, AlternativeCastingMethod, AttackTarget, AttackerInfo, CastingMethod, CombatState,
    LegalAction, ManaCost, ManaSymbol, Step,
    costs::PaymentReason,
    decision::{SelectFirstDecisionMaker, spell_mana_cost_for_cast},
    mana_payment::{
        ManaPaymentExecution, ManaPaymentFailure, ManaPaymentRequest, execute_mana_payment_plan,
        plan_first_mana_payment,
    },
};

fn pay(g: &mut GameState, r: &ManaPaymentRequest) {
    let plan = plan_first_mana_payment(g, r).expect("payment should be possible");
    assert_eq!(
        execute_mana_payment_plan(g, r, &plan, &mut SelectFirstDecisionMaker).unwrap(),
        ManaPaymentExecution::Paid
    );
}
fn denied(g: &GameState, r: &ManaPaymentRequest) {
    assert!(
        matches!(
            plan_first_mana_payment(g, r),
            Err(ManaPaymentFailure::NoLegalPlan)
        ),
        "unexpected payment plan: {:?}",
        plan_first_mana_payment(g, r)
    );
}

fn helper(g: &mut GameState, artifact: bool, mana: bool) -> ObjectId {
    let mut d = CardDefinitionBuilder::new(CardId::new(), "Red and blue helper")
        .card_types(vec![if artifact {
            CardType::Artifact
        } else {
            CardType::Creature
        }])
        .mana_cost(ManaCost::from_symbols(vec![Red, Blue]))
        .power_toughness(PowerToughness::fixed(2, 2));
    if mana {
        d = d.taps_for(Colorless);
    }
    let id = g.create_object_from_definition(&d.build(), A, Zone::Battlefield);
    if mana {
        g.remove_summoning_sickness(id);
    } else {
        g.set_summoning_sick(id);
    }
    id
}

fn waterbend(c: &Case) {
    let mut g = game();
    let activation = c.def.abilities.iter().find_map(|a| match &a.kind {
        AbilityKind::Activated(a) => a
            .mana_cost
            .mana_cost()
            .filter(|cost| cost.has_waterbend_obligation()),
        _ => None,
    });
    let ward = c.def.abilities.iter().find_map(|a| match &a.kind {
        AbilityKind::Static(s) => s
            .ward_cost()?
            .mana_cost()
            .filter(|m| m.has_waterbend_obligation()),
        _ => None,
    });
    let common;
    let (zone, reason, cost) = if c.scenario.starts_with("shared:") {
        let lesson = c.name == "Waterbending Lesson";
        common = ManaCost::from_generic(if lesson { 2 } else { 3 }).with_waterbend();
        (
            Zone::Stack,
            if lesson {
                PaymentReason::Effect
            } else {
                PaymentReason::CastSpell
            },
            &common,
        )
    } else if let Some(cost) = ward {
        (Zone::Battlefield, PaymentReason::Effect, cost)
    } else if let Some(cost) = activation {
        (Zone::Battlefield, PaymentReason::ActivateAbility, cost)
    } else {
        let m = std::iter::once(&c.def.additional_cost)
            .chain(c.def.optional_costs.iter().map(|o| &o.cost))
            .filter_map(|x| x.mana_cost())
            .find(|m| m.has_waterbend_obligation())
            .expect("compiled waterbend component");
        (Zone::Stack, PaymentReason::CastSpell, m)
    };
    let source = g.create_object_from_definition(&c.def, if ward.is_some() { B } else { A }, zone);
    // Do not allow the source to pay for itself in the shortfall control.
    if zone == Zone::Battlefield {
        g.tap(source);
    }
    let n = cost.native_waterbend_capacity(3);
    assert!(n >= 2);
    let limit = c.scenario.ends_with("waterbend_limit");
    let mana = c.scenario.ends_with("waterbend_mana");
    let price = if limit {
        cost.add_generic(1)
    } else {
        cost.clone()
    };
    let r = ManaPaymentRequest::new(A, source, reason, price).with_x(3);
    let a = helper(&mut g, false, mana);
    let b = helper(&mut g, true, false);
    // Leave a deficit of one even if the two helpers pay as much as possible.
    if limit {
        for i in 2..=n {
            helper(&mut g, i % 2 == 0, false);
        }
        denied(&g, &r);
        g.player_mut(A).unwrap().mana_pool.add(Colorless, 1);
    } else {
        g.player_mut(A).unwrap().mana_pool.add(Colorless, n - 2);
        g.tap(b);
        denied(&g, &r);
        g.untap(b);
    }
    pay(&mut g, &r);
    if limit {
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        assert_eq!(
            g.battlefield
                .iter()
                .filter(|&&id| id != source && g.is_tapped(id))
                .count(),
            n as usize
        );
    } else {
        assert!(g.is_tapped(a) && g.is_tapped(b));
    }
}

fn outlast(c: &Case) {
    let mut g = game();
    let source = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    for color in [Black, Green, White, Red, Blue] {
        g.player_mut(A).unwrap().mana_pool.add(color, 5);
    }
    let offered = |g: &GameState| {
        ironsmith::compute_legal_actions(g, A)
            .unwrap()
            .iter()
            .any(|a| matches!(a,LegalAction::ActivateAbility{source:id,..} if *id==source))
    };
    g.set_summoning_sick(source);
    assert!(!offered(&g));
    g.remove_summoning_sickness(source);
    assert!(offered(&g));
    g.tap(source);
    assert!(!offered(&g));
}

fn cast(c: &Case, price: ManaCost) {
    let mut g = game();
    let mut d = c.def.clone();
    let method = CastingMethod::Alternative(d.alternative_casts.len());
    d.alternative_casts
        .push(AlternativeCastingMethod::alternative_cost(
            "Fixture",
            Some(price.clone()),
            vec![],
        ));
    let source = g.create_object_from_definition(&d, A, Zone::Stack);
    let obj = g.object(source).unwrap();
    let printed = obj.mana_cost_owned().unwrap();
    let artifact = ironsmith::decision::spell_has_improvise(&g, obj);
    assert_eq!(artifact, c.comment.to_lowercase().contains("improvise"));
    let alt = spell_mana_cost_for_cast(&g, A, obj, &method, Zone::Hand).unwrap();
    assert_eq!(alt, price);
    let k = c.scenario.as_str();
    let mut request = ManaPaymentRequest::new(A, source, PaymentReason::CastSpell, alt);
    if matches!(k, "tax" | "value" | "x") {
        // Fund the printed price but no additional generic mana. A tap must
        // pay the cost increase, or the last unit of the chosen X.
        for pip in printed.pips() {
            match pip[0] {
                Generic(n) => g.player_mut(A).unwrap().mana_pool.add(Colorless, n.into()),
                ManaSymbol::X => (),
                x => g.player_mut(A).unwrap().mana_pool.add(x, 1),
            }
        }
        if k == "x" {
            request.cost = printed.clone();
            request.x_value = 1;
        } else {
            static TAX: std::sync::OnceLock<CardDefinition> = std::sync::OnceLock::new();
            let tax = TAX.get_or_init(|| {
                ironsmith_compiler_runtime::compile_to_runtime_definition(
                    "Sphere of Resistance",
                    "Mana cost: {2}\nType: Artifact\nSpells cost {1} more to cast.",
                    false,
                )
                .unwrap()
            });
            g.create_object_from_definition(tax, B, Zone::Battlefield);
            request.cost = ironsmith::decision::calculate_effective_mana_cost(
                &g,
                A,
                g.object(source).unwrap(),
                &printed,
            );
            assert_eq!(
                request.cost.generic_mana_total(),
                printed.generic_mana_total() + 1
            );
        }
    }
    denied(&g, &request);
    let id = helper(&mut g, artifact, k == "mana");
    if k == "mana" || k == "colors" {
        let mut double = request.clone();
        double.cost = double.cost.add_generic(1);
        denied(&g, &double);
    }
    if k == "combat" {
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        g.remove_summoning_sickness(id);
        let mut combat = CombatState::default();
        combat.attackers.push(AttackerInfo {
            creature: id,
            target: AttackTarget::Player(B),
        });
        g.combat = Some(combat);
    }
    if k == "casting_only" {
        let mut resolution = request.clone();
        resolution.reason = PaymentReason::Effect;
        denied(&g, &resolution);
    }
    if k == "colors" || k == "generic_only" {
        for pip in [White, Blue, Black, Red, Green, Colorless] {
            if artifact || !matches!(pip, Blue | Red) {
                let mut specific = request.clone();
                specific.cost = ManaCost::from_symbols(vec![pip]);
                denied(&g, &specific);
            }
        }
    }
    pay(&mut g, &request);
    assert!(g.is_tapped(id));
    if k == "combat" {
        assert!(
            g.combat
                .as_ref()
                .unwrap()
                .attackers
                .iter()
                .any(|a| a.creature == id && a.target == AttackTarget::Player(B))
        );
    }
    assert_eq!(
        g.object(source).unwrap().mana_cost_owned().unwrap(),
        printed
    );
    if matches!(k, "tax" | "value") {
        assert_eq!(
            ironsmith::UnifiedObjectSnapshot::from_object_id(&g, source)
                .unwrap()
                .mana_value(),
            printed.mana_value()
        );
    }
    if k == "fresh" {
        assert!(g.is_summoning_sick(id));
    }
}

pub(super) fn run(c: &Case) {
    match c.scenario.strip_prefix("shared:").unwrap_or(&c.scenario) {
        "waterbend" | "waterbend_limit" | "waterbend_mana" | "waterbend_fresh" => waterbend(c),
        "outlast" => outlast(c),
        "colors" => {
            for m in [Generic(1), Red, Blue] {
                cast(c, ManaCost::from_symbols(vec![m]));
            }
        }
        "alternative" | "tax" | "combat" | "mana" | "fresh" | "value" | "generic_only"
        | "casting_only" | "x" => cast(c, ManaCost::from_generic(1)),
        other => panic!("unknown payment scenario {other}"),
    }
}
