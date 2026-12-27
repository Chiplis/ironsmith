//! Shared subtype rules use the ruling's source card to make a subtype
//! choice or pay a representative cost. No assumption that every card
//! mentioning a Food or Clue has an activated sacrifice ability.
use super::*;
use ironsmith::cards::tokens::*;
use ironsmith::continuous::{ContinuousEffect, EffectTarget, Modification};
use ironsmith::costs::{Cost, CostContext, CostPaymentResult};
use ironsmith::decision::SelectFirstDecisionMaker;
use ironsmith::decisions::context::SelectOptionsContext;
use ironsmith::effects::ChooseCreatureTypeEffect;
use ironsmith::static_abilities::StaticAbilityId;
use ironsmith::triggers::Trigger;
use ironsmith::types::{Subtype, SubtypeFamily};
use ironsmith::{
    Ability, DecisionMaker, Effect, EffectContext, EffectExecutor, ObjectFilter, PlayerFilter,
    TriggerQueue, Until,
};

fn apply(g: &mut GameState, obj: ObjectId, change: Modification) {
    let source = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(source, A, EffectTarget::Specific(obj), change)
            .until(Until::EndOfTurn),
    );
}

struct Choices<'a> {
    choose: &'a str,
    exclude: &'a [&'a str],
}
impl DecisionMaker for Choices<'_> {
    fn decide_options(&mut self, _: &GameState, ctx: &SelectOptionsContext) -> Vec<usize> {
        assert!(
            !ctx.options
                .iter()
                .any(|o| o.legal && self.exclude.contains(&o.description.as_str()))
        );
        vec![
            ctx.options
                .iter()
                .find(|o| o.legal && o.description == self.choose)
                .expect("legal subtype")
                .index,
        ]
    }
}
fn choose(
    g: &mut GameState,
    source: ObjectId,
    family: SubtypeFamily,
    want: &str,
    exclude: &[&str],
) {
    let mut dm = Choices {
        choose: want,
        exclude,
    };
    ChooseCreatureTypeEffect::for_family(PlayerFilter::You, family)
        .execute(g, &mut EffectContext::new(source, A, &mut dm))
        .unwrap();
    assert_eq!(g.chosen_subtype(source).unwrap().to_string(), want);
}

