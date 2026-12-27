//! Life-gain event cardinality. Exercise actual life changes and trigger discovery,
//! stopping before optional payments, target selection, and trigger resolution.
use super::*;
use ironsmith::effect::Value;
use ironsmith::effects::{GainLifeEffect, LoseLifeEffect};
use ironsmith::events::{LifeGainEvent, LifeLossEvent};
use ironsmith::{EffectContext, EffectExecutor, ObjectFilter, PlayerFilter, check_triggers};

#[derive(Clone, Copy)]
enum Response {
    Controller,
    Opponent,
    PlusOne,
}

#[derive(Clone, Copy, Debug)]
enum Change {
    Gain(i32),
    CountCreatures,
    Lose(i32),
}

fn check_changes(id: usize, response: Response, changes: &[Change]) {
    let watcher = card(id);
    for &change in changes {
        // The inverse player is a negative control for both triggers and replacements.
        for player in [A, B] {
            let mut g = game();
            let observer = g.create_object_from_definition(&watcher, A, Zone::Battlefield);
            let source = g.new_object_id();
            for _ in 0..4 {
                creature(&mut g, "Test Witness", 1, 1);
            }
            let mut ctx = EffectContext::new_default(source, player);
            let (outcome, delta) = match change {
                Change::Gain(n) => (GainLifeEffect::you(n).execute(&mut g, &mut ctx).unwrap(), n),
                Change::CountCreatures => {
                    let amount = Value::Count(ObjectFilter::creature().named("Test Witness"));
                    (
                        GainLifeEffect::you(amount)
                            .execute(&mut g, &mut ctx)
                            .unwrap(),
                        4,
                    )
                }
                Change::Lose(n) => (
                    LoseLifeEffect::new(
                        Value::Fixed(n),
                        ironsmith::ChooseSpec::Player(PlayerFilter::You),
                    )
                    .execute(&mut g, &mut ctx)
                    .unwrap(),
                    -n,
                ),
            };
            let bonus = i32::from(matches!(response, Response::PlusOne) && player == A);
            let expected = delta + bonus;
            assert_eq!(
                g.player(player).unwrap().life,
                20 + expected,
                "{player:?} {change:?}"
            );
            let events: Vec<_> = outcome
                .events
                .iter()
                .filter_map(|event| {
                    if let Some(gain) = event.downcast::<LifeGainEvent>() {
                        Some((gain.player, gain.amount as i32))
                    } else {
                        event
                            .downcast::<LifeLossEvent>()
                            .map(|loss| (loss.player, -(loss.amount as i32)))
                    }
                })
                .collect();
            assert_eq!(events, [(player, expected)], "{player:?} {change:?}");
            let count = outcome
                .events
                .iter()
                .flat_map(|event| check_triggers(&g, event))
                .filter(|entry| entry.source == observer && entry.controller == A)
                .count();
            let reacts = match response {
                Response::Controller => player == A,
                Response::Opponent => player == B,
                Response::PlusOne => false,
            };
            assert_eq!(count, usize::from(reacts), "{player:?} {change:?}");
        }
    }
}

fn fixed(id: usize) {
    check_changes(
        id,
        Response::Controller,
        &[Change::Gain(1), Change::Gain(8)],
    );
}

fn counted(id: usize) {
    check_changes(id, Response::Controller, &[Change::CountCreatures]);
}

fn both(id: usize) {
    fixed(id);
    counted(id);
}

fn boost(id: usize) {
    check_changes(
        id,
        Response::PlusOne,
        &[Change::Gain(1), Change::Gain(4), Change::CountCreatures],
    );
}

fn opponent(id: usize) {
    check_changes(id, Response::Opponent, &[Change::CountCreatures]);
}

fn swing(id: usize) {
    check_changes(
        id,
        Response::Controller,
        &[
            Change::Gain(1),
            Change::Gain(5),
            Change::Lose(1),
            Change::Lose(5),
        ],
    );
}

#[test]
fn r727() {
    fixed(727);
}

#[test]
fn r1322() {
    fixed(1322);
}

#[test]
fn r2327() {
    boost(2327);
}

#[test]
fn r3093() {
    counted(3093);
}

#[test]
fn r4209() {
    counted(4209);
}

#[test]
fn r6282() {
    boost(6282);
}

#[test]
fn r7091() {
    fixed(7091);
}

#[test]
fn r7154() {
    fixed(7154);
}

#[test]
fn r7342() {
    both(7342);
}

#[test]
fn r10457() {
    counted(10457);
}

#[test]
fn r11351() {
    counted(11351);
}

#[test]
fn r11803() {
    fixed(11803);
}

#[test]
fn r15551() {
    fixed(15551);
}

#[test]
fn r17096() {
    fixed(17096);
}

#[test]
fn r18614() {
    fixed(18614);
}

#[test]
fn r19880() {
    counted(19880);
}

#[test]
fn r20794() {
    counted(20794);
}

#[test]
fn r21076() {
    both(21076);
}

#[test]
fn r21394() {
    fixed(21394);
}

#[test]
fn r21824() {
    fixed(21824);
}

#[test]
fn r21886() {
    counted(21886);
}

#[test]
fn r23531() {
    counted(23531);
}

#[test]
fn r26723() {
    counted(26723);
}

#[test]
fn r30448() {
    both(30448);
}

#[test]
fn r30806() {
    boost(30806);
}

#[test]
fn r31356() {
    boost(31356);
}

#[test]
fn r36201() {
    opponent(36201);
}

#[test]
fn r37163() {
    boost(37163);
}

#[test]
fn r38421() {
    counted(38421);
}

#[test]
fn r38558() {
    boost(38558);
}

#[test]
fn r40097() {
    counted(40097);
}

#[test]
fn r40778() {
    counted(40778);
}

#[test]
fn r42439() {
    counted(42439);
}

#[test]
fn r44650() {
    counted(44650);
}

#[test]
fn r44813() {
    counted(44813);
}

#[test]
fn r46659() {
    fixed(46659);
}

#[test]
fn r48564() {
    boost(48564);
}

#[test]
fn r51060() {
    counted(51060);
}

#[test]
fn r56020() {
    counted(56020);
}

#[test]
fn r56657() {
    fixed(56657);
}

#[test]
fn r57133() {
    fixed(57133);
}

#[test]
fn r61114() {
    counted(61114);
}

#[test]
fn r66741() {
    counted(66741);
}

#[test]
fn r70286() {
    counted(70286);
}

#[test]
fn r72084() {
    counted(72084);
}

#[test]
fn r72125() {
    fixed(72125);
}

#[test]
fn r73411() {
    counted(73411);
}

#[test]
fn r73554() {
    counted(73554);
}

#[test]
fn r74060() {
    fixed(74060);
}

#[test]
fn r74592() {
    swing(74592);
}
