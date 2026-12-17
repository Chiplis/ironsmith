// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::object::CounterType as C;
use ironsmith::{effects::ResolvedTarget, events::EventCause};

// The fixture's cards are named after nothing Forge recognizes, so every
// exception is read from the compiled text.
const DEPTHS: &str = "Type: Legendary Snow Land\nThis land enters with ten ice counters on it.\n{3}: Remove an ice counter from this land.\nWhen this land has no ice counters on it, sacrifice it. If you do, create Marit Lage, a legendary 20/20 black Avatar creature token with flying and indestructible.";
const STAGE: &str = "Type: Land\n{T}: Add {C}.\n{2}, {T}: This land becomes a copy of target land, except it has this ability.";

fn rows(kind: &str) -> impl Iterator<Item = Vec<&'static str>> + '_ {
    include_str!("name_and_cost_exceptions.txt")
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>())
        .filter(move |f| f[0] == kind)
}

fn agent(profile: &str, seed: u64) -> Agent<'static> {
    Agent::new([Seat::Forge(java_profile(profile)); 2], seed, false)
}

// Resolve the Stage's copy ability against the original depths, then move
// the original away, as the Java fixture copies a card that is not in play.
fn copy_depths(g: &mut GameState, p: PlayerId, stage: ObjectId, original: ObjectId) {
    let ability = g.current_ability(stage, 1).unwrap();
    let AbilityKind::Activated(act) = &ability.kind else {
        unreachable!()
    };
    for e in act.effects.segments.iter().flat_map(|s| &s.default_effects) {
        let mut ctx = ironsmith::effects::EffectContext::new_default(stage, p)
            .with_targets(vec![ResolvedTarget::Object(original)]);
        ironsmith::effects::execute_effect(g, e, &mut ctx).unwrap();
    }
    g.move_object(original, Zone::Graveyard, EventCause::effect());
}

#[test]
fn java_depths_targets() {
    let hexmage = compile(
        "Hexmage",
        "Mana cost: {1}\nType: Artifact\n{1}: Remove all counters from target permanent.",
    );
    let depths = compile("Abyss", DEPTHS);
    let stage = compile("Stage", STAGE);
    let iceland = compile("Iceland", "Type: Snow Land");
    let token = compile(
        "Marit Lage",
        "Type: Legendary Creature — Avatar\nPower/Toughness: 20/20\nFlying\nIndestructible",
    );
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let types = super::control_tests::cards();
    let walker = &types[super::control_tests::card_index(b'W')];
    let mut errors = vec![];
    let mut cases = 0;
    for f in rows("D") {
        let n = |i: usize| f[i].parse::<u32>().unwrap();
        let (kind, ice, marit, opposing, phase) = (n(3), n(4), n(5), n(6), n(7));
        let (mut g, p, q, _) = setup();
        g.turn.turn_number = 5;
        if phase == 0 {
            g.turn.active_player = p;
            (g.turn.phase, g.turn.step) = (Phase::NextMain, None);
        } else {
            g.turn.active_player = q;
            (g.turn.phase, g.turn.step) = (Phase::Ending, Some(Step::End));
        }
        let source = g.create_object_from_definition(&hexmage, p, Zone::Battlefield);
        let mut mine = vec![
            source,
            g.create_object_from_definition(&forest, p, Zone::Battlefield),
        ];
        let mut theirs = vec![];
        let target = match kind {
            1 | 3 => Some(g.create_object_from_definition(
                &depths,
                if kind == 1 { p } else { q },
                Zone::Battlefield,
            )),
            2 => {
                let original = g.create_object_from_definition(&depths, p, Zone::Battlefield);
                let id = g.create_object_from_definition(&stage, p, Zone::Battlefield);
                copy_depths(&mut g, p, id, original);
                Some(id)
            }
            4 => Some(g.create_object_from_definition(&iceland, p, Zone::Battlefield)),
            _ => None,
        };
        if let Some(id) = target {
            let current = g.counter_count(id, C::Ice);
            if current > 0 {
                g.remove_counters(id, C::Ice, current, None, None);
            }
            g.add_counters(id, C::Ice, ice);
            if kind == 3 { &mut theirs } else { &mut mine }.push(id);
        }
        if marit == 1 {
            mine.push(g.create_object_from_definition(&token, p, Zone::Battlefield));
        }
        if opposing == 1 {
            let id = g.create_object_from_definition(walker, q, Zone::Battlefield);
            set_loyalty(&mut g, id, 5);
            theirs.push(id);
        }
        let all: Vec<_> = mine.into_iter().chain(theirs).collect();
        let act = LegalAction::ActivateAbility {
            source,
            ability_index: 0,
        };
        let mut ai = agent(f[1], f[2].parse().unwrap());
        let ctx =
            PriorityContext::new(&g, p, vec![act.clone(), LegalAction::PassPriority]).unwrap();
        let got = if ai.decide_priority(&g, &ctx) == act {
            let menu = TargetsContext::new(
                p,
                source,
                "",
                vec![TargetRequirementContext::single(
                    "",
                    all.iter().map(|&id| Target::Object(id)).collect(),
                )],
            );
            match ai.decide_targets(&g, &menu).as_slice() {
                [Target::Object(id)] => all.iter().position(|x| x == id).unwrap().to_string(),
                other => format!("{other:?}"),
            }
        } else {
            "x".into()
        };
        if got != f[8] {
            errors.push(format!("{} got {got}", f.join(" ")));
        }
        cases += 1;
    }
    assert_eq!(cases, 2560);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(20)]
    );
}

