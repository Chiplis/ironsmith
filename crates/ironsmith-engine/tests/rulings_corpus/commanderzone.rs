//! Commander identity, ownership, control and changes of zone.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, AttackerInfo,
    CardType::*,
    Color, CombatState, DecisionMaker, LegalAction, ManaCost, ManaSymbol, StackEntry, Step,
    Subtype, Supertype, Target, TriggerQueue, Until, apply_attacker_declarations,
    compute_legal_actions,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::{BlockerDeclaration, SelectFirstDecisionMaker as First},
    decisions::context::{ColorsContext, SelectObjectsContext},
    game_loop::{
        build_target_assignments, execute_combat_damage_step,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, queue_combat_damage_triggers, resolve_stack_entry_with,
        try_drain_pending_trigger_events, validate_stack_entry_targets,
    },
    ids::StableId,
    object::AttachmentTarget::Object,
    resolution::ResolutionProgram as Program,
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
fn hits(q: &TriggerQueue, x: ObjectId) -> usize {
    q.entries.iter().filter(|e| e.source == x).count()
}
fn key(g: &GameState, id: ObjectId) -> StableId {
    g.object(id).unwrap().stable_id
}
fn now(g: &GameState, s: StableId) -> ObjectId {
    g.find_object_by_stable_id(s).unwrap()
}
fn zone(g: &GameState, s: StableId) -> Zone {
    g.object(now(g, s)).unwrap().zone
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
fn from(g: &mut GameState, mut q: TriggerQueue, x: ObjectId, n: usize) {
    q.entries.retain(|e| e.source == x);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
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
fn step(g: &mut GameState, end: bool) -> TriggerQueue {
    g.turn.phase = if end { Phase::Ending } else { Phase::Combat };
    g.turn.step = Some(if end { Step::End } else { Step::BeginCombat });
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
const C: PlayerId = PlayerId(2);
fn three() -> GameState {
    let mut g = GameState::new(vec!["Alice".into(), "Bob".into(), "Carol".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn walker(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Planeswalker])
        .loyalty(10)
        .build();
    g.create_object_from_definition(&d, p, Zone::Battlefield)
}
fn designated(g: &mut GameState, d: &CardDefinition, p: PlayerId, z: Zone) -> ObjectId {
    let id = g.create_object_from_definition(d, p, z);
    g.set_as_commander(id, p);
    g.refresh_continuous_state().unwrap();
    id
}
fn leader(n: u32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), format!("Leader {n}"))
        .supertypes(vec![Supertype::Legendary])
        .card_types(vec![Creature])
        .mana_cost(ManaCost::from_generic(n))
        .power_toughness(PowerToughness::fixed(2, 5))
        .build()
}
fn control(g: &mut GameState, x: ObjectId, p: PlayerId) {
    change(g, x, Modification::ChangeController(p));
    assert_eq!(g.current_controller(x), Some(p));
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
fn activate(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
}
fn mana(g: &GameState, x: ObjectId, last: bool) -> LegalAction {
    let mut options = compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateManaAbility{source,..} if *source==x));
    if last {
        options.last().unwrap()
    } else {
        options.next().unwrap()
    }
}
struct Choose(ObjectId);
impl DecisionMaker for Choose {
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let ids: Vec<_> = c
            .candidates
            .iter()
            .filter(|v| v.legal)
            .map(|v| v.id)
            .collect();
        assert_eq!(ids.len(), 2);
        assert!(ids.contains(&self.0));
        vec![self.0]
    }
}
fn beacon(c: &Case) {
    for second in [true, false] {
        let mut g = game();
        let x = designated(&mut g, &c.def, A, Zone::Command);
        let y = designated(&mut g, &fixture("Master Chef"), A, Zone::Command);
        let a = key(&g, x);
        let b = key(&g, y);
        let id = put(&mut g, &fixture("Command Beacon"));
        let action = activate(&g, id).unwrap();
        act(&mut g, A, action, &mut First).unwrap();
        assert_eq!((zone(&g, a), zone(&g, b)), (Zone::Command, Zone::Command));
        resolve_stack_entry_with(&mut g, &mut Choose(if second { y } else { x }))
            .unwrap()
            .expect_complete();
        assert_eq!(
            (zone(&g, a), zone(&g, b)),
            if second {
                (Zone::Command, Zone::Hand)
            } else {
                (Zone::Hand, Zone::Command)
            }
        );
    }
}
struct Hue(Color);
impl DecisionMaker for Hue {
    fn decide_colors(&mut self, _: &GameState, c: &ColorsContext) -> Vec<Color> {
        let menu = c.available_colors.as_ref().unwrap();
        assert_eq!(menu.len(), 2);
        assert!(menu.contains(&Color::Red) && menu.contains(&Color::Blue));
        vec![self.0]
    }
}
fn colors(c: &Case) {
    for chosen in [Color::Red, Color::Blue] {
        let mut g = game();
        for sym in [ManaSymbol::Red, ManaSymbol::Blue] {
            let d = CardDefinitionBuilder::new(CardId::new(), "Partner")
                .card_types(vec![Creature])
                .mana_cost(ManaCost::from_symbols(vec![sym]))
                .power_toughness(PowerToughness::fixed(2, 2))
                .build();
            designated(&mut g, &d, A, Zone::Command);
        }
        let x = put(&mut g, &c.def);
        if c.id == 46934 {
            fund(&mut g, "1");
        }
        if c.id == 46934 {
            // The colorless ability can also be activated. Select the
            // identity ability explicitly rather than relying on menu order.
            let a = LegalAction::ActivateManaAbility {
                source: x,
                ability_index: 1,
            };
            assert!(compute_legal_actions(&g, A).unwrap().contains(&a));
            ironsmith::special_actions::perform_activate_mana_ability(
                &mut g,
                A,
                x,
                1,
                &mut Hue(chosen),
            )
            .unwrap();
        } else {
            let a = mana(&g, x, false);
            act(&mut g, A, a, &mut Hue(chosen)).unwrap();
        }
        let pool = &g.player(A).unwrap().mana_pool;
        assert_eq!(pool.total(), 1);
        assert_eq!(
            (pool.red, pool.blue),
            if chosen == Color::Red { (1, 0) } else { (0, 1) }
        );
    }
}
fn war(c: &Case) {
    let mut g = game();
    if c.id == 74182 {
        let d = CardDefinitionBuilder::new(CardId::new(), "Leader")
            .card_types(vec![Creature])
            .mana_cost(ManaCost::from_symbols(vec![
                ManaSymbol::Red,
                ManaSymbol::Blue,
            ]))
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        let x = designated(&mut g, &d, A, Zone::Command);
        g.move_object_by_effect(x, Zone::Library).unwrap();
    } else if c.id == 74184 {
        designated(&mut g, &leader(3), A, Zone::Command);
    }
    let x = put(&mut g, &c.def);
    fund(&mut g, "3");
    g.create_object_from_definition(&card(&[]), A, Zone::Library);
    let life = g.player(A).unwrap().life;
    if c.id == 74183 {
        assert!(activate(&g, x).is_none());
        designated(&mut g, &leader(2), A, Zone::Command);
    }
    let a = activate(&g, x).unwrap();
    act(&mut g, A, a, &mut First).unwrap();
    assert_eq!(
        life - g.player(A).unwrap().life,
        if c.id == 74182 { 2 } else { 0 }
    );
    resolve(&mut g);
    assert_eq!(g.player(A).unwrap().hand.len(), 1);
}
fn value(c: &Case) {
    for z in [Zone::Battlefield, Zone::Command, Zone::Hand] {
        if c.id == 40436 && z == Zone::Hand {
            continue;
        }
        let mut g = game();
        let x = designated(&mut g, &leader(5), A, z);
        designated(&mut g, &leader(2), A, Zone::Command);
        if z == Zone::Battlefield {
            control(&mut g, x, B);
        }
        match c.id {
            9253 => {
                let s = put(&mut g, &c.def);
                fund(&mut g, "3");
                let a = activate(&g, s).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                resolve(&mut g);
                assert_eq!(
                    (g.current_power(s), g.current_toughness(s)),
                    (Some(5), Some(5))
                );
            }
            65340 => {
                let s = put(&mut g, &c.def);
                let t = unit(&mut g, &[]);
                assert!(g.attach_object_to_target(s, Object(t)));
                g.refresh_continuous_state().unwrap();
                assert_eq!(
                    (g.current_power(t), g.current_toughness(t)),
                    (Some(7), Some(11))
                );
            }
            _ => {
                for _ in 0..7 {
                    g.create_object_from_definition(&card(&[]), A, Zone::Library);
                }
                let n = g.battlefield.len();
                spell(&mut g, &c.def, vec![]);
                assert_eq!(g.battlefield.len(), n + 5);
                assert_eq!(g.player(A).unwrap().library.len(), 2);
            }
        }
    }
}
fn visions(c: &Case) {
    for (n, cost, yes) in [
        (5, "3", true),
        (5, "2", false),
        (10, "", true),
        (10, "1", false),
    ] {
        let mut g = game();
        let x = designated(&mut g, &leader(n), A, Zone::Battlefield);
        control(&mut g, x, B);
        let id = g.create_object_from_definition(&c.def, A, Zone::Graveyard);
        let color = if c.id < 73350 { "g" } else { "b" };
        fund(
            &mut g,
            &format!("{cost}{color}{}", if n == 10 && !yes { "" } else { color }),
        );
        assert_eq!(cast_action(&g, id).is_some(), yes, "mv {n}, generic {cost}");
    }
}
fn eminence(c: &Case) {
    for (z, destination) in [
        (Zone::Battlefield, None),
        (Zone::Battlefield, Some(Zone::Command)),
        (Zone::Command, None),
        (Zone::Command, Some(Zone::Hand)),
    ] {
        let mut g = game();
        let x = designated(&mut g, &c.def, A, z);
        let t = unit(&mut g, &[Subtype::Cat, Subtype::Knight]);
        match c.id {
            2818 | 2821 => {
                let q = step(&mut g, false);
                from(&mut g, q, x, 1);
            }
            32708 | 32710 => {
                fund(&mut g, "1");
                enter(&mut g, &card(&[Subtype::Wizard]));
                trigger(&mut g);
            }
            58890 => {
                g.create_object_from_definition(&leader(3), A, Zone::Library);
                let q = attack(&mut g, &[t]);
                from(&mut g, q, x, 1);
            }
            _ => {
                let d = CardDefinitionBuilder::new(CardId::new(), "Vampire")
                    .card_types(vec![Creature])
                    .subtypes(vec![Subtype::Vampire])
                    .power_toughness(PowerToughness::fixed(2, 2))
                    .mana_cost(ManaCost::from_generic(1))
                    .build();
                let s = g.create_object_from_definition(&d, A, Zone::Hand);
                fund(&mut g, "1");
                let a = cast_action(&g, s).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                assert_eq!(g.stack.len(), 2);
            }
        }
        assert_eq!(g.stack.last().unwrap().object_id, x);
        if let Some(to) = destination {
            g.move_object_by_effect(x, to).unwrap();
        }
        let live = destination.is_none();
        let before = g.battlefield.len();
        resolve(&mut g);
        match c.id {
            2818 | 2821 => assert_eq!(g.current_power(t), Some(if live { 5 } else { 2 })),
            58890 => assert_eq!(g.player(A).unwrap().library.len(), usize::from(!live)),
            _ => {
                assert_eq!(g.battlefield.len(), before + usize::from(live));
            }
        }
    }
}
fn attack_control(c: &Case) {
    for own in [true, false] {
        let mut g = game();
        let p = if own { A } else { B };
        let x = designated(&mut g, &leader(3), p, Zone::Battlefield);
        let y = designated(&mut g, &leader(4), p, Zone::Battlefield);
        if !own {
            control(&mut g, x, A);
            control(&mut g, y, A);
        }
        let s = g.create_object_from_definition(&c.def, p, Zone::Battlefield);
        let q = attack(&mut g, &[x, y]);
        assert_eq!(hits(&q, s), 2);
        let mut g = game();
        let s = put(&mut g, &c.def);
        let x = designated(&mut g, &leader(3), B, Zone::Battlefield);
        control(&mut g, x, A);
        let q = attack(&mut g, &[x]);
        assert_eq!(hits(&q, s), 0);
    }
}
fn kediss(c: &Case) {
    for pw in [false, true] {
        let mut g = three();
        let s = put(&mut g, &c.def);
        let x = designated(&mut g, &leader(3), B, Zone::Battlefield);
        control(&mut g, x, A);
        g.remove_summoning_sickness(x);
        let mut co = CombatState::default();
        let w = walker(&mut g, B);
        co.attackers.push(AttackerInfo {
            creature: x,
            target: if pw {
                AttackTarget::Planeswalker(w)
            } else {
                AttackTarget::Player(B)
            },
        });
        g.combat = Some(co.clone());
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::CombatDamage);
        let ev = execute_combat_damage_step(&mut g, &co, false);
        let mut q = TriggerQueue::new();
        queue_combat_damage_triggers(&mut g, &ev, &mut q);
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert_eq!(hits(&q, s), usize::from(!pw));
        if pw {
            assert_eq!(g.counter_count(w, CounterType::Loyalty), 8);
        } else {
            from(&mut g, q, s, 1);
            resolve(&mut g);
            assert_eq!(g.player(C).unwrap().life, 18);
            assert_eq!(g.player(C).unwrap().commander_damage_from(x), 0);
            assert_eq!(g.player(B).unwrap().commander_damage_from(x), 2);
            assert_eq!(hits(&pending(&mut g), s), 0);
        }
    }
}
fn lieutenant(c: &Case) {
    let mut g = game();
    let s = put(&mut g, &c.def);
    let base = g.current_power(s).unwrap();
    let x = designated(&mut g, &leader(3), A, Zone::Battlefield);
    let y = g.create_object_from_definition(&leader(9), B, Zone::Battlefield);
    assert_eq!(g.current_power(s), Some(base + 2));
    for _ in 0..2 {
        g.create_object_from_definition(&card(&[]), A, Zone::Library);
    }
    let mut q = attack(&mut g, &[s]);
    match c.id {
        63130 => {
            let mut combat = g.combat.clone().unwrap();
            ironsmith::game_loop::apply_blocker_declarations(
                &mut g,
                &mut combat,
                &mut q,
                &[BlockerDeclaration {
                    blocker: y,
                    blocking: s,
                }],
                B,
            )
            .unwrap();
            g.combat = Some(combat);
        }
        16457 => q = combat_damage(&mut g, &[s]),
        _ => {}
    }
    from(&mut g, q, s, 1);
    control(&mut g, x, B);
    assert_eq!(g.current_power(s), Some(base));
    if c.id == 16457 {
        // The defending player now controls both creatures. The stolen
        // commander would go to A's graveyard, so select B's own creature.
        resolve_stack_entry_with(&mut g, &mut Choose(y))
            .unwrap()
            .expect_complete();
        assert!(!g.battlefield.contains(&y) && g.battlefield.contains(&x));
    } else {
        resolve(&mut g);
    }
    match c.id {
        63130 => assert_eq!(g.player(A).unwrap().hand.len(), 2),
        16457 => assert_eq!(g.player(B).unwrap().graveyard.len(), 1),
        _ => assert!(g.damage_on(y) == 7 || !g.battlefield.contains(&y)),
    }
}
fn drill(c: &Case) {
    for lost in [true, false] {
        let mut g = game();
        let x = designated(&mut g, &leader(2), A, Zone::Battlefield);
        let s = put(&mut g, &c.def);
        use_ability(&mut g, c, s, 0, vec![Target::Object(x)]);
        g.move_object_by_effect(if lost { x } else { s }, Zone::Exile)
            .unwrap();
        resolve(&mut g);
        assert_eq!(
            g.counter_count(if lost { s } else { x }, CounterType::PlusOnePlusOne),
            u32::from(!lost)
        );
    }
}
fn forge(c: &Case) {
    for types in [
        vec![Creature, Planeswalker],
        vec![Enchantment],
        vec![Creature],
    ] {
        let mut g = game();
        let s = put(&mut g, &c.def);
        let d = CardDefinitionBuilder::new(CardId::new(), "Gideon")
            .card_types(types.clone())
            .power_toughness(PowerToughness::fixed(3, 4))
            .loyalty(5)
            .build();
        let x = enter(&mut g, &d);
        g.set_as_commander(x, A);
        let old = g.counter_count(x, CounterType::Loyalty);
        let a = activate(&g, s).unwrap();
        act(&mut g, A, a, &mut First).unwrap();
        resolve(&mut g);
        assert_eq!(
            g.counter_count(x, CounterType::PlusOnePlusOne),
            u32::from(types.contains(&Creature))
        );
        assert_eq!(
            g.counter_count(x, CounterType::Loyalty),
            old + u32::from(types.contains(&Planeswalker))
        );
    }
}
fn arrival(c: &Case) {
    for leave in [false, true] {
        let mut g = game();
        let x = designated(&mut g, &leader(3), A, Zone::Command);
        let k = key(&g, x);
        g.record_commander_cast_from_command_zone_by(x, A);
        enter(&mut g, &c.def);
        trigger(&mut g);
        resolve(&mut g);
        assert_eq!(zone(&g, k), Zone::Battlefield);
        assert_eq!(g.commander_cast_count(x), 1);
        let t = now(&g, k);
        let mut q = step(&mut g, true);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        if leave {
            g.move_object_by_effect(t, Zone::Hand).unwrap();
        }
        resolve(&mut g);
        assert_eq!(zone(&g, k), if leave { Zone::Hand } else { Zone::Command });
    }
}
fn derevi(c: &Case) {
    for z in [
        Zone::Hand,
        Zone::Graveyard,
        Zone::Battlefield,
        Zone::Command,
    ] {
        let mut g = game();
        let x = designated(&mut g, &c.def, A, z);
        let k = key(&g, x);
        g.record_commander_cast_from_command_zone_by(x, A);
        fund(&mut g, "1gwu");
        let a = activate(&g, x);
        assert_eq!(a.is_some(), z == Zone::Command);
        if z == Zone::Command {
            assert!(cast_action(&g, x).is_none());
            act(&mut g, A, a.unwrap(), &mut First).unwrap();
            assert_eq!(zone(&g, k), Zone::Command);
            resolve(&mut g);
            assert_eq!(zone(&g, k), Zone::Battlefield);
            assert_eq!(g.commander_cast_count(x), 1);
        }
    }
}
fn cast_count(c: &Case) {
    let mut g = game();
    put(&mut g, &c.def);
    let x = designated(&mut g, &leader(1), A, Zone::Command);
    let y = designated(&mut g, &fixture("Criminal Past"), A, Zone::Command);
    g.record_commander_cast_from_command_zone_by(y, A);
    if c.id == 24647 {
        let d = CardDefinitionBuilder::new(CardId::new(), "Generic sorcery")
            .card_types(vec![Sorcery])
            .mana_cost(ManaCost::from_generic(3))
            .with_spell_effect(vec![ironsmith::Effect::gain_life(1)])
            .build();
        let s = g.create_object_from_definition(&d, A, Zone::Hand);
        fund(&mut g, "1");
        assert!(cast_action(&g, s).is_none());
        fund(&mut g, "1");
        assert!(cast_action(&g, s).is_some());
    } else {
        let t = unit(&mut g, &[Subtype::Spirit]);
        g.record_commander_cast_from_command_zone_by(y, A);
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.current_power(t), Some(4));
        fund(&mut g, "1");
        let a = cast_action(&g, x).unwrap();
        act(&mut g, A, a, &mut First).unwrap();
        assert_eq!(g.stack.len(), 1);
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.current_power(t), Some(5));
        assert_eq!(g.current_toughness(t), Some(9));
    }
}
fn tax(c: &Case) {
    let mut g = game();
    let x = designated(&mut g, &c.def, A, Zone::Command);
    g.record_commander_cast_from_command_zone_by(x, A);
    fund(&mut g, "4wwb");
    let a = cast_action(&g, x).unwrap();
    act(&mut g, A, a, &mut First).unwrap();
    assert_eq!(g.player(A).unwrap().life, 18);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 2);
}
fn stolen(c: &Case) {
    let mut g = game();
    let s = put(&mut g, &c.def);
    let p = if c.id == 14050 { A } else { B };
    let x = designated(&mut g, &leader(5), p, Zone::Battlefield);
    match c.id {
        12475 => {
            designated(&mut g, &leader(2), A, Zone::Battlefield);
            control(&mut g, x, A);
            let a = mana(&g, s, true);
            act(&mut g, A, a, &mut First).unwrap();
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 5);
        }
        14050 => {
            for _ in 0..3 {
                g.create_object_from_definition(&card(&[]), B, Zone::Graveyard);
            }
            g.create_object_from_definition(&card(&[]), A, Zone::Graveyard);
            g.refresh_continuous_state().unwrap();
            assert_eq!(g.current_power(x), Some(3));
            control(&mut g, x, B);
            assert_eq!(g.current_power(x), Some(5));
        }
        55943 => {
            fund(&mut g, "2");
            control(&mut g, x, A);
            let y = designated(&mut g, &leader(2), A, Zone::Command);
            assert!(activate(&g, s).is_none());
            let k = key(&g, y);
            g.move_object_by_effect(y, Zone::Battlefield).unwrap();
            let a = activate(&g, s).unwrap();
            act(&mut g, A, a, &mut First).unwrap();
            struct Keep;
            impl DecisionMaker for Keep {
                fn decide_boolean(
                    &mut self,
                    _: &GameState,
                    _: &ironsmith::decisions::context::BooleanContext,
                ) -> bool {
                    false
                }
            }
            resolve_stack_entry_with(&mut g, &mut Keep)
                .unwrap()
                .expect_complete();
            assert_eq!(zone(&g, k), Zone::Hand);
        }
        _ => unreachable!(),
    }
}
fn golem(c: &Case) {
    let mut g = game();
    let x = designated(&mut g, &leader(3), A, Zone::Battlefield);
    let k = key(&g, x);
    let s = put(&mut g, &c.def);
    g.remove_summoning_sickness(s);
    let q = combat_damage(&mut g, &[s]);
    from(&mut g, q, s, 1);
    g.move_object_by_effect(x, Zone::Command).unwrap();
    resolve(&mut g);
    assert_eq!(zone(&g, k), Zone::Stack);
    assert_eq!(g.commander_cast_count(x), 1);
}
fn drake(c: &Case) {
    let mut g = game();
    let s = put(&mut g, &c.def);
    let x = designated(&mut g, &leader(1), A, Zone::Command);
    let y = designated(&mut g, &leader(2), A, Zone::Command);
    for t in [x, y, y] {
        g.record_commander_cast_from_command_zone_by(t, A);
    }
    fund(&mut g, "2u");
    let a = activate(&g, s).unwrap();
    act(&mut g, A, a, &mut First).unwrap();
    resolve(&mut g);
    let d = CardDefinitionBuilder::new(CardId::new(), "Generic sorcery")
        .card_types(vec![Sorcery])
        .mana_cost(ManaCost::from_generic(1))
        .with_spell_effect(vec![ironsmith::Effect::gain_life(1)])
        .build();
    let t = g.create_object_from_definition(&d, A, Zone::Hand);
    fund(&mut g, "1");
    let a = cast_action(&g, t).unwrap();
    act(&mut g, A, a, &mut First).unwrap();
    assert_eq!(g.stack.len(), 2);
    resolve(&mut g);
    assert_eq!(g.stack.len(), 4);
    for _ in 0..4 {
        resolve(&mut g);
    }
    assert_eq!(g.player(A).unwrap().life, 24);
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "beacon" => beacon(c),
        "colors" => colors(c),
        "war" => war(c),
        "value" => value(c),
        "visions" => visions(c),
        "eminence" => eminence(c),
        "attack_control" => attack_control(c),
        "kediss" => kediss(c),
        "lieutenant" => lieutenant(c),
        "drill" => drill(c),
        "forge" => forge(c),
        "arrival" => arrival(c),
        "derevi" => derevi(c),
        "cast_count" => cast_count(c),
        "tax" => tax(c),
        "stolen" => stolen(c),
        "golem" => golem(c),
        "drake" => drake(c),
        _ => unreachable!(),
    }
}
