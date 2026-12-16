// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_exchange_variants() {
    let mut errors = [0; 4];
    let mut count = 0;
    let positions = [
        "{T}: Exchange your life total with this creature's toughness.",
        "{T}: Exchange target opponent's life total with this creature's toughness.",
        "{4}: Exchange your life total with this creature's power.",
        "{T}: Each player gains control of all creatures they own.",
    ];
    let remedy = compile(
        "Remedy",
        "Mana cost: {2}{B}\nType: Enchantment\nIf an opponent would gain life, that player loses that much life instead.",
    );
    let unit = creature("Other", (5, 5)).mana_cost(mana(3)).build();
    let seats = [0, 1, 2].map(PlayerId::from_index);
    let [p, q, r] = seats;
    let mut prior = None;
    let mut g = GameState::new(vec!["Seat".into(); 3], 20);
    let mut source = ObjectId::new();
    let mut defs = std::collections::HashMap::new();
    for line in include_str!("variant.txt").lines() {
        let mut fields = line.split_whitespace();
        let profile = java_profile(fields.next().unwrap());
        let f: Vec<_> = fields.map(|s| s.parse::<i32>().unwrap()).collect();
        let mode = f[0] as usize;
        let power = f[1];
        let keyword = f[2] != 0;
        let stage = f[3];
        let key = (mode, power, keyword, stage);
        if prior != Some(key) {
            prior = Some(key);
            let def=defs.entry((mode,power,keyword)).or_insert_with(||{
                if mode==3 {
                    compile("Land", &format!("Type: Land\n{}",positions[mode]))
                } else {
                    let ability=if mode==2&&keyword{"Lifelink\n"}else{""};
                    compile("Source", &format!("Mana cost: {{4}}\nType: Creature\nPower/Toughness: {power}/{power}\n{ability}{}",positions[mode]))
                }
            });
            g = GameState::new(vec!["Seat".into(); 3], 20);
            let turn = match stage {
                1 | 5 | 6 => q,
                2 => r,
                _ => p,
            };
            g.turn.active_player = turn;
            g.turn.phase = match stage {
                0..=2 => Phase::FirstMain,
                7 => Phase::NextMain,
                _ => Phase::Combat,
            };
            g.turn.step = (g.turn.phase == Phase::Combat).then_some(Step::DeclareBlockers);
            source = g.create_object_from_definition(def, p, Zone::Battlefield);
            g.remove_summoning_sickness(source);
            if mode == 1 && keyword {
                g.create_object_from_definition(&remedy, p, Zone::Battlefield);
            }
            if mode == 3 {
                for i in 0..3 {
                    if stage & (1 << i) != 0 {
                        let id = g.create_object_from_definition(
                            &unit,
                            seats[(i + 1) % 3],
                            Zone::Battlefield,
                        );
                        g.object_mut(id).unwrap().owner = seats[i];
                    }
                }
            } else {
                let enemy = g.create_object_from_definition(&unit, q, Zone::Battlefield);
                g.remove_summoning_sickness(enemy);
                if g.turn.phase == Phase::Combat {
                    let mut combat = ironsmith::CombatState::default();
                    let (creature, blocker, defender) = if turn == p {
                        (source, enemy, q)
                    } else {
                        (enemy, source, p)
                    };
                    combat.attackers.push(ironsmith::AttackerInfo {
                        creature,
                        target: AttackTarget::Player(defender),
                    });
                    if matches!(stage, 4 | 6) {
                        combat.blockers.insert(creature, vec![blocker]);
                        combat.blocked_attackers.insert(creature);
                    }
                    combat.block_declaration_complete = true;
                    g.combat = Some(combat);
                }
            }
        }
        for (i, player) in g.players.iter_mut().enumerate() {
            player.life = f[4 + i];
        }
        let mut m = Memory::new((f[4] + f[5]) as u64);
        m.profile = profile;
        let act = g
            .object(source)
            .unwrap()
            .abilities
            .iter()
            .find_map(|a| match &a.kind {
                AbilityKind::Activated(act) => Some(act),
                _ => None,
            })
            .unwrap();
        let (score, plan) =
            spell::program_score(&g, p, source, &act.effects, false, Some(act), &mut m);
        let who = if score <= 0 {
            -1
        } else if let Some([Target::Player(target)]) = plan.announcement.targets.as_deref() {
            target.index() as i32
        } else {
            0
        };
        let observed = [who, m.roll(100) as i32];
        if observed != f[7..] {
            if errors[mode] < 4 {
                eprintln!("{line} {observed:?} {:?} {score}", plan.kind);
            }
            errors[mode] += 1;
        }
        count += 1;
    }
    assert_eq!(count, 10408);
    assert_eq!(errors, [0; 4]);
}
