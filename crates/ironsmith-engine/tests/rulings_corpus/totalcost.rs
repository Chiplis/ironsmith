//! Quote announced prices at CR 601.2f. Targeting, eligibility for an
//! alternative method and its nonmana requirements are separate checks.
use super::*;
use ironsmith::decision::{
    calculate_effective_mana_cost_for_casting_method, spell_mana_cost_for_cast,
};
use ironsmith::static_abilities::{CostIncrease, CostReduction};
use ironsmith::{
    Ability, CastingMethod, ManaCost, ObjectFilter, StaticAbility, UnifiedObjectSnapshot, Value,
};

// Compare the actual pips, allowing multiple separate generic components.
fn price(text: &str) -> (u32, Vec<char>) {
    let mut generic = 0;
    let mut fixed = vec![];
    for pip in text.split('}').filter(|s| !s.is_empty()) {
        let symbol = pip.strip_prefix('{').unwrap();
        if let Ok(n) = symbol.parse::<u32>() {
            generic += n;
        } else {
            assert_eq!(symbol.len(), 1);
            fixed.push(symbol.chars().next().unwrap());
        }
    }
    fixed.sort_unstable();
    (generic, fixed)
}

fn modifier(g: &mut GameState, tax: bool, amount: i32) {
    let amount = Value::Fixed(amount);
    let ability = if tax {
        StaticAbility::new(CostIncrease::new(ObjectFilter::default(), amount))
    } else {
        StaticAbility::new(CostReduction::new(ObjectFilter::default(), amount))
    };
    let d = CardDefinitionBuilder::new(CardId::new(), if tax { "Tax" } else { "Discount" })
        .card_types(vec![CardType::Enchantment])
        .with_ability(Ability::static_ability(ability))
        .build();
    g.create_object_from_definition(&d, B, Zone::Battlefield);
}

pub(super) fn run(c: &Case) {
    let mut parts = c.scenario.split(':');
    let kind = parts.next().unwrap();
    let printed = parts.next().unwrap();
    let extra = parts.next().unwrap();
    let mut g = game();
    let mut expected = printed.to_owned();
    let mut surcharge = None;
    let (method, zone) = match kind {
        "Kicker" | "Multikicker" | "Buyback" => {
            // At this stage the caster has already announced the first
            // optional cost once. Use its compiled pips, not the oracle text.
            let (index, opt) = c
                .def
                .optional_costs
                .iter()
                .enumerate()
                .find(|(_, opt)| {
                    opt.source_label
                        .to_lowercase()
                        .starts_with(&kind.to_lowercase())
                })
                .expect("missing printed optional cost");
            surcharge = Some((index, opt.cost.mana_cost().unwrap()));
            expected.push_str(extra);
            (CastingMethod::Normal, Zone::Hand)
        }
        _ => {
            let (index, route) = c
                .def
                .alternative_casts
                .iter()
                .enumerate()
                .find(|(_, a)| a.name().eq_ignore_ascii_case(kind))
                .expect("missing printed alternative method");
            expected = extra.to_owned();
            (CastingMethod::Alternative(index), route.cast_from_zone())
        }
    };
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(ironsmith::game_state::StackEntry::new(id, A));
    if let CastingMethod::Alternative(index) = &method {
        g.object_mut(id).unwrap().cast_alternative_method =
            Some(Box::new(c.def.alternative_casts[*index].clone()));
    }
    let spell = g.object(id).unwrap();
    let mut base = spell_mana_cost_for_cast(&g, A, spell, &method, zone).unwrap();
    if let Some((index, additional)) = surcharge {
        assert_eq!(price(&base.to_oracle()), price(printed), "without kicker");
        let mut pips = base.pips().to_vec();
        pips.extend_from_slice(additional.pips());
        base = ManaCost::from_pips(pips);
        let mut paid = ironsmith::OptionalCostsPaid::from_costs(&c.def.optional_costs);
        paid.pay_times(index, 1);
        g.object_mut(id).unwrap().optional_costs_paid = paid;
    }
    let (generic, fixed) = price(&expected);
    let (printed_generic, printed_fixed) = price(printed);
    let mv = printed_generic + printed_fixed.len() as u32;
    let quote = |g: &GameState, want: u32| {
        let spell = g.object(id).unwrap();
        let total = calculate_effective_mana_cost_for_casting_method(g, A, spell, &base, &method);
        assert_eq!(
            price(&total.to_oracle()),
            (want, fixed.clone()),
            "quoted price for {kind}"
        );
        assert_eq!(
            UnifiedObjectSnapshot::from_object_id(g, id)
                .unwrap()
                .mana_value(),
            mv
        );
    };
    quote(&g, generic);
    // Install the reduction first. It exceeds the original generic component,
    // so applying it before the increase would incorrectly leave {2}, not {1}.
    modifier(&mut g, false, generic as i32 + 1);
    quote(&g, 0);
    modifier(&mut g, true, 2);
    quote(&g, 1);
}
