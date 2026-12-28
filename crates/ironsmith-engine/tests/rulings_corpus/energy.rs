//! Shared energy rules. Entry scenarios resolve the subject's own fixed award.
//! For generic rulings absent from a subject's text, use explicit interactions
//! after the subject leaves play and its controller retains the counters.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, ChooseSpec, CombatState, DecisionMaker,
    EffectContext, EffectExecutor, LegalAction, ManaSymbol, PlayerFilter, StackEntry, Step, Target,
    TriggerQueue, apply_attacker_declarations,
    decisions::context::{BooleanContext, NumberContext, PriorityContext},
    effect::OutcomeStatus,
    effects::{EnergyCountersEffect, PayEnergyEffect},
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes,
        resolve_stack_entry_with, run_priority_loop_with,
    },
};

fn energy(g: &GameState) -> u32 {
    g.player(A).unwrap().counter_count(CounterType::Energy)
}
fn get(g: &mut GameState, source: ObjectId, n: i32) {
    EnergyCountersEffect::you(n)
        .execute(g, &mut EffectContext::new_default(source, A))
        .unwrap();
}
fn spend(g: &mut GameState, source: ObjectId, n: u32) -> OutcomeStatus {
    PayEnergyEffect::new(n as i32, ChooseSpec::Player(PlayerFilter::You))
        .execute(g, &mut EffectContext::new_default(source, A))
        .unwrap()
        .status
}

fn setup(c: &Case, mode: &str) -> (GameState, ObjectId, u32) {
    let mut g = game();
    let zone = if c.def.is_permanent() {
        Zone::Battlefield
    } else {
        Zone::Hand
    };
    let subject = g.create_object_from_definition(&c.def, A, zone);
    let bonus = match c.name.as_str() {
        "Aether Refinery" | "Izzet Generatorium" => 1,
        _ => 0,
    };
    let initial = if let Some(amount) = mode.strip_prefix("entry") {
        let award = c
            .def
            .abilities
            .iter()
            .find_map(|a| match &a.kind {
                AbilityKind::Triggered(t) => Some(t.effects.clone()),
                _ => None,
            })
            .expect("entry trigger");
        g.push_to_stack(StackEntry::ability(subject, A, award));
        resolve_stack_entry_with(&mut g, &mut ironsmith::decision::SelectFirstDecisionMaker)
            .unwrap()
            .expect_complete();
        amount.parse::<u32>().unwrap()
    } else {
        0
    };
    assert_eq!(energy(&g), initial);
    // A separate single-counter award also exercises the subject's static modifiers.
    let helper = HUB.with(|hub| {
        let id = g.create_object_from_definition(hub, A, Zone::Battlefield);
        let award = hub
            .abilities
            .iter()
            .find_map(|a| match &a.kind {
                AbilityKind::Triggered(t) => Some(t.effects.clone()),
                _ => None,
            })
            .expect("Aether Hub should grant one energy");
        g.push_to_stack(StackEntry::ability(id, A, award));
        resolve_stack_entry_with(&mut g, &mut ironsmith::decision::SelectFirstDecisionMaker)
            .unwrap()
            .expect_complete();
        id
    });
    let total = initial + 1 + bonus;
    assert_eq!(energy(&g), total);
    assert_eq!(g.counter_count(subject, CounterType::Energy), 0);
    assert_eq!(g.player(B).unwrap().energy_counters, 0);
    g.move_object_by_effect(subject, Zone::Exile).unwrap();
    assert_eq!(energy(&g), total);
    (g, helper, total)
}

#[derive(Default)]
struct Choices {
    accept: bool,
    number: u32,
    asks: usize,
    paid_priority: bool,
    before: u32,
    attacker: Option<ObjectId>,
}
impl DecisionMaker for Choices {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        self.asks += 1;
        self.accept
    }
    fn decide_number(&mut self, _: &GameState, ctx: &NumberContext) -> u32 {
        self.asks += 1;
        assert!((ctx.min..=ctx.max).contains(&self.number));
        self.number
    }
    fn decide_priority(&mut self, g: &GameState, _: &PriorityContext) -> LegalAction {
        self.observe_priority(g);
        LegalAction::PassPriority
    }
    fn on_auto_pass(&mut self, g: &GameState, _: PlayerId) {
        self.observe_priority(g);
    }
}
impl Choices {
    fn observe_priority(&mut self, g: &GameState) {
        // Only priority between payment and applying the bonus matters. A
        // separate energy-gain trigger (e.g. Brotherhood Scribe) may still
        // be on the stack after the attack trigger has finished resolving.
        if let Some(attacker) = self.attacker
            && energy(g) < self.before
            && g.counter_count(attacker, CounterType::PlusOnePlusOne) == 0
        {
            self.paid_priority = true;
            let trigger = g.stack.last().expect("reflexive attack trigger");
            assert_eq!(trigger.object_id, attacker);
            assert_eq!(trigger.targets, [Target::Object(attacker)]);
        }
    }
}

