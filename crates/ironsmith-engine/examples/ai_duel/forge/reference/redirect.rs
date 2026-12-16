// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::effects::{EffectContext, EffectExecutor, ReselectAttackTargetEffect};

#[test]
fn java_attack_direction() {
    let mut count = 0;
    let seats = [0, 1, 2, 3].map(PlayerId::from_index);
    let def = compile(
        "Attacker",
        "Mana cost: {1}\nType: Creature\nPower/Toughness: 2/2\n{2}: Put a +1/+1 counter on this creature, then you may reselect which player this creature is attacking. Only the player this creature is attacking may activate this ability and only during the declare attackers step.",
    );
    let trigger = compile(
        "Redirect",
        "Mana cost: {1}\nType: Creature\nPower/Toughness: 2/2\nWhen this creature enters during the declare attackers step, you may reselect which player or permanent target attacking creature is attacking.",
    );
    let mut errors = 0;
    for line in include_str!("redirect.txt").lines() {
        let f: Vec<_> = line
            .split_whitespace()
            .map(|s| s.parse::<i32>().unwrap())
            .collect();
        let size = if f[0] == 2 { 2 } else { 4 };
        let mut g = GameState::new(vec!["Seat".into(); size], 20);
        let ctrl = seats[f[1] as usize];
        let p = seats[f[2] as usize];
        if f[0] == 1 {
            g.enable_team_vs_team(vec![seats[..2].to_vec(), seats[2..].to_vec()])
                .unwrap();
        }
        g.turn.active_player = ctrl;
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        let source = g.create_object_from_definition(&def, ctrl, Zone::Battlefield);
        let host = g.create_object_from_definition(&trigger, p, Zone::Battlefield);
        let mut options = vec![];
        let mut targets = vec![];
        for (i, player) in g.players.iter_mut().enumerate() {
            player.life = f[4 + i];
            if f[3] & (1 << i) != 0 {
                options.push(SelectableOption::new(targets.len(), "Seat"));
                targets.push(AttackTarget::Player(player.id));
            }
        }
        let mut c = SelectOptionsContext::new(p, Some(source), "", options, 1, 1);
        c.reselect_targets = targets;
        let mut memory = Memory::new(7);
        let result = choices::options(&g, &c, &mut memory)
            .and_then(|x| match c.reselect_targets[x[0]] {
                AttackTarget::Player(q) => Some(q.index() as i32),
                _ => None,
            })
            .unwrap_or(-1);
        let act = g
            .object(source)
            .unwrap()
            .abilities
            .iter()
            .find_map(|a| match &a.kind {
                AbilityKind::Activated(a) => Some(a),
                _ => None,
            })
            .unwrap();
        let (score, plan) =
            spell::program_score(&g, p, source, &act.effects, false, Some(act), &mut memory);
        let change = Plan::current(&g, host, &memory).reselect.unwrap();
        let got = [
            result,
            i32::from(score > 0),
            i32::from(choices::boolean(
                &g,
                &BooleanContext::new(p, Some(host), ""),
                &mut memory,
            )),
            i32::from(change.willing(&g, p, host, true)),
        ];
        if got != f[8..] {
            if errors < 4 {
                eprintln!("{line} {got:?} {:?} {:?} {score}", plan.kind, plan.reselect)
            }
            errors += 1;
        }
        count += 1;
    }
    assert_eq!(count, 492);
    assert_eq!(errors, 0);
}

#[test]
fn reselect_attack_uses_player_ids() {
    let mut g = GameState::new(vec!["Seat".into(); 4], 20);
    let [a, b, c, d] = [0, 1, 2, 3].map(PlayerId::from_index);
    g.turn.active_player = a;
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let source = g.create_object_from_definition(
        &creature("Attacker", (2, 2)).build(),
        a,
        Zone::Battlefield,
    );
    g.players[b.index()].life = 1;
    g.players[c.index()].life = 10;
    g.players[d.index()].life = 5;
    let mut combat = ironsmith::CombatState::default();
    combat.attackers.push(ironsmith::AttackerInfo {
        creature: source,
        target: AttackTarget::Player(b),
    });
    g.combat = Some(combat);
    let mut dm = ForgeController::new(7);
    dm.set_seat(b, Profile::Default, &[]);
    let mut ctx = EffectContext::new(source, b, &mut dm);
    ReselectAttackTargetEffect::new(ironsmith::ChooseSpec::Source, true)
        .execute(&mut g, &mut ctx)
        .unwrap();
    assert_eq!(
        g.combat.as_ref().unwrap().attackers[0].target,
        AttackTarget::Player(d)
    );
}
