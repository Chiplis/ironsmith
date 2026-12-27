//! Cost quotes use the actual compiled reducer. The subject is deliberately
//! simple so the only change between each pair of quotes is the reducer.
use super::*;
use CardType::{Artifact, Creature, Enchantment, Instant, Sorcery};
use ManaSymbol::{Black, Blue, Generic, Green, Red, Snow, White};
use Subtype::{Angel, Aura, Beast, Demon, Dragon, Goblin, Hydra, Soldier};
use ironsmith::decision::{
    ActivationCostAbility, calculate_effective_activation_total_cost_for_ability,
    calculate_effective_mana_cost,
};
use ironsmith::{Effect, ManaCost, ManaSymbol, Subtype, TotalCost};

fn cost(generic: u8, fixed: &[ManaSymbol]) -> ManaCost {
    let mut symbols = vec![];
    if generic != 0 {
        symbols.push(Generic(generic));
    }
    symbols.extend_from_slice(fixed);
    ManaCost::from_symbols(symbols)
}

fn quote(g: &GameState, id: ObjectId) -> ManaCost {
    let spell = g.object(id).unwrap();
    calculate_effective_mana_cost(g, A, spell, spell.mana_cost.as_ref().unwrap())
}

// Zero generic tests the colored floor. A single generic tests clipping.
// A larger generic component proves that the full discount actually applies.
fn spell(id: usize, ty: CardType, subtype: Option<Subtype>, fixed: &[ManaSymbol], discount: u8) {
    let reducer = card(id);
    for generic in [0, 1, 2, 5] {
        let mut g = game();
        if id == 26359 {
            g.turn.active_player = B;
        } // Geyser Drake
        let base = cost(generic, fixed);
        let mut builder = CardDefinitionBuilder::new(CardId::new(), "Test spell")
            .card_types(vec![ty])
            .mana_cost(base.clone());
        if ty == Creature {
            builder = builder.power_toughness(PowerToughness::fixed(2, 4));
        }
        if let Some(sub) = subtype {
            builder = builder.subtypes(vec![sub]);
        }
        builder = match id {
            14569 => builder.flash(),
            74243 | 74447 => builder.flying(),
            _ => builder,
        };
        let subject = g.create_object_from_definition(&builder.build(), A, Zone::Hand);
        assert_eq!(quote(&g, subject), base, "without reduction");
        g.create_object_from_definition(&reducer, A, Zone::Battlefield);
        assert_eq!(
            quote(&g, subject),
            cost(generic.saturating_sub(discount), fixed),
            "r{id} printed cost {base:?}"
        );
    }
}

// Cunning Nightbonder and Watcher of the Spheres explicitly describe
// casting a second copy. Preserve its original hybrid or multicolor pips.
fn second_copy(id: usize) {
    let mut g = game();
    let reducer = card(id);
    let subject = g.create_object_from_definition(&reducer, A, Zone::Hand);
    let base = quote(&g, subject);
    assert_eq!(base.mana_value(), 2);
    assert_eq!(base.generic_mana_total(), 0);
    g.create_object_from_definition(&reducer, A, Zone::Battlefield);
    assert_eq!(quote(&g, subject), base);
}

fn activation(id: usize, discount: u8, fixed: &[ManaSymbol]) {
    let reducer = card(id);
    for generic in [0, 1, 2, 4] {
        let mut g = game();
        let base = cost(generic, fixed);
        let subject = CardDefinitionBuilder::new(CardId::new(), "Test creature")
            .card_types(vec![Creature])
            .power_toughness(PowerToughness::fixed(1, 1))
            .with_activated(TotalCost::mana(base.clone()), vec![Effect::gain_life(1)])
            .build();
        let source = g.create_object_from_definition(&subject, A, Zone::Battlefield);
        let price = |g: &GameState| {
            // Zirda excludes mana abilities. Use the actual selected ability's facts.
            let facts = ActivationCostAbility::at(g, A, source, 0).unwrap();
            calculate_effective_activation_total_cost_for_ability(
                g,
                A,
                source,
                &TotalCost::mana(base.clone()),
                &[],
                Some(&facts),
            )
            .mana_cost()
            .cloned()
            .unwrap_or_default()
        };
        assert_eq!(price(&g), base);
        g.create_object_from_definition(&reducer, A, Zone::Battlefield);
        // A minimum of one never raises an activation cost that started at zero.
        let floor = u8::from(generic != 0 && fixed.is_empty());
        let expected = cost(generic.saturating_sub(discount).max(floor), fixed);
        assert_eq!(price(&g), expected, "r{id} activation {base:?}");
    }
}

