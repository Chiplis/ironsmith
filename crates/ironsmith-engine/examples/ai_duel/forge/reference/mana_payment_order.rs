// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::{
    ManaSymbol as M,
    costs::PaymentReason,
    decisions::context::{SelectOptionsContext, SelectableOption},
    mana_payment::{
        ManaPaymentRequest, ManaPaymentResponse, execute_mana_payment_plan, plan_first_mana_payment,
    },
};

const SOURCES: &[(char, &str, &str)] = &[
    ('F', "Forest", "Type: Basic Land — Forest"),
    ('S', "Swamp", "Type: Basic Land — Swamp"),
    ('I', "Island", "Type: Basic Land — Island"),
    ('M', "Mountain", "Type: Basic Land — Mountain"),
    (
        'W',
        "Adarkar Wastes",
        "Type: Land\n{T}: Add {C}.\n{T}: Add {W} or {U}. Adarkar Wastes deals 1 damage to you.",
    ),
    (
        'E',
        "Llanowar Elves",
        "Mana cost: {G}\nType: Creature — Elf Druid\nPower/Toughness: 1/1\n{T}: Add {G}.",
    ),
    (
        'P',
        "Rogue's Passage",
        "Type: Land\n{T}: Add {C}.\n{4}, {T}: Target creature can't be blocked this turn.",
    ),
    ('Z', "Snow-Covered Swamp", "Type: Basic Snow Land — Swamp"),
    ('Y', "Snow-Covered Forest", "Type: Basic Snow Land — Forest"),
    (
        'T',
        "Treasure",
        "Type: Artifact — Treasure\n{T}, Sacrifice this artifact: Add one mana of any color.",
    ),
    ('G', "Forest", "Type: Basic Land — Forest"),
    (
        'B',
        "Barren Moor",
        "Type: Land\nBarren Moor enters tapped.\n{T}: Add {B}.\nCycling {B} ({B}, Discard this card: Draw a card.)",
    ),
    (
        'V',
        "Treetop Village",
        "Type: Land\nTreetop Village enters tapped.\n{T}: Add {G}.\n{1}{G}: Treetop Village becomes a 3/3 green Ape creature with trample until end of turn. It's still a land.",
    ),
    (
        'C',
        "Mana Confluence",
        "Type: Land\n{T}, Pay 1 life: Add one mana of any color.",
    ),
    (
        'H',
        "Horizon Canopy",
        "Type: Land\n{T}, Pay 1 life: Add {G} or {W}.\n{1}, {T}, Sacrifice Horizon Canopy: Draw a card.",
    ),
    (
        'R',
        "Sylvan Caryatid",
        "Mana cost: {1}{G}\nType: Creature — Plant\nPower/Toughness: 0/3\nDefender, hexproof\n{T}: Add one mana of any color.",
    ),
    (
        'K',
        "Faerie Conclave",
        "Type: Land\nFaerie Conclave enters tapped.\n{T}: Add {U}.\n{1}{U}: Faerie Conclave becomes a 2/1 blue Faerie creature with flying until end of turn. It's still a land.",
    ),
];