// CurveReference.card: Forest for 0, otherwise a vanilla n/n with
// generic mana value n, hasty for 3.
fn curve_cards() -> Vec<ironsmith::cards::CardDefinition> {
    let mut defs = vec![land("Forest", ironsmith::Subtype::Forest)];
    for n in 1..=5 {
        let b = creature(&format!("Threat{n}"), (n, n)).mana_cost(mana(n as u32));
        defs.push(if n == 3 { b.haste() } else { b }.build());
    }
    defs
}

#[test]
fn java_discard_ward() {
    let smasher = compile(
        "Smasher",
        "Mana cost: {4}{C}\nType: Creature — Eldrazi\nPower/Toughness: 5/5\nTrample, haste\nWhenever this creature becomes the target of a spell an opponent controls, counter that spell unless its controller discards a card.",
    );
    let curve = curve_cards();
    let mut errors = vec![];
    let mut cases = 0;
    for f in rows("S") {
        let (mut g, p, q, _) = setup();
        g.turn.turn_number = 5;
        let host = f[3] == "1";
        let source = g.create_object_from_definition(
            if host { &curve[5] } else { &smasher },
            q,
            Zone::Battlefield,
        );
        for _ in 0..f[5].parse::<u32>().unwrap() {
            g.create_object_from_definition(&curve[0], p, Zone::Battlefield);
        }
        let hand: Vec<_> = f[4]
            .bytes()
            .map(|k| {
                let def = if k == b'L' {
                    &curve[0]
                } else {
                    &curve[(k - b'0') as usize]
                };
                g.create_object_from_definition(def, p, Zone::Hand)
            })
            .collect();
        let m = Memory::new(7);
        let parts = [costs::Part::Discard(1, None)];
        let pay = costs::will_pay_unless(&g, p, source, false, false, &parts, &m);
        let chosen = if hand.len() == 1 {
            "0".to_string()
        } else {
            let menu = SelectObjectsContext::new(
                p,
                Some(source),
                "Choose a card to discard",
                hand.iter()
                    .map(|&id| SelectableObject::new(id, g.object(id).unwrap().name.as_str()))
                    .collect(),
                1,
                Some(1),
            );
            match tribute::discards(&g, &menu)
                .or_else(|| discard::choose(&g, &menu))
                .as_deref()
            {
                Some([id]) => hand.iter().position(|x| x == id).unwrap().to_string(),
                _ => "-".into(),
            }
        };
        let got = format!("{} {chosen}", u8::from(pay));
        if got != format!("{} {}", f[6], f[7]) {
            errors.push(format!("{} got {got}", f.join(" ")));
        }
        cases += 1;
    }
    assert_eq!(cases, 1056);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(20)]
    );
}

// ManaOrderReference.pay, with the executed plan's mana abilities.
fn pay(
    g: &mut GameState,
    p: PlayerId,
    id: ObjectId,
    board: &[ObjectId],
) -> (String, Vec<(ObjectId, usize)>) {
    use ironsmith::{
        costs::PaymentReason,
        mana_payment::{
            ManaPaymentRequest, ManaPaymentResponse, execute_mana_payment_plan,
            plan_first_mana_payment,
        },
    };
    let cost = g.object(id).unwrap().mana_cost.as_deref().unwrap().clone();
    let mut request = ManaPaymentRequest::new(p, id, PaymentReason::CastSpell, cost)
        .with_spend_policy(g.mana_spend_policy_for_cast(p, Some(id)));
    if !mana_order::selection(g, &request, &[], 0, true).is_some_and(|s| s.paid) {
        return ("0".into(), vec![]);
    }
    let memory = Memory::new(0);
    let mut answer = None;
    for _ in 0..8 {
        let Ok(plan) = plan_first_mana_payment(g, &request) else {
            break;
        };
        let ctx = ManaPaymentContext::new(p, id, "", request.clone(), plan.clone());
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
        return ("1 0".into(), vec![]);
    };
    let steps = plan
        .mana_ability_steps
        .iter()
        .map(|s| (s.source, s.ability_index))
        .collect();
    let mut dm = ironsmith::decision::SelectFirstDecisionMaker;
    if execute_mana_payment_plan(g, &request, &plan, &mut dm).is_err() {
        return ("1 0".into(), vec![]);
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
    (format!("1 1 {states} {}", g.players[p.index()].life), steps)
}

// ManaOrderReference.host 0 to 3.
fn probes() -> Vec<ironsmith::cards::CardDefinition> {
    [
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
    ]
    .map(|(n, t)| compile(n, t))
    .to_vec()
}

fn check(errors: Vec<String>, cases: usize, expected: usize) {
    assert_eq!(cases, expected);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(20)]
    );
}