// Use the same baked catalog as each subject. A worker can reuse the
// immutable supporting card definitions across its independent games.
fn fixture(name: &str, route: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
thread_local! {
    static HUB: CardDefinition = fixture("Aether Hub", "aether-hub");
    static LIGHTNING: CardDefinition = fixture("Harnessed Lightning", "harnessed-lightning");
    static RHINO: CardDefinition = fixture("Thriving Rhino", "thriving-rhino");
    static GUIDE: CardDefinition = fixture("Guide of Souls", "guide-of-souls");
}

fn targeted(c: &Case, mode: &str, base: &GameState, initial: u32) {
    let d = if mode == "spell" {
        c.def.clone()
    } else {
        LIGHTNING.with(Clone::clone)
    };
    let shrink = d.card.name == "Die Young";
    let award = if shrink { 2 } else { 3 };
    for (gone, pay) in [(false, 0), (false, 2), (true, 2)] {
        let mut g = base.clone();
        let body = creature(&mut g, "Recipient", 5, 6);
        let id = g.create_object_from_definition(&d, A, Zone::Stack);
        let mut e = StackEntry::new(id, A);
        let req = extract_target_requirements_from_program_with_modes(
            &g,
            d.spell_effect.as_ref().unwrap(),
            A,
            Some(id),
            None,
        );
        e.targets = vec![Target::Object(body)];
        e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
        g.push_to_stack(e);
        if gone {
            g.move_object_by_effect(body, Zone::Exile).unwrap();
        }
        let mut dm = Choices {
            accept: true,
            number: pay,
            ..Default::default()
        };
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        assert!(g.stack.is_empty());
        assert_eq!(
            energy(&g),
            if gone { initial } else { initial + award - pay }
        );
        if gone {
            assert_eq!(dm.asks, 0);
        } else {
            assert!(dm.asks > 0);
            if shrink {
                assert_eq!(g.current_power(body), Some(5 - pay as i32));
            } else {
                assert_eq!(g.damage_on(body), pay);
            }
        }
    }
}

fn attack(c: &Case, base: &GameState, reflexive: bool) {
    let d = if reflexive {
        if c.name == "Guide of Souls" {
            c.def.clone()
        } else {
            GUIDE.with(Clone::clone)
        }
    } else if c.name.starts_with("Thriving ") {
        c.def.clone()
    } else {
        RHINO.with(Clone::clone)
    };
    let cost = if reflexive { 3 } else { 2 };
    for accept in [false, true] {
        let mut g = base.clone();
        let source = g.create_object_from_definition(&d, A, Zone::Battlefield);
        get(&mut g, source, 6);
        let before = energy(&g);
        g.remove_summoning_sickness(source);
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        let mut combat = CombatState::default();
        let mut queue = TriggerQueue::new();
        apply_attacker_declarations(
            &mut g,
            &mut combat,
            &mut queue,
            &[AttackerDeclaration {
                creature: source,
                target: AttackTarget::Player(B),
            }],
        )
        .unwrap();
        g.combat = Some(combat);
        assert_eq!(queue.entries.len(), 1);
        let mut dm = Choices {
            accept,
            before,
            attacker: Some(source),
            ..Default::default()
        };
        run_priority_loop_with(&mut g, &mut queue, &mut dm)
            .unwrap()
            .expect_complete();
        assert_eq!(dm.asks, 1);
        assert_eq!(energy(&g), if accept { before - cost } else { before });
        assert_eq!(
            g.counter_count(source, CounterType::PlusOnePlusOne),
            if accept { cost - 1 } else { 0 }
        );
        assert_eq!(dm.paid_priority, reflexive && accept);
    }
}

pub(super) fn run(c: &Case) {
    if c.scenario == "refineries" {
        for copies in 0..=3 {
            let mut g = game();
            let src = creature(&mut g, "Source", 1, 1);
            for _ in 0..copies {
                g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            }
            get(&mut g, src, 3);
            assert_eq!(energy(&g), 3 << copies);
        }
        return;
    }
    let (key, mode) = c.scenario.split_once(':').unwrap();
    let (mut g, source, total) = setup(c, mode);
    if matches!(key, "once" | "timing") {
        // Settle the Hub's energy-gain triggers before creating the attacker.
        // Otherwise Fabrication Module could target a creature that did not
        // exist when the game should have put its trigger on the stack.
        run_priority_loop_with(&mut g, &mut TriggerQueue::new(), &mut Choices::default())
            .unwrap()
            .expect_complete();
        assert!(g.stack.is_empty());
        assert_eq!(energy(&g), total);
        g.turn.priority_player = Some(A);
    }
    match key {
        "unit" => {
            assert_eq!(spend(&mut g, source, 1), OutcomeStatus::Succeeded);
            assert_eq!(energy(&g), total - 1);
        }
        "holder" => {
            g.move_object_by_effect(source, Zone::Graveyard).unwrap();
            assert_eq!(energy(&g), total);
        }
        "persist" => {
            for symbol in [
                ManaSymbol::White,
                ManaSymbol::Blue,
                ManaSymbol::Black,
                ManaSymbol::Red,
                ManaSymbol::Green,
                ManaSymbol::Colorless,
            ] {
                g.player_mut(A).unwrap().mana_pool.add(symbol, 1);
            }
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 6);
            g.empty_mana_pools().unwrap();
            ironsmith::turn::advance_phase(&mut g).unwrap();
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            assert_eq!(energy(&g), total);
            ironsmith::turn::advance_step(&mut g).unwrap();
            assert_eq!(energy(&g), total);
            g.next_turn();
            assert_eq!(g.turn.active_player, B);
            assert_eq!(energy(&g), total);
        }
        "payment" => {
            get(&mut g, source, 3);
            assert_eq!(energy(&g), total + 3);
            assert_eq!(spend(&mut g, source, total + 4), OutcomeStatus::Impossible);
            assert_eq!(energy(&g), total + 3);
            assert_eq!(spend(&mut g, source, 3), OutcomeStatus::Succeeded);
            assert_eq!(energy(&g), total);
            assert_eq!(spend(&mut g, source, total), OutcomeStatus::Succeeded);
            assert_eq!(energy(&g), 0);
        }
        "target" => targeted(c, mode, &g, total),
        "once" => attack(c, &g, false),
        "timing" => {
            attack(c, &g, false);
            attack(c, &g, true);
        }
        _ => panic!("unrecognized scenario {key}"),
    }
}
