//! Inherent monarch rules and effects that watch actual attack declarations.
//! Shared cases check a rule used across cards, not each printed ability.
use super::*;
use ironsmith::{
    Ability, AttackTarget, AttackerDeclaration, AttackerInfo, CombatState, ConditionExpr, Effect,
    EffectContext, EffectExecutor, PlayerFilter, Step, TriggerQueue,
    condition_eval::evaluate_condition_resolution, decision::SelectFirstDecisionMaker,
    effects::BecomeMonarchEffect, triggers::Trigger,
};

const C: PlayerId = PlayerId(2);
fn table() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g
}

fn declare(g: &mut GameState, ids: &[ObjectId]) -> (CombatState, TriggerQueue) {
    let mut combat = CombatState::default();
    let mut queue = TriggerQueue::new();
    let ds: Vec<_> = ids
        .iter()
        .enumerate()
        .map(|(i, &creature)| {
            g.remove_summoning_sickness(creature);
            AttackerDeclaration {
                creature,
                target: AttackTarget::Player(if i % 2 == 0 { B } else { C }),
            }
        })
        .collect();
    g.refresh_continuous_state().unwrap();
    ironsmith::apply_attacker_declarations(g, &mut combat, &mut queue, &ds).unwrap();
    (combat, queue)
}
fn finish(g: &mut GameState) {
    for _ in 0..16 {
        if g.stack.is_empty() {
            return;
        }
        ironsmith::game_loop::resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
            .unwrap()
            .expect_complete();
    }
    panic!("trigger stack did not drain")
}

fn designation(c: &Case, key: &str) {
    let mut g = table();
    assert_eq!(g.monarch(), None);
    let source = g.create_object_from_definition(&c.def, A, Zone::Library);
    if key == "repeat" {
        let observer = CardDefinitionBuilder::new(CardId::new(), "Observer")
            .card_types(vec![CardType::Enchantment])
            .with_ability(Ability::triggered(
                Trigger::player_becomes_monarch(PlayerFilter::You),
                vec![Effect::gain_life(1)],
            ))
            .build();
        g.create_object_from_definition(&observer, A, Zone::Battlefield);
    }
    BecomeMonarchEffect::you()
        .execute(&mut g, &mut EffectContext::new_default(source, A))
        .unwrap();
    assert_eq!(g.monarch(), Some(A));
    if key == "repeat" {
        let mut events = TriggerQueue::new();
        ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut events).unwrap();
        assert_eq!(events.entries.len(), 1);
        assert!(!g.set_monarch(Some(A)).unwrap());
        ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut events).unwrap();
        assert_eq!(events.entries.len(), 1);
    } else if key == "leave" {
        // The active player inherits from another player. On their own turn,
        // the next player in turn order inherits.
        let mut own = g.clone();
        assert!(own.leave_game(A).unwrap());
        assert_eq!(own.monarch(), Some(B));
        assert!(g.set_monarch(Some(C)).unwrap());
        assert!(g.leave_game(C).unwrap());
        assert_eq!(g.monarch(), Some(A));
    } else {
        for p in [B, C, A] {
            assert!(g.set_monarch(Some(p)).unwrap());
            assert_eq!(
                [A, B, C]
                    .into_iter()
                    .filter(|&v| g.is_monarch(v))
                    .collect::<Vec<_>>(),
                vec![p]
            );
        }
    }
}

fn draw(c: &Case) {
    let mut g = table();
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::End);
    g.create_object_from_definition(&c.def, A, Zone::Library);
    g.set_monarch(Some(B)).unwrap();
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
    assert!(q.entries.is_empty(), "not the monarch's end step");
    g.set_monarch(Some(A)).unwrap();
    ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
    assert_eq!(q.entries.len(), 1);
    assert_eq!(q.entries[0].controller, A);
    ironsmith::put_triggers_on_stack(&mut g, &mut q).unwrap();
    assert_eq!(g.stack.len(), 1);
    g.set_monarch(Some(B)).unwrap();
    finish(&mut g);
    assert_eq!(g.player(A).unwrap().hand.len(), 1);
    assert_eq!(g.player(B).unwrap().hand.len(), 0);
    assert_eq!(g.monarch(), Some(B));
}

fn transfer(lethal: bool) {
    let mut g = table();
    g.set_monarch(Some(B)).unwrap();
    if lethal {
        g.player_mut(B).unwrap().life = 2;
    }
    let x = creature(&mut g, "Raider", 2, 2);
    let (mut combat, mut q) = declare(&mut g, &[x]);
    g.turn.step = Some(Step::DeclareBlockers);
    ironsmith::apply_blocker_declarations(&mut g, &mut combat, &mut q, &[], B).unwrap();
    g.turn.step = Some(Step::CombatDamage);
    let events = ironsmith::execute_combat_damage_step(&mut g, &combat, false);
    ironsmith::queue_combat_damage_triggers(&mut g, &events, &mut q);
    assert_eq!(g.monarch(), Some(B));
    assert_eq!(q.entries.len(), 1);
    assert_eq!(q.entries[0].controller, B);
    ironsmith::check_and_apply_sbas(&mut g, &mut q).unwrap();
    ironsmith::put_triggers_on_stack(&mut g, &mut q).unwrap();
    assert_eq!(g.stack.len(), usize::from(!lethal));
    if lethal {
        assert!(!g.player(B).unwrap().is_in_game());
    }
    finish(&mut g);
    assert_eq!(g.monarch(), Some(A));
}