fn artifact(g: &mut GameState, source: ObjectId, scenario: &str, name: &str) {
    let (kind, token) = match name {
        "Food" => (Subtype::Food, food_token_definition()),
        "Clue" => (Subtype::Clue, clue_token_definition()),
        "Treasure" => (Subtype::Treasure, treasure_token_definition()),
        "Blood" => (Subtype::Blood, blood_token_definition()),
        "Junk" => (Subtype::Junk, junk_token_definition()),
        _ => panic!("unknown artifact {name}"),
    };
    let mixed = CardDefinitionBuilder::new(CardId::new(), "Mixed artifact")
        .card_types(vec![CardType::Artifact, CardType::Creature])
        .subtypes(vec![kind, Subtype::Golem])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    let def = CardDefinitionBuilder::new(CardId::new(), "Other artifact")
        .card_types(vec![CardType::Artifact])
        .build();
    g.create_object_from_definition(&def, A, Zone::Battlefield);
    let filter = ObjectFilter::artifact().with_subtype(kind).you_control();
    let cost = Cost::sacrifice(filter.clone());
    let mut dm = SelectFirstDecisionMaker;
    let mut ctx = CostContext::new(source, A, &mut dm);
    assert!(cost.can_pay(g, &ctx).is_err());
    g.create_token_object_from_definition(&token, B, Zone::Battlefield);
    assert!(cost.can_pay(g, &ctx).is_err());
    let obj = g.create_token_object_from_definition(&token, A, Zone::Battlefield);
    assert!(g.current_has_subtype(obj, kind));
    assert!(cost.can_pay(g, &ctx).is_ok());
    match scenario {
        "choice" => {
            let other = g.create_object_from_definition(&mixed, A, Zone::Battlefield);
            assert!(
                g.current_has_subtype(other, kind) && g.current_has_subtype(other, Subtype::Golem)
            );
            choose(g, source, SubtypeFamily::Artifact, name, &["Golem"]);
            choose(g, source, SubtypeFamily::Creature, "Golem", &[name]);
            choose(g, source, SubtypeFamily::Land, "Forest", &[name]);
        }
        "any" => {
            let other = g.create_object_from_definition(&mixed, A, Zone::Battlefield);
            let only_tokens = Cost::sacrifice(filter.token());
            assert!(only_tokens.can_pay(g, &ctx).is_ok());
            assert!(matches!(
                cost.pay(g, &mut ctx.with_pre_chosen_cards(vec![obj]))
                    .unwrap(),
                CostPaymentResult::Paid
            ));
            let mut ctx = CostContext::new(source, A, &mut dm);
            assert!(!g.battlefield.contains(&obj));
            assert!(only_tokens.can_pay(g, &ctx).is_err());
            assert!(cost.can_pay(g, &ctx).is_ok());
            assert!(matches!(
                cost.pay(g, &mut ctx).unwrap(),
                CostPaymentResult::Paid
            ));
            assert!(!g.battlefield.contains(&other));
            assert!(cost.can_pay(g, &ctx).is_err());
        }
        "multi" => {
            let token_cost = Cost::sacrifice(filter.token());
            apply(g, obj, Modification::AddSubtypes(vec![Subtype::Food]));
            assert!(g.current_has_subtype(obj, Subtype::Food));
            assert!(token_cost.can_pay(g, &ctx).is_ok());
            apply(g, obj, Modification::SetSubtypes(vec![Subtype::Food]));
            assert!(token_cost.can_pay(g, &ctx).is_err());
            assert!(g.current_has_subtype(obj, Subtype::Food));
        }
        "payment" => {
            let mut own_dm = SelectFirstDecisionMaker;
            let mut own = CostContext::new(obj, A, &mut own_dm);
            // Exercise the sacrifice component of the actual token ability
            // in isolation from its other costs (tap, discard and mana).
            let own_cost = token
                .abilities
                .iter()
                .find_map(|ability| match &ability.kind {
                    ironsmith::AbilityKind::Activated(activated) => activated
                        .mana_cost
                        .costs()
                        .iter()
                        .find(|cost| cost.is_sacrifice_self()),
                    _ => None,
                })
                .expect("token ability requires sacrificing itself");
            assert!(own_cost.can_pay(g, &own).is_ok());
            assert!(matches!(
                own_cost.pay(g, &mut own).unwrap(),
                CostPaymentResult::Paid
            ));
            assert!(!g.battlefield.contains(&obj));
            assert!(cost.can_pay(g, &ctx).is_err());
            let next = g.create_token_object_from_definition(&token, A, Zone::Battlefield);
            assert!(matches!(
                cost.pay(g, &mut ctx).unwrap(),
                CostPaymentResult::Paid
            ));
            assert!(!g.battlefield.contains(&next));
        }
        "watch" => {
            let trigger_filter = if kind == Subtype::Blood {
                filter.token()
            } else {
                filter
            };
            let watcher = CardDefinitionBuilder::new(CardId::new(), "Observer")
                .card_types(vec![CardType::Enchantment])
                .with_ability(Ability::triggered(
                    Trigger::player_sacrifices(PlayerFilter::You, trigger_filter),
                    vec![Effect::gain_life(1)],
                ))
                .build();
            let watcher = g.create_object_from_definition(&watcher, A, Zone::Battlefield);
            assert!(matches!(
                cost.pay(g, &mut ctx).unwrap(),
                CostPaymentResult::Paid
            ));
            let next = g.create_token_object_from_definition(&token, A, Zone::Battlefield);
            let wrong = g.create_token_object_from_definition(
                &treasure_token_definition(),
                A,
                Zone::Battlefield,
            );
            for (idx, permanent) in [obj, wrong, next].into_iter().enumerate() {
                if idx != 0 {
                    let mut dm = SelectFirstDecisionMaker;
                    assert!(matches!(
                        Cost::sacrifice_self()
                            .pay(g, &mut CostContext::new(permanent, A, &mut dm))
                            .unwrap(),
                        CostPaymentResult::Paid
                    ));
                }
                let mut q = TriggerQueue::new();
                ironsmith::game_loop::try_drain_pending_trigger_events(g, &mut q).unwrap();
                assert_eq!(
                    q.entries
                        .iter()
                        .filter(|entry| entry.source == watcher)
                        .count(),
                    usize::from(permanent != wrong)
                );
            }
        }
        _ => panic!("unknown scenario"),
    }
}

