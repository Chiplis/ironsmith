use super::*;
use ironsmith::costs::Cost;
use ironsmith::decision::SelectFirstDecisionMaker;
use ironsmith::effects::CascadeEffect;
use ironsmith::game_loop::{put_triggers_on_stack, resolve_stack_entry_with};
use ironsmith::{
    CastingMethod, Effect, EffectContext, ManaCost, ManaSymbol, OptionalCost, TotalCost,
    TriggerQueue, UnifiedObjectSnapshot, check_triggers, execute_effect,
};

fn suspend(g: &mut GameState, subject: &CardDefinition) {
    // Suspended Sentence requires a creature controlled by an opponent.
    let opposing = CardDefinitionBuilder::new(CardId::new(), "Opposing target")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(3, 4))
        .build();
    g.create_object_from_definition(&opposing, B, Zone::Battlefield);
    let obj = g.create_object_from_definition(subject, A, Zone::Exile);
    g.add_counters(obj, CounterType::Time, 1);
    let (_, event) = g
        .remove_counters(obj, CounterType::Time, 1, None, None)
        .unwrap();
    let mut q = TriggerQueue::new();
    for trigger in check_triggers(g, &event) {
        // Other time-counter triggers on the same card are independent.
        if trigger
            .ability
            .effects
            .flattened_default_effects()
            .iter()
            .any(|e| e.0.contains_current_source_suspend_cast())
        {
            q.add(trigger);
        }
    }
    assert_eq!(q.entries.len(), 1, "expected the last-counter trigger");
    put_triggers_on_stack(g, &mut q).unwrap();
    resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
}

fn cast(c: &Case, route: &str, prices: bool, life: i32) -> GameState {
    let mut g = game();
    creature(&mut g, "Possible target", 3, 4);
    let mut probe = if route == "suspend" {
        c.def.clone()
    } else {
        CardDefinitionBuilder::new(CardId::new(), "Hit")
            .card_types(vec![CardType::Sorcery])
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Blue]]))
            .with_spell_effect(vec![Effect::gain_life(1)])
            .build()
    };
    // Supply a hypothetical variable or additional cost to the actual suspended
    // spell, or to the nonland hit revealed by cascade/discover.
    if prices {
        probe.additional_cost = TotalCost::from_cost(Cost::life(3));
        probe
            .optional_costs
            .push(OptionalCost::kicker(TotalCost::from_cost(Cost::life(2))));
        probe.alternative_casts.extend(
            CardDefinitionBuilder::new(CardId::new(), "Price")
                .overload(ManaCost::new())
                .build()
                .alternative_casts,
        );
    } else {
        probe.card.mana_cost = Some(ManaCost::from_pips(vec![
            vec![ManaSymbol::X],
            vec![ManaSymbol::Blue],
        ]));
        g.player_mut(A)
            .unwrap()
            .mana_pool
            .add(ManaSymbol::Colorless, 6);
    }
    g.player_mut(A).unwrap().life = life;
    match route {
        "suspend" => suspend(&mut g, &probe),
        "discover" | "cascade" => {
            let source = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.create_object_from_definition(&probe, A, Zone::Library);
            let effect = if route == "cascade" {
                Effect::new(CascadeEffect::new())
            } else {
                Effect::discover(1)
            };
            let mut dm = SelectFirstDecisionMaker;
            let mut ctx = EffectContext::new(source, A, &mut dm);
            execute_effect(&mut g, &effect, &mut ctx).unwrap();
        }
        _ => unreachable!(),
    }
    g
}

pub(super) fn run(c: &Case) {
    let scenario = c.scenario.as_str();
    if scenario == "plot_timing" {
        let mut g = game();
        let ally = creature(&mut g, "Aura target", 3, 4);
        let id = g.create_object_from_definition(&c.def, A, Zone::Exile);
        g.set_plotted(id, A);
        let can = |g: &GameState| {
            ironsmith::compute_legal_actions(g, A).unwrap().iter().any(
                |a| matches!(a,ironsmith::LegalAction::CastSpell{spell_id,..} if *spell_id==id),
            )
        };
        assert!(!can(&g));
        g.set_plotted_on_turn(id, A, 1);
        assert!(can(&g), "prior-turn plot should grant a free cast");
        let mut busy = g.clone();
        busy.push_to_stack(ironsmith::StackEntry::ability(
            ally,
            A,
            vec![Effect::gain_life(1)],
        ));
        assert!(!can(&busy), "plot cannot respond to an ability");
        g.turn.phase = Phase::Beginning;
        assert!(!can(&g));
    } else if let Some(mv) = scenario.strip_prefix("suspend_mv:") {
        let mut g = game();
        creature(&mut g, "Possible target", 3, 4);
        suspend(&mut g, &c.def);
        let spell = g.stack.last().expect("suspended spell");
        assert!(!spell.is_ability);
        let obj = g.object(spell.object_id).unwrap();
        assert_eq!(obj.name, c.name);
        assert_eq!(
            UnifiedObjectSnapshot::from_object(obj, &g).mana_value(),
            mv.parse::<u32>().unwrap()
        );
    } else if let Some(route) = scenario.strip_suffix("_x") {
        let g = cast(c, route, false, 20);
        let spell = g.stack.last().expect("free cast");
        assert!(!spell.is_ability);
        assert_eq!(spell.x_value.unwrap_or(0), 0);
        assert_eq!(
            UnifiedObjectSnapshot::from_object(g.object(spell.object_id).unwrap(), &g).mana_value(),
            1
        );
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 6);
    } else {
        let route = scenario.strip_suffix("_prices").unwrap();
        let poor = cast(c, route, true, 2);
        assert!(poor.stack.is_empty(), "cannot waive mandatory cost");
        assert_eq!(poor.player(A).unwrap().life, 2);
        let g = cast(c, route, true, 20);
        let spell = g.stack.last().expect("free cast with additional costs");
        assert!(
            !matches!(
                g.object(spell.object_id)
                    .unwrap()
                    .cast_alternative_method_owned(),
                Some(ironsmith::AlternativeCastingMethod::Overload { .. })
            ),
            "the free route must not apply the injected overload price"
        );
        assert!(!matches!(
            spell.casting_method,
            CastingMethod::Alternative(_) | CastingMethod::AlternativePrice { .. }
        ));
        assert!(
            spell.optional_costs_paid.was_kicked(),
            "kicker still available"
        );
        assert_eq!(
            g.player(A).unwrap().life,
            15,
            "pay mandatory and optional costs"
        );
    }
}
