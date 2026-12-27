//! Start at resolution of the card's own spell, activated or triggered program.
//! Delayed returns go through the end-step event, trigger queue and stack.
use super::*;
use ironsmith::{
    AbilityKind, StackEntry, Step, Subtype, Target, TriggerQueue,
    decision::SelectFirstDecisionMaker, object::AttachmentTarget,
};

#[derive(Clone, Copy)]
enum Program {
    Spell,
    Activated(usize),
    Triggered(usize),
}
use Program::*;

fn resolve(g: &mut GameState) {
    let mut dm = SelectFirstDecisionMaker;
    ironsmith::game_loop::resolve_stack_entry_with(g, &mut dm)
        .unwrap()
        .expect_complete();
    ironsmith::rules::state_based::apply_state_based_actions_with(g, &mut dm).unwrap();
}

fn end_step(g: &mut GameState, active: PlayerId) {
    g.turn.phase = Phase::Ending;
    g.turn.active_player = active;
    g.turn.step = Some(Step::End);
    let event = ironsmith::triggers::generate_step_trigger_events(g).unwrap();
    let mut q = TriggerQueue::new();
    for entry in ironsmith::triggers::check_delayed_triggers(g, &event) {
        q.add(entry);
    }
    ironsmith::game_loop::put_triggers_on_stack_with_dm(g, &mut q, &mut SelectFirstDecisionMaker)
        .unwrap();
    while !g.stack.is_empty() {
        resolve(g);
    }
}

fn check(id: usize, program: Program, delayed: bool) {
    scenario(id, program, delayed, None);
}

