// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_entry_checks() {
    let effects = [
        "it deals 2 damage to target opponent",
        "it deals 2 damage to target player",
        "it deals 2 damage to any target",
        "it deals 2 damage to target creature",
        "it deals 2 damage to you",
        "it deals 2 damage to each opponent",
        "you gain 3 life",
        "draw a card",
        "destroy target creature",
        "destroy target artifact",
        "return target creature to its owner's hand",
        "exile target creature",
        "put a +1/+1 counter on target creature",
        "tap target creature",
        "target creature gets +2/+2 until end of turn",
        "you lose 2 life",
        "discard a card",
        "draw three cards",
        "each opponent gains 3 life",
    ];
    let mut defs = std::collections::HashMap::new();
    let ally = creature("Ally", (3, 3)).mana_cost(mana(3)).build();
    let land = crate::finishers::tests::land("Forest", ironsmith::Subtype::Forest);
    let mut count = 0;
    let mut errors = [[0; 2]; 19];
    let mut prior = None;
    let (mut board, p, q, _) = setup_profile(Profile::Default);
    for line in include_str!("entrance.txt").lines() {
        let f: Vec<i32> = line
            .split_whitespace()
            .map(|v| v.parse().unwrap())
            .collect();
        let k = f[0] as usize;
        let optional = f[5] != 0;
        let entry=defs.entry((k,optional)).or_insert_with(||{
            let action=effects[k];
            let clause=if !optional {action.to_owned()}
                else if let Some(damage)=action.strip_prefix("it deals "){format!("you may have it deal {damage}")}
                else if let Some(text)=action.strip_prefix("you "){format!("you may {text}")}
                else if k==14 {"you may have target creature get +2/+2 until end of turn".into()}
                else if k==18 {"you may have each opponent gain 3 life".into()}
                else{format!("you may {action}")};
            let text=format!("Mana cost: {{3}}\nType: Creature\nPower/Toughness: 2/2\nWhen this creature enters, {clause}.");
            ironsmith_compiler_runtime::compile_to_runtime_definition("Scout",&text,false)
                .unwrap_or_else(|e|panic!("{text} {e:?}"))
        });
        let key = (f[1], f[2], f[3], f[4]);
        if prior != Some(key) {
            prior = Some(key);
            board = setup_profile(Profile::Default).0;
            board.turn.phase = Phase::NextMain;
            board.players[p.index()].life = f[1];
            board.players[q.index()].life = f[1];
            if f[2] > 0 {
                let enemy = creature("Enemy", (f[2], f[2])).mana_cost(mana(3)).build();
                let x = board.create_object_from_definition(&enemy, q, Zone::Battlefield);
                board.remove_summoning_sickness(x);
            }
            if f[3] > 0 {
                let x = board.create_object_from_definition(&ally, p, Zone::Battlefield);
                board.remove_summoning_sickness(x);
            }
            for _ in 0..f[4] {
                board.create_object_from_definition(&land, p, Zone::Library);
            }
        }
        let mut g = board.clone();
        let id = g.create_object_from_definition(entry, p, Zone::Hand);
        let obj = g.object(id).unwrap();
        assert!(permanent::entry_trigger(obj), "{line}");
        let mut m = Memory::new(7);
        let willing = entrance::willing(&g, p, id, obj, &mut m);
        let got = [i32::from(willing), m.roll(100) as i32];
        for i in 0..2 {
            if got[i] != f[6 + i] {
                if errors[k][i] < 2 {
                    eprintln!("{line} {got:?}");
                }
                errors[k][i] += 1;
            }
        }
        count += 1;
    }
    assert_eq!(count, 10944);
    assert_eq!(errors, [[0; 2]; 19]);
}
