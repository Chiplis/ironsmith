//! Compare legal targeting, resolution, damage prevention and blocking.
//! Target discovery applies the source's color, type, zone and controller.
use super::*;
use ironsmith::{
    Ability, AbilityKind,
    CardType::*,
    ChooseSpec, Color, ColorSet, DecisionMaker, Effect, EffectContext, EffectExecutor, LegalAction,
    ManaCost, StackEntry, StaticAbility, Subtype, Supertype, Target, TriggerQueue, Until,
    ability::ProtectionFrom,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    cost::TotalCost,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, ColorsContext, SelectOptionsContext, TargetsContext},
    effects::DealDamageEffect,
    game_loop::{
        compute_legal_targets, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    rules::state_based::apply_state_based_actions_with,
    turn::execute_cleanup_step,
};
struct Pick(Option<ObjectId>, &'static str);
impl DecisionMaker for Pick {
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
fn equip(g: &mut GameState, d: &CardDefinition, x: ObjectId) -> ObjectId {
    let src = card(g, d);
    assert!(g.attach_object_to_target(src, AttachmentTarget::Object(x)));
    refresh(g);
    src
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
fn sba(g: &mut GameState) {
    apply_state_based_actions_with(g, &mut First).unwrap();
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
    if d.card.name == "Simic Charm" {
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
    if matches!(o.name.as_str(), "Cliffside Rescuer" | "Glaring Spotlight") {
        g.move_object_by_effect(s, Zone::Graveyard).unwrap();
    }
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
fn source(g: &mut GameState, cs: ColorSet) -> ObjectId {
    let d = body()
        .color_indicator(cs)
        .with_ability(Ability::static_ability(StaticAbility::flying()))
        .build();
    g.create_object_from_definition(&d, B, Zone::Battlefield)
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
fn stack_check(c: &Case) {
    let g = &mut game();
    let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(x, A));
    let s = probe(g, B, ColorSet::BLUE, Instant);
    assert!(
        compute_legal_targets(g, &ChooseSpec::target_spell(), B, Some(s))
            .contains(&Target::Object(x))
    );
    g.push_to_stack(StackEntry::ability(
        s,
        B,
        vec![Effect::counter(ChooseSpec::SpecificObject(x))],
    ));
    resolve(g);
    assert_eq!(g.stack.is_empty(), !matches!(c.id, 7469 | 48639));
}
fn veil(c: &Case) {
    if c.id != 4426 {
        for cs in [ColorSet::BLACK, ColorSet::BLUE, ColorSet::RED] {
            let g = &mut game();
            let protected = cs != ColorSet::RED;
            let x = unit(g, A);
            if c.id == 4427 {
                let pending = tap(g, x, cs);
                cast(g, &c.def, None, "");
                assert_eq!(g.stack.len(), 1);
                assert_eq!(g.stack[0].object_id, pending);
                resolve(g);
                assert_eq!(g.is_tapped(x), !protected);
                assert_eq!(g.player(B).unwrap().life, if protected { 20 } else { 21 });
                continue;
            }
            if c.id == 4428 {
                let aura = named("unholy-strength", "Unholy Strength");
                let existing = equip(g, &aura, x);
                let a = g.create_object_from_definition(&aura, B, Zone::Stack);
                assert!(legal(g, a, x));
                cast(g, &c.def, None, "");
                assert!(!legal(g, a, x));
                sba(g);
                assert!(g.battlefield.contains(&existing));
                return;
            }
            cast(g, &c.def, None, "");
            let late = unit(g, A);
            if matches!(c.id, 4423 | 4424) {
                for t in [x, late] {
                    assert_eq!(can(g, t, B, cs, Instant), !protected);
                    assert_eq!(can(g, t, A, cs, Sorcery), !protected);
                }
            }
            if c.id == 4425 {
                assert!(can(g, x, B, cs, Creature));
            }
            if matches!(c.id, 4422 | 4424 | 4425) {
                let ability = c.id == 4425;
                let mut h = g.clone();
                let s = h.create_object_from_definition(&body().build(), A, Zone::Stack);
                h.push_to_stack(StackEntry::new(s, A));
                let cancel = CardDefinitionBuilder::new(CardId::new(), "Cancel")
                    .card_types(vec![Instant])
                    .color_indicator(cs)
                    .with_spell_effect(vec![
                        Effect::counter(ChooseSpec::target_spell()),
                        Effect::gain_life(1),
                    ])
                    .build();
                let id = if ability {
                    probe(&mut h, B, cs, Creature)
                } else {
                    h.create_object_from_definition(&cancel, B, Zone::Stack)
                };
                assert!(
                    compute_legal_targets(&h, &ChooseSpec::target_spell(), B, Some(id))
                        .contains(&Target::Object(s))
                );
                let e = if ability {
                    StackEntry::ability(id, B, vec![Effect::counter(ChooseSpec::target_spell())])
                } else {
                    StackEntry::new(id, B)
                };
                h.push_to_stack(e.with_targets(vec![Target::Object(s)]));
                resolve(&mut h);
                assert_eq!(h.stack.len(), usize::from(protected && !ability));
                if !ability {
                    assert_eq!(h.player(B).unwrap().life, 21);
                }
            }
            execute_cleanup_step(g);
            assert!(can(g, x, B, cs, Instant));
        }
        return;
    }
    let g = &mut game();
    let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(s, A));
    let d = named("cancel", "Cancel");
    let id = g.create_object_from_definition(&d, B, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, B).with_targets(vec![Target::Object(s)]));
    resolve(g);
    assert!(g.stack.is_empty());
}
fn drain(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn hostile(g: &mut GameState, x: ObjectId) {
    refresh(g);
    let d = CardDefinitionBuilder::new(CardId::new(), "Stun")
        .card_types(vec![Instant])
        .mana_cost(ManaCost::from_generic(0))
        .with_spell_effect(vec![Effect::tap(ChooseSpec::target_creature())])
        .build();
    let id = g.create_object_from_definition(&d, B, Zone::Hand);
    g.turn.priority_player = Some(B);
    let a = ironsmith::compute_legal_actions(g, B)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        .unwrap();
    super::myriad::act(g, B, a, &mut Pick(Some(x), "")).unwrap();
    drain(g);
    assert_eq!(g.stack[0].targets, vec![Target::Object(x)]);
}
fn one() -> StaticAbility {
    StaticAbility::ward(TotalCost::mana(ManaCost::from_generic(1)))
}
fn ward(c: &Case) {
    let g = &mut game();
    let s = card(g, &c.def);
    let x = if matches!(c.id, 51419 | 56208 | 75529) {
        s
    } else {
        unit(g, A)
    };
    match c.id {
        10208 => {
            g.add_counters(x, CounterType::PlusOnePlusOne, 1).unwrap();
        }
        12158 => {
            g.set_as_commander(x, A);
        }
        51418 | 51419 => change(
            g,
            x,
            Modification::AddSubtypes(vec![Subtype::Beast, Subtype::Bird]),
        ),
        56205 | 56208 => change(
            g,
            x,
            Modification::AddSubtypes(vec![Subtype::Goblin, Subtype::Orc]),
        ),
        54311 => {
            grant(g, x, one());
            change(g, x, Modification::AddSubtypes(vec![Subtype::Dragon]));
        }
        75529 => change(g, x, Modification::AddCardTypes(vec![Artifact])),
        _ => unreachable!(),
    }
    hostile(g, x);
    assert_eq!(
        g.stack.len(),
        if matches!(c.id, 51419 | 54311 | 75529) {
            3
        } else {
            2
        }
    );
    if matches!(c.id, 10208 | 12158) {
        g.move_object_by_effect(s, Zone::Exile).unwrap();
    }
    if c.id != 75529 {
        resolve(g);
        assert!(!g.is_tapped(x));
        assert_eq!(g.stack.len(), usize::from(matches!(c.id, 54311 | 51419)));
    }
}
fn hexbody() -> CardDefinition {
    body()
        .with_ability(Ability::static_ability(StaticAbility::indestructible()))
        .with_ability(Ability::static_ability(StaticAbility::hexproof()))
        .build()
}
fn remove(c: &Case) {
    let g = &mut game();
    if (45848..=45850).contains(&c.id) {
        let x = unit(g, A);
        grant(g, x, one());
        if c.id != 45848 {
            grant(g, x, StaticAbility::hexproof());
        }
        let s = g.create_object_from_definition(&c.def, B, Zone::Battlefield);
        hostile(g, x);
        assert_eq!(g.stack.len(), 1);
        g.move_object_by_effect(s, Zone::Exile).unwrap();
        refresh(g);
        drain(g);
        assert_eq!(g.stack.len(), 1);
        resolve(g);
        assert_eq!(g.is_tapped(x), c.id == 45848);
        return;
    }
    let s = card(g, &c.def);
    let tower = (16788..=16790).contains(&c.id);
    let x = g.create_object_from_definition(&hexbody(), B, Zone::Battlefield);
    if c.id == 2984 {
        equip(g, &named("swiftfoot-boots", "Swiftfoot Boots"), x);
    }
    assert!(!can(g, x, A, ColorSet::BLACK, Instant));
    activate(g, s, c.id == 2984 || tower, None, "");
    assert!(can(g, x, A, ColorSet::BLACK, Instant));
    assert_eq!(g.object_has_ability(x, &StaticAbility::hexproof()), tower);
    if c.id == 2984 {
        execute_cleanup_step(g);
        assert!(!can(g, x, A, ColorSet::BLACK, Instant));
        return;
    }
    let y = g.create_object_from_definition(&hexbody(), B, Zone::Battlefield);
    assert_eq!(can(g, y, A, ColorSet::BLACK, Instant), tower);
    if tower {
        let k = g.create_object_from_definition(
            &named("knight-of-grace", "Knight of Grace"),
            B,
            Zone::Battlefield,
        );
        assert!(can(g, k, A, ColorSet::BLACK, Instant));
    } else {
        assert!(!g.object_has_ability(x, &StaticAbility::indestructible()));
        assert!(g.object_has_ability(y, &StaticAbility::indestructible()));
        grant(g, x, StaticAbility::hexproof());
        assert!(!can(g, x, A, ColorSet::BLACK, Instant));
        activate(g, s, false, None, "");
        assert!(can(g, y, A, ColorSet::BLACK, Instant));
    }
}
fn hex(c: &Case) {
    let g = &mut game();
    let s = card(g, &c.def);
    let x = if c.id == 65215 {
        let t = unit(g, A);
        activate(g, s, false, Some(t), "");
        t
    } else {
        s
    };
    for cs in [
        ColorSet::BLACK,
        ColorSet::WHITE,
        ColorSet::BLUE,
        ColorSet::GREEN,
        ColorSet::RED,
        ColorSet::COLORLESS,
    ] {
        let no = match c.id {
            65215 => cs != ColorSet::COLORLESS,
            37169 | 37170 => cs == ColorSet::WHITE,
            61989 => cs == ColorSet::BLUE,
            _ => cs == ColorSet::BLACK,
        };
        for ty in [Instant, Creature] {
            assert_eq!(can(g, x, B, cs, ty), !no);
            assert!(can(g, x, A, cs, ty));
        }
    }
    if matches!(c.id, 37167 | 37170) {
        let j = g.create_object_from_definition(
            &named("shadowspear", "Shadowspear"),
            B,
            Zone::Battlefield,
        );
        let p = g
            .current_abilities(j)
            .unwrap()
            .iter()
            .find_map(|a| match &a.kind {
                AbilityKind::Activated(v) => Some(v.effects.clone()),
                _ => None,
            })
            .unwrap();
        play(g, StackEntry::ability(j, B, p), "");
        for cs in [ColorSet::BLACK, ColorSet::WHITE] {
            assert!(can(g, x, B, cs, Instant))
        }
    }
}
fn grant_case(c: &Case) {
    let g = &mut game();
    let x = unit(g, A);
    tap(g, x, ColorSet::RED);
    match c.id {
        10408 | 13826 | 62389 => {
            let before = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let src = g.move_object_by_effect(before, Zone::Battlefield).unwrap();
            if c.id != 10408 {
                assert!(g.attach_object_to_target(src, AttachmentTarget::Object(x)));
            }
            refresh(g);
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(g, &mut q).unwrap();
            q.entries.retain(|t| t.source == src);
            put_triggers_on_stack_with_dm(g, &mut q, &mut Pick(Some(x), "")).unwrap();
            assert_eq!(g.stack.len(), 2);
            if c.id != 10408 {
                g.move_object_by_effect(src, Zone::Exile).unwrap();
            }
            resolve(g);
        }
        18401 => {
            cast(g, &c.faces[1], Some(x), "");
            assert_eq!(g.counter_count(x, CounterType::PlusOnePlusOne), 2);
        }
        27094 => {
            let s = card(g, &c.def);
            activate(g, s, true, None, "");
        }
        35370 | 38197 | 38198 | 59321 => {
            cast(g, &c.def, None, "");
            if c.id == 35370 {
                assert!(g.object_has_ability(x, &StaticAbility::indestructible()));
            }
            if matches!(c.id, 38197 | 38198) {
                let army = *g.battlefield.iter().find(|&&i| i != x).unwrap();
                assert_eq!(g.counter_count(army, CounterType::PlusOnePlusOne), 1);
                assert!(!can(g, army, B, ColorSet::RED, Instant));
            }
        }
        _ => cast(g, &c.def, Some(x), ""),
    }
    assert!(!can(g, x, B, ColorSet::RED, Instant));
    assert!(can(g, x, A, ColorSet::RED, Instant));
    resolve(g);
    assert!(!g.is_tapped(x));
    assert_eq!(g.player(B).unwrap().life, 20);
    let y = unit(g, A);
    assert!(can(g, y, B, ColorSet::RED, Instant));
    if c.id == 27094 {
        let z = unit(g, B);
        refresh(g);
        assert!(!ironsmith::can_block(
            g.object(y).unwrap(),
            g.object(z).unwrap(),
            g
        ));
    }
}
fn shroud(c: &Case) {
    let g = &mut game();
    let x = match c.id {
        28618 => {
            let x = card(g, &c.def);
            assert!(can(g, x, A, ColorSet::WHITE, Instant));
            let y = card(g, &c.def);
            assert!(!can(g, y, B, ColorSet::WHITE, Instant));
            x
        }
        19647 => {
            let lord = card(g, &c.def);
            let x = card(g, &named("prowess-of-the-fair", "Prowess of the Fair"));
            let y = unit(g, A);
            change(g, y, Modification::AddSubtypes(vec![Subtype::Elf]));
            assert!(!g.object_has_ability(x, &StaticAbility::landwalk(Subtype::Forest)));
            assert!(g.object_has_ability(y, &StaticAbility::landwalk(Subtype::Forest)));
            assert!(!can(g, y, B, ColorSet::WHITE, Instant));
            assert!(can(g, lord, B, ColorSet::WHITE, Instant));
            x
        }
        54523 => {
            let x = unit(g, A);
            let d = named("holy-strength", "Holy Strength");
            let a = equip(g, &d, x);
            equip(g, &c.def, x);
            sba(g);
            assert!(g.battlefield.contains(&a));
            let b = g.create_object_from_definition(&d, A, Zone::Stack);
            assert!(!legal(g, b, x));
            equip(g, &d, x);
            x
        }
        _ => {
            let x = card(g, &c.def);
            tap(g, x, ColorSet::BLUE);
            activate(g, x, true, None, "");
            resolve(g);
            assert!(!g.is_tapped(x));
            assert_eq!(g.player(B).unwrap().life, 20);
            x
        }
    };
    for p in [A, B] {
        assert!(!can(g, x, p, ColorSet::WHITE, Instant));
    }
}
fn host(c: &Case) {
    let g = &mut game();
    if c.id == 41861 {
        let x = card(g, &c.def);
        assert!(can(g, x, B, ColorSet::RED, Instant));
        let y = unit(g, A);
        change(g, y, Modification::AddSubtypes(vec![Subtype::Illusion]));
        assert!(!can(g, x, B, ColorSet::RED, Instant));
        g.move_object_by_effect(y, Zone::Exile).unwrap();
        assert!(can(g, x, B, ColorSet::RED, Instant));
        return;
    }
    let x = g.create_object_from_definition(
        &body().supertypes(vec![Supertype::Legendary]).build(),
        B,
        Zone::Battlefield,
    );
    equip(g, &c.def, x);
    assert!(can(g, x, B, ColorSet::RED, Instant));
    assert!(!can(g, x, A, ColorSet::RED, Instant));
    if c.id == 14628 {
        for _ in 0..2 {
            g.create_object_from_definition(&body().build(), A, Zone::Library);
        }
        g.move_object_by_effect(x, Zone::Exile).unwrap();
        drain(g);
        assert_eq!(g.stack.len(), 1);
        resolve(g);
        assert_eq!(g.player(A).unwrap().hand.len(), 2);
        assert!(g.player(B).unwrap().hand.is_empty());
    }
}
fn players(c: &Case) {
    let g = &mut game();
    let x = if c.id == 69970 {
        let s = card(g, &c.def);
        g.set_chosen_player(s, B);
        s
    } else {
        let x = unit(g, A);
        if c.id == 14303 {
            cast(g, &c.def, Some(x), "");
        } else {
            let s = card(g, &c.def);
            activate(g, s, false, Some(x), "");
        }
        x
    };
    for &swap in if c.id == 11807 {
        &[false][..]
    } else {
        &[false, true][..]
    } {
        if swap {
            g.set_current_controller(x, B).unwrap();
        }
        for p in [A, B] {
            for ty in [Creature, Instant] {
                let s = probe(g, p, ColorSet::RED, ty);
                refresh(g);
                let protected = if c.id == 14303 {
                    ty == Creature && (p == B) != swap
                } else {
                    p == B
                };
                assert_eq!(
                    legal(g, s, x),
                    !protected,
                    "swap={swap}, controller={p:?}, type={ty:?}"
                );
                assert_eq!(hit(&mut g.clone(), s, x), u32::from(!protected));
            }
            if c.id != 14303 {
                let s = g.create_object_from_definition(&body().build(), p, Zone::Graveyard);
                assert_eq!(
                    compute_legal_targets(g, &ChooseSpec::target_permanent(), p, Some(s))
                        .contains(&Target::Object(x)),
                    p == A
                );
            }
        }
    }
}
fn quality(c: &Case) {
    let g = &mut game();
    let x = if c.id == 31315 {
        let x = unit(g, A);
        equip(g, &c.def, x);
        x
    } else {
        card(g, &c.def)
    };
    let s = source(g, ColorSet::RED);
    if matches!(c.id, 31315 | 66288) {
        test(g, x, s, true);
        let z = probe(g, B, ColorSet::RED, Instant);
        test(g, x, z, false);
        let hand = g.create_object_from_definition(&body().build(), B, Zone::Hand);
        assert!(!legal(g, hand, x));
        return;
    }
    if matches!(c.id, 4725 | 4727) {
        equip(g, &named("holy-strength", "Holy Strength"), s);
        test(g, x, s, false);
        change(g, s, Modification::AddCardTypes(vec![Enchantment]));
        test(g, x, s, true);
        let a = g.create_object_from_definition(
            &named("holy-strength", "Holy Strength"),
            B,
            Zone::Stack,
        );
        assert!(!legal(g, a, x));
        return;
    }
    test(g, x, s, false);
    let kinds = match c.id {
        5102 => vec![Subtype::Demon, Subtype::Dragon],
        22635 => vec![Subtype::Cleric],
        59099 => vec![Subtype::God],
        76381 => vec![Subtype::Human],
        _ => unreachable!(),
    };
    for k in kinds {
        let j = source(g, ColorSet::RED);
        change(g, j, Modification::AddSubtypes(vec![k]));
        test(g, x, j, true);
    }
    if c.id == 59099 {
        let j = g.create_object_from_definition(
            &named("thassa-god-of-the-sea", "Thassa, God of the Sea"),
            B,
            Zone::Battlefield,
        );
        test(g, x, j, false);
    }
    if c.id == 76381 {
        let j = probe(g, B, ColorSet::RED, Planeswalker);
        test(g, x, j, false);
    }
}
const COLORS: [ColorSet; 6] = [
    ColorSet::WHITE,
    ColorSet::BLUE,
    ColorSet::RED,
    ColorSet::GREEN,
    ColorSet::BLACK,
    ColorSet::COLORLESS,
];
fn colored(c: &Case) {
    let g = &mut game();
    if c.id == 19212 {
        card(g, &c.def);
        let x = unit(g, A);
        for cs in COLORS {
            assert!(can(g, x, B, cs, Instant));
        }
        change(g, x, Modification::SetColors(ColorSet::RED));
        assert!(!can(g, x, B, ColorSet::RED, Instant));
        return;
    }
    if matches!(c.id, 23017 | 23018) {
        card(g, &c.def);
        let x = unit(g, A);
        let y = unit(g, B);
        for t in [x, y] {
            assert!(!can(g, t, B, ColorSet::BLUE, Instant));
        }
        let z = card(g, &body().mana_cost(ManaCost::from_generic(4)).build());
        for t in [x, y] {
            assert!(can(g, t, B, ColorSet::BLUE, Instant));
        }
        assert!(!can(g, z, A, ColorSet::RED, Instant));
        return;
    }
    let x = match c.id {
        64703 | 64705 => {
            let x = unit(g, A);
            equip(g, &c.def, x);
            x
        }
        72839 => {
            card(g, &c.def);
            let x = unit(g, A);
            g.set_as_commander(x, A);
            x
        }
        21494 => {
            let x = card(g, &c.def);
            probe(g, A, ColorSet::COLORLESS, Artifact);
            assert!(can(g, x, B, ColorSet::RED, Instant));
            probe(g, A, ColorSet::COLORLESS, Artifact);
            x
        }
        _ => card(g, &c.def),
    };
    for cs in COLORS {
        let no = match c.id {
            64703 => cs == ColorSet::BLACK || cs == ColorSet::RED,
            64705 => cs == ColorSet::WHITE || cs == ColorSet::BLUE,
            72839 => true,
            _ => cs != ColorSet::COLORLESS,
        };
        let s = source(g, cs);
        test(g, x, s, no);
        assert_eq!(can(g, x, B, cs, Instant), !no);
    }
}
fn spell(c: &Case) {
    let g = &mut game();
    let x = if c.id == 64716 {
        let x = unit(g, A);
        equip(g, &c.def, x);
        x
    } else {
        card(g, &c.def)
    };
    if matches!(c.id, 30821 | 30822) {
        g.add_counters(x, CounterType::Level, if c.id == 30821 { 8 } else { 3 })
            .unwrap();
    }
    for ty in [Instant, Sorcery, Creature] {
        let s = if ty == Creature {
            source(g, ColorSet::RED)
        } else {
            probe(g, B, ColorSet::RED, ty)
        };
        let no = ty == Instant || c.id == 30821 || (c.id == 64716 && ty == Sorcery);
        test(g, x, s, no);
        let h =
            g.create_object_from_definition(&body().card_types(vec![ty]).build(), B, Zone::Hand);
        assert_eq!(legal(g, h, x), !no);
    }
}
fn aura(c: &Case) {
    let g = &mut game();
    let x = unit(g, A);
    let d = named("holy-strength", "Holy Strength");
    let a = equip(g, &d, x);
    let b = equip(g, &c.def, x);
    sba(g);
    assert!(g.battlefield.contains(&a) && g.battlefield.contains(&b));
    let s = g.create_object_from_definition(&d, B, Zone::Stack);
    assert!(!legal(g, s, x));
    grant(
        g,
        x,
        StaticAbility::protection(ProtectionFrom::Color(ColorSet::WHITE)),
    );
    sba(g);
    assert!(!g.battlefield.contains(&a) && !g.battlefield.contains(&b));
}
fn give(c: &Case) {
    let g = &mut game();
    let x = probe(g, A, ColorSet::WHITE, Creature);
    let y = unit(g, A);
    g.create_object_from_definition(&body().build(), A, Zone::Library);
    if c.id == 30323 {
        let j = g.create_object_from_definition(&c.def, B, Zone::Stack);
        g.push_to_stack(StackEntry::new(j, B).with_targets(vec![Target::Object(x)]));
        grant(
            g,
            x,
            StaticAbility::protection(ProtectionFrom::Color(ColorSet::RED)),
        );
        resolve(g);
        assert_eq!(g.damage_on(x), 0);
        return;
    }
    if matches!(c.id, 2676 | 2681 | 65705) {
        let a = equip(g, &named("swiftfoot-boots", "Swiftfoot Boots"), x);
        cast(g, &c.def, Some(x), "artifact");
        sba(g);
        assert_eq!(g.object(a).unwrap().attached_to, None);
        let s = source(g, ColorSet::RED);
        change(g, s, Modification::AddCardTypes(vec![Artifact]));
        test(g, x, s, true);
        return;
    }
    let cs = if c.id == 26981 {
        ColorSet::COLORLESS
    } else {
        ColorSet::WHITE
    };
    tap(g, x, cs);
    match c.id {
        26979..=26981 => {
            let s = card(g, &c.def);
            activate(
                g,
                s,
                false,
                Some(x),
                if c.id == 26981 { "colorless" } else { "white" },
            );
        }
        8323 => {
            cast(g, &c.def, None, "white");
            change(g, y, Modification::SetColors(ColorSet::WHITE));
            assert!(can(g, y, B, cs, Instant));
            let z = probe(g, A, ColorSet::WHITE, Creature);
            assert!(can(g, z, B, cs, Instant));
        }
        22511 | 22512 => {
            g.player_mut(A).unwrap().life = 5;
            let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(s, A).with_targets(vec![Target::Object(x)]));
            if c.id == 22512 {
                grant(g, x, StaticAbility::shroud());
            }
            resolve_stack_entry_with(g, &mut Pick(None, "white"))
                .unwrap()
                .expect_complete();
            refresh(g);
            let t = source(g, cs);
            assert_eq!(
                compute_legal_targets(g, &ChooseSpec::target_player(), B, Some(t))
                    .contains(&Target::Player(A)),
                c.id == 22512
            );
            assert_eq!(legal(g, t, y), c.id == 22512);
            if c.id == 22512 {
                return;
            }
        }
        _ => cast(g, &c.def, Some(x), "white"),
    }
    if matches!(c.id, 58383..=58385) {
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
    }
    resolve(g);
    assert!(!g.is_tapped(x));
    assert_eq!(g.player(B).unwrap().life, 20);
    let s = source(g, cs);
    test(g, x, s, true);
    let t = source(g, ColorSet::RED);
    test(g, x, t, false);
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "veil" => veil(c),
        "stack" => stack_check(c),
        "ward" => ward(c),
        "remove" => remove(c),
        "hex" => hex(c),
        "grant" => grant_case(c),
        "shroud" => shroud(c),
        "host" => host(c),
        "players" => players(c),
        "quality" => quality(c),
        "colored" => colored(c),
        "spell" => spell(c),
        "give" => give(c),
        "aura" => aura(c),
        _ => unreachable!(),
    }
}
