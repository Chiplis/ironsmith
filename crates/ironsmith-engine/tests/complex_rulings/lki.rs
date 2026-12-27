//! Last-known information at resolution. Change the relevant value with
//! counters, so reading the card in the destination zone would be observable.
use super::*;
use ironsmith::decisions::context::{BooleanContext, TargetsContext};
use ironsmith::events::cause::EventCause;
use ironsmith::game_loop::{
    put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
};
use ironsmith::{DecisionMaker, StackEntry, Subtype, Supertype, Target, TriggerQueue};

struct Choose(Target);
impl DecisionMaker for Choose {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        true
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        assert!(c.requirements[0].legal_targets.contains(&self.0));
        vec![self.0.clone()]
    }
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Choose(Target::Player(B)))
        .unwrap()
        .expect_complete();
}
fn stack_trigger(g: &mut GameState, target: Target) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    assert_eq!(q.entries.len(), 1, "one pending trigger");
    put_triggers_on_stack_with_dm(g, &mut q, &mut Choose(target)).unwrap();
    assert_eq!(g.stack.len(), 1);
}
fn leave(g: &mut GameState, id: ObjectId, to: Zone) {
    g.move_object(id, to, EventCause::from_game_rule()).unwrap();
    assert!(!g.battlefield.contains(&id));
}
fn pump(g: &mut GameState, id: ObjectId, n: i32) {
    // Seed a known state directly, bypassing replacements like Conclave Mentor's.
    if n != 0 {
        g.object_mut(id).unwrap().add_counters(
            if n > 0 {
                CounterType::PlusOnePlusOne
            } else {
                CounterType::MinusOneMinusOne
            },
            n.unsigned_abs(),
        );
    }
}
fn body(p: i32, t: i32) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(p, t))
}
fn enter(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let spell = g.create_object_from_definition(d, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(spell, A));
    resolve(g);
    *g.battlefield.iter().last().unwrap()
}
fn death(id: usize) {
    let d = card(id);
    let base = match id {
        27954 | 31416 | 66067 => 0,
        12672 | 22421 | 32962 | 43694 | 52025 | 63185 | 70835 => 2,
        44332 => 3,
        _ => 1,
    };
    let nonpositive = matches!(id, 18439 | 23915 | 35616 | 44924 | 47820 | 67972 | 70835);
    for n in [1, 4]
        .into_iter()
        .chain([-base, -base - 1].into_iter().filter(|_| nonpositive))
    {
        let mut g = game();
        let source = g.create_object_from_definition(&d, A, Zone::Battlefield);
        pump(&mut g, source, n);
        let x = (base + n).max(0);
        let mut target = Target::Player(B);
        if matches!(id, 27622 | 51497) {
            target = Target::Object(g.create_object_from_definition(
                &body(10, 12).build(),
                B,
                Zone::Battlefield,
            ));
        }
        if id == 67972 {
            // A negative draw amount must not discard the existing card.
            g.create_object_from_definition(&body(1, 1).build(), A, Zone::Hand);
            for _ in 0..9 {
                g.create_object_from_definition(&body(1, 1).build(), A, Zone::Library);
            }
        }
        leave(&mut g, source, Zone::Graveyard);
        stack_trigger(&mut g, target.clone());
        resolve(&mut g);
        match id {
            12672 | 47820 | 75364 => assert_eq!(g.players[0].life, 20 + x),
            19884 | 27954 | 31416 | 44332 | 44924 | 63185 | 66067 | 69749 => {
                assert_eq!(g.battlefield.len(), x as usize)
            }
            22421 | 70835 => assert_eq!((g.players[0].life, g.players[1].life), (20 + x, 20 - x)),
            67972 => assert_eq!(g.players[0].hand.len(), 1 + x as usize),
            27622 | 51497 => {
                let Target::Object(t) = target else {
                    unreachable!()
                };
                if id == 27622 {
                    assert_eq!(g.damage_on(t), x as u32)
                } else {
                    assert_eq!(
                        (g.calculated_power(t), g.calculated_toughness(t)),
                        (Some(10 - x), Some(12 - x))
                    )
                }
            }
            4950 | 18439 | 23915 | 32962 | 35616 | 43694 | 52025 => {
                assert_eq!(g.players[1].life, 20 - x)
            }
            _ => unreachable!(),
        }
    }
}

