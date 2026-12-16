// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_chain_drawbacks_and_copy_confirmation() {
    let acid = compile(
        "Exchange",
        "Mana cost: {2}{G}{G}\nType: Sorcery\nDestroy target noncreature permanent. Then that permanent's controller may copy this spell and may choose a new target for that copy.",
    );
    let smog = compile(
        "Demand",
        "Mana cost: {1}{B}\nType: Sorcery\nTarget player discards two cards. That player may copy this spell and may choose a new target for that copy.",
    );
    let filler = compile("Forest", "Type: Basic Land — Forest");
    let body = creature("Unit", (1, 1)).build();
    let mut count = 0;
    for line in include_str!("chain.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let land = f[0] == "land";
        let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
        let mut menu = vec![];
        let p = PlayerId::from_index(0);
        let q = PlayerId::from_index(1);
        g.turn.active_player = p;
        g.turn.phase = Phase::NextMain;
        let source =
            g.create_object_from_definition(if land { &acid } else { &smog }, p, Zone::Stack);
        for seat in 0..3 {
            let owner = PlayerId::from_index(seat as u8);
            if !land {
                menu.push(Target::Player(owner));
            }
            for _ in 0..f[seat + 1].parse::<usize>().unwrap() {
                let id = g.create_object_from_definition(
                    &filler,
                    owner,
                    if land { Zone::Battlefield } else { Zone::Hand },
                );
                if land {
                    menu.push(Target::Object(id))
                }
            }
        }
        if land {
            g.create_object_from_definition(&body, q, Zone::Battlefield);
        }
        let mut ai = ForgeController::new(7);
        let plan = Plan::from_program(g.object(source).unwrap().spell_effect.as_deref().unwrap());
        assert_eq!(
            chain::accepts_drawback(&g, p, plan.strategy),
            f[4] != "-",
            "{line} {:?}",
            plan.strategy
        );
        if f[4] != "-" {
            let c = TargetsContext::new(
                p,
                source,
                "",
                vec![TargetRequirementContext::single("", menu)],
            );
            let owner = match ai.decide_targets(&g, &c).as_slice() {
                [Target::Player(who)] => *who,
                [Target::Object(id)] => g.current_controller(*id).unwrap(),
                _ => panic!("{line}"),
            };
            assert_eq!(owner.index(), if f[4] == "B" { 1 } else { 2 }, "{line}");
        }
        let prompt = BooleanContext::new(p, Some(source), "Copy?");
        assert_eq!(ai.decide_boolean(&g, &prompt), f[5] == "1", "{line}");
        count += 1;
    }
    assert_eq!(count, 480);
}
