//! These cases isolate the mana-value clauses of the rulings. Start at
//! the post-payment state; legality of a payment, other spell effects and
//! timing are outside the scope of these assertions.
use super::*;
use ironsmith::card::LinkedFaceLayout;
use ironsmith::game_state::StackEntry;
use ironsmith::{ChooseSpec, EffectContext, UnifiedObjectSnapshot, Value};

fn check(g: &GameState, id: ObjectId, expected: u32) {
    // Live effect evaluation and last-known information must agree.
    let mv = ironsmith::effects::helpers::resolve_value(
        g,
        &Value::ManaValueOf(Box::new(ChooseSpec::SpecificObject(id))),
        &EffectContext::new_default(id, A),
    )
    .unwrap();
    assert_eq!(mv, expected as i32, "live value for {id:?}");
    assert_eq!(
        UnifiedObjectSnapshot::from_object_id(g, id)
            .unwrap()
            .mana_value(),
        expected,
        "snapshot for {id:?}"
    );
}

fn payment(ruling: usize, paid: &str, x: Option<u32>, expected: u32, off_stack: u32) {
    let mut g = game();
    let def = card(ruling);
    let id = g.create_object_from_definition(&def, A, Zone::Stack);
    let mut entry = StackEntry::new(id, A);
    entry.x_value = x;
    g.push_to_stack(entry);
    let obj = g.object_mut(id).unwrap();
    obj.x_value = x;
    let pool = &mut obj.mana_spent_to_cast;
    for unit in paid.chars() {
        match unit {
            'W' => pool.white += 1,
            'U' => pool.blue += 1,
            'B' => pool.black += 1,
            'R' => pool.red += 1,
            'G' => pool.green += 1,
            'C' => pool.colorless += 1,
            _ => panic!("invalid mana fixture"),
        }
    }
    assert_ne!(
        pool.total(),
        expected,
        "must distinguish payment from mana value"
    );
    obj.caster_mana_spent_to_cast = Some(pool.total());
    check(&g, id, expected);
    let grave = g.create_object_from_definition(&def, A, Zone::Graveyard);
    check(&g, grave, off_stack);
}

fn adjusted(ruling: usize, paid: &str, expected: u32) {
    payment(ruling, paid, None, expected, expected);
}

// Only the printed type and cost of the second face are needed. In particular
// do not insert a mana cost on a transforming back face.
fn linked(
    g: &mut GameState,
    ruling: usize,
    name: &str,
    block: &str,
    layout: LinkedFaceLayout,
) -> (CardDefinition, CardDefinition) {
    let mut front = card(ruling);
    let mut other =
        ironsmith_compiler_runtime::compile_to_runtime_definition(name, block, false).unwrap();
    front.card.other_face = Some(other.card.id);
    front.card.other_face_name = Some(other.card.name.clone());
    other.card.other_face = Some(front.card.id);
    other.card.other_face_name = Some(front.card.name.clone());
    for def in [&mut front, &mut other] {
        def.card.linked_face_layout = layout;
        g.register_linked_face_definition(def);
    }
    (front, other)
}

fn transform(ruling: usize, name: &str, block: &str, expected: u32) {
    let mut g = game();
    let (front, back) = linked(&mut g, ruling, name, block, LinkedFaceLayout::TransformLike);
    let id = g.create_object_from_definition(&front, A, Zone::Battlefield);
    check(&g, id, expected);
    g.object_mut(id).unwrap().apply_definition_face(&back);
    assert!(g.object(id).unwrap().mana_cost.is_none());
    check(&g, id, expected);
    let grave = g.create_object_from_definition(&front, A, Zone::Graveyard);
    check(&g, grave, expected);
}

fn spell_faces(
    ruling: usize,
    name: &str,
    block: &str,
    front_mv: u32,
    other_mv: u32,
    layout: LinkedFaceLayout,
) {
    let mut g = game();
    let (front, other) = linked(&mut g, ruling, name, block, layout);
    for zone in [Zone::Library, Zone::Graveyard, Zone::Hand, Zone::Exile] {
        let id = g.create_object_from_definition(&front, A, zone);
        let expected = if layout == LinkedFaceLayout::Split {
            front_mv + other_mv
        } else {
            front_mv
        };
        check(&g, id, expected);
    }
    for (def, mv) in [(&front, front_mv), (&other, other_mv)] {
        let id = g.create_object_from_definition(def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(id, A));
        check(&g, id, mv);
    }
}

// Ajani, Sleeper Agent
#[test]
fn r1350() {
    adjusted(1350, "CGW", 4);
}

