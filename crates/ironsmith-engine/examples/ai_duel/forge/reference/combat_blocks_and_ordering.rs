// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::{AttackerInfo, CombatState, cards::CardDefinition};
use std::collections::HashMap;

const TRIGGERS: [&str; 10] = [
    "At the beginning of your upkeep, draw a card, then discard a card.",
    "At the beginning of your upkeep, discard a card.",
    "At the beginning of your upkeep, you may discard a card. If you do, draw a card.",
    "Evolve",
    "At the beginning of your upkeep, put a +1/+1 counter on this creature.",
    "At the beginning of your upkeep, put a +1/+1 counter on each creature you control.",
    "At the beginning of your upkeep, create a 1/1 white Soldier creature token.",
    "At the beginning of your upkeep, this creature gets +1/+1 until end of turn.",
    "At the beginning of your upkeep, creatures you control get +1/+1 until end of turn.",
    "At the beginning of your upkeep, you gain 1 life.",
];

struct Cards(HashMap<String, CardDefinition>);

impl Cards {
    fn get(&mut self, name: &str, text: String) -> &CardDefinition {
        self.0
            .entry(text.clone())
            .or_insert_with(|| compile(name, &text))
    }
    fn unit(&mut self, power: i32, toughness: i32, keywords: &[&str]) -> CardDefinition {
        let mut text =
            format!("Mana cost: {{3}}\nType: Creature\nPower/Toughness: {power}/{toughness}");
        for k in keywords.iter().filter(|k| !k.is_empty()) {
            text.push('\n');
            text.push_str(k);
        }
        self.get("Unit", text).clone()
    }
}

fn place(g: &mut GameState, def: &CardDefinition, who: PlayerId) -> ObjectId {
    let id = g.create_object_from_definition(def, who, Zone::Battlefield);
    g.remove_summoning_sickness(id);
    id
}

fn profile_of(name: &str) -> Profile {
    java_profile(name)
}

#[allow(clippy::too_many_arguments)]
fn declare(
    profile: Profile,
    seed: u64,
    life: i32,
    attackers: &[CardDefinition],
    blockers: &[CardDefinition],
    mine: &[CardDefinition],
    theirs: &[CardDefinition],
    lure: bool,
) -> Vec<i32> {
    let (mut g, p, q, _) = setup_profile(profile);
    g.turn.turn_number = 8;
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareBlockers);
    g.players[q.index()].life = life;
    let a: Vec<_> = attackers.iter().map(|d| place(&mut g, d, p)).collect();
    for d in mine {
        place(&mut g, d, p);
    }
    let b: Vec<_> = blockers.iter().map(|d| place(&mut g, d, q)).collect();
    for d in theirs {
        place(&mut g, d, q);
    }
    if lure {
        // "All creatures able to block it do so" as a resolved requirement.
        for &blocker in &b {
            g.effect_store
                .cant_effects
                .must_block_specific_attackers
                .entry(blocker)
                .or_default()
                .extend(a.iter().copied());
        }
    }
    let mut combat = CombatState::default();
    for &creature in &a {
        combat.attackers.push(AttackerInfo {
            creature,
            target: AttackTarget::Player(q),
        });
    }
    g.combat = Some(combat.clone());
    let DecisionContext::Blockers(c) = ironsmith::get_declare_blockers_decision(&g, &combat, q)
    else {
        panic!("blockers context");
    };
    let mut ai = Agent::new([Seat::Forge(profile); 2], seed, false);
    let declared = ai.decide_blockers(&g, &c);
    a.iter()
        .map(|&attacker| {
            declared
                .iter()
                .filter(|d| d.blocking == attacker)
                .map(|d| 1 << b.iter().position(|&id| id == d.blocker).unwrap())
                .sum()
        })
        .collect()
}