fn affinity(id: usize, ty: CardType, printed: u8, fixed: &[ManaSymbol]) {
    let mut g = game();
    let subject = g.create_object_from_definition(&card(id), A, Zone::Hand);
    let permanent = CardDefinitionBuilder::new(CardId::new(), "Affinity support")
        .card_types(vec![ty])
        .build();
    g.create_object_from_definition(&permanent, B, Zone::Battlefield);
    for count in 0..=printed + 1 {
        assert_eq!(
            quote(&g, subject),
            cost(printed.saturating_sub(count), fixed),
            "{count} controlled"
        );
        g.create_object_from_definition(&permanent, A, Zone::Battlefield);
    }
}

fn power_discount(id: usize, printed: u8, fixed: &[ManaSymbol], after_two_creatures: u8) {
    let mut g = game();
    let subject = g.create_object_from_definition(&card(id), A, Zone::Hand);
    assert_eq!(quote(&g, subject), cost(printed, fixed));
    creature(&mut g, "Small", 2, 2);
    creature(&mut g, "Medium", 4, 4);
    assert_eq!(quote(&g, subject), cost(after_two_creatures, fixed));
    creature(&mut g, "Large", 12, 12);
    assert_eq!(quote(&g, subject), cost(0, fixed));
}

// Arcane Melee
#[test]
fn r2987() {
    spell(2987, Sorcery, None, &[Red, Red], 2);
}

// Arcane Melee
#[test]
fn r2989() {
    spell(2989, Instant, None, &[Green], 2);
}

// Archmage of Runes
#[test]
fn r3208() {
    spell(3208, Instant, None, &[Blue], 1);
}

// Ballyrush Banneret
#[test]
fn r5029() {
    spell(5029, Creature, Some(Soldier), &[White], 1);
}

// Baral, Chief of Compliance
#[test]
fn r5191() {
    spell(5191, Sorcery, None, &[Blue], 1);
}

// Biomancer's Familiar
#[test]
fn r6370() {
    activation(6370, 2, &[Green, Blue]);
}

// Blinkmoth Infusion
#[test]
fn r6946() {
    affinity(6946, Artifact, 12, &[Blue, Blue]);
}

// Brine Giant
#[test]
fn r8643() {
    affinity(8643, Enchantment, 6, &[Blue]);
}

// Cunning Nightbonder
#[test]
fn r14569() {
    second_copy(14569);
    spell(14569, Creature, None, &[Blue, Black], 1);
}

// Doran, Besieged by Time
#[test]
fn r17940() {
    spell(17940, Creature, None, &[White, Green], 1);
}

// Dragonlord's Servant
#[test]
fn r18232() {
    spell(18232, Creature, Some(Dragon), &[Red, Red], 1);
}

// Emerald Medallion
#[test]
fn r20336() {
    spell(20336, Creature, None, &[Green], 1);
}

// Emry, Lurker of the Loch
#[test]
fn r20638() {
    affinity(20638, Artifact, 2, &[Blue]);
}

// Gargos, Vicious Watcher
#[test]
fn r25916() {
    spell(25916, Creature, Some(Hydra), &[Green, Green, Green], 4);
}

// Geyser Drake
#[test]
fn r26359() {
    spell(26359, Instant, None, &[Blue], 1);
}

// Goblin Electromancer
#[test]
fn r27615() {
    spell(27615, Instant, None, &[Red], 1);
}

// Goblin Warchief
#[test]
fn r27757() {
    spell(27757, Creature, Some(Goblin), &[Red], 1);
}

// Grand Arbiter Augustin IV
#[test]
fn r28265() {
    spell(28265, Sorcery, None, &[White, Blue], 2);
}

