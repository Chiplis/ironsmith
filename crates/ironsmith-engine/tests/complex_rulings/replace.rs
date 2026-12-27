//! Compare triggered abilities with entry replacements, stack simultaneous
//! modifiers, and check the final properties of each created token.
use super::*;
use CounterType::{Charge, MinusOneMinusOne as MINUS, PlusOnePlusOne as PLUS};
use Subtype::{Rogue, Warrior, Wizard};
use ironsmith::decision::SelectFirstDecisionMaker;
use ironsmith::decisions::context::SelectOptionsContext;
use ironsmith::effects::{CreateTokenEffect, execute_effect};
use ironsmith::{
    Ability, DecisionMaker, Effect, EffectContext, EffectExecutor, StaticAbility, Subtype,
    Supertype, TriggerQueue,
};

fn entering(kind: CounterType, n: u32, tribe: Subtype) -> CardDefinitionBuilder {
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Arriving creature")
        .card_types(vec![CardType::Creature])
        .subtypes(vec![tribe])
        .power_toughness(PowerToughness::fixed(1, 1));
    if n > 0 {
        b = b.with_ability(Ability::static_ability(
            StaticAbility::enters_with_counters(kind, n),
        ));
    }
    b
}

fn enter(g: &mut GameState, d: &CardDefinition, owner: PlayerId) -> ObjectId {
    let hand = g.create_object_from_definition(d, owner, Zone::Hand);
    let stable = g.object(hand).unwrap().stable_id;
    let result = g
        .move_object_with_etb_processing_with_dm(
            hand,
            Zone::Battlefield,
            &mut SelectFirstDecisionMaker,
        )
        .unwrap();
    assert!(!result.pending && result.programs.is_empty());
    let id = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.battlefield.contains(&id));
    id
}

// Trigger modifiers must change the queued ability but never the tapped
// state or the intrinsic "enters with" counter on the very same creature.
fn trigger_boundary(case: usize, triggers: usize) {
    let modifier = card(case);
    let tribe = match case {
        36153 => Subtype::Ally,
        69580 => Subtype::Bird,
        _ => Wizard,
    };
    let d = entering(PLUS, 1, tribe)
        .supertypes(vec![Supertype::Legendary])
        .with_ability(Ability::static_ability(
            StaticAbility::enters_tapped_ability(),
        ))
        .with_etb(vec![Effect::gain_life(1)])
        .build();
    for active in [false, true] {
        let mut g = game();
        if active {
            g.create_object_from_definition(&modifier, A, Zone::Battlefield);
        }
        let id = enter(&mut g, &d, A);
        assert_eq!(g.counter_count(id, PLUS), 1);
        assert!(g.is_tapped(id));
        let mut q = TriggerQueue::new();
        ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert_eq!(
            q.entries.iter().filter(|e| e.source == id).count(),
            if active { triggers } else { 1 },
            "r{case} modifier active: {active}"
        );
    }
}

// Each token gets its own intrinsic entry replacement and the instruction's
// tapped flag. Doubling Season and Primal Vigor also double the counters.
fn tokens(case: usize, stacking: bool) {
    let modifier = card(case);
    let token = entering(PLUS, 2, Warrior).token().flying().build();
    for copies in 0..=if stacking { 3 } else { 1 } {
        let mut g = game();
        for _ in 0..copies {
            g.create_object_from_definition(&modifier, A, Zone::Battlefield);
        }
        let multiplier = if case == 46485 { 3_usize } else { 2_usize };
        for p in [A, B] {
            let before = g.battlefield.len();
            let mut ctx = EffectContext::new_default(g.new_object_id(), p);
            CreateTokenEffect::you(token.clone(), 2)
                .tapped()
                .execute(&mut g, &mut ctx)
                .unwrap();
            let global = matches!(case, 50120 | 50123);
            let factor = if global || p == A {
                multiplier.pow(copies)
            } else {
                1
            };
            assert_eq!(
                g.battlefield.len() - before,
                2 * factor,
                "r{case} copies={copies}, controller={p:?}"
            );
            let counters = if global || matches!(case, 18004 | 18005) {
                2 * factor as u32
            } else {
                2
            };
            for &id in g.battlefield.iter().skip(before) {
                assert_eq!(g.current_controller(id), Some(p));
                assert!(g.is_tapped(id));
                assert!(g.current_has_subtype(id, Warrior));
                assert_eq!(g.counter_count(id, PLUS), counters);
                assert_eq!(g.current_power(id), Some(1 + counters as i32));
            }
        }
    }
}