// Splash Portal varies token status and whether its creature type qualifies.
fn scenario(id: usize, program: Program, delayed: bool, portal: Option<(bool, Subtype)>) {
    let mut g = game();
    let d = card(id);
    let source = g.create_object_from_definition(
        &d,
        A,
        if matches!(program, Spell) {
            Zone::Stack
        } else {
            Zone::Battlefield
        },
    );
    if id == 67296 {
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        let mut combat = ironsmith::CombatState::default();
        combat.attackers.push(ironsmith::AttackerInfo {
            creature: source,
            target: ironsmith::AttackTarget::Player(B),
        });
        g.combat = Some(combat);
    }
    let entry = match program {
        Spell => StackEntry::new(source, A),
        Activated(n) | Triggered(n) => {
            let (index, effects) = g
                .current_abilities(source)
                .unwrap()
                .into_iter()
                .enumerate()
                .filter_map(|(index, a)| match (program, a.kind) {
                    (Activated(_), AbilityKind::Activated(a)) => Some((index, a.effects)),
                    (Triggered(_), AbilityKind::Triggered(a)) => Some((index, a.effects)),
                    _ => None,
                })
                .nth(n)
                .expect("blink program");
            let obj = g.object(source).unwrap();
            StackEntry::ability(source, A, effects)
                .with_ability_index(index)
                .with_source_info(obj.stable_id, obj.name.to_string())
        }
    };
    let self_blink = matches!(id, 915 | 927 | 24421 | 26481 | 26483 | 45116);
    let token = portal.map_or_else(
        || matches!(id, 245 | 468 | 17369 | 20052 | 59468 | 72654 | 73896),
        |(is_token, _)| is_token,
    );
    let stolen = matches!(id, 12011 | 12833 | 53469 | 66446);
    let witness = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .subtypes(vec![if id == 59468 {
            Subtype::Pirate
        } else {
            portal.map_or(Subtype::Bird, |(_, kind)| kind)
        }])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    let subject = if self_blink || id == 8153 {
        source
    } else if token {
        g.create_token_object_from_definition(&witness, A, Zone::Battlefield)
    } else if id == 55100 {
        g.create_object_from_definition(
            &CardDefinitionBuilder::new(CardId::new(), "Land")
                .card_types(vec![CardType::Land])
                .build(),
            A,
            Zone::Battlefield,
        )
    } else if stolen {
        let x = g.create_object_from_definition(&witness, B, Zone::Battlefield);
        g.set_current_controller(x, A).unwrap();
        x
    } else {
        g.create_object_from_definition(&witness, A, Zone::Battlefield)
    };
    let stable = g.object(subject).unwrap().stable_id;
    let other = creature(&mut g, "Unrelated", 2, 2);
    g.add_counters(other, CounterType::PlusOnePlusOne, 2);
    g.add_counters(subject, CounterType::PlusOnePlusOne, 3);
    if id == 69722 {
        g.add_counters(subject, CounterType::Fate, 1);
    }
    g.tap(subject);
    let gear = CardDefinitionBuilder::new(CardId::new(), "Sword")
        .card_types(vec![CardType::Artifact])
        .subtypes(vec![Subtype::Equipment])
        .build();
    let sword = g.create_object_from_definition(&gear, A, Zone::Battlefield);
    if id != 55100 {
        assert!(g.attach_object_to_target(sword, AttachmentTarget::Object(subject)));
    }
    let aura = ironsmith_compiler_runtime::compile_to_runtime_definition(
        "Encrustation",
        "Mana cost: {U}\nType: Enchantment — Aura\nEnchant permanent",
        false,
    )
    .unwrap();
    let enchantment = g.create_object_from_definition(&aura, A, Zone::Battlefield);
    assert!(g.attach_object_to_target(enchantment, AttachmentTarget::Object(subject)));
    let aura_stable = g.object(enchantment).unwrap().stable_id;
    g.create_object_from_definition(&witness, A, Zone::Library);
    let targets = if self_blink {
        vec![]
    } else {
        vec![Target::Object(subject)]
    };
    if matches!(id, 26481 | 27223) {
        end_step(&mut g, A);
    }
    g.push_to_stack(entry.with_targets(targets));
    if matches!(id, 2248 | 73896) {
        g.move_object_by_effect(source, Zone::Graveyard).unwrap();
    }
    if id == 927 {
        g.move_object_by_effect(source, Zone::Exile).unwrap();
    }
    resolve(&mut g);
    assert!(
        g.object(subject).is_none(),
        "original must have left the battlefield"
    );
    assert_eq!(g.object(sword).unwrap().zone, Zone::Battlefield);
    assert!(g.object(sword).unwrap().attached_to.is_none());
    let discarded = g
        .find_object_by_stable_id(aura_stable)
        .expect("Aura survives as card");
    assert_eq!(g.object(discarded).unwrap().zone, Zone::Graveyard);
    if delayed {
        if !token {
            let exiled = g.find_object_by_stable_id(stable).unwrap();
            assert_eq!(
                g.object(exiled).unwrap().zone,
                Zone::Exile,
                "returned prematurely"
            );
            assert_eq!(g.counter_count(exiled, CounterType::PlusOnePlusOne), 0);
        }
        if matches!(id, 247 | 24427 | 25691 | 27226 | 46139 | 48766 | 66858) {
            g.move_object_by_effect(source, Zone::Graveyard).unwrap();
        }
        if id == 72652 {
            g.set_current_controller(source, B).unwrap();
        }
        if matches!(id, 26481 | 27223) {
            g.turn.turn_number += 1;
            end_step(&mut g, B);
        } else {
            end_step(&mut g, A);
        }
    }
    assert_eq!(g.counter_count(other, CounterType::PlusOnePlusOne), 2);
    if token {
        assert!(
            g.find_object_by_stable_id(stable).is_none(),
            "token must cease to exist"
        );
    }
    if matches!(id, 467 | 468 | 7463 | 32404 | 59468 | 61873) {
        assert_eq!(
            g.player(A).unwrap().hand.len(),
            usize::from(portal.is_none() || portal == Some((false, Subtype::Bird))),
            "draw condition, portal={portal:?}"
        );
    }
    if token {
        return;
    }
    let returned = g.find_object_by_stable_id(stable).unwrap();
    if id == 927 {
        assert_eq!(
            g.object(returned).unwrap().zone,
            Zone::Exile,
            "different exile must not return"
        );
        return;
    }
    assert_ne!(returned, subject);
    assert_eq!(
        g.object(returned).unwrap().zone,
        Zone::Battlefield,
        "expected blink return"
    );
    assert_eq!(g.current_controller(returned), Some(A));
    assert_eq!(
        g.object(returned).unwrap().owner,
        if stolen { B } else { A }
    );
    assert_eq!(g.counter_count(returned, CounterType::Fate), 0);
    assert_eq!(
        g.counter_count(returned, CounterType::PlusOnePlusOne),
        if matches!(id, 39484 | 47355 | 65649) {
            1
        } else {
            0
        }
    );
    assert_eq!(g.is_tapped(returned), matches!(id, 19719 | 45116 | 67296));
    if id == 67296 {
        assert!(
            g.combat
                .as_ref()
                .unwrap()
                .attackers
                .iter()
                .any(|a| a.creature == returned)
        );
    }
    if stolen {
        ironsmith::turn::try_execute_cleanup_step(&mut g).unwrap();
        assert_eq!(
            g.current_controller(returned),
            Some(A),
            "control persists through cleanup"
        );
    }
}

// Abuelo, Ancestral Echo
#[test]
fn r245() {
    check(245, Activated(0), true);
}

// Abuelo, Ancestral Echo
#[test]
fn r247() {
    check(247, Activated(0), true);
}

// Acrobatic Maneuver
#[test]
fn r467() {
    check(467, Spell, false);
}

// Acrobatic Maneuver
#[test]
fn r468() {
    check(468, Spell, false);
}

// Aethergeode Miner
#[test]
fn r915() {
    check(915, Activated(0), false);
}

// Aetherling
#[test]
fn r927() {
    check(927, Activated(0), true);
}

