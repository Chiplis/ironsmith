//! Resolve the tested card's static effects on an artifact creature. The other
//! effects are stand-ins for effects from spells that have already resolved.
use super::*;
use ironsmith::ability::Ability;
use ironsmith::continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer};
use ironsmith::effect::{Until, Value};
use ironsmith::object::AttachmentTarget;
use ironsmith::static_abilities::StaticAbility;

fn host(g: &mut GameState) -> ObjectId {
    let creature = CardDefinitionBuilder::new(CardId::new(), "Life Golem")
        .card_types(vec![CardType::Artifact, CardType::Creature])
        .power_toughness(PowerToughness::fixed(3, 6))
        .with_ability(Ability::static_ability(StaticAbility::lifelink()))
        .build();
    let obj = g.create_object_from_definition(&creature, A, Zone::Battlefield);
    pt(g, obj, 3, 6);
    assert!(g.object_has_ability(obj, &StaticAbility::lifelink()));
    obj
}

fn attach(g: &mut GameState, id: usize, obj: ObjectId) -> ObjectId {
    let source = g.create_object_from_definition(&card(id), A, Zone::Battlefield);
    assert!(g.attach_object_to_target(source, AttachmentTarget::Object(obj)));
    source
}

fn apply(g: &mut GameState, obj: ObjectId, modification: Modification) {
    let source = g.new_object_id();
    let effect = ContinuousEffect::new(source, A, EffectTarget::Specific(obj), modification)
        .until(Until::EndOfTurn);
    g.effect_store.continuous_effects.add_effect(effect);
}

fn set(g: &mut GameState, obj: ObjectId, p: i32, t: i32) {
    apply(
        g,
        obj,
        Modification::SetPowerToughness {
            power: Value::Fixed(p),
            toughness: Value::Fixed(t),
            sublayer: PtSublayer::Setting,
        },
    );
}

fn pt(g: &GameState, obj: ObjectId, p: i32, t: i32) {
    assert_eq!(
        (g.calculated_power(obj), g.calculated_toughness(obj)),
        (Some(p), Some(t))
    );
}

// Reattaching gives the Aura or Equipment a new timestamp. A redundant
// attempt to attach to its current host must *not* change its timestamp.
fn timestamp(id: usize, p: i32, t: i32, loses_abilities: bool) {
    let mut g = game();
    let obj = host(&mut g);
    let second = host(&mut g);
    set(&mut g, obj, 4, 7);
    pt(&g, obj, 4, 7);
    let source = attach(&mut g, id, obj);
    pt(&g, obj, p, t);
    assert_eq!(
        g.object_has_ability(obj, &StaticAbility::lifelink()),
        !loses_abilities
    );
    pt(&g, second, 3, 6);
    set(&mut g, obj, 11, 12);
    pt(&g, obj, 11, 12);
    assert!(g.attach_object_to_target(source, AttachmentTarget::Object(obj)));
    pt(&g, obj, 11, 12);
    assert!(g.attach_object_to_target(source, AttachmentTarget::Object(second)));
    pt(&g, obj, 11, 12);
    assert!(g.object_has_ability(obj, &StaticAbility::lifelink()));
    // Withercrown sets only power; the second host keeps its printed toughness.
    pt(&g, second, p, if id == 75684 { 6 } else { t });
    assert!(g.attach_object_to_target(source, AttachmentTarget::Object(obj)));
    pt(&g, obj, p, if id == 75684 { 12 } else { t });
    pt(&g, second, 3, 6);
}

fn pump(g: &mut GameState, obj: ObjectId) {
    g.add_counters(obj, CounterType::PlusOnePlusOne, 2)
        .expect("place counters");
    apply(
        g,
        obj,
        Modification::ModifyPowerToughness {
            power: 3,
            toughness: 1,
        },
    );
}

fn modifiers(id: usize, p: i32, t: i32) {
    let mut g = game();
    let first = host(&mut g);
    let second = host(&mut g);
    // Both a pump and two counters predate the Aura.
    pump(&mut g, first);
    pt(&g, first, 8, 9);
    apply(&mut g, first, Modification::SwitchPowerToughness);
    pt(&g, first, 9, 8);
    let source = attach(&mut g, id, first);
    pt(&g, first, t + 3, p + 5);
    // A second switch cancels the first.
    apply(&mut g, first, Modification::SwitchPowerToughness);
    pt(&g, first, p + 5, t + 3);
    // With the same Aura on the other host, apply modifiers in reverse order.
    assert!(g.attach_object_to_target(source, AttachmentTarget::Object(second)));
    pt(&g, first, 8, 9);
    pt(&g, second, p, t);
    apply(&mut g, second, Modification::SwitchPowerToughness);
    pump(&mut g, second);
    pt(&g, second, t + 3, p + 5);
}

// Lignify
#[test]
fn r38943() {
    let mut g = game();
    let obj = host(&mut g);
    apply(
        &mut g,
        obj,
        Modification::AddAbility(StaticAbility::flying()),
    );
    assert!(g.object_has_ability(obj, &StaticAbility::flying()));
    attach(&mut g, 38943, obj);
    assert!(!g.object_has_ability(obj, &StaticAbility::lifelink()));
    assert!(!g.object_has_ability(obj, &StaticAbility::flying()));
    apply(
        &mut g,
        obj,
        Modification::AddAbility(StaticAbility::flying()),
    );
    assert!(g.object_has_ability(obj, &StaticAbility::flying()));
    assert!(!g.object_has_ability(obj, &StaticAbility::lifelink()));
    pt(&g, obj, 0, 4);
}

