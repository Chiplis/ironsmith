//! Test entry, combat and last known characteristics on either side of a type change.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo,
    CardType::*,
    ChooseSpec, Color, ColorSet, CombatState, DecisionMaker, Effect, LegalAction, ManaCost,
    ManaSymbol::{self, *},
    StackEntry, StaticAbility, Step, Subtype, Supertype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, TargetsContext},
    events::SpellCastEvent,
    game_loop::{
        add_lore_counters_and_check_chapters, check_and_apply_sbas,
        put_triggers_on_stack_with_dm as stack, resolve_stack_entry_with,
        try_drain_pending_trigger_events as drain,
    },
    object::AttachmentTarget,
    turn::execute_cleanup_step,
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn real(route: &str, name: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn god() -> CardDefinition {
    real("thassa-god-of-the-sea", "Thassa, God of the Sea")
}
fn put(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, A, Zone::Battlefield)
}
fn card(t: CardType) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Sample")
        .card_types(vec![t])
        .mana_cost(ManaCost::from_generic(4))
        .power_toughness(PowerToughness::fixed(2, 3))
        .build()
}
fn support(g: &mut GameState, p: ManaSymbol, n: usize) -> ObjectId {
    put(
        g,
        &CardDefinitionBuilder::new(CardId::new(), "Support")
            .card_types(vec![Enchantment])
            .mana_cost(ManaCost::from_symbols(vec![p; n]))
            .build(),
    )
}
fn seed(g: &mut GameState, z: Zone, n: usize) {
    let d = card(Instant);
    for _ in 0..n {
        g.create_object_from_definition(&d, A, z);
    }
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let s = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(s, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    refresh(g)
}
fn refresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap();
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    refresh(g)
}
fn queue(g: &mut GameState, s: ObjectId) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    drain(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == s);
    q
}
fn entry(g: &mut GameState, d: &CardDefinition, zone: Zone) -> ObjectId {
    let pre = g.create_object_from_definition(d, A, zone);
    let stable = g.object(pre).unwrap().stable_id;
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        src,
        A,
        vec![Effect::move_to_zone(
            ChooseSpec::SpecificObject(pre),
            Zone::Battlefield,
            false,
        )],
    ));
    resolve(g);
    g.find_object_by_stable_id(stable).unwrap()
}
struct Aim(Vec<Target>);
impl DecisionMaker for Aim {
    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
        self.0.clone()
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
}
fn activate(g: &mut GameState, s: ObjectId, k: usize, t: Vec<Target>) {
    let program = g
        .current_abilities(s)
        .unwrap()
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Activated(a) => Some(a.effects.clone()),
            _ => None,
        })
        .nth(k)
        .unwrap();
    g.push_to_stack(StackEntry::ability(s, A, program).with_targets(t))
}
fn enter(c: &Case) {
    for count in [0, 4, 5, 7, 8] {
        let g = &mut game();
        let triad = matches!(c.id, 67619 | 67627);
        let dual = matches!(c.id, 35947 | 35954 | 76239 | 76245);
        if triad {
            seed(g, Zone::Graveyard, count)
        } else if count > 0 {
            // Soul Warden contributes a white pip to Karametra's devotion.
            support(
                g,
                if dual { Green } else { Blue },
                count - usize::from(c.id == 35954),
            );
        }
        let watch = match c.id {
            30764 | 53855 | 13120 | 37732 => put(g, &c.def),
            35947 | 76239 | 67619 => g.create_object_from_definition(
                &real("imposing-sovereign", "Imposing Sovereign"),
                B,
                Zone::Battlefield,
            ),
            _ => put(g, &real("soul-warden", "Soul Warden")),
        };
        let d = if triad || dual { c.def.clone() } else { god() };
        let pre = count
            >= if triad {
                8
            } else if dual {
                7
            } else {
                5
            };
        let post = count
            >= if triad {
                8
            } else if dual {
                5
            } else {
                4
            };
        let x = entry(g, &d, if triad { Zone::Hand } else { Zone::Graveyard });
        if c.id == 37732 {
            assert_eq!(g.object(x).unwrap().zone, Zone::Graveyard);
            let y = entry(g, &card(Artifact), Zone::Graveyard);
            assert!(g.battlefield.contains(&y));
            continue;
        }
        if c.id == 13120 && pre {
            assert_eq!(g.object(x).unwrap().zone, Zone::Exile);
        } else {
            assert!(g.battlefield.contains(&x));
            assert_eq!(g.current_is_creature(x), post, "support={count}");
            match c.id {
                35947 | 76239 | 67619 => assert_eq!(g.is_tapped(x), pre, "support={count}"),
                53855 => assert_eq!(
                    g.object_has_ability(x, &StaticAbility::haste())
                        || g.counter_count(x, PLUS) > 0,
                    pre
                ),
                13120 => {}
                _ => assert_eq!(
                    queue(g, watch).entries.len(),
                    usize::from(post),
                    "support={count}"
                ),
            }
        }
        if matches!(c.id, 53855 | 13120) {
            for _ in 0..3 {
                put(g, &card(Artifact));
            }
            let y = entry(g, &real("rusted-relic", "Rusted Relic"), Zone::Graveyard);
            if c.id == 13120 {
                assert_eq!(g.object(y).unwrap().zone, Zone::Exile)
            } else {
                assert!(g.current_is_creature(y));
                assert!(
                    g.object_has_ability(y, &StaticAbility::haste())
                        || g.counter_count(y, PLUS) > 0
                )
            }
        }
    }
}
fn triad(c: &Case) {
    for n in [0, 8] {
        let g = &mut game();
        seed(g, Zone::Graveyard, n);
        if c.id == 67626 {
            for z in [
                Zone::Hand,
                Zone::Stack,
                Zone::Exile,
                Zone::Library,
                Zone::Graveyard,
            ] {
                let id = g.create_object_from_definition(&c.def, A, z);
                assert!(g.current_is_creature(id) && g.current_has_subtype(id, Subtype::God));
            }
        }
        let x = put(g, &c.def);
        assert_eq!(g.current_is_creature(x), n == 8);
        if matches!(c.id, 67624 | 67625) {
            seed(g, Zone::Library, 1);
            g.remove_summoning_sickness(x);
            let actions = ironsmith::compute_legal_actions(g, A).unwrap();
            assert!(
                !actions
                    .iter()
                    .any(|a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==x))
            );
            let a = actions
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
                .unwrap();
            super::myriad::act(g, A, a, &mut Aim(vec![Target::Player(B)])).unwrap();
            assert_eq!(g.stack.len(), 1);
            assert!(g.is_tapped(x));
            assert_eq!(g.player(A).unwrap().graveyard.len(), n + 1);
            assert_eq!(g.player(B).unwrap().mana_pool.total(), 0);
            resolve(g);
            assert_eq!(g.player(B).unwrap().mana_pool.total(), 1);
        } else {
            if c.id == 67623 {
                change(g, x, Modification::RemoveAllAbilities);
                assert!(!g.object_has_ability(x, &StaticAbility::flying()));
            }
            if n == 0 {
                seed(g, Zone::Graveyard, 8);
            }
            refresh(g);
            assert!(g.current_is_creature(x));
            assert!(g.current_has_subtype(x, Subtype::God));
            let p = g.calculated_power(x).unwrap();
            g.add_counters(x, PLUS, 2).unwrap();
            while g.player(A).unwrap().graveyard.len() >= 8 {
                let id = g.player(A).unwrap().graveyard[0];
                g.move_object_by_effect(id, Zone::Exile).unwrap();
            }
            refresh(g);
            assert!(!g.current_is_creature(x));
            assert!(g.current_has_supertype(x, Supertype::Legendary));
            assert!(g.object_has_card_type(x, Artifact));
            if c.id == 67622 {
                assert!(!g.current_has_subtype(x, Subtype::God));
            }
            assert_eq!(g.counter_count(x, PLUS), 2);
            seed(g, Zone::Graveyard, 1);
            refresh(g);
            assert_eq!(g.calculated_power(x), Some(p + 2));
        }
    }
}
fn combat(c: &Case) {
    use ironsmith::combat_state::{is_attacking, is_blocked, is_blocking};
    for block in [false, true] {
        let g = &mut game();
        let s = put(g, &c.def);
        let x = match c.id {
            67621 => {
                seed(g, Zone::Graveyard, 8);
                s
            }
            55337 => {
                put(g, &card(Artifact));
                put(g, &card(Artifact));
                s
            }
            6927 | 6928 => {
                let mut q = TriggerQueue::new();
                add_lore_counters_and_check_chapters(g, s, 2, &mut q).unwrap();
                drain(g, &mut q).unwrap();
                q.entries.retain(|e| {
                    e.ability
                        .trigger
                        .saga_chapters()
                        .is_some_and(|v| v.contains(&2))
                });
                assert_eq!(q.entries.len(), 1);
                stack(g, &mut q, &mut First).unwrap();
                resolve(g);
                *g.battlefield.iter().find(|&&i| i != s).unwrap()
            }
            _ => s,
        };
        refresh(g);
        assert!(g.current_is_creature(x));
        let opp = g.create_object_from_definition(&card(Creature), B, Zone::Battlefield);
        let mut state = CombatState::default();
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareBlockers);
        if block {
            g.turn.active_player = B;
            state.blockers.insert(opp, vec![x]);
            state.blocked_attackers.insert(opp);
        }
        state.attackers.push(AttackerInfo {
            creature: if block { opp } else { x },
            target: AttackTarget::Player(if block { A } else { B }),
        });
        g.combat = Some(state);
        let check = |g: &GameState, on: bool| {
            let t = g.combat.as_ref().unwrap();
            if block {
                assert!(is_blocked(t, opp));
                assert_eq!(is_blocking(t, x), on)
            } else {
                assert_eq!(is_attacking(t, x), on)
            }
        };
        check(g, true);
        let restore = match c.id {
            67621 => {
                let a = g.player(A).unwrap().graveyard[0];
                Some((
                    g.move_object_by_effect(a, Zone::Exile).unwrap(),
                    Zone::Graveyard,
                ))
            }
            55337 => {
                let a = *g.battlefield.iter().find(|&&v| v != x && v != opp).unwrap();
                Some((
                    g.move_object_by_effect(a, Zone::Exile).unwrap(),
                    Zone::Battlefield,
                ))
            }
            _ => {
                let spell = g.create_object_from_definition(
                    &real("ambush-viper", "Ambush Viper"),
                    B,
                    Zone::Stack,
                );
                g.push_to_stack(StackEntry::new(spell, B));
                let event = ironsmith::TriggerEvent::new_with_provenance(
                    SpellCastEvent::new(spell, B, Zone::Hand),
                    Default::default(),
                );
                let mut q = TriggerQueue::new();
                for e in ironsmith::check_triggers(g, &event)
                    .into_iter()
                    .filter(|e| e.source == x)
                {
                    q.add(e)
                }
                stack(g, &mut q, &mut First).unwrap();
                assert_eq!(g.stack.len(), 2);
                resolve(g);
                assert!(g.object_has_card_type(x, Artifact));
                if matches!(c.id, 6927 | 74761) {
                    for t in [Subtype::Alien, Subtype::Angel] {
                        assert!(!g.current_has_subtype(x, t));
                    }
                }
                None
            }
        };
        refresh(g);
        assert!(!g.current_is_creature(x));
        check(g, false);
        if let Some((a, z)) = restore {
            g.move_object_by_effect(a, z).unwrap();
            refresh(g);
            assert!(g.current_is_creature(x));
            check(g, false)
        } else {
            resolve(g);
            execute_cleanup_step(g);
            refresh(g);
            assert!(g.current_is_creature(x));
            for t in [Subtype::Alien, Subtype::Angel] {
                assert!(g.current_has_subtype(x, t));
            }
        }
    }
}
fn layers(c: &Case) {
    let g = &mut game();
    match c.id {
        70166 | 49609 => {
            let x = put(g, &god());
            let y = support(g, Blue, 4);
            refresh(g);
            assert!(g.current_is_creature(x));
            let s = g.create_object_from_definition(&c.def, B, Zone::Stack);
            g.push_to_stack(StackEntry::new(s, B).with_targets(vec![if c.id == 70166 {
                Target::Object(x)
            } else {
                Target::Player(A)
            }]));
            resolve(g);
            assert_eq!(
                (g.current_power(x), g.current_toughness(x)),
                (Some(1), Some(1))
            );
            for on in [true, false] {
                if !on {
                    g.move_object_by_effect(y, Zone::Exile).unwrap();
                    refresh(g);
                }
                assert_eq!(g.current_is_creature(x), on);
                assert_eq!(g.current_has_subtype(x, Subtype::Frog), on);
                assert!(g.current_has_supertype(x, Supertype::Legendary));
                assert!(g.object_has_card_type(x, Enchantment));
                assert_eq!(g.current_colors(x), Some(ColorSet::BLUE));
                assert!(g.current_abilities(x).unwrap().is_empty());
            }
        }
        29121 | 29122 => {
            let x = put(g, &c.def);
            assert!(!g.current_is_creature(x));
            activate(g, x, 0, vec![]);
            resolve(g);
            assert!(g.current_is_creature(x));
            assert!(g.object_has_ability(x, &StaticAbility::trample()));
            assert!(g.current_has_subtype(x, Subtype::Juggernaut));
            assert_eq!(g.current_power(x), Some(4));
        }
        60921 => {
            let s = put(g, &c.def);
            let x = put(g, &real("ornithopter", "Ornithopter"));
            activate(g, s, 0, vec![Target::Object(x)]);
            resolve(g);
            assert!(
                !g.current_is_creature(x)
                    && !g.object_has_card_type(x, Artifact)
                    && g.object_has_card_type(x, Enchantment)
            );
            assert!(g.current_abilities(x).unwrap().is_empty());
        }
        5922 => {
            let s = put(g, &c.def);
            let x = put(g, &card(Artifact));
            refresh(g);
            assert!(g.current_is_creature(x));
            g.add_counters(x, PLUS, 2).unwrap();
            g.move_object_by_effect(s, Zone::Exile).unwrap();
            refresh(g);
            assert!(!g.current_is_creature(x));
            assert_eq!(g.counter_count(x, PLUS), 2);
        }
        _ => {
            let x = put(g, &c.def);
            assert!(!g.current_is_creature(x));
            let base = g.object(x).unwrap().power().unwrap();
            if c.id == 58033 {
                g.add_counters(x, PLUS, 2).unwrap();
            }
            change(g, x, Modification::AddCardTypes(vec![Creature]));
            if c.id == 71628 {
                g.add_counters(x, PLUS, 2).unwrap();
            }
            assert_eq!(g.current_power(x), Some(base + 2));
            execute_cleanup_step(g);
            refresh(g);
            assert!(!g.current_is_creature(x));
            assert_eq!(g.counter_count(x, PLUS), 2);
        }
    }
}
fn depart(c: &Case) {
    for printed in [false, true] {
        for z in [Zone::Graveyard, Zone::Exile] {
            let g = &mut game();
            let s = put(g, &c.def);
            let t = if printed { Creature } else { Artifact };
            let x = g.create_object_from_definition(
                &card(t),
                if c.id == 11160 { B } else { A },
                Zone::Battlefield,
            );
            if !printed {
                change(g, x, Modification::AddCardTypes(vec![Creature]));
            }
            assert!(g.current_is_creature(x));
            let ctr = if c.id == 11160 {
                CounterType::Bounty
            } else {
                CounterType::Named("coin".into())
            };
            g.add_counters(x, ctr, 1).unwrap();
            if printed {
                change(g, x, Modification::SetCardTypes(vec![Artifact]));
                assert!(!g.current_is_creature(x));
                assert!(queue(g, s).entries.is_empty());
            }
            assert_eq!(g.counter_count(x, ctr), 1);
            if c.id == 4127 && z == Zone::Exile {
                let src = g.new_object_id();
                g.push_to_stack(StackEntry::ability(
                    src,
                    A,
                    vec![Effect::exile(ChooseSpec::SpecificObject(x))],
                ));
                resolve(g);
                assert_eq!(g.exile.len(), 1);
            } else {
                g.move_object_by_effect(x, z).unwrap();
            }
            let expected = match c.id {
                61041 => printed && z == Zone::Graveyard,
                11160 => z == Zone::Graveyard,
                _ => !printed,
            };
            assert_eq!(
                queue(g, s).entries.len(),
                usize::from(expected),
                "printed creature {printed} destination {z:?}"
            );
        }
    }
}
fn grant(c: &Case) {
    let g = &mut game();
    let x = put(g, &god());
    let a = support(g, Blue, 4);
    refresh(g);
    assert!(g.current_is_creature(x));
    if c.id == 8367 {
        seed(g, Zone::Library, 10);
        let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(spell, A));
    } else {
        let s = put(g, &c.def);
        if c.id == 59026 {
            g.add_counters(x, PLUS, 1).unwrap();
        }
        activate(g, s, usize::from(c.id == 3084), vec![Target::Object(x)]);
    }
    resolve(g);
    if c.id == 59026 {
        g.remove_counters(x, PLUS, 1, None, None).unwrap();
    }
    for step in 0..3 {
        if step == 1 {
            g.move_object_by_effect(a, Zone::Exile).unwrap();
        }
        if step == 2 {
            support(g, Blue, 4);
        }
        refresh(g);
        assert_eq!(g.current_is_creature(x), step != 1);
        if c.id == 59026 {
            assert!(g.object_has_ability(x, &StaticAbility::trample()));
            assert!(g.object_has_ability(x, &StaticAbility::lifelink()));
        } else {
            let t = if c.id == 3084 {
                Subtype::Angel
            } else {
                Subtype::Phyrexian
            };
            assert_eq!(g.current_has_subtype(x, t), step != 1);
        }
    }
}
fn aura(c: &Case) {
    for special in [false, true] {
        let g = &mut game();
        let mut d = card(Creature);
        d.card.card_types.push(Artifact);
        let x = put(g, &d);
        change(g, x, Modification::SetColors(ColorSet::RED));
        let s = put(g, &c.def);
        let key = g.object(s).unwrap().stable_id;
        assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
        refresh(g);
        check_and_apply_sbas(g, &mut TriggerQueue::new()).unwrap();
        assert!(g.battlefield.contains(&s));
        if c.id == 75492 {
            activate(g, s, 0, vec![]);
        }
        match (c.id, special) {
            (20642, true) => change(g, x, Modification::SetColors(ColorSet::BLUE)),
            (17800, true) => change(g, x, Modification::SetCardTypes(vec![Creature])),
            (75492, true) => {
                g.move_object_by_effect(x, Zone::Exile).unwrap();
            }
            _ => change(g, x, Modification::SetCardTypes(vec![Artifact])),
        }
        check_and_apply_sbas(g, &mut TriggerQueue::new()).unwrap();
        let grave = g.find_object_by_stable_id(key).unwrap();
        assert!(g.player(A).unwrap().graveyard.contains(&grave));
        if c.id == 75492 {
            resolve(g);
            assert!(g.player(A).unwrap().graveyard.contains(&grave));
        }
    }
}
fn devotion(c: &Case) {
    for yes in [false, true] {
        let g = &mut game();
        if c.id == 41037 {
            let x = g.create_object_from_definition(&c.def, A, Zone::Hand);
            support(g, Black, if yes { 9 } else { 3 });
            let o = g.object(x).unwrap();
            let base = o.mana_cost_owned().unwrap();
            let cost = ironsmith::decision::calculate_effective_mana_cost(g, A, o, &base);
            assert_eq!(cost.generic_mana_total(), if yes { 0 } else { 3 });
            assert_eq!(cost.reduce_generic(8), ManaCost::from_symbols(vec![Black]));
            continue;
        }
        let s = entry(g, &c.def, Zone::Hand);
        let mut q = queue(g, s);
        let (pip, col) = match c.id {
            11836 | 11844 => (Red, Color::Red),
            15630 | 20107 | 40851 => (White, Color::White),
            _ => (Black, Color::Black),
        };
        if matches!(c.id, 11844 | 28831 | 15630 | 40851) {
            let n = g.devotion_to_color(A, col);
            let is_battle = c.id == 15630 || yes && c.id != 40851;
            let d = CardDefinitionBuilder::new(CardId::new(), "Devotion")
                .mana_cost(ManaCost::from_symbols(vec![pip, pip]));
            let d = if is_battle {
                d.card_types(vec![Battle])
                    .subtypes(vec![Subtype::Siege])
                    .defense(5)
            } else {
                d.card_types(vec![Enchantment])
                    .subtypes(vec![Subtype::Aura])
            }
            .build();
            let p = if !yes && matches!(c.id, 15630 | 40851) {
                B
            } else {
                A
            };
            let opp = if p == A { B } else { A };
            let a = g.create_object_from_definition(&d, p, Zone::Battlefield);
            if is_battle {
                assert!(g.set_battle_protector(a, opp));
            } else {
                let x = g.create_object_from_definition(&card(Creature), opp, Zone::Battlefield);
                assert!(g.attach_object_to_target(a, AttachmentTarget::Object(x)));
            }
            refresh(g);
            assert_eq!(g.devotion_to_color(A, col), n + if p == A { 2 } else { 0 });
            if c.id == 15630 {
                assert_eq!(g.current_toughness(s), Some(if yes { 4 } else { 2 }));
            }
            if matches!(c.id, 11844 | 28831 | 40851) {
                assert_eq!(g.devotion_to_color(B, col), if p == B { 2 } else { 0 });
            }
            continue;
        }
        match c.id {
            20107 => {
                let x = creature(g, "Soldier", 2, 2);
                let own = g.devotion_to_color(A, Color::White) as i32;
                activate(g, s, 2, vec![]);
                let a = support(g, White, 3);
                if !yes {
                    g.move_object_by_effect(a, Zone::Exile).unwrap();
                }
                resolve(g);
                if yes {
                    g.move_object_by_effect(a, Zone::Exile).unwrap();
                }
                refresh(g);
                assert_eq!(g.current_power(x), Some(2 + own + if yes { 3 } else { 0 }));
                assert!(g.object_has_ability(x, &StaticAbility::flying()));
            }
            48773 => {
                let a = support(g, Blue, 5);
                refresh(g);
                assert!(g.current_is_creature(s));
                for _ in 0..12 {
                    g.create_object_from_definition(&card(Instant), B, Zone::Library);
                }
                g.tap(s);
                activate(g, s, 0, vec![Target::Player(B)]);
                g.move_object_by_effect(a, Zone::Exile).unwrap();
                refresh(g);
                assert!(!g.current_is_creature(s));
                if yes {
                    g.move_object_by_effect(s, Zone::Exile).unwrap();
                }
                resolve(g);
                assert_eq!(g.player(B).unwrap().library.len(), 12);
            }
            43147 => {
                let x = creature(g, "First", 1, 1);
                let y = creature(g, "Second", 1, 1);
                let a = support(g, Black, 1);
                let targets = vec![Target::Object(x), Target::Object(y)];
                stack(g, &mut q, &mut Aim(targets.clone())).unwrap();
                assert_eq!(g.stack[0].targets, targets);
                g.move_object_by_effect(a, Zone::Exile).unwrap();
                if yes {
                    g.move_object_by_effect(s, Zone::Exile).unwrap();
                }
                resolve(g);
                for id in [x, y] {
                    assert!(g.object_has_ability(id, &StaticAbility::haste()));
                }
            }
            _ => {
                assert_eq!(q.entries.len(), 1);
                stack(g, &mut q, &mut First).unwrap();
                match c.id {
                    66425 => {
                        if !yes {
                            seed(g, Zone::Library, 3);
                        }
                        let before = g.player(A).unwrap().library.clone();
                        g.move_object_by_effect(s, Zone::Exile).unwrap();
                        resolve(g);
                        assert_eq!(g.player(A).unwrap().library, before);
                        assert_eq!(g.player(B).unwrap().has_lost, yes);
                    }
                    11836 => {
                        seed(g, Zone::Library, 8);
                        g.create_object_from_definition(&card(Artifact), A, Zone::Hand);
                        support(g, Red, 2);
                        if !yes {
                            g.move_object_by_effect(s, Zone::Exile).unwrap();
                        }
                        let n = g.devotion_to_color(A, Color::Red);
                        resolve_stack_entry_with(g, &mut Aim(vec![]))
                            .unwrap()
                            .expect_complete();
                        assert_eq!(g.player(A).unwrap().hand.len(), n as usize);
                        assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
                        assert_eq!(g.exile.len(), usize::from(!yes));
                    }
                    28828 => {
                        support(g, Black, 2);
                        let n = g.devotion_to_color(A, Color::Black);
                        if !yes {
                            g.move_object_by_effect(s, Zone::Exile).unwrap();
                        }
                        let d = CardDefinitionBuilder::new(CardId::new(), "Prize")
                            .card_types(vec![Artifact])
                            .mana_cost(ManaCost::from_generic(n as u32))
                            .build();
                        g.create_object_from_definition(&d, A, Zone::Library);
                        resolve(g);
                        assert_eq!(g.player(A).unwrap().hand.len(), usize::from(yes));
                        assert_eq!(g.player(A).unwrap().life, 17);
                    }
                    _ => unreachable!(),
                }
            }
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "enter" => enter(c),
        "triad" => triad(c),
        "combat" => combat(c),
        "layers" => layers(c),
        "depart" => depart(c),
        "grant" => grant(c),
        "aura" => aura(c),
        "devotion" => devotion(c),
        _ => unreachable!(),
    }
}
