//! Characteristic-defining abilities. Check each zone both with only the
//! subject present and after changing the same game without moving the subject.
use super::*;
use Zone::{Battlefield, Command, Exile, Graveyard, Hand, Library, Stack};

fn populate(g: &mut GameState) {
    use CardType::{Artifact, Creature, Instant, Land, Sorcery};
    let mut add = |owner, zone, name: &str, types: &[CardType]| {
        let mut builder =
            CardDefinitionBuilder::new(CardId::new(), name).card_types(types.to_vec());
        if types.contains(&Creature) {
            builder = builder.power_toughness(PowerToughness::fixed(2, 2));
        }
        g.create_object_from_definition(&builder.build(), owner, zone);
    };
    // A controls two creatures, one artifact and three lands with two names.
    add(A, Battlefield, "Bear", &[Creature]);
    add(A, Battlefield, "Wolf", &[Creature]);
    add(A, Battlefield, "Bauble", &[Artifact]);
    for name in ["Hills", "Hills", "Valley"] {
        add(A, Battlefield, name, &[Land]);
    }
    add(B, Battlefield, "Golem", &[Artifact, Creature]);
    add(B, Battlefield, "Orb", &[Artifact]);
    add(B, Battlefield, "Lake", &[Land]);

    // Six cards, four types, three creatures and four permanent cards for A.
    // B has four cards, three types and adds a fifth type across both graveyards.
    add(A, Graveyard, "Construct", &[Artifact, Creature]);
    add(A, Graveyard, "Idol", &[Artifact]);
    add(A, Graveyard, "Cat", &[Creature]);
    add(A, Graveyard, "Dog", &[Creature]);
    add(A, Graveyard, "Bolt", &[Instant]);
    add(A, Graveyard, "Ritual", &[Sorcery]);
    add(B, Graveyard, "Field", &[Land]);
    add(B, Graveyard, "Sword", &[Artifact]);
    add(B, Graveyard, "Horse", &[Creature]);
    add(B, Graveyard, "Donkey", &[Creature]);
    add(A, Exile, "Shield", &[Instant]);
    add(A, Exile, "Wrath", &[Sorcery]);
    add(B, Exile, "Spark", &[Instant]);
    for _ in 0..3 {
        add(A, Hand, "Plateau", &[Land]);
    }
    add(B, Hand, "Knife", &[Artifact]);
}

#[derive(Clone, Copy)]
enum Stats {
    Equal,
    FixedToughness(i32),
    PlusOneToughness,
}
use Stats::*;

impl Stats {
    fn pt(self, p: i32) -> (Option<i32>, Option<i32>) {
        let t = match self {
            Equal => p,
            FixedToughness(t) => t,
            PlusOneToughness => p + 1,
        };
        (Some(p), Some(t))
    }
}

// Expected powers with the subject alone and with the fixture (excluding the
// subject). For goyfs the fixture already contains a creature card.
fn check(id: usize, stats: Stats, base: i32, populated: i32, self_count: Option<(Zone, i32, i32)>) {
    let def = card(id);
    let mut mismatches = Vec::new();
    for zone in [
        Battlefield,
        Hand,
        Library,
        Graveyard,
        Exile,
        Stack,
        Command,
        Zone::Ante,
        Zone::OutsideGame,
    ] {
        let mut g = game();
        let obj = g.create_object_from_definition(&def, A, zone);
        if zone == Stack {
            g.try_push_to_stack(ironsmith::StackEntry::new(obj, A))
                .expect("put creature spell on stack");
        }
        let (alone_bonus, populated_bonus) = match self_count {
            Some((z, x, y)) if z == zone => (x, y),
            _ => (0, 0),
        };
        for (filled, power) in [
            (false, base + alone_bonus),
            (true, populated + populated_bonus),
        ] {
            if filled {
                populate(&mut g);
            }
            let actual = (g.calculated_power(obj), g.calculated_toughness(obj));
            let expected = stats.pt(power);
            if actual != expected {
                mismatches.push((zone, filled, expected, actual));
            }
        }
    }
    assert!(
        mismatches.is_empty(),
        "r{id} (zone, populated, expected, actual): {mismatches:?}"
    );
}

// Adeline, Resplendent Cathar
#[test]
fn r539() {
    check(539, FixedToughness(4), 0, 2, Some((Battlefield, 1, 1)));
}

// Battle Squadron
#[test]
fn r5551() {
    check(5551, Equal, 0, 2, Some((Battlefield, 1, 1)));
}

// Burrowguard Mentor
#[test]
fn r9125() {
    check(9125, Equal, 0, 2, Some((Battlefield, 1, 1)));
}

// Crusader of Odric
#[test]
fn r14254() {
    check(14254, Equal, 0, 2, Some((Battlefield, 1, 1)));
}

// Esgaroth Garrison
#[test]
fn r21311() {
    check(21311, FixedToughness(5), 0, 2, Some((Battlefield, 1, 1)));
}

// Freedom Fighter Recruit
#[test]
fn r25067() {
    check(25067, FixedToughness(2), 0, 2, Some((Battlefield, 1, 1)));
}

// Geist-Honored Monk
#[test]
fn r26114() {
    check(26114, Equal, 0, 2, Some((Battlefield, 1, 1)));
}

// Ironroot Warlord
#[test]
fn r34451() {
    check(34451, FixedToughness(5), 0, 2, Some((Battlefield, 1, 1)));
}

// Kolaghan Forerunners
#[test]
fn r37314() {
    check(37314, FixedToughness(3), 0, 2, Some((Battlefield, 1, 1)));
}

