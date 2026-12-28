//! How long it takes to say that a cost cannot be paid, by board.
//!
//! Every case has real cards by their printed text and asks for one mana more
//! than the board can make. The number of lands grows until one answer takes
//! longer than the limit. Run with
//! `cargo run --profile test-fast -p ironsmith-engine --example unpayable_cost_benchmark`
//! and, optionally, the most lands, the limit in seconds and part of a case name.
use ironsmith::costs::PaymentReason;
use ironsmith::effects::EffectContext;
use ironsmith::mana::ManaCost;
use ironsmith::mana_payment::{ManaPaymentRequest, check_mana_payment, last_mana_payment_perf, plan_first_mana_payment};
use ironsmith::{CounterType, GameState, ManaSymbol, ObjectId, PlayerId, Zone};
use std::time::Instant;

const ALICE: PlayerId = PlayerId(0);
const BOB: PlayerId = PlayerId(1);
const LANDS: [(&str, &str); 5] = [
    ("Forest", "Type: Basic Land — Forest\n({T}: Add {G}.)"),
    ("Island", "Type: Basic Land — Island\n({T}: Add {U}.)"),
    ("Mountain", "Type: Basic Land — Mountain\n({T}: Add {R}.)"),
    ("Swamp", "Type: Basic Land — Swamp\n({T}: Add {B}.)"),
    ("Plains", "Type: Basic Land — Plains\n({T}: Add {W}.)"),
];
const TREASURE: (&str, &str) = ("Treasure", "Type: Artifact — Treasure\n{T}, Sacrifice this artifact: Add one mana of any color.");
const BEAR: (&str, &str) = ("Bear", "Mana cost: {1}{G}\nType: Creature — Bear\nPower/Toughness: 2/2");