#[test]
fn java_block_passes_damage_order_and_trigger_order() {
    let mut cards = Cards(HashMap::new());
    let forest = crate::finishers::tests::land("Forest", ironsmith::Subtype::Forest);
    let pool = [
        (2, 2, ""),
        (3, 3, ""),
        (1, 1, ""),
        (1, 1, "Flying"),
        (0, 4, ""),
        (2, 2, "Indestructible"),
    ];
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("combat_blocks_and_ordering.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<i32>().unwrap();
        let tail = |i: usize| {
            f[i..]
                .iter()
                .map(|x| x.parse::<i32>().unwrap())
                .collect::<Vec<_>>()
        };
        cases += 1;
        match f[0] {
            "blockers" | "attackers" => {
                let attacking = f[0] == "blockers";
                let (kw, power, picks) = if attacking {
                    (n(1), n(2), [n(3), n(4), n(5)])
                } else {
                    (0, n(1), [n(2), n(3), n(4)])
                };
                let (mut g, p, q, _) = setup();
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::CombatDamage);
                let dealer = cards.unit(power, power, &[if kw == 1 { "Deathtouch" } else { "" }]);
                let group: Vec<_> = picks
                    .iter()
                    .map(|&i| {
                        let (pw, t, k) = pool[i as usize];
                        cards.unit(pw, t, &[k])
                    })
                    .collect();
                let (dealer_side, group_side) = if attacking { (p, q) } else { (q, p) };
                let source = place(&mut g, &dealer, dealer_side);
                let ids: Vec<_> = group.iter().map(|d| place(&mut g, d, group_side)).collect();
                let mut combat = CombatState::default();
                if attacking {
                    combat.attackers.push(AttackerInfo {
                        creature: source,
                        target: AttackTarget::Player(q),
                    });
                    combat.blockers.insert(source, ids.clone());
                } else {
                    for &id in &ids {
                        combat.attackers.push(AttackerInfo {
                            creature: id,
                            target: AttackTarget::Player(q),
                        });
                        combat.blockers.insert(id, vec![source]);
                    }
                }
                g.combat = Some(combat);
                let ctx = OrderContext::new(
                    dealer_side,
                    Some(source),
                    "Order for damage assignment",
                    ids.iter().map(|&id| (id, String::new())).collect(),
                );
                let order = order(&g, &ctx, &Memory::new(0));
                let got: Vec<i32> = order
                    .iter()
                    .map(|id| ids.iter().position(|x| x == id).unwrap() as i32)
                    .collect();
                let want = tail(if attacking { 6 } else { 5 });
                if got != want {
                    errors.push(format!("{line} => {got:?}"));
                }
                continue;
            }
            "triggers" => {
                let (set, hand) = (n(1), n(2));
                let (mut g, p, _, _) = setup();
                g.turn.phase = Phase::Beginning;
                g.turn.step = Some(Step::Upkeep);
                match hand {
                    1 => {
                        let d = cards.unit(2, 2, &[]);
                        g.create_object_from_definition(&d, p, Zone::Hand);
                    }
                    2 => {
                        let d = cards
                            .get(
                                "Keep",
                                "Mana cost: {2}\nType: Sorcery\nDraw a card.\nFlashback {2}".into(),
                            )
                            .clone();
                        g.create_object_from_definition(&d, p, Zone::Hand);
                    }
                    _ => (),
                }
                let mut kinds: Vec<i32> = (0..10).filter(|i| set >> i & 1 == 1).collect();
                if n(3) == 1 {
                    kinds.reverse();
                }
                let mut items = vec![];
                let mut sources = vec![];
                for (i, &kind) in kinds.iter().enumerate() {
                    let text = format!(
                        "Mana cost: {{2}}\nType: Creature\nPower/Toughness: 2/2\n{}",
                        TRIGGERS[kind as usize]
                    );
                    let d = cards.get(&format!("Kind{kind}"), text).clone();
                    let id = place(&mut g, &d, p);
                    items.push((
                        ObjectId::from_raw(1 << 40 | i as u64),
                        format!("Kind{kind}"),
                    ));
                    sources.push(Some(id));
                }
                let ctx = OrderContext::new(
                    p,
                    None,
                    "Order triggered abilities. The leftmost item becomes the top of your stack.",
                    items.clone(),
                )
                .with_item_sources(sources);
                let order = order(&g, &ctx, &Memory::new(0));
                // Java lists the order of pushes; the engine wants the top first.
                let mut got: Vec<i32> = order
                    .iter()
                    .map(|id| kinds[items.iter().position(|x| x.0 == *id).unwrap()])
                    .collect();
                got.reverse();
                if got != tail(4) {
                    errors.push(format!("{line} => {got:?}"));
                }
                continue;
            }
            _ => (),
        }
        let profile = profile_of(f[0]);
        let seed = n(2) as u64;
        let got = match f[1] {
            "menace" => declare(
                profile,
                seed,
                n(3),
                &[cards.unit(n(4), 3, &["Menace"])],
                &[cards.unit(1, n(5), &[]), cards.unit(1, n(6), &[])],
                &[],
                &[],
                false,
            ),
            "chump" => {
                let attacker = cards.unit(
                    n(4),
                    n(4),
                    &["Menace", if n(5) == 1 { "Trample" } else { "" }],
                );
                let group: Vec<_> = (0..n(6)).map(|_| cards.unit(1, 1, &[])).collect();
                declare(profile, seed, n(3), &[attacker], &group, &[], &[], false)
            }
            "cadence" => {
                let (tax, m, big) = (n(3), n(4), n(5));
                let cadence = cards
                    .get(
                        "Cadence",
                        format!(
                            "Mana cost: {{2}}\nType: Enchantment\nCreatures can't block unless their controller pays {{{tax}}} for each blocking creature they control."
                        ),
                    )
                    .clone();
                let lands = vec![forest.clone(); m as usize];
                let two = cards.unit(2, 2, &[]);
                declare(
                    profile,
                    seed,
                    20,
                    &[two.clone(), two],
                    &[cards.unit(3, 3, &[]), cards.unit(big, big, &[])],
                    &[cadence],
                    &lands,
                    false,
                )
            }
            "lure" => {
                let a = n(3);
                let set = n(4);
                let sizes = [1, 2, 4];
                let group: Vec<_> = (0..3)
                    .filter(|i| set >> i & 1 == 1)
                    .map(|i| cards.unit(sizes[i], sizes[i], &[]))
                    .collect();
                declare(
                    profile,
                    seed,
                    20,
                    &[cards.unit(a, a, &[])],
                    &group,
                    &[],
                    &[],
                    true,
                )
            }
            _ => panic!("{line}"),
        };
        let want = tail(if f[1] == "lure" {
            5
        } else if f[1] == "cadence" {
            6
        } else {
            7
        });
        if got != want {
            errors.push(format!("{line} => {got:?}"));
        }
    }
    let mut kinds = HashMap::<String, usize>::new();
    for e in &errors {
        let words: Vec<_> = e.split_whitespace().collect();
        let key = if words[0] == "triggers" {
            &words[..1]
        } else {
            &words[..2]
        };
        *kinds.entry(key.join(" ")).or_default() += 1;
    }
    let only = std::env::var("BLOCK_ORDER_ONLY").unwrap_or_default();
    for e in errors.iter().filter(|e| e.contains(only.as_str())).take(60) {
        eprintln!("{e}");
    }
    assert_eq!(cases, 7090);
    assert!(errors.is_empty(), "{} mismatches {kinds:?}", errors.len());
}