pub(super) fn run(c: &Case) {
    use SubtypeFamily::{Artifact, Creature};
    let mut g = game();
    let (scenario, name) = c.scenario.split_once(':').unwrap_or((&c.scenario, ""));
    let subject = g.create_object_from_definition(&c.def, A, Zone::Hand);
    match scenario {
        "choice" | "any" | "watch" | "payment" | "multi" => {
            artifact(&mut g, subject, scenario, name)
        }
        "time-lord" | "time-parts" | "time-choose" => {
            assert_eq!(
                g.calculated_subtypes(subject)
                    .iter()
                    .filter(|&&s| s == Subtype::TimeLord)
                    .count(),
                1
            );
            choose(&mut g, subject, Creature, "Time Lord", &["Time", "Lord"]);
        }
        "outlaw" => choose(&mut g, subject, Creature, "Rogue", &["Outlaw"]),
        "kindred" => {
            let sub = g
                .subtypes_in_family(Creature)
                .into_iter()
                .find(|s| s.to_string() == name.split_whitespace().next().unwrap())
                .unwrap();
            let permanent = c
                .def
                .card
                .card_types
                .iter()
                .any(|t| matches!(t, CardType::Artifact | CardType::Enchantment));
            for zone in [
                Zone::Library,
                Zone::Hand,
                Zone::Graveyard,
                Zone::Exile,
                if permanent {
                    Zone::Battlefield
                } else {
                    Zone::Stack
                },
            ] {
                let obj = g.create_object_from_definition(&c.def, A, zone);
                assert!(g.object_has_card_type(obj, CardType::Kindred));
                assert!(!g.object_has_card_type(obj, CardType::Creature));
                assert!(g.current_has_subtype(obj, sub));
            }
        }
        "spacecraft" | "vehicle" => {
            let obj = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            let ty = if scenario == "vehicle" {
                Subtype::Vehicle
            } else {
                Subtype::Spacecraft
            };
            assert!(g.current_has_subtype(obj, ty));
            assert!(g.subtypes_in_family(Artifact).contains(&ty));
            assert!(!g.subtypes_in_family(Creature).contains(&ty));
            if ty == Subtype::Vehicle {
                apply(
                    &mut g,
                    obj,
                    Modification::AddCardTypes(vec![CardType::Creature]),
                );
                assert!(g.object_has_card_type(obj, CardType::Creature));
                assert!(g.current_has_subtype(obj, ty));
                assert!(
                    !g.calculated_subtypes(obj)
                        .iter()
                        .any(|s| s.belongs_to_family(Creature))
                );
            } else {
                let blank = CardDefinitionBuilder::new(CardId::new(), "Empty ship")
                    .card_types(vec![CardType::Artifact])
                    .subtypes(vec![ty])
                    .build();
                let blank = g.create_object_from_definition(&blank, A, Zone::Battlefield);
                assert!(g.current_abilities(blank).unwrap().is_empty());
            }
        }
        "changeling-zones" | "changeling-types" | "changeling-remove" | "changeling-replace" => {
            let check = |g: &GameState, obj| {
                let subs = g.calculated_subtypes(obj);
                assert!(
                    g.subtypes_in_family(Creature)
                        .iter()
                        .all(|s| subs.contains(s))
                );
                assert!(!subs.contains(&Subtype::Food));
            };
            if scenario == "changeling-zones" {
                for zone in [
                    Zone::Hand,
                    Zone::Library,
                    Zone::Exile,
                    Zone::Graveyard,
                    Zone::Command,
                    Zone::Stack,
                    Zone::Ante,
                    Zone::OutsideGame,
                ] {
                    let obj = g.create_object_from_definition(&c.def, A, zone);
                    check(&g, obj);
                }
            }
            if !c
                .def
                .card
                .card_types
                .iter()
                .any(|t| matches!(t, CardType::Instant | CardType::Sorcery))
            {
                let obj = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                check(&g, obj);
                assert!(g.current_has_static_ability_id(obj, StaticAbilityId::Changeling));
                if scenario == "changeling-remove" {
                    apply(&mut g, obj, Modification::RemoveAllAbilities);
                    assert!(!g.current_has_static_ability_id(obj, StaticAbilityId::Changeling));
                    check(&g, obj);
                } else if scenario == "changeling-replace" {
                    apply(
                        &mut g,
                        obj,
                        Modification::SetSubtypes(vec![Subtype::Goblin]),
                    );
                    assert_eq!(g.calculated_subtypes(obj), vec![Subtype::Goblin]);
                    assert!(g.current_has_static_ability_id(obj, StaticAbilityId::Changeling));
                }
            }
        }
        _ => panic!("unknown subtype scenario"),
    }
}
