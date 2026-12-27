//! In-game consequences of a two-commander designation. The deck builder
//! validates permission to pair before these tests begin.
use super::*;
use ironsmith::{
    AbilityKind, CastingMethod, ChooseSpec, ColorSet, DecisionMaker, EffectContext, ManaCost,
    ManaSymbol, ObjectFilter, StackEntry, Subtype, Supertype,
    decision::spell_mana_cost_for_cast,
    decisions::context::{BooleanContext, SelectObjectsContext},
    effects::helpers::resolve_objects_from_spec,
    game_loop::resolve_stack_entry_with,
    rules::state_based::{LoseReason, StateBasedAction, check_state_based_actions},
};

fn partner() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Red co-commander")
        .card_types(vec![CardType::Creature])
        .supertypes(vec![Supertype::Legendary])
        .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Red]]))
        .power_toughness(PowerToughness::fixed(2, 2))
        .partner()
        .build()
}

fn designate(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let id = g.create_object_from_definition(d, A, Zone::Command);
    g.set_as_commander(id, A);
    id
}

fn control(g: &GameState, a: ObjectId, b: ObjectId) {
    for flags in 0..4 {
        let mut trial = g.clone();
        for (bit, id) in [(1, a), (2, b)] {
            if flags & bit != 0 {
                trial.move_object_by_effect(id, Zone::Battlefield).unwrap();
            }
        }
        assert_eq!(trial.player_controls_own_commander(A), flags != 0);
        assert!(!trial.player_controls_own_commander(B));
        assert_eq!(
            ironsmith::condition_eval::evaluate_condition_cast_time_checked(
                &trial,
                &ironsmith::ConditionExpr::YouControlCommander,
                A,
                b,
            )
            .unwrap(),
            flags != 0
        );
    }
}

struct Pick(ObjectId);
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        // Decline the command-zone replacement when moving to hand.
        false
    }
    fn decide_objects(&mut self, _: &GameState, ctx: &SelectObjectsContext) -> Vec<ObjectId> {
        assert!(ctx.candidates.iter().any(|x| x.id == self.0 && x.legal));
        vec![self.0]
    }
}

fn beacon(g: &GameState, a: ObjectId, b: ObjectId) {
    let def = ironsmith_compiler_runtime::compile_to_runtime_definition(
        "Command Beacon", "Type: Land\n{T}: Add {C}.\n{T}, Sacrifice this land: Put your commander into your hand from the command zone.", false,
    ).unwrap();
    let program = def
        .abilities
        .iter()
        .find_map(|ability| match &ability.kind {
            AbilityKind::Activated(act) if !act.is_mana_ability() => Some(act.effects.clone()),
            _ => None,
        })
        .unwrap();
    for (chosen, other) in [(a, b), (b, a)] {
        let mut trial = g.clone();
        // The source has been sacrificed. The choice belongs to resolution.
        let source = trial.create_object_from_definition(&def, A, Zone::Graveyard);
        let stable = trial.object(chosen).unwrap().stable_id;
        trial.push_to_stack(StackEntry::ability(source, A, program.clone()));
        resolve_stack_entry_with(&mut trial, &mut Pick(chosen))
            .unwrap()
            .expect_complete();
        let moved = trial.find_object_by_stable_id(stable).unwrap();
        assert_eq!(trial.object(moved).unwrap().zone, Zone::Hand);
        assert_eq!(trial.object(other).unwrap().zone, Zone::Command);
        assert_eq!(trial.player(A).unwrap().hand.len(), 1);
    }
}

