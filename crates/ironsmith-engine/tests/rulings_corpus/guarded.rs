//! Compare legal targeting, resolution, damage prevention and blocking.
//! Target discovery applies the source's color, type, zone and controller.
use super::*;
use ironsmith::{
    Ability, AbilityKind,
    CardType::*,
    ChooseSpec, Color, ColorSet, DecisionMaker, Effect, EffectContext, EffectExecutor, ManaCost,
    StackEntry, StaticAbility, Subtype, Supertype, Target, TriggerQueue, Until,
    ability::ProtectionFrom,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, ColorsContext, SelectOptionsContext, TargetsContext},
    effects::DealDamageEffect,
    game_loop::{
        compute_legal_targets, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    rules::state_based::apply_state_based_actions_with,
};
struct Pick(Option<ObjectId>, &'static str);
impl DecisionMaker for Pick {
    fn decide_objects(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|o| o.legal)
            .take(c.min.max(1))
            .map(|o| o.id)
            .collect()
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_colors(&mut self, _: &GameState, c: &ColorsContext) -> Vec<Color> {
        vec![Color::White; c.count as usize]
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if !self.1.is_empty() {
            if let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.description.to_ascii_lowercase().contains(self.1))
            {
                return vec![o.index];
            }
        }
        First.decide_options(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(x) = self.0 {
            if c.requirements
                .iter()
                .any(|r| r.legal_targets.contains(&Target::Object(x)))
            {
                return vec![Target::Object(x)];
            }
        }
        First.decide_targets(g, c)
    }
}
fn named(route: &str, name: &str) -> CardDefinition {
    subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn body() -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(2, 10))
}
fn unit(g: &mut GameState, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(&body().build(), p, Zone::Battlefield)
}
fn card(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, A, Zone::Battlefield)
}
fn refresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap();
    g.update_cant_effects();
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    refresh(g)
}
fn grant(g: &mut GameState, x: ObjectId, a: StaticAbility) {
    change(g, x, Modification::AddAbility(a));
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    refresh(g);
}
fn play(g: &mut GameState, e: StackEntry, choice: &'static str) {
    g.push_to_stack(e);
    resolve_stack_entry_with(g, &mut Pick(None, choice))
        .unwrap()
        .expect_complete();
    refresh(g);
}
fn cast(g: &mut GameState, d: &CardDefinition, x: Option<ObjectId>, choice: &'static str) {
    let s = g.create_object_from_definition(d, A, Zone::Stack);
    let mut e = StackEntry::new(s, A).with_targets(x.map(Target::Object).into_iter().collect());
    if d.card.name == "Display of Dominance" {
        e = e.with_chosen_modes(Some(vec![1]));
    }
    play(g, e, choice);
}
fn activate(g: &mut GameState, s: ObjectId, last: bool, x: Option<ObjectId>, choice: &'static str) {
    let abs = g.current_abilities(s).unwrap();
    let mut a = abs.iter().enumerate().filter_map(|(i, a)| match &a.kind {
        AbilityKind::Activated(t) => Some((i, t.effects.clone())),
        _ => None,
    });
    let (i, p) = if last { a.last() } else { a.next() }.unwrap();
    let o = g.object(s).unwrap();
    let entry = StackEntry::ability(s, A, p)
        .with_source_info(o.stable_id, o.name.to_string())
        .with_ability_index(i)
        .with_targets(x.map(Target::Object).into_iter().collect());
    play(g, entry, choice);
}
fn probe(g: &mut GameState, p: PlayerId, cs: ColorSet, ty: CardType) -> ObjectId {
    let d = body().card_types(vec![ty]).color_indicator(cs).build();
    g.create_object_from_definition(
        &d,
        p,
        if matches!(ty, Instant | Sorcery) {
            Zone::Stack
        } else {
            Zone::Battlefield
        },
    )
}
fn legal(g: &GameState, s: ObjectId, x: ObjectId) -> bool {
    compute_legal_targets(
        g,
        &ChooseSpec::target_permanent(),
        g.current_controller(s).unwrap(),
        Some(s),
    )
    .contains(&Target::Object(x))
}
fn can(g: &mut GameState, x: ObjectId, p: PlayerId, cs: ColorSet, ty: CardType) -> bool {
    let s = probe(g, p, cs, ty);
    refresh(g);
    legal(g, s, x)
}
fn hit(g: &mut GameState, s: ObjectId, x: ObjectId) -> u32 {
    let p = g.current_controller(s).unwrap();
    let before = g.damage_on(x);
    DealDamageEffect::new(1, ChooseSpec::SpecificObject(x))
        .execute(g, &mut EffectContext::new_default(s, p))
        .unwrap();
    g.damage_on(x) - before
}
fn test(g: &mut GameState, x: ObjectId, s: ObjectId, protected: bool) {
    refresh(g);
    assert_eq!(legal(g, s, x), !protected, "targetability");
    if g.current_card_types(s).unwrap().contains(&Creature)
        && g.object(s).unwrap().zone == Zone::Battlefield
    {
        assert_eq!(
            ironsmith::can_block(g.object(x).unwrap(), g.object(s).unwrap(), g),
            !protected,
            "blocking"
        );
    }
    let mut h = g.clone();
    assert_eq!(hit(&mut h, s, x), u32::from(!protected), "damage");
}
fn tap(g: &mut GameState, x: ObjectId, cs: ColorSet) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Tap")
        .card_types(vec![Instant])
        .color_indicator(cs)
        .with_spell_effect(vec![
            Effect::tap(ChooseSpec::target_creature()),
            Effect::gain_life(1),
        ])
        .build();
    let s = g.create_object_from_definition(&d, B, Zone::Stack);
    g.push_to_stack(StackEntry::new(s, B).with_targets(vec![Target::Object(x)]));
    s
}
fn copy_as(g: &mut GameState, id: ObjectId, other: ObjectId) {
    let e = Effect::new(ApplyContinuousEffect::new_runtime(
        EffectTarget::Specific(id),
        RuntimeModification::CopyOf {
            source: ChooseSpec::SpecificObject(other),
            preserve_source_abilities: false,
            name_override: None,
            name_override_surface: None,
            add_supertypes: vec![],
            copy_exception_surface: None,
        },
        Until::EndOfTurn,
    ));
    g.push_to_stack(StackEntry::ability(id, A, vec![e]));
    resolve(g);
    assert_eq!(g.current_name(id), g.current_name(other));
}
fn stage(g: &mut GameState, s: ObjectId, i: usize, targets: Vec<Target>) {
    let o = g.object(s).unwrap();
    let mut iter = o.abilities.iter().filter_map(|a| match &a.kind {
        AbilityKind::Triggered(t) => Some(t.effects.clone()),
        AbilityKind::Activated(t) => Some(t.effects.clone()),
        _ => None,
    });
    let p = if i == usize::MAX {
        iter.last()
    } else {
        iter.nth(i)
    }
    .unwrap();
    let mut assignments = Default::default();
    if !targets.is_empty() {
        let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            g,
            &p,
            A,
            Some(s),
            None,
        );
        for target in &targets {
            assert!(
                reqs.iter().any(|r| r.legal_targets.contains(target)),
                "expected legal target {target:?}"
            );
        }
        assignments = ironsmith::game_loop::build_target_assignments(&reqs, &targets, 0).unwrap();
    }
    let mut e = StackEntry::ability(s, A, p)
        .with_source_info(o.stable_id, o.name.to_string())
        .with_targets(targets);
    e.target_assignments = assignments;
    g.push_to_stack(e);
}
use ironsmith::{
    ObjectKind,
    effects::{ApplyContinuousEffect, RuntimeModification},
};
const BF: Zone = Zone::Battlefield;
const GY: Zone = Zone::Graveyard;
const U: ColorSet = ColorSet::BLUE;
const K: ColorSet = ColorSet::BLACK;
const R: ColorSet = ColorSet::RED;
fn enter(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let h = g.create_object_from_definition(d, A, Zone::Hand);
    let x = g.move_object_by_effect(h, BF).unwrap();
    refresh(g);
    x
}
fn trigger(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    assert!(!q.entries.is_empty(), "missing expected trigger");
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn player(g: &GameState, s: ObjectId, p: PlayerId) -> bool {
    compute_legal_targets(
        g,
        &ChooseSpec::target_player(),
        g.current_controller(s).unwrap(),
        Some(s),
    )
    .contains(&Target::Player(p))
}
fn cover(g: &mut GameState) {
    let s = probe(g, A, U, Instant);
    assert!(player(g, s, B));
    g.create_object_from_definition(&named("leyline-of-sanctity", "Leyline of Sanctity"), B, BF);
    refresh(g);
    assert!(!player(g, s, B));
}
fn display(c: &Case) {
    let g = &mut game();
    let x = unit(g, A);
    let other = unit(g, B);
    let aura = named("flight", "Flight");
    let a = g.create_object_from_definition(&aura, B, BF);
    assert!(g.attach_object_to_target(a, AttachmentTarget::Object(x)));
    let blue = tap(g, x, U);
    refresh(g);
    assert!(legal(g, blue, x));
    cast(g, &c.def, None, "");
    if c.id == 17386 {
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].object_id, blue);
        resolve(g);
        assert!(!g.is_tapped(x));
        assert_eq!(g.player(B).unwrap().life, 20);
        return;
    }
    if c.id == 17388 {
        apply_state_based_actions_with(g, &mut First).unwrap();
        assert_eq!(
            g.object(a).unwrap().attached_to,
            Some(AttachmentTarget::Object(x))
        );
        let s = g.create_object_from_definition(&aura, B, Zone::Stack);
        assert!(!legal(g, s, x));
        assert!(legal(g, s, other));
    }
    let late = unit(g, A);
    for target in [x, late] {
        for cs in [U, K, U.union(R), R] {
            assert!(can(g, target, A, cs, Instant));
            assert!(can(g, target, B, cs, Creature));
            assert!(can(g, other, B, cs, Instant));
            assert_eq!(can(g, target, B, cs, Instant), cs == R);
        }
    }
}
fn enter_resolving(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let h = g.create_object_from_definition(d, A, Zone::Hand);
    let key = g.object(h).unwrap().stable_id;
    let s = g.new_object_id();
    play(
        g,
        StackEntry::ability(
            s,
            A,
            vec![Effect::move_to_zone(
                ChooseSpec::SpecificObject(h),
                BF,
                false,
            )],
        ),
        "",
    );
    let id = g.find_object_by_stable_id(key).unwrap();
    assert!(g.battlefield.contains(&id));
    id
}
fn mask(c: &Case) {
    let seats = (0..6).map(PlayerId).collect::<Vec<_>>();
    let mut g = GameState::new((0..6).map(|n| format!("P{n}")).collect(), 20);
    g.set_teams(vec![seats[..3].to_vec(), seats[3..].to_vec()])
        .unwrap();
    let opponent = seats[5];
    if c.id == 32562 {
        g.enable_limited_range_of_influence(seats.clone(), vec![1; 6])
            .unwrap();
        assert!(g.player_is_within_range(A, B));
        assert!(!g.player_is_within_range(A, seats[2]));
    }
    let src = enter_resolving(&mut g, &c.def);
    trigger(&mut g);
    assert_eq!(g.stack.len(), 1);
    if c.id == 32560 {
        let w = unit(&mut g, A);
        copy_as(&mut g, src, w);
    }
    if matches!(c.id, 32560 | 32561) {
        g.move_object_by_effect(src, GY).unwrap();
    }
    resolve(&mut g);
    let mut owners = vec![];
    for &x in &g.battlefield {
        let o = g.object(x).unwrap();
        if o.kind != ObjectKind::Token {
            continue;
        }
        owners.push(g.current_controller(x).unwrap());
        if c.id == 32560 {
            assert_eq!(g.current_name(x).unwrap(), "Witness");
        } else {
            assert_eq!(g.current_name(x).unwrap(), "Imperial Mask");
            assert_eq!(g.current_card_types(x).unwrap(), vec![Enchantment]);
        }
    }
    owners.sort_by_key(|p| p.0);
    assert_eq!(
        owners,
        if c.id == 32562 {
            vec![B]
        } else {
            vec![B, seats[2]]
        }
    );
    if c.id == 32559 {
        let z = probe(&mut g, opponent, U, Instant);
        let team = probe(&mut g, B, U, Instant);
        assert!(player(&g, team, A));
        assert!(!player(&g, z, A));
        assert!(!player(&g, z, B));
        g.move_object_by_effect(src, GY).unwrap();
        refresh(&mut g);
        assert!(player(&g, z, A));
        assert!(!player(&g, z, B));
    }
}
fn shield(c: &Case) {
    let g = &mut game();
    if matches!(c.id, 29590 | 29592 | 29594 | 52546) {
        let x = if matches!(c.id, 29594 | 52546) {
            card(g, &c.def)
        } else {
            enter_resolving(g, &c.def)
        };
        if c.id == 52546 {
            change(g, x, Modification::AddCardTypes(vec![Creature]));
        }
        let n = g.chosen_number(x);
        if c.id == 29594 {
            assert!(n.is_none());
        } else if c.id != 52546 {
            assert!(matches!(n, Some(2..=4)));
        }
        for i in [0, 1, 2, 3, 4, 5, 8] {
            let d = body().mana_cost(ManaCost::from_generic(i)).build();
            let s = g.create_object_from_definition(&d, B, BF);
            let protected = if c.id == 52546 {
                i <= 3
            } else {
                n.is_some_and(|v| v as u32 != i as u32)
            };
            test(g, x, s, protected);
        }
        return;
    }
    if c.id == 31785 {
        let x = card(g, &c.def);
        let y = unit(g, A);
        let r =
            g.create_object_from_definition(&body().subtypes(vec![Subtype::Rat]).build(), B, BF);
        let w = unit(g, B);
        test(g, x, r, true);
        test(g, y, r, false);
        test(g, x, w, false);
        return;
    }
    let x = if c.id == 21026 {
        card(g, &body().card_types(vec![Planeswalker]).build())
    } else {
        unit(g, A)
    };
    g.create_object_from_definition(&body().build(), A, Zone::Library);
    match c.id {
        194 => {
            card(g, &c.def);
        }
        13585 => cast(g, &c.def, Some(x), ""),
        29160 => {
            let s = enter_resolving(g, &c.def);
            assert_eq!(g.secret_chosen_player(s, A), Some(B));
            g.turn.priority_player = Some(A);
            let action = ironsmith::compute_legal_actions(g, A)
                .unwrap()
                .into_iter()
                .find(
                    |a| matches!(a,ironsmith::LegalAction::ActivateAbility{source,..}if *source==s),
                )
                .unwrap();
            super::myriad::act(g, A, action, &mut Pick(Some(x), "")).unwrap();
            assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(x)]);
            resolve(g);
        }
        21026 => {
            let s = card(g, &c.def);
            stage(g, s, 0, vec![Target::Player(B)]);
            resolve(g);
        }
        _ => unreachable!(),
    }
    let friend = unit(g, A);
    let foe = unit(g, B);
    refresh(g);
    if c.id != 194 {
        test(g, x, foe, true);
        assert!(legal(g, friend, x));
        let dead = g.create_object_from_definition(&body().build(), B, GY);
        DealDamageEffect::new(1, ChooseSpec::SpecificObject(x))
            .execute(g, &mut EffectContext::new_default(dead, B))
            .unwrap();
        assert_eq!(g.damage_on(x), 0);
    }
    if c.id != 13585 {
        assert!(!player(g, foe, A));
        assert!(player(g, friend, A));
        for zone in [BF, GY] {
            let s = g.create_object_from_definition(&body().build(), B, zone);
            DealDamageEffect::new(1, ChooseSpec::SpecificPlayer(A))
                .execute(g, &mut EffectContext::new_default(s, B))
                .unwrap();
            assert_eq!(g.player(A).unwrap().life, 20);
        }
    }
}
fn illegal(c: &Case) {
    let g = &mut game();
    for p in [A, B] {
        for _ in 0..5 {
            g.create_object_from_definition(&body().build(), p, Zone::Library);
        }
        g.create_object_from_definition(&body().build(), p, Zone::Hand);
    }
    let s =
        g.create_object_from_definition(&c.def, A, if c.id == 54244 { Zone::Stack } else { BF });
    let ts = vec![Target::Player(B)];
    assert!(player(g, s, B));
    match c.id {
        54244 => g.push_to_stack(StackEntry::new(s, A).with_targets(ts)),
        70833 => {
            g.move_object_by_effect(s, GY).unwrap();
            trigger(g);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].targets.len(), 1);
            g.stack[0].targets = ts;
        }
        _ => stage(
            g,
            s,
            if matches!(c.id, 3427 | 73506) {
                usize::MAX
            } else {
                0
            },
            ts,
        ),
    }
    cover(g);
    let before = g.battlefield.clone();
    resolve(g);
    assert_eq!(g.battlefield, before, "token or zone change");
    for p in [A, B] {
        let o = g.player(p).unwrap();
        assert_eq!(o.life, 20);
        assert_eq!(o.hand.len(), 1);
        assert_eq!(o.library.len(), 5);
    }
    if !matches!(c.id, 54244 | 70833) {
        assert_eq!(g.current_controller(s), Some(A));
        if matches!(c.id, 12543 | 3427 | 76410) {
            assert!(g.object(s).unwrap().counters.is_empty());
        }
    }
}
fn grave(c: &Case) {
    let g = &mut game();
    let y = unit(g, B);
    grant(g, y, StaticAbility::hexproof());
    grant(g, y, StaticAbility::protection(ProtectionFrom::Color(K)));
    if c.id != 11451 {
        cover(g);
    }
    if matches!(c.id, 1114 | 40727) {
        let own = g.create_object_from_definition(&body().build(), A, GY);
        let x = enter(g, &c.def);
        trigger(g);
        if c.id == 1114 {
            assert_eq!(g.stack[0].targets, vec![Target::Player(A)]);
            resolve(g);
            assert!(g.player(A).unwrap().graveyard.is_empty());
            assert!(g.object(own).is_none());
            assert_eq!(g.exile.len(), 1);
        } else {
            assert!(g.stack.is_empty());
            assert_eq!(g.counter_count(x, CounterType::MinusOneMinusOne), 0);
        }
        return;
    }
    let s = card(g, &c.def);
    let victim = match c.id {
        269 | 11451 => s,
        48996 => card(g, &body().card_types(vec![Artifact]).build()),
        _ => unit(g, A),
    };
    let dead = g.move_object_by_effect(victim, GY).unwrap();
    trigger(g);
    if matches!(c.id, 4104 | 48996) {
        assert!(g.stack.is_empty());
        assert!(g.player(A).unwrap().graveyard.contains(&dead));
        assert_eq!(g.player(B).unwrap().life, 20);
        return;
    }
    assert_eq!(g.stack.len(), 1);
    assert!(g.stack[0].targets.is_empty());
    resolve(g);
    if c.id == 11451 {
        assert_eq!(g.damage_on(y), 7);
    } else {
        assert!(!g.battlefield.contains(&y));
        assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
    }
}
fn timing(c: &Case) {
    let g = &mut game();
    match c.id {
        18709 => {
            let x = enter(g, &c.def);
            assert!(!can(g, x, B, R, Instant));
            g.turn.turn_number += 1;
            g.turn_store.turn_history.clear_for_new_turn();
            assert!(can(g, x, B, R, Instant));
        }
        35923 | 35924 | 47862 | 47863 => {
            let x = card(g, &c.def);
            let v = unit(g, B);
            assert!(!can(g, x, B, R, Instant));
            assert_eq!(hit(g, x, v), 1);
            assert!(
                can(g, x, B, R, Instant),
                "first post-damage target selection"
            );
            if matches!(c.id, 35923 | 47862) {
                let z = g.move_object_by_effect(x, Zone::Exile).unwrap();
                let y = g.move_object_by_effect(z, BF).unwrap();
                assert_ne!(x, y);
                assert!(!can(g, y, B, R, Instant));
            }
        }
        35930 => {
            for enchanted in [false, true] {
                let x = unit(g, A);
                let a = card(g, &named("flight", "Flight"));
                if enchanted {
                    assert!(g.attach_object_to_target(a, AttachmentTarget::Object(x)));
                }
                refresh(g);
                cast(g, &c.def, Some(x), "");
                if enchanted {
                    g.move_object_by_effect(a, GY).unwrap();
                } else {
                    assert!(g.attach_object_to_target(a, AttachmentTarget::Object(x)));
                }
                assert_eq!(can(g, x, B, U, Instant), !enchanted);
                assert_eq!(
                    g.object_has_ability(x, &StaticAbility::indestructible()),
                    enchanted
                );
                assert_eq!(g.calculated_power(x), Some(4));
            }
        }
        36244 => {
            let x = unit(g, B);
            grant(g, x, StaticAbility::hexproof());
            assert!(!can(g, x, A, K, Instant));
            let s = card(g, &c.def);
            assert!(can(g, x, A, K, Instant));
            stage(g, s, 0, vec![Target::Object(x)]);
            g.move_object_by_effect(s, GY).unwrap();
            refresh(g);
            assert!(!can(g, x, A, K, Instant));
            resolve(g);
            assert!(g.battlefield.contains(&x));
        }
        60372 => {
            let big = body().power_toughness(PowerToughness::fixed(5, 5)).build();
            let h = g.create_object_from_definition(&big, A, Zone::Hand);
            let key = g.object(h).unwrap().stable_id;
            let small = unit(g, A);
            let x = card(g, &big);
            let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
            play(
                g,
                StackEntry::new(s, A).with_chosen_modes(Some(vec![1, 2])),
                "",
            );
            let y = g.find_object_by_stable_id(key).unwrap();
            assert!(g.battlefield.contains(&y));
            let late = card(g, &big);
            for i in [small, x, y, late] {
                assert_eq!(can(g, i, B, K, Instant), i == small || i == late);
                assert_eq!(
                    g.object_has_ability(i, &StaticAbility::indestructible()),
                    i == x || i == y
                );
            }
        }
        66906 => {
            let s = card(g, &c.def);
            let d = body()
                .with_ability(Ability::static_ability(StaticAbility::hexproof()))
                .with_ability(Ability::static_ability(StaticAbility::indestructible()))
                .build();
            let x = g.create_object_from_definition(&d, B, BF);
            assert!(!can(g, x, A, U, Instant));
            activate(g, s, false, None, "");
            assert!(can(g, x, A, U, Instant));
            assert!(!g.object_has_ability(x, &StaticAbility::indestructible()));
            let y = g.create_object_from_definition(&d, B, BF);
            assert!(!can(g, y, A, U, Instant));
            assert!(g.object_has_ability(y, &StaticAbility::indestructible()));
            activate(g, s, false, None, "");
            assert!(can(g, y, A, U, Instant));
        }
        _ => unreachable!(),
    }
}

