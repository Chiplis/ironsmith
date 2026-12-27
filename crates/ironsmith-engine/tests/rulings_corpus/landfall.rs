//! Probe entry triggers before target choice; separately exercise both legal
//! orders of a real subject trigger and a second controlled landfall trigger.
use super::*;
use ironsmith::{
    ChooseSpec, DecisionMaker, Effect, StackEntry, Subtype, Target, TriggerQueue, Until,
    continuous::Modification,
    decision::SelectFirstDecisionMaker,
    decisions::context::{BooleanContext, OrderContext, TargetsContext},
    effects::{ApplyContinuousEffect, MoveToZoneEffect},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    special_actions::{SpecialAction, perform},
};

fn fixture(types: &[CardType]) -> CardDefinition {
    let mut builder =
        CardDefinitionBuilder::new(CardId::new(), "Visitor").card_types(types.to_vec());
    if types.contains(&CardType::Creature) {
        builder = builder
            .subtypes(vec![Subtype::Plant])
            .power_toughness(PowerToughness::fixed(2, 2));
    }
    builder.build()
}

fn land(g: &mut GameState, owner: PlayerId) -> ObjectId {
    g.create_object_from_definition(&fixture(&[CardType::Land]), owner, Zone::Hand)
}

fn play(g: &mut GameState, id: ObjectId) -> ObjectId {
    let stable = g.object(id).unwrap().stable_id;
    perform(
        SpecialAction::PlayLand { card_id: id },
        g,
        A,
        &mut SelectFirstDecisionMaker,
    )
    .unwrap();
    let new = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(new).unwrap().zone, Zone::Battlefield);
    new
}

fn put(g: &mut GameState, id: ObjectId, tapped: bool, dm: &mut dyn DecisionMaker) -> ObjectId {
    let obj = g.object(id).unwrap();
    let stable = obj.stable_id;
    let owner = obj.owner;
    let mut movement =
        MoveToZoneEffect::new(ChooseSpec::SpecificObject(id), Zone::Battlefield, false);
    movement.enters_tapped = tapped;
    let source =
        g.create_object_from_definition(&fixture(&[CardType::Artifact]), owner, Zone::Battlefield);
    g.stack.push(StackEntry::ability(
        source,
        owner,
        vec![Effect::new(movement)],
    ));
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    let new = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(new).unwrap().zone, Zone::Battlefield);
    assert_eq!(g.controller_of(g.object(new).unwrap()), owner);
    new
}

fn count(g: &mut GameState, source: ObjectId) -> usize {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries
        .iter()
        .filter(|t| t.source == source && t.controller == A)
        .count()
}

struct Top(ObjectId, bool);
impl DecisionMaker for Top {
    fn decide_order(&mut self, _: &GameState, ctx: &OrderContext) -> Vec<ObjectId> {
        assert_eq!(ctx.player, A);
        assert_eq!(ctx.items.len(), 2);
        self.1 = true;
        let first = ctx
            .item_sources
            .iter()
            .position(|s| *s == Some(self.0))
            .unwrap();
        vec![ctx.items[first].0, ctx.items[1 - first].0]
    }
    fn decide_targets(&mut self, _: &GameState, ctx: &TargetsContext) -> Vec<Target> {
        ctx.requirements
            .iter()
            .flat_map(|r| r.legal_targets.iter().take(r.min_targets).cloned())
            .collect()
    }
}

fn order(g: &mut GameState, source: ObjectId) {
    // Supply each kind of target needed by the landfall subjects.
    let plant = fixture(&[CardType::Creature]);
    g.create_object_from_definition(&plant, A, Zone::Battlefield);
    g.create_object_from_definition(&plant, B, Zone::Battlefield);
    g.create_object_from_definition(&plant, A, Zone::Graveyard);
    let observer = CardDefinitionBuilder::new(CardId::new(), "Observer")
        .card_types(vec![CardType::Enchantment])
        .with_trigger(
            ironsmith::triggers::Trigger::enters_battlefield(
                ironsmith::ObjectFilter::land().controlled_by(ironsmith::PlayerFilter::You),
                None,
            ),
            vec![Effect::gain_life(1)],
        )
        .build();
    let witness = g.create_object_from_definition(&observer, A, Zone::Battlefield);
    let id = land(g, A);
    play(g, id);
    for (top, bottom) in [(source, witness), (witness, source)] {
        let mut state = g.clone();
        let mut dm = Top(top, false);
        put_triggers_on_stack_with_dm(&mut state, &mut TriggerQueue::new(), &mut dm).unwrap();
        assert!(dm.1, "controller must have a choice of order");
        assert_eq!(
            state.stack.iter().map(|e| e.object_id).collect::<Vec<_>>(),
            vec![bottom, top]
        );
        if top == witness {
            resolve_stack_entry_with(&mut state, &mut dm)
                .unwrap()
                .expect_complete();
            assert_eq!(state.player(A).unwrap().life, 21);
            assert_eq!(state.stack.len(), 1);
            assert_eq!(state.stack.last().unwrap().object_id, source);
        }
    }
}

struct Pay(bool);
impl DecisionMaker for Pay {
    fn decide_boolean(&mut self, _: &GameState, ctx: &BooleanContext) -> bool {
        self.0 && ctx.can_accept
    }
}
fn shock(c: &Case) {
    for (tapped, pay) in [(false, false), (false, true), (true, true), (true, false)] {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
        let entered = put(&mut g, id, tapped, &mut Pay(pay));
        assert_eq!(
            g.player(A).unwrap().life,
            if pay { 18 } else { 20 },
            "pay={pay}, tapped={tapped}"
        );
        assert_eq!(
            g.is_tapped(entered),
            tapped || !pay,
            "pay={pay}, tapped={tapped}"
        );
    }
}

