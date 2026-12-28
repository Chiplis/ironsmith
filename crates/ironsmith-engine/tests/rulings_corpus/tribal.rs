//! Shared party and card type queries, with actual Sliver grants in play.
use super::*;
use ironsmith::continuous::{ContinuousEffect, EffectTarget, Modification};
use ironsmith::decisions::context::SelectOptionsContext;
use ironsmith::effect::Value;
use ironsmith::effects::{ChooseCreatureTypeEffect, resolve_value};
use ironsmith::static_abilities::StaticAbilityId;
use ironsmith::types::{Subtype, SubtypeFamily, Supertype};
use ironsmith::{
    AbilityKind, DecisionMaker, EffectContext, EffectExecutor, ObjectFilter, PlayerFilter,
    TriggerQueue, Until,
};

fn put(g: &mut GameState, player: PlayerId, roles: &[Subtype]) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Ally")
        .card_types(vec![CardType::Creature])
        .subtypes(roles.to_vec())
        .power_toughness(PowerToughness::fixed(2, 3))
        .build();
    g.create_object_from_definition(&d, player, Zone::Battlefield)
}

fn sliver(c: &Case, action: &str, scope: &str, kind: &str, amount: &str) {
    use StaticAbilityId::*;
    let mut g = game();
    let ours = put(&mut g, A, &[Subtype::Sliver]);
    let theirs = put(&mut g, B, &[Subtype::Sliver]);
    let outsider = put(&mut g, A, &[Subtype::Human]);
    let keyword = match amount {
        "flying" => Some(Flying),
        "first strike" => Some(FirstStrike),
        "double strike" => Some(DoubleStrike),
        "haste" => Some(Haste),
        "trample" => Some(Trample),
        "vigilance" => Some(Vigilance),
        "lifelink" => Some(Lifelink),
        "deathtouch" => Some(Deathtouch),
        "indestructible" => Some(Indestructible),
        "reach" => Some(Reach),
        "shadow" => Some(Shadow),
        "shroud" => Some(Shroud),
        "defender" => Some(Defender),
        "menace" => Some(Menace),
        _ => None,
    };
    let check = |g: &GameState, obj: ObjectId, p: i32, t: i32, n: i32| {
        let mut bonus = (0, 0);
        match kind {
            "keyword" => {
                assert_eq!(
                    g.current_has_static_ability_id(obj, keyword.unwrap()),
                    n != 0
                );
            }
            "trigger" | "activate" => {
                let count = g
                    .current_abilities(obj)
                    .unwrap()
                    .iter()
                    .filter(|a| match &a.kind {
                        AbilityKind::Activated(_) => kind == "activate",
                        AbilityKind::Triggered(_) => kind == "trigger",
                        _ => false,
                    })
                    .count();
                assert_eq!(count, n as usize * amount.parse::<usize>().unwrap());
            }
            _ => {
                bonus = (
                    n * kind.parse::<i32>().unwrap(),
                    n * amount.parse::<i32>().unwrap(),
                )
            }
        }
        assert_eq!(
            (g.calculated_power(obj), g.calculated_toughness(obj)),
            (Some(p + bonus.0), Some(t + bonus.1))
        );
    };
    check(&g, ours, 2, 3, 0);
    let leader = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let all = i32::from(scope == "all");
    check(&g, ours, 2, 3, 1);
    check(&g, theirs, 2, 3, all);
    check(&g, outsider, 2, 3, 0);
    match action {
        "damage" => {
            g.mark_damage(ours, 3);
            let mut queue = TriggerQueue::new();
            ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut queue).unwrap();
            assert!(g.battlefield.contains(&ours));
            g.move_object_by_effect(leader, Zone::Exile).unwrap();
            ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut queue).unwrap();
            assert!(!g.battlefield.contains(&ours));
            assert!(g.battlefield.contains(&theirs));
        }
        "lose" => {
            let printed = g.object(leader).unwrap();
            let (p, t) = (printed.power().unwrap(), printed.toughness().unwrap());
            check(&g, leader, p, t, 1);
            let src = g.new_object_id();
            g.effect_store.continuous_effects.add_effect(
                ContinuousEffect::new(
                    src,
                    A,
                    EffectTarget::Specific(leader),
                    Modification::SetSubtypes(vec![Subtype::Goblin]),
                )
                .until(Until::EndOfTurn),
            );
            assert!(!g.current_has_subtype(leader, Subtype::Sliver));
            check(&g, leader, p, t, 0);
            check(&g, ours, 2, 3, 1);
            check(&g, theirs, 2, 3, all);
        }
        "stack" | "scope" => {
            let second = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            check(&g, ours, 2, 3, 2);
            check(&g, theirs, 2, 3, 2 * all);
            check(&g, outsider, 2, 3, 0);
            g.move_object_by_effect(second, Zone::Exile).unwrap();
            check(&g, ours, 2, 3, 1);
            g.move_object_by_effect(leader, Zone::Exile).unwrap();
            check(&g, ours, 2, 3, 0);
        }
        _ => panic!("unknown Sliver scenario"),
    }
}