/// Name, permanents beside the lands, and the mana they make with `n` lands.
type Case = (&'static str, &'static [(&'static str, &'static str)], fn(u32) -> u32);
const CASES: &[Case] = &[
    ("lands only", &[], |n| n),
    ("Cranial Plating", &[("Cranial Plating", "Mana cost: {2}\nType: Artifact — Equipment\nEquipped creature gets +1/+0 for each artifact you control.\n{B}{B}: Attach this Equipment to target creature you control. Activate only as an instant.\nEquip {1}"), BEAR], |n| n),
    ("Emissary Escort", &[("Emissary Escort", "Mana cost: {1}{U}\nType: Artifact Creature — Robot Soldier\nPower/Toughness: 0/4\nThis creature gets +X/+0, where X is the greatest mana value among other artifacts you control.")], |n| n),
    ("Manglehorn", &[("Manglehorn", "Mana cost: {2}{G}\nType: Creature — Beast\nPower/Toughness: 2/2\nWhen this creature enters, you may destroy target artifact.\nArtifacts your opponents control enter tapped.")], |n| n),
    ("Birgi", &[("Birgi, God of Storytelling", "Mana cost: {2}{R}\nType: Legendary Creature — God\nPower/Toughness: 3/3\nWhenever you cast a spell, add {R}. Until end of turn, you don't lose this mana as steps and phases end.\nCreatures you control can boast twice during each of your turns rather than once.")], |n| n),
    ("Treasure", &[TREASURE], |n| n + 1),
    ("Treasure + Walking Ballista", &[TREASURE, ("Walking Ballista", "Mana cost: {X}{X}\nType: Artifact Creature — Construct\nPower/Toughness: 0/0\nThis creature enters with X +1/+1 counters on it.\n{4}: Put a +1/+1 counter on this creature.\nRemove a +1/+1 counter from this creature: It deals 1 damage to any target.")], |n| n + 1),
    ("Treasure + Lightning Greaves", &[TREASURE, ("Lightning Greaves", "Mana cost: {2}\nType: Artifact — Equipment\nEquipped creature has haste and shroud.\nEquip {0}"), BEAR], |n| n + 1),
    ("Treasure + Glorious Anthem", &[TREASURE, ("Glorious Anthem", "Mana cost: {1}{W}{W}\nType: Enchantment\nCreatures you control get +1/+1."), BEAR], |n| n + 1),
    ("Mirari's Wake", &[("Mirari's Wake", "Mana cost: {3}{G}{W}\nType: Enchantment\nCreatures you control get +1/+1.\nWhenever you tap a land for mana, add one mana of any type that land produced.")], |n| 2 * n),
    ("Wild Growth", &[("Wild Growth", "Mana cost: {G}\nType: Enchantment — Aura\nEnchant land\nWhenever enchanted land is tapped for mana, its controller adds an additional {G}.")], |n| n + 1),
    ("High Tide", &[], |n| n + (n + 3) / 5),
    ("Nyxbloom Ancient", &[("Nyxbloom Ancient", "Mana cost: {4}{G}{G}{G}\nType: Enchantment Creature — Elemental\nPower/Toughness: 5/5\nTrample\nIf you tap a permanent for mana, it produces three times as much of that mana instead.")], |n| 3 * n),
    ("Everflowing Chalice", &[("Everflowing Chalice", "Mana cost: {0}\nType: Artifact\nMultikicker {2}\nThis artifact enters with a charge counter on it for each time it was kicked.\n{T}: Add {C} for each charge counter on this artifact.")], |n| n + 2),
    ("Elvish Archdruid", &[("Elvish Archdruid", "Mana cost: {1}{G}{G}\nType: Creature — Elf Druid\nPower/Toughness: 2/2\nOther Elf creatures you control get +1/+1.\n{T}: Add {G} for each Elf you control.")], |n| n + 1),
    ("Phyrexian Altar + 3 Bears", &[("Phyrexian Altar", "Mana cost: {3}\nType: Artifact\nSacrifice a creature: Add one mana of any color."), BEAR, BEAR, BEAR], |n| n + 3),
    ("Springleaf Drum", &[("Springleaf Drum", "Mana cost: {1}\nType: Artifact\n{T}, Tap an untapped creature you control: Add one mana of any color."), BEAR], |n| n + 1),
    ("convoke, 6 Bears", &[BEAR, BEAR, BEAR, BEAR, BEAR, BEAR], |n| n + 6),
    ("delve, 12 cards", &[], |n| n + 12),
    ("Fellwar Stone, no such colour", &[("Fellwar Stone", "Mana cost: {2}\nType: Artifact\n{T}: Add one mana of any color that a land an opponent controls could produce.")], |n| n + 1),
    ("Incubation Druid", &[("Incubation Druid", "Mana cost: {1}{G}\nType: Creature — Elf Druid\nPower/Toughness: 0/2\n{T}: Add one mana of any type that a land you control could produce. If this creature has a +1/+1 counter on it, add three mana of that type instead.\n{3}{G}{G}: Adapt 3.")], |n| n + 1),
];

struct Board {
    game: GameState,
    most: u32,
}

fn put(game: &mut GameState, (name, text): (&str, &str), owner: PlayerId, zone: Zone) -> ObjectId {
    let card = ironsmith_compiler_runtime::compile_to_runtime_definition(name, text, false)
        .unwrap_or_else(|error| panic!("{name} must compile: {error:?}"));
    let id = game.create_object_from_definition(&card, owner, zone);
    if zone == Zone::Battlefield {
        game.remove_summoning_sickness(id);
    }
    id
}

