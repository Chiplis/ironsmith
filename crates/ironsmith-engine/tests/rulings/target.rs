use super::*;
use ironsmith::decision::SelectFirstDecisionMaker;
use ironsmith::game_loop::{
    build_target_assignments, extract_target_requirements_from_program_with_modes,
    resolve_stack_entry_with,
};
use ironsmith::{ManaCost, ManaSymbol, StackEntry, StaticAbility, Subtype, Target};

/// A creature on each side in each tap state. No Equipment, counters, damage
/// dealt, enchantments or basic land types. Include noncreatures to catch
/// accidental widening of the legal target set.
struct Board {
    g: GameState,
    mine: [ObjectId; 2],
    theirs: [ObjectId; 2],
    lands: [ObjectId; 2],
    artifact: ObjectId,
    vehicle: ObjectId,
    expensive: ObjectId,
    strong: ObjectId,
}

impl Board {
    fn new() -> Self {
        let mut g = game();
        let bear = CardDefinitionBuilder::new(CardId::new(), "Vanilla")
            .card_types(vec![CardType::Creature])
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Generic(3)]]))
            .power_toughness(PowerToughness::fixed(4, 6))
            .build();
        let mine = [A, A].map(|p| g.create_object_from_definition(&bear, p, Zone::Battlefield));
        let theirs = [B, B].map(|p| g.create_object_from_definition(&bear, p, Zone::Battlefield));
        let land = CardDefinitionBuilder::new(CardId::new(), "Blank land")
            .card_types(vec![CardType::Land])
            .build();
        let lands = [A, B].map(|p| g.create_object_from_definition(&land, p, Zone::Battlefield));
        let artifact = g.create_object_from_definition(
            &CardDefinitionBuilder::new(CardId::new(), "Relic")
                .card_types(vec![CardType::Artifact])
                .build(),
            B,
            Zone::Battlefield,
        );
        let vehicle = g.create_object_from_definition(
            &CardDefinitionBuilder::new(CardId::new(), "Ship")
                .card_types(vec![CardType::Artifact])
                .subtypes(vec![Subtype::Vehicle])
                .build(),
            A,
            Zone::Battlefield,
        );
        // Cross the power and mana value cutoffs independently so a
        // swapped quantity in the compiled filter cannot pass.
        let strong = g.create_object_from_definition(
            &CardDefinitionBuilder::new(CardId::new(), "Strong")
                .card_types(vec![CardType::Creature])
                .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Generic(3)]]))
                .power_toughness(PowerToughness::fixed(5, 6))
                .build(),
            A,
            Zone::Battlefield,
        );
        let expensive = g.create_object_from_definition(
            &CardDefinitionBuilder::new(CardId::new(), "Expensive")
                .card_types(vec![CardType::Creature])
                .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Generic(4)]]))
                .power_toughness(PowerToughness::fixed(4, 6))
                .build(),
            A,
            Zone::Battlefield,
        );
        for id in [mine[1], theirs[1], lands[1], vehicle] {
            g.tap(id);
        }
        Self {
            g,
            mine,
            theirs,
            lands,
            artifact,
            vehicle,
            strong,
            expensive,
        }
    }

    fn targets(&mut self, id: usize, expected: Domain, resolve_on: Option<ObjectId>) {
        let def = card(id);
        let spell = self.g.create_object_from_definition(&def, A, Zone::Stack);
        let reqs = extract_target_requirements_from_program_with_modes(
            &self.g,
            def.spell_effect.as_ref().expect("spell program"),
            A,
            Some(spell),
            None,
        );
        assert_eq!(reqs.len(), 1, "expected one target group");
        let legal = &reqs[0].legal_targets;
        let mut objects = Vec::new();
        if !matches!(expected, Players | Lands) {
            if !matches!(expected, Opposing) {
                objects.extend(self.mine);
            }
            if !matches!(expected, Mine) {
                objects.extend(self.theirs);
            }
            if !matches!(expected, Opposing | ManaValueAtMostThree) {
                objects.push(self.expensive);
            }
            if !matches!(expected, Opposing | PowerAtMostFour) {
                objects.push(self.strong);
            }
        }
        if matches!(expected, AllPermanents | Lands) {
            objects.extend(self.lands);
        }
        if matches!(expected, AllPermanents | OrArtifact) {
            objects.push(self.artifact);
        }
        if matches!(expected, AllPermanents | OrArtifact | OrVehicle) {
            objects.push(self.vehicle);
        }
        let mut wanted: Vec<_> = objects.into_iter().map(Target::Object).collect();
        if matches!(expected, Players) {
            wanted.extend([Target::Player(A), Target::Player(B)]);
        }
        assert!(
            wanted.iter().all(|t| legal.contains(t)) && legal.iter().all(|t| wanted.contains(t)),
            "expected {wanted:?}, got {legal:?}"
        );
        let assign = |targets: &[Target]| build_target_assignments(&reqs, targets, 0);
        if matches!(id, 38117 | 74901) {
            let pair = if id == 38117 {
                self.lands
            } else {
                [self.mine[0], self.theirs[1]]
            };
            assert!(assign(&pair.map(Target::Object)).is_ok());
            assert!(assign(&[Target::Object(pair[0])]).is_err());
        } else {
            for target in wanted {
                assert!(assign(&[target]).is_ok(), "cannot assign {target:?}");
            }
        }
        if id == 53219 {
            let three = [self.mine[1], self.theirs[1], self.mine[0]].map(Target::Object);
            for n in 0..=3 {
                assert_eq!(assign(&three[..n]).is_ok(), n <= 2, "{n} targets");
            }
        }
        if let Some(obj) = resolve_on {
            let mut entry = StackEntry::new(spell, A);
            entry.targets = vec![Target::Object(obj)];
            entry.target_assignments = assign(&entry.targets).unwrap();
            self.g.push_to_stack(entry);
            resolve_stack_entry_with(&mut self.g, &mut SelectFirstDecisionMaker)
                .unwrap()
                .expect_complete();
        }
    }
}