fn party(g: &mut GameState, src: ObjectId) {
    use Subtype::*;
    let ctx = EffectContext::new_default(src, A);
    let size =
        |g: &GameState| resolve_value(g, &Value::PartySize(PlayerFilter::You), &ctx).unwrap();
    put(g, B, &[Warrior]);
    put(g, A, &[Sliver]);
    assert_eq!(size(g), 0);
    let hybrid = put(g, A, &[Cleric, Wizard]);
    assert_eq!(size(g), 1);
    put(g, A, &[Cleric]);
    assert_eq!(size(g), 2);
    put(g, A, &[Rogue, Warrior]);
    assert_eq!(size(g), 3);
    put(g, A, &[Warrior]);
    assert_eq!(size(g), 4);
    put(g, A, &[Rogue]);
    assert_eq!(size(g), 4);
    g.move_object_by_effect(hybrid, Zone::Graveyard).unwrap();
    assert_eq!(size(g), 3);
}

fn card_types(c: &Case, scenario: &str, other: Option<&str>) {
    use CardType::*;
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let ctx = EffectContext::new_default(src, A);
    let filter = ObjectFilter::default()
        .in_zone(Zone::Graveyard)
        .owned_by(PlayerFilter::You);
    let count = |g: &GameState| {
        resolve_value(g, &Value::CardTypesInGraveyard(PlayerFilter::You), &ctx).unwrap()
    };
    let delirium = |g: &GameState| {
        ironsmith::condition_eval::evaluate_condition_resolution(
            g,
            &ironsmith::ConditionExpr::PlayerHasCardTypesInGraveyardOrMore {
                player: PlayerFilter::You,
                count: 4,
            },
            &ctx,
        )
        .unwrap()
    };
    let add = |g: &mut GameState, types: Vec<CardType>| {
        let d = CardDefinitionBuilder::new(CardId::new(), "Sample")
            .card_types(types)
            .build();
        g.create_object_from_definition(&d, A, Zone::Graveyard)
    };
    assert_eq!(count(&g), 0);
    match scenario {
        "kindred" | "legacy" | "equipment" => {
            let second = match other.unwrap_or("Artifact") {
                "Artifact" => Artifact,
                "Enchantment" => Enchantment,
                "Sorcery" => Sorcery,
                "Instant" => Instant,
                _ => panic!("unexpected kindred type"),
            };
            add(&mut g, vec![second]);
            assert_eq!(count(&g), 1);
            let kindred = g.create_object_from_definition(&c.def, A, Zone::Graveyard);
            assert!(g.object_has_card_type(kindred, Kindred));
            assert!(g.object_has_card_type(kindred, second));
            assert!(!g.object_has_card_type(kindred, Creature));
            assert_eq!(count(&g), 2);
            g.create_object_from_definition(&c.def, A, Zone::Graveyard);
            assert_eq!(count(&g), 2);
            assert_eq!(
                resolve_value(&g, &Value::Count(filter.clone().with_type(Kindred)), &ctx).unwrap(),
                2
            );
            assert_eq!(
                resolve_value(&g, &Value::Count(filter.with_type(second)), &ctx).unwrap(),
                3
            );
            if scenario == "equipment" {
                let types = g.calculated_subtypes(kindred);
                assert_eq!(types.len(), 2);
                assert!(
                    types
                        .iter()
                        .any(|s| s.belongs_to_family(SubtypeFamily::Creature))
                );
                assert!(types.contains(&Subtype::Equipment));
                assert!(Subtype::Equipment.belongs_to_family(SubtypeFamily::Artifact));
            }
        }
        "all-types" | "delirium" | "token" => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Legendary Golem")
                .supertypes(vec![Supertype::Legendary])
                .card_types(vec![Artifact, Creature])
                .subtypes(vec![Subtype::Golem])
                .power_toughness(PowerToughness::fixed(1, 2))
                .build();
            if scenario == "token" {
                // Compare otherwise identical states before SBAs remove the
                // token. A real artifact creature reaches the four-type threshold.
                let mut probe = g.clone();
                add(&mut probe, vec![Instant]);
                add(&mut probe, vec![Sorcery]);
                assert_eq!((count(&probe), delirium(&probe)), (2, false));
                let mut control = probe.clone();
                control.create_object_from_definition(&d, A, Zone::Graveyard);
                assert_eq!((count(&control), delirium(&control)), (4, true));
                let among = |game: &GameState| {
                    resolve_value(game, &Value::CardTypesAmong(filter.clone()), &ctx).unwrap()
                };
                assert_eq!(among(&control), 4);
                let mut copy = probe.clone();
                let id = copy.create_object_from_definition(&d, A, Zone::Graveyard);
                copy.object_mut(id).unwrap().kind = ironsmith::ObjectKind::SpellCopy;
                assert_eq!((count(&copy), delirium(&copy), among(&copy)), (2, false, 2));
                probe.create_token_object_from_definition(&d, A, Zone::Graveyard);
                assert_eq!(
                    (count(&probe), delirium(&probe)),
                    (2, false),
                    "graveyard tokens are not cards"
                );
                assert_eq!(among(&probe), 2);
            }
            g.create_object_from_definition(&d, A, Zone::Graveyard);
            assert_eq!(count(&g), 2);
            for _ in 0..4 {
                add(&mut g, vec![Artifact]);
            }
            assert_eq!(count(&g), 2);
            for (i, t) in [Instant, Sorcery, Land, Planeswalker, Battle, Enchantment]
                .into_iter()
                .enumerate()
            {
                add(&mut g, vec![t]);
                assert_eq!(count(&g), 3 + i as i32);
                assert_eq!(delirium(&g), i >= 1);
            }
            add(&mut g, vec![Instant, Kindred]);
            assert_eq!(count(&g), 9);
        }
        _ => panic!("unknown type scenario"),
    }
}

