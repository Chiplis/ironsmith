//! CR 610.3 (duration) and CR 607 (linked triggers) give opposite answers
//! when the source is removed in response to the enters trigger.
use super::*;
use ironsmith::{
    ChooseSpec, DecisionMaker, Effect, StackEntry, Target, TriggerQueue,
    decisions::context::{BooleanContext, TargetsContext},
    effects::MoveToZoneEffect,
    game_loop::{put_triggers_on_stack_with_dm, resolve_stack_entry_with},
};

struct Pick(ObjectId);
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, ctx: &BooleanContext) -> bool {
        ctx.can_accept
    }
    fn decide_targets(&mut self, _: &GameState, ctx: &TargetsContext) -> Vec<Target> {
        let victim = Target::Object(self.0);
        assert!(
            ctx.requirements
                .iter()
                .any(|r| r.legal_targets.contains(&victim)),
            "specified permanent must be a legal target"
        );
        vec![victim]
    }
}

fn resolve(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}

fn triggers(g: &mut GameState, dm: &mut Pick) {
    put_triggers_on_stack_with_dm(g, &mut TriggerQueue::new(), dm).unwrap();
}

// A resolving removal ability puts the source in its owner's graveyard.
// Unlike direct mutation this goes through normal zone-change processing.
fn remove(g: &mut GameState, source: ObjectId, remover: ObjectId, dm: &mut Pick) {
    let stable = g.object(source).unwrap().stable_id;
    let effect = Effect::new(MoveToZoneEffect::new(
        ChooseSpec::SpecificObject(source),
        Zone::Graveyard,
        false,
    ));
    g.stack.push(StackEntry::ability(remover, B, vec![effect]));
    resolve(g, dm);
    let gone = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(gone).unwrap().zone, Zone::Graveyard);
}

fn enter(g: &mut GameState, definition: &CardDefinition, dm: &mut Pick, mass: bool) -> ObjectId {
    let spell = g.create_object_from_definition(definition, A, Zone::Stack);
    let stable = g.object(spell).unwrap().stable_id;
    g.stack.push(StackEntry::new(spell, A));
    resolve(g, dm);
    let source = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(source).unwrap().zone, Zone::Battlefield);
    triggers(g, dm);
    assert_eq!(g.stack.len(), 1, "one pending enters trigger");
    if !mass {
        assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(dm.0)]);
    }
    source
}

#[derive(PartialEq, Eq)]
enum Exile {
    UntilLeaves,
    MassUntilLeaves,
    SeparateTriggers,
}
use Exile::*;

