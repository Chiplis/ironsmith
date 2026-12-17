// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;

const CARDS: [(&str, &str); 6] = [
    (
        "Mutavault",
        "Type: Land\n{T}: Add {C}.\n{1}: Mutavault becomes a 2/2 creature with all creature types until end of turn. It's still a land.",
    ),
    (
        "Celestial Colonnade",
        "Type: Land\nThis land enters tapped.\n{T}: Add {W} or {U}.\n{3}{W}{U}: Until end of turn, this land becomes a 4/4 white and blue Elemental creature with flying and vigilance. It's still a land.",
    ),
    (
        "Mishra's Factory",
        "Type: Land\n{T}: Add {C}.\n{1}: Mishra's Factory becomes a 2/2 Assembly-Worker artifact creature until end of turn. It's still a land.\n{T}: Target Assembly-Worker creature gets +1/+1 until end of turn.",
    ),
    (
        "Tough Cookie",
        "Mana cost: {1}{G}\nType: Artifact Creature — Food Golem\nPower/Toughness: 2/2\nWhen Tough Cookie enters, create a Food token.\n{2}{G}: Target noncreature artifact you control becomes a 4/4 artifact creature until end of turn.\n{2}, {T}, Sacrifice Tough Cookie: You gain 3 life.",
    ),
    (
        "Karn, the Great Creator",
        "Mana cost: {4}\nType: Legendary Planeswalker — Karn\nLoyalty: 5\nActivated abilities of artifacts your opponents control can't be activated.\n+1: Until your next turn, up to one target noncreature artifact becomes an artifact creature with power and toughness each equal to its mana value.\n−2: You may reveal an artifact card you own from outside the game or choose a face-up artifact card you own in exile. Put that card into your hand.",
    ),
    (
        "Launch the Fleet",
        "Mana cost: {W}\nType: Sorcery\nStrive — This spell costs {1} more to cast for each target beyond the first.\nUntil end of turn, any number of target creatures each gain \"Whenever this creature attacks, create a 1/1 white Soldier creature token that's tapped and attacking.\"",
    ),
];

fn animation(g: &GameState, id: ObjectId) -> usize {
    g.current_abilities(id)
        .unwrap()
        .iter()
        .position(|a| matches!(&a.kind, AbilityKind::Activated(act) if !a.is_mana_ability() && !act.effects.segments.is_empty()))
        .unwrap()
}

// Resolve the animation itself so later rows see an animated source.
fn animate_now(g: &mut GameState, p: PlayerId, id: ObjectId, index: usize) {
    let ability = g.current_ability(id, index).unwrap();
    let AbilityKind::Activated(act) = &ability.kind else {
        unreachable!()
    };
    for segment in &act.effects.segments {
        for e in &segment.default_effects {
            let mut ctx = ironsmith::effects::EffectContext::new_default(id, p);
            ironsmith::effects::execute_effect(g, e, &mut ctx).unwrap();
        }
    }
}

