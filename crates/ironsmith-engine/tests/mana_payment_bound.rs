//! The payment bound against the complete search, on many small boards.
//!
//! The engine refuses a cost without a search when its bound says that the
//! board cannot make enough mana. With `IRONSMITH_TALLY_CHECK` set, every such
//! refusal is searched in full as well, and a payment found there panics.
//! These boards are random mixes of real cards by their printed text. To check
//! the bound with another card, add a line to `CARDS`.
use ironsmith::cards::CardDefinition;
use ironsmith::costs::PaymentReason;
use ironsmith::mana::ManaCost;
use ironsmith::mana_payment::{ManaPaymentRequest, last_mana_payment_perf, plan_first_mana_payment};
use ironsmith::object::AttachmentTarget;
use ironsmith::{CardType, CounterType, GameState, ManaSymbol, ObjectId, PlayerId, Zone};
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
    // Mana.
    ("Treasure", "Type: Artifact — Treasure\n{T}, Sacrifice this artifact: Add one mana of any color."),
    ("Mana Confluence", "Type: Land\n{T}, Pay 1 life: Add one mana of any color."),
    ("City of Brass", "Type: Land\nWhenever this land becomes tapped, it deals 1 damage to you.\n{T}: Add one mana of any color."),
    ("Llanowar Elves", "Mana cost: {G}\nType: Creature — Elf Druid\nPower/Toughness: 1/1\n{T}: Add {G}."),
    ("Elvish Spirit Guide", "Mana cost: {2}{G}\nType: Creature — Elf Spirit\nPower/Toughness: 2/2\nExile this card from your hand: Add {G}."),
    ("Dimir Signet", "Mana cost: {2}\nType: Artifact\n{1}, {T}: Add {U}{B}."),
    ("Mox Opal", "Mana cost: {0}\nType: Legendary Artifact\nMetalcraft — {T}: Add one mana of any color. Activate only if you control three or more artifacts."),
    ("Springleaf Drum", "Mana cost: {1}\nType: Artifact\n{T}, Tap an untapped creature you control: Add one mana of any color."),
    ("Phyrexian Altar", "Mana cost: {3}\nType: Artifact\nSacrifice a creature: Add one mana of any color."),
    // An amount that is counted.
    ("Everflowing Chalice", "Mana cost: {0}\nType: Artifact\nMultikicker {2}\nThis artifact enters with a charge counter on it for each time it was kicked.\n{T}: Add {C} for each charge counter on this artifact."),
    ("Elvish Archdruid", "Mana cost: {1}{G}{G}\nType: Creature — Elf Druid\nPower/Toughness: 2/2\nOther Elf creatures you control get +1/+1.\n{T}: Add {G} for each Elf you control."),
    ("Priest of Titania", "Mana cost: {1}{G}\nType: Creature — Elf Druid\nPower/Toughness: 1/1\n{T}: Add {G} for each Elf on the battlefield."),
    ("Tolarian Academy", "Type: Legendary Land\n{T}: Add {U} for each artifact you control."),
    ("Gaea's Cradle", "Type: Legendary Land\n{T}: Add {G} for each creature you control."),
    ("Cabal Coffers", "Type: Land\n{2}, {T}: Add {B} for each Swamp you control."),
    // A color that is read from the board.
    ("Fellwar Stone", "Mana cost: {2}\nType: Artifact\n{T}: Add one mana of any color that a land an opponent controls could produce."),
    ("Reflecting Pool", "Type: Land\n{T}: Add one mana of any type that a land you control could produce."),
    // More mana for a tap, or an ability that comes from another permanent.
    ("Wild Growth", "Mana cost: {G}\nType: Enchantment — Aura\nEnchant land\nWhenever enchanted land is tapped for mana, its controller adds an additional {G}."),
    ("Mirari's Wake", "Mana cost: {3}{G}{W}\nType: Enchantment\nCreatures you control get +1/+1.\nWhenever you tap a land for mana, add one mana of any type that land produced."),
    ("Nyxbloom Ancient", "Mana cost: {4}{G}{G}{G}\nType: Enchantment Creature — Elemental\nPower/Toughness: 5/5\nTrample\nIf you tap a permanent for mana, it produces three times as much of that mana instead."),
    ("Cryptolith Rite", "Mana cost: {1}{G}\nType: Enchantment\nCreatures you control have \"{T}: Add one mana of any color.\""),
    ("Paradise Mantle", "Mana cost: {0}\nType: Artifact — Equipment\nEquipped creature has \"{T}: Add one mana of any color.\"\nEquip {1}"),
    ("Goldspan Dragon", "Mana cost: {3}{R}{R}\nType: Creature — Dragon\nPower/Toughness: 4/4\nFlying, haste\nTreasures you control have \"{T}, Sacrifice this artifact: Add two mana of any one color.\""),
    // No mana for a payment, but the bound has to look at them.
    ("Birgi, God of Storytelling", "Mana cost: {2}{R}\nType: Legendary Creature — God\nPower/Toughness: 3/3\nWhenever you cast a spell, add {R}. Until end of turn, you don't lose this mana as steps and phases end.\nCreatures you control can boast twice during each of your turns rather than once."),
    ("Manglehorn", "Mana cost: {2}{G}\nType: Creature — Beast\nPower/Toughness: 2/2\nWhen this creature enters, you may destroy target artifact.\nArtifacts your opponents control enter tapped."),
    ("Emissary Escort", "Mana cost: {1}{U}\nType: Artifact Creature — Robot Soldier\nPower/Toughness: 0/4\nThis creature gets +X/+0, where X is the greatest mana value among other artifacts you control."),
    ("Walking Ballista", "Mana cost: {X}{X}\nType: Artifact Creature — Construct\nPower/Toughness: 0/0\nThis creature enters with X +1/+1 counters on it.\n{4}: Put a +1/+1 counter on this creature.\nRemove a +1/+1 counter from this creature: It deals 1 damage to any target."),
    ("Lightning Greaves", "Mana cost: {2}\nType: Artifact — Equipment\nEquipped creature has haste and shroud.\nEquip {0}"),
    ("Glorious Anthem", "Mana cost: {1}{W}{W}\nType: Enchantment\nCreatures you control get +1/+1."),
    ("Cranial Plating", "Mana cost: {2}\nType: Artifact — Equipment\nEquipped creature gets +1/+0 for each artifact you control.\nEquip {1}"),
    ("Serra Avatar", "Mana cost: {4}{W}{W}{W}\nType: Creature — Avatar\nPower/Toughness: */*\nSerra Avatar's power and toughness are each equal to your life total."),
    ("Blood Moon", "Mana cost: {2}{R}\nType: Enchantment\nNonbasic lands are Mountains."),
    ("Humility", "Mana cost: {2}{W}{W}\nType: Enchantment\nAll creatures lose all abilities and have base power and toughness 1/1."),
    // More in the graveyard than on the battlefield, and what puts them there.
    ("Phyrexian Tower", "Type: Legendary Land\n{T}: Add {C}.\n{T}, Sacrifice a creature: Add {B}{B}."),
    ("Bog Witch", "Mana cost: {2}{B}\nType: Creature — Human Spellshaper\nPower/Toughness: 1/1\n{B}, {T}, Discard a card: Add {B}{B}{B}."),
    ("Anger", "Mana cost: {3}{R}\nType: Creature — Incarnation\nPower/Toughness: 2/2\nHaste\nAs long as this card is in your graveyard and you control a Mountain, creatures you control have haste."),
    ("Riftstone Portal", "Type: Land\n{T}: Add {C}.\nAs long as this card is in your graveyard, lands you control have \"{T}: Add {G} or {W}.\""),
    ("Circle of Dreams Druid", "Mana cost: {G}{G}{G}\nType: Creature — Elf Druid\nPower/Toughness: 2/1\n{T}: Add {G} for each creature you control."),
    ("Death's Shadow", "Mana cost: {B}\nType: Creature — Avatar\nPower/Toughness: 13/13\nThis creature gets -X/-X, where X is your life total."),
    ("Tarmogoyf", "Mana cost: {1}{G}\nType: Creature — Lhurgoyf\nPower/Toughness: */1+*\nTarmogoyf's power is equal to the number of card types among cards in all graveyards and its toughness is equal to that number plus 1."),
    ("Bear", "Mana cost: {1}{G}\nType: Creature — Bear\nPower/Toughness: 2/2"),
];

