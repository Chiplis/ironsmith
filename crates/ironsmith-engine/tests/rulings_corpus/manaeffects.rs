//! Firebending uses a printed attack trigger or a separate keyword fixture
//! for grantors. Shared token rulings probe the token, not how it was made.
use super::*;
use ironsmith::{
    Ability, AbilityKind, AttackEventTarget, ChooseSpec, Effect, ManaCost, ManaSymbol, StackEntry,
    Step, Subtype, TotalCost, TriggerEvent, TriggerQueue,
    ability::{ActivatedAbilityRuntimeExt, PresentationKeyword, PresentationLabel},
    check_triggers,
    costs::{Cost, PaymentReason},
    decision::SelectFirstDecisionMaker,
    events::CreatureAttackedEvent,
    game_loop::{put_triggers_on_stack_with_dm, resolve_stack_entry_with},
    special_actions::perform_activate_mana_ability,
};

fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
}

fn fire(c: &Case, shared: bool, rule: &str, n: u64) {
    let mut g = game();
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut def = if shared {
        g.create_object_from_definition(&c.def, A, Zone::Hand);
        CardDefinitionBuilder::new(CardId::new(), "Firebender")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .firebending(n as u32)
            .build()
    } else {
        c.def.clone()
    };
    let twice = rule == "twice";
    if twice {
        let additional = CardDefinitionBuilder::new(CardId::new(), "Additional keyword")
            .firebending(5)
            .build();
        def.abilities.extend(additional.abilities);
    }
    let id = g.create_object_from_definition(&def, A, Zone::Battlefield);
    g.remove_summoning_sickness(id);
    let collect = |g: &GameState, attacker| {
        let event = TriggerEvent::new_with_provenance(
            CreatureAttackedEvent::new(attacker, AttackEventTarget::Player(B)),
            Default::default(),
        );
        check_triggers(g, &event)
            .into_iter()
            .filter(|t| {
                t.source == id
                    && matches!(
                        &t.ability.presentation_label,
                        Some(PresentationLabel::Keyword(
                            PresentationKeyword::Firebending(_)
                        ))
                    )
            })
            .collect::<Vec<_>>()
    };
    // Ignore unrelated attack triggers on the same card.
    let mut negative = g.clone();
    let other = creature(&mut negative, "Other attacker", 2, 2);
    assert!(collect(&negative, other).is_empty());
    let mut queue = TriggerQueue::new();
    for trigger in collect(&g, id) {
        queue.add(trigger);
    }
    let expected = 1 + usize::from(twice);
    assert_eq!(queue.entries.len(), expected);
    put_triggers_on_stack_with_dm(&mut g, &mut queue, &mut SelectFirstDecisionMaker).unwrap();
    assert_eq!(g.stack.len(), expected);
    assert_eq!(g.player(A).unwrap().mana_pool.red, 0);
    if rule == "respond" {
        g.push_to_stack(StackEntry::ability(id, A, vec![Effect::gain_life(1)]));
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().life, 21);
        assert_eq!(g.player(A).unwrap().mana_pool.red, 0);
    }
    resolve(&mut g);
    if twice {
        let first = g.player(A).unwrap().mana_pool.red;
        assert!(first == n || first == 5);
        assert_eq!(g.stack.len(), 1);
        resolve(&mut g);
    }
    let amount = n + if twice { 5 } else { 0 };
    assert_eq!(g.player(A).unwrap().mana_pool.red, amount);
    // Remove the attacker after resolution so Ozai's separate mana-loss
    // replacement cannot mask the duration of the keyword itself.
    g.move_object_by_effect(id, Zone::Exile).unwrap();
    if rule == "ordinary" {
        g.player_mut(A).unwrap().mana_pool.add(ManaSymbol::Red, 1);
        g.player_mut(A).unwrap().mana_pool.add(ManaSymbol::Green, 1);
    }
    for step in [
        Step::DeclareAttackers,
        Step::DeclareBlockers,
        Step::CombatDamage,
    ] {
        g.turn.step = Some(step);
        g.empty_mana_pools().unwrap();
        assert_eq!(g.player(A).unwrap().mana_pool.red, amount);
        assert_eq!(g.player(A).unwrap().mana_pool.green, 0);
    }
    g.turn.step = Some(Step::EndCombat);
    assert!(g.can_pay_mana_cost_with_reason(
        A,
        None,
        &ManaCost::from_symbols(vec![ManaSymbol::Red; amount as usize]),
        0,
        PaymentReason::Effect
    ));
    g.empty_mana_pools().unwrap();
    assert_eq!(g.player(A).unwrap().mana_pool.red, 0);
}

fn activate(g: &mut GameState, id: ObjectId, which: usize) {
    let abilities = g.current_abilities(id).unwrap();
    let index = abilities
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(act) if act.is_runtime_mana_ability(g, id, A) => Some(i),
            _ => None,
        })
        .nth(which)
        .expect("missing mana ability");
    let height = g.stack.len();
    perform_activate_mana_ability(g, A, id, index, &mut SelectFirstDecisionMaker).unwrap();
    assert_eq!(g.stack.len(), height);
}