#[test]
fn java_animate_manlands_and_targets() {
    let defs = CARDS.map(|(name, text)| compile(name, text));
    let types = super::control_tests::cards();
    let card = |key: u8| &types[super::control_tests::card_index(key)];
    let lands = [
        land("Plains", ironsmith::Subtype::Plains),
        land("Island", ironsmith::Subtype::Island),
        land("Forest", ironsmith::Subtype::Forest),
    ];
    let mut errors: Vec<String> = vec![];
    let mut wrong = [0usize; 6];
    let mut cases = 0;
    for line in include_str!("animate.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let num = |i: usize| f[i].parse::<i32>().unwrap();
        let profile = java_profile(f[0]);
        let (k, theirs, ours) = (num(1) as usize, f[2], f[3]);
        let (state, window, low, seed) = (num(4), num(5), num(6), num(7));
        let expected = (num(8), num(9));
        let (mut g, p, q, _) = setup();
        g.turn.turn_number = 7;
        let opp = matches!(window, 2 | 4);
        g.turn.active_player = if opp { q } else { p };
        (g.turn.phase, g.turn.step) = match window {
            0 => (Phase::FirstMain, None),
            1 => (Phase::Combat, Some(Step::BeginCombat)),
            2 => (Phase::Combat, Some(Step::DeclareAttackers)),
            3 => (Phase::NextMain, None),
            _ => (Phase::Ending, Some(Step::End)),
        };
        g.players[p.index()].life = if low == 1 { 5 } else { 20 };
        let zone = if k == 5 {
            Zone::Hand
        } else {
            Zone::Battlefield
        };
        let unit = g.create_object_from_definition(&defs[k], p, zone);
        g.remove_summoning_sickness(unit);
        if g.is_tapped(unit) {
            g.untap(unit);
        }
        let mut mine = vec![];
        for ch in ours.bytes().filter(|&b| b != b'-') {
            let id = g.create_object_from_definition(card(ch), p, Zone::Battlefield);
            g.remove_summoning_sickness(id);
            mine.push(id);
        }
        for i in [0, 1, 2, 2, 2, 2] {
            let id = g.create_object_from_definition(&lands[i], p, Zone::Battlefield);
            g.remove_summoning_sickness(id);
        }
        let mut foes = vec![];
        for ch in theirs.bytes().filter(|&b| b != b'-') {
            let id = g.create_object_from_definition(card(ch), q, Zone::Battlefield);
            g.remove_summoning_sickness(id);
            foes.push(id);
        }
        if window == 2 {
            let mut c = ironsmith::CombatState::default();
            for &enemy in &foes {
                c.attackers.push(ironsmith::AttackerInfo {
                    creature: enemy,
                    target: AttackTarget::Player(p),
                });
            }
            g.combat = Some(c);
        }
        if k == 4 {
            set_loyalty(&mut g, unit, 5);
        }
        let action = if k == 5 {
            cast(unit)
        } else {
            let index = animation(&g, unit);
            if state == 3 {
                animate_now(&mut g, p, unit, index);
            }
            LegalAction::ActivateAbility {
                source: unit,
                ability_index: index,
            }
        };
        if state == 1 {
            g.set_summoning_sick(unit);
        }
        if state == 2 {
            g.tap(unit);
        }
        // Sorcery-speed activation and casting are engine restrictions.
        let offered = !matches!(k, 4 | 5)
            || ironsmith::decision::compute_legal_actions(&g, p)
                .is_ok_and(|actions| actions.contains(&action));
        let mut ai = ForgeController::new(seed as u64);
        ai.set_seat(p, profile, &[]);
        let mut got = (0, -1);
        if offered {
            let ctx = PriorityContext::new(&g, p, vec![action.clone(), LegalAction::PassPriority])
                .unwrap();
            if ai.decide_priority(&g, &ctx) == action {
                got.0 = 1;
                if matches!(k, 3 | 4) {
                    let legal: Vec<_> = g
                        .battlefield
                        .iter()
                        .copied()
                        .filter(|&id| {
                            g.calculated_card_types(id).contains(&CardType::Artifact)
                                && !g.calculated_card_types(id).contains(&CardType::Creature)
                                && (k == 4 || g.current_controller(id) == Some(p))
                        })
                        .map(Target::Object)
                        .collect();
                    let mut req = TargetRequirementContext::single("", legal);
                    if k == 4 {
                        req.min_targets = 0;
                    }
                    let prompt = TargetsContext::new(p, unit, "", vec![req]);
                    let answer = ai.decide_targets(&g, &prompt);
                    got.1 = mine
                        .iter()
                        .position(|&t| answer.as_slice() == [Target::Object(t)])
                        .map_or(if answer.is_empty() { -1 } else { -2 }, |i| i as i32);
                }
            }
        }
        if got != expected {
            if wrong[k] < 8 {
                errors.push(format!("{line} got {got:?}"));
            }
            wrong[k] += 1;
        }
        cases += 1;
    }
    assert_eq!(cases, 22080);
    assert_eq!(wrong, [0; 6], "{errors:#?}");
}