fn bounce(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let stable = g.object(id).unwrap().stable_id;
    let new = play(&mut g, id);
    put_triggers_on_stack_with_dm(
        &mut g,
        &mut TriggerQueue::new(),
        &mut SelectFirstDecisionMaker,
    )
    .unwrap();
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.stack.last().unwrap().object_id, new);
    assert!(g.battlefield.contains(&new));
    resolve_stack_entry_with(&mut g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
    let back = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.player(A).unwrap().hand.contains(&back));
}

// The subtype and supertype filters used by search effects must distinguish
// the real dual land from a basic control sharing one of its subtypes.
fn dual(c: &Case, names: &str) {
    use ironsmith::{EffectContext, ObjectFilter, Supertype};
    let parse = |s: &str| match s {
        "Plains" => Subtype::Plains,
        "Island" => Subtype::Island,
        "Swamp" => Subtype::Swamp,
        "Mountain" => Subtype::Mountain,
        "Forest" => Subtype::Forest,
        _ => panic!("not a basic land type"),
    };
    let (a, b) = names.split_once(',').unwrap();
    let mut g = game();
    let probe = CardDefinitionBuilder::new(CardId::new(), "Basic control")
        .card_types(vec![CardType::Land])
        .subtypes(vec![parse(a)])
        .supertypes(vec![Supertype::Basic])
        .build();
    let basic = g.create_object_from_definition(&probe, A, Zone::Battlefield);
    let subject = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let choose = |f| {
        ironsmith::effects::helpers::resolve_objects_from_spec(
            &g,
            &ChooseSpec::All(f),
            &EffectContext::new_default(subject, A),
        )
        .unwrap()
    };
    assert_eq!(
        choose(ObjectFilter::land().with_supertype(Supertype::Basic)),
        vec![basic]
    );
    assert_eq!(choose(ObjectFilter::land().nonbasic()), vec![subject]);
    let both = choose(ObjectFilter::land().with_subtype(parse(a)));
    assert!(both.contains(&basic) && both.contains(&subject));
    assert_eq!(
        choose(ObjectFilter::land().with_subtype(parse(b))),
        vec![subject]
    );
}

fn setup(g: &mut GameState, c: &Case, zone: Zone) -> ObjectId {
    let source = g.create_object_from_definition(&c.def, A, zone);
    if c.name == "Down in the Valley" {
        // This Saga only acquires landfall after chapter II has resolved.
        // Set up its lore count and resolve the actual compiled chapter.
        g.add_counters(source, CounterType::Lore, 2);
        let ironsmith::AbilityKind::Triggered(chapter) = &c.def.abilities[1].kind else {
            panic!("chapter II must be a trigger")
        };
        g.stack
            .push(StackEntry::ability(source, A, chapter.effects.clone()));
        resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
            .unwrap()
            .expect_complete();
        g.refresh_continuous_state().unwrap();
    }
    source
}

pub(super) fn run(c: &Case) {
    let mut g = game();
    let zone = if c.scenario.starts_with("grave_") {
        Zone::Graveyard
    } else {
        Zone::Battlefield
    };
    match c.scenario.as_str() {
        key if key.starts_with("dual:") => dual(c, &key[5..]),
        "shock" => shock(c),
        "bounce" => bounce(c),
        "constellation" => {
            let source = setup(&mut g, c, zone);
            for (types, owner, expected) in [
                (vec![CardType::Enchantment], A, 1),
                (vec![CardType::Enchantment, CardType::Creature], A, 1),
                (vec![CardType::Enchantment], B, 0),
                (vec![CardType::Artifact], A, 0),
            ] {
                let mut state = g.clone();
                let id = state.create_object_from_definition(&fixture(&types), owner, Zone::Hand);
                put(&mut state, id, false, &mut SelectFirstDecisionMaker);
                assert_eq!(
                    count(&mut state, source),
                    expected,
                    "types={types:?} owner={owner:?}"
                );
            }
        }
        "order" => {
            let source = setup(&mut g, c, zone);
            if c.def.card.card_types.contains(&CardType::Planeswalker) {
                g.add_counters(source, CounterType::Loyalty, 3);
            }
            if c.name == "Mossborn Hydra" {
                g.add_counters(source, CounterType::PlusOnePlusOne, 1);
            }
            order(&mut g, source);
        }
        "entry" | "grave_entry" => {
            let source = setup(&mut g, c, zone);
            for (owner, expected) in [(A, 1), (B, 0)] {
                let mut state = g.clone();
                let id = land(&mut state, owner);
                put(&mut state, id, false, &mut SelectFirstDecisionMaker);
                assert_eq!(
                    count(&mut state, source),
                    expected,
                    "effect entry, owner={owner:?}"
                );
            }
            let id = land(&mut g, A);
            play(&mut g, id);
            assert_eq!(count(&mut g, source), 1, "land play");
        }
        "change" | "grave_change" => {
            let source = setup(&mut g, c, zone);
            let obj = creature(&mut g, "Existing creature", 2, 2);
            let effect = ApplyContinuousEffect::with_spec(
                ChooseSpec::SpecificObject(obj),
                Modification::AddCardTypes(vec![CardType::Land]),
                Until::EndOfTurn,
            );
            g.stack
                .push(StackEntry::ability(obj, A, vec![Effect::new(effect)]));
            resolve_stack_entry_with(&mut g, &mut SelectFirstDecisionMaker)
                .unwrap()
                .expect_complete();
            assert!(g.current_card_types(obj).unwrap().contains(&CardType::Land));
            assert_eq!(count(&mut g, source), 0, "type change");
            let id = land(&mut g, A);
            play(&mut g, id);
            assert_eq!(count(&mut g, source), 1, "actual land entry");
        }
        _ => panic!("unknown landfall scenario"),
    }
}