// ManaOrderReference.host in order.
const SPELLS: &[(&str, &str)] = &[
    (
        "Probe1G",
        "Mana cost: {1}{G}\nType: Creature — Probe\nPower/Toughness: 2/2",
    ),
    ("Probe2", "Mana cost: {2}\nType: Artifact"),
    (
        "Probe1U",
        "Mana cost: {1}{U}\nType: Creature — Probe\nPower/Toughness: 2/2",
    ),
    (
        "ProbeW",
        "Mana cost: {W}\nType: Creature — Probe\nPower/Toughness: 2/2",
    ),
    (
        "Garenbrig Paladin",
        "Mana cost: {4}{G}\nType: Creature — Giant Knight\nPower/Toughness: 4/4\nAdamant — If at least three green mana was spent to cast this spell, Garenbrig Paladin enters with a +1/+1 counter on it.\nGarenbrig Paladin can't be blocked by creatures with power 2 or less.",
    ),
    (
        "Tin Street Hooligan",
        "Mana cost: {1}{R}\nType: Creature — Goblin Rogue\nPower/Toughness: 2/1\nWhen Tin Street Hooligan enters, if {G} was spent to cast it, destroy target artifact.",
    ),
    (
        "Blood on the Snow",
        "Mana cost: {4}{B}{B}\nType: Snow Sorcery\nChoose one —\n• Destroy all creatures.\n• Destroy all planeswalkers.\nThen return a creature or planeswalker card with mana value X or less from your graveyard to the battlefield, where X is the amount of {S} spent to cast this spell. ({S} is mana from a snow source.)",
    ),
    (
        "Pirate's Landing",
        "Mana cost: {R}\nType: Sorcery\nDraw a card. If mana from a Treasure was spent to cast this spell, seek a Pirate card instead.",
    ),
    (
        "Jaded Sell-Sword",
        "Mana cost: {3}{R}\nType: Creature — Dragon Mercenary\nPower/Toughness: 4/3\nWhen this creature enters, if mana from a Treasure was spent to cast it, it gains first strike and haste until end of turn.",
    ),
    (
        "Dismember",
        "Mana cost: {1}{B/P}{B/P}\nType: Instant\nTarget creature gets -5/-5 until end of turn.",
    ),
    (
        "Gitaxian Probe",
        "Mana cost: {U/P}\nType: Sorcery\nLook at target player's hand.\nDraw a card.",
    ),
    (
        "Shatter",
        "Mana cost: {1}{R}\nType: Instant\nDestroy target artifact.",
    ),
    (
        "Genju of the Cedars",
        "Mana cost: {G}\nType: Enchantment — Aura\nEnchant Forest\n{2}: Enchanted Forest becomes a 4/4 green Spirit creature until end of turn. It's still a land.\nWhen enchanted Forest is put into a graveyard, you may return Genju of the Cedars from your graveyard to your hand.",
    ),
];

struct Defs {
    sources: Vec<(char, ironsmith::cards::CardDefinition)>,
    spells: Vec<ironsmith::cards::CardDefinition>,
    hand_u: ironsmith::cards::CardDefinition,
    hand_g: ironsmith::cards::CardDefinition,
}

impl Defs {
    fn new() -> Self {
        Self {
            sources: SOURCES
                .iter()
                .map(|(k, name, text)| (*k, compile(name, text)))
                .collect(),
            spells: SPELLS.iter().map(|(n, t)| compile(n, t)).collect(),
            hand_u: compile(
                "HandU",
                "Mana cost: {U}{U}\nType: Creature — Probe\nPower/Toughness: 2/2",
            ),
            hand_g: compile(
                "HandG",
                "Mana cost: {G}{G}\nType: Creature — Probe\nPower/Toughness: 2/2",
            ),
        }
    }
    fn lay(&self, g: &mut GameState, p: PlayerId, board: &str) -> Vec<ObjectId> {
        board
            .chars()
            .filter(|&k| k != '-')
            .map(|k| {
                let d = &self.sources.iter().find(|s| s.0 == k).unwrap().1;
                let id = g.create_object_from_definition(d, p, Zone::Battlefield);
                g.remove_summoning_sickness(id);
                id
            })
            .collect()
    }
}

// The Rust counterpart of ManaOrderReference.pay.
fn pay(
    g: &mut GameState,
    p: PlayerId,
    request: ManaPaymentRequest,
    test: &ManaPaymentRequest,
    targets: &[ObjectId],
    board: &[ObjectId],
) -> String {
    let can = mana_order::selection(g, test, targets, 0, true).is_some_and(|s| s.paid);
    if !can {
        return "0".into();
    }
    let mut memory = Memory::new(0);
    memory.chosen_targets = Some((request.source, targets.to_vec()));
    let mut request = request;
    let mut answer = None;
    for _ in 0..8 {
        let Ok(plan) = plan_first_mana_payment(g, &request) else {
            break;
        };
        let ctx = ManaPaymentContext::new(p, request.source, "", request.clone(), plan.clone());
        match reserve(g, &ctx, &memory) {
            Some(ManaPaymentResponse::Replan { preferences }) => request.preferences = preferences,
            Some(ManaPaymentResponse::Cancel) => break,
            _ => {
                answer = Some(plan);
                break;
            }
        }
    }
    let Some(plan) = answer else {
        return "1 0".into();
    };
    let mut dm = ironsmith::decision::SelectFirstDecisionMaker;
    if execute_mana_payment_plan(g, &request, &plan, &mut dm).is_err() {
        return "1 0".into();
    }
    let states: String = board
        .iter()
        .map(|&id| {
            if !g.battlefield.contains(&id) {
                's'
            } else if g.is_tapped(id) {
                't'
            } else {
                'u'
            }
        })
        .collect();
    format!(
        "1 1 {} {}",
        if states.is_empty() { "-" } else { &states },
        g.players[p.index()].life
    )
}