fn raid(c: &Case, key: &str) {
    for size in 0..=2 {
        let mut g = table();
        let attackers = (0..size)
            .map(|_| creature(&mut g, "Scout", 2, 2))
            .collect::<Vec<_>>();
        let (_, mut q) = declare(&mut g, &attackers);
        for x in attackers {
            g.move_object_by_effect(x, Zone::Graveyard).unwrap();
        }
        g.combat = None;
        g.turn.phase = Phase::Ending;
        g.turn.step = Some(Step::End);
        if key == "end" {
            let subject = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
            assert_eq!(
                q.entries.iter().filter(|e| e.source == subject).count(),
                usize::from(size > 0)
            );
        } else {
            let subject = g.create_object_from_definition(&c.def, A, Zone::Hand);
            for p in [A, B] {
                let ctx = EffectContext::new_default(subject, p);
                assert_eq!(
                    evaluate_condition_resolution(&g, &ConditionExpr::AttackedThisTurn, &ctx)
                        .unwrap(),
                    size > 0 && p == A
                );
            }
        }
    }
}

fn exalted(c: &Case, key: &str) {
    let mut g = table();
    let source = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let x = creature(&mut g, "Solo", 2, 2);
    let y = creature(&mut g, "Wing", 2, 2);
    let mut many = g.clone();
    let (_, q) = declare(&mut many, &[x, y]);
    many.move_object_by_effect(y, Zone::Graveyard).unwrap();
    assert!(!q.entries.iter().any(|e| e.source == source));
    for n in 1..=if key == "twice" { 2 } else { 1 } {
        g.untap(x);
        let (mut combat, mut q) = declare(&mut g, &[x]);
        assert!(q.entries.iter().any(|e| e.source == source));
        ironsmith::put_triggers_on_stack(&mut g, &mut q).unwrap();
        if key == "late" {
            combat.attackers.push(AttackerInfo {
                creature: y,
                target: AttackTarget::Player(B),
            });
            g.combat = Some(combat);
        }
        finish(&mut g);
        assert_eq!(
            (g.calculated_power(x), g.calculated_toughness(x)),
            (Some(2 + n), Some(2 + n))
        );
        assert_eq!(g.calculated_power(y), Some(2));
        g.combat = None;
        g.cleanup_effects_end_of_combat();
    }
    ironsmith::turn::execute_cleanup_step(&mut g);
    assert_eq!(g.calculated_power(x), Some(2));
}

fn attack_trigger(c: &Case, key: &str) {
    for enough in [false, true] {
        let mut g = table();
        let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let y = creature(&mut g, "Wing", if enough { 20 } else { 0 }, 4);
        let mut attackers = vec![x, y];
        if key == "battalion" && enough {
            attackers.push(creature(&mut g, "Third", 2, 2));
        }
        let (_, mut q) = declare(&mut g, &attackers);
        if !enough {
            g.add_counters(y, CounterType::PlusOnePlusOne, 30).unwrap();
        }
        // Gryffwing also triggers on every attack to offer flying.
        let baseline = usize::from(c.name == "Gryffwing Cavalry");
        assert_eq!(
            q.entries.iter().filter(|e| e.source == x).count(),
            baseline + usize::from(enough)
        );
        if enough && key != "battalion" {
            let before = g.counter_count(x, CounterType::PlusOnePlusOne);
            ironsmith::put_triggers_on_stack(&mut g, &mut q).unwrap();
            g.move_object_by_effect(y, Zone::Graveyard).unwrap();
            finish(&mut g);
            assert_eq!(g.counter_count(x, CounterType::PlusOnePlusOne), before + 1);
        }
    }
}

fn unblocked(c: &Case) {
    for enters_attacking in [false, true] {
        let mut g = table();
        let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        if c.name == "Merchant Ship" {
            // Its controller needs an Island to keep the Ship and the
            // defending player needs one for a legal attack declaration.
            let island = CardDefinitionBuilder::new(CardId::new(), "Island")
                .card_types(vec![CardType::Land])
                .subtypes(vec![ironsmith::Subtype::Island])
                .build();
            for p in [A, B] {
                g.create_object_from_definition(&island, p, Zone::Battlefield);
            }
        }
        let (mut combat, mut q) = if enters_attacking {
            let mut combat = CombatState::default();
            combat.attackers.push(AttackerInfo {
                creature: x,
                target: AttackTarget::Player(B),
            });
            (combat, TriggerQueue::new())
        } else {
            declare(&mut g, &[x])
        };
        assert!(!q.entries.iter().any(|e| e.source == x));
        g.turn.step = Some(Step::DeclareBlockers);
        ironsmith::apply_blocker_declarations(&mut g, &mut combat, &mut q, &[], B).unwrap();
        assert!(q.entries.iter().any(|e| e.source == x));
    }
}

pub(super) fn run(c: &Case) {
    let key = c.scenario.strip_prefix("shared:").unwrap_or(&c.scenario);
    let mut fields = key.split(':');
    let kind = fields.next().unwrap();
    let detail = fields.next().unwrap_or(kind);
    match kind {
        "monarch" => match detail {
            "both" => {
                draw(c);
                transfer(false);
            }
            "draw" => draw(c),
            "lethal" => transfer(true),
            _ => designation(c, detail),
        },
        "raid" => raid(c, detail),
        "exalted" => exalted(c, detail),
        "training" | "battalion" => attack_trigger(c, detail),
        "unblocked" => unblocked(c),
        _ => unreachable!(),
    }
}
