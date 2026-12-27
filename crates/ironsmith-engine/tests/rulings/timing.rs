//! Contrast tapping a permanent to pay a cost with activating {T} or {Q}.
//! In each case the explicitly chosen ability must appear in the priority menu.
use super::*;
use ironsmith::{AbilityKind, LegalAction, ManaSymbol, Subtype, Supertype};

fn offered(g: &GameState, source: ObjectId, ordinal: usize) -> bool {
    let index = g
        .current_abilities(source)
        .unwrap()
        .iter()
        .enumerate()
        .filter(|(_, a)| matches!(a.kind, AbilityKind::Activated(_)))
        .nth(ordinal)
        .expect("expected activated ability")
        .0;
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .any(|action| {
            matches!(action, LegalAction::ActivateAbility { source: id, ability_index }
            | LegalAction::ActivateManaAbility { source: id, ability_index }
            if *id == source && *ability_index == index)
        })
}

fn fixture(id: usize) -> (GameState, ObjectId) {
    let mut g = game();
    let source = g.create_object_from_definition(&card(id), A, Zone::Battlefield);
    g.set_summoning_sick(source);
    for color in [ManaSymbol::White, ManaSymbol::Black, ManaSymbol::Colorless] {
        g.player_mut(A).unwrap().mana_pool.add(color, 3);
    }
    // An opposing target that cannot be used to pay any of these costs.
    let d = CardDefinitionBuilder::new(CardId::new(), "Other construct")
        .card_types(vec![CardType::Artifact, CardType::Creature])
        .power_toughness(PowerToughness::fixed(1, 1))
        .build();
    g.create_object_from_definition(&d, B, Zone::Battlefield);
    (g, source)
}

fn outlast(id: usize) {
    let (mut g, source) = fixture(id);
    assert!(!offered(&g, source, 0), "outlast has a tap symbol");
    g.remove_summoning_sickness(source);
    assert!(offered(&g, source, 0));
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(ironsmith::Step::Upkeep);
    assert!(!offered(&g, source, 0), "outlast is sorcery-speed");
}

#[test]
fn r22834() {
    let (mut g, source) = fixture(22834);
    g.tap(source);
    assert!(
        !offered(&g, source, 0),
        "{{Q}} requires an established creature"
    );
    g.remove_summoning_sickness(source);
    assert!(offered(&g, source, 0));
    g.untap(source);
    assert!(!offered(&g, source, 0), "already untapped");
}

#[derive(Clone, Copy)]
enum Helper {
    Any,
    Artifact,
    Legendary,
    Kind(Subtype),
}
use Helper::*;

// Provide exactly enough payers, counting the source only where permitted.
// An extra {T} in a creature's cost means we must first clear *its* sickness.
fn check(id: usize, ordinal: usize, symbol_on_creature: bool, count: usize, helper: Helper) {
    let (mut g, source) = fixture(id);
    let mut payer = source;
    for _ in 0..count {
        let d = CardDefinitionBuilder::new(CardId::new(), "Fresh helper")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(1, 1));
        let d = match helper {
            Any => d,
            Kind(subtype) => d.subtypes(vec![subtype]),
            Artifact => d.card_types(vec![CardType::Creature, CardType::Artifact]),
            Legendary => d.supertypes(vec![Supertype::Legendary]),
        }
        .build();
        payer = g.create_object_from_definition(&d, A, Zone::Battlefield);
        g.set_summoning_sick(payer);
    }
    if symbol_on_creature {
        assert!(
            !offered(&g, source, ordinal),
            "fresh creature cannot pay {{T}}"
        );
        g.remove_summoning_sickness(source);
    }
    assert!(g.is_summoning_sick(payer));
    assert!(
        offered(&g, source, ordinal),
        "fresh payer may pay a non-symbol tap cost"
    );
    g.tap(payer);
    assert!(!offered(&g, source, ordinal), "too few untapped payers");
}

// Abzan Battle Priest
#[test]
fn r293() {
    outlast(293);
}

// Adaptive Gemguard
#[test]
fn r515() {
    check(515, 0, false, 1, Any);
}

// Akoum Flameseeker
#[test]
fn r1398() {
    check(1398, 0, true, 1, Kind(Subtype::Ally));
}

// Ancestor's Prophet
#[test]
fn r2132() {
    check(2132, 0, false, 4, Kind(Subtype::Cleric));
}

// Arachnus Spinner
#[test]
fn r2778() {
    check(2778, 0, false, 0, Any);
}

// Black Oak of Odunos
#[test]
fn r6537() {
    check(6537, 0, false, 1, Any);
}

// Bramblesnap
#[test]
fn r8245() {
    check(8245, 0, false, 0, Any);
}

// Captivating Vampire
#[test]
fn r9776() {
    check(9776, 0, false, 4, Kind(Subtype::Vampire));
}

// Citanul Stalwart
#[test]
fn r11521() {
    check(11521, 0, true, 1, Any);
}