// Dismember
#[test]
fn r17355() {
    adjusted(17355, "C", 3);
}

// Jace, the Perfected Mind
#[test]
fn r34835() {
    adjusted(34835, "CCU", 4);
}

// K'rrik, Son of Yawgmoth
#[test]
fn r35675() {
    adjusted(35675, "CCCC", 7);
}

// Lukka, Bound to Ruin
#[test]
fn r39854() {
    adjusted(39854, "CCRG", 5);
}

// Mental Misstep
#[test]
fn r41646() {
    adjusted(41646, "", 1);
}

// Nahiri, the Unforgiving
#[test]
fn r44411() {
    adjusted(44411, "CRW", 4);
}

// Nissa, Ascended Animist
#[test]
fn r45538() {
    adjusted(45538, "CCCGG", 7);
}

// Tamiyo, Compleated Sage
#[test]
fn r65257() {
    adjusted(65257, "CCGU", 5);
}

// Vraska, Betrayal's Sting
#[test]
fn r73908() {
    adjusted(73908, "CCCCB", 6);
}

// Dargo, the Shipwrecker
#[test]
fn r15278() {
    adjusted(15278, "CCCCR", 7);
}

// Death-Rattle Oni
#[test]
fn r15908() {
    adjusted(15908, "CCCCB", 7);
}

// Ephara's Dispersal
#[test]
fn r21030() {
    adjusted(21030, "U", 3);
}

// Force of Will
#[test]
fn r24713() {
    adjusted(24713, "", 5);
}

// Lightning Axe
#[test]
fn r38880() {
    adjusted(38880, "CCCCCR", 1);
}

// Mage Duel
#[test]
fn r40232() {
    adjusted(40232, "G", 3);
}

// Mascot Interception
#[test]
fn r41107() {
    adjusted(41107, "R", 4);
}

// Mogg Salvage
#[test]
fn r43132() {
    adjusted(43132, "", 3);
}

// Mortality Spear
#[test]
fn r43683() {
    adjusted(43683, "BG", 4);
}

// Murktide Regent
#[test]
fn r43987() {
    adjusted(43987, "CCUU", 7);
}

// Price of Fame
#[test]
fn r49998() {
    adjusted(49998, "CB", 4);
}

// Sorcerous Squall
#[test]
fn r60817() {
    adjusted(60817, "CCCUUU", 9);
}

// Sproutback Trudge
#[test]
fn r62092() {
    adjusted(62092, "CCCGG", 9);
}

// Wild-Magic Sorcerer
#[test]
fn r75192() {
    adjusted(75192, "", 4);
}

// Bonfire of the Damned
#[test]
fn r7824() {
    payment(7824, "CCCCR", Some(4), 9, 1);
}

// Conflagrate
#[test]
fn r12789() {
    payment(12789, "RR", Some(3), 7, 1);
}

// Disrupting Shoal
#[test]
fn r17410() {
    payment(17410, "", Some(3), 5, 2);
}

// Entreat the Angels
#[test]
fn r20994() {
    payment(20994, "CCCCWW", Some(4), 11, 3);
}

// Fall of the Titans
#[test]
fn r22612() {
    payment(22612, "CCCCR", Some(4), 9, 1);
}

// Fireball
#[test]
fn r23893() {
    payment(23893, "CCCCCCCR", Some(5), 6, 1);
}

// Ajani, Nacatl Pariah // Ajani, Nacatl Avenger
#[test]
fn r1343() {
    transform(
        1343,
        "Ajani, Nacatl Avenger",
        "Type: Legendary Planeswalker — Ajani",
        2,
    );
}

// Arcee, Sharpshooter // Arcee, Acrobatic Coupe
#[test]
fn r3062() {
    transform(
        3062,
        "Arcee, Acrobatic Coupe",
        "Type: Legendary Artifact — Vehicle",
        3,
    );
}

// Ashling, Rekindled // Ashling, Rimebound
#[test]
fn r3879() {
    transform(
        3879,
        "Ashling, Rimebound",
        "Type: Legendary Creature — Elemental Wizard",
        2,
    );
}

// Chandra, Fire of Kaladesh // Chandra, Roaring Flame
#[test]
fn r10816() {
    let mut g = game();
    let (front, back) = linked(
        &mut g,
        10816,
        "Chandra, Roaring Flame",
        "Type: Legendary Planeswalker — Chandra",
        LinkedFaceLayout::TransformLike,
    );
    let mut id = g.create_object_from_definition(&front, A, Zone::Battlefield);
    g.object_mut(id).unwrap().apply_definition_face(&back);
    for zone in [Zone::Exile, Zone::Graveyard, Zone::Hand, Zone::Library] {
        id = g.move_object_by_effect(id, zone).unwrap();
        check(&g, id, 3);
    }
}