use Domain::*;
#[derive(Clone, Copy)]
enum Domain {
    Creatures,
    Opposing,
    Mine,
    ManaValueAtMostThree,
    PowerAtMostFour,
    OrVehicle,
    OrArtifact,
    AllPermanents,
    Lands,
    Players,
}

fn check(id: usize, domain: Domain) {
    let mut b = Board::new();
    if matches!(id, 38117 | 74901) {
        // Both traps must be able to choose objects from an earlier turn.
        b.g.next_turn();
        b.g.next_turn();
        b.g.turn.phase = Phase::FirstMain;
        b.g.turn.step = None;
    }
    b.targets(id, domain, None);
}

fn pump(id: usize, p: i32, t: i32, ability: Option<StaticAbility>) {
    let mut b = Board::new();
    let target = b.mine[0];
    assert!(!b.g.is_tapped(target));
    b.targets(id, Creatures, Some(target));
    assert_eq!(b.g.calculated_power(target), Some(4 + p));
    assert_eq!(b.g.calculated_toughness(target), Some(6 + t));
    assert_eq!(b.g.calculated_power(b.mine[1]), Some(4));
    if let Some(a) = ability {
        assert!(b.g.object_has_ability(target, &a));
    }
    if id == 63617 {
        assert_eq!(b.g.counter_count(target, CounterType::Reach), 1);
    }
    if id == 9133 {
        assert_eq!(b.g.counter_count(target, CounterType::PlusOnePlusOne), 1);
    }
}

#[test]
fn r31107() {
    for enemy in [false, true] {
        let mut b = Board::new();
        let target = if enemy { b.artifact } else { b.mine[1] };
        assert_eq!(b.g.is_tapped(target), !enemy);
        b.targets(31107, OrArtifact, Some(target));
        assert_eq!(b.g.current_controller(target), Some(A));
        assert!(!b.g.is_tapped(target));
        assert!(b.g.object_has_ability(target, &StaticAbility::haste()));
    }
}

#[test]
fn r60760() {
    let mut b = Board::new();
    let target = b.theirs[1];
    assert!(b.g.is_tapped(target));
    b.targets(60760, Creatures, Some(target));
    assert!(b.g.is_tapped(target));
    assert_eq!(b.g.player(B).unwrap().life, 18);
    assert_eq!(b.g.player(A).unwrap().life, 20);
}