fn tribal(case: usize, tribe: Subtype, stacking: bool) {
    let modifier = card(case);
    for copies in 0..=if stacking { 2 } else { 1 } {
        let mut g = game();
        for _ in 0..copies {
            g.create_object_from_definition(&modifier, A, Zone::Battlefield);
        }
        for (player, ty, extra) in [(A, tribe, copies), (B, tribe, 0), (A, Subtype::Bird, 0)] {
            for n in [0, 3] {
                let id = enter(&mut g, &entering(PLUS, n, ty).build(), player);
                assert_eq!(
                    g.counter_count(id, PLUS),
                    n + extra,
                    "r{case} {copies} {player:?} {ty:?} {n}"
                );
            }
        }
    }
}

fn entry_modifier(case: usize, kind: CounterType, expected: u32, global: bool) {
    let modifier = card(case);
    let d = entering(kind, 3, Warrior)
        .power_toughness(PowerToughness::fixed(6, 6))
        .build();
    let mut g = game();
    let initial = enter(&mut g, &d, A);
    g.create_object_from_definition(&modifier, A, Zone::Battlefield);
    assert_eq!(g.counter_count(initial, kind), 3);
    for player in [A, B] {
        let id = enter(&mut g, &d, player);
        assert_eq!(
            g.counter_count(id, kind),
            if global || player == A { expected } else { 3 },
            "r{case} {player:?}"
        );
    }
}

fn place(
    g: &mut GameState,
    source: ObjectId,
    kind: CounterType,
    n: i32,
    dm: &mut dyn DecisionMaker,
) {
    let mut ctx = EffectContext::new(source, A, dm);
    execute_effect(g, &Effect::put_counters_on_source(kind, n), &mut ctx).unwrap();
}

fn stack(case: usize, kind: CounterType, totals: [u32; 4]) {
    let mut g = game();
    let modifier = card(case);
    for (copies, expected) in totals.into_iter().enumerate() {
        if copies != 0 {
            g.create_object_from_definition(&modifier, A, Zone::Battlefield);
        }
        let id = creature(&mut g, "Counter recipient", 6, 6);
        place(&mut g, id, kind, 3, &mut SelectFirstDecisionMaker);
        assert_eq!(
            g.counter_count(id, kind),
            expected,
            "r{case} {copies} modifiers"
        );
    }
}

struct Order {
    last: bool,
    decisions: usize,
}
impl DecisionMaker for Order {
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        assert_eq!(c.player, A);
        self.decisions += 1;
        let mut legal = c.options.iter().filter(|o| o.legal);
        vec![
            if self.last {
                legal.next_back()
            } else {
                legal.next()
            }
            .unwrap()
            .index,
        ]
    }
}

// Add one and double are noncommutative. Both totals must be reachable
// by the affected player even when the permanents' timestamps are reversed.
fn ordering(first: usize, second: usize) {
    let modifiers = [card(first), card(second)];
    let mut values = vec![];
    for last in [false, true] {
        let mut g = game();
        for m in &modifiers {
            g.create_object_from_definition(m, A, Zone::Battlefield);
        }
        let id = creature(&mut g, "Counter recipient", 2, 2);
        let mut dm = Order { last, decisions: 0 };
        place(&mut g, id, PLUS, 3, &mut dm);
        assert_eq!(dm.decisions, 1);
        values.push(g.counter_count(id, PLUS));
    }
    values.sort_unstable();
    assert_eq!(values, [7, 8]);
}

// Annie Joins Up
#[test]
fn r2530() {
    trigger_boundary(2530, 2);
}

// Delney, Streetwise Lookout
#[test]
fn r16380() {
    trigger_boundary(16380, 2);
}

// Doorkeeper Thrull
#[test]
fn r17932() {
    trigger_boundary(17932, 0);
}

// Echoes of Eternity
#[test]
fn r19439() {
    trigger_boundary(19439, 2);
}

// Elesh Norn, Mother of Machines
#[test]
fn r19910() {
    trigger_boundary(19910, 2);
}

// Gandalf the White
#[test]
fn r25820() {
    trigger_boundary(25820, 2);
}

// Hushbringer
#[test]
fn r31899() {
    trigger_boundary(31899, 0);
}

// Karn, Argent Defender
#[test]
fn r36047() {
    trigger_boundary(36047, 0);
}

// Katara, the Fearless
#[test]
fn r36153() {
    trigger_boundary(36153, 2);
}

// Naban, Dean of Iteration
#[test]
fn r44308() {
    trigger_boundary(44308, 2);
}

// Panharmonicon
#[test]
fn r47883() {
    trigger_boundary(47883, 2);
}

// Starfield Vocalist
#[test]
fn r62365() {
    trigger_boundary(62365, 2);
}