fn cast_request(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    cost: ironsmith::ManaCost,
) -> ManaPaymentRequest {
    ManaPaymentRequest::new(p, id, PaymentReason::CastSpell, cost)
        .with_spend_policy(g.mana_spend_policy_for_cast(p, Some(id)))
}

fn label(sym: M) -> String {
    match sym {
        M::White => "{W} (White mana)".into(),
        M::Blue => "{U} (Blue mana)".into(),
        M::Black => "{B} (Black mana)".into(),
        M::Red => "{R} (Red mana)".into(),
        M::Green => "{G} (Green mana)".into(),
        M::Life(n) => format!("{n} life (Phyrexian)"),
        other => format!("{other:?}"),
    }
}

// Announce each Phyrexian pip through the HybridChoice prompt, as the
// engine does before the payment.
fn announce(g: &GameState, p: PlayerId, id: ObjectId, memory: &mut Memory) -> ironsmith::ManaCost {
    let o = g.object(id).unwrap();
    let cost = o.mana_cost.as_deref().unwrap().clone();
    let mut pips = cost.pips().to_vec();
    for (i, pip) in cost.pips().iter().enumerate() {
        if pip.len() < 2 {
            continue;
        }
        let options = pip
            .iter()
            .enumerate()
            .map(|(k, &s)| SelectableOption::new(k, label(s)))
            .collect();
        let c = SelectOptionsContext::new(
            p,
            Some(id),
            format!("Choose how to pay pip {} of {}", i + 1, o.name),
            options,
            1,
            1,
        );
        let choice = choices::options(g, &c, memory).expect("a hybrid choice")[0];
        pips[i] = vec![pip[choice]];
    }
    ironsmith::ManaCost::from_pips(pips)
}