fn tax(g: &mut GameState, a: ObjectId, b: ObjectId) {
    let price = |g: &GameState, id| {
        spell_mana_cost_for_cast(
            g,
            A,
            g.object(id).unwrap(),
            &CastingMethod::Normal,
            Zone::Command,
        )
        .unwrap()
        .mana_value()
    };
    let (x, y) = (price(g, a), price(g, b));
    g.record_commander_cast_from_command_zone_by(a, A);
    assert_eq!((price(g, a), price(g, b)), (x + 2, y));
    g.record_commander_cast_from_command_zone_by(b, A);
    g.record_commander_cast_from_command_zone_by(b, A);
    assert_eq!((price(g, a), price(g, b)), (x + 2, y + 4));

    // Start after combat damage has been assigned. The SBA checks a
    // stable commander identity, even when the permanent changes zones.
    g.set_commander_damage_loss_enabled(true);
    let loses = |g: &GameState| {
        check_state_based_actions(g).iter().any(|action| matches!(
        action, StateBasedAction::PlayerLoses { player, reason: LoseReason::CommanderDamage } if *player == B))
    };
    let first = g.move_object_by_effect(a, Zone::Battlefield).unwrap();
    let second = g.move_object_by_effect(b, Zone::Battlefield).unwrap();
    g.record_commander_damage(B, first, 11);
    g.record_commander_damage(B, second, 10);
    assert!(!loses(g));
    let back = g.move_object_by_effect(first, Zone::Command).unwrap();
    assert_eq!(price(g, back), x + 2);
    let again = g.move_object_by_effect(back, Zone::Battlefield).unwrap();
    g.record_commander_damage(B, again, 9);
    assert!(!loses(g));
    g.record_commander_damage(B, again, 1);
    assert!(loses(g));
}

fn background(g: &mut GameState, a: ObjectId) {
    let subject = g.move_object_by_effect(a, Zone::Battlefield).unwrap();
    let bg = if g.current_has_subtype(subject, Subtype::Background) {
        subject
    } else {
        let d = CardDefinitionBuilder::new(CardId::new(), "Test background")
            .card_types(vec![CardType::Enchantment])
            .supertypes(vec![Supertype::Legendary])
            .subtypes(vec![Subtype::Background])
            .build();
        let id = designate(g, &d);
        g.move_object_by_effect(id, Zone::Battlefield).unwrap()
    };
    let includes = |g: &GameState, f: ObjectFilter| {
        resolve_objects_from_spec(
            g,
            &ChooseSpec::All(f.commander()),
            &EffectContext::new_default(subject, A),
        )
        .unwrap()
        .contains(&bg)
    };
    assert!(includes(g, ObjectFilter::permanent()));
    assert!(!includes(g, ObjectFilter::creature()));
    // Face-down permanents become 2/2 creatures without a Background subtype.
    assert!(g.set_face_down(bg));
    assert!(includes(g, ObjectFilter::creature()));
    assert!(includes(g, ObjectFilter::permanent()));
}

pub(super) fn run(c: &Case) {
    let mut g = game();
    let a = designate(&mut g, &c.def);
    if c.scenario == "background" {
        background(&mut g, a);
        return;
    }
    let solo = g.get_commander_color_identity(A);
    let b = designate(&mut g, &partner());
    match c.scenario.as_str() {
        "control" => control(&g, a, b),
        "beacon" => beacon(&g, a, b),
        "tax" => tax(&mut g, a, b),
        "tax-beacon" => {
            beacon(&g, a, b);
            tax(&mut g, a, b);
        }
        "designation" => {
            let first = g.move_object_by_effect(a, Zone::Battlefield).unwrap();
            assert!(g.set_face_down(first));
            assert!(!g.current_has_subtype(first, Subtype::Background));
            assert!(g.current_abilities(first).unwrap().is_empty());
            assert!(g.is_commander(first));
            assert!(g.is_commander(b));
            let other = creature(&mut g, "Unrelated", 1, 1);
            assert!(!g.is_commander(other));
        }
        s if s.starts_with("identity:") => {
            // Compare against the independent Scryfall identity supplied by
            // the selector, not the definition's own mana cost.
            let mut expected = ColorSet::COLORLESS;
            for symbol in s["identity:".len()..].chars() {
                expected = expected.union(match symbol {
                    'W' => ColorSet::WHITE,
                    'U' => ColorSet::BLUE,
                    'B' => ColorSet::BLACK,
                    'R' => ColorSet::RED,
                    'G' => ColorSet::GREEN,
                    _ => unreachable!(),
                });
            }
            assert_eq!(solo, expected);
            assert_eq!(
                g.get_commander_color_identity(A),
                expected.union(ColorSet::RED)
            );
            assert_eq!(g.get_commander_color_identity(B), ColorSet::COLORLESS);
        }
        _ => unreachable!(),
    }
}