// Tocatli Honor Guard
#[test]
fn r68874() {
    trigger_boundary(68874, 0);
}

// Torpor Orb
#[test]
fn r69222() {
    trigger_boundary(69222, 0);
}

// Traveling Chocobo
#[test]
fn r69580() {
    trigger_boundary(69580, 2);
}

// Yarok, the Desecrated
#[test]
fn r76306() {
    trigger_boundary(76306, 2);
}

// Adrix and Nev, Twincasters
#[test]
fn r602() {
    tokens(602, false);
}

// Doubling Season
#[test]
fn r18004() {
    tokens(18004, false);
}

// Elspeth, Storm Slayer
#[test]
fn r20092() {
    tokens(20092, false);
}

// Exalted Sunborn
#[test]
fn r21816() {
    tokens(21816, false);
}

// Mondrak, Glory Dominus
#[test]
fn r43390() {
    tokens(43390, false);
}

// Ojer Taq, Deepest Foundation // Temple of Civilization
#[test]
fn r46485() {
    tokens(46485, false);
}

// Parallel Lives
#[test]
fn r47949() {
    tokens(47949, false);
}

// Primal Vigor
#[test]
fn r50123() {
    tokens(50123, false);
}

// Bard, King of Dale
#[test]
fn r5253() {
    tokens(5253, false);
}

// Anointed Procession
#[test]
fn r2556() {
    tokens(2556, false);
}

// Anointed Procession
#[test]
fn r2557() {
    tokens(2557, true);
}

// Parallel Lives
#[test]
fn r47950() {
    tokens(47950, true);
}

// Primal Vigor
#[test]
fn r50120() {
    tokens(50120, true);
}

// Doubling Season
#[test]
fn r18005() {
    tokens(18005, true);
}

// Bramblewood Paragon
#[test]
fn r8247() {
    tribal(8247, Warrior, false);
}

// Bramblewood Paragon
#[test]
fn r8249() {
    tribal(8249, Warrior, true);
}

// Oona's Blackguard
#[test]
fn r46888() {
    tribal(46888, Rogue, false);
}

// Oona's Blackguard
#[test]
fn r46890() {
    tribal(46890, Rogue, true);
}

// Sage of Fables
#[test]
fn r55533() {
    tribal(55533, Wizard, false);
}

// Sage of Fables
#[test]
fn r55535() {
    tribal(55535, Wizard, true);
}

// Branching Evolution
#[test]
fn r8270() {
    entry_modifier(8270, PLUS, 6, false);
}

// Conclave Mentor
#[test]
fn r12669() {
    entry_modifier(12669, PLUS, 4, false);
}

// Doubling Season
#[test]
fn r18003() {
    entry_modifier(18003, Charge, 6, false);
}

// Primal Vigor
#[test]
fn r50122() {
    entry_modifier(50122, PLUS, 6, true);
}

// Vizier of Remedies
#[test]
fn r73483() {
    entry_modifier(73483, MINUS, 2, false);
}

// Winding Constrictor
#[test]
fn r75407() {
    entry_modifier(75407, Charge, 4, false);
}

// Branching Evolution
#[test]
fn r8272() {
    stack(8272, PLUS, [3, 6, 12, 24]);
}

// Conclave Mentor
#[test]
fn r12671() {
    stack(12671, PLUS, [3, 4, 5, 6]);
}

// Hardened Scales
#[test]
fn r29872() {
    stack(29872, PLUS, [3, 4, 5, 6]);
}

// Vizier of Remedies
#[test]
fn r73479() {
    stack(73479, MINUS, [3, 2, 1, 0]);
}

// Winding Constrictor
#[test]
fn r75409() {
    stack(75409, Charge, [3, 4, 5, 6]);
}

// Branching Evolution
#[test]
fn r8271() {
    ordering(8271, 29874);
}

// Hardened Scales
#[test]
fn r29874() {
    ordering(29874, 8271);
}

// Winding Constrictor
#[test]
fn r75408() {
    let mut g = game();
    let subject = creature(&mut g, "Counter recipient", 2, 2);
    g.create_object_from_definition(&card(75408), A, Zone::Battlefield);
    // Two separate instructions within the same resolution.
    let mut ctx = EffectContext::new_default(subject, A);
    for total in [2, 4] {
        execute_effect(&mut g, &Effect::put_counters_on_source(PLUS, 1), &mut ctx).unwrap();
        assert_eq!(g.counter_count(subject, PLUS), total);
    }
    let other = creature(&mut g, "Single placement", 2, 2);
    place(&mut g, other, PLUS, 2, &mut SelectFirstDecisionMaker);
    assert_eq!(g.counter_count(other, PLUS), 3);
}