// Chandra, Fire of Kaladesh // Chandra, Roaring Flame
#[test]
fn r10818() {
    transform(
        10818,
        "Chandra, Roaring Flame",
        "Type: Legendary Planeswalker — Chandra",
        3,
    );
}

// Hidetsugu Consumes All // Vessel of the All-Consuming
#[test]
fn r31017() {
    transform(
        31017,
        "Vessel of the All-Consuming",
        "Type: Enchantment Creature — Ogre Shaman",
        3,
    );
}

// Nicol Bolas, the Ravager // Nicol Bolas, the Arisen
#[test]
fn r45183() {
    transform(
        45183,
        "Nicol Bolas, the Arisen",
        "Type: Legendary Planeswalker — Bolas",
        4,
    );
}

// Alive // Well
#[test]
fn r1627() {
    spell_faces(
        1627,
        "Well",
        "Mana cost: {W}\nType: Sorcery",
        4,
        1,
        LinkedFaceLayout::Split,
    );
}

// Appeal // Authority
#[test]
fn r2704() {
    spell_faces(
        2704,
        "Authority",
        "Mana cost: {1}{W}\nType: Sorcery",
        1,
        2,
        LinkedFaceLayout::Split,
    );
}

// Assault // Battery
#[test]
fn r3949() {
    spell_faces(
        3949,
        "Battery",
        "Mana cost: {3}{G}\nType: Sorcery",
        1,
        4,
        LinkedFaceLayout::Split,
    );
}

// Cease // Desist
#[test]
fn r10366() {
    spell_faces(
        10366,
        "Desist",
        "Mana cost: {4}{G/W}{G/W}\nType: Sorcery",
        2,
        6,
        LinkedFaceLayout::Split,
    );
}

// Bloomvine Regent // Claim Territory
#[test]
fn r7400() {
    spell_faces(
        7400,
        "Claim Territory",
        "Mana cost: {2}{G}\nType: Sorcery — Omen",
        5,
        3,
        LinkedFaceLayout::None,
    );
}

// Indulge // Excess
#[test]
fn r32888() {
    spell_faces(
        32888,
        "Excess",
        "Mana cost: {1}{R}\nType: Sorcery",
        3,
        2,
        LinkedFaceLayout::Split,
    );
}

// Road // Ruin
#[test]
fn r54434() {
    spell_faces(
        54434,
        "Ruin",
        "Mana cost: {1}{R}{R}\nType: Sorcery",
        3,
        3,
        LinkedFaceLayout::Split,
    );
}

// Altar of Bhaal // Bone Offering
#[test]
fn r1818() {
    spell_faces(
        1818,
        "Bone Offering",
        "Mana cost: {2}{B}\nType: Sorcery — Adventure",
        2,
        3,
        LinkedFaceLayout::None,
    );
}

// Brightcap Badger // Fungus Frolic
#[test]
fn r8537() {
    spell_faces(
        8537,
        "Fungus Frolic",
        "Mana cost: {2}{G}\nType: Instant — Adventure",
        4,
        3,
        LinkedFaceLayout::None,
    );
}

// Karvanista, Loyal Lupari // Lupari Shield
#[test]
fn r36102() {
    spell_faces(
        36102,
        "Lupari Shield",
        "Mana cost: {1}{G}\nType: Sorcery — Adventure",
        5,
        2,
        LinkedFaceLayout::None,
    );
}

// Kellan, Daring Traveler // Journey On
#[test]
fn r36463() {
    spell_faces(
        36463,
        "Journey On",
        "Mana cost: {G}\nType: Sorcery — Adventure",
        2,
        1,
        LinkedFaceLayout::None,
    );
}

// Ondu Knotmaster // Throw a Line
#[test]
fn r46801() {
    spell_faces(
        46801,
        "Throw a Line",
        "Mana cost: {W}{B}\nType: Sorcery — Adventure",
        4,
        2,
        LinkedFaceLayout::None,
    );
}

// Twice Upon a Time // Unlikely Meeting
#[test]
fn r70244() {
    spell_faces(
        70244,
        "Unlikely Meeting",
        "Mana cost: {2}{U}\nType: Sorcery — Adventure",
        6,
        3,
        LinkedFaceLayout::None,
    );
}
