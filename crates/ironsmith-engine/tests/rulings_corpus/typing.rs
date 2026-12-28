//! Exact color sets, overlap, conditional checks and protection from colored sources.
use super::myriad::{act, fund};
use super::*;
use Target::Object as Obj;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, AttackerInfo,
    CardType::*,
    ChooseSpec, Color, ColorSet as Cs, CombatState, DecisionMaker, Effect, LegalAction, ManaCost,
    ManaSymbol, StackEntry, StaticAbility, Step, Subtype, Supertype, Target, TriggerQueue, Until,
    apply_attacker_declarations, compute_legal_actions,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, ColorsContext, SelectObjectsContext, SelectOptionsContext,
    },
    game_loop::{
        build_target_assignments, compute_legal_targets, execute_combat_damage_step,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, queue_combat_damage_triggers, resolve_stack_entry_with,
        try_drain_pending_trigger_events, validate_stack_entry_targets,
    },
    ids::StableId,
    object::AttachmentTarget::Object,
    resolution::ResolutionProgram as Program,
};
const W: Cs = Cs::WHITE;
const U: Cs = Cs::BLUE;
const R: Cs = Cs::RED;
const G: Cs = Cs::GREEN;
const K: Cs = Cs::BLACK;
const N: Cs = Cs::COLORLESS;
fn all() -> Cs {
    Color::ALL.into_iter().collect()
}
struct Paint {
    colors: Cs,
    menus: Vec<Cs>,
}
impl Paint {
    fn new(colors: Cs) -> Self {
        Self {
            colors,
            menus: vec![],
        }
    }
}
impl DecisionMaker for Paint {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|x| x.legal)
            .take(c.min.max(1))
            .map(|x| x.id)
            .collect()
    }
    fn decide_colors(&mut self, _: &GameState, c: &ColorsContext) -> Vec<Color> {
        let menu = c
            .available_colors
            .clone()
            .unwrap_or_else(|| Color::ALL.to_vec());
        self.menus.push(menu.iter().copied().collect());
        menu.into_iter()
            .filter(|x| self.colors.contains(*x))
            .take(c.count as usize)
            .collect()
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        let mut picked = vec![];
        let mut menu = N;
        for o in c.options.iter().filter(|o| o.legal) {
            let col = match o.description.to_lowercase().as_str() {
                "red" | "{r}" => Color::Red,
                "green" | "{g}" => Color::Green,
                "white" | "{w}" => Color::White,
                "blue" | "{u}" => Color::Blue,
                "black" | "{b}" => Color::Black,
                _ => continue,
            };
            menu = menu.union([col].into_iter().collect());
            if self.colors.contains(col) {
                picked.push(o.index);
            }
        }
        if menu.is_empty() {
            return First.decide_options(g, c);
        }
        assert!(
            c.options
                .iter()
                .all(|x| !x.legal || !x.description.to_lowercase().contains("colorless"))
        );
        self.menus.push(menu);
        picked.truncate(c.max);
        assert!(picked.len() >= c.min);
        picked
    }
}
fn body(cs: Cs) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Test creature")
        .card_types(vec![Creature])
        .color_indicator(cs)
        .power_toughness(PowerToughness::fixed(3, 5))
        .build()
}
fn unit(g: &mut GameState, p: PlayerId, v: Cs) -> ObjectId {
    g.create_object_from_definition(&body(v), p, BF)
}
fn set(g: &mut GameState, x: ObjectId, cs: Cs) {
    let id = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(
            id,
            A,
            EffectTarget::Specific(x),
            Modification::SetColors(cs),
        )
        .until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
    assert_eq!(g.current_colors(x), Some(cs));
}
fn expire(g: &mut GameState) {
    g.effect_store.continuous_effects.cleanup_end_of_turn();
    g.refresh_continuous_state().unwrap();
}
fn legal(g: &GameState, s: ObjectId, x: ObjectId) -> bool {
    compute_legal_targets(g, &ChooseSpec::target_permanent(), B, Some(s)).contains(&Obj(x))
}
const BF: Zone = Zone::Battlefield;
const GY: Zone = Zone::Graveyard;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn combat_damage(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    let mut co = CombatState::default();
    for &x in ids {
        co.attackers.push(AttackerInfo {
            creature: x,
            target: AttackTarget::Player(B),
        });
    }
    g.combat = Some(co.clone());
    let ev = execute_combat_damage_step(g, &co, false);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(g, &ev, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn pending_spell(g: &mut GameState, c: &Case, ts: Vec<Target>) -> ObjectId {
    let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let e = StackEntry::new(s, A);
    if ts.is_empty() {
        g.push_to_stack(e);
    } else {
        aim(g, e, c.def.spell_effect.as_ref().unwrap(), ts);
    }
    s
}
fn targetable(g: &GameState, s: ObjectId, p: &Program, x: ObjectId) -> bool {
    let r = requirements(g, p, A, Some(s), None);
    r[0].legal_targets.contains(&Obj(x))
}
fn bolt(g: &mut GameState, source: ObjectId, t: ChooseSpec) {
    g.push_to_stack(StackEntry::ability(
        source,
        B,
        vec![Effect::deal_damage(3, t)],
    ));
    resolve(g)
}
fn price(c: &Case) {
    let (sym, col) = match c.id {
        7835 => (ManaSymbol::Black, K),
        30148 => (ManaSymbol::Red, R),
        36395 => (ManaSymbol::Blue, U),
        46551 => (ManaSymbol::White, W),
        53798 => (ManaSymbol::Green, G),
        _ => unreachable!(),
    };
    let second = if col == U { R } else { U };
    for hue in [N, second, col, col.union(second)] {
        let mut g = game();
        put(&mut g, &c.def);
        let d = CardDefinitionBuilder::new(CardId::new(), "Creature")
            .card_types(vec![Creature])
            .mana_cost(ManaCost::from_generic(2))
            .color_indicator(hue)
            .power_toughness(PowerToughness::fixed(2, 3))
            .build();
        let s = g.create_object_from_definition(&d, A, Zone::Hand);
        g.player_mut(A).unwrap().mana_pool.add(sym, 1);
        assert_eq!(
            cast_action(&g, s).is_some(),
            hue == col || hue == col.union(second)
        );
        g.player_mut(A).unwrap().mana_pool.add(sym, 1);
        assert!(cast_action(&g, s).is_some());
    }
}
fn changed(c: &Case) {
    for yes in [true, false] {
        let mut g = game();
        let y = unit(&mut g, B, N);
        let col = match c.id {
            15384 => K,
            72977 => W,
            20183 => G,
            _ => U,
        };
        let initial = if yes { N } else { col };
        let after = if yes { col } else { N };
        match c.id {
            15384 | 72977 => {
                let x = unit(&mut g, A, initial);
                let s = pending_spell(&mut g, c, vec![Obj(y)]);
                let k = key(&g, s);
                set(&mut g, x, after);
                resolve(&mut g);
                if c.id == 15384 {
                    assert_eq!(g.battlefield.contains(&y), !yes);
                    if !yes {
                        assert_eq!(g.damage_on(y), 2);
                    }
                } else {
                    assert_eq!(zone(&g, k), if yes { Zone::Hand } else { GY });
                }
            }
            15734 => {
                let x = unit(&mut g, A, R.union(U));
                set(&mut g, y, if yes { R } else { U.union(R) });
                pending_spell(&mut g, c, vec![Obj(x), Obj(y)]);
                set(&mut g, y, if yes { U.union(R) } else { R });
                resolve(&mut g);
                for t in [x, y] {
                    assert_eq!(g.battlefield.contains(&t), !yes);
                }
            }
            20183 => {
                let s = put(&mut g, &c.def);
                set(&mut g, y, initial);
                use_ability(&mut g, c, s, 0, vec![Obj(y)]);
                set(&mut g, y, after);
                resolve(&mut g);
                bolt(&mut g, s, ChooseSpec::SpecificObject(y));
                assert_eq!(g.damage_on(y), if yes { 1 } else { 2 });
            }
            34898 => {
                let x = unit(&mut g, A, initial);
                let z = g.create_object_from_definition(&body(U), B, Zone::Stack);
                g.push_to_stack(StackEntry::new(z, B));
                pending_spell(&mut g, c, vec![Obj(z)]);
                set(&mut g, x, after);
                resolve(&mut g);
                assert_eq!(g.stack.len(), usize::from(!yes));
            }
            _ => unreachable!(),
        }
    }
}
fn shades(c: &Case) {
    for (h, n) in [
        (N, 0),
        (W, 1),
        (U, 1),
        (G.union(R), 2),
        (K.union(R), 2),
        (W.union(U).union(R), 3),
        (all(), 5),
    ] {
        let mut g = game();
        match c.id {
            8441 => {
                let x = unit(&mut g, B, h);
                spell(&mut g, &c.def, vec![Obj(x)]);
                assert_eq!(g.player(A).unwrap().life, 20 + n);
                assert!(!g.battlefield.contains(&x));
            }
            9436 => {
                let x = put(&mut g, &c.def);
                let y = g.create_object_from_definition(
                    &CardDefinitionBuilder::new(CardId::new(), "Probe")
                        .card_types(vec![Creature])
                        .subtypes(vec![Subtype::Dragon])
                        .color_indicator(h)
                        .power_toughness(PowerToughness::fixed(2, 3))
                        .build(),
                    A,
                    BF,
                );
                let q = upkeep(&mut g, A);
                from(&mut g, q, x, 1);
                resolve(&mut g);
                assert_eq!(g.counter_count(y, PLUS), n as u32);
            }
            34020 | 57442 => {
                let permanent = c.id == 34020;
                let x = g.create_object_from_definition(
                    &c.def,
                    A,
                    if permanent { BF } else { Zone::Stack },
                );
                let y = unit(&mut g, B, h);
                let p: Program = if permanent {
                    ability(&c.def, 0)
                } else {
                    c.def.spell_effect.as_ref().unwrap().clone()
                };
                let yes = if permanent {
                    n != 2
                } else {
                    !h.contains(Color::Black) && !h.contains(Color::White)
                };
                assert_eq!(targetable(&g, x, &p, y), yes, "{h:?}");
            }
            25598 => {
                let y = put(&mut g, &c.def);
                let d = CardDefinitionBuilder::new(CardId::new(), "Targeting spell")
                    .card_types(vec![Instant])
                    .color_indicator(h)
                    .build();
                let x = g.create_object_from_definition(&d, B, Zone::Stack);
                g.push_to_stack(StackEntry::new(x, B));
                g.refresh_continuous_state().unwrap();
                g.update_cant_effects();
                assert_eq!(legal(&g, x, y), h.contains(Color::Green), "{h:?}");
            }
            14145 => {
                put(&mut g, &c.def);
                g.create_object_from_definition(&body(h), A, Zone::Library);
                let x = unit(&mut g, A, N);
                let y = unit(&mut g, A, R);
                g.refresh_continuous_state().unwrap();
                assert_eq!(g.current_power(x), Some(3));
                assert_eq!(
                    g.current_power(y),
                    Some(3 + i32::from(h.contains(Color::Red)))
                );
            }
            61776 => {
                put(&mut g, &c.def);
                unit(&mut g, A, h);
                let b = unit(&mut g, B, N);
                bolt(&mut g, b, ChooseSpec::SpecificPlayer(A));
                assert_eq!(g.player(A).unwrap().life, if n == 5 { 20 } else { 17 });
            }
            53180 => {
                let y = unit(&mut g, B, h);
                let s = pending_spell(&mut g, c, vec![]);
                assert!(
                    requirements(&g, c.def.spell_effect.as_ref().unwrap(), A, Some(s), None)
                        .is_empty()
                );
                resolve(&mut g);
                assert_eq!(g.battlefield.contains(&y), n < 2);
            }
            _ => unreachable!(),
        }
    }
}
fn colorless(c: &Case) {
    for yes in [true, false] {
        let mut g = game();
        let x = if matches!(c.id, 54109 | 54113) {
            unit(&mut g, B, N)
        } else {
            put(&mut g, &c.def)
        };
        let k = key(&g, x);
        match c.id {
            19098 | 59644 => {
                set(&mut g, x, R);
                unit(&mut g, A, if yes { N } else { W });
                if c.id == 59644 {
                    fund(&mut g, "1b");
                    assert_eq!(activate(&g, x).is_some(), yes);
                } else {
                    g.turn.phase = Phase::Ending;
                    g.turn.step = Some(Step::End);
                    let mut q = TriggerQueue::new();
                    ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
                    from(&mut g, q, x, usize::from(!yes));
                    if !yes {
                        resolve(&mut g);
                    }
                    assert_eq!(zone(&g, k), if yes { BF } else { Zone::Hand });
                }
            }
            55143 => {
                let y = enter(&mut g, &body(if yes { U } else { N }));
                set(&mut g, y, if yes { N } else { U });
                let p = ability(&c.def, 1);
                assert_eq!(targetable(&g, x, &p, y), yes);
                if yes {
                    use_ability(&mut g, c, x, 1, vec![Obj(y)]);
                    resolve(&mut g);
                    assert_eq!(g.counter_count(y, PLUS), 1);
                }
            }
            56649 => {
                assert!(!g.current_has_card_type(x, Artifact));
                assert_eq!(g.current_colors(x), Some(N));
                put(&mut g, &fixture("Crown of Convergence"));
                g.create_object_from_definition(
                    &body(if yes { N } else { all() }),
                    A,
                    Zone::Library,
                );
                g.refresh_continuous_state().unwrap();
                assert_eq!(g.current_power(x), Some(4));
            }
            54109 | 54113 => {
                let t = unit(&mut g, A, if c.id == 54109 { N } else { U });
                if c.id == 54109 {
                    let z = put(&mut g, &fixture("In Bolas's Clutches"));
                    assert!(g.attach_object_to_target(z, Object(t)));
                }
                let d = if c.id == 54109 {
                    if yes { N } else { G }
                } else if yes {
                    R.union(U)
                } else {
                    G
                };
                g.create_object_from_definition(&body(d), A, Zone::Library);
                spell(&mut g, &c.def, vec![]);
                assert!(g.current_has_supertype(t, Supertype::Legendary));
                assert_eq!(
                    g.player(A).unwrap().hand.len(),
                    usize::from(c.id == 54113 && yes)
                );
            }
            _ => unreachable!(),
        }
    }
}
fn fixture(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace(',',"").replace([' ', '\''],"-"),"faces":[n]}))
        .remove(0)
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
fn inert(ts: &[CardType]) -> CardDefinition {
    make("Typed", ts, &[], false)
}
fn stock(g: &mut GameState, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&inert(&[Land]), A, Zone::Library);
    }
}
fn activate(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
}
fn zone(g: &GameState, k: StableId) -> Zone {
    g.object(now(g, k)).unwrap().zone
}
fn menu(c: &Case) {
    let mut g = game();
    if matches!(c.id, 48526 | 57134) {
        for h in [R, R.union(U), N, G] {
            let t = if c.id == 48526 { Zone::Hand } else { BF };
            g.create_object_from_definition(&body(h), B, t);
        }
        pending_spell(
            &mut g,
            c,
            if c.id == 48526 {
                vec![Target::Player(B)]
            } else {
                vec![]
            },
        );
    } else {
        let x = put(&mut g, &c.def);
        let hue = match c.id {
            14110 => G,
            15286 => G,
            18621 => G,
            69721 => R,
            _ => unreachable!(),
        };
        for h in [hue, hue.union(K), N] {
            g.create_object_from_definition(
                &body(h),
                B,
                if matches!(c.id, 14110 | 15286) {
                    Zone::Hand
                } else {
                    BF
                },
            );
        }
        let q = combat_damage(&mut g, &[x]);
        from(&mut g, q, x, 1);
        fund(
            &mut g,
            match c.id {
                14110 => "2b",
                15286 => "2r",
                18621 => "2u",
                _ => "2w",
            },
        );
    }
    let before = g.player(B).unwrap().life;
    let mut dm = Paint::new(if matches!(c.id, 14110 | 15286 | 18621) {
        G
    } else {
        R
    });
    resolve_stack_entry_with(&mut g, &mut dm)
        .unwrap()
        .expect_complete();
    assert_eq!(dm.menus, vec![all()]);
    match c.id {
        48526 | 14110 => assert_eq!(g.player(B).unwrap().graveyard.len(), 2),
        57134 | 15286 => assert_eq!(g.player(B).unwrap().life, before - 2),
        18621 => assert_eq!(g.player(B).unwrap().hand.len(), 2),
        69721 => assert_eq!(g.player(A).unwrap().life, 22),
        _ => unreachable!(),
    }
}
fn permission(c: &Case) {
    for h in [N, R, U.union(R), R.union(K).union(U), all()] {
        let mut g = game();
        let x = put(&mut g, &c.def);
        match c.id {
            18127 => {
                let pips: Vec<_> = Color::ALL
                    .into_iter()
                    .filter(|col| h.contains(*col))
                    .map(ManaSymbol::from_color)
                    .collect();
                let d = CardDefinitionBuilder::new(CardId::new(), "Probe")
                    .card_types(vec![Creature])
                    .power_toughness(PowerToughness::fixed(2, 2))
                    .mana_cost(ManaCost::from_symbols(pips))
                    .build();
                let t = g.create_object_from_definition(&d, A, Zone::Hand);
                let k = key(&g, t);
                use_ability(&mut g, c, x, 0, vec![]);
                resolve(&mut g);
                assert_eq!(zone(&g, k) == BF, h != N && h != R);
            }
            22260 => {
                let t = g.create_object_from_definition(&body(h), A, Zone::Library);
                let k = key(&g, t);
                use_ability(&mut g, c, x, 0, vec![]);
                resolve(&mut g);
                assert_eq!(zone(&g, k) == Zone::Hand, h == N);
            }
            43566 | 43567 => {
                let d = CardDefinitionBuilder::new(CardId::new(), "Probe")
                    .card_types(vec![Artifact])
                    .mana_cost(ManaCost::from_generic(1))
                    .color_indicator(h)
                    .build();
                let s = g.create_object_from_definition(&d, A, Zone::Hand);
                stock(&mut g, 6);
                if c.id == 43566 {
                    g.create_object_from_definition(&body(N), A, Zone::Hand);
                }
                fund(&mut g, "1");
                let a = cast_action(&g, s).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                assert_eq!(g.stack.len(), 2);
                resolve(&mut g);
                assert_eq!(
                    g.player(A).unwrap().graveyard.len(),
                    usize::from(c.id == 43566)
                );
                assert_eq!(
                    g.player(A).unwrap().hand.len(),
                    Color::ALL
                        .into_iter()
                        .filter(|col| h.contains(*col))
                        .count()
                );
            }
            _ => unreachable!(),
        }
    }
}
fn disguise(c: &Case) {
    let mut g = game();
    match c.id {
        53025 => {
            let y = put(&mut g, &fixture("Serra Angel"));
            spell(&mut g, &c.def, vec![Obj(y)]);
            assert_eq!(g.current_colors(y), Some(W));
            assert!(
                g.current_has_subtype(y, Subtype::Dinosaur)
                    && g.current_has_card_type(y, Artifact)
                    && g.object_has_ability(y, &StaticAbility::vigilance())
            );
        }
        19613 => {
            let x = put(&mut g, &c.def);
            let y = g.create_object_from_definition(&body(R), A, Zone::Stack);
            let k = key(&g, y);
            g.push_to_stack(StackEntry::new(y, A));
            use_ability(&mut g, c, x, 1, vec![Obj(y)]);
            resolve(&mut g);
            assert_eq!(g.current_colors(y), Some(W));
            resolve(&mut g);
            let z = now(&g, k);
            assert_eq!(g.current_colors(z), Some(W));
            expire(&mut g);
            assert_eq!(g.current_colors(z), Some(R));
        }
        16321 => {
            let d = fixture("Heliod, Sun-Crowned");
            let x = g.create_object_from_definition(&d, B, BF);
            assert!(!g.current_is_creature(x));
            for z in [Zone::Library, Zone::Hand, GY] {
                g.create_object_from_definition(&d, B, z);
            }
            spell(&mut g, &c.def, vec![Obj(x)]);
            assert_eq!(g.exile.len(), 4);
        }
        11369 => {
            g.create_object_from_definition(&body(R.union(U)), A, Zone::Hand);
            let x = enter(&mut g, &c.def);
            trigger(&mut g);
            resolve(&mut g);
            assert_eq!(g.exile.len(), 1);
            for color in [U, R] {
                g.untap(x);
                let mut dm = Paint::new(color);
                let a = compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::ActivateManaAbility{source,..} if *source==x))
                    .unwrap();
                act(&mut g, A, a, &mut dm).unwrap();
            }
            let p = &g.player(A).unwrap().mana_pool;
            assert_eq!((p.red, p.blue), (1, 1));
        }
        41494 => {
            for h in [N, R, W.union(R), W.union(R).union(G), all()] {
                let d = CardDefinitionBuilder::new(CardId::new(), "Spell")
                    .card_types(vec![Artifact])
                    .mana_cost(ManaCost::from_generic(1))
                    .color_indicator(h)
                    .build();
                g.create_object_from_definition(&d, A, Zone::Library);
            }
            spell(&mut g, &c.def, vec![]);
            assert_eq!(g.exile.len(), 5);
            for &id in g.exile.iter() {
                assert_eq!(
                    cast_action(&g, id).is_some(),
                    g.current_colors(id) == Some(W.union(R).union(G))
                );
            }
        }
        45587 => {
            for h in [
                U,
                R.union(U),
                R.union(U),
                R.union(G),
                R.union(G).union(U),
                N,
            ] {
                g.create_object_from_definition(&body(h), A, Zone::Library);
            }
            let x = put(&mut g, &c.def);
            use_ability(&mut g, c, x, 0, vec![]);
            resolve(&mut g);
            let h = &g.player(A).unwrap().hand;
            assert_eq!(h.len(), 2);
            for hue in [U.union(R), G.union(R)] {
                assert!(h.iter().any(|&id| g.current_colors(id) == Some(hue)));
            }
        }
        _ => unreachable!(),
    }
}
fn door(c: &Case) {
    for (old, now, want) in [
        (N, N, Some(R)),
        (G, G, Some(U.union(R))),
        (N, G, Some(U.union(R))),
        (G, all(), None),
    ] {
        let mut g = game();
        let x = put(&mut g, &c.def);
        let y = unit(&mut g, A, old);
        if old != now {
            set(&mut g, y, now);
        }
        for hue in [R, R.union(U), all()] {
            g.create_object_from_definition(&body(hue), A, Zone::Library);
        }
        fund(&mut g, "1");
        let a = activate(&g, x).unwrap();
        act(&mut g, A, a, &mut First).unwrap();
        assert!(!g.battlefield.contains(&y));
        resolve(&mut g);
        assert_eq!(
            g.player(A).unwrap().library.len(),
            3 - usize::from(want.is_some())
        );
        assert_eq!(g.stack.len(), usize::from(want.is_some()));
        if let Some(color) = want {
            assert_eq!(g.current_colors(g.stack[0].object_id), Some(color));
        }
    }
}
fn blocked(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let red = unit(&mut g, B, R);
    let black = unit(&mut g, B, K);
    enter(&mut g, &inert(&[Land]));
    trigger(&mut g);
    resolve(&mut g);
    attack(&mut g, &[x]);
    let can = |g: &GameState, y| {
        ironsmith::combat_state::declare_blockers(g, &mut g.combat.clone().unwrap(), vec![(y, x)])
            .is_ok()
    };
    assert!(can(&g, black) && !can(&g, red));
    set(&mut g, x, R);
    assert!(!can(&g, black) && can(&g, red));
    let mut co = g.combat.clone().unwrap();
    ironsmith::combat_state::declare_blockers(&g, &mut co, vec![(red, x)]).unwrap();
    g.combat = Some(co);
    set(&mut g, x, U);
    sba(&mut g);
    assert_eq!(
        g.combat.as_ref().unwrap().blockers.get(&x),
        Some(&vec![red])
    );
}
fn defend(c: &Case) {
    let mut g = game();
    let y = if c.id == 60593 {
        put(&mut g, &c.def)
    } else {
        let x = unit(&mut g, A, N);
        let t = put(&mut g, &c.def);
        assert!(g.attach_object_to_target(t, Object(x)));
        x
    };
    g.refresh_continuous_state().unwrap();
    let m = unit(&mut g, B, R.union(U));
    let r = unit(&mut g, B, R);
    assert!(!legal(&g, m, y) && legal(&g, r, y));
    bolt(&mut g, m, ChooseSpec::SpecificObject(y));
    assert_eq!(g.damage_on(y), 0);
    attack(&mut g, &[y]);
    let can = |id| {
        ironsmith::combat_state::declare_blockers(&g, &mut g.combat.clone().unwrap(), vec![(id, y)])
            .is_ok()
    };
    assert!(can(r) && !can(m));
}
fn emrakul(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let s = g.create_object_from_definition(&fixture("Holy Strength"), B, Zone::Stack);
    assert!(!legal(&g, s, x));
    if c.id == 20600 {
        let y = g.create_object_from_definition(&fixture("Serra Angel"), B, BF);
        assert!(legal(&g, y, x));
        attack(&mut g, &[x]);
        assert!(
            ironsmith::combat_state::declare_blockers(
                &g,
                &mut g.combat.clone().unwrap(),
                vec![(y, x)]
            )
            .is_ok()
        );
    } else {
        let aura = g.move_object_by_effect(s, BF).unwrap();
        assert!(g.attach_object_to_target(aura, Object(x)));
        sba(&mut g);
        assert_eq!(g.object(aura).unwrap().attached_to, Some(Object(x)));
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "price" => price(c),
        "changed" => changed(c),
        "shades" => shades(c),
        "colorless" => colorless(c),
        "menu" => menu(c),
        "permission" => permission(c),
        "disguise" => disguise(c),
        "door" => door(c),
        "blocked" => blocked(c),
        "defend" => defend(c),
        "emrakul" => emrakul(c),
        _ => unreachable!(),
    }
}
