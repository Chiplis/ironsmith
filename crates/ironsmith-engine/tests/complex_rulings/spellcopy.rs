//! Isolate copying after announcement. Stack entries use the subject card's
//! real compiled spell or ability, with the original's choices already fixed.
//! Activation/payment and the triggering of ETB abilities are outside this fixture.
use super::*;
use ironsmith::decisions::context::{BooleanContext, TargetsContext};
use ironsmith::game_loop::{
    apply_priority_response_with_dm, extract_target_requirements_from_program_with_modes,
    resolve_stack_entry,
};
use ironsmith::game_state::TargetAssignment;
use ironsmith::triggers::Trigger;
use ironsmith::{Ability, Effect, PlayerFilter, TriggerQueue};
use ironsmith::{AbilityKind, ColorSet, DecisionMaker, ObjectKind, StackEntry, Target};

#[derive(Clone, Copy, PartialEq)]
enum Probe {
    X,
    Modes,
    Life,
    Targets,
    Color,
    Source,
}
use Probe::*;

struct Reselect(Option<Vec<Target>>);
impl DecisionMaker for Reselect {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        self.0.is_some()
    }
    fn decide_targets(&mut self, _: &GameState, ctx: &TargetsContext) -> Vec<Target> {
        assert_eq!(
            ctx.requirements
                .iter()
                .map(|r| r.min_targets)
                .sum::<usize>(),
            2
        );
        assert_eq!(
            ctx.requirements
                .iter()
                .map(|r| r.max_targets.unwrap())
                .sum::<usize>(),
            2
        );
        self.0.clone().expect("unexpected retarget")
    }
}

fn assign(g: &GameState, entry: &mut StackEntry, targets: Vec<Target>) {
    let program = entry
        .ability_effects
        .as_ref()
        .or_else(|| g.object(entry.object_id).unwrap().spell_effect.as_deref())
        .unwrap();
    let mut reqs = extract_target_requirements_from_program_with_modes(
        g,
        program,
        entry.controller,
        Some(entry.object_id),
        entry.chosen_modes.as_deref(),
    );
    assert_eq!(reqs.len(), 1);
    let req = reqs.pop().unwrap();
    for target in &targets {
        assert!(
            req.legal_targets.contains(target),
            "target {target:?} must be legal"
        );
    }
    entry.target_assignments.push(TargetAssignment {
        spec: req.spec,
        range: 0..targets.len(),
    });
    entry.targets = targets;
}

fn copying_entry(g: &mut GameState, id: usize, target: ObjectId) -> StackEntry {
    let def = card(id);
    let mut entry = match id {
        18810..=18814 | 44561 | 44563 => {
            let src = g.create_object_from_definition(&def, A, Zone::Battlefield);
            let program = g
                .object(src)
                .unwrap()
                .abilities
                .iter()
                .find_map(|a| match &a.kind {
                    AbilityKind::Triggered(t) => Some(t.effects.clone()),
                    _ => None,
                })
                .unwrap();
            StackEntry::ability(src, A, program)
        }
        26115..=26121 | 39151..=39158 | 45606..=45610 | 59063 | 59064 => {
            let zone = if (26115..=26121).contains(&id) {
                Zone::Exile
            } else {
                Zone::Battlefield
            };
            let src = g.create_object_from_definition(&def, A, zone);
            let index = match id {
                39151 | 39152 | 39156 | 39157 | 45606..=45610 => 1,
                _ => 0,
            };
            let program = g
                .object(src)
                .unwrap()
                .abilities
                .iter()
                .filter_map(|a| match &a.kind {
                    AbilityKind::Activated(t) => Some(t.effects.clone()),
                    _ => None,
                })
                .nth(index)
                .expect("copying ability");
            StackEntry::ability(src, A, program)
        }
        _ => {
            let src = g.create_object_from_definition(&def, A, Zone::Stack);
            let mut e = StackEntry::new(src, A);
            if (33276..=33283).contains(&id) {
                e.chosen_modes = Some(vec![2]);
            }
            e
        }
    };
    assign(g, &mut entry, vec![Target::Object(target)]);
    entry
}

