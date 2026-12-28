//! Start at the actual printed effect after announcement, vary the population
//! in response, after resolution and via a control change. No trigger setup
//! or mana payment is inferred from the results of these resolution probes.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, ChooseSpec, ColorSet, CombatState,
    DecisionMaker, Effect, ManaCost, ManaSymbol, Modification, StackEntry, StaticAbility as SA,
    Subtype, Target, TriggerQueue, Until,
    continuous::EffectTarget,
    decisions::context::BooleanContext,
    effects::ApplyContinuousEffect,
    game_loop::{resolve_stack_entry_with, try_drain_pending_trigger_events},
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
struct Answer(Vec<bool>);
impl DecisionMaker for Answer {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        if self.0.is_empty() {
            c.can_accept
        } else {
            self.0.remove(0)
        }
    }
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Answer(vec![]))
        .unwrap()
        .expect_complete();
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    super::prepare::apply(
        g,
        x,
        Effect::new(ApplyContinuousEffect::new(
            EffectTarget::Specific(x),
            m,
            Until::EndOfTurn,
        )),
    );
}
fn body(group: &str) -> CardDefinition {
    let (p, t) = match group {
        "one" => (1, 1),
        "small" => (2, 9),
        _ => (4, 9),
    };
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Member")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(p, t));
    use Subtype::*;
    let ty = match group {
        "Wizard" => Wizard,
        "Raccoon" => Raccoon,
        "Elemental" => Elemental,
        "Elf" => Elf,
        "Mouse" => Mouse,
        "Ally" => Ally,
        "Knight" => Knight,
        "Dinosaur" => Dinosaur,
        "Zombie" => Zombie,
        "Human" => Human,
        "Gremlin" => Gremlin,
        "Vampire" => Vampire,
        "Angel" => Angel,
        "Demon" => Demon,
        _ => Bear,
    };
    b = b.subtypes(vec![ty]);
    b = match group {
        "white" => b.color_indicator(ColorSet::WHITE),
        "black" => b.color_indicator(ColorSet::BLACK),
        "green" => b.color_indicator(ColorSet::GREEN),
        "flying" => b.flying(),
        _ => b,
    };
    b.build()
}
fn entry(g: &mut GameState, c: &Case, path: &str) -> (ObjectId, StackEntry) {
    let d = if path.starts_with('b') {
        &c.faces[1]
    } else {
        &c.def
    };
    let path = path.trim_start_matches('b');
    let spell = path.starts_with('s');
    let src = g.create_object_from_definition(
        d,
        A,
        if spell {
            Zone::Stack
        } else {
            Zone::Battlefield
        },
    );
    let mut e = if spell {
        StackEntry::new(src, A)
    } else {
        let programs = d
            .abilities
            .iter()
            .enumerate()
            .filter_map(|(i, a)| match &a.kind {
                AbilityKind::Triggered(x) if path.starts_with('t') => Some((i, x.effects.clone())),
                AbilityKind::Activated(x) if path.starts_with('a') && !x.is_mana_ability() => {
                    Some((i, x.effects.clone()))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        let (i, p) = if path.ends_with('l') {
            programs.last().unwrap()
        } else {
            &programs[usize::from(path == "a1")]
        };
        StackEntry::ability(src, A, p.clone()).with_ability_index(*i)
    };
    if matches!(path, "s0" | "s1" | "t1") {
        e.chosen_modes = Some(vec![usize::from(path != "s0")]);
    }
    if matches!(c.id, 69319 | 60727) {
        e.x_value = Some(2);
    }
    (src, e)
}
fn check(
    g: &GameState,
    x: ObjectId,
    base: (i32, i32),
    delta: (i32, i32),
    keys: &str,
    affected: bool,
) {
    let (p, t) = if affected {
        (base.0 + delta.0, base.1 + delta.1)
    } else {
        base
    };
    assert_eq!(
        (g.current_power(x), g.current_toughness(x)),
        (Some(p), Some(t)),
        "recipient {x:?} affected={affected}"
    );
    for k in keys.chars() {
        let ability = match k {
            't' => SA::trample(),
            'a' => SA::haste(),
            'f' => SA::flying(),
            'F' => SA::first_strike(),
            'D' => SA::double_strike(),
            'd' => SA::deathtouch(),
            'l' => SA::lifelink(),
            'v' => SA::vigilance(),
            'h' => SA::hexproof(),
            'i' => SA::indestructible(),
            'm' => SA::menace(),
            '-' => continue,
            _ => unreachable!(),
        };
        assert_eq!(
            g.object_has_ability(x, &ability),
            affected,
            "ability {k} on {x:?}"
        );
    }
}
fn stats(g: &GameState, x: ObjectId) -> (i32, i32) {
    (g.current_power(x).unwrap(), g.current_toughness(x).unwrap())
}
fn snapshot(c: &Case, path: &str, amount: &str, keys: &str, group: &str) {
    let mut g = game();
    for d in &c.faces {
        g.register_linked_face_definition(d);
    }
    let all = matches!(group, "all" | "notElf" | "notDemon" | "black" | "green");
    let owner = if group == "opp" { B } else { A };
    let opponent = if owner == A { B } else { A };
    let d = body(group);
    let old = g.create_object_from_definition(&d, owner, Zone::Battlefield);
    let foreign = g.create_object_from_definition(&d, opponent, Zone::Battlefield);
    let original = stats(&g, old);
    let excluded = match group {
        "notElf" => Some("Elf"),
        "notDemon" => Some("Demon"),
        "notAngel" => Some("Angel"),
        "large" => Some("small"),
        "ally" | "all" | "opp" | "" => None,
        _ => Some(""),
    }
    .map(|ty| g.create_object_from_definition(&body(ty), owner, Zone::Battlefield));
    let (src, mut e) = entry(&mut g, c, path);
    if matches!(c.id, 26184 | 26185) {
        let ally = g.create_object_from_definition(&body("Ally"), A, Zone::Battlefield);
        change(
            &mut g,
            ally,
            Modification::SetColors(ColorSet::BLUE.union(ColorSet::RED)),
        );
    }
    if c.id == 8397 {
        g.player_mut(A).unwrap().life = 5;
    }
    if c.id == 24996 {
        g.add_counters(src, PLUS, 1);
    }
    if matches!(c.id, 6208 | 9513 | 13903 | 13905 | 18677 | 50954 | 41670) {
        for _ in 0..10 {
            g.create_object_from_definition(&d, A, Zone::Library);
        }
    }
    if c.id == 50954 {
        for _ in 0..2 {
            g.create_object_from_definition(&d, A, Zone::Hand);
        }
    }
    if matches!(c.id, 50750 | 71150) {
        if c.id == 71150 {
            let first = creature(&mut g, "Fighter", 1, 1);
            e.targets.push(Target::Object(first));
        }
        let victim = g.create_object_from_definition(&body(""), B, Zone::Battlefield);
        e.targets.push(Target::Object(victim));
    }
    let vehicle = CardDefinitionBuilder::new(CardId::new(), "Motor")
        .card_types(vec![CardType::Artifact])
        .subtypes(vec![Subtype::Vehicle])
        .power_toughness(PowerToughness::fixed(3, 3))
        .build();
    let motor =
        (c.id == 62460).then(|| g.create_object_from_definition(&vehicle, A, Zone::Battlefield));
    let dormant = if group == "" || group == "opp" || group == "all" {
        let x = g.create_object_from_definition(&d, owner, Zone::Battlefield);
        change(
            &mut g,
            x,
            Modification::SetCardTypes(vec![CardType::Artifact]),
        );
        assert!(!g.current_is_creature(x));
        Some(x)
    } else {
        None
    };
    if c.id == 71038 {
        // Addendum needs an actual main-phase cast.
        let card = g.move_object_by_effect(src, Zone::Hand).unwrap();
        super::myriad::fund(&mut g, "2w");
        let action = ironsmith::LegalAction::CastSpell {
            spell_id: card,
            from_zone: Zone::Hand,
            casting_method: ironsmith::CastingMethod::Normal,
        };
        super::myriad::act(
            &mut g,
            A,
            action,
            &mut ironsmith::decision::SelectFirstDecisionMaker,
        )
        .unwrap();
    } else {
        g.push_to_stack(e);
    }
    let response = g.create_object_from_definition(&d, owner, Zone::Battlefield);
    let count = g
        .battlefield
        .iter()
        .filter(|&&x| g.current_is_creature(x) && g.current_controller(x) == Some(A))
        .count() as i32;
    let previous = g.battlefield.clone();
    let sign = if amount.starts_with('m') { -1 } else { 1 };
    let delta = match amount {
        "xx" => (count, count),
        "set" => (-original.0, 1 - original.1),
        _ => {
            let x = amount.trim_start_matches('m').as_bytes();
            ((x[0] - b'0') as i32 * sign, (x[1] - b'0') as i32 * sign)
        }
    };
    if c.id == 23742 {
        // Decline Finality's optional counters to isolate the global modifier.
        struct Decline;
        impl DecisionMaker for Decline {
            fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
                false
            }
            fn decide_objects(
                &mut self,
                _: &GameState,
                c: &ironsmith::decisions::context::SelectObjectsContext,
            ) -> Vec<ObjectId> {
                c.candidates
                    .iter()
                    .filter(|x| x.legal)
                    .take(c.min)
                    .map(|x| x.id)
                    .collect()
            }
        }
        resolve_stack_entry_with(&mut g, &mut Decline)
            .unwrap()
            .expect_complete();
    } else {
        resolve(&mut g);
    }
    // Sprite Noble's static toughness bonus follows current control.
    let friendly = if c.id == 62083 {
        (original.0, original.1 + 1)
    } else {
        original
    };
    check(&g, old, friendly, delta, keys, true);
    check(&g, response, friendly, delta, keys, true);
    check(&g, foreign, original, delta, keys, all);
    if let Some(x) = excluded {
        let base = match group {
            "large" => (2, 9),
            _ => (4, 9),
        };
        if c.id == 32655 {
            check(&g, x, base, (1, 1), keys, true);
        } else {
            check(&g, x, base, delta, keys, false);
        }
    }
    if matches!(c.id, 56495 | 42062 | 30800 | 60727 | 33925) {
        let new = g
            .battlefield
            .iter()
            .copied()
            .filter(|x| !previous.contains(x))
            .collect::<Vec<_>>();
        assert_eq!(new.len(), if c.id == 42062 { 3 } else { 2 });
        for x in new {
            check(&g, x, (1, 1), delta, keys, true);
        }
    }
    if c.id == 24105 {
        assert!(g.object_has_ability(src, &SA::haste()));
    }
    if matches!(c.id, 29268 | 64530) {
        change(&mut g, old, Modification::SetColors(ColorSet::RED));
        assert_eq!(g.current_colors(old), Some(ColorSet::RED));
    }
    if c.id == 30118 {
        g.add_counters(old, CounterType::Age, 1);
    }
    if matches!(c.id, 26184 | 26185) {
        change(
            &mut g,
            response,
            Modification::SetColors(ColorSet::BLACK.union(ColorSet::GREEN)),
        );
    }
    if c.id == 62083 {
        let x = excluded.unwrap();
        change(&mut g, x, Modification::AddAbility(SA::flying()));
        check(&g, x, friendly, delta, keys, false);
    }
    let late = g.create_object_from_definition(&d, owner, Zone::Battlefield);
    check(&g, late, friendly, delta, keys, false);
    if let Some(m) = motor {
        let after = g.create_object_from_definition(&vehicle, A, Zone::Battlefield);
        assert!(g.current_is_creature(m));
        assert_eq!(stats(&g, m), (5, 3));
        assert!(!g.current_is_creature(after));
        change(
            &mut g,
            after,
            Modification::AddCardTypes(vec![CardType::Creature]),
        );
        assert_eq!(stats(&g, after), (3, 3));
    }
    if c.id == 18596 || c.id == 73919 && path == "al" {
        for (x, want) in [
            (old, true),
            (response, true),
            (foreign, false),
            (late, false),
        ] {
            assert_eq!(
                g.current_abilities(x)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(&a.kind, AbilityKind::Triggered(_))),
                want
            );
        }
    }
    if c.id == 17832 && path == "al" {
        assert_eq!(g.counter_count(old, PLUS), 3);
        assert_eq!(g.counter_count(late, PLUS), 0);
    }
    if let Some(x) = dormant {
        change(
            &mut g,
            x,
            Modification::AddCardTypes(vec![CardType::Creature]),
        );
        assert!(g.current_is_creature(x));
        check(&g, x, original, delta, keys, matches!(c.id, 30798 | 64277));
    }
    if !all {
        g.set_current_controller(foreign, owner).unwrap();
        g.set_current_controller(old, opponent).unwrap();
        check(&g, foreign, friendly, delta, keys, false);
    }
    check(&g, old, original, delta, keys, true);
    if matches!(c.id, 6923 | 64277) {
        let black = g.create_object_from_definition(&body("black"), B, Zone::Battlefield);
        g.push_to_stack(StackEntry::ability(
            black,
            B,
            vec![Effect::deal_damage(3, ChooseSpec::SpecificObject(late))],
        ));
        resolve(&mut g);
        assert_eq!(g.damage_on(late), 0);
    }
    if matches!(c.id, 15851 | 27532) {
        let before = g.player(A).unwrap().life;
        g.move_object_by_effect(late, Zone::Graveyard).unwrap();
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert_eq!(q.entries.len(), 1);
        ironsmith::put_triggers_on_stack(&mut g, &mut q).unwrap();
        resolve(&mut g);
        if c.id == 15851 {
            assert_eq!(g.player(A).unwrap().life, before + 1);
        } else {
            assert!(
                g.battlefield
                    .iter()
                    .any(|&x| g.current_has_subtype(x, Subtype::Rat))
            );
        }
    }
}
fn ally(c: &Case) {
    for add in [false, true] {
        let mut g = game();
        if c.id == 2387 {
            g = GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
            g.enable_two_headed_giant(vec![vec![A, PlayerId(2)], vec![B, PlayerId(3)]])
                .unwrap();
            g.turn.active_player = A;
            g.turn.priority_player = Some(A);
            g.turn.turn_number = 2;
        }
        let d = body("Ally");
        if c.id == 19279 {
            let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            assert_eq!(g.current_power(src), Some(1));
            for p in [B, A, A] {
                let x = g.create_object_from_definition(&d, p, Zone::Battlefield);
                change(
                    &mut g,
                    x,
                    Modification::SetColors(
                        ColorSet::WHITE
                            .union(ColorSet::BLUE)
                            .union(ColorSet::BLACK)
                            .union(ColorSet::RED),
                    ),
                );
                assert_eq!(g.current_power(src), Some(if p == B { 1 } else { 5 }));
            }
            g.create_object_from_definition(&d, A, Zone::Battlefield);
            assert_eq!(g.current_power(src), Some(5));
            continue;
        }
        let (src, mut e) = entry(&mut g, c, if c.id == 1060 { "a" } else { "t" });
        let victim = g.create_object_from_definition(&body("flying"), B, Zone::Battlefield);
        let bystander = g.create_object_from_definition(&d, B, Zone::Battlefield);
        let mut grave = None;
        if c.id == 1060 {
            let dead = CardDefinitionBuilder::new(CardId::new(), "Return me")
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(2, 2))
                .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Generic(2)]))
                .build();
            let id = g.create_object_from_definition(&dead, B, Zone::Graveyard);
            grave = Some(g.object(id).unwrap().stable_id);
            let p = c
                .def
                .abilities
                .iter()
                .find_map(|a| match &a.kind {
                    AbilityKind::Activated(a) => Some(&a.effects),
                    _ => None,
                })
                .unwrap();
            let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                &g,
                p,
                A,
                Some(src),
                None,
            );
            assert!(req[0].legal_targets.contains(&Target::Object(id)));
            e.targets.push(Target::Object(id));
        }
        if matches!(c.id, 43921 | 65115) {
            e.targets.push(Target::Object(victim));
        }
        if c.id == 29558 {
            e.targets.push(Target::Player(B));
        }
        if c.id == 65210 {
            let friend = g.create_object_from_definition(&d, A, Zone::Battlefield);
            for second in [false, true] {
                let mut view = g.clone();
                view.push_to_stack(e.clone());
                let mut dm = Answer(vec![add, second]);
                resolve_stack_entry_with(&mut view, &mut dm)
                    .unwrap()
                    .expect_complete();
                assert!(dm.0.is_empty());
                assert_eq!(view.object_has_ability(friend, &SA::lifelink()), add);
                assert!(!view.object_has_ability(bystander, &SA::lifelink()));
                assert_eq!(view.counter_count(src, PLUS), u32::from(second));
            }
            continue;
        }
        let friend = g.create_object_from_definition(
            &d,
            if c.id == 2387 { PlayerId(2) } else { A },
            Zone::Battlefield,
        );
        let n = if add { 2 } else { 1 };
        if matches!(c.id, 2387 | 2388) {
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(ironsmith::Step::DeclareAttackers);
            let mut combat = CombatState::default();
            let mut q = TriggerQueue::new();
            let declared = [src, friend].map(|creature| {
                g.remove_summoning_sickness(creature);
                AttackerDeclaration {
                    creature,
                    target: AttackTarget::Player(B),
                }
            });
            g.refresh_continuous_state().unwrap();
            ironsmith::apply_attacker_declarations(&mut g, &mut combat, &mut q, &declared).unwrap();
            g.combat = Some(combat);
            q.entries.retain(|e| e.source == src);
            assert_eq!(q.entries.len(), 1);
            ironsmith::put_triggers_on_stack(&mut g, &mut q).unwrap();
            g.create_object_from_definition(&d, A, Zone::Battlefield);
            if !add {
                g.combat
                    .as_mut()
                    .unwrap()
                    .attackers
                    .retain(|x| x.creature != friend);
            }
        } else {
            g.push_to_stack(e);
            if !add {
                g.move_object_by_effect(friend, Zone::Exile).unwrap();
            }
        }
        resolve(&mut g);
        match c.id {
            1060 => {
                let x = g.find_object_by_stable_id(grave.unwrap()).unwrap();
                assert_eq!(g.battlefield.contains(&x), add);
                if add {
                    assert_eq!(g.current_controller(x), Some(A));
                } else {
                    assert!(g.player(B).unwrap().graveyard.contains(&x));
                }
            }
            2387 | 2388 => {
                let expected = (3 + n, 2 + n);
                assert_eq!(stats(&g, src), expected);
                g.combat
                    .as_mut()
                    .unwrap()
                    .attackers
                    .retain(|x| x.creature == src);
                g.move_object_by_effect(friend, Zone::Graveyard).unwrap();
                assert_eq!(stats(&g, src), expected);
            }
            46785 => assert_eq!(g.player(A).unwrap().life, 20 + n),
            29558 => assert_eq!(g.player(B).unwrap().life, 20 - n),
            43921 | 65115 => assert_eq!(g.damage_on(victim), n as u32),
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.id {
        17832 => snapshot(c, "al", "33", "t", ""),
        18596 => snapshot(c, "bs", "00", "m", ""),
        73919 => snapshot(c, "al", "00", "d", ""),
        _ => {}
    }
    let mut it = c.scenario.split(':');
    let p = it.next().unwrap();
    if p == "ally" {
        ally(c)
    } else {
        snapshot(
            c,
            p,
            it.next().unwrap(),
            it.next().unwrap_or("-"),
            it.next().unwrap_or(""),
        )
    }
}