#[test]
fn r38941() {
    let mut g = game();
    let obj = host(&mut g);
    apply(&mut g, obj, Modification::SwitchPowerToughness);
    pt(&g, obj, 6, 3);
    attach(&mut g, 38941, obj);
    pt(&g, obj, 4, 0);
}

// Almost Perfect
#[test]
fn r1715() {
    timestamp(1715, 9, 10, false);
}
#[test]
fn r1716() {
    modifiers(1716, 9, 10);
}

// Amphibian Downpour
#[test]
fn r2025() {
    timestamp(2025, 1, 1, true);
}
#[test]
fn r2027() {
    modifiers(2027, 1, 1);
}

// Coerced to Kill
#[test]
fn r12161() {
    timestamp(12161, 1, 1, false);
}
#[test]
fn r12162() {
    modifiers(12162, 1, 1);
}

// Darksteel Mutation
#[test]
fn r15454() {
    timestamp(15454, 0, 1, true);
}
#[test]
fn r15456() {
    modifiers(15456, 0, 1);
}

// Deep Freeze
#[test]
fn r16094() {
    timestamp(16094, 0, 4, true);
}
#[test]
fn r16095() {
    modifiers(16095, 0, 4);
}

// Eaten by Piranhas
#[test]
fn r19328() {
    timestamp(19328, 1, 1, true);
}
#[test]
fn r19329() {
    modifiers(19329, 1, 1);
}

// Ensoul Artifact
#[test]
fn r20910() {
    timestamp(20910, 5, 5, false);
}
#[test]
fn r20909() {
    modifiers(20909, 5, 5);
}

// Eye of Nidhogg
#[test]
fn r22246() {
    timestamp(22246, 4, 2, false);
}
#[test]
fn r22243() {
    modifiers(22243, 4, 2);
}

// Frogify
#[test]
fn r25176() {
    timestamp(25176, 1, 1, true);
}
#[test]
fn r25173() {
    modifiers(25173, 1, 1);
}

// Gigantiform
#[test]
fn r26799() {
    timestamp(26799, 8, 8, false);
}
#[test]
fn r26798() {
    modifiers(26798, 8, 8);
}

// Ichthyomorphosis
#[test]
fn r32202() {
    timestamp(32202, 0, 1, true);
}
#[test]
fn r32199() {
    modifiers(32199, 0, 1);
}

// Illusory Wrappings
#[test]
fn r32419() {
    modifiers(32419, 0, 2);
}

// Kasmina's Transmutation
#[test]
fn r36119() {
    timestamp(36119, 1, 1, true);
}
#[test]
fn r36117() {
    modifiers(36117, 1, 1);
}

// Kenrith's Transformation
#[test]
fn r36534() {
    timestamp(36534, 3, 3, true);
}

// Lignify
#[test]
fn r38948() {
    timestamp(38948, 0, 4, true);
}
#[test]
fn r38947() {
    modifiers(38947, 0, 4);
}

// Mightstone's Animation
#[test]
fn r42132() {
    timestamp(42132, 4, 4, false);
}
#[test]
fn r42131() {
    modifiers(42131, 4, 4);
}

// Noggle the Mind
#[test]
fn r45707() {
    timestamp(45707, 1, 1, true);
}
#[test]
fn r45706() {
    modifiers(45706, 1, 1);
}

// Octopus Umbra
#[test]
fn r46370() {
    timestamp(46370, 8, 8, false);
}
#[test]
fn r46369() {
    modifiers(46369, 8, 8);
}

// Reduce in Stature
#[test]
fn r52781() {
    timestamp(52781, 0, 2, false);
}
#[test]
fn r52780() {
    modifiers(52780, 0, 2);
}

// Reprobation
#[test]
fn r53240() {
    modifiers(53240, 0, 1);
}

// Retro-Mutation
#[test]
fn r53581() {
    timestamp(53581, 0, 1, true);
}

// Stasis Field
#[test]
fn r62499() {
    timestamp(62499, 0, 2, true);
}

// Unable to Scream
#[test]
fn r71014() {
    timestamp(71014, 0, 2, true);
}
#[test]
fn r71012() {
    modifiers(71012, 0, 2);
}

// Utter Insignificance
#[test]
fn r71888() {
    timestamp(71888, 1, 1, true);
}

// Withercrown
#[test]
fn r75684() {
    timestamp(75684, 0, 7, false);
}
#[test]
fn r75683() {
    modifiers(75683, 0, 6);
}

// Witness Protection
#[test]
fn r75697() {
    timestamp(75697, 1, 1, true);
}

// Wrecking Ball Arm
#[test]
fn r76077() {
    timestamp(76077, 7, 7, false);
}

// Zoetic Glyph
#[test]
fn r76902() {
    timestamp(76902, 5, 4, false);
}

// Belt of Giant Strength combines the earlier setter and modifier rulings.
#[test]
fn r5964() {
    let mut g = game();
    let obj = host(&mut g);
    set(&mut g, obj, 4, 7);
    pump(&mut g, obj);
    pt(&g, obj, 9, 10);
    let belt = attach(&mut g, 5964, obj);
    pt(&g, obj, 15, 13);
    pump(&mut g, obj);
    pt(&g, obj, 20, 16);
    assert!(g.detach_object_from_current_target(belt));
    pt(&g, obj, 14, 13);
}
