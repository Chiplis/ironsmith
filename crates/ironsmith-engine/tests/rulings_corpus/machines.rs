//! Separate animation, base P/T changes and actual crew events.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    Ability, AbilityKind, AttackTarget, ChooseSpec, CombatState, DecisionMaker, Effect,
    EffectContext, EffectExecutor, LegalAction, ManaCost, SelectObjectsContext, StackEntry,
    StaticAbility, Step, Subtype, Supertype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer},
    decision::SelectFirstDecisionMaker as First,
    effects::{CreateTokenCopyEffect, MoveToZoneEffect, TurnFaceUpEffect},
    game_loop::{
        generate_and_queue_step_triggers, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    rules::state_based::apply_state_based_actions_with,
    static_abilities::StaticAbilityId as K,
    turn::execute_cleanup_step,
};
const P: CounterType = CounterType::PlusOnePlusOne;
const L: CounterType = CounterType::Loyalty;
const CH: CounterType = CounterType::Charge;
fn named(name: &str, route: &str) -> CardDefinition {
    subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn put(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, A, Zone::Battlefield)
}
fn vehicle(g: &mut GameState) -> ObjectId {
    put(g, &named("Renegade Freighter", "renegade-freighter"))
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn effect(g: &mut GameState, e: Effect) {
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(src, A, vec![e]));
    resolve(g)
}
fn drain(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, q: &mut TriggerQueue) {
    put_triggers_on_stack_with_dm(g, q, &mut First).unwrap();
}
fn step(g: &mut GameState, end: bool) {
    g.turn.phase = if end { Phase::Ending } else { Phase::Combat };
    g.turn.step = Some(if end { Step::End } else { Step::BeginCombat });
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    stack(g, &mut q);
}
fn sba(g: &mut GameState) {
    apply_state_based_actions_with(g, &mut First).unwrap();
}
fn pt(g: &GameState, id: ObjectId) -> (i32, i32) {
    (
        g.current_power(id).unwrap(),
        g.current_toughness(id).unwrap(),
    )
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn set(g: &mut GameState, x: ObjectId, n: i32) {
    change(
        g,
        x,
        Modification::SetPowerToughness {
            power: n.into(),
            toughness: n.into(),
            sublayer: PtSublayer::Setting,
        },
    );
}
fn attack(g: &mut GameState, x: ObjectId) {
    assert!(g.current_is_creature(x));
    assert!(!ironsmith::can_attack(g.object(x).unwrap(), g));
    g.remove_summoning_sickness(x);
    assert!(ironsmith::can_attack(g.object(x).unwrap(), g));
}
fn activate(g: &mut GameState, id: ObjectId, n: usize) {
    let i = g
        .current_abilities(id)
        .unwrap()
        .iter()
        .enumerate()
        .filter(|(_, a)| matches!(&a.kind, AbilityKind::Activated(_)))
        .nth(n)
        .unwrap()
        .0;
    g.turn.priority_player = Some(A);
    let a = LegalAction::ActivateAbility {
        source: id,
        ability_index: i,
    };
    assert!(
        ironsmith::compute_legal_actions(g, A).unwrap().contains(&a),
        "action unavailable {a:?}"
    );
    act(g, A, a, &mut First).unwrap();
    assert_eq!(g.stack.last().unwrap().object_id, id);
}
struct Pilot(ObjectId);
impl DecisionMaker for Pilot {
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        assert!(c.candidates.iter().any(|x| x.id == self.0 && x.legal));
        vec![self.0]
    }
}
fn crew(g: &mut GameState, x: ObjectId, pilot: ObjectId) {
    let i=g.current_abilities(x).unwrap().iter().position(|a|matches!(&a.kind,AbilityKind::Activated(act) if act.mana_cost.costs().iter().any(|cost|cost.effect_ref().is_some_and(|e|e.downcast_ref::<ironsmith::effects::CrewCostEffect>().is_some())))).unwrap();
    g.turn.priority_player = Some(A);
    act(
        g,
        A,
        LegalAction::ActivateAbility {
            source: x,
            ability_index: i,
        },
        &mut Pilot(pilot),
    )
    .unwrap();
    assert!(g.is_tapped(pilot));
}
// Vehicle-level crew events are completed only on the trigger-aware
// resolution path. Passing priority also preserves the ability's cost tags.
fn resolve_crew(g: &mut GameState) -> TriggerQueue {
    use ironsmith::{
        PriorityLoopState, PriorityResponse, game_loop::apply_priority_response_with_dm,
    };
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    g.turn.priority_player = Some(A);
    for _ in 0..g.players_in_game() {
        apply_priority_response_with_dm(
            g,
            &mut q,
            &mut state,
            &PriorityResponse::PriorityAction(LegalAction::PassPriority),
            &mut First,
        )
        .unwrap();
    }
    g.refresh_continuous_state().unwrap();
    q
}
fn drive(g: &mut GameState, x: ObjectId) {
    let pilot = creature(g, "Driver", 8, 8);
    crew(g, x, pilot);
    let mut q = resolve_crew(g);
    stack(g, &mut q);
    assert!(g.current_is_creature(x));
}
fn walker(g: &mut GameState, c: &Case) -> ObjectId {
    let id = put(g, &c.def);
    g.add_counters(id, L, 10);
    id
}
fn probe(body: bool) -> CardDefinition {
    let mut d = CardDefinitionBuilder::new(CardId::new(), "Prototype")
        .card_types(if body {
            vec![CardType::Artifact, CardType::Creature]
        } else {
            vec![CardType::Artifact, CardType::Enchantment]
        })
        .mana_cost(ManaCost::from_generic(2))
        .supertypes(vec![Supertype::Legendary])
        .subtypes(if body {
            vec![Subtype::Elf, Subtype::Treasure]
        } else {
            vec![Subtype::Treasure]
        })
        .with_ability(Ability::static_ability(StaticAbility::deathtouch()));
    if body {
        d = d.power_toughness(PowerToughness::fixed(1, 2));
    }
    d.build()
}
fn apply(g: &mut GameState, c: &Case, x: ObjectId) {
    let name = c.name.as_str();
    match name {
        "Does Machines"
        | "Synthesizer Labship"
        | "Workshop Elders"
        | "Pizza Face, Gastromancer" => {
            let id = put(g, &c.def);
            if name == "Does Machines" {
                g.set_class_level(id, 3);
            }
            if name == "Synthesizer Labship" {
                g.add_counters(id, CH, 2);
            }
            let end = name.starts_with("Pizza");
            if end {
                let y = creature(g, "Departing", 1, 1);
                g.move_object_by_effect(y, Zone::Graveyard).unwrap();
            }
            g.refresh_continuous_state().unwrap();
            step(g, end);
        }
        "Depthshaker Titan" | "Kenku Artificer" | "Skilled Animator" | "Unctus's Retrofitter" => {
            let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
            effect(
                g,
                Effect::new(MoveToZoneEffect::new(
                    ChooseSpec::SpecificObject(id),
                    Zone::Battlefield,
                    false,
                )),
            );
            let mut q = drain(g);
            stack(g, &mut q);
        }
        "Donatello, Mutant Mechanic" | "The Mechanist, Aerial Artisan" | "Mech Hangar" => {
            let id = put(g, &c.def);
            g.remove_summoning_sickness(id);
            let n = if name == "Mech Hangar" {
                fund(g, "3");
                2
            } else {
                0
            };
            activate(g, id, n);
        }
        "Tezzeret the Schemer" | "Tezzeret, Cruel Captain" => {
            let id = walker(g, c);
            activate(g, id, 2);
            resolve(g);
            step(g, false);
        }
        "Tezzeret, Cruel Machinist"
        | "Tezzeret, Agent of Bolas"
        | "Tezzeret, Betrayer of Flesh"
        | "Tezzeret the Seeker"
        | "Vronos, Masked Inquisitor" => {
            let src = walker(g, c);
            activate(
                g,
                src,
                if matches!(name, "Tezzeret the Seeker" | "Vronos, Masked Inquisitor") {
                    2
                } else {
                    1
                },
            );
        }
        "March of the Machines" => {
            put(g, &c.def);
            g.refresh_continuous_state().unwrap();
            return;
        }
        "Mobilizer Mech" => {
            let src = put(g, &c.def);
            drive(g, src);
        }
        "Behind the Mask" | "Suit Up" | "Lifecraft Awakening" => {
            if name == "Suit Up" {
                g.create_object_from_definition(&probe(false), A, Zone::Library);
            }
            let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let mut e = StackEntry::new(id, A).with_targets(vec![Target::Object(x)]);
            if name == "Lifecraft Awakening" {
                e.x_value = Some(if c.id == 38757 { 0 } else { 3 });
                g.object_mut(id).unwrap().x_value = e.x_value;
            }
            g.push_to_stack(e);
        }
        _ => {
            let aura = put(g, &c.def);
            assert!(g.attach_object_to_target(aura, AttachmentTarget::Object(x)));
            g.refresh_continuous_state().unwrap();
            return;
        }
    }
    if name != "Tezzeret the Seeker" {
        assert!(
            g.stack.last().unwrap().targets.contains(&Target::Object(x)),
            "wrong artifact selected"
        );
    }
    resolve(g);
}
fn artifact(c: &Case, k: &str) {
    let mut g = game();
    let body = matches!(k, "modify" | "overwrite" | "lose");
    let d = probe(body);
    let x = if c.name.starts_with("The Mechanist") {
        g.create_token_object_from_definition(&d, A, Zone::Battlefield)
    } else {
        put(&mut g, &d)
    };
    if k == "sick" {
        // Directly seeded permanents lack the turn-of-entry marker.
        g.set_summoning_sick(x);
    }
    if k == "overwrite" {
        set(&mut g, x, 8);
        assert_eq!(pt(&g, x), (8, 8));
    }
    if k == "modify" {
        g.add_counters(x, P, 1);
        change(
            &mut g,
            x,
            Modification::ModifyPowerToughness {
                power: 2,
                toughness: 1,
            },
        );
        assert_eq!(pt(&g, x), (4, 4));
    }
    let y = if k == "all" {
        Some(vehicle(&mut g))
    } else {
        None
    };
    apply(&mut g, c, x);
    assert!(g.current_is_creature(x));
    assert!(
        g.current_card_types(x)
            .unwrap()
            .contains(&CardType::Artifact)
    );
    let base = match c.name.as_str() {
        "Synthesizer Labship" => (2, 2),
        "The Mechanist, Aerial Artisan" => (3, 1),
        "Unctus's Retrofitter" => (4, 4),
        "Zoetic Glyph" => (5, 4),
        _ => (5, 5),
    };
    match k {
        "sick" => attack(&mut g, x),
        "retain" => {
            assert!(g.current_has_static_ability_id(x, K::Deathtouch));
            assert!(g.current_subtypes(x).unwrap().contains(&Subtype::Treasure));
        }
        "types" | "lose" => {
            assert!(g.current_has_supertype(x, Supertype::Legendary));
            let types = g.current_subtypes(x).unwrap();
            assert!(types.contains(&Subtype::Treasure));
            if k == "lose" {
                assert!(!types.contains(&Subtype::Elf) && types.contains(&Subtype::Construct));
            } else {
                assert!(
                    g.current_card_types(x)
                        .unwrap()
                        .contains(&CardType::Enchantment)
                );
            }
        }
        "modify" => {
            assert_eq!(pt(&g, x), (base.0 + 3, base.1 + 2));
            change(
                &mut g,
                x,
                Modification::ModifyPowerToughness {
                    power: 1,
                    toughness: 2,
                },
            );
            assert_eq!(pt(&g, x), (base.0 + 4, base.1 + 4));
        }
        "overwrite" => {
            assert_eq!(pt(&g, x), base);
            set(&mut g, x, 10);
            assert_eq!(pt(&g, x), (10, 10));
        }
        "all" => {
            assert_eq!(pt(&g, x), (5, 5));
            let y = y.unwrap();
            assert!(g.current_is_creature(y));
            assert_eq!(pt(&g, y), (5, 5));
        }
        "zero" => {
            let stable = g.object(x).unwrap().stable_id;
            assert_eq!(pt(&g, x), (0, 0));
            sba(&mut g);
            assert!(
                g.player(A)
                    .unwrap()
                    .graveyard
                    .contains(&g.find_object_by_stable_id(stable).unwrap())
            );
        }
        "permanent" | "expiry" => {
            let expected = pt(&g, x);
            execute_cleanup_step(&mut g);
            g.next_turn();
            g.refresh_continuous_state().unwrap();
            assert!(g.current_is_creature(x));
            assert_eq!(pt(&g, x), expected);
            g.next_turn();
            g.refresh_continuous_state().unwrap();
            assert_eq!(g.current_is_creature(x), k == "permanent");
        }
        _ => unreachable!(),
    }
}
fn attach(c: &Case, k: &str) {
    if k == "equip" {
        let mut g = game();
        let x = put(&mut g, &named("Bonesplitter", "bonesplitter"));
        let y = creature(&mut g, "Holder", 1, 3);
        assert!(g.attach_object_to_target(x, AttachmentTarget::Object(y)));
        apply(&mut g, c, x);
        assert!(
            g.current_is_creature(x)
                && g.current_subtypes(x).unwrap().contains(&Subtype::Equipment)
        );
        sba(&mut g);
        assert!(g.object(x).unwrap().attached_to.is_none());
        let mut ctx = EffectContext::new_default(x, A);
        ironsmith::effects::AttachToEffect::new(ChooseSpec::SpecificObject(y))
            .execute(&mut g, &mut ctx)
            .unwrap();
        assert!(g.object(x).unwrap().attached_to.is_none());
    } else {
        for drove in [false, true] {
            let mut g = game();
            let x = vehicle(&mut g);
            let aura = put(&mut g, &c.def);
            assert!(g.attach_object_to_target(aura, AttachmentTarget::Object(x)));
            g.refresh_continuous_state().unwrap();
            if drove {
                drive(&mut g, x);
            }
            g.remove_summoning_sickness(x);
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            let mut combat = CombatState::default();
            ironsmith::combat_state::declare_attackers(
                &mut g,
                &mut combat,
                vec![(x, AttackTarget::Player(B))],
            )
            .unwrap();
            g.combat = Some(combat);
            g.move_object_by_effect(aura, Zone::Graveyard).unwrap();
            g.refresh_continuous_state().unwrap();
            sba(&mut g);
            assert_eq!(g.current_is_creature(x), drove);
            assert_eq!(
                g.combat
                    .as_ref()
                    .unwrap()
                    .attackers
                    .iter()
                    .any(|a| a.creature == x),
                drove
            );
        }
    }
}
fn transform(c: &Case, k: &str, station: bool) {
    let mut g = game();
    let x = if station {
        put(&mut g, &named("Synthesizer Labship", "synthesizer-labship"))
    } else {
        vehicle(&mut g)
    };
    assert!(!g.current_is_creature(x));
    apply(&mut g, c, x);
    if k == "counters" {
        assert!(!g.current_is_creature(x));
        assert_eq!(g.counter_count(x, P), 3);
        drive(&mut g, x);
        assert_eq!(pt(&g, x), (7, 6));
        execute_cleanup_step(&mut g);
        g.refresh_continuous_state().unwrap();
        assert!(!g.current_is_creature(x));
        assert_eq!(g.counter_count(x, P), 3);
        return;
    }
    assert!(g.current_is_creature(x));
    assert!(
        !g.turn_store
            .turn_history
            .crew_abilities_resolved_this_turn
            .contains(&x)
    );
    let expected = match c.name.as_str() {
        "Tezzeret's Touch" | "Tezzeret the Schemer" => (5, 5),
        "Mobilizer Mech" | "Tezzeret, Betrayer of Flesh" | "Mech Hangar" | "Behind the Mask" => {
            (4, 3)
        }
        "Suit Up" => (4, 5),
        "Workshop Elders" => (4, 4),
        "Synthesizer Labship" => (2, 2),
        _ => (3, 3),
    };
    assert_eq!(pt(&g, x), expected);
    if station {
        g.add_counters(x, CH, 10);
        assert!(g.current_has_static_ability_id(x, K::Vigilance));
    } else {
        drive(&mut g, x);
        assert!(
            g.turn_store
                .turn_history
                .crew_abilities_resolved_this_turn
                .contains(&x)
        );
    }
    assert_eq!(pt(&g, x), expected);
    if k == "grow" {
        set(&mut g, x, 6);
        assert_eq!(pt(&g, x), (10, 10));
    }
}
fn pilot(c: &Case) {
    let mut g = game();
    let x = vehicle(&mut g);
    let y = put(&mut g, &c.def);
    let old = pt(&g, y);
    crew(&mut g, x, y);
    assert_eq!(pt(&g, y), old);
    if matches!(c.id, 19169 | 26644) {
        assert_eq!(g.stack.len(), 1);
    } else {
        let mut q = drain(&mut g);
        stack(&mut g, &mut q);
        assert_eq!(g.stack.len(), 2);
        assert_eq!(g.stack.last().unwrap().object_id, y);
        if c.id != 72812 {
            g.move_object_by_effect(y, Zone::Exile).unwrap();
        }
        resolve(&mut g);
        assert!(!g.current_is_creature(x));
    }
    let mut q = resolve_crew(&mut g);
    stack(&mut g, &mut q);
    assert!(g.current_is_creature(x));
    match c.id {
        26097 => assert!(g.current_has_static_ability_id(x, K::FirstStrike)),
        61312 => assert!(g.current_has_static_ability_id(x, K::Haste)),
        72812 | 72813 => assert_eq!(pt(&g, x), (5, 4)),
        _ => assert_eq!(pt(&g, y), old),
    }
}
fn repeated(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let _other = vehicle(&mut g);
    let _idle = creature(&mut g, "Idle", 5, 4);
    for n in 0..2 {
        let y = creature(&mut g, "Driver", 4, 4);
        crew(&mut g, x, y);
        assert_eq!(g.stack.len(), 1);
        let mut q = resolve_crew(&mut g);
        q.entries.retain(|e| e.source == x);
        let expected = usize::from(n == 0 || c.name == "Mobilizer Mech");
        assert_eq!(q.entries.len(), expected);
        stack(&mut g, &mut q);
        assert_eq!(g.stack.len(), expected);
        if expected == 1 {
            if c.id == 42309 {
                assert_eq!(g.stack[0].targets, vec![Target::Object(y)]);
            }
            // Keep Mindlink's own crew ability for the second activation.
            let e = g.stack.pop().unwrap();
            assert!(e.is_ability);
        }
    }
}
fn copy(g: &mut GameState, x: ObjectId) -> ObjectId {
    let mut ctx = EffectContext::new_default(g.new_object_id(), A);
    let outcome = CreateTokenCopyEffect::one(ChooseSpec::SpecificObject(x))
        .execute(g, &mut ctx)
        .unwrap();
    let ironsmith::effect::OutcomeValue::Objects(ids) = outcome.value else {
        panic!("expected a copy")
    };
    ids[0]
}
fn station(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    g.untap(x);
    if c.scenario == "station_sick" {
        g.set_summoning_sick(x);
    }
    assert!(!g.current_is_creature(x));
    change(
        &mut g,
        x,
        Modification::AddCardTypes(vec![CardType::Creature]),
    );
    set(&mut g, x, 2);
    if c.scenario == "station_sick" {
        attack(&mut g, x);
        return;
    }
    let n = match c.name.as_str() {
        "Transwarp Hub" => 3,
        "Deep Space 9" => 9,
        _ => 12,
    };
    g.add_counters(x, CH, n);
    g.refresh_continuous_state().unwrap();
    let y = copy(&mut g, x);
    assert_eq!(g.counter_count(y, CH), 0);
    assert!(!g.current_is_creature(y));
    if c.name == "Deep Space 9" {
        assert_eq!(pt(&g, x), (5, 5));
        g.add_counters(y, CH, n);
        g.refresh_continuous_state().unwrap();
        assert_eq!(pt(&g, x), (8, 8));
    } else {
        // Station text remains on the card below threshold. Measure its
        // availability with valid targets and sufficient mana.
        let index = c
            .def
            .abilities
            .iter()
            .rposition(|a| matches!(&a.kind, AbilityKind::Activated(_)))
            .unwrap();
        put(&mut g, &probe(true));
        fund(&mut g, "3w");
        for id in [x, y] {
            g.untap(id);
            g.remove_summoning_sickness(id);
        }
        let offered = |g: &GameState, id| {
            ironsmith::compute_legal_actions(g, A).unwrap().contains(
                &LegalAction::ActivateAbility {
                    source: id,
                    ability_index: index,
                },
            )
        };
        assert!(offered(&g, x));
        assert!(!offered(&g, y));
        g.add_counters(y, CH, n);
        g.refresh_continuous_state().unwrap();
        assert!(offered(&g, y));
    }
}
fn facedown(c: &Case, k: &str) {
    for instant in [false, true] {
        if instant && k != "up" {
            break;
        }
        let mut g = game();
        let src = walker(&mut g, c);
        let d = if instant {
            named("Lightning Bolt", "lightning-bolt")
        } else if k == "back" {
            subject(&json!({"route":"nicol-bolas-the-ravager","faces":["Nicol Bolas, the Ravager","Nicol Bolas, the Arisen"]})).remove(0)
        } else {
            named("Elvish Visionary", "elvish-visionary")
        };
        let hand = g.create_object_from_definition(&d, A, Zone::Hand);
        let stable = g.object(hand).unwrap().stable_id;
        activate(&mut g, src, 2);
        resolve(&mut g);
        let x = g.find_object_by_stable_id(stable).unwrap();
        assert!(g.battlefield.contains(&x) && g.is_face_down(x));
        let check = |g: &GameState, id| {
            assert!(
                g.current_is_creature(id)
                    && g.current_card_types(id)
                        .unwrap()
                        .contains(&CardType::Artifact)
            );
            assert_eq!(pt(g, id), (5, 5));
            assert!(g.current_abilities(id).unwrap().is_empty());
            assert!(g.current_subtypes(id).unwrap().is_empty());
        };
        check(&g, x);
        assert!(
            !drain(&mut g).entries.iter().any(|e| e.source == x),
            "printed ETB ability triggered"
        );
        if k == "copy" {
            let y = copy(&mut g, x);
            assert!(!g.is_face_down(y));
            check(&g, y);
        }
        if k == "up" {
            effect(
                &mut g,
                Effect::new(TurnFaceUpEffect {
                    target: ChooseSpec::SpecificObject(x),
                }),
            );
            assert_eq!(g.is_face_down(x), instant);
            if instant {
                check(&g, x);
            } else {
                assert_eq!(pt(&g, x), (1, 1));
                assert!(
                    !g.current_card_types(x)
                        .unwrap()
                        .contains(&CardType::Artifact)
                );
            }
        }
    }
}
fn march(c: &Case, k: &str) {
    let mut g = game();
    let x = if k == "land" {
        put(&mut g, &named("Darksteel Citadel", "darksteel-citadel"))
    } else {
        put(&mut g, &named("Chimeric Staff", "chimeric-staff"))
    };
    let stable = g.object(x).unwrap().stable_id;
    apply(&mut g, c, x);
    assert!(g.current_is_creature(x));
    if k == "land" {
        assert_eq!(pt(&g, x), (0, 0));
        sba(&mut g);
        assert!(
            g.player(A)
                .unwrap()
                .graveyard
                .contains(&g.find_object_by_stable_id(stable).unwrap())
        );
    } else {
        assert_eq!(pt(&g, x), (4, 4));
        let effects = g
            .current_abilities(x)
            .unwrap()
            .iter()
            .find_map(|a| match &a.kind {
                AbilityKind::Activated(a) => Some(a.effects.clone()),
                _ => None,
            })
            .unwrap();
        let mut e = StackEntry::ability(x, A, effects);
        e.x_value = Some(5);
        g.push_to_stack(e);
        resolve(&mut g);
        assert_eq!(pt(&g, x), (5, 5));
        execute_cleanup_step(&mut g);
        g.refresh_continuous_state().unwrap();
        assert_eq!(pt(&g, x), (4, 4));
    }
}
fn loyalty(c: &Case) {
    if c.id == 66306 {
        for n in 0..=2 {
            let mut g = game();
            let src = walker(&mut g, c);
            let start = g.counter_count(src, L);
            let xs = (0..n)
                .map(|_| {
                    let x = vehicle(&mut g);
                    g.tap(x);
                    x
                })
                .collect::<Vec<_>>();
            activate(&mut g, src, 0);
            assert_eq!(g.counter_count(src, L), start + 1);
            assert_eq!(g.stack.last().unwrap().targets.len(), n);
            resolve(&mut g);
            assert!(xs.iter().all(|&x| !g.is_tapped(x)));
        }
    } else {
        let mut g = game();
        let src = walker(&mut g, c);
        let before = vehicle(&mut g);
        if c.id == 66304 {
            let y = creature(&mut g, "Recipient", 3, 6);
            activate(&mut g, src, 1);
            vehicle(&mut g);
            resolve(&mut g);
            assert_eq!(pt(&g, y), (5, 4));
            g.move_object_by_effect(before, Zone::Exile).unwrap();
            g.refresh_continuous_state().unwrap();
            assert_eq!(pt(&g, y), (5, 4));
        } else {
            activate(&mut g, src, 2);
            let target = g.stack.last().unwrap().targets[0].clone();
            vehicle(&mut g);
            resolve(&mut g);
            if target == Target::Player(A) {
                assert_eq!(g.player(A).unwrap().life, 20);
                assert_eq!(g.player(B).unwrap().life, 20);
                assert_eq!(
                    g.turn_store.turn_history.total_life_lost_for_players(&[A]),
                    4
                );
            } else {
                assert_eq!(g.player(B).unwrap().life, 16);
                assert_eq!(g.player(A).unwrap().life, 24);
            }
        }
    }
}
pub(super) fn run(c: &Case) {
    let k = c.scenario.as_str();
    match k {
        "equip" | "detached" => attach(c, k),
        "both" => {
            transform(c, k, false);
            transform(c, k, true);
        }
        "vehicle" | "uncrewed" | "counters" | "grow" | "station" => transform(c, k, k == "station"),
        "pilot" => pilot(c),
        "repeat" | "targets" => repeated(c),
        "station_copy" | "station_sick" => station(c),
        "down" | "copy" | "up" | "back" => facedown(c, k),
        "land" | "staff" => march(c, k),
        "untap" | "count" => loyalty(c),
        _ => artifact(c, k),
    }
}