// For enters triggers, pump *after* stacking and then remove the creature.
// The result must agree with a control where it stayed on the battlefield.
fn etb(id: usize) {
    let d = card(id);
    for remove in [false, true] {
        let mut g = game();
        let target =
            g.create_object_from_definition(&body(2, 12).flying().build(), B, Zone::Battlefield);
        let source = enter(&mut g, &d);
        stack_trigger(
            &mut g,
            if matches!(id, 10625 | 24183 | 58271) {
                Target::Object(target)
            } else {
                Target::Player(B)
            },
        );
        if remove && matches!(id, 24183 | 64173) {
            let mut negative = g.clone();
            pump(&mut negative, source, -3);
            leave(&mut negative, source, Zone::Graveyard);
            resolve(&mut negative);
            assert_eq!(negative.players[0].life, 20);
            assert_eq!(negative.damage_on(target), 0);
        }
        pump(&mut g, source, 3);
        if remove {
            leave(&mut g, source, Zone::Hand);
        }
        let before = g.battlefield.len();
        resolve(&mut g);
        match id {
            8086 => assert_eq!(g.players[0].life, 29),
            64173 => assert_eq!(g.players[0].life, 25),
            68180 => assert_eq!(g.battlefield.len() - before, 6),
            43950 => assert_eq!(g.players[1].life, 15),
            23258 => assert_eq!((g.players[0].life, g.players[1].life), (23, 17)),
            24183 => assert_eq!(g.damage_on(target), 5),
            10625 | 58271 => assert_eq!(g.damage_on(target), 4),
            _ => unreachable!(),
        }
    }
}
fn observed(id: usize) {
    let d = card(id);
    for remove in [false, true] {
        let mut g = game();
        g.create_object_from_definition(&d, A, Zone::Battlefield);
        let kind = match id {
            10695 => Subtype::Elemental,
            47088 => Subtype::Treefolk,
            54015 => Subtype::Angel,
            75815 => Subtype::Elf,
            _ => Subtype::Human,
        };
        let entrant = enter(&mut g, &body(2, 3).subtypes(vec![kind]).build());
        stack_trigger(&mut g, Target::Player(B));
        if remove && matches!(id, 69907 | 72708) {
            let mut negative = g.clone();
            pump(&mut negative, entrant, -4);
            leave(&mut negative, entrant, Zone::Graveyard);
            resolve(&mut negative);
            assert_eq!(negative.players[0].life, 20);
        }
        pump(&mut g, entrant, 2);
        if remove {
            leave(&mut g, entrant, Zone::Hand);
        }
        resolve(&mut g);
        if matches!(id, 10695 | 66197 | 74370) {
            assert_eq!(g.players[1].life, 16)
        } else {
            assert_eq!(g.players[0].life, 25)
        }
    }
}
fn removal(id: usize) {
    let d = card(id);
    for n in [0, 3]
        .into_iter()
        .chain(matches!(id, 15884 | 73907).then_some(2))
    {
        let mut g = game();
        let indestructible = id == 73907 && n == 2;
        let nonhuman = id == 15884 && n == 2;
        let mut victim = body(2, 4);
        if indestructible {
            victim = victim.indestructible();
        }
        if !nonhuman {
            victim = victim.subtypes(vec![Subtype::Human]);
        }
        let t = g.create_object_from_definition(&victim.build(), B, Zone::Battlefield);
        pump(&mut g, t, n);
        let spell = g.create_object_from_definition(&d, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(spell, A).with_targets(vec![Target::Object(t)]));
        resolve(&mut g);
        assert_eq!(g.battlefield.contains(&t), indestructible);
        match id {
            15884 if nonhuman => assert_eq!(g.players[0].life, 20),
            15884 | 73907 => assert_eq!(g.players[0].life, 24 + n),
            64732 => assert_eq!(g.players[1].life, 22 + n),
            32966 => assert_eq!(g.players[0].life, 22 + n),
            17186 => assert_eq!(g.players[0].life, 16 - n),
            _ => unreachable!(),
        }
    }
}
fn other(id: usize) {
    let d = card(id);
    for n in [0, 4] {
        let mut g = game();
        let observer = g.create_object_from_definition(&d, A, Zone::Battlefield);
        let recipient = creature(&mut g, "Recipient", 1, 2);
        let t = g.create_object_from_definition(
            &body(1, 3).supertypes(vec![Supertype::Legendary]).build(),
            A,
            Zone::Battlefield,
        );
        pump(&mut g, t, n);
        leave(&mut g, t, Zone::Graveyard);
        if n == 0 && matches!(id, 44096 | 48380) {
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            assert!(q.entries.is_empty());
            continue;
        }
        stack_trigger(
            &mut g,
            if id == 15891 {
                Target::Object(recipient)
            } else {
                Target::Player(B)
            },
        );
        resolve(&mut g);
        match id {
            15891 => assert_eq!(
                g.counter_count(recipient, CounterType::PlusOnePlusOne),
                (1 + n) as u32
            ),
            37593 => assert_eq!(
                g.counter_count(observer, CounterType::PlusOnePlusOne),
                (1 + n) as u32
            ),
            51709 => assert_eq!(g.players[1].life, 19 - n),
            61117 => assert_eq!(g.players[0].life, 23 + n),
            44096 => assert_eq!(g.players[0].life, 25),
            48380 => assert_eq!(g.counter_count(observer, CounterType::PlusOnePlusOne), 1),
            _ => unreachable!(),
        }
    }
}

