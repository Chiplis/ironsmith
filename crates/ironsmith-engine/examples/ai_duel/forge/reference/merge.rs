// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_mutate_encode_and_haunt() {
    let host = compile(
        "Host",
        "Mana cost: {4}\nType: Creature\nPower/Toughness: 3/4\nMutate {2}",
    );
    let defs:Vec<_>=(0..66).map(|n| {
        let size=n%6+1;
        if n/6==10 {
            return compile("Unit", &format!("Mana cost: {{3}}\nType: Creature\nPower/Toughness: {size}/{size}\nThis creature can't block."));
        }
        let c=creature("Unit",(size,size)).mana_cost(mana(3));
        match n/6 {
            1=>c.flying(),2=>c.first_strike(),3=>c.deathtouch(),4=>c.vigilance(),5=>c.double_strike(),
            6=>c.trample(),7=>c.lifelink(),8=>c.defender(),9=>c.unblockable(), _=>c
        }.build()
    }).collect();
    let mut count = 0;
    let mut errors = [0; 4];
    for line in include_str!("merge.txt").lines() {
        let f: Vec<_> = line
            .split_whitespace()
            .map(|x| x.parse::<i32>().unwrap())
            .collect();
        let own = f[4] as usize;
        let (mut g, p, q, _) = setup_profile(Profile::Default);
        let source = g.create_object_from_definition(&host, p, Zone::Hand);
        let ids: Vec<_> = f[5..]
            .iter()
            .enumerate()
            .map(|(i, &v)| {
                let id = g.create_object_from_definition(
                    &defs[v as usize % 66],
                    if i < own { p } else { q },
                    Zone::Battlefield,
                );
                if v / 66 & 1 == 0 {
                    g.remove_summoning_sickness(id);
                } else {
                    g.set_summoning_sick(id);
                }
                if v / 66 & 2 != 0 {
                    g.tap(id);
                }
                id
            })
            .collect();
        let lookup = |x| {
            ids.iter()
                .position(|&id| Some(id) == x)
                .map_or(-1, |i| i as i32)
        };
        let o = g.object(source).unwrap();
        let method = ironsmith::CastingMethod::Alternative(0);
        assert!(merge::is_mutate(o, &method));
        let (score, plan) = spell::cast(&g, p, source, o, &method, &mut Memory::default());
        let target = match plan.announcement.targets.as_deref() {
            Some([Target::Object(id)]) => lookup(Some(*id)),
            _ => -1,
        };
        assert_eq!(score > 0, target >= 0);
        let menu = SelectOptionsContext::new(
            p,
            Some(source),
            "",
            vec![
                SelectableOption::new(0, "").with_object(source),
                SelectableOption::new(1, "").with_object(ids[f[0].max(0) as usize]),
            ],
            1,
            1,
        );
        let top = choices::options(&g, &menu, &mut Memory::default()).unwrap()[0] as i32;
        let cipher = lookup(merge::encode(&g, p, ids[..own].iter().copied()));
        let legal: Vec<_> = ids.iter().copied().map(Target::Object).collect();
        let haunted = lookup(merge::haunt(&g, p, &legal));
        for (i, got) in [target, top, cipher, haunted].into_iter().enumerate() {
            if got != f[i] {
                if errors[i] < 4 {
                    eprintln!("{line} decision {i} got {got}");
                }
                errors[i] += 1;
            }
        }
        count += 1;
    }
    assert_eq!(count, 512);
    assert_eq!(errors, [0; 4]);
}

#[test]
fn cipher_and_mutate_resolution() {
    use ironsmith::{CastingMethod, game_loop::resolve_stack_entry_with, game_state::StackEntry};
    let cipher = compile(
        "Message",
        "Mana cost: {3}\nType: Sorcery\nYou gain 3 life.\nCipher",
    );
    let mutant = compile(
        "Mutant",
        "Mana cost: {3}\nType: Creature\nPower/Toughness: 4/4\nMutate {2}",
    );
    for size in [(2, 2), (3, 5), (4, 4)] {
        let (mut g, p, _, _) = setup_profile(Profile::Default);
        let mut agent = ForgeController::new(7);
        agent.set_seat(p, Profile::Default, &[]);
        let first = g.create_object_from_definition(
            &creature("Wall", (8, 8)).defender().build(),
            p,
            Zone::Battlefield,
        );
        let host =
            g.create_object_from_definition(&creature("Host", size).build(), p, Zone::Battlefield);
        let id = g.create_object_from_definition(&cipher, p, Zone::Stack);
        g.stack.push(StackEntry::new(id, p));
        resolve_stack_entry_with(&mut g, &mut agent)
            .unwrap()
            .expect_complete();
        assert_eq!(g.players[p.index()].life, 23);
        assert!(g.get_imprinted_cards(first).is_empty());
        let encoded = g.get_imprinted_cards(host);
        assert_eq!(encoded.len(), 1);
        assert_eq!(g.object(encoded[0]).unwrap().zone, Zone::Exile);
        let id = g.create_object_from_definition(&mutant, p, Zone::Stack);
        g.stack.push(
            StackEntry::new(id, p)
                .with_casting_method(CastingMethod::Alternative(0))
                .with_targets(vec![Target::Object(host)]),
        );
        resolve_stack_entry_with(&mut g, &mut agent)
            .unwrap()
            .expect_complete();
        assert_eq!(
            g.object(host).unwrap().name.as_str(),
            if size.1 > 4 { "Host" } else { "Mutant" }
        );
    }
}