// Seraph of the Masses
#[test]
fn r57719() {
    check(57719, Equal, 0, 2, Some((Battlefield, 1, 1)));
}

// Majestic Myriarch
#[test]
fn r40440() {
    check(40440, Equal, 0, 4, Some((Battlefield, 2, 2)));
}

// Aeon Chronicler
#[test]
fn r668() {
    check(668, Equal, 0, 3, Some((Hand, 1, 1)));
}

// Body of Knowledge
#[test]
fn r7519() {
    check(7519, Equal, 0, 3, Some((Hand, 1, 1)));
}

// Robobrain War Mind
#[test]
fn r54541() {
    check(54541, FixedToughness(5), 0, 3, Some((Hand, 1, 1)));
}

// Apocalypse Demon
#[test]
fn r2669() {
    check(2669, Equal, 0, 6, Some((Graveyard, 1, 1)));
}

// Ashaya, Soul of the Wild
#[test]
fn r3789() {
    check(3789, Equal, 0, 3, Some((Battlefield, 1, 3)));
}

// Avalanche of Sector 7
#[test]
fn r4472() {
    check(4472, FixedToughness(3), 0, 2, None);
}

// Awakened Amalgam
#[test]
fn r4630() {
    check(4630, Equal, 0, 2, None);
}

// Consuming Aberration
#[test]
fn r13032() {
    check(13032, Equal, 0, 4, None);
}

// Enigma Drake
#[test]
fn r20836() {
    check(20836, FixedToughness(4), 0, 2, None);
}

// Haughty Djinn
#[test]
fn r30037() {
    check(30037, FixedToughness(4), 0, 2, None);
}

// Kinetic Augur
#[test]
fn r36841() {
    check(36841, FixedToughness(4), 0, 2, None);
}

// Slag Fiend
#[test]
fn r59938() {
    check(59938, Equal, 0, 3, None);
}

// Barrowgoyf
#[test]
fn r5348() {
    check(5348, PlusOneToughness, 0, 5, Some((Graveyard, 1, 0)));
}

// Polygoyf
#[test]
fn r49593() {
    check(49593, PlusOneToughness, 0, 5, Some((Graveyard, 1, 0)));
}

// Pyrogoyf
#[test]
fn r50981() {
    check(50981, PlusOneToughness, 0, 5, Some((Graveyard, 1, 0)));
}

// Tarmogoyf
#[test]
fn r65387() {
    check(65387, PlusOneToughness, 0, 5, Some((Graveyard, 1, 0)));
}

// Boneyard Mycodrax
#[test]
fn r7812() {
    check(7812, Equal, 0, 3, None);
}

// Braulios of Pheres Band
#[test]
fn r8321() {
    check(8321, Equal, 0, 3, None);
}

// Greensleeves, Maro-Sorcerer
#[test]
fn r28707() {
    check(28707, Equal, 0, 3, None);
}

// Harmonious Grovestrider
#[test]
fn r29911() {
    check(29911, Equal, 0, 3, None);
}

// Lumra, Bellow of the Woods
#[test]
fn r39934() {
    check(39934, Equal, 0, 3, None);
}

// Mirkwood Pathmaker
#[test]
fn r42503() {
    check(42503, Equal, 0, 3, None);
}

// Rubblehulk
#[test]
fn r55081() {
    check(55081, Equal, 0, 3, None);
}

// Boneyard Wurm
#[test]
fn r7821() {
    check(7821, Equal, 0, 3, Some((Graveyard, 1, 1)));
}

// Old Stickfingers
#[test]
fn r46629() {
    check(46629, Equal, 0, 3, Some((Graveyard, 1, 1)));
}

// Revenant
#[test]
fn r53669() {
    check(53669, Equal, 0, 3, Some((Graveyard, 1, 1)));
}

// Souls of the Lost
#[test]
fn r61077() {
    check(61077, PlusOneToughness, 0, 4, Some((Graveyard, 1, 1)));
}

// Bronze Guardian
#[test]
fn r8747() {
    check(8747, FixedToughness(5), 0, 1, Some((Battlefield, 1, 1)));
}

// Cephalopod Sentry
#[test]
fn r10533() {
    check(10533, FixedToughness(5), 0, 1, Some((Battlefield, 1, 1)));
}

// Filigree Attendant
#[test]
fn r23663() {
    check(23663, FixedToughness(3), 0, 1, Some((Battlefield, 1, 1)));
}

// Master of Etherium
#[test]
fn r41225() {
    check(41225, Equal, 0, 1, Some((Battlefield, 1, 1)));
}

// Consuming Blob
#[test]
fn r13043() {
    check(13043, PlusOneToughness, 0, 4, Some((Graveyard, 1, 0)));
}

// Nethergoyf
#[test]
fn r44986() {
    check(44986, PlusOneToughness, 0, 4, Some((Graveyard, 1, 0)));
}

// Cosmogoyf
#[test]
fn r13491() {
    check(13491, PlusOneToughness, 0, 2, Some((Exile, 1, 1)));
}

// Crackling Drake
#[test]
fn r13811() {
    check(13811, FixedToughness(4), 0, 4, None);
}

// Lord of Extinction
#[test]
fn r39583() {
    check(39583, Equal, 0, 10, Some((Graveyard, 1, 1)));
}

// Nighthawk Scavenger
#[test]
fn r45247() {
    check(45247, FixedToughness(3), 1, 4, None);
}

// Regal Bunnicorn
#[test]
fn r52861() {
    check(52861, Equal, 0, 3, Some((Battlefield, 1, 1)));
}

// Terravore
#[test]
fn r66123() {
    check(66123, Equal, 0, 1, None);
}