/// Numbers that are the same in every run (xorshift).
struct Dice(u64);

impl Dice {
    fn below(&mut self, end: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % end as u64) as usize
    }
}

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

/// Lands and permanents for the payer, one more for the opponent, and what
/// was put there, for the message.
fn board(dice: &mut Dice) -> (GameState, Vec<&'static str>) {
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    game.turn.active_player = PLAYERS[0];
    game.turn.priority_player = Some(PLAYERS[0]);
    let mut names = Vec::new();
    for _ in 0..1 + dice.below(3) {
        let land = LANDS[dice.below(LANDS.len())];
        put(&mut game, land, PLAYERS[0], Zone::Battlefield);
        names.push(land.0);
    }
    put(&mut game, LANDS[dice.below(LANDS.len())], PLAYERS[1], Zone::Battlefield);
    for index in 0..4 {
        let card = CARDS[dice.below(CARDS.len())];
        // The last one belongs to the opponent on half of the boards.
        let owner = PLAYERS[usize::from(index == 3 && dice.below(2) == 0)];
        let zone = match card.0 {
            "Elvish Spirit Guide" => Zone::Hand,
            "Anger" | "Riftstone Portal" if dice.below(2) == 0 => Zone::Hand,
            _ => Zone::Battlefield,
        };
        let id = put(&mut game, card, owner, zone);
        names.push(card.0);
        if zone != Zone::Battlefield {
            continue;
        }
        if owner != PLAYERS[0] {
            names.push("(opponent)");
        }
        if dice.below(5) == 0 {
            game.set_summoning_sick(id);
        }
        if dice.below(8) == 0 {
            game.tap(id);
            names.push("(tapped)");
        }
        let counter = match card.0 {
            "Everflowing Chalice" => CounterType::Charge,
            "Walking Ballista" => CounterType::PlusOnePlusOne,
            _ => continue,
        };
        game.add_counters(id, counter, 1 + dice.below(2) as u32);
    }
    // Auras and Equipment go on something that they fit.
    let permanents = game.battlefield.clone();
    for &id in &permanents {
        let text = game.object(id).unwrap().name.to_string();
        let kind = match text.as_str() {
            "Wild Growth" => CardType::Land,
            "Paradise Mantle" | "Lightning Greaves" | "Cranial Plating" => CardType::Creature,
            _ => continue,
        };
        let hosts: Vec<_> = permanents.iter().copied()
            .filter(|&host| host != id && game.object(host).unwrap().card_types.contains(&kind)).collect();
        if !hosts.is_empty() {
            assert!(game.attach_object_to_target(id, AttachmentTarget::Object(hosts[dice.below(hosts.len())])));
        }
    }
    game.refresh_continuous_state().unwrap();
    (game, names)
}

