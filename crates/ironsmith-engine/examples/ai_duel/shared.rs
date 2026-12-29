mod academy;
mod advanced;
mod agent;
mod artifact;
mod assembly;
mod battle;
mod burn;
mod cards;
mod coach;
mod combo;
mod control;
mod curriculum;
mod defense;
mod duel;
mod faeries;
mod fallback;
mod finishers;
mod forge;
mod grave_plan;
mod horizon;
mod impact;
mod interaction;
mod joint;
mod mechanics;
mod menus;
mod opening;
mod payment;
mod planner;
mod plans;
mod policy;
#[path = "cantrip/port.rs"]
mod port;
mod position;
mod prison;
mod projection;
mod prompts;
mod ramp;
mod reply;
mod reserve;
mod resources;
mod sequence;
mod spell_sequence;
mod spell_worlds;
mod storm;
mod tactics;
mod unified;
mod venture;
mod wildfire;

use agent::{Agent, Seat};
use ironsmith::cards::{CardDefinition, builders::CardDefinitionBuilder};
use ironsmith::engine::prelude::{GameState, PlayerId, TriggerQueue, Zone};
use ironsmith::mana::{ManaCost, ManaSymbol};
use ironsmith::{CardId, CardType, PowerToughness, Subtype};
use ironsmith::{effect::Effect, target::ChooseSpec};
use policy::Model;

#[derive(Clone)]
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let z = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
}

// Anonymous vanilla fixtures keep the observation contract auditable. There
// are no hidden combat tricks, alternate costs or abilities to encode.
fn deck(fast: bool) -> Vec<CardDefinition> {
    let forest = CardDefinitionBuilder::new(CardId::new(), "Forest")
        .card_types(vec![CardType::Land])
        .subtypes(vec![Subtype::Forest])
        .build();
    let mut cards = vec![forest; 17];
    let curve = if fast {
        [
            (4, 1, 2, 1),
            (4, 2, 2, 2),
            (4, 2, 3, 1),
            (4, 3, 3, 3),
            (4, 3, 4, 2),
            (3, 4, 4, 4),
        ]
    } else {
        [
            (4, 1, 1, 2),
            (4, 2, 2, 2),
            (4, 3, 2, 4),
            (4, 3, 3, 3),
            (4, 4, 4, 4),
            (3, 5, 6, 5),
        ]
    };
    for (count, cost, power, toughness) in curve {
        let price = ManaCost::from_symbols(vec![ManaSymbol::Green]).add_generic(cost - 1);
        let name = format!("Duel {cost} {power}/{toughness}");
        let card = CardDefinitionBuilder::new(CardId::new(), &name)
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(power, toughness))
            .mana_cost(price)
            .build();
        cards.extend(std::iter::repeat_n(card, count));
    }
    cards
}

// Only sorceries, so hypothetical combat cannot reveal hidden responses.
// Each curve trades four creatures for two copies of each burn spell.
fn spell_deck(fast: bool) -> Vec<CardDefinition> {
    let mut cards = deck(fast);
    for (slot, amount) in [(21, 2), (29, 3)] {
        let name = format!("Duel Spark {amount}");
        let spell = CardDefinitionBuilder::new(CardId::new(), &name)
            .card_types(vec![CardType::Sorcery])
            .mana_cost(
                ManaCost::from_symbols(vec![ManaSymbol::Green]).add_generic(amount as u32 - 2),
            )
            .oracle_text(&format!("{name} deals {amount} damage to any target."))
            .with_spell_effect(vec![Effect::deal_damage(amount, ChooseSpec::AnyTarget)])
            .build();
        cards[slot..slot + 2].fill(spell);
    }
    cards
}

fn deal(seed: u64, decks: &[Vec<CardDefinition>; 2]) -> (GameState, interaction::Lists) {
    deal_format(seed, decks, "normal")
}

fn deal_format(
    seed: u64,
    decks: &[Vec<CardDefinition>; 2],
    fmt: &str,
) -> (GameState, interaction::Lists) {
    let first = (seed & 1) as usize;
    let lists = interaction::Lists::new([&decks[first], &decks[first ^ 1]]);
    (deal_views(seed,[&decks[first], &decks[first ^ 1]],fmt), lists)
}

fn deal_views(seed:u64, decks:[&[CardDefinition];2],fmt:&str)->GameState {
    let (life, threshold) = match fmt {
        "commander" => (40, 21),
        "paupercommander" => (30, 16),
        _ => (20, 0),
    };
    let mut game = GameState::new(vec!["A".into(), "B".into()], life);
    if threshold > 0 {
        game.set_commander_damage_loss_enabled(true);
        game.set_commander_damage_loss_threshold(threshold);
    }
    let mut rng = Rng(seed);
    for seat in 0..2 {
        let deck = decks[seat];
        let player = PlayerId::from_index(seat as u8);
        let deck = if threshold > 0 {
            let (leader, library) = deck.split_last().expect("validated commander mainboard");
            let id = game.create_object_from_definition(leader, player, Zone::Command);
            game.set_as_commander(id, player);
            library
        } else {
            deck
        };
        let mut order: Vec<_> = (0..deck.len()).collect();
        for i in (1..order.len()).rev() {
            order.swap(i, (rng.next() % (i + 1) as u64) as usize);
        }
        for i in order {
            game.create_object_from_definition(&deck[i], player, Zone::Library);
        }
        game.draw_cards(player, 7);
    }
    game
}
