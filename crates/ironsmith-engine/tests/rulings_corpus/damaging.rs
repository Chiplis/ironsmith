//! Observe actual damage recipients, life changes, triggers and zone destinations.
use super::*;
use ironsmith::{
    Ability, AbilityKind, AttackTarget, AttackerInfo, ChooseSpec, CombatState, DamageEventTarget,
    Effect, EffectContext, EffectExecutor, StackEntry, StaticAbility, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker,
    effects::DealDamageEffect,
    game_loop::{
        execute_combat_damage_step, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    triggers::Trigger,
};
fn body(g: &mut GameState, p: PlayerId, power: i32, tough: i32) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Dealer")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(power, tough))
        .lifelink()
        .with_ability(Ability::triggered(
            Trigger::this_deals_damage(),
            vec![Effect::gain_life(1)],
        ))
        .build();
    g.create_object_from_definition(&d, p, Zone::Battlefield)
}
fn resolve(g: &mut GameState, e: StackEntry) {
    g.push_to_stack(e);
    resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
}
fn effect(g: &mut GameState, id: ObjectId, e: Effect) {
    let p = g.current_controller(id).unwrap();
    resolve(g, StackEntry::ability(id, p, vec![e]));
}
fn ability(c: &Case, id: ObjectId, activated: bool, last: bool) -> StackEntry {
    let effects = c
        .def
        .abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Activated(x) if activated => Some(x.effects.clone()),
            AbilityKind::Triggered(x) if !activated => Some(x.effects.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    StackEntry::ability(
        id,
        A,
        if last {
            effects.last().unwrap()
        } else {
            effects.first().unwrap()
        }
        .clone(),
    )
}
fn spell(g: &mut GameState, c: &Case) -> StackEntry {
    StackEntry::new(g.create_object_from_definition(&c.def, A, Zone::Stack), A)
}
fn count(g: &mut GameState, id: ObjectId) -> usize {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.iter().filter(|x| x.source == id).count()
}
fn combat(id: ObjectId) -> CombatState {
    let mut t = CombatState::default();
    t.attackers.push(AttackerInfo {
        creature: id,
        target: AttackTarget::Player(B),
    });
    t
}
fn grant(g: &mut GameState, id: ObjectId, a: StaticAbility) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(
            src,
            A,
            EffectTarget::Specific(id),
            Modification::AddAbility(a),
        )
        .until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn redirect(c: &Case, k: &str) {
    let mut g = game();
    let kor = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let other = creature(&mut g, "Recipient", 1, if k == "over" { 1 } else { 8 });
    let to = if k == "self" { kor } else { other };
    let n = match k {
        "over" => 3,
        "repeat" => 7,
        _ => 1,
    };
    let src = body(&mut g, B, n, 12);
    let entry = ability(c, kor, true, false);
    let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        &g,
        entry.ability_effects.as_ref().unwrap(),
        A,
        Some(kor),
        None,
    );
    assert_eq!(req.len(), 1);
    assert!(req[0].legal_targets.contains(&Target::Object(to)));
    assert!(!req[0].legal_targets.contains(&Target::Object(src)));
    let mut plain = g.clone();
    let damage = |g: &mut GameState| {
        DealDamageEffect::new(n, ChooseSpec::SpecificObject(kor))
            .execute(g, &mut EffectContext::new_default(src, B))
            .unwrap()
    };
    damage(&mut plain);
    assert_eq!(plain.damage_on(kor), n as u32);
    for _ in 0..n {
        resolve(
            &mut g,
            ability(c, kor, true, false).with_targets(vec![Target::Object(to)]),
        );
    }
    assert_eq!(g.damage_on(kor), 0);
    if k == "combat" {
        let mut t = combat(kor);
        t.blockers.insert(kor, vec![src]);
        let events = execute_combat_damage_step(&mut g, &t, false);
        assert!(
            events.iter().any(|e| e.source == src
                && e.target == DamageEventTarget::Object(to)
                && e.amount == 1),
            "redirected combat event missing"
        );
    } else {
        damage(&mut g);
    }
    assert_eq!(g.damage_on(to), n as u32);
    if kor != to {
        assert_eq!(g.damage_on(kor), 0);
    }
    assert_eq!(g.player(B).unwrap().life, 20 + n);
    if k == "repeat" {
        damage(&mut g);
        assert_eq!(g.damage_on(kor), n as u32);
    }
}
fn floor(c: &Case) {
    let mut g = game();
    let src = body(&mut g, B, 5, 5);
    if c.name == "Angel's Grace" {
        let e = spell(&mut g, c);
        resolve(&mut g, e);
    } else {
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        if c.name == "Angel of Grace" {
            resolve(&mut g, ability(c, id, false, false));
        }
        if c.name == "Archon of Coronation" {
            g.set_monarch(Some(A)).unwrap();
        }
    }
    let mut ordinary = g.clone();
    ordinary.player_mut(A).unwrap().life = 8;
    effect(
        &mut ordinary,
        src,
        Effect::deal_damage(5, ChooseSpec::SpecificPlayer(A)),
    );
    let monarch = c.name == "Archon of Coronation";
    assert_eq!(
        ordinary.player(A).unwrap().life,
        if monarch { 8 } else { 3 }
    );
    g.player_mut(A).unwrap().life = 3;
    let mut below = g.clone();
    effect(
        &mut g,
        src,
        Effect::deal_damage(5, ChooseSpec::SpecificPlayer(A)),
    );
    assert_eq!(g.player(A).unwrap().life, if monarch { 3 } else { 1 });
    assert_eq!(g.player(B).unwrap().life, 25);
    assert_eq!(count(&mut g, src), 1);
    if c.comment.contains("less than 1 life") {
        below.player_mut(A).unwrap().life = 0;
        DealDamageEffect::new(5, ChooseSpec::SpecificPlayer(A))
            .execute(&mut below, &mut EffectContext::new_default(src, B))
            .unwrap();
        assert_eq!(below.player(A).unwrap().life, -5);
    } else if matches!(c.name.as_str(), "Fortune Thief" | "Ali from Cairo") {
        let mut pay = below.clone();
        assert!(pay.pay_life(A, 3).unwrap());
        assert_eq!(pay.player(A).unwrap().life, 0);
        assert_eq!(below.lose_life(A, 4), 4);
        assert_eq!(below.player(A).unwrap().life, -1);
    }
}
fn observe(c: &Case) {
    for i in 0..3 {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let src = body(&mut g, B, 1, 3);
        if i == 0 {
            effect(&mut g, src, Effect::prevent_all_damage(Until::EndOfTurn));
        }
        if i == 2 {
            effect(&mut g, src, Effect::pay_life(2));
        } else {
            effect(
                &mut g,
                id,
                Effect::deal_damage(2, ChooseSpec::SpecificPlayer(B)),
            );
        }
        assert_eq!(g.player(B).unwrap().life, if i == 0 { 20 } else { 18 });
        assert_eq!(
            count(&mut g, id),
            usize::from(i != 0),
            "payment variant {i}"
        );
    }
}
fn lose(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    effect(&mut g, id, Effect::prevent_all_damage(Until::EndOfTurn));
    effect(
        &mut g,
        id,
        Effect::deal_damage(2, ChooseSpec::SpecificPlayer(B)),
    );
    assert_eq!(g.player(B).unwrap().life, 20);
    resolve(&mut g, ability(c, id, false, false));
    let totals = (g.player(A).unwrap().life, g.player(B).unwrap().life);
    assert_eq!(
        totals,
        if c.name == "Subversion" {
            (21, 19)
        } else {
            (15, 20)
        }
    );
}
fn doubled(c: &Case) {
    for active in [false, true] {
        let mut g = game();
        let src = body(&mut g, A, 2, 4);
        g.add_counters(src, CounterType::PlusOnePlusOne, 1);
        if active {
            let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            if c.name == "Sawhorn Nemesis" {
                g.set_chosen_player(id, B);
            }
            g.refresh_continuous_state().unwrap();
        }
        effect(
            &mut g,
            src,
            Effect::deal_damage(3, ChooseSpec::SpecificPlayer(B)),
        );
        let n = if active { 6 } else { 3 };
        assert_eq!(g.player(B).unwrap().life, 20 - n);
        assert_eq!(g.player(A).unwrap().life, 20 + n);
        assert_eq!(count(&mut g, src), 1);
    }
}
fn exile(c: &Case) {
    for prevent in [false, true] {
        let mut g = game();
        let target = body(&mut g, A, 1, 14);
        let control = body(&mut g, A, 1, 14);
        if prevent {
            effect(&mut g, target, Effect::prevent_all_damage(Until::EndOfTurn));
        }
        let mut e = spell(&mut g, c).with_targets(vec![Target::Object(target)]);
        if c.name.starts_with("Kha") {
            e = e.with_x(2);
        }
        resolve(&mut g, e);
        assert!(g.battlefield.contains(&target));
        let zero = prevent
            || matches!(
                c.name.as_str(),
                "Blitz of the Thunder-Raptor" | "Necrotic Wound"
            );
        assert_eq!(g.damage_on(target) == 0, zero);
        for (id, zone) in [(control, Zone::Graveyard), (target, Zone::Exile)] {
            let stable = g.object(id).unwrap().stable_id;
            effect(&mut g, id, Effect::sacrifice_source());
            let after = g.find_object_by_stable_id(stable).unwrap();
            assert_eq!(g.object(after).unwrap().zone, zone, "prevented={prevent}");
        }
    }
}
fn excess(c: &Case) {
    let death = c.comment.starts_with("Even 1");
    let dual = c.comment.starts_with("If a permanent is both");
    let walker = c.comment.starts_with("A planeswalker");
    let other = c.comment.starts_with("It doesn't matter");
    for pw in [false, true] {
        if !death && !dual && walker != pw {
            continue;
        }
        for plus in [0, 1] {
            let mut g = game();
            let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            if death {
                grant(&mut g, id, StaticAbility::deathtouch());
            }
            let (t, loyalty) = if pw { (5, 3) } else { (4, 6) };
            let mut types = vec![];
            if !pw || dual {
                types.push(CardType::Creature);
            }
            if pw || dual {
                types.push(CardType::Planeswalker);
            }
            let mut builder = CardDefinitionBuilder::new(CardId::new(), "Victim").card_types(types);
            if !pw || dual {
                builder = builder.power_toughness(PowerToughness::fixed(1, t));
            }
            if pw || dual {
                builder = builder.loyalty(loyalty);
            }
            let v = g.create_object_from_definition(&builder.build(), B, Zone::Battlefield);
            if pw || dual {
                // Loyalty counters alone do not give an object a loyalty characteristic.
                if g.counter_count(v, CounterType::Loyalty) == 0 {
                    g.add_counters(v, CounterType::Loyalty, loyalty);
                }
                assert_eq!(g.object(v).unwrap().loyalty(), Some(loyalty));
            }
            let marked = if death || pw || dual { 0 } else { 2 };
            if marked > 0 {
                effect(
                    &mut g,
                    id,
                    Effect::deal_damage(marked, ChooseSpec::SpecificObject(v)),
                );
                assert_eq!(g.damage_on(v), marked as u32);
                assert_eq!(count(&mut g, id), 0);
            }
            let lethal = if death && !pw {
                1
            } else if pw {
                3
            } else {
                t - marked
            };
            let src = if other { body(&mut g, B, 1, 4) } else { id };
            effect(
                &mut g,
                src,
                Effect::deal_damage(lethal + plus, ChooseSpec::SpecificObject(v)),
            );
            assert_eq!(
                count(&mut g, id),
                plus as usize,
                "planeswalker {pw} lethal {lethal} plus {plus}"
            );
        }
    }
}
fn poison_source(g: &mut GameState, c: &Case) -> ObjectId {
    let n = c.name.as_str();
    match n {
        "Tainted Strike" | "Aspirant's Ascent" => {
            let id = creature(g, "Host", 2, 5);
            let e = spell(g, c).with_targets(vec![Target::Object(id)]);
            resolve(g, e);
            id
        }
        "Necrogen Communion" | "Prosthetic Injector" | "Grafted Exoskeleton" => {
            let id = creature(g, "Bearer", 2, 5);
            let obj = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            assert!(g.attach_object_to_target(obj, AttachmentTarget::Object(id)));
            id
        }
        "Vector Asp" => {
            let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            resolve(g, ability(c, id, true, false));
            id
        }
        _ => {
            let e = match n {
                "Carrion Call" => spell(g, c),
                "White Sun's Twilight" => spell(g, c).with_x(2),
                "Charge of the Mites" => {
                    let mut e = spell(g, c);
                    e.chosen_modes = Some(vec![1]);
                    e
                }
                _ => {
                    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                    if n == "Infested Fleshcutter" {
                        let host = creature(g, "Attacker", 1, 1);
                        assert!(g.attach_object_to_target(src, AttachmentTarget::Object(host)));
                    }
                    let activated =
                        matches!(n, "Trigon of Infestation" | "Mirrex" | "Mite Overseer");
                    ability(c, src, activated, activated)
                }
            };
            let before = g.battlefield.clone();
            resolve(g, e);
            *g.battlefield
                .iter()
                .find(|id| {
                    !before.contains(id) && g.current_has_card_type(**id, CardType::Creature)
                })
                .expect("token created")
        }
    }
}
fn toxic(c: &Case) {
    let mut g = game();
    let src = poison_source(&mut g, c);
    let power = g.calculated_power(src).unwrap();
    assert!(power > 0);
    let first = g.object_has_ability(src, &StaticAbility::first_strike());
    for active in [false, true] {
        let mut h = g.clone();
        if active {
            grant(&mut h, src, StaticAbility::lifelink());
        }
        let life = h.player(A).unwrap().life;
        execute_combat_damage_step(&mut h, &combat(src), first);
        assert_eq!(
            h.player(A).unwrap().life,
            life + if active { power } else { 0 }
        );
        assert_eq!(h.player(B).unwrap().life, 20 - power);
        let toxic = if c.name == "Necrogen Communion" { 2 } else { 1 };
        assert_eq!(h.player(B).unwrap().poison_counters, toxic);
    }
}
fn infect(c: &Case) {
    let mut g = game();
    let src = poison_source(&mut g, c);
    grant(&mut g, src, StaticAbility::lifelink());
    let victim = CardDefinitionBuilder::new(CardId::new(), "Observer")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(1, 5))
        .with_ability(Ability::triggered(
            Trigger::is_dealt_damage(ChooseSpec::Source),
            vec![Effect::gain_life(1)],
        ))
        .build();
    let v = g.create_object_from_definition(&victim, A, Zone::Battlefield);
    for prevent in [false, true] {
        let mut h = g.clone();
        if prevent {
            effect(&mut h, v, Effect::prevent_all_damage(Until::EndOfTurn));
        }
        effect(
            &mut h,
            src,
            Effect::deal_damage(2, ChooseSpec::SpecificObject(v)),
        );
        let n = if prevent { 0 } else { 2 };
        assert_eq!(h.counter_count(v, CounterType::MinusOneMinusOne), n);
        assert_eq!(h.damage_on(v), 0);
        assert_eq!(h.player(A).unwrap().life, 20 + n as i32);
        assert_eq!(count(&mut h, v), usize::from(!prevent));
    }
    let kor =
        super::subject(&serde_json::json!({"route":"nomads-en-kor","faces":["Nomads en-Kor"]}))
            .remove(0);
    let id = g.create_object_from_definition(&kor, A, Zone::Battlefield);
    let effects = kor
        .abilities
        .iter()
        .find_map(|a| match &a.kind {
            AbilityKind::Activated(x) => Some(x.effects.clone()),
            _ => None,
        })
        .unwrap();
    resolve(
        &mut g,
        StackEntry::ability(id, A, effects).with_targets(vec![Target::Object(v)]),
    );
    effect(
        &mut g,
        src,
        Effect::deal_damage(1, ChooseSpec::SpecificObject(id)),
    );
    assert_eq!(g.counter_count(v, CounterType::MinusOneMinusOne), 1);
    assert_eq!(g.counter_count(id, CounterType::MinusOneMinusOne), 0);
    assert_eq!(g.player(A).unwrap().life, 21);
    assert_eq!(count(&mut g, v), 1);
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "floor" => floor(c),
        "observe" => observe(c),
        "lose" => lose(c),
        "doubled" => doubled(c),
        "exile" => exile(c),
        "excess" => excess(c),
        "toxic" => toxic(c),
        "infect" => infect(c),
        k @ ("self" | "over" | "repeat" | "combat") => redirect(c, k),
        _ => panic!("unknown damage scenario"),
    }
}
