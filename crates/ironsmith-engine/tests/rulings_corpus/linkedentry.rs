//! As-enters choices happen before priority. Triggered programs can survive their source.
use super::myriad::{act, fund};
use super::*;
use Zone::{Battlefield as BF, Graveyard as GY, Hand, Library};
use ironsmith::{
    ChooseSpec, DecisionMaker, Effect, LegalAction, ObjectFilter, ObjectKind, StackEntry, Step,
    Target, TriggerEvent, TriggerQueue, check_triggers,
    decisions::context::{
        BooleanContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    effects::CreateTokenCopyEffect,
    events::{DamageEvent, DamageTarget, EventCause},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct Plan {
    choice: &'static str,
    target: Option<Target>,
}
impl DecisionMaker for Plan {
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if !self.choice.is_empty()
            && let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.description.to_lowercase().contains(self.choice))
        {
            return vec![o.index];
        }
        ironsmith::decision::SelectFirstDecisionMaker.decide_options(g, c)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .take(c.min.max(1))
            .collect()
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(t) = self.target {
            assert!(c.requirements[0].legal_targets.contains(&t));
            vec![t]
        } else {
            ironsmith::decision::SelectFirstDecisionMaker.decide_targets(g, c)
        }
    }
}
fn resolve(g: &mut GameState, dm: &mut Plan) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn put(g: &mut GameState, dm: &mut Plan, mut q: TriggerQueue, n: usize) {
    let before = g.stack.len();
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
    assert_eq!(g.stack.len(), before + n);
}
fn gather(g: &mut GameState, dm: &mut Plan, n: usize) {
    let q = pending(g);
    put(g, dm, q, n);
}
fn add(g: &mut GameState, name: &str, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(&named(name), p, z)
}
fn play(g: &mut GameState, e: Effect) {
    let y = g.new_object_id();
    g.push_to_stack(StackEntry::ability(y, A, vec![e]));
    resolve(g, &mut Plan::default());
}
fn enter(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Hand);
    let k = g.object(x).unwrap().stable_id;
    play(
        g,
        Effect::move_to_zone(ChooseSpec::SpecificObject(x), BF, false),
    );
    g.find_object_by_stable_id(k).unwrap()
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn tokens(g: &GameState) -> usize {
    g.battlefield
        .iter()
        .filter(|&&x| g.object(x).unwrap().kind == ObjectKind::Token)
        .count()
}
fn named(name: &str) -> CardDefinition {
    super::subject(&json!({"route":name.to_lowercase().replace(' ',"-"),"faces":[name]})).remove(0)
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn hit(g: &GameState, x: ObjectId) -> TriggerQueue {
    let e = TriggerEvent::new_with_provenance(
        DamageEvent::with_cause(
            x,
            DamageTarget::Player(B),
            1,
            true,
            EventCause::combat_damage(x),
        ),
        Default::default(),
    );
    let mut q = TriggerQueue::new();
    q.entries.extend(check_triggers(g, &e));
    q
}
fn action(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
}
fn implement(c: &Case) {
    let mut g = game();
    let x = g.create_object_from_definition(&c.def, A, BF);
    let mut dm = Plan::default();
    for _ in 0..2 {
        add(&mut g, "Forest", A, Library);
    }
    add(&mut g, "Forest", B, Hand);
    fund(
        &mut g,
        match c.id {
            32586 => "r",
            32588 => "u",
            32590 => "g",
            32592 => "w",
            _ => "b",
        },
    );
    if c.id == 32590 {
        assert!(action(&g, x).is_none());
    }
    let y = creature(&mut g, "Receiver", 2, 2);
    dm.target = match c.id {
        32586 | 32594 => Some(Target::Player(B)),
        32590 => Some(Target::Object(y)),
        _ => None,
    };
    let a = action(&g, x).unwrap();
    act(&mut g, A, a, &mut dm).unwrap();
    let mut q = pending(&mut g);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
    assert_eq!(g.stack.len(), 2);
    assert_eq!(hand(&g, A), 0);
    assert_eq!(
        g.stack[0].targets,
        dm.target.into_iter().collect::<Vec<_>>()
    );
    assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
    resolve(&mut g, &mut dm);
    assert_eq!(hand(&g, A), 1);
    assert_eq!(hand(&g, B), 1);
    assert_eq!(
        (g.player(A).unwrap().life, g.player(B).unwrap().life),
        (20, 20)
    );
    assert_eq!(g.counter_count(y, PLUS), 0);
    resolve(&mut g, &mut dm);
    match c.id {
        32586 => assert_eq!(g.player(B).unwrap().life, 19),
        32588 => assert_eq!(hand(&g, A), 2),
        32590 => assert_eq!(g.counter_count(y, PLUS), 1),
        32592 => assert_eq!(g.player(A).unwrap().life, 22),
        _ => assert_eq!(hand(&g, B), 0),
    }
}
fn land(c: &Case) {
    let basic = match c.id {
        13268 => "Island",
        17956 => "Mountain",
        21702 => "Swamp",
        35588 => "Forest",
        _ => "Plains",
    };
    for pay in [false, true] {
        let mut g = game();
        let mut dm = Plan::default();
        let b = add(&mut g, basic, A, BF);
        let x = enter(&mut g, &c.def, A);
        assert!(g.is_tapped(x));
        assert!(g.battlefield.contains(&b));
        gather(&mut g, &mut dm, 1);
        if !pay {
            g.tap(b);
        }
        resolve(&mut g, &mut dm);
        assert_eq!(g.battlefield.contains(&x), pay);
        assert_eq!(g.battlefield.contains(&b), !pay);
        assert_eq!(hand(&g, A), usize::from(pay));
    }
}
fn cast(g: &mut GameState, c: &Case, dm: &mut Plan, t: Vec<Target>) -> ObjectId {
    let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let k = g.object(x).unwrap().stable_id;
    g.push_to_stack(StackEntry::new(x, A).with_targets(t));
    resolve(g, dm);
    g.find_object_by_stable_id(k).unwrap()
}
fn instant(c: &Case) {
    let mut g = game();
    let mut dm = Plan::default();
    match c.id {
        16639 => {
            let y = add(&mut g, "Grizzly Bears", B, GY);
            let k = g.object(y).unwrap().stable_id;
            cast(&mut g, c, &mut dm, vec![]);
            assert!(g.exile.contains(&g.find_object_by_stable_id(k).unwrap()));
            gather(&mut g, &mut dm, 0);
        }
        20391 => {
            let x = cast(&mut g, c, &mut dm, vec![]);
            gather(&mut g, &mut dm, 1);
            assert_eq!(g.calculated_toughness(x), Some(1));
            resolve(&mut g, &mut dm);
            assert_eq!(g.counter_count(x, PLUS), 1);
        }
        _ => {
            let y = creature(&mut g, "Protected", 3, 3);
            let x = if c.id == 15485 {
                let a = g.create_object_from_definition(&c.def, A, Hand);
                let k = g.object(a).unwrap().stable_id;
                add(&mut g, "Grizzly Bears", A, Hand);
                play(
                    &mut g,
                    Effect::move_to_zone(
                        ChooseSpec::All(ObjectFilter::creature().in_zone(Hand)),
                        BF,
                        false,
                    ),
                );
                g.find_object_by_stable_id(k).unwrap()
            } else {
                cast(&mut g, c, &mut dm, vec![])
            };
            gather(&mut g, &mut dm, 0);
            assert_eq!(g.chosen_object(x).unwrap().object_id, y);
            let z = creature(&mut g, "Other", 2, 2);
            if c.id == 15486 {
                g.move_object_by_effect(y, GY).unwrap();
            }
            let a = action(&g, x).unwrap();
            act(&mut g, A, a, &mut dm).unwrap();
            resolve(&mut g, &mut dm);
            play(&mut g, Effect::destroy_all(ObjectFilter::creature()));
            assert!(!g.battlefield.contains(&z));
            assert_eq!(g.battlefield.contains(&y), c.id != 15486);
        }
    }
}
fn gone(c: &Case) {
    for early in [false, true] {
        let mut g = game();
        let mut dm = Plan::default();
        let y = creature(&mut g, "Enchanted", 2, 3);
        let mut gear = None;
        if c.id == 40735 {
            let i = add(&mut g, "Bonesplitter", A, GY);
            gear = Some(g.object(i).unwrap().stable_id);
            dm.target = Some(Target::Object(i));
        }
        let t = match c.id {
            46967 => add(&mut g, "Bonesplitter", B, BF),
            71076 => add(&mut g, "Bonesplitter", A, BF),
            _ => y,
        };
        if t != y {
            dm.target = Some(Target::Object(t));
        }
        let x = cast(
            &mut g,
            c,
            &mut dm,
            if matches!(c.id, 21033 | 31927 | 40735) {
                vec![Target::Object(y)]
            } else {
                vec![]
            },
        );
        gather(&mut g, &mut dm, 1);
        if early {
            g.move_object_by_effect(x, GY).unwrap();
            if c.id == 76005 {
                gather(&mut g, &mut dm, 1);
                resolve(&mut g, &mut dm);
                assert!(g.exile.is_empty());
            }
        }
        resolve(&mut g, &mut dm);
        match c.id {
            21033 | 31927 => assert_eq!(g.counter_count(y, PLUS), 1),
            40735 => {
                let i = g.find_object_by_stable_id(gear.unwrap()).unwrap();
                assert_eq!(
                    g.object(i).unwrap().attached_to,
                    Some(AttachmentTarget::Object(y))
                );
            }
            46967 => {
                assert_eq!(g.current_controller(t), Some(if early { B } else { A }));
                assert_eq!(g.current_abilities(t).unwrap().is_empty(), !early);
            }
            71076 => assert_eq!(g.object_has_card_type(t, CardType::Creature), !early),
            62318 => {
                assert_eq!(tokens(&g), 1);
                if !early {
                    g.move_object_by_effect(x, GY).unwrap();
                }
                gather(&mut g, &mut dm, usize::from(!early));
                if !early {
                    resolve(&mut g, &mut dm);
                }
                assert_eq!(tokens(&g), usize::from(early));
            }
            76005 => {
                assert_eq!(g.exile.len(), 1);
                if !early {
                    g.move_object_by_effect(x, GY).unwrap();
                    gather(&mut g, &mut dm, 1);
                    resolve(&mut g, &mut dm);
                }
                assert_eq!(g.exile.len(), usize::from(early));
            }
            _ => unreachable!(),
        }
    }
}
fn phase(g: &mut GameState, p: PlayerId, s: Option<Step>) -> TriggerQueue {
    g.turn.active_player = p;
    g.turn.priority_player = Some(p);
    g.turn.step = s;
    g.turn.phase = match s {
        Some(Step::BeginCombat) => {
            g.mark_combat_phase_started();
            Phase::Combat
        }
        Some(Step::End) => Phase::Ending,
        Some(_) => Phase::Beginning,
        None => {
            g.mark_main_phase_started();
            Phase::FirstMain
        }
    };
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn siege(c: &Case) {
    for flip in [false, true] {
        let mut g = game();
        let mut dm = Plan {
            choice: if flip { "dragons" } else { "khans" },
            target: None,
        };
        let a = creature(&mut g, "Friendly", 3, 3);
        let b = add(&mut g, "Grizzly Bears", B, BF);
        add(&mut g, "Grizzly Bears", A, GY);
        add(&mut g, "Forest", A, Library);
        let original = cast(&mut g, c, &mut dm, vec![]);
        assert_eq!(
            g.chosen_named_option(original).unwrap().to_lowercase(),
            dm.choice
        );
        gather(&mut g, &mut dm, 0);
        dm.choice = if flip { "khans" } else { "dragons" };
        g.push_to_stack(StackEntry::ability(
            a,
            A,
            vec![Effect::new(CreateTokenCopyEffect::one(
                ChooseSpec::SpecificObject(original),
            ))],
        ));
        resolve(&mut g, &mut dm);
        let copy = *g
            .battlefield
            .iter()
            .find(|&&x| g.object(x).unwrap().kind == ObjectKind::Token)
            .unwrap();
        assert_eq!(
            g.chosen_named_option(copy).unwrap().to_lowercase(),
            dm.choice
        );
        let (khans, dragons) = if flip {
            (copy, original)
        } else {
            (original, copy)
        };
        assert_eq!(
            g.chosen_named_option(khans).unwrap().to_lowercase(),
            "khans"
        );
        assert_eq!(
            g.chosen_named_option(dragons).unwrap().to_lowercase(),
            "dragons"
        );
        match c.id {
            11514..=11516 => {
                for (p, src) in [(A, khans), (B, dragons)] {
                    let q = phase(&mut g, p, Some(Step::BeginCombat));
                    put(&mut g, &mut dm, q, 1);
                    assert_eq!(g.stack[0].object_id, src);
                    resolve(&mut g, &mut dm);
                }
                assert_eq!(g.counter_count(a, PLUS), 2);
                assert!(g.is_tapped(b));
            }
            25252..=25256 => {
                let q = phase(&mut g, A, None);
                put(&mut g, &mut dm, q, 1);
                assert_eq!(g.stack[0].object_id, khans);
                resolve(&mut g, &mut dm);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 2);
                enter(&mut g, &named("Serra Angel"), A);
                gather(&mut g, &mut dm, 1);
                assert_eq!(g.stack[0].object_id, dragons);
            }
            43379..=43381 => {
                let q = phase(&mut g, A, Some(Step::Draw));
                put(&mut g, &mut dm, q, 1);
                assert_eq!(g.stack[0].object_id, khans);
                resolve(&mut g, &mut dm);
                assert!(g.player(A).unwrap().library.is_empty());
                assert_eq!(hand(&g, A), 0);
            }
            _ => {
                let q = phase(&mut g, A, Some(Step::Upkeep));
                put(&mut g, &mut dm, q, 2);
                assert!(
                    g.stack
                        .iter()
                        .any(|e| e.object_id == khans && e.targets.len() == 1)
                );
                assert!(
                    g.stack
                        .iter()
                        .any(|e| e.object_id == dragons && e.targets.is_empty())
                );
                resolve(&mut g, &mut dm);
                resolve(&mut g, &mut dm);
                assert_eq!(hand(&g, A), 1);
                assert_eq!(
                    (g.player(A).unwrap().life, g.player(B).unwrap().life),
                    (22, 18)
                );
            }
        }
    }
}
fn unselected(c: &Case) {
    for active in [false, true] {
        let mut g = game();
        let x = creature(&mut g, "Scout", 2, 2);
        let y = add(&mut g, "Grizzly Bears", A, BF);
        let mut dm = Plan {
            choice: match c.id {
                5312 => "abzan",
                5589 => "ncr",
                25305 => "jeskai",
                27033 => "sultai",
                31308 => "sultai",
                48783 => "believe",
                _ => "brotherhood",
            },
            target: None,
        };
        // Creating directly in play models an existing permanent becoming this Siege without entering.
        let s = if active {
            cast(&mut g, c, &mut dm, vec![])
        } else {
            g.create_object_from_definition(&c.def, A, BF)
        };
        assert_eq!(g.chosen_named_option(s).is_some(), active);
        g.refresh_continuous_state().unwrap();
        let q = match c.id {
            5312 | 5589 => {
                add(&mut g, "Grizzly Bears", A, GY);
                phase(&mut g, A, Some(Step::End))
            }
            25305 => {
                assert_eq!(g.calculated_power(x), Some(2));
                hit(&g, x)
            }
            27033 => {
                let land = add(&mut g, "Forest", A, GY);
                assert_eq!(
                    ironsmith::compute_legal_actions(&g, A)
                        .unwrap()
                        .contains(&LegalAction::PlayLand { land_id: land }),
                    active
                );
                continue;
            }
            31308 => {
                let ev = g.add_counters(x, PLUS, 1).unwrap();
                let mut q = TriggerQueue::new();
                q.entries.extend(check_triggers(&g, &ev));
                q
            }
            48783 => {
                g.move_object_by_effect(y, GY).unwrap();
                pending(&mut g)
            }
            _ => phase(&mut g, A, Some(Step::Upkeep)),
        };
        assert_eq!(
            q.entries.iter().filter(|e| e.source == s).count(),
            usize::from(active)
        );
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "implement" => implement(c),
        "siege" => siege(c),
        "unselected" => unselected(c),
        "land" => land(c),
        "gone" => gone(c),
        "instant" => instant(c),
        _ => unreachable!(),
    }
}
