//! Start at resolution with one legal target. The shared Cloudshift checks
//! exercise the generic exile rule only, not the subject's source conditions.
use super::*;
use ironsmith::{
    AbilityKind, ChooseSpec, DecisionMaker, Effect, ManaCost, ManaSymbol, StackEntry, Step,
    Subtype, Target, TriggerQueue,
    decisions::context::BooleanContext,
    effects::MoveToZoneEffect,
    game_loop::{put_triggers_on_stack_with_dm, resolve_stack_entry_with},
    object::AttachmentTarget,
};

struct Accept;
impl DecisionMaker for Accept {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Accept)
        .unwrap()
        .expect_complete();
    ironsmith::rules::state_based::apply_state_based_actions_with(g, &mut Accept).unwrap();
}
fn end_step(g: &mut GameState) {
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::End);
    let event = ironsmith::triggers::generate_step_trigger_events(g).unwrap();
    let mut q = TriggerQueue::new();
    for t in ironsmith::triggers::check_delayed_triggers(g, &event) {
        q.add(t);
    }
    put_triggers_on_stack_with_dm(g, &mut q, &mut Accept).unwrap();
    while !g.stack.is_empty() {
        resolve(g);
    }
}

fn trial(c: &Case, route: &str, token: bool) {
    let mut g = game();
    let spell = matches!(route, "spell" | "spell_end" | "shared:cloudshift");
    let until = matches!(route, "until" | "mass" | "linked");
    let def = if route == "shared:cloudshift" {
        ironsmith_compiler_runtime::compile_to_runtime_definition(
            "Cloudshift","Mana cost: {W}\nType: Instant\nExile target creature you control, then return that card to the battlefield under your control.", false).unwrap()
    } else {
        c.def.clone()
    };
    let bishop = c.name == "Bishop of Binding";
    let source = g.create_object_from_definition(
        &def,
        A,
        if spell || bishop {
            Zone::Stack
        } else {
            Zone::Battlefield
        },
    );
    let owner = if until && !matches!(c.name.as_str(), "Mardu Siegebreaker" | "Phantom Steed") {
        B
    } else {
        A
    };
    let witness = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature, CardType::Artifact])
        .power_toughness(PowerToughness::fixed(5, 5))
        .build();
    let victim = if token {
        g.create_token_object_from_definition(&witness, owner, Zone::Battlefield)
    } else {
        g.create_object_from_definition(&witness, owner, Zone::Battlefield)
    };
    let key = g.object(victim).unwrap().stable_id;
    g.add_counters(victim, CounterType::Fate, 2);
    g.tap(victim);
    // The expensive attachments survive any mass-exile MV threshold. We
    // control the Equipment so Consulate Crackdown does not exile it.
    let sword = CardDefinitionBuilder::new(CardId::new(), "Sword")
        .card_types(vec![CardType::Artifact])
        .subtypes(vec![Subtype::Equipment])
        .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Generic(6)]))
        .build();
    let gear = g.create_object_from_definition(&sword, A, Zone::Battlefield);
    assert!(g.attach_object_to_target(gear, AttachmentTarget::Object(victim)));
    let aura = ironsmith_compiler_runtime::compile_to_runtime_definition(
        "Encrustation",
        "Mana cost: {5}{U}\nType: Enchantment — Aura\nEnchant permanent",
        false,
    )
    .unwrap();
    let aura = g.create_object_from_definition(&aura, A, Zone::Battlefield);
    let aura_key = g.object(aura).unwrap().stable_id;
    assert!(g.attach_object_to_target(aura, AttachmentTarget::Object(victim)));
    let unrelated = CardDefinitionBuilder::new(CardId::new(), "Unrelated")
        .card_types(vec![CardType::Land])
        .build();
    let control = g.create_object_from_definition(&unrelated, A, Zone::Battlefield);
    g.add_counters(control, CounterType::Fate, 2);
    g.create_object_from_definition(&witness, A, Zone::Library);
    let source = if bishop {
        // The linked attack ability requires the exact acquisition of the
        // ETB ability. Let normal entry supply it and target the sole enemy.
        let stable = g.object(source).unwrap().stable_id;
        g.push_to_stack(StackEntry::new(source, A));
        resolve(&mut g);
        let permanent = g.find_object_by_stable_id(stable).unwrap();
        put_triggers_on_stack_with_dm(&mut g, &mut TriggerQueue::new(), &mut Accept).unwrap();
        assert_eq!(g.stack.len(), 1);
        assert_eq!(
            g.stack.last().unwrap().targets,
            vec![Target::Object(victim)]
        );
        permanent
    } else {
        let mut entry = if spell {
            StackEntry::new(source, A)
        } else {
            let (index, program) = def
                .abilities
                .iter()
                .enumerate()
                .find_map(|(i, a)| match &a.kind {
                    AbilityKind::Triggered(t) if route != "activated" => {
                        Some((i, t.effects.clone()))
                    }
                    AbilityKind::Activated(t) if route == "activated" => {
                        Some((i, t.effects.clone()))
                    }
                    _ => None,
                })
                .expect("exile ability");
            let obj = g.object(source).unwrap();
            StackEntry::ability(source, A, program)
                .with_ability_index(index)
                .with_source_info(obj.stable_id, obj.name.to_string())
        };
        if route != "mass" {
            entry = entry.with_targets(vec![Target::Object(victim)]);
        }
        g.push_to_stack(entry);
        source
    };
    resolve(&mut g);
    assert!(
        g.object(victim).is_none(),
        "original object must leave play"
    );
    assert!(g.battlefield.contains(&gear) && g.object(gear).unwrap().attached_to.is_none());
    let discarded = g.find_object_by_stable_id(aura_key).unwrap();
    assert!(
        g.player(A).unwrap().graveyard.contains(&discarded),
        "unattached Aura must go to graveyard"
    );
    if token {
        assert!(
            g.find_object_by_stable_id(key).is_none(),
            "exiled token must cease to exist"
        );
    } else if until || route.ends_with("_end") {
        let exiled = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(g.object(exiled).unwrap().zone, Zone::Exile);
        assert_eq!(g.counter_count(exiled, CounterType::Fate), 0);
    }
    if until {
        let remove =
            MoveToZoneEffect::new(ChooseSpec::SpecificObject(source), Zone::Graveyard, false);
        g.push_to_stack(StackEntry::ability(control, A, vec![Effect::new(remove)]));
        resolve(&mut g);
        assert!(!g.battlefield.contains(&source));
        if route == "linked" {
            put_triggers_on_stack_with_dm(&mut g, &mut TriggerQueue::new(), &mut Accept).unwrap();
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g);
        }
    } else if route.ends_with("_end") {
        end_step(&mut g);
    }
    assert_eq!(g.counter_count(control, CounterType::Fate), 2);
    if token {
        assert!(g.find_object_by_stable_id(key).is_none());
    } else {
        let back = g.find_object_by_stable_id(key).unwrap();
        assert_ne!(back, victim);
        assert_eq!(
            g.object(back).unwrap().zone,
            Zone::Battlefield,
            "new permanent must return"
        );
        assert_eq!(g.current_controller(back), Some(owner));
        assert_eq!(g.counter_count(back, CounterType::Fate), 0);
        assert!(g.object(gear).unwrap().attached_to.is_none());
    }
}
pub(super) fn run(c: &Case) {
    let (route, key) = c.scenario.rsplit_once(':').unwrap();
    trial(c, route, false);
    if key == "token" {
        trial(c, route, true);
    }
}