// Balduvian Berserker
#[test]
fn r4950() {
    death(4950);
}

// Conclave Mentor
#[test]
fn r12672() {
    death(12672);
}

// Dreadhorde Butcher
#[test]
fn r18439() {
    death(18439);
}

// Elenda, the Dusk Rose
#[test]
fn r19884() {
    death(19884);
}

// Faerie Bladecrafter
#[test]
fn r22421() {
    death(22421);
}

// Fireblade Charger
#[test]
fn r23915() {
    death(23915);
}

// Goldvein Hydra
#[test]
fn r27954() {
    death(27954);
}

// Hooded Hydra
#[test]
fn r31416() {
    death(31416);
}

// Infernal Phantom
#[test]
fn r32962() {
    death(32962);
}

// Juri, Master of the Revue
#[test]
fn r35616() {
    death(35616);
}

// Mortis Dogs
#[test]
fn r43694() {
    death(43694);
}

// Nadier, Agent of the Duskenel
#[test]
fn r44332() {
    death(44332);
}

// Nested Shambler
#[test]
fn r44924() {
    death(44924);
}

// Paladin of Atonement
#[test]
fn r47820() {
    death(47820);
}

// Rapacious Guest
#[test]
fn r52025() {
    death(52025);
}

// Stratagem Emulator
#[test]
fn r63185() {
    death(63185);
}

// Termagant Swarm
#[test]
fn r66067() {
    death(66067);
}

// Thought Sponge
#[test]
fn r67972() {
    death(67972);
}

// Tribble Cluster
#[test]
fn r69749() {
    death(69749);
}

// Ukkima, Stalking Shadow
#[test]
fn r70835() {
    death(70835);
}

// Willow Geist
#[test]
fn r75364() {
    death(75364);
}

// Goblin Fireleaper
#[test]
fn r27622() {
    death(27622);
}

// Raffine's Silencer
#[test]
fn r51497() {
    death(51497);
}

// Boulderbranch Golem
#[test]
fn r8086() {
    etb(8086);
}

// Fell Beast of Mordor
#[test]
fn r23258() {
    etb(23258);
}

// Flametongue Yearling
#[test]
fn r24183() {
    etb(24183);
}

// Murderous Redcap
#[test]
fn r43950() {
    etb(43950);
}

// Sunscourge Champion
#[test]
fn r64173() {
    etb(64173);
}

// Threefold Thunderhulk
#[test]
fn r68180() {
    etb(68180);
}

// Chainweb Aracnir
#[test]
fn r10625() {
    etb(10625);
}

// Sharpshooter Elf
#[test]
fn r58271() {
    etb(58271);
}

// Champion of the Path
#[test]
fn r10695() {
    observed(10695);
}

// Orchard Warden
#[test]
fn r47088() {
    observed(47088);
}

// Righteous Valkyrie
#[test]
fn r54015() {
    observed(54015);
}

// Terror of the Peaks
#[test]
fn r66197() {
    observed(66197);
}

// Trostani, Selesnya's Voice
#[test]
fn r69907() {
    observed(69907);
}

// Verdant Sun's Avatar
#[test]
fn r72708() {
    observed(72708);
}

// Warstorm Surge
#[test]
fn r74370() {
    observed(74370);
}

// Wolverine Riders
#[test]
fn r75815() {
    observed(75815);
}

// Death's Caress
#[test]
fn r15884() {
    removal(15884);
}

// Dire Tactics
#[test]
fn r17186() {
    removal(17186);
}

// Swords to Plowshares
#[test]
fn r64732() {
    removal(64732);
}

// Vraska's Stoneglare
#[test]
fn r73907() {
    removal(73907);
}

// Infernal Reckoning
#[test]
fn r32966() {
    removal(32966);
}

// Death's Presence
#[test]
fn r15891() {
    other(15891);
}

// Kresh the Bloodbraided
#[test]
fn r37593() {
    other(37593);
}

// Rakdos Joins Up
#[test]
fn r51709() {
    other(51709);
}

// South Wind Avatar
#[test]
fn r61117() {
    other(61117);
}

// Mycoid Shepherd
#[test]
fn r44096() {
    other(44096);
}

// Pelt Collector
#[test]
fn r48380() {
    other(48380);
}
