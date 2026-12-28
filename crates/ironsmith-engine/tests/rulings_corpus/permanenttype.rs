//! Distinguish printed, current and shared card types from subtypes and supertypes.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    CombatState, LegalAction, ManaCost, ManaSymbol, StackEntry, StaticAbility, Step, Subtype,
    Supertype, Target, TriggerQueue, Until, apply_attacker_declarations, compute_legal_actions,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
        validate_stack_entry_targets,
    },
    ids::StableId,
    object::AttachmentTarget::Object,
    resolution::ResolutionProgram as Program,
    rules::state_based::{apply_legend_rule_choice as keep, get_legend_rule_specs as specs},
};
fn fixture(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace(',',"").replace(' ',"-"),"faces":[n]}))
        .remove(0)
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn trigger(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn ability(d: &CardDefinition, index: usize) -> Program {
    d.abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Triggered(t) => Some(t.effects.clone()),
            AbilityKind::Activated(t) => Some(t.effects.clone()),
            _ => None,
        })
        .nth(index)
        .unwrap()
}
fn aim(g: &mut GameState, mut entry: StackEntry, p: &Program, targets: Vec<Target>) {
    let req = requirements(
        g,
        p,
        entry.controller,
        Some(entry.object_id),
        entry.chosen_modes.as_deref(),
    );
    entry.target_assignments = build_target_assignments(&req, &targets, 0).unwrap();
    entry.targets = targets;
    g.push_to_stack(entry);
    assert!(
        !validate_stack_entry_targets(g, g.stack.last().unwrap())
            .unwrap()
            .2
    );
}
fn attack(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    let list: Vec<_> = ids
        .iter()
        .map(|&creature| {
            g.remove_summoning_sickness(creature);
            AttackerDeclaration {
                creature,
                target: AttackTarget::Player(B),
            }
        })
        .collect();
    apply_attacker_declarations(g, &mut combat, &mut q, &list).unwrap();
    g.combat = Some(combat);
    q
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn key(g: &GameState, id: ObjectId) -> StableId {
    g.object(id).unwrap().stable_id
}
fn now(g: &GameState, s: StableId) -> ObjectId {
    g.find_object_by_stable_id(s).unwrap()
}
fn put(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, A, Zone::Battlefield)
}
fn spell(g: &mut GameState, d: &CardDefinition, ts: Vec<Target>) {
    let x = g.create_object_from_definition(d, A, Zone::Stack);
    let e = StackEntry::new(x, A);
    if ts.is_empty() {
        g.push_to_stack(e)
    } else {
        aim(g, e, d.spell_effect.as_ref().unwrap(), ts)
    }
    resolve(g)
}
fn use_ability(g: &mut GameState, c: &Case, x: ObjectId, i: usize, ts: Vec<Target>) {
    let p = ability(&c.def, i);
    let e = StackEntry::ability(x, A, p.clone());
    if ts.is_empty() {
        g.push_to_stack(e)
    } else {
        aim(g, e, &p, ts)
    }
}
fn card(types: &[Subtype]) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Artifact, Creature])
        .subtypes(types.to_vec())
        .power_toughness(PowerToughness::fixed(2, 6))
        .build()
}
fn unit(g: &mut GameState, types: &[Subtype]) -> ObjectId {
    put(g, &card(types))
}
fn has(g: &GameState, x: ObjectId, t: Subtype) -> bool {
    g.current_has_subtype(x, t)
}
fn enter(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let x = g.create_object_from_definition(d, A, Zone::Stack);
    let k = key(g, x);
    g.push_to_stack(StackEntry::new(x, A));
    resolve(g);
    g.refresh_continuous_state().unwrap();
    let x = now(g, k);
    assert!(g.battlefield.contains(&x));
    x
}
fn sba(g: &mut GameState) {
    ironsmith::game_loop::check_and_apply_sbas_with(g, &mut TriggerQueue::new(), &mut First)
        .unwrap();
    g.refresh_continuous_state().unwrap();
}
fn make(n: &str, types: &[CardType], ts: &[Subtype], legend: bool) -> CardDefinition {
    let mut b = CardDefinitionBuilder::new(CardId::new(), n)
        .card_types(types.to_vec())
        .subtypes(ts.to_vec());
    if legend {
        b = b.supertypes(vec![Supertype::Legendary]);
    }
    if types.contains(&Creature) {
        b = b.power_toughness(PowerToughness::fixed(2, 3));
    }
    if types.contains(&Planeswalker) {
        b = b.loyalty(4);
    }
    b.build()
}
fn legend_body() -> CardDefinition {
    make("Legend", &[Creature], &[], true)
}
fn upkeep(g: &mut GameState, p: PlayerId) -> TriggerQueue {
    g.turn.active_player = p;
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn from(g: &mut GameState, mut q: TriggerQueue, x: ObjectId, n: usize) {
    q.entries.retain(|e| e.source == x);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn animate(g: &mut GameState, x: ObjectId) {
    for m in [
        Modification::AddCardTypes(vec![CardType::Creature]),
        Modification::SetPowerToughness {
            power: 3.into(),
            toughness: 3.into(),
            sublayer: ironsmith::continuous::PtSublayer::Setting,
        },
    ] {
        let src = g.new_object_id();
        g.effect_store.continuous_effects.add_effect(
            ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
        );
    }
    g.refresh_continuous_state().unwrap();
    assert!(g.object_has_card_type(x, CardType::Creature));
}
fn cast_action(g: &GameState, s: ObjectId) -> Option<LegalAction> {
    let menu = if g.object(s).unwrap().zone == Zone::Command {
        ironsmith::decision::compute_commander_actions(g, A)
    } else {
        compute_legal_actions(g, A)
    };
    menu.unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==s))
}
const BF: Zone = Zone::Battlefield;
const GY: Zone = Zone::Graveyard;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn use_on(g: &mut GameState, c: &Case, x: ObjectId, i: usize, y: ObjectId) {
    use_ability(g, c, x, i, vec![Target::Object(y)]);
    resolve(g);
    g.refresh_continuous_state().unwrap();
}
fn inert(ts: &[CardType]) -> CardDefinition {
    make("Typed", ts, &[], false)
}
fn stock(g: &mut GameState, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&inert(&[Land]), A, Zone::Library);
    }
}
fn all_types(g: &mut GameState) {
    for ts in [
        &[Artifact, Creature][..],
        &[Enchantment],
        &[Land],
        &[Planeswalker],
        &[Battle],
        &[Kindred, Instant],
        &[Sorcery],
        &[Sorcery],
    ] {
        g.create_object_from_definition(&make("Legend", ts, &[], true), A, GY);
    }
}
fn count(c: &Case) {
    let mut g = game();
    stock(&mut g, 12);
    if c.id == 39556 {
        // Other nonlands only. The subject is the only creature besides an excluded land creature.
        let x = put(&mut g, &c.def);
        for ts in [
            &[Land, Creature][..],
            &[Kindred, Artifact],
            &[Enchantment],
            &[Artifact],
            &[Battle],
            &[Planeswalker],
        ] {
            let id = if ts.contains(&Battle) {
                put(
                    &mut g,
                    &CardDefinitionBuilder::new(CardId::new(), "Battle")
                        .card_types(vec![Battle])
                        .defense(4)
                        .build(),
                )
            } else {
                put(&mut g, &inert(ts))
            };
            for &ty in ts {
                assert!(g.object_has_card_type(id, ty), "missing {ty:?}");
            }
        }
        let q = upkeep(&mut g, A);
        from(&mut g, q, x, 1);
        resolve(&mut g);
        assert_eq!(g.exile.len(), 5);
        return;
    }
    all_types(&mut g);
    match c.id {
        1839 => {
            let x = put(&mut g, &c.def);
            let t = unit(&mut g, &[]);
            let q = attack(&mut g, &[t]);
            from(&mut g, q, x, 1);
            resolve(&mut g);
            assert_eq!(g.current_power(t), Some(11));
        }
        39823 => {
            spell(&mut g, &c.def, vec![]);
            assert_eq!(g.player(A).unwrap().hand.len(), 9);
        }
        20614 => {
            let s = g.create_object_from_definition(&c.def, A, Zone::Hand);
            fund(&mut g, "3");
            assert!(cast_action(&g, s).is_none());
            fund(&mut g, "1");
            assert!(cast_action(&g, s).is_some());
        }
        _ => unreachable!(),
    }
}
fn seed(g: &mut GameState, extra: Option<CardType>) -> ObjectId {
    for _ in 0..2 {
        g.create_object_from_definition(
            &make("Snow", &[Artifact, Creature], &[Subtype::Elf], true),
            A,
            GY,
        );
    }
    g.create_object_from_definition(&inert(&[Land]), A, GY);
    g.create_object_from_definition(&inert(&[extra.unwrap_or(Artifact)]), A, GY)
}
fn delirium(c: &Case) {
    for extra in [
        None,
        Some(Battle),
        Some(Planeswalker),
        Some(Enchantment),
        Some(Sorcery),
        Some(Instant),
    ] {
        let mut g = game();
        let fourth = seed(&mut g, extra);
        let enabled = extra.is_some();
        match c.id {
            16643 => {
                let x = unit(&mut g, &[]);
                spell(&mut g, &c.def, vec![]);
                assert!(!g.battlefield.contains(&x));
                assert_eq!(g.battlefield.len(), usize::from(enabled));
            }
            71398 => {
                let t = unit(&mut g, &[]);
                spell(&mut g, &c.def, vec![Target::Object(t)]);
                assert_eq!(g.damage_on(t), if enabled { 6 } else { 2 });
            }
            18191 => {
                let x = put(&mut g, &c.def);
                assert_eq!(g.object_has_ability(x, &StaticAbility::flying()), enabled);
                assert_eq!(g.current_power(x), Some(if enabled { 3 } else { 1 }));
            }
            56961 => {
                put(&mut g, &c.def);
                let t = unit(&mut g, &[Subtype::Crab]);
                let y = unit(&mut g, &[Subtype::Elf]);
                assert_eq!(g.current_power(t), Some(if enabled { 3 } else { 2 }));
                assert_eq!(g.current_power(y), Some(2));
            }
            69596 => {
                g.create_object_from_definition(&inert(&[Creature]), A, Zone::Library);
                spell(&mut g, &c.def, vec![]);
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(enabled));
            }
            7190 => {
                let t = g.create_object_from_definition(&c.def, A, Zone::Hand);
                fund(&mut g, "1r");
                let a = cast_action(&g, t).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                assert_eq!(g.stack.len(), 1 + usize::from(enabled));
            }
            48131 => {
                if enabled {
                    let x = put(&mut g, &c.def);
                    attack(&mut g, &[x]);
                    g.move_object_by_effect(fourth, Zone::Exile).unwrap();
                    sba(&mut g);
                    assert!(ironsmith::combat_state::is_attacking(
                        g.combat.as_ref().unwrap(),
                        x
                    ));
                }
            }
            28184 | 28185 => {
                let x = put(&mut g, &c.def);
                let y = g.create_object_from_definition(&inert(&[Creature]), B, BF);
                let q = attack(&mut g, &[x]);
                from(&mut g, q, x, usize::from(enabled));
                if enabled {
                    let mut h = g.clone();
                    h.move_object_by_effect(fourth, Zone::Exile).unwrap();
                    let mut k = h.clone();
                    k.create_object_from_definition(&inert(&[Instant]), A, GY);
                    for (state, n) in [(&mut g, 1), (&mut h, 0), (&mut k, 1)] {
                        resolve(state);
                        assert_eq!(state.damage_on(y), n);
                    }
                }
            }
            _ => unreachable!(),
        }
    }
}
fn legends(c: &Case) {
    let mut g = game();
    match c.id {
        14120 | 19900 => {
            let p = if c.id == 14120 { 2 } else { 4 };
            let d = CardDefinitionBuilder::new(CardId::new(), "Victim")
                .card_types(vec![Creature])
                .power_toughness(PowerToughness::fixed(1, p))
                .build();
            let y = g.create_object_from_definition(&d, B, BF);
            put(&mut g, &c.def);
            assert_eq!(g.current_toughness(y), Some(p / 2));
            put(&mut g, &c.def);
            assert_eq!(g.current_toughness(y), Some(0));
            assert_eq!(specs(&g).len(), 1);
            sba(&mut g);
            assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
        }
        8851 => {
            let x = put(&mut g, &c.def);
            put(&mut g, &c.def);
            assert!(specs(&g).is_empty());
            let y = g.create_object_from_definition(&c.def, B, BF);
            assert_eq!(specs(&g).len(), 1);
            keep(&mut g, x).unwrap();
            assert_eq!(g.battlefield.len(), 2);
            assert!(g.battlefield.contains(&y));
        }
        19669 | 65058 => {
            let d = if c.id == 65058 {
                fixture("Taigam, Ojutai Master")
            } else {
                c.faces[1].clone()
            };
            put(&mut g, &c.def);
            put(&mut g, &d);
            assert!(specs(&g).is_empty());
            put(&mut g, &c.def);
            assert_eq!(specs(&g).len(), 1);
        }
        32653 | 32654 => {
            let x = unit(&mut g, &[]);
            let y = unit(&mut g, &[]);
            let a = put(&mut g, &c.def);
            assert!(g.attach_object_to_target(a, Object(x)));
            g.refresh_continuous_state().unwrap();
            assert!(g.current_has_supertype(x, Supertype::Legendary));
            assert!(specs(&g).is_empty());
            if c.id == 32653 {
                let b = put(&mut g, &c.def);
                assert!(g.attach_object_to_target(b, Object(y)));
                g.refresh_continuous_state().unwrap();
                assert_eq!(specs(&g).len(), 2);
                keep(&mut g, x).unwrap();
                keep(&mut g, a).unwrap();
                sba(&mut g);
                assert_eq!(g.battlefield.len(), 2);
                assert!(g.battlefield.contains(&x) && g.battlefield.contains(&a));
            }
        }
        42536 => {
            let x = put(&mut g, &c.def);
            let y = put(&mut g, &c.def);
            let t = put(&mut g, &legend_body());
            put(&mut g, &legend_body());
            sba(&mut g);
            assert_eq!(g.battlefield.len(), 4);
            g.move_object_by_effect(x, Zone::Exile).unwrap();
            assert!(specs(&g).is_empty());
            g.move_object_by_effect(y, Zone::Exile).unwrap();
            assert_eq!(specs(&g).len(), 1);
            keep(&mut g, t).unwrap();
            assert_eq!(g.battlefield.len(), 1);
        }
        50152 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Twin")
                .card_types(vec![Artifact])
                .supertypes(vec![Supertype::Legendary])
                .with_etb(vec![ironsmith::Effect::gain_life(1)])
                .build();
            for _ in 0..2 {
                g.create_object_from_definition(&d, A, GY);
            }
            spell(&mut g, &c.def, vec![]);
            assert_eq!(g.battlefield.len(), 2);
            assert_eq!(pending(&mut g).entries.len(), 2);
            sba(&mut g);
            assert_eq!(g.battlefield.len(), 1);
        }
        68952 => {
            let x = put(&mut g, &c.def);
            for _ in 0..2 {
                use_ability(&mut g, c, x, 0, vec![]);
                resolve(&mut g);
            }
            assert_eq!(specs(&g).len(), 1);
            sba(&mut g);
            assert_eq!(g.battlefield.len(), 2);
        }
        _ => unreachable!(),
    }
}
fn typed(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let t = CardDefinitionBuilder::new(CardId::new(), "Relic")
        .card_types(vec![Enchantment, Artifact])
        .supertypes(vec![Supertype::Legendary])
        .mana_cost(ManaCost::from_generic(2))
        .subtypes(vec![Subtype::Equipment])
        .build();
    let y = put(&mut g, &t);
    match c.id {
        1703 | 64741 | 69266 | 49264 => {
            use_on(&mut g, c, x, usize::from(matches!(c.id, 69266 | 49264)), y);
            assert!(g.current_is_creature(y));
            assert_eq!(
                g.current_power(y),
                Some(match c.id {
                    64741 => 2,
                    49264 => 3,
                    _ => 4,
                })
            );
        }
        28191 | 51611 | 57579 => {
            assert!(has(
                &g,
                y,
                if c.id == 57579 {
                    Subtype::Clue
                } else {
                    Subtype::Food
                }
            ));
        }
        _ => unreachable!(),
    }
    assert!(
        g.current_has_supertype(y, Supertype::Legendary)
            && g.current_has_card_type(y, Artifact)
            && g.current_has_card_type(y, Enchantment)
            && has(&g, y, Subtype::Equipment)
    );
}
fn subtype(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let t = make(
        "Relic",
        &[Enchantment, Creature, Artifact],
        &[Subtype::Elf, Subtype::Food],
        true,
    );
    let y = put(&mut g, &t);
    match c.id {
        56967 => {
            use_on(&mut g, c, x, 0, y);
            assert!(has(&g, y, Subtype::Crab));
        }
        45021 => {
            use_on(&mut g, c, x, 1, y);
            assert!(!g.current_has_card_type(y, Artifact) && !has(&g, y, Subtype::Food));
        }
        9755 => {
            use_on(&mut g, c, x, 0, y);
            assert!(g.current_has_card_type(y, Artifact) && has(&g, y, Subtype::Vehicle));
            assert!(
                !g.current_is_creature(y)
                    && !g.current_has_card_type(y, Enchantment)
                    && !has(&g, y, Subtype::Elf)
                    && !has(&g, y, Subtype::Food)
            );
        }
        3758 => {
            change(&mut g, x, Modification::AddSubtypes(vec![Subtype::Elf]));
            change(&mut g, x, Modification::AddCardTypes(vec![Artifact]));
            for i in 0..2 {
                use_ability(&mut g, c, x, i, vec![]);
                resolve(&mut g);
                assert!(
                    g.current_has_card_type(x, Artifact)
                        && g.current_has_supertype(x, Supertype::Snow)
                );
                assert!(
                    has(&g, x, Subtype::Spirit)
                        && has(&g, x, Subtype::Warrior)
                        && !has(&g, x, Subtype::Elf)
                );
                assert_eq!(has(&g, x, Subtype::Angel), i == 1);
            }
            return;
        }
        _ => unreachable!(),
    }
    assert!(g.current_has_supertype(y, Supertype::Legendary));
    if c.id != 9755 {
        assert!(
            g.current_has_card_type(y, Enchantment)
                && g.current_is_creature(y)
                && has(&g, y, Subtype::Elf)
        );
    }
    if c.id == 56967 {
        assert!(g.current_has_card_type(y, Artifact) && has(&g, y, Subtype::Food));
    }
}
fn animate_case(c: &Case) {
    let mut g = game();
    let x = enter(&mut g, &c.def);
    match c.id {
        1838 => {
            animate(&mut g, x);
            assert!(g.object_has_ability(x, &StaticAbility::trample()));
        }
        13510 | 74685 => {
            let n = if c.id == 13510 { 2 } else { 3 };
            assert_eq!(g.counter_count(x, PLUS), n);
            assert!(!g.current_is_creature(x));
            animate(&mut g, x);
            assert_eq!(g.current_power(x), Some(3 + n as i32));
        }
        49784 => {
            assert_eq!(g.counter_count(x, PLUS), 1);
            assert!(!g.current_is_creature(x));
            let y = unit(&mut g, &[]);
            g.move_object_by_effect(x, GY).unwrap();
            trigger(&mut g);
            resolve(&mut g);
            assert_eq!(g.counter_count(y, PLUS), 1);
        }
        39000 => {
            stock(&mut g, 1);
            animate(&mut g, x);
            g.move_object_by_effect(x, GY).unwrap();
            trigger(&mut g);
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        30443 => {
            assert!(!g.current_is_creature(x));
            g.add_counters(x, PLUS, 1).unwrap();
            let d = CardDefinitionBuilder::new(CardId::new(), "Devotion")
                .card_types(vec![Enchantment])
                .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::White; 4]))
                .build();
            put(&mut g, &d);
            g.refresh_continuous_state().unwrap();
            assert!(g.current_is_creature(x));
            assert_eq!(g.current_power(x), Some(6));
        }
        45020 => {
            put(&mut g, &fixture("March of the Machines"));
            let y = put(&mut g, &fixture("Sol Ring"));
            assert!(g.current_is_creature(y));
            use_on(&mut g, c, x, 1, y);
            assert!(g.current_card_types(y).unwrap().is_empty());
        }
        35849 => {
            let y = put(
                &mut g,
                &make("Old", &[Land, Artifact], &[Subtype::Forest], true),
            );
            use_on(&mut g, c, x, 0, y);
            assert!(
                g.current_is_creature(y)
                    && g.current_has_card_type(y, Land)
                    && g.current_has_card_type(y, Artifact)
                    && g.current_has_supertype(y, Supertype::Legendary)
                    && has(&g, y, Subtype::Forest)
            );
        }
        _ => unreachable!(),
    }
}
fn mixed(c: &Case) {
    let mut g = game();
    match c.id {
        39746 => {
            put(&mut g, &c.def);
            for ts in [
                vec![Subtype::Elf],
                vec![Subtype::Warrior],
                vec![Subtype::Warrior, Subtype::Berserker, Subtype::Barbarian],
            ] {
                let y = unit(&mut g, &ts);
                let yes = ts[0] != Subtype::Elf;
                assert_eq!(g.current_power(y), Some(if yes { 4 } else { 2 }));
                assert_eq!(g.object_has_ability(y, &StaticAbility::haste()), yes);
            }
        }
        56773 => {
            let x = put(&mut g, &c.def);
            let y = unit(&mut g, &[]);
            let z = put(&mut g, &inert(&[Enchantment, Land]));
            let w = put(&mut g, &inert(&[Enchantment, Creature]));
            g.move_object_by_effect(x, GY).unwrap();
            use_ability(&mut g, c, x, 0, vec![]);
            resolve(&mut g);
            assert!(
                g.battlefield.contains(&y)
                    && g.battlefield.contains(&z)
                    && !g.battlefield.contains(&w)
            );
        }
        52871 | 76765 => {
            stock(&mut g, 1);
            let y = put(
                &mut g,
                &make("Mixed", &[Enchantment, Creature], &[Subtype::Elf], true),
            );
            spell(&mut g, &c.def, vec![Target::Object(y)]);
            assert_eq!(g.counter_count(y, PLUS), u32::from(c.id == 52871));
            assert_eq!(g.current_power(y), Some(4));
            assert_eq!(
                g.current_toughness(y),
                Some(if c.id == 52871 { 5 } else { 3 })
            );
            assert!(
                has(&g, y, Subtype::Elf)
                    && g.current_has_supertype(y, Supertype::Legendary)
                    && g.current_has_card_type(y, Enchantment)
            );
        }
        43787 => {
            let x = put(&mut g, &c.def);
            ironsmith::special_actions::perform_activate_mana_ability(&mut g, A, x, 0, &mut First)
                .unwrap();
            assert!(g.is_tapped(x));
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        }
        36333 => {
            let x = put(&mut g, &c.def);
            let p = g.current_power(x).unwrap();
            for (i, ts) in [
                vec![Artifact, Creature],
                vec![Artifact],
                vec![Land],
                vec![Instant],
            ]
            .into_iter()
            .enumerate()
            {
                let y = g.create_object_from_definition(&inert(&ts), A, GY);
                use_on(&mut g, c, x, 0, y);
                assert_eq!(g.current_power(x), Some(if i == 3 { p + 4 } else { p }));
                assert_eq!(g.object_has_ability(x, &StaticAbility::trample()), i == 3);
            }
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "count" => count(c),
        "delirium" => delirium(c),
        "legends" => legends(c),
        "typed" => typed(c),
        "subtype" => subtype(c),
        "animate_case" => animate_case(c),
        "mixed" => mixed(c),
        _ => unreachable!(),
    }
}