fn zones(c: &Case) {
    use ironsmith::game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes as reqs,
    };
    let g = &mut game();
    match c.id {
        2459 => {
            let d = body()
                .with_ability(Ability::static_ability(StaticAbility::shroud()))
                .build();
            let x = g.create_object_from_definition(&d, B, GY);
            let k = g.object(x).unwrap().stable_id;
            let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let a = g.object(s).unwrap().stable_id;
            g.object_mut(s).unwrap().ensure_aura_cast_spell_effect();
            let p = g.object(s).unwrap().spell_effect.as_deref().unwrap();
            let r = reqs(g, p, A, Some(s), None);
            assert!(r[0].legal_targets.contains(&Target::Object(x)));
            let mut e = StackEntry::new(s, A).with_targets(vec![Target::Object(x)]);
            e.target_assignments = build_target_assignments(&r, &e.targets, 0).unwrap();
            g.push_to_stack(e);
            resolve(g);
            trigger(g);
            resolve(g);
            let y = g.find_object_by_stable_id(k).unwrap();
            assert!(g.battlefield.contains(&y));
            let z = g.find_object_by_stable_id(a).unwrap();
            assert_eq!(
                g.object(z).unwrap().attached_to,
                Some(AttachmentTarget::Object(y))
            );
            assert!(!can(g, y, A, K, Instant));
        }
        9085 => {
            for who in [A, B] {
                let w = unit(g, who);
                let s = card(g, &c.def);
                stage(g, s, 0, vec![Target::Player(B), Target::Object(w)]);
                resolve(g);
                assert_eq!(g.damage_on(w), 3);
            }
            assert_eq!(g.player(B).unwrap().life, 14);
        }
        9909 | 14587 => {
            let ours = unit(g, A);
            let theirs = unit(g, B);
            let plain = unit(g, B);
            for x in [ours, theirs] {
                grant(
                    g,
                    x,
                    if c.id == 9909 {
                        StaticAbility::protection(ProtectionFrom::CardType(Creature))
                    } else {
                        StaticAbility::hexproof()
                    },
                );
            }
            let s = g.create_object_from_definition(&c.def, A, if c.id == 9909 { GY } else { BF });
            let p = c
                .def
                .abilities
                .iter()
                .find_map(|a| match &a.kind {
                    AbilityKind::Activated(a) => Some(&a.effects),
                    _ => None,
                })
                .unwrap();
            let r = reqs(g, p, A, Some(s), None);
            let targets = &r.last().unwrap().legal_targets;
            assert!(targets.contains(&Target::Object(plain)));
            assert!(!targets.contains(&Target::Object(theirs)));
            assert_eq!(targets.contains(&Target::Object(ours)), c.id == 14587);
        }
        36934 => {
            let x = unit(g, B);
            let y = unit(g, A);
            grant(g, x, StaticAbility::hexproof());
            let s = card(g, &c.def);
            stage(g, s, 1, vec![Target::Player(B)]);
            resolve(g);
            assert!(g.is_tapped(x));
            assert!(!g.is_tapped(y));
        }
        56967 | 56968 => {
            if c.id == 56968 {
                card(g, &named("solemnity", "Solemnity"));
            }
            let x = card(
                g,
                &body()
                    .subtypes(vec![Subtype::Cat])
                    .supertypes(vec![Supertype::Legendary])
                    .card_types(vec![Creature, Artifact])
                    .build(),
            );
            let s = card(g, &c.def);
            stage(g, s, 0, vec![Target::Object(x)]);
            resolve(g);
            assert_eq!(
                g.counter_count(x, CounterType::PlusOnePlusOne),
                u32::from(c.id == 56967)
            );
            assert!(g.current_has_subtype(x, Subtype::Cat));
            assert!(g.current_has_subtype(x, Subtype::Crab));
            assert!(g.current_card_types(x).unwrap().contains(&Artifact));
            assert!(
                g.current_supertypes(x)
                    .unwrap()
                    .contains(&Supertype::Legendary)
            );
            assert_eq!(g.current_colors(x), Some(U));
            assert!(!can(g, x, B, R, Instant));
        }
        59891 | 69027 => {
            let d = body().card_types(vec![Land]).build();
            let x = card(g, &d);
            let y = g.create_object_from_definition(&d, B, BF);
            let other = unit(g, B);
            if c.id == 59891 {
                g.create_object_from_definition(&d, A, Zone::Library);
                cast(g, &c.def, None, "");
            } else {
                card(g, &c.def);
            }
            for t in [x, y] {
                assert!(!can(g, t, B, U, Instant));
                assert_eq!(can(g, t, A, K, Instant), c.id == 69027);
                assert!(!g.object_has_ability(t, &StaticAbility::hexproof()));
            }
            assert!(can(g, other, B, U, Instant));
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "display" => display(c),
        "mask" => mask(c),
        "shield" => shield(c),
        "illegal" => illegal(c),
        "grave" => grave(c),
        "timing" => timing(c),
        "zones" => zones(c),
        _ => unreachable!(),
    }
}