struct Choose<'a>(&'a str);
impl DecisionMaker for Choose<'_> {
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        let excluded = [
            "Artifact",
            "Legendary",
            "Snow",
            "Vehicle",
            "Vampire Knight",
            "Jace",
            "Treasure",
            "Aura",
        ];
        assert_eq!((c.min, c.max), (1, 1));
        assert!(
            !c.options
                .iter()
                .any(|o| o.legal && excluded.contains(&o.description.as_str()))
        );
        vec![
            c.options
                .iter()
                .find(|o| o.legal && o.description == self.0)
                .unwrap()
                .index,
        ]
    }
}

pub(super) fn run(c: &Case) {
    let parts: Vec<_> = c.scenario.split(':').collect();
    match parts.as_slice() {
        ["sliver", action, scope, kind, amount] => sliver(c, action, scope, kind, amount),
        ["party"] => {
            let mut g = game();
            let src = g.create_object_from_definition(&c.def, A, Zone::Hand);
            party(&mut g, src);
        }
        ["choose", a, b] => {
            let mut g = game();
            let src = g.create_object_from_definition(&c.def, A, Zone::Hand);
            for name in [*a, *b] {
                let mut dm = Choose(name);
                ChooseCreatureTypeEffect::for_family(PlayerFilter::You, SubtypeFamily::Creature)
                    .execute(&mut g, &mut EffectContext::new(src, A, &mut dm))
                    .unwrap();
                assert_eq!(g.chosen_subtype(src).unwrap().to_string(), name);
            }
        }
        [scenario, ..] => card_types(c, scenario, parts.get(1).copied()),
        [] => unreachable!(),
    }
}