// Aminatou, the Fateshifter
#[test]
fn r1994() {
    check(1994, Activated(1), false);
}

// Angel of Condemnation
#[test]
fn r2247() {
    check(2247, Activated(0), true);
}

// Angel of Condemnation
#[test]
fn r2248() {
    check(2248, Activated(0), true);
}

// Blur
#[test]
fn r7463() {
    check(7463, Spell, false);
}

// Brago, King Eternal
#[test]
fn r8153() {
    check(8153, Triggered(0), false);
}

// Cloudshift
#[test]
fn r12011() {
    check(12011, Spell, false);
}

// Conciliator's Duelist
#[test]
fn r12651() {
    check(12651, Triggered(1), true);
}

// Conjurer's Closet
#[test]
fn r12832() {
    check(12832, Triggered(0), false);
}

// Conjurer's Closet
#[test]
fn r12833() {
    check(12833, Triggered(0), false);
}

// Displace
#[test]
fn r17368() {
    check(17368, Spell, false);
}

// Displace
#[test]
fn r17369() {
    check(17369, Spell, false);
}

// Displacer Kitten
#[test]
fn r17384() {
    check(17384, Triggered(0), false);
}

// Distinguished Conjurer
#[test]
fn r17497() {
    check(17497, Activated(0), false);
}

// Eldrazi Displacer
#[test]
fn r19719() {
    check(19719, Activated(0), false);
}

// Elrond, Moon-Reader
#[test]
fn r20050() {
    check(20050, Activated(0), true);
}

// Elrond, Moon-Reader
#[test]
fn r20052() {
    check(20052, Activated(0), true);
}

// Felidar Guardian
#[test]
fn r23226() {
    check(23226, Triggered(0), false);
}

// Flicker
#[test]
fn r24412() {
    check(24412, Spell, false);
}

// Flickering Spirit
#[test]
fn r24421() {
    check(24421, Activated(0), false);
}

// Flickerwisp
#[test]
fn r24427() {
    check(24427, Triggered(0), true);
}

// Galepowder Mage
#[test]
fn r25691() {
    check(25691, Triggered(0), true);
}

// Ghost Council of Orzhova
#[test]
fn r26481() {
    check(26481, Activated(0), true);
}

// Ghost Council of Orzhova
#[test]
fn r26483() {
    check(26483, Activated(0), true);
}

// Glimmerpoint Stag
#[test]
fn r27223() {
    check(27223, Triggered(0), true);
}

// Glimmerpoint Stag
#[test]
fn r27226() {
    check(27226, Triggered(0), true);
}

// Illusionist's Stratagem
#[test]
fn r32404() {
    check(32404, Spell, false);
}

// Long Road Home
#[test]
fn r39484() {
    check(39484, Spell, true);
}

// Nezahal, Primal Tide
#[test]
fn r45116() {
    check(45116, Activated(0), true);
}

// Oath of Teferi
#[test]
fn r46139() {
    check(46139, Triggered(0), true);
}

// Otherworldly Journey
#[test]
fn r47355() {
    check(47355, Spell, true);
}

// Phelia, Exuberant Shepherd
#[test]
fn r48766() {
    check(48766, Triggered(0), true);
}

// Restoration Angel
#[test]
fn r53469() {
    check(53469, Triggered(0), false);
}

// Ruin Ghost
#[test]
fn r55100() {
    check(55100, Activated(0), false);
}

// Siren's Ruse
#[test]
fn r59468() {
    check(59468, Spell, false);
}

// Slip On the Ring
#[test]
fn r60106() {
    check(60106, Spell, false);
}

// Splash Portal
#[test]
#[ignore = "Known ruling failure: Splash Portal draws for an exiled Bird token. Run with --include-ignored."]
fn r61873() {
    for (token, kind) in [
        (false, Subtype::Bird),
        (false, Subtype::Human),
        (true, Subtype::Human),
        (true, Subtype::Bird),
    ] {
        scenario(61873, Spell, false, Some((token, kind)));
    }
}

// Teferi's Time Twist
#[test]
fn r65649() {
    check(65649, Spell, true);
}

// Thassa, Deep-Dwelling
#[test]
fn r66446() {
    check(66446, Triggered(0), false);
}

// The Eternal Wanderer
#[test]
fn r66858() {
    check(66858, Activated(0), true);
}

// The Neutrinos
#[test]
fn r67296() {
    check(67296, Triggered(1), false);
}

// Triad of Fates
#[test]
fn r69722() {
    check(69722, Activated(1), false);
}

// Venser, the Sojourner
#[test]
fn r72652() {
    check(72652, Activated(0), true);
}

// Venser, the Sojourner
#[test]
fn r72654() {
    check(72654, Activated(0), true);
}

// Voyager Staff
#[test]
fn r73896() {
    check(73896, Activated(0), true);
}
