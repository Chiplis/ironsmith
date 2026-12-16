// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::object::CounterType as C;

#[test]
fn java_counter_choices() {
    let pool = [
        C::PlusOnePlusOne,
        C::MinusOneMinusOne,
        C::Age,
        C::Loyalty,
        C::Ice,
        C::Named("blaze".into()),
        C::Time,
        C::Charge,
        C::Awakening,
        C::Wage,
        C::Stun,
        C::Named("ghostform".into()),
        C::Finality,
        C::Training,
        C::Manifestation,
    ];
    let player_kinds = [C::Poison, C::Energy, C::Experience];
    let definitions = [
        creature("Probe", (2, 2)).build(),
        creature("Unquiet", (2, 2)).undying().build(),
        creature("Persistent", (2, 2)).persist().build(),
        creature("Fragment", (2, 0)).build(),
        crate::finishers::tests::land("Forest", ironsmith::Subtype::Forest),
        compile(
            "Depths",
            "Type: Land\nThis land enters with ten ice counters on it.\n{3}: Remove an ice counter from it.\nWhen this land has no ice counters on it, sacrifice it. If you do, create Marit Lage, a legendary 20/20 black Avatar creature token with flying and indestructible.",
        ),
        compile(
            "Storage",
            "Mana cost: {X}{U}{U}\nType: Enchantment\nThis enchantment enters with X ice counters on it.\n{3}: Put an ice counter on this enchantment.\nRemove an ice counter from this enchantment: Add {C}.",
        ),
        compile(
            "Vanishing",
            "Mana cost: {3}{U}\nType: Creature — Illusion\nPower/Toughness: 2/2\nFlying\nVanishing 3\nWhen this creature dies, if it had no time counters on it, create two tokens that are copies of it.",
        ),
        {
            let mut walker = creature("Walker", (2, 2)).build();
            walker.card.card_types = vec![CardType::Planeswalker];
            walker
        },
    ];
    let (mut g, p, q, _) = setup();
    let ids = [p, q].map(|owner| {
        definitions
            .each_ref()
            .map(|def| g.create_object_from_definition(def, owner, Zone::Battlefield))
    });
    let mut cases = 0;
    for line in include_str!("counter_kind.txt").lines() {
        let f = line.split_whitespace().collect::<Vec<_>>();
        let side = f[0].parse::<usize>().unwrap();
        let kind = f[1].parse::<usize>().unwrap();
        let target = if kind == 9 {
            Target::Player([p, q][side])
        } else {
            Target::Object(ids[side][kind])
        };
        let choices = if kind == 9 {
            &player_kinds[..]
        } else {
            &pool[..]
        };
        let kinds = f[2]
            .chars()
            .map(|c| choices[c.to_digit(16).unwrap() as usize])
            .collect::<Vec<_>>();
        let choose = |choice, n: usize| {
            let mut ctx = SelectOptionsContext::new(
                p,
                None,
                "",
                (0..n).map(|i| SelectableOption::new(i, "")).collect(),
                1,
                1,
            );
            ctx.counter_choice = Some(choice);
            options(&g, &ctx, &mut Memory::new(7)).unwrap()[0]
        };
        assert_eq!(
            choose(
                CounterChoice::Put {
                    target,
                    kinds: kinds.clone()
                },
                kinds.len()
            ),
            f[3].parse::<usize>().unwrap(),
            "put {line}"
        );
        let menu = CountersContext::new(
            p,
            None,
            target,
            "",
            1,
            1,
            kinds.iter().map(|&k| (k, 1)).collect(),
        );
        assert_eq!(
            counters(&g, &menu).unwrap(),
            vec![(kinds[f[4].parse::<usize>().unwrap()], 1)],
            "remove {line}"
        );
        if let Target::Object(target) = target {
            assert_eq!(
                choose(
                    CounterChoice::PutOrRemove {
                        target,
                        kinds: kinds.clone()
                    },
                    kinds.len()
                ),
                f[5].parse::<usize>().unwrap(),
                "choose {line}"
            );
            for (kind, add) in kinds.into_iter().zip(f[6].bytes()) {
                assert_eq!(
                    choose(
                        CounterChoice::Adjust {
                            target,
                            kind,
                            alternative: None
                        },
                        3
                    ),
                    usize::from(add == b'0'),
                    "adjust {kind:?} {line}"
                );
            }
        }
        cases += 1;
    }
    assert_eq!(cases, 2560);
}

// Exercise both prompts generated during a real effect resolution.
#[test]
fn counter_effect_retains_the_recipient() {
    use ironsmith::ChooseSpec;
    use ironsmith::effects::{
        EffectContext, EffectExecutor, ForEachCounterKindPutOrRemoveEffect as Change,
    };
    let (mut g, p, q, _) = setup();
    let mut ai = ForgeController::new(4);
    let source =
        g.create_object_from_definition(&creature("Mage", (2, 2)).build(), p, Zone::Battlefield);
    for owner in [p, q] {
        let target = g.create_object_from_definition(
            &creature("Ordinary", (2, 2)).build(),
            owner,
            Zone::Battlefield,
        );
        g.add_counters(target, C::Age, 1);
        g.add_counters(target, C::Charge, 1);
        let effect = Change::one_kind(ChooseSpec::SpecificObject(target));
        effect
            .execute(&mut g, &mut EffectContext::new(source, p, &mut ai))
            .unwrap();
        assert_eq!(
            g.counter_count(target, C::Charge),
            if owner == p { 2 } else { 0 }
        );
        assert_eq!(g.counter_count(target, C::Age), 1);
    }
    let target = g.create_object_from_definition(
        &creature("Undying", (2, 2)).undying().build(),
        p,
        Zone::Battlefield,
    );
    g.add_counters(target, C::PlusOnePlusOne, 1);
    g.add_counters(target, C::Charge, 1);
    let effect = Change::one_kind(ChooseSpec::SpecificObject(target));
    effect
        .execute(&mut g, &mut EffectContext::new(source, p, &mut ai))
        .unwrap();
    assert_eq!(g.counter_count(target, C::PlusOnePlusOne), 0);
    assert_eq!(g.counter_count(target, C::Charge), 1);
}