fn board((name, permanents, most): &Case, lands: u32) -> Board {
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 40);
    game.turn.active_player = ALICE;
    game.turn.priority_player = Some(ALICE);
    for index in 0..lands as usize {
        put(&mut game, LANDS[index % LANDS.len()], ALICE, Zone::Battlefield);
    }
    let first_land = game.battlefield[0];
    for &permanent in *permanents {
        let id = put(&mut game, permanent, ALICE, Zone::Battlefield);
        match permanent.0 {
            "Wild Growth" => {
                assert!(game.attach_object_to_target(id, ironsmith::object::AttachmentTarget::Object(first_land)));
            }
            "Everflowing Chalice" => {
                game.add_counters(id, CounterType::Charge, 2);
            }
            _ => {}
        }
    }
    if *name == "High Tide" {
        let tide = put(&mut game, ("High Tide", "Mana cost: {U}\nType: Instant\nUntil end of turn, whenever a player taps an Island for mana, that player adds an additional {U}."), ALICE, Zone::Graveyard);
        let effects = game.object(tide).unwrap().spell_effect.clone().unwrap();
        for effect in effects.iter() {
            effect.0.execute(&mut game, &mut EffectContext::new_default(tide, ALICE)).unwrap();
        }
    }
    put(&mut game, LANDS[0], BOB, Zone::Battlefield);
    // Something in the library and on the other side, as in a real game.
    for _ in 0..10 {
        put(&mut game, BEAR, ALICE, Zone::Library);
        put(&mut game, BEAR, BOB, Zone::Library);
    }
    game.refresh_continuous_state().unwrap();
    Board { game, most: most(lands) }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let largest: u32 = args.next().map_or(12, |arg| arg.parse().unwrap());
    let limit: f64 = args.next().map_or(2.0, |arg| arg.parse().unwrap());
    let only = args.next().unwrap_or_default();
    for case in CASES.iter().filter(|case| case.0.contains(&only)) {
        for lands in (2..=largest).step_by(2) {
            let Board { mut game, most } = board(case, lands);
            // A keyword of the spell itself is one more way to pay for it.
            let keyword = case.0.split(',').next().filter(|word| ["convoke", "delve"].contains(word));
            let (source, reason) = match keyword {
                Some(word) => {
                    let text = format!("Mana cost: {{1}}\nType: Sorcery\n{word}\nDraw a card.");
                    (put(&mut game, ("Probe", &text), ALICE, Zone::Stack), PaymentReason::CastSpell)
                }
                None => (game.new_object_id(), PaymentReason::Effect),
            };
            if keyword == Some("delve") {
                for _ in 0..12 {
                    put(&mut game, BEAR, ALICE, Zone::Graveyard);
                }
            }
            game.refresh_continuous_state().unwrap();
            let request = |amount: u32| {
                let mut pips = vec![vec![ManaSymbol::Generic(amount as u8)]];
                if case.0.starts_with("Fellwar") && amount > most {
                    // Enough mana, but nothing makes {C}.
                    pips = vec![vec![ManaSymbol::Generic(most as u8 - 1)], vec![ManaSymbol::Colorless]];
                }
                ManaPaymentRequest::new(ALICE, source, reason, ManaCost::from_pips(pips))
            };
            assert!(plan_first_mana_payment(&game, &request(most)).is_ok(), "{} can pay {most}", case.0);
            let too_much = request(most + 1);
            let started = Instant::now();
            let answer = check_mana_payment(&game, &too_much);
            let once = started.elapsed().as_secs_f64();
            assert!(answer.is_err(), "{} cannot pay {}", case.0, most + 1);
            // Short answers are repeated for a stable median.
            let mut times = vec![once];
            while times.len() < 31 && times.iter().sum::<f64>() < 0.5 {
                let started = Instant::now();
                std::hint::black_box(check_mana_payment(&game, &too_much)).unwrap_err();
                times.push(started.elapsed().as_secs_f64());
            }
            let _ = plan_first_mana_payment(&game, &too_much);
            let nodes = last_mana_payment_perf().visited_nodes;
            times.sort_by(f64::total_cmp);
            println!("{}\t{lands}\t{}\t{:.3}\t{nodes}", case.0, most + 1, times[times.len() / 2] * 1000.0);
            if once > limit {
                break;
            }
        }
    }
}