fn verify(id: usize, probe: Probe) {
    // Two inputs prevent a fixed X, default mode, or automatic retarget from passing.
    for alternate in [false, true] {
        let mut g = game();
        let own_only = matches!(id,26115..=26121 | 32784..=32787 | 39151..=39158 | 44561 | 44563 | 45606..=45610);
        let caster = if own_only || !alternate { A } else { B };
        let block = match probe {
            X => "Mana cost: {X}{W}\nType: Instant\nYou gain X life.",
            Modes => {
                "Mana cost: {W}\nType: Instant\nChoose one —\n• You gain 2 life.\n• You gain 7 life."
            }
            Targets => "Mana cost: {W}\nType: Instant\nTap up to two target creatures.",
            Source => "Mana cost: {1}\nType: Artifact\n{T}: You gain 3 life.",
            _ if alternate => "Mana cost: {W}\nType: Sorcery\nYou gain 3 life.",
            _ => "Mana cost: {W}\nType: Instant\nYou gain 3 life.",
        };
        let def =
            ironsmith_compiler_runtime::compile_to_runtime_definition("Witness", block, false)
                .unwrap();
        let subject = g.create_object_from_definition(
            &def,
            caster,
            if probe == Source {
                Zone::Battlefield
            } else {
                Zone::Stack
            },
        );
        let mut original = if probe == Source {
            let program = g
                .object(subject)
                .unwrap()
                .abilities
                .iter()
                .find_map(|a| match &a.kind {
                    AbilityKind::Activated(t) => Some(t.effects.clone()),
                    _ => None,
                })
                .unwrap();
            let mut entry = StackEntry::ability(subject, caster, program);
            entry.source_snapshot =
                ironsmith::snapshot::ObjectSnapshot::from_object_id(&g, subject);
            entry.source_stable_id = Some(g.object(subject).unwrap().stable_id);
            entry
        } else {
            StackEntry::new(subject, caster)
        };
        let mut replacement = None;
        let mut creatures = vec![];
        let gain = match probe {
            X => {
                let n = if alternate { 7 } else { 2 };
                original.x_value = Some(n);
                n as i32
            }
            Modes => {
                original.chosen_modes = Some(vec![usize::from(alternate)]);
                if alternate { 7 } else { 2 }
            }
            Targets => {
                for name in ["Kept", "Old", "New"] {
                    creatures.push(creature(&mut g, name, 2, 2));
                }
                assign(
                    &g,
                    &mut original,
                    vec![Target::Object(creatures[0]), Target::Object(creatures[1])],
                );
                if alternate {
                    replacement = Some(vec![
                        Target::Object(creatures[0]),
                        Target::Object(creatures[2]),
                    ]);
                }
                0
            }
            _ => 3,
        };
        g.push_to_stack(original);
        let original = g.stack[0].clone();
        let copier = copying_entry(&mut g, id, original.target_id());
        let copier_id = copier.object_id;
        let copier_is_spell = !copier.is_ability;
        let expected_targets = replacement
            .clone()
            .unwrap_or_else(|| original.targets.clone());
        let mut observe = |name: &str, trigger| {
            let d = CardDefinitionBuilder::new(CardId::new(), name)
                .card_types(vec![CardType::Enchantment])
                .with_ability(Ability::triggered(trigger, vec![Effect::gain_life(1)]))
                .build();
            g.create_object_from_definition(&d, A, Zone::Battlefield)
        };
        let cast_watch = observe("Cast watcher", Trigger::spell_cast(None, PlayerFilter::You));
        let copy_watch = observe(
            "Copy watcher",
            Trigger::spell_copied(None, PlayerFilter::You),
        );
        g.push_to_stack(copier);
        g.take_pending_trigger_events();
        // Pass priority through the production resolver so the event queue receives
        // both reported outcomes and pending events.
        let mut queue = TriggerQueue::new();
        let mut state = ironsmith::PriorityLoopState::new(g.players_in_game());
        let mut dm = Reselect(replacement);
        for _ in 0..g.players_in_game() {
            apply_priority_response_with_dm(
                &mut g,
                &mut queue,
                &mut state,
                &ironsmith::PriorityResponse::PriorityAction(ironsmith::LegalAction::PassPriority),
                &mut dm,
            )
            .unwrap();
        }
        let returned = (44534..=44537).contains(&id);
        if returned {
            assert_eq!(g.player(caster).unwrap().hand.len(), 1);
            assert!(g.object(subject).is_none());
        }
        assert_eq!(g.stack.len(), if returned { 1 } else { 2 }, "only one copy");
        if copier_is_spell {
            assert!(g.object(copier_id).is_none());
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
        }
        let copy = g.stack.last().unwrap().clone();
        assert_ne!(copy.target_id(), original.target_id());
        assert_eq!(copy.controller, A);
        assert_eq!(copy.x_value, original.x_value);
        assert_eq!(copy.chosen_modes, original.chosen_modes);
        assert_eq!(copy.targets, expected_targets);
        if probe == Source {
            assert!(copy.is_ability);
            assert_eq!(copy.source_snapshot.as_ref().unwrap().object_id, subject);
            assert_eq!(g.object(subject).unwrap().abilities.len(), 1);
        } else {
            assert!(!copy.is_ability);
            assert_eq!(
                g.object(copy.object_id).unwrap().kind,
                ObjectKind::SpellCopy
            );
            assert!(!queue.entries.iter().any(|e| e.source == cast_watch));
            assert_eq!(
                queue
                    .entries
                    .iter()
                    .filter(|e| e.source == copy_watch)
                    .count(),
                1,
                "a copied spell triggers only the copy observer"
            );
        }
        if probe == Color {
            assert_eq!(g.current_colors(subject), Some(ColorSet::WHITE));
            assert_eq!(g.current_colors(copy.object_id), Some(ColorSet::RED));
            assert_eq!(
                g.object(copy.object_id).unwrap().mana_cost.as_deref(),
                g.object(subject).unwrap().mana_cost.as_deref()
            );
        }
        assert_eq!(g.player(A).unwrap().life, 20);
        resolve_stack_entry(&mut g).unwrap();
        assert_eq!(g.player(A).unwrap().life, 20 + gain);
        assert_eq!(g.player(B).unwrap().life, 20);
        if probe == Targets {
            assert!(g.is_tapped(creatures[0]));
            assert_eq!(g.is_tapped(creatures[1]), !alternate);
            assert_eq!(g.is_tapped(creatures[2]), alternate);
        }
        if returned {
            assert!(g.stack.is_empty());
        } else {
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].target_id(), original.target_id());
            assert_eq!(g.stack[0].targets, original.targets);
            resolve_stack_entry(&mut g).unwrap();
            assert_eq!(
                g.player(caster).unwrap().life,
                20 + gain * if caster == A { 2 } else { 1 }
            );
        }
    }
}