// Heartless Summoning
#[test]
fn r30278() {
    spell(30278, Creature, None, &[Black], 2);
}

// Heartstone
#[test]
fn r30295() {
    activation(30295, 1, &[Blue, Red]);
}

// Heartstone
#[test]
fn r30296() {
    activation(30296, 1, &[]);
    activation(30296, 1, &[Blue]);
}

// Heartstone
#[test]
fn r30298() {
    activation(30298, 1, &[Snow, Snow]);
}

// Herald of Slaanesh
#[test]
fn r30638() {
    spell(30638, Creature, Some(Demon), &[Black], 2);
}

// Herald of the Pantheon
#[test]
fn r30666() {
    spell(30666, Enchantment, None, &[Green], 1);
}

// Hero of Iroas
#[test]
fn r30739() {
    spell(30739, Enchantment, Some(Aura), &[White], 1);
}

// Honest Rutstein
#[test]
fn r31345() {
    spell(31345, Creature, None, &[Green], 1);
}

// Jace's Sanctum
#[test]
fn r34761() {
    spell(34761, Sorcery, None, &[Blue], 1);
}

// Mana Matrix
#[test]
fn r40614() {
    spell(40614, Enchantment, None, &[Blue], 2);
}

// Marauding Raptor
#[test]
fn r40790() {
    spell(40790, Creature, None, &[Red], 1);
}

// Mocking Sprite
#[test]
fn r43104() {
    spell(43104, Instant, None, &[Blue], 1);
}

// Sarkhan, Soul Aflame
#[test]
fn r56169() {
    spell(56169, Creature, Some(Dragon), &[Blue, Red], 1);
}

// Slinza, the Spiked Stampede
#[test]
fn r60096() {
    spell(60096, Creature, Some(Beast), &[Green], 2);
}

// Spectacle Mage
#[test]
fn r61269() {
    spell(61269, Instant, None, &[Red, Red, Red, Blue, Blue], 1);
}

// Starnheim Aspirant
#[test]
fn r62393() {
    spell(62393, Creature, Some(Angel), &[White], 2);
}

// Starnheim Courser
#[test]
fn r62395() {
    spell(62395, Artifact, None, &[Blue], 1);
}

// Stormcatch Mentor
#[test]
fn r63060() {
    spell(63060, Sorcery, None, &[Red], 1);
}

// The Darkness Crystal
#[test]
fn r66705() {
    spell(66705, Instant, None, &[Black], 1);
}

// The Earth Crystal
#[test]
fn r66777() {
    spell(66777, Creature, None, &[Green], 1);
}

// The Fire Crystal
#[test]
fn r66902() {
    spell(66902, Instant, None, &[Red], 1);
}

// The Great Henge
#[test]
fn r67016() {
    power_discount(67016, 7, &[Green, Green], 3);
}

// The Water Crystal
#[test]
fn r67632() {
    spell(67632, Sorcery, None, &[Blue], 1);
}

// The Wind Crystal
#[test]
fn r67656() {
    spell(67656, Enchantment, None, &[White], 1);
}

// Thunderclap Drake
#[test]
fn r68376() {
    spell(68376, Instant, None, &[Blue], 1);
}

// Training Grounds
#[test]
fn r69385() {
    activation(69385, 2, &[Red, Red]);
    activation(69385, 2, &[]);
}

// Training Grounds
#[test]
fn r69388() {
    activation(69388, 2, &[Green]);
    activation(69388, 2, &[]);
}

// Urza, Lord Protector
#[test]
fn r71851() {
    spell(71851, Artifact, None, &[White, Blue], 1);
}

// Volcanic Salvo
#[test]
fn r73711() {
    power_discount(73711, 10, &[Red, Red], 4);
}

// Warden of Evos Isle
#[test]
fn r74243() {
    spell(74243, Creature, None, &[Blue], 1);
}

// Watcher of the Spheres
#[test]
fn r74447() {
    second_copy(74447);
    spell(74447, Creature, None, &[White, Blue], 1);
}

// Zirda, the Dawnwaker
#[test]
fn r76855() {
    activation(76855, 2, &[Red]);
    activation(76855, 2, &[]);
}