#[test]
fn java_mana_payment_order() {
    let defs = Defs::new();
    let tyrant = compile(
        "Probe1G",
        "Mana cost: {1}{G}\nType: Creature — Probe\nPower/Toughness: 2/2\nThis spell can't be countered.",
    );
    let nether = compile(
        "Nether Void",
        "Mana cost: {3}{B}\nType: World Enchantment\nWhenever a player casts a spell, counter it unless that player pays {3}.",
    );
    let tithe = compile(
        "Spelltithe Enforcer",
        "Mana cost: {3}{W}{W}\nType: Creature — Elephant Wizard\nPower/Toughness: 3/3\nWhenever an opponent casts a spell, that player sacrifices a permanent unless they pay {1}.",
    );
    let rhystic = compile(
        "Rhystic Study",
        "Mana cost: {2}{U}\nType: Enchantment\nWhenever an opponent casts a spell, you may draw a card unless that player pays {1}.",
    );
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("mana_payment_order.txt").lines() {
        cases += 1;
        let f: Vec<&str> = line.split_whitespace().collect();
        let (mut g, p, q, _) = setup_profile(java_profile(f[1]));
        g.turn.turn_number = 5;
        let (got, expected) = match f[0] {
            "A" | "B" | "C" => {
                let spell: usize = f[3].parse().unwrap();
                let board = defs.lay(&mut g, p, f[4]);
                if f[0] == "C" && f[5] == "2" {
                    g.turn.phase = Phase::NextMain;
                }
                let rest = if f[0] != "B" {
                    let held = if f[0] == "C" { f[6] } else { f[5] };
                    for k in held.chars() {
                        match k {
                            'U' => g.create_object_from_definition(&defs.hand_u, p, Zone::Hand),
                            'G' => g.create_object_from_definition(&defs.hand_g, p, Zone::Hand),
                            _ => continue,
                        };
                    }
                    if f[0] == "C" { 7 } else { 6 }
                } else {
                    5
                };
                let id = g.create_object_from_definition(&defs.spells[spell], p, Zone::Hand);
                let cost = g.object(id).unwrap().mana_cost.as_deref().unwrap().clone();
                let req = cast_request(&g, p, id, cost);
                (
                    pay(&mut g, p, req.clone(), &req, &[], &board),
                    f[rest..].join(" "),
                )
            }
            "P" => {
                let spell: usize = f[3].parse().unwrap();
                let board = defs.lay(&mut g, p, f[4]);
                g.players[p.index()].life = f[5].parse().unwrap();
                let id = g.create_object_from_definition(&defs.spells[spell], p, Zone::Hand);
                let printed = g.object(id).unwrap().mana_cost.as_deref().unwrap().clone();
                let original = cast_request(&g, p, id, printed);
                let mut memory = Memory::new(0);
                let declined = mana_order::declines(&g, &original, &[]);
                let cost = announce(&g, p, id, &mut memory);
                let req = cast_request(&g, p, id, cost);
                let got = pay(&mut g, p, req, &original, &[], &board);
                if declined != (got == "0") {
                    errors.push(format!("{line}: declined {declined}"));
                }
                (got, f[6..].join(" "))
            }
            "T" | "H" => {
                let board = defs.lay(&mut g, p, f[3]);
                let spell = if f[0] == "T" { 11 } else { 12 };
                let id = g.create_object_from_definition(&defs.spells[spell], p, Zone::Hand);
                let target = if f[0] == "T" {
                    board[f[3].find('T').unwrap()]
                } else {
                    board[0]
                };
                let cost = g.object(id).unwrap().mana_cost.as_deref().unwrap().clone();
                let req = cast_request(&g, p, id, cost);
                (
                    pay(&mut g, p, req.clone(), &req, &[target], &board),
                    f[4..].join(" "),
                )
            }
            "G" => {
                let board = defs.lay(&mut g, p, f[3]);
                let genju = g.create_object_from_definition(&defs.spells[12], p, Zone::Battlefield);
                let host = board[f[3].find('G').unwrap()];
                assert!(g.attach_object_to_target(
                    genju,
                    ironsmith::object::AttachmentTarget::Object(host)
                ));
                let req =
                    ManaPaymentRequest::new(p, genju, PaymentReason::ActivateAbility, mana(2));
                let got = pay(&mut g, p, req.clone(), &req, &[], &board);
                (got, f[4..].join(" "))
            }
            "X" => {
                let [taxers, uncounterable, lands]: [usize; 3] =
                    std::array::from_fn(|i| f[3 + i].parse().unwrap());
                defs.lay(&mut g, p, &"FFFFFF"[..lands]);
                let spell = if uncounterable == 1 {
                    &tyrant
                } else {
                    &defs.spells[0]
                };
                let id = g.create_object_from_definition(spell, p, Zone::Hand);
                match taxers {
                    1 => vec![(&nether, p)],
                    2 => vec![(&nether, q)],
                    3 => vec![(&tithe, q)],
                    4 => vec![(&tithe, p)],
                    5 => vec![(&nether, q), (&tithe, q)],
                    6 => vec![(&rhystic, q)],
                    _ => vec![],
                }
                .into_iter()
                .for_each(|(d, who)| {
                    g.create_object_from_definition(d, who, Zone::Battlefield);
                });
                let cost = g.object(id).unwrap().mana_cost.as_deref().unwrap().clone();
                let req = cast_request(&g, p, id, cost);
                let extra = mana_order::extra_mana(&g, p, id);
                let can = mana_order::selection(&g, &req, &[], extra, true).is_some_and(|s| s.paid);
                if extra > 0 && mana_order::declines(&g, &req, &[]) == can {
                    errors.push(format!("{line}: declines {}", !can));
                }
                (usize::from(can).to_string(), f[6].to_string())
            }
            other => panic!("unknown row {other}"),
        };
        if got != expected {
            errors.push(format!("{line} got {got}"));
        }
    }
    assert_eq!(cases, 22768);
    assert!(
        errors.is_empty(),
        "{} differences {:#?}",
        errors.len(),
        &errors[..errors.len().min(40)]
    );
}