#[test]
fn java_benign_mana_riders() {
    let talisman = compile(
        "Talisman",
        "Mana cost: {3}\nType: Artifact\n{T}: Add {C}. You gain 1 life.",
    );
    let druid = compile(
        "Druid",
        "Mana cost: {R}{G}\nType: Creature — Human Druid\nPower/Toughness: 1/1\n{T}: Add {G}.\nWhenever you tap this creature for mana, it deals 1 damage to each opponent.",
    );
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let island = land("Island", ironsmith::Subtype::Island);
    let spells = probes();
    let mut errors = vec![];
    let mut cases = 0;
    for f in rows("T") {
        let (mut g, p, _, _) = setup_profile(java_profile(f[1]));
        g.turn.turn_number = 5;
        let board: Vec<_> = f[4]
            .bytes()
            .map(|k| {
                let def = match k {
                    b'P' => &talisman,
                    b'Z' => &druid,
                    b'F' => &forest,
                    _ => &island,
                };
                let id = g.create_object_from_definition(def, p, Zone::Battlefield);
                g.remove_summoning_sickness(id);
                id
            })
            .collect();
        let spell = f[3].parse::<usize>().unwrap();
        let id = g.create_object_from_definition(&spells[spell], p, Zone::Hand);
        let (got, _) = pay(&mut g, p, id, &board);
        if got != f[5..].join(" ") {
            errors.push(format!("{} got {got}", f.join(" ")));
        }
        cases += 1;
    }
    check(errors, cases, 704);
}

#[test]
fn java_chosen_type_mana() {
    let cavern = compile(
        "Cave",
        "Type: Land\nAs this land enters, choose a creature type.\n{T}: Add {C}.\n{T}: Add one mana of any color. Spend this mana only to cast a creature spell of the chosen type, and that spell can't be countered.",
    );
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let island = land("Island", ironsmith::Subtype::Island);
    let spells = [
        "Mana cost: {1}{G}\nType: Creature — Elf\nPower/Toughness: 2/2",
        "Mana cost: {2}\nType: Creature — Elf\nPower/Toughness: 2/2",
        "Mana cost: {1}{G}\nType: Creature — Probe\nPower/Toughness: 2/2",
        "Mana cost: {2}\nType: Creature — Probe\nPower/Toughness: 2/2",
    ]
    .map(|t| compile("Spell", t));
    let mut errors = vec![];
    let mut cases = 0;
    for f in rows("C") {
        let (mut g, p, _, _) = setup_profile(java_profile(f[1]));
        g.turn.turn_number = 5;
        let board: Vec<_> = f[4]
            .bytes()
            .map(|k| {
                let def = match k {
                    b'C' => &cavern,
                    b'F' => &forest,
                    _ => &island,
                };
                let id = g.create_object_from_definition(def, p, Zone::Battlefield);
                if k == b'C' {
                    g.set_chosen_creature_type(id, ironsmith::Subtype::Elf);
                }
                g.remove_summoning_sickness(id);
                id
            })
            .collect();
        let spell = f[3].parse::<usize>().unwrap();
        let id = g.create_object_from_definition(&spells[spell], p, Zone::Hand);
        let id = g.move_object_by_game_rule(id, Zone::Stack).unwrap();
        let (paid, steps) = pay(&mut g, p, id, &board);
        // Mana that makes the spell uncounterable comes from the restricted
        // any-color ability of a Cave.
        let uncounterable = steps
            .iter()
            .filter(|&&(source, index)| {
                g.object(source).is_some_and(|o| o.name.as_str() == "Cave")
                    && g.current_ability(source, index).is_some_and(|a| {
                        matches!(&a.kind, AbilityKind::Activated(act)
                            if act.mana_output.as_ref().is_none_or(|m| m.is_empty()))
                    })
            })
            .count();
        let got = format!("{paid} {uncounterable}");
        if got != f[5..].join(" ") {
            errors.push(format!("{} got {got}", f.join(" ")));
        }
        cases += 1;
    }
    check(errors, cases, 512);
}