// Dualcaster Mage
#[test]
fn r18810() {
    verify(18810, Life);
}

// Dualcaster Mage
#[test]
fn r18811() {
    verify(18811, Life);
}

// Dualcaster Mage
#[test]
fn r18812() {
    verify(18812, Life);
}

// Dualcaster Mage
#[test]
fn r18813() {
    verify(18813, X);
}

// Dualcaster Mage
#[test]
fn r18814() {
    verify(18814, Modes);
}

// Flare of Duplication
#[test]
fn r24228() {
    verify(24228, X);
}

// Flare of Duplication
#[test]
fn r24229() {
    verify(24229, Modes);
}

// Fork
#[test]
fn r24813() {
    verify(24813, Targets);
}

// Fork
#[test]
fn r24816() {
    verify(24816, X);
}

// Fork
#[test]
fn r24820() {
    verify(24820, Color);
}

// Fork
#[test]
fn r24821() {
    verify(24821, Life);
}

// Fork
#[test]
fn r24822() {
    verify(24822, Life);
}

// Fork
#[test]
fn r24826() {
    verify(24826, Color);
}

// Fury Storm
#[test]
fn r25482() {
    verify(25482, Life);
}

// Fury Storm
#[test]
fn r25484() {
    verify(25484, X);
}

// Fury Storm
#[test]
fn r25491() {
    verify(25491, Targets);
}

// Geistblast
#[test]
fn r26115() {
    verify(26115, Life);
}

// Geistblast
#[test]
fn r26117() {
    verify(26117, X);
}

// Geistblast
#[test]
fn r26118() {
    verify(26118, Modes);
}

// Geistblast
#[test]
fn r26121() {
    verify(26121, Life);
}

// Increasing Vengeance
#[test]
fn r32784() {
    verify(32784, X);
}

// Increasing Vengeance
#[test]
fn r32785() {
    verify(32785, Modes);
}

// Increasing Vengeance
#[test]
fn r32786() {
    verify(32786, Life);
}

// Increasing Vengeance
#[test]
fn r32787() {
    verify(32787, Life);
}

// Insidious Will
#[test]
fn r33276() {
    verify(33276, X);
}

// Insidious Will
#[test]
fn r33279() {
    verify(33279, Life);
}

// Insidious Will
#[test]
fn r33283() {
    verify(33283, Life);
}

// Lithoform Engine
#[test]
fn r39151() {
    verify(39151, X);
}

// Lithoform Engine
#[test]
fn r39152() {
    verify(39152, Modes);
}

// Lithoform Engine
#[test]
fn r39154() {
    verify(39154, Source);
}

// Lithoform Engine
#[test]
fn r39156() {
    verify(39156, Targets);
}

// Lithoform Engine
#[test]
fn r39157() {
    verify(39157, Life);
}

// Lithoform Engine
#[test]
fn r39158() {
    verify(39158, Source);
}

// Narset's Reversal
#[test]
fn r44534() {
    verify(44534, X);
}

// Narset's Reversal
#[test]
fn r44536() {
    verify(44536, Life);
}

// Narset's Reversal
#[test]
fn r44537() {
    verify(44537, Life);
}

// Naru Meha, Master Wizard
#[test]
fn r44561() {
    verify(44561, X);
}

// Naru Meha, Master Wizard
#[test]
fn r44563() {
    verify(44563, Life);
}

// Nivix Guildmage
#[test]
fn r45606() {
    verify(45606, X);
}

// Nivix Guildmage
#[test]
fn r45608() {
    verify(45608, Life);
}

// Nivix Guildmage
#[test]
fn r45610() {
    verify(45610, Life);
}

// Reiterate
#[test]
fn r52935() {
    verify(52935, Life);
}

// Reiterate
#[test]
fn r52936() {
    verify(52936, Life);
}

// Reverberate
#[test]
fn r53682() {
    verify(53682, X);
}

// Reverberate
#[test]
fn r53683() {
    verify(53683, Modes);
}

// Reverberate
#[test]
fn r53684() {
    verify(53684, Life);
}

// Reverberate
#[test]
fn r53686() {
    verify(53686, Life);
}

// Sigil Tracer
#[test]
fn r59063() {
    verify(59063, Modes);
}

// Sigil Tracer
#[test]
fn r59064() {
    verify(59064, Life);
}

// Twincast
#[test]
fn r70297() {
    verify(70297, Life);
}