/// Turns on the comparison before a test asks for its first payment.
fn compare_every_refusal() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    // SAFETY: nothing in this program reads this variable before a payment.
    ONCE.call_once(|| unsafe { std::env::set_var("IRONSMITH_TALLY_CHECK", "1") });
}

/// The random boards seldom have all the cards that such a payment needs.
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

#[test]
fn a_cost_the_bound_refuses_is_refused_by_the_complete_search() {
    compare_every_refusal();
    let number = |name: &str, default: u64| {
        std::env::var(name).ok().map_or(default, |value| value.parse().unwrap())
    };
    let (seed, boards) = (number("BOUND_SEED", 1), number("BOUND_BOARDS", 40));
    let (mut refused, mut without_search, mut paid) = (0, 0, 0);
    for index in 0..boards {
        let mut dice = Dice((seed + index).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let (mut game, names) = board(&mut dice);
        let source = game.new_object_id();
        // One or two colored symbols, and more and more generic mana.
        let colored: Vec<_> = (0..dice.below(3))
            .map(|_| [ManaSymbol::White, ManaSymbol::Blue, ManaSymbol::Black, ManaSymbol::Red, ManaSymbol::Green][dice.below(5)])
            .collect();
        for generic in 0..24 {
            let mut pips = vec![vec![ManaSymbol::Generic(generic)]];
            pips.extend(colored.iter().map(|&symbol| vec![symbol]));
            let request = ManaPaymentRequest::new(PLAYERS[0], source, PaymentReason::Effect, ManaCost::from_pips(pips));
            let answer = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                plan_first_mana_payment(&game, &request).is_ok()
            }));
            let Ok(payable) = answer else {
                panic!("board {}: {names:?}, {colored:?} and {generic} generic mana", seed + index);
            };
            if payable {
                paid += 1;
                continue;
            }
            refused += 1;
            without_search += u32::from(last_mana_payment_perf().visited_nodes == 0);
            // A larger cost is refused as well.
            break;
        }
    }
    println!("{paid} costs paid, {refused} refused, {without_search} of them without a search");
    // The comparison is worth nothing when the bound never answers.
    assert!(paid > boards as u32 && without_search * 3 > refused, "{without_search} of {refused}");
}