#[test]
fn r6714() {
    let mut b = Board::new();
    let target = b.theirs[0];
    b.targets(6714, Creatures, Some(target));
    assert_eq!(b.g.damage_on(target), 5);
    assert_eq!(b.g.damage_on(b.theirs[1]), 0);
}

#[test]
fn r31531() {
    for has_swamp in [false, true] {
        let mut b = Board::new();
        if has_swamp {
            let swamp = CardDefinitionBuilder::new(CardId::new(), "Swamp")
                .card_types(vec![CardType::Land])
                .subtypes(vec![Subtype::Swamp])
                .build();
            b.g.create_object_from_definition(&swamp, A, Zone::Battlefield);
        }
        let target = b.theirs[0];
        b.targets(31531, Creatures, Some(target));
        assert_eq!(
            b.g.object(target)
                .is_some_and(|o| o.zone == Zone::Battlefield),
            !has_swamp
        );
    }
}

#[test]
fn r290() {
    check(290, Players);
}
#[test]
fn r470() {
    check(470, Opposing);
}
#[test]
fn r482() {
    check(482, Creatures);
}
#[test]
fn r1237() {
    pump(1237, 2, 2, Some(StaticAbility::reach()));
}
#[test]
fn r6157() {
    check(6157, Creatures);
}
#[test]
fn r6916() {
    check(6916, Creatures);
}
#[test]
fn r9133() {
    pump(9133, 1, 1, None);
}
#[test]
fn r11591() {
    check(11591, ManaValueAtMostThree);
}
#[test]
fn r18237() {
    check(18237, Creatures);
}
#[test]
fn r26316() {
    pump(26316, 3, 3, None);
}
#[test]
fn r27556() {
    check(27556, Creatures);
}
#[test]
fn r29937() {
    check(29937, Creatures);
}
#[test]
fn r32982() {
    check(32982, Creatures);
}
#[test]
fn r35989() {
    check(35989, OrVehicle);
}
#[test]
fn r38117() {
    check(38117, Lands);
}
#[test]
fn r39655() {
    check(39655, Creatures);
}
#[test]
fn r40540() {
    check(40540, Creatures);
}
#[test]
fn r40967() {
    check(40967, Creatures);
}
#[test]
fn r47223() {
    pump(47223, 1, 3, None);
}
#[test]
fn r49730() {
    check(49730, Creatures);
}
#[test]
fn r52288() {
    check(52288, Opposing);
}
#[test]
fn r53219() {
    check(53219, Creatures);
}
#[test]
fn r56367() {
    check(56367, Creatures);
}
#[test]
fn r57429() {
    check(57429, Creatures);
}
#[test]
fn r57946() {
    check(57946, Creatures);
}
#[test]
fn r59969() {
    check(59969, Creatures);
}
#[test]
fn r61600() {
    pump(61600, 2, 4, Some(StaticAbility::reach()));
}
#[test]
fn r62191() {
    check(62191, Creatures);
}
#[test]
fn r62568() {
    pump(62568, 1, 4, Some(StaticAbility::reach()));
}
#[test]
fn r62948() {
    check(62948, Mine);
}
#[test]
fn r63617() {
    pump(63617, 1, 3, Some(StaticAbility::reach()));
}
#[test]
fn r64849() {
    pump(64849, 2, 2, None);
}
#[test]
fn r65154() {
    check(65154, Creatures);
}
#[test]
fn r66009() {
    check(66009, Creatures);
}
#[test]
fn r69126() {
    check(69126, AllPermanents);
}
#[test]
fn r69405() {
    check(69405, AllPermanents);
}
#[test]
fn r69417() {
    check(69417, Creatures);
}
#[test]
fn r69420() {
    check(69420, Creatures);
}
#[test]
fn r69421() {
    check(69421, Creatures);
}
#[test]
fn r70126() {
    check(70126, Creatures);
}
#[test]
fn r72571() {
    check(72571, Creatures);
}
#[test]
fn r73111() {
    pump(73111, 1, 2, Some(StaticAbility::reach()));
}
#[test]
fn r74901() {
    check(74901, Creatures);
}
#[test]
fn r75075() {
    check(75075, Creatures);
}
#[test]
fn r75481() {
    pump(75481, 1, 3, Some(StaticAbility::flying()));
}
#[test]
fn r76045() {
    check(76045, PowerAtMostFour);
}
