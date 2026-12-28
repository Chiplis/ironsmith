//! Exercise devour during entry and sacrifices from ordinary triggered abilities.
use super::*;
use ironsmith::{
    CardType::*,
    ChooseSpec, DecisionMaker, Effect, ManaSymbol, ObjectFilter, SelectObjectsContext, StackEntry,
    StaticAbility, Step, Subtype, Supertype, Target, TriggerQueue,
    decisions::context::{BooleanContext, TargetsContext},
    effects::MoveToZoneEffect,
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct Pick {
    yes: bool,
    expected: Vec<ObjectId>,
    seen: Vec<(PlayerId, Vec<ObjectId>)>,
    joint: bool,
    pick: Option<ObjectId>,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.yes && c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let ids: Vec<_> = c
            .candidates
            .iter()
            .filter(|i| i.legal)
            .map(|i| i.id)
            .collect();
        if self.joint {
            for (_, prev) in &self.seen {
                assert!(
                    prev.iter().all(|i| g.battlefield.contains(i)),
                    "sacrificed before both players chose"
                );
            }
        }
        self.seen.push((c.player, ids.clone()));
        if let Some(i) = self.pick {
            assert!(ids.contains(&i));
            return vec![i];
        }
        if !self.expected.is_empty() {
            assert_eq!(
                ids.len(),
                self.expected.len(),
                "unexpected eligible permanents: {ids:?}"
            );
            assert!(self.expected.iter().all(|i| ids.contains(i)));
            if self.yes {
                return self.expected.clone();
            }
            return vec![];
        }
        ids.into_iter()
            .take(if self.yes {
                c.max.unwrap_or(c.min)
            } else {
                c.min
            })
            .collect()
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        c.requirements
            .iter()
            .flat_map(|r| {
                if r.legal_targets.contains(&Target::Player(B)) {
                    vec![Target::Player(B)]
                } else {
                    r.legal_targets
                        .iter()
                        .copied()
                        .take(r.min_targets)
                        .collect()
                }
            })
            .collect()
    }
}
fn body(name: &str) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(2, 4))
        .build()
}
fn resolve(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn move_all(src: ObjectId) -> StackEntry {
    StackEntry::ability(
        src,
        A,
        vec![Effect::new(MoveToZoneEffect::new(
            ChooseSpec::All(ObjectFilter::default().in_zone(Zone::Hand)),
            Zone::Battlefield,
            false,
        ))],
    )
}
fn enter(g: &mut GameState, c: &Case, dm: &mut Pick) -> ObjectId {
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let key = g.object(id).unwrap().stable_id;
    g.push_to_stack(StackEntry::new(id, A));
    resolve(g, dm);
    let src = g.find_object_by_stable_id(key).unwrap();
    assert!(g.battlefield.contains(&src));
    src
}
fn queue(g: &mut GameState, dm: &mut Pick, step: Option<Step>) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    if let Some(s) = step {
        g.turn.phase = if s == Step::Upkeep {
            Phase::Beginning
        } else {
            Phase::Ending
        };
        g.turn.step = Some(s);
        ironsmith::generate_and_queue_step_triggers(g, &mut q);
    }
    assert!(!q.entries.is_empty());
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
    assert!(!g.stack.is_empty());
}
fn material(c: &Case) -> CardDefinition {
    let b = CardDefinitionBuilder::new(CardId::new(), "Material");
    match c.name.as_str() {
        "Caprichrome" => b.card_types(vec![Artifact]).build(),
        "Famished Worldsire" => b.card_types(vec![Land]).build(),
        "Feasting Hobbit" => b
            .card_types(vec![Artifact])
            .subtypes(vec![Subtype::Food])
            .build(),
        _ => body("Material"),
    }
}
fn quality(c: &Case) {
    for cast in [true, false] {
        for count in [0, 2] {
            let mut g = game();
            let d = material(c);
            let one = g.create_object_from_definition(&d, A, Zone::Battlefield);
            let other = if c.name == "Devouring Hellion" {
                CardDefinitionBuilder::new(CardId::new(), "Walker")
                    .card_types(vec![Planeswalker])
                    .loyalty(3)
                    .build()
            } else {
                d.clone()
            };
            let two = g.create_object_from_definition(&other, A, Zone::Battlefield);
            let opponent = g.create_object_from_definition(&d, B, Zone::Battlefield);
            let wrong = if c.name == "Devouring Hellion" || c.name == "Feasting Hobbit" {
                CardDefinitionBuilder::new(CardId::new(), "Stone")
                    .card_types(vec![Artifact])
                    .build()
            } else {
                body("Animal")
            };
            let decoy = g.create_object_from_definition(&wrong, A, Zone::Battlefield);
            let id = g.create_object_from_definition(
                &c.def,
                A,
                if cast { Zone::Stack } else { Zone::Hand },
            );
            let key = g.object(id).unwrap().stable_id;
            let mut dm = Pick {
                yes: count != 0,
                expected: vec![one, two],
                ..Default::default()
            };
            g.push_to_stack(if cast {
                StackEntry::new(id, A)
            } else {
                move_all(decoy)
            });
            assert!(g.battlefield.contains(&one) && g.battlefield.contains(&two));
            resolve(&mut g, &mut dm);
            assert!(g.stack.is_empty());
            let src = g.find_object_by_stable_id(key).unwrap();
            assert!(g.battlefield.contains(&src));
            let scale = match c.name.as_str() {
                "Caprichrome" => 1,
                "Devouring Hellion" => 2,
                _ => 3,
            };
            assert_eq!(g.counter_count(src, PLUS), count * scale);
            for i in [one, two] {
                assert_eq!(g.battlefield.contains(&i), count == 0)
            }
            assert_eq!(g.player(A).unwrap().graveyard.len(), count as usize);
            assert!(g.battlefield.contains(&opponent) && g.battlefield.contains(&decoy));
        }
    }
}
fn concurrent(c: &Case) {
    for reverse in [true, false] {
        let mut g = game();
        let d = material(c);
        let prior = g.create_object_from_definition(&d, A, Zone::Battlefield);
        let mut defs = [d, c.def.clone()];
        if reverse {
            defs.reverse()
        }
        let keys = defs.map(|d| {
            let i = g.create_object_from_definition(&d, A, Zone::Hand);
            g.object(i).unwrap().stable_id
        });
        let mut dm = Pick {
            yes: true,
            expected: vec![prior],
            ..Default::default()
        };
        g.push_to_stack(move_all(prior));
        resolve(&mut g, &mut dm);
        let [a, b] = keys.map(|k| g.find_object_by_stable_id(k).unwrap());
        let (src, other) = if reverse { (a, b) } else { (b, a) };
        assert!(g.battlefield.contains(&src) && g.battlefield.contains(&other));
        assert!(!g.battlefield.contains(&prior));
        assert_eq!(g.counter_count(other, PLUS), 0);
        let n = match c.name.as_str() {
            "Ravenous Tyrannosaurus" | "Ravenous Gigantotherium" => 3,
            "Devouring Hellion" => 2,
            _ => 1,
        };
        assert_eq!(g.counter_count(src, PLUS), n);
    }
}
fn history(c: &Case) {
    for eat in [false, true] {
        let mut g = game();
        let food = creature(&mut g, "Ordinary", 2, 5);
        let mut dm = Pick {
            yes: eat,
            expected: vec![food],
            ..Default::default()
        };
        if c.name == "Voracious Dragon" {
            let gob = CardDefinitionBuilder::new(CardId::new(), "Witness")
                .card_types(vec![Creature])
                .subtypes(vec![Subtype::Goblin])
                .power_toughness(PowerToughness::fixed(1, 1))
                .build();
            dm.expected
                .push(g.create_object_from_definition(&gob, A, Zone::Battlefield));
        }
        let witness = g.create_object_from_definition(&body("Other"), B, Zone::Battlefield);
        let src = enter(&mut g, c, &mut dm);
        assert_eq!(
            g.counter_count(src, PLUS),
            if eat { dm.expected.len() as u32 } else { 0 }
        );
        assert!(
            dm.expected
                .iter()
                .all(|id| g.battlefield.contains(id) != eat)
        );
        dm.expected.clear();
        match c.name.as_str() {
            "Hellkite Hatchling" => {
                if eat {
                    g.remove_counters(src, PLUS, 1, None, None).unwrap();
                } else {
                    g.add_counters(src, PLUS, 1).unwrap();
                }
                g.refresh_continuous_state().unwrap();
                for ability in [StaticAbility::flying(), StaticAbility::trample()] {
                    assert_eq!(g.object_has_ability(src, &ability), eat);
                }
            }
            "Caldera Hellion" => {
                queue(&mut g, &mut dm, None);
                resolve(&mut g, &mut dm);
                assert_eq!(g.damage_on(src), 3);
                assert_eq!(g.damage_on(witness), 3);
                ironsmith::apply_state_based_actions(&mut g).unwrap();
                assert_eq!(g.battlefield.contains(&src), eat);
            }
            _ => {
                queue(&mut g, &mut dm, None);
                resolve(&mut g, &mut dm);
                assert_eq!(g.player(B).unwrap().life, if eat { 18 } else { 20 });
            }
        }
    }
}
fn tokens(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let mut dm = Pick {
        yes: true,
        ..Default::default()
    };
    let pest = c.name == "Ribtruss Roaster";
    queue(
        &mut g,
        &mut dm,
        Some(if pest { Step::End } else { Step::Upkeep }),
    );
    assert_eq!(g.stack.len(), 1);
    if c.name == "Dragon Broodmother" {
        dm.expected.push(src);
        resolve(&mut g, &mut dm);
        assert!(!g.battlefield.contains(&src));
        assert_eq!(g.battlefield.len(), 1);
        let token = g.battlefield[0];
        assert!(g.current_has_subtype(token, Subtype::Dragon));
        assert_eq!(g.counter_count(token, PLUS), 2);
    } else {
        g.add_counters(src, PLUS, 3).unwrap();
        if pest {
            g.move_object_by_effect(src, Zone::Exile).unwrap();
        }
        resolve(&mut g, &mut dm);
        let sub = if pest {
            Subtype::Pest
        } else {
            Subtype::Saproling
        };
        assert_eq!(
            g.battlefield
                .iter()
                .filter(|&&i| g.current_has_subtype(i, sub))
                .count(),
            3
        );
    }
}
fn unpaid(c: &Case) {
    let mut g = game();
    let source = creature(&mut g, "Returner", 2, 2);
    for _ in 0..4 {
        g.create_object_from_definition(&body("Library"), A, Zone::Library);
    }
    let old = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let key = g.object(old).unwrap().stable_id;
    g.push_to_stack(move_all(source));
    let mut dm = Pick::default();
    resolve(&mut g, &mut dm);
    let src = g.find_object_by_stable_id(key).unwrap();
    assert!(g.battlefield.contains(&src));
    queue(&mut g, &mut dm, None);
    assert!(g.battlefield.contains(&src));
    for _ in 0..3 {
        if !g.stack.is_empty() {
            resolve(&mut g, &mut dm);
        }
    }
    assert!(g.stack.is_empty());
    assert!(
        g.player(A)
            .unwrap()
            .graveyard
            .contains(&g.find_object_by_stable_id(key).unwrap())
    );
}
fn unless(c: &Case) {
    for (supply, pay) in [(true, true), (true, false), (false, true)] {
        let mut g = game();
        let mut dm = Pick::default();
        let n = c.name.as_str();
        let upkeep = matches!(
            n,
            "Barrow Ghoul" | "Circling Vultures" | "Peacekeeper" | "Pendrell Mists"
        );
        let src = if upkeep {
            let i = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            if n == "Pendrell Mists" {
                creature(&mut g, "Taxed", 1, 1)
            } else {
                i
            }
        } else {
            enter(&mut g, c, &mut dm)
        };
        queue(&mut g, &mut dm, upkeep.then_some(Step::Upkeep));
        assert_eq!(g.stack.len(), 1);
        assert!(g.battlefield.contains(&src));
        assert!(dm.seen.is_empty(), "sacrifice chosen before resolution");
        let mana = matches!(n, "Peacekeeper" | "Pendrell Mists");
        let mut resources = Vec::new();
        if supply {
            if mana {
                g.player_mut(A)
                    .unwrap()
                    .mana_pool
                    .add(ManaSymbol::White, if n == "Peacekeeper" { 2 } else { 1 });
            } else {
                let land = CardDefinitionBuilder::new(CardId::new(), "Wood")
                    .card_types(vec![Land])
                    .supertypes(vec![Supertype::Basic])
                    .subtypes(vec![if n == "Mold Demon" {
                        Subtype::Swamp
                    } else {
                        Subtype::Forest
                    }])
                    .build();
                let (d, z, to, count) = match n {
                    "Hecatomb" => (body("Offering"), Zone::Battlefield, Zone::Graveyard, 4),
                    "Mold Demon" => (land, Zone::Battlefield, Zone::Graveyard, 2),
                    "Rogue Elephant" => (land, Zone::Battlefield, Zone::Graveyard, 1),
                    "Harvest Wurm" => (land, Zone::Graveyard, Zone::Hand, 1),
                    "Fallow Wurm" => (land, Zone::Hand, Zone::Graveyard, 1),
                    "Hidden Horror" => (body("Offering"), Zone::Hand, Zone::Graveyard, 1),
                    "Wormfang Drake" => (body("Offering"), Zone::Battlefield, Zone::Exile, 1),
                    _ => (body("Offering"), Zone::Graveyard, Zone::Exile, 1),
                };
                for _ in 0..count {
                    let i = g.create_object_from_definition(&d, A, z);
                    resources.push((g.object(i).unwrap().stable_id, z, to));
                }
            }
        }
        dm.yes = pay;
        resolve(&mut g, &mut dm);
        assert_eq!(
            g.battlefield.contains(&src),
            supply && pay,
            "supplied={supply} accepted={pay}"
        );
        for (key, from, to) in resources {
            let i = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(g.object(i).unwrap().zone, if pay { to } else { from });
        }
        if supply && mana {
            assert_eq!(g.player(A).unwrap().mana_pool.total() == 0, pay);
        }
    }
}
fn flesh(c: &Case) {
    let mut g = game();
    let own = creature(&mut g, "Own", 1, 3);
    let one = g.create_object_from_definition(&body("Chosen"), B, Zone::Battlefield);
    let two = g.create_object_from_definition(&body("Other"), B, Zone::Battlefield);
    let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(spell, A).with_targets(vec![Target::Player(B)]));
    g.add_counters(one, PLUS, 2).unwrap();
    let mut dm = Pick {
        yes: true,
        pick: Some(one),
        ..Default::default()
    };
    resolve(&mut g, &mut dm);
    assert_eq!(dm.seen.len(), 1);
    assert_eq!(dm.seen[0].0, B);
    assert_eq!(dm.seen[0].1.len(), 2);
    assert!(dm.seen[0].1.contains(&two));
    assert!(g.battlefield.contains(&own) && g.battlefield.contains(&two));
    assert!(!g.battlefield.contains(&one));
    assert_eq!(g.player(B).unwrap().life, 26);
}
fn joint(c: &Case) {
    let n = if c.name == "Accursed Marauder" { 1 } else { 2 };
    for active in [A, B] {
        let mut g = game();
        g.turn.active_player = active;
        for p in [A, B] {
            for _ in 0..=n {
                g.create_object_from_definition(&body("Offering"), p, Zone::Battlefield);
            }
        }
        let mut dm = Pick::default();
        enter(&mut g, c, &mut dm);
        queue(&mut g, &mut dm, None);
        dm.joint = true;
        resolve(&mut g, &mut dm);
        let order: Vec<_> = dm.seen.iter().map(|x| x.0).collect();
        assert_eq!(order, if active == A { vec![A, B] } else { vec![B, A] });
        for p in [A, B] {
            assert_eq!(g.player(p).unwrap().graveyard.len(), n);
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "quality" => quality(c),
        "concurrent" => concurrent(c),
        "history" => history(c),
        "tokens" => tokens(c),
        "unpaid" => unpaid(c),
        "unless" => unless(c),
        "flesh" => flesh(c),
        "joint" => joint(c),
        "exploit" => exploit(c),
        _ => unreachable!(),
    }
}
fn exploit(c: &Case) {
    use ironsmith::{Ability, TotalCost};
    let mut g = game();
    let rock = CardDefinitionBuilder::new(CardId::new(), "Source")
        .card_types(vec![Artifact])
        .with_ability(Ability::mana(TotalCost::free(), vec![ManaSymbol::Red]))
        .build();
    let mana = g.create_object_from_definition(&rock, A, Zone::Battlefield);
    let mut dm = Pick::default();
    ironsmith::special_actions::perform_activate_mana_ability(&mut g, A, mana, 0, &mut dm).unwrap();
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
    let mut d = body("Volunteer");
    d.abilities.push(Ability::static_ability(
        StaticAbility::enters_with_counters(PLUS, 2),
    ));
    let old = g.create_object_from_definition(&d, A, Zone::Stack);
    let key = g.object(old).unwrap().stable_id;
    g.push_to_stack(StackEntry::new(old, A));
    resolve(&mut g, &mut dm);
    let victim = g.find_object_by_stable_id(key).unwrap();
    assert_eq!(g.counter_count(victim, PLUS), 2);
    assert!(g.stack.is_empty());
    // A nonmana activated ability on the stack is the only valid target.
    g.push_to_stack(StackEntry::ability(mana, A, vec![Effect::gain_life(1)]));
    let target = g.stack[0].target_id();
    enter(&mut g, c, &mut dm);
    queue(&mut g, &mut dm, None);
    assert_eq!(g.stack.len(), 2);
    assert!(g.stack[1].targets.is_empty());
    dm.yes = true;
    dm.pick = Some(victim);
    resolve(&mut g, &mut dm);
    assert!(!g.battlefield.contains(&victim));
    queue(&mut g, &mut dm, None);
    assert_eq!(g.stack.len(), 2);
    assert_eq!(g.stack[1].targets, vec![Target::Object(target)]);
    resolve(&mut g, &mut dm);
    assert!(g.stack.is_empty());
    assert_eq!(g.player(A).unwrap().life, 20);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
}