fn check(id: usize, kind: Exile) {
    let mut g = game();
    let def = card(id);
    let remover = g.create_object_from_definition(
        &CardDefinitionBuilder::new(CardId::new(), "Remover")
            .card_types(vec![CardType::Land])
            .build(),
        B,
        Zone::Battlefield,
    );
    let victim = CardDefinitionBuilder::new(CardId::new(), "Test construct")
        .card_types(vec![CardType::Artifact, CardType::Creature])
        .power_toughness(PowerToughness::fixed(5, 5))
        .build();
    let owner = if matches!(id, 40916 | 48720) { A } else { B };
    let target = g.create_object_from_definition(&victim, owner, Zone::Battlefield);
    if id == 57064 {
        g.tap(target);
    } // Seal Away
    // Whole-board and same-name effects also have an untargeted victim.
    let sibling = (kind == MassUntilLeaves || matches!(id, 16608 | 16812)).then(|| {
        let other = g.create_object_from_definition(&victim, owner, Zone::Battlefield);
        (other, g.object(other).unwrap().stable_id)
    });
    let mut dm = Pick(target);
    let source = enter(&mut g, &def, &mut dm, kind == MassUntilLeaves);
    let stable = g.object(target).unwrap().stable_id;
    let current = |g: &GameState| g.find_object_by_stable_id(stable).unwrap();
    let zone = |g: &GameState| g.object(current(g)).unwrap().zone;

    // Control: the very same trigger must exile the permanent if left alone.
    let mut control = g.clone();
    resolve(&mut control, &mut dm);
    assert_eq!(
        zone(&control),
        Zone::Exile,
        "uninterrupted trigger must exile"
    );

    if let Some((_, key)) = sibling {
        let other = control.find_object_by_stable_id(key).unwrap();
        assert_eq!(
            control.object(other).unwrap().zone,
            Zone::Exile,
            "secondary victim"
        );
    }

    // Two instances with identical names must track their own cards.
    if matches!(id, 5110 | 5117 | 46214) {
        let v2 = control.create_object_from_definition(&victim, B, Zone::Battlefield);
        let stable2 = control.object(v2).unwrap().stable_id;
        let mut dm2 = Pick(v2);
        let other = enter(&mut control, &def, &mut dm2, false);
        resolve(&mut control, &mut dm2);
        let zone2 = |g: &GameState| {
            g.object(g.find_object_by_stable_id(stable2).unwrap())
                .unwrap()
                .zone
        };
        assert_eq!(zone2(&control), Zone::Exile);
        remove(&mut control, other, remover, &mut dm2);
        if kind == SeparateTriggers {
            triggers(&mut control, &mut dm2);
            assert_eq!(control.stack.len(), 1);
            resolve(&mut control, &mut dm2);
        }
        assert_eq!(zone2(&control), Zone::Battlefield);
        assert_eq!(
            zone(&control),
            Zone::Exile,
            "wrong instance released its card"
        );
    }

    remove(&mut control, source, remover, &mut dm);
    if kind == SeparateTriggers {
        assert_eq!(
            zone(&control),
            Zone::Exile,
            "return must wait for the trigger"
        );
        triggers(&mut control, &mut dm);
        assert_eq!(control.stack.len(), 1);
        resolve(&mut control, &mut dm);
    }
    assert_eq!(zone(&control), Zone::Battlefield, "normal release");
    assert_ne!(
        current(&control),
        target,
        "returned permanent is a new object"
    );
    assert_eq!(
        control.controller_of(control.object(current(&control)).unwrap()),
        owner
    );

    if let Some((original, key)) = sibling {
        let other = control.find_object_by_stable_id(key).unwrap();
        assert_ne!(other, original);
        assert_eq!(control.object(other).unwrap().zone, Zone::Battlefield);
    }

    // Test branch: remove source with the enters trigger still pending.
    remove(&mut g, source, remover, &mut dm);
    triggers(&mut g, &mut dm);
    if kind == SeparateTriggers {
        assert_eq!(g.stack.len(), 2, "leave trigger above the enters trigger");
        resolve(&mut g, &mut dm);
        assert_eq!(current(&g), target, "no card to release yet");
    }
    assert_eq!(g.stack.len(), 1, "enters trigger survives source removal");
    resolve(&mut g, &mut dm);
    triggers(&mut g, &mut dm);
    assert!(g.stack.is_empty());
    if kind == SeparateTriggers {
        assert_eq!(zone(&g), Zone::Exile, "return trigger already resolved");
    } else {
        assert_eq!(zone(&g), Zone::Battlefield);
        assert_eq!(
            current(&g),
            target,
            "expired duration prevents even a brief exile"
        );
    }
    if let Some((original, key)) = sibling {
        let other = g.find_object_by_stable_id(key).unwrap();
        if kind == SeparateTriggers {
            assert_eq!(g.object(other).unwrap().zone, Zone::Exile);
        } else {
            assert_eq!(other, original, "secondary victim should never leave");
            assert_eq!(g.object(other).unwrap().zone, Zone::Battlefield);
        }
    }
    if matches!(id, 39043 | 40467 | 49853) {
        assert_eq!(g.player(A).unwrap().life, 22, "life gain still resolves");
    }
}
#[test]
fn r1474() {
    check(1474, UntilLeaves);
}
#[test]
fn r1603() {
    check(1603, MassUntilLeaves);
}
#[test]
fn r2307() {
    check(2307, UntilLeaves);
}
#[test]
fn r3994() {
    check(3994, UntilLeaves);
}
#[test]
fn r5110() {
    check(5110, UntilLeaves);
}
#[test]
fn r5117() {
    check(5117, UntilLeaves);
}
#[test]
fn r6443() {
    check(6443, UntilLeaves);
}
#[test]
fn r8029() {
    check(8029, UntilLeaves);
}
#[test]
fn r10113() {
    check(10113, UntilLeaves);
}
#[test]
fn r11462() {
    check(11462, UntilLeaves);
}
#[test]
fn r11529() {
    check(11529, UntilLeaves);
}
#[test]
fn r12686() {
    check(12686, UntilLeaves);
}
#[test]
fn r12976() {
    check(12976, MassUntilLeaves);
}
#[test]
fn r16608() {
    check(16608, UntilLeaves);
}
#[test]
fn r16810() {
    check(16810, UntilLeaves);
}
#[test]
fn r16812() {
    check(16812, SeparateTriggers);
}
#[test]
fn r18575() {
    check(18575, UntilLeaves);
}
#[test]
fn r22489() {
    check(22489, UntilLeaves);
}
#[test]
fn r23520() {
    check(23520, SeparateTriggers);
}
#[test]
fn r26134() {
    check(26134, UntilLeaves);
}
#[test]
fn r27098() {
    check(27098, UntilLeaves);
}
#[test]
fn r31027() {
    check(31027, UntilLeaves);
}
#[test]
fn r31567() {
    check(31567, UntilLeaves);
}
#[test]
fn r34537() {
    check(34537, UntilLeaves);
}
#[test]
fn r34640() {
    check(34640, UntilLeaves);
}
#[test]
fn r35500() {
    check(35500, SeparateTriggers);
}
#[test]
fn r38467() {
    check(38467, SeparateTriggers);
}
#[test]
fn r38536() {
    check(38536, UntilLeaves);
}
#[test]
fn r39043() {
    check(39043, UntilLeaves);
}
#[test]
fn r40467() {
    check(40467, UntilLeaves);
}
#[test]
fn r40916() {
    check(40916, UntilLeaves);
}
#[test]
fn r44249() {
    check(44249, UntilLeaves);
}
#[test]
fn r46214() {
    check(46214, SeparateTriggers);
}
#[test]
fn r48720() {
    check(48720, UntilLeaves);
}
#[test]
fn r49135() {
    check(49135, MassUntilLeaves);
}
#[test]
fn r49701() {
    check(49701, UntilLeaves);
}
#[test]
fn r49853() {
    check(49853, UntilLeaves);
}
#[test]
fn r57064() {
    check(57064, UntilLeaves);
}
#[test]
fn r57067() {
    check(57067, UntilLeaves);
}
#[test]
fn r57087() {
    check(57087, UntilLeaves);
}
#[test]
fn r59175() {
    check(59175, UntilLeaves);
}
#[test]
fn r62501() {
    check(62501, UntilLeaves);
}
#[test]
fn r63096() {
    check(63096, UntilLeaves);
}
#[test]
fn r64436() {
    check(64436, UntilLeaves);
}
#[test]
fn r65887() {
    check(65887, MassUntilLeaves);
}
#[test]
fn r67851() {
    check(67851, UntilLeaves);
}
#[test]
fn r69262() {
    check(69262, UntilLeaves);
}
#[test]
fn r69534() {
    check(69534, UntilLeaves);
}
#[test]
fn r74825() {
    check(74825, UntilLeaves);
}
#[test]
fn r75024() {
    check(75024, UntilLeaves);
}