fn token(c: &Case, rule: &str) {
    let mut g = game();
    let host = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let def = if rule == "scion" {
        CardDefinitionBuilder::new(CardId::new(), "Eldrazi Scion")
            .token()
            .card_types(vec![CardType::Creature])
            .subtypes(vec![Subtype::Eldrazi, Subtype::Scion])
            .power_toughness(PowerToughness::fixed(1, 1))
            .with_ability(Ability::mana(
                TotalCost::from_costs(vec![Cost::sacrifice_self()]),
                vec![ManaSymbol::Colorless],
            ))
            .build()
    } else {
        ironsmith::cards::tokens::powerstone_token_definition()
    };
    let original = g.create_token_object_from_definition(&def, A, Zone::Battlefield);
    if rule == "scion" {
        activate(&mut g, original, 0);
        assert!(!g.battlefield.contains(&original));
        assert_eq!(g.player(A).unwrap().mana_pool.colorless, 1);
    } else {
        let id = if rule == "untapped" {
            g.tap(original);
            g.push_to_stack(StackEntry::ability(
                host,
                A,
                vec![Effect::create_token_copy(ChooseSpec::SpecificObject(
                    original,
                ))],
            ));
            resolve(&mut g);
            assert!(g.is_tapped(original));
            assert_eq!(g.battlefield.len(), 2);
            *g.battlefield.iter().find(|&&v| v != original).unwrap()
        } else {
            original
        };
        assert!(g.current_has_card_type(id, CardType::Artifact));
        assert!(g.current_has_subtype(id, Subtype::Powerstone));
        assert!(!g.is_tapped(id));
        activate(&mut g, id, 0);
        assert!(g.is_tapped(id));
        assert_eq!(g.player(A).unwrap().mana_pool.colorless, 1);
        let price = ManaCost::from_symbols(vec![ManaSymbol::Generic(1)]);
        for artifact in [false, true] {
            let mut types = vec![CardType::Creature];
            if artifact {
                types.push(CardType::Artifact);
            }
            let subject = CardDefinitionBuilder::new(CardId::new(), "Payment subject")
                .card_types(types)
                .power_toughness(PowerToughness::fixed(1, 1))
                .mana_cost(price.clone())
                .with_activated(TotalCost::mana(price.clone()), vec![Effect::gain_life(1)])
                .build();
            let spell = g.create_object_from_definition(&subject, A, Zone::Stack);
            assert_eq!(
                g.can_pay_mana_cost_with_reason(
                    A,
                    Some(spell),
                    &price,
                    0,
                    PaymentReason::CastSpell
                ),
                artifact
            );
            let permanent = g.create_object_from_definition(&subject, A, Zone::Battlefield);
            for reason in [PaymentReason::ActivateAbility, PaymentReason::Effect] {
                assert!(g.can_pay_mana_cost_with_reason(A, Some(permanent), &price, 0, reason));
            }
        }
    }
}

fn immediate(c: &Case, rule: &str) {
    for control in [false, true] {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        g.untap(id);
        if rule == "pain" {
            activate(&mut g, id, usize::from(!control));
            let p = g.player(A).unwrap();
            assert_eq!(p.life, if control { 20 } else { 19 });
            assert_eq!(p.mana_pool.total(), 1);
            assert_eq!(p.mana_pool.colorless, u64::from(control));
        } else {
            if control || rule == "colorless" {
                let pip = if control {
                    ManaSymbol::Blue
                } else {
                    ManaSymbol::Generic(3)
                };
                let commander = CardDefinitionBuilder::new(CardId::new(), "Commander")
                    .card_types(vec![CardType::Creature])
                    .mana_cost(ManaCost::from_symbols(vec![pip]))
                    .power_toughness(PowerToughness::fixed(1, 1))
                    .build();
                let cmd = g.create_object_from_definition(&commander, A, Zone::Command);
                g.player_mut(A).unwrap().add_commander(cmd);
            }
            let palace = c.name == "Opal Palace";
            if palace {
                g.player_mut(A)
                    .unwrap()
                    .mana_pool
                    .add(ManaSymbol::Colorless, 1);
            }
            activate(&mut g, id, usize::from(palace));
            let pool = &g.player(A).unwrap().mana_pool;
            assert_eq!(pool.blue, u64::from(control));
            assert_eq!(pool.total(), u32::from(control));
        }
        assert!(g.is_tapped(id));
    }
}

pub(super) fn run(c: &Case) {
    let shared = c.scenario.starts_with("shared:");
    let mut pieces = c.scenario.trim_start_matches("shared:").split(':');
    match pieces.next().unwrap() {
        "fire" => fire(
            c,
            shared,
            pieces.next().unwrap(),
            pieces.next().unwrap().parse().unwrap(),
        ),
        k @ ("powerstone" | "untapped" | "restricted" | "scion") => token(c, k),
        k @ ("pain" | "absent" | "colorless") => immediate(c, k),
        _ => panic!("unknown mana scenario {}", c.scenario),
    }
}