// Cryptbreaker
#[test]
fn r14322() {
    check(14322, 1, false, 2, Kind(Subtype::Zombie));
}

// Cryptic Gateway
#[test]
fn r14358() {
    check(14358, 0, false, 2, Any);
}

// Devout Chaplain
#[test]
fn r16927() {
    check(16927, 0, true, 2, Kind(Subtype::Human));
}

// Envoy of the Ancestors
#[test]
fn r21024() {
    outlast(21024);
}

// Galecaster Colossus
#[test]
fn r25681() {
    check(25681, 0, false, 0, Any);
}

// Gallows at Willow Hill
#[test]
fn r25722() {
    check(25722, 0, false, 3, Kind(Subtype::Human));
}

// Gene Pollinator
#[test]
fn r26171() {
    check(26171, 0, true, 1, Any);
}

// Ghirapur Aether Grid
#[test]
fn r26417() {
    check(26417, 0, false, 2, Artifact);
}

// Gilt-Leaf Archdruid
#[test]
fn r26874() {
    check(26874, 0, false, 6, Kind(Subtype::Druid));
}

// Goldfury Strider
#[test]
fn r27930() {
    check(27930, 0, false, 1, Any);
}

// Heritage Druid
#[test]
fn r30716() {
    check(30716, 0, false, 2, Kind(Subtype::Elf));
}

// Holdout Settlement
#[test]
fn r31270() {
    check(31270, 1, false, 1, Any);
}

// Inalla, Archmage Ritualist
#[test]
fn r32711() {
    check(32711, 0, false, 4, Kind(Subtype::Wizard));
}

// Jaspera Sentinel
#[test]
fn r35018() {
    check(35018, 0, true, 1, Any);
}

// Kumena, Tyrant of Orazca
#[test]
fn r37730() {
    check(37730, 1, false, 2, Kind(Subtype::Merfolk));
}

// Lathril, Blade of the Elves
#[test]
fn r38069() {
    check(38069, 0, true, 10, Kind(Subtype::Elf));
}

// Leyline Dowser
#[test]
fn r38541() {
    check(38541, 1, false, 1, Legendary);
}

// Llanowar Behemoth
#[test]
fn r39302() {
    check(39302, 0, false, 0, Any);
}

// Loam Dryad
#[test]
fn r39341() {
    check(39341, 0, true, 1, Any);
}

// Mothdust Changeling
#[test]
fn r43745() {
    check(43745, 0, false, 0, Any);
}

// Myr Turbine
#[test]
fn r44145() {
    check(44145, 1, false, 5, Kind(Subtype::Myr));
}

// Opposition
#[test]
fn r46972() {
    check(46972, 0, false, 1, Any);
}

// Relic of Legends
#[test]
fn r53021() {
    check(53021, 1, false, 1, Legendary);
}

// Sanctuary Lockdown
#[test]
fn r55909() {
    check(55909, 0, false, 2, Kind(Subtype::Human));
}

// Sandsower
#[test]
fn r55985() {
    check(55985, 0, false, 2, Any);
}

// Saruli Caretaker
#[test]
fn r56183() {
    check(56183, 0, true, 1, Any);
}

// Selesnya Evangel
#[test]
fn r57485() {
    check(57485, 0, true, 1, Any);
}

// Shadow Stinger
#[test]
fn r57987() {
    check(57987, 0, false, 1, Kind(Subtype::Rogue));
}

// Shao Jun
#[test]
fn r58183() {
    check(58183, 0, false, 2, Artifact);
}

// Siege Zombie
#[test]
fn r58990() {
    check(58990, 0, false, 2, Any);
}

// Skaab Wrangler
#[test]
fn r59523() {
    check(59523, 0, false, 2, Any);
}

// Skystrike Officer
#[test]
fn r59917() {
    check(59917, 0, false, 2, Kind(Subtype::Soldier));
}

// Springleaf Drum
#[test]
fn r62069() {
    check(62069, 0, false, 1, Any);
}

// Sunshot Militia
#[test]
fn r64182() {
    check(64182, 0, false, 1, Any);
}

// Sure-Footed Infiltrator
#[test]
fn r64254() {
    check(64254, 0, false, 1, Kind(Subtype::Rogue));
}

// The Archimandrite
#[test]
fn r66510() {
    check(66510, 0, false, 2, Kind(Subtype::Advisor));
}

// Topan Ascetic
#[test]
fn r69062() {
    check(69062, 0, false, 0, Any);
}

// Urza, Lord High Artificer
#[test]
fn r71842() {
    check(71842, 0, false, 1, Artifact);
}

// Veteran Warleader
#[test]
fn r72827() {
    check(72827, 0, false, 1, Kind(Subtype::Ally));
}

// Warden of the Inner Sky
#[test]
fn r74256() {
    check(74256, 0, false, 2, Any);
}
