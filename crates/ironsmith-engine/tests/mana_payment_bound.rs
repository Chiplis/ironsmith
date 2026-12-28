//! The payment bound against the complete search, on small boards.
//!
//! The engine refuses a cost without a search when its bound says that the
//! board cannot make enough mana. With `IRONSMITH_TALLY_CHECK` set, every such
//! refusal is searched in full as well, and a payment found there panics.
use ironsmith::cards::CardDefinition;
use ironsmith::costs::PaymentReason;
use ironsmith::mana::ManaCost;
use ironsmith::mana_payment::{ManaPaymentRequest, plan_first_mana_payment};
use ironsmith::{GameState, ManaSymbol, ObjectId, PlayerId, Zone};
use std::cell::RefCell;
use std::collections::HashMap;

const PLAYERS: [PlayerId; 2] = [PlayerId(0), PlayerId(1)];
const LANDS: [(&str, &str); 5] = [
    ("Forest", "Type: Basic Land — Forest\n({T}: Add {G}.)"),
    ("Island", "Type: Basic Land — Island\n({T}: Add {U}.)"),
    ("Mountain", "Type: Basic Land — Mountain\n({T}: Add {R}.)"),
    ("Swamp", "Type: Basic Land — Swamp\n({T}: Add {B}.)"),
    ("Plains", "Type: Basic Land — Plains\n({T}: Add {W}.)"),
];
const CARDS: &[(&str, &str)] = &[
    ("Treasure", "Type: Artifact — Treasure\n{T}, Sacrifice this artifact: Add one mana of any color."),
    ("Llanowar Elves", "Mana cost: {G}\nType: Creature — Elf Druid\nPower/Toughness: 1/1\n{T}: Add {G}."),
    ("Lightning Greaves", "Mana cost: {2}\nType: Artifact — Equipment\nEquipped creature has haste and shroud.\nEquip {0}"),
    ("Phyrexian Tower", "Type: Legendary Land\n{T}: Add {C}.\n{T}, Sacrifice a creature: Add {B}{B}."),
    ("Bog Witch", "Mana cost: {2}{B}\nType: Creature — Human Spellshaper\nPower/Toughness: 1/1\n{B}, {T}, Discard a card: Add {B}{B}{B}."),
    ("Anger", "Mana cost: {3}{R}\nType: Creature — Incarnation\nPower/Toughness: 2/2\nHaste\nAs long as this card is in your graveyard and you control a Mountain, creatures you control have haste."),
    ("Riftstone Portal", "Type: Land\n{T}: Add {C}.\nAs long as this card is in your graveyard, lands you control have \"{T}: Add {G} or {W}.\""),
    ("Circle of Dreams Druid", "Mana cost: {G}{G}{G}\nType: Creature — Elf Druid\nPower/Toughness: 2/1\n{T}: Add {G} for each creature you control."),
    ("Death's Shadow", "Mana cost: {B}\nType: Creature — Avatar\nPower/Toughness: 13/13\nThis creature gets -X/-X, where X is your life total."),
    ("Tarmogoyf", "Mana cost: {1}{G}\nType: Creature — Lhurgoyf\nPower/Toughness: */1+*\nTarmogoyf's power is equal to the number of card types among cards in all graveyards and its toughness is equal to that number plus 1."),
];

thread_local! {
    /// Compiling a card can take seconds, and most boards use the same ones.
    static COMPILED: RefCell<HashMap<&'static str, CardDefinition>> = RefCell::default();
}

fn put(game: &mut GameState, (name, text): (&'static str, &str), owner: PlayerId, zone: Zone) -> ObjectId {
    COMPILED.with_borrow_mut(|compiled| {
        let card = compiled.entry(name).or_insert_with(|| {
            ironsmith_compiler_runtime::compile_to_runtime_definition(name, text, false)
                .unwrap_or_else(|error| panic!("{name} must compile: {error:?}"))
        });
        game.create_object_from_definition(card, owner, zone)
    })
}

fn known(name: &str) -> (&'static str, &'static str) {
    *LANDS.iter().chain(CARDS).find(|card| card.0 == name).unwrap()
}

/// Turns on the comparison before a test asks for its first payment.
fn compare_every_refusal() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    // SAFETY: nothing in this program reads this variable before a payment.
    ONCE.call_once(|| unsafe { std::env::set_var("IRONSMITH_TALLY_CHECK", "1") });
}

#[test]
fn a_card_that_works_from_the_graveyard_can_help_to_pay() {
    compare_every_refusal();
    // On the battlefield, in the hand, and the most it pays: generic mana with
    // or without one colored symbol. The last permanent came this turn.
    type Row<'a> = (&'a [&'a str], Option<&'a str>, u8, Option<ManaSymbol>);
    let rows: &[Row] = &[
        (&["Phyrexian Tower", "Mountain", "Anger", "Llanowar Elves"], None, 4, None),
        (&["Phyrexian Tower", "Mountain", "Anger", "Treasure", "Lightning Greaves", "Llanowar Elves"], None, 5, None),
        (&["Phyrexian Tower", "Mountain", "Anger", "Death's Shadow", "Llanowar Elves"], None, 4, None),
        (&["Phyrexian Tower", "Mountain", "Anger", "Tarmogoyf", "Llanowar Elves"], None, 4, None),
        (&["Phyrexian Tower", "Mountain", "Anger", "Circle of Dreams Druid"], None, 4, None),
        (&["Phyrexian Tower", "Mountain", "face-down Anger", "Llanowar Elves"], None, 4, None),
        (&["Bog Witch", "Swamp", "Mountain", "Llanowar Elves"], Some("Anger"), 5, None),
        (&["Bog Witch", "Swamp", "Mountain"], Some("Riftstone Portal"), 0, Some(ManaSymbol::Green)),
        (&["Bog Witch", "Swamp", "Mountain"], Some("Riftstone Portal"), 3, Some(ManaSymbol::White)),
    ];
    let mut wrong = Vec::new();
    for &(permanents, in_hand, generic, color) in rows {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        game.turn.active_player = PLAYERS[0];
        game.turn.priority_player = Some(PLAYERS[0]);
        for (index, name) in permanents.iter().enumerate() {
            let face_up = name.trim_start_matches("face-down ");
            let id = put(&mut game, known(face_up), PLAYERS[0], Zone::Battlefield);
            if face_up != *name {
                game.set_face_down(id);
            }
            if index + 1 == permanents.len() {
                game.set_summoning_sick(id);
            }
        }
        if let Some(name) = in_hand {
            put(&mut game, known(name), PLAYERS[0], Zone::Hand);
        }
        game.refresh_continuous_state().unwrap();
        let source = game.new_object_id();
        for (more, payable) in [(0, true), (1, false)] {
            if more == 1 && generic == 0 {
                continue;
            }
            let mut pips = vec![vec![ManaSymbol::Generic(generic + more)]];
            pips.extend(color.map(|symbol| vec![symbol]));
            let request = ManaPaymentRequest::new(PLAYERS[0], source, PaymentReason::Effect, ManaCost::from_pips(pips));
            if plan_first_mana_payment(&game, &request).is_ok() != payable {
                wrong.push(format!("{permanents:?} {in_hand:?} {} {color:?}", generic + more));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
