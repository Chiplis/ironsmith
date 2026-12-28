//! Flesh through Fortunate Few: independent card-specific resolution and cost probes.
use super::myriad::{act as action, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, AttackerInfo,
    CardType::*,
    ChooseSpec, Color, ColorSet, CombatState, DecisionMaker, Effect, LegalAction, ManaCost,
    OptionalCostsPaid, StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
    ability::ActivatedAbilityRuntimeExt,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker,
    decisions::context::{
        BooleanContext, ColorsContext, NumberContext, SelectObjectsContext, SelectOptionsContext,
        TargetsContext,
    },
    game_loop::{
        build_target_assignments, check_and_apply_sbas, execute_combat_damage_step,
        extract_target_requirements_from_program_with_modes, generate_and_queue_step_triggers,
        put_triggers_on_stack_with_dm, queue_combat_damage_triggers, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    special_actions::perform_activate_mana_ability,
    triggers::check_state_triggers,
};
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
fn combat(id: ObjectId) -> CombatState {
    let mut t = CombatState::default();
    t.attackers.push(AttackerInfo {
        creature: id,
        target: AttackTarget::Player(B),
    });
    t
}
fn plain() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Test vampire")
        .card_types(vec![CardType::Creature])
        .subtypes(vec![Subtype::Vampire])
        .power_toughness(PowerToughness::fixed(2, 6))
        .build()
}
fn named(n: &str, r: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":r,"faces":[n]})).remove(0)
}
fn put(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(d, p, Zone::Battlefield)
}
fn act(g: &mut GameState, p: PlayerId, effects: Vec<Effect>) {
    let src = g.create_object_from_definition(&plain(), p, Zone::Exile);
    resolve(g, StackEntry::ability(src, p, effects));
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn drain(g: &mut GameState, id: ObjectId) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == id);
    q
}
const BF: Zone = Zone::Battlefield;
const P: CounterType = CounterType::PlusOnePlusOne;
fn unit(g: &mut GameState, p: PlayerId, power: i32, t: i32) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Guard")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(power, t))
        .build();
    put(g, &d, p)
}
fn hit(g: &mut GameState, src: ObjectId, p: PlayerId, n: i32) {
    effect(
        g,
        src,
        Effect::deal_damage(n, ChooseSpec::SpecificPlayer(p)),
    );
}
fn wound(g: &mut GameState, src: ObjectId, id: ObjectId, n: i32) {
    effect(
        g,
        src,
        Effect::deal_damage(n, ChooseSpec::SpecificObject(id)),
    );
}
fn stock(g: &mut GameState, n: usize) {
    let d = CardDefinitionBuilder::new(CardId::new(), "Page")
        .card_types(vec![Land])
        .build();
    for _ in 0..n {
        g.create_object_from_definition(&d, A, Zone::Library);
    }
}
fn refresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap();
}
fn attach(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    refresh(g);
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let id = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(id, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    refresh(g);
}
fn sba(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    check_and_apply_sbas(g, &mut q).unwrap();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn step(g: &mut GameState, upkeep: bool) -> TriggerQueue {
    g.turn.phase = if upkeep {
        Phase::Beginning
    } else {
        Phase::Ending
    };
    g.turn.step = Some(if upkeep { Step::Upkeep } else { Step::End });
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    q
}
#[derive(Default)]
struct Pick {
    to: Option<Target>,
    decline: bool,
    choice: Option<ObjectId>,
    limit: Option<usize>,
    seen: Vec<Vec<ObjectId>>,
    seats: Vec<PlayerId>,
    red: bool,
    mode: Option<usize>,
}
impl DecisionMaker for Pick {
    fn decide_colors(&mut self, _: &GameState, c: &ColorsContext) -> Vec<Color> {
        vec![if self.red { Color::Red } else { Color::White }; c.count as usize]
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(id) = self.choice {
            if let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.object_id == Some(id))
            {
                return vec![o.index];
            }
        }
        if let Some(i) = self.mode {
            if c.min == 0 {
                return vec![c.options.iter().filter(|o| o.legal).nth(i).unwrap().index];
            }
        }
        SelectFirstDecisionMaker.decide_options(g, c)
    }

    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        if self.decline { 0 } else { 3.min(c.max) }
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.decline && c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut ids = c
            .candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .collect::<Vec<_>>();
        self.seats.push(c.player);
        self.seen.push(ids.clone());
        if let Some(id) = self.choice {
            ids.sort_by_key(|x| *x != id);
        }
        let n = self
            .limit
            .unwrap_or(if self.decline { c.min } else { 1 })
            .max(c.min)
            .min(c.max.unwrap_or(ids.len()));
        ids.truncate(n);
        ids
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(t) = self.to {
            assert!(c.requirements[0].legal_targets.contains(&t));
            vec![t]
        } else {
            SelectFirstDecisionMaker.decide_targets(g, c)
        }
    }
}
fn pop(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn run_queue(g: &mut GameState, mut q: TriggerQueue, n: usize, to: Option<Target>) {
    assert_eq!(q.entries.len(), n);
    let mut dm = Pick {
        to,
        ..Default::default()
    };
    put_triggers_on_stack_with_dm(g, &mut q, &mut dm).unwrap();
    assert_eq!(g.stack.len(), n);
    for _ in 0..n {
        pop(g, &mut dm);
    }
}
fn damage_step(g: &mut GameState, t: CombatState) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    g.combat = Some(t.clone());
    let ev = execute_combat_damage_step(g, &t, false);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(g, &ev, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn blocked(x: ObjectId, y: ObjectId) -> CombatState {
    let mut t = combat(x);
    t.blockers.insert(x, vec![y]);
    t.blocked_attackers.insert(x);
    t
}
fn stack(g: &mut GameState, mut q: TriggerQueue, n: usize, to: Option<Target>) {
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut Pick {
            to,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(g.stack.len(), n);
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
fn count(g: &GameState, p: PlayerId) -> usize {
    g.battlefield
        .iter()
        .filter(|&&i| g.current_controller(i) == Some(p))
        .count()
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn ty(t: Subtype, a: i32, b: i32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Example")
        .card_types(vec![Creature])
        .subtypes(vec![t])
        .power_toughness(PowerToughness::fixed(a, b))
        .build()
}
fn typed(g: &mut GameState, p: PlayerId, t: Subtype) -> ObjectId {
    put(g, &ty(t, 2, 7), p)
}
fn grant(g: &mut GameState, id: ObjectId, a: StaticAbility) {
    change(g, id, Modification::AddAbility(a));
}
fn from(mut q: TriggerQueue, id: ObjectId) -> TriggerQueue {
    q.entries.retain(|x| x.source == id);
    q
}
fn cast(g: &mut GameState, d: &CardDefinition, p: PlayerId, x: u32, ts: Vec<Target>) {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    resolve(g, StackEntry::new(id, p).with_x(x).with_targets(ts));
}
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) -> StackEntry {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    let mut e = StackEntry::new(id, p).with_targets(ts);
    let req = extract_target_requirements_from_program_with_modes(
        g,
        d.spell_effect.as_ref().unwrap(),
        p,
        Some(id),
        None,
    );
    if req.len() > 1 {
        e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
    }
    e
}
fn gone(g: &mut GameState, id: ObjectId) {
    g.move_object_by_effect(id, Zone::Exile).unwrap();
}
fn card(t: CardType) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Object")
        .card_types(vec![t])
        .mana_cost(ManaCost::from_generic(3))
        .build()
}
fn color(g: &mut GameState, x: ObjectId, set: ColorSet) {
    change(g, x, Modification::SetColors(set));
}
fn activated(g: &GameState, x: ObjectId) -> LegalAction {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
        .expect("activation available")
}
fn state(g: &mut GameState, n: usize) {
    let (entries, active) = check_state_triggers(g, &[]);
    g.effect_store.active_state_trigger_conditions = active;
    assert_eq!(
        entries.len(),
        n,
        "state trigger, stack size {}",
        g.stack.len()
    );
    let mut q = TriggerQueue::new();
    for t in entries {
        q.add(t);
    }
    put_triggers_on_stack_with_dm(g, &mut q, &mut SelectFirstDecisionMaker).unwrap();
}
fn activate(g: &mut GameState, id: ObjectId, dm: &mut Pick) {
    let a = activated(g, id);
    action(g, A, a, dm).unwrap();
}
fn legal(g: &GameState, p: PlayerId, x: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
}
fn play(g: &mut GameState, d: &CardDefinition, dm: &mut Pick) -> ObjectId {
    let x = g.create_object_from_definition(d, A, Zone::Hand);
    let key = g.object(x).unwrap().stable_id;
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
        .unwrap();
    action(g, A, a, dm).unwrap();
    g.find_object_by_stable_id(key).unwrap()
}
fn enter(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let id = g.create_object_from_definition(d, A, Zone::Hand);
    g.move_object_by_effect(id, BF).unwrap()
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn attack(g: &mut GameState, x: ObjectId) -> bool {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    g.remove_summoning_sickness(x);
    refresh(g);
    let mut cs = CombatState::default();
    let mut q = TriggerQueue::new();
    let r = ironsmith::game_loop::apply_attacker_declarations_with_dm(
        g,
        &mut cs,
        &mut q,
        &[AttackerDeclaration {
            creature: x,
            target: AttackTarget::Player(B),
        }],
        &mut Pick::default(),
    );
    let yes = r.is_ok() && cs.attackers.iter().any(|a| a.creature == x);
    g.combat = Some(cs);
    yes
}
fn flesh(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let mut dm = Pick::default();
        match c.id {
            24384 => {
                let lord = named("Lord of Extinction", "lord-of-extinction");
                let id = g.create_object_from_definition(&lord, A, Zone::Graveyard);
                let v = unit(&mut g, A, 1, 3);
                for _ in 0..if alt { 3 } else { 1 } {
                    g.create_object_from_definition(&plain(), B, Zone::Graveyard);
                }
                let n = if alt { 4 } else { 2 };
                assert_eq!(g.current_power(id), Some(n));
                let e = spell(
                    &mut g,
                    &c.faces[0],
                    A,
                    vec![Target::Object(id), Target::Object(v)],
                );
                resolve(&mut g, e);
                assert_eq!(g.counter_count(v, P), n as u32);
            }
            24394 => {
                let v = unit(&mut g, B, 2, 4);
                let fuel = unit(&mut g, A, 2, 3);
                if alt {
                    grant(&mut g, v, StaticAbility::indestructible());
                }
                g.move_object_by_effect(fuel, Zone::Graveyard).unwrap();
                cast(&mut g, &c.def, A, 0, vec![Target::Object(v)]);
                assert_eq!(
                    (life(&g, B), g.battlefield.contains(&v)),
                    if alt { (19, true) } else { (18, false) }
                );
            }
            24402 => {
                let v = unit(&mut g, A, 1, if alt { 2 } else { 3 });
                let s = enter(&mut g, &c.def);
                let mut q = drain(&mut g, s);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
                assert_eq!(g.stack.len(), usize::from(alt));
                if alt {
                    assert_eq!(g.stack[0].targets, vec![Target::Object(v)]);
                    dm.decline = true;
                    pop(&mut g, &mut dm);
                    assert!(g.battlefield.contains(&v));
                }
            }
            24403 => {
                fund(&mut g, "1bb");
                let h = g.create_object_from_definition(&c.def, A, Zone::Hand);
                assert!(!legal(&g, A, h));
                let s = g.move_object_by_effect(h, BF).unwrap();
                for t in [Artifact, Creature] {
                    let d = CardDefinitionBuilder::new(CardId::new(), "Choice")
                        .card_types(vec![t])
                        .mana_cost(ManaCost::from_generic(if t == Creature && alt {
                            3
                        } else {
                            4
                        }))
                        .power_toughness(PowerToughness::fixed(2, 2))
                        .build();
                    g.create_object_from_definition(&d, A, Zone::Library);
                }
                activate(&mut g, s, &mut dm);
                assert!(!g.battlefield.contains(&s));
                pop(&mut g, &mut dm);
                assert_eq!(count(&g, A), usize::from(!alt));
                if !alt {
                    assert!(g.current_is_creature(g.battlefield[0]));
                }
            }
            _ => unreachable!(),
        }
    }
}
fn ward(c: &Case) {
    let mut g = game();
    match c.id {
        24423 => {
            let v = unit(&mut g, A, 1, 3);
            let other = put(&mut g, &named("Holy Strength", "holy-strength"), A);
            attach(&mut g, other, v);
            let e = spell(&mut g, &c.def, A, vec![Target::Object(v)]);
            g.push_to_stack(e);
            pop(&mut g, &mut Pick::default());
            sba(&mut g);
            assert!(!g.battlefield.contains(&other));
            assert!(
                g.battlefield
                    .iter()
                    .any(|&x| g.object(x).unwrap().name == c.name
                        && g.object(x).unwrap().attached_to == Some(AttachmentTarget::Object(v)))
            );
        }
        24539 => {
            let v = put(&mut g, &card(Land), B);
            let aura = put(&mut g, &c.def, A);
            attach(&mut g, aura, v);
            g.remove_summoning_sickness(v);
            assert!(!legal(&g, A, v));
            g.turn.priority_player = Some(B);
            assert!(legal(&g, B, v));
        }
        24563 => {
            let v = put(&mut g, &c.def, A);
            let y = unit(&mut g, B, 2, 4);
            let aura = put(&mut g, &named("Holy Strength", "holy-strength"), A);
            attach(&mut g, aura, y);
            assert!(g.object_has_ability(v, &StaticAbility::flying()));
            change(&mut g, aura, Modification::ChangeController(B));
            assert!(!g.object_has_ability(v, &StaticAbility::flying()));
        }
        _ => unreachable!(),
    }
}
fn flood(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let mut dm = Pick::default();
        match c.id {
            24464 => {
                let s = put(&mut g, &named("Thought Gorger", "thought-gorger"), A);
                for _ in 0..3 {
                    unit(&mut g, A, 1, 1);
                }
                let y = g.create_object_from_definition(
                    &named("Elvish Visionary", "elvish-visionary"),
                    A,
                    Zone::Hand,
                );
                let key = g.object(y).unwrap().stable_id;
                dm.choice = Some(y);
                let e = spell(&mut g, &c.def, A, vec![]);
                g.push_to_stack(e);
                pop(&mut g, &mut dm);
                assert!(g.stack.is_empty());
                assert!(!g.battlefield.contains(&s));
                assert!(
                    g.battlefield
                        .contains(&g.find_object_by_stable_id(key).unwrap())
                );
                let q = pending(&mut g);
                stack(&mut g, q, 2, None);
                break;
            }
            24465 => {
                let h = named("Hellspark Elemental", "hellspark-elemental");
                let id = g.create_object_from_definition(&h, A, Zone::Graveyard);
                fund(&mut g, "1r");
                activate(&mut g, id, &mut dm);
                pop(&mut g, &mut dm);
                for _ in 0..if alt { 3 } else { 2 } {
                    unit(&mut g, A, 1, 1);
                }
                let e = spell(&mut g, &c.def, A, vec![]);
                g.push_to_stack(e);
                pop(&mut g, &mut dm);
                assert_eq!(g.exile.len(), 1);
                assert_eq!(count(&g, A), usize::from(alt));
            }
            24468 => {
                let x = put(&mut g, &c.def, A);
                state(&mut g, 0);
                grant(&mut g, x, StaticAbility::flying());
                state(&mut g, 1);
                state(&mut g, 0);
                g.pop_from_stack().unwrap();
                state(&mut g, 1);
                pop(&mut g, &mut dm);
                assert!(!g.battlefield.contains(&x));
                break;
            }
            24472 => {
                let s = put(&mut g, &c.def, A);
                if alt {
                    put(&mut g, &card(Enchantment), A);
                }
                assert_eq!(attack(&mut g, s), alt);
                if alt {
                    assert_eq!(hand(&g, A), 1);
                    g.combat = None;
                    g.untap(s);
                    assert!(!attack(&mut g, s));
                }
            }
            24478 | 24479 => {
                let s = put(&mut g, &c.def, A);
                stock(&mut g, 8);
                hit(&mut g, s, B, 2);
                g.turn.phase = Phase::NextMain;
                let ev = ironsmith::TriggerEvent::new_with_provenance(
                    ironsmith::events::BeginningOfPostcombatMainPhaseEvent::new(A),
                    Default::default(),
                );
                let mut q = TriggerQueue::new();
                for t in ironsmith::check_triggers(&g, &ev) {
                    q.add(t);
                }
                stack(&mut g, q, 1, None);
                if alt {
                    act(&mut g, B, vec![Effect::gain_life(8)]);
                }
                pop(&mut g, &mut dm);
                assert_eq!(g.player(A).unwrap().library.len(), 7);
                assert!(dm.seen.iter().any(|v| v.len() == 2));
            }
            _ => unreachable!(),
        }
    }
}
fn flower(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        if c.id == 24552 {
            let x = unit(&mut g, B, 3, 6);
            let e = spell(&mut g, &c.def, A, vec![Target::Object(x)]);
            for _ in 0..if alt { 9 } else { 7 } {
                g.create_object_from_definition(&plain(), B, Zone::Hand);
            }
            resolve(&mut g, e);
            assert_eq!(
                (g.current_power(x), g.current_toughness(x)),
                (Some(3), Some(6))
            );
            continue;
        }
        if c.id == 24534 {
            let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let mut paid = OptionalCostsPaid::from_costs(&c.def.optional_costs);
            paid.pay_times(0, 1);
            g.object_mut(id).unwrap().optional_costs_paid = paid.clone();
            resolve(
                &mut g,
                StackEntry::new(id, A).with_optional_costs_paid(paid),
            );
            let q = pending(&mut g);
            run_queue(&mut g, q, 1, None);
            let ids = g.battlefield.clone();
            assert_eq!(ids.len(), 2);
            let target = ids[usize::from(alt)];
            fund(&mut g, "w");
            stock(&mut g, 2);
            play(
                &mut g,
                &named("Bandage", "bandage"),
                &mut Pick {
                    to: Some(Target::Object(target)),
                    ..Default::default()
                },
            );
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack.last().unwrap().object_id, target);
            continue;
        }
        let s = put(&mut g, &c.def, A);
        if c.id == 24540 {
            let p = put(
                &mut g,
                &named("Silverblade Paladin", "silverblade-paladin"),
                A,
            );
            g.set_soulbond_pair(s, p);
            g.remove_summoning_sickness(s);
            let x = unit(&mut g, B, 1, 1);
            if alt {
                change(&mut g, p, Modification::RemoveAllAbilities);
            }
            refresh(&mut g);
            assert_eq!(g.soulbond_partner(s), Some(p));
            assert_eq!(ironsmith::can_attack(g.object(s).unwrap(), &g), !alt);
            assert_eq!(
                ironsmith::can_block(g.object(x).unwrap(), g.object(s).unwrap(), &g),
                !alt
            );
        } else {
            if alt {
                let x = unit(&mut g, B, 1, 1);
                wound(&mut g, x, s, 1);
            }
            let n = g.current_toughness(s).unwrap() - i32::from(alt);
            for i in 1..=n {
                assert!(legal(&g, A, s));
                resolve(&mut g, ability(c, s, true, false));
                sba(&mut g);
                assert_eq!(g.battlefield.contains(&s), i < n);
            }
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            assert!(!legal(&g, A, s));
        }
    }
}
fn flurry(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        match c.id {
            24555 | 24556 => {
                let x = unit(&mut g, A, 2, 4);
                let y = unit(&mut g, A, 1, 3);
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                if c.id == 24555 || alt {
                    let mut t = combat(x);
                    t.attackers.push(AttackerInfo {
                        creature: y,
                        target: AttackTarget::Player(B),
                    });
                    g.combat = Some(t);
                }
                let e = spell(&mut g, &c.def, B, vec![]);
                if c.id == 24555 && alt {
                    gone(&mut g, x);
                }
                if c.id == 24556 && alt {
                    g.combat = None;
                    g.turn.phase = Phase::NextMain;
                    g.turn.step = None;
                }
                resolve(&mut g, e);
                assert_eq!(
                    count(&g, B),
                    if c.id == 24556 {
                        0
                    } else if alt {
                        1
                    } else {
                        2
                    }
                );
            }
            24564 | 24565 => {
                for p in [A, B] {
                    for _ in 0..4 {
                        g.create_object_from_definition(&plain(), p, Zone::Hand);
                        g.create_object_from_definition(&plain(), p, Zone::Library);
                    }
                }
                let n = if alt { 2 } else { 0 };
                let mut dm = Pick {
                    limit: Some(n),
                    ..Default::default()
                };
                let e = spell(&mut g, &c.def, A, vec![]);
                g.push_to_stack(e);
                pop(&mut g, &mut dm);
                assert_eq!(dm.seats, vec![A, B]);
                assert_eq!((hand(&g, A), hand(&g, B)), (5, 4));
                assert_eq!(
                    (
                        g.player(A).unwrap().graveyard.len(),
                        g.player(B).unwrap().graveyard.len()
                    ),
                    (n + 1, n)
                );
            }
            24587 | 24588 => {
                let v = typed(&mut g, A, Subtype::Spacecraft);
                change(&mut g, v, Modification::AddCardTypes(vec![Artifact]));
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                g.combat = Some(combat(v));
                let e = spell(&mut g, &c.def, A, vec![Target::Object(v)]);
                if alt {
                    unit(&mut g, A, 1, 1);
                }
                resolve(&mut g, e);
                assert_eq!(g.damage_on(v), if alt { 4 } else { 3 });
            }
            _ => unreachable!(),
        }
    }
}
fn copies(c: &Case) {
    let mut g = game();
    if c.id == 24610 {
        let id = unit(&mut g, B, 2, 6);
        g.add_counters(id, P, 3).unwrap();
        let y = g.move_object_by_effect(id, Zone::Graveyard).unwrap();
        cast(&mut g, &c.def, A, 1, vec![Target::Object(y)]);
        let x = g.battlefield[0];
        assert_eq!(g.object(x).unwrap().kind, ironsmith::ObjectKind::Token);
        assert_eq!(
            (g.current_power(x), g.current_toughness(x)),
            (Some(2), Some(6))
        );
        assert_eq!(g.counter_count(x, P), 0);
        return;
    }
    let d = if c.id == 24673 {
        named("Servant of the Scale", "servant-of-the-scale")
    } else {
        plain()
    };
    let x = g.create_token_object_from_definition(&d, A, BF);
    g.tap(x);
    g.add_counters(x, P, 3).unwrap();
    change(
        &mut g,
        x,
        Modification::ModifyPowerToughness {
            power: 2,
            toughness: 2,
        },
    );
    color(&mut g, x, ColorSet::RED);
    cast(&mut g, &c.def, A, 2, vec![Target::Object(x)]);
    assert_eq!(count(&g, A), 3);
    assert_eq!(life(&g, A), 23);
    for &y in &g.battlefield {
        if y != x {
            assert!(!g.is_tapped(y));
            assert_eq!(g.object(y).unwrap().name, d.card.name);
            assert_eq!(g.counter_count(y, P), u32::from(c.id == 24673));
            if c.id != 24673 {
                assert_eq!(g.current_colors(y), Some(ColorSet::COLORLESS));
                assert_eq!(g.current_power(y), Some(2));
            }
        }
    }
}
fn mana(c: &Case) {
    let mut g = game();
    let s = put(&mut g, &c.def, A);
    let d = CardDefinitionBuilder::new(CardId::new(), "Fuel")
        .mana_cost(ManaCost::from_generic(4))
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(1, 1))
        .build();
    let x = put(&mut g, &d, A);
    let idx = g
        .current_abilities(s)
        .unwrap()
        .iter()
        .position(
            |a| matches!(&a.kind,AbilityKind::Activated(t) if t.is_runtime_mana_ability(&g,s,A)),
        )
        .unwrap();
    let mut dm = Pick {
        red: true,
        choice: Some(x),
        ..Default::default()
    };
    perform_activate_mana_ability(&mut g, A, s, idx, &mut dm).unwrap();
    assert!(!g.battlefield.contains(&x));
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 5);
    if c.id == 24649 {
        dm.mode = Some(0);
        let id = play(&mut g, &named("Pouncing Kavu", "pouncing-kavu"), &mut dm);
        assert!(g.object(id).unwrap().optional_costs_paid.was_kicked());
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    } else {
        let id = play(&mut g, &named("Ember Hauler", "ember-hauler"), &mut dm);
        let leak = named("Mana Leak", "mana-leak");
        let e = spell(&mut g, &leak, B, vec![Target::Object(id)]);
        resolve(&mut g, e);
        assert!(g.stack.is_empty());
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 3);
    }
}
fn force(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let mut dm = Pick::default();
        match c.id {
            24699 | 24700 => {
                let s = put(&mut g, &c.def, B);
                let mut e = ability(c, s, false, false);
                e.controller = B;
                resolve(&mut g, e);
                if c.id == 24700 {
                    gone(&mut g, s);
                }
                let y = unit(&mut g, A, 1, 1);
                if alt {
                    fund(&mut g, "2");
                }
                assert_eq!(attack(&mut g, y), alt);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            }
            24707 => {
                let x = put(&mut g, &c.def, A);
                let y = put(&mut g, &c.def, A);
                let z = unit(&mut g, B, 3, 5);
                let id = if alt { y } else { x };
                dm.choice = Some(id);
                g.push_to_stack(StackEntry::ability(
                    z,
                    B,
                    vec![Effect::deal_damage(3, ChooseSpec::SpecificPlayer(A))],
                ));
                pop(&mut g, &mut dm);
                assert_eq!(life(&g, A), 20);
                assert_eq!(g.counter_count(id, CounterType::Depletion), 3);
                assert_eq!(
                    g.counter_count(if alt { x } else { y }, CounterType::Depletion),
                    0
                );
            }
            24708 => {
                let s = put(&mut g, &c.def, A);
                let x = unit(&mut g, B, 1, 2);
                hit(&mut g, x, A, 6);
                assert_eq!(g.counter_count(s, CounterType::Depletion), 6);
                // Resolution already captured the state trigger at the
                // instruction boundary. A fresh scan suppresses duplicates.
                let mut q = drain(&mut g, s);
                assert_eq!(q.entries.len(), 1);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
                assert_eq!(g.stack.len(), 1);
                hit(&mut g, x, A, 2);
                assert_eq!(g.counter_count(s, CounterType::Depletion), 8);
                assert_eq!(life(&g, A), 20);
                assert!(drain(&mut g, s).entries.is_empty());
                pop(&mut g, &mut dm);
                assert!(!g.battlefield.contains(&s));
                break;
            }
            24711 => {
                let old = unit(&mut g, A, 1, 2);
                g.next_turn();
                g.next_turn();
                let x = enter(&mut g, &card(Artifact));
                let y = enter(&mut g, &plain());
                change(&mut g, x, Modification::AddCardTypes(vec![Creature]));
                change(
                    &mut g,
                    x,
                    Modification::SetPowerToughness {
                        power: 2.into(),
                        toughness: 2.into(),
                        sublayer: ironsmith::continuous::PtSublayer::Setting,
                    },
                );
                change(&mut g, y, Modification::SetCardTypes(vec![Artifact]));
                cast(&mut g, &c.def, A, 0, vec![]);
                assert!(g.battlefield.contains(&old));
                assert!(g.battlefield.contains(&y));
                assert!(!g.battlefield.contains(&x));
                break;
            }
            24716 => {
                let s = put(&mut g, &c.def, B);
                stock(&mut g, 9);
                fund(&mut g, "1");
                play(&mut g, &named("Sol Ring", "sol-ring"), &mut dm);
                if g.stack.len() == 1 {
                    let mut q = drain(&mut g, s);
                    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
                }
                assert_eq!(g.stack.len(), 2);
                dm.decline = true;
                pop(&mut g, &mut dm);
                assert_eq!(hand(&g, A), 7);
                break;
            }
            24718 => {
                let x = unit(&mut g, A, 5, 5);
                grant(&mut g, x, StaticAbility::trample());
                let s = put(&mut g, &c.def, B);
                let mut t = if alt {
                    let b = unit(&mut g, B, 1, 1);
                    blocked(x, b)
                } else {
                    combat(x)
                };
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareBlockers);
                t.block_declaration_complete = true;
                g.combat = Some(t.clone());
                if !alt {
                    dm.choice = Some(x);
                }
                let mut e = ability(c, s, true, false);
                e.controller = B;
                g.push_to_stack(e);
                pop(&mut g, &mut dm);
                if alt {
                    assert!(!dm.seen.iter().any(|v| v.contains(&x)));
                }
                damage_step(&mut g, t);
                assert_eq!(life(&g, B), if alt { 16 } else { 19 });
            }
            _ => unreachable!(),
        }
    }
}
fn forge(c: &Case) {
    let mut g = game();
    let mut dm = Pick::default();
    for f in &c.faces {
        g.register_linked_face_definition(f);
    }
    let s = put(&mut g, &c.def, A);
    match c.id {
        24743 => {
            g.remove_summoning_sickness(s);
            g.add_counters(s, CounterType::Omen, 3).unwrap();
            g.tap(s);
            let q = step(&mut g, false);
            stack(&mut g, q, 1, None);
            pop(&mut g, &mut dm);
            assert!(!g.is_tapped(s));
            assert_eq!(g.current_name(s).as_deref(), Some("Forsaken Thresher"));
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            assert!(dm.seen.is_empty());
        }
        24773 => {
            for (name, route, n) in [
                ("Gut Shot", "gut-shot", 1),
                ("Shock", "shock", 2),
                ("Lightning Bolt", "lightning-bolt", 2),
            ] {
                let before = life(&g, A);
                cast(&mut g, &named(name, route), B, 0, vec![Target::Player(A)]);
                assert_eq!(life(&g, A), before - n);
            }
        }
        24777 => {
            let y = unit(&mut g, A, 1, 1);
            let equip = put(&mut g, &named("Bonesplitter", "bonesplitter"), A);
            let r = put(&mut g, &named("Rabbit Battery", "rabbit-battery"), A);
            refresh(&mut g);
            assert!(!legal(&g, A, r));
            assert!(legal(&g, A, equip));
            fund(&mut g, "r");
            assert!(legal(&g, A, r));
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::BeginCombat);
            assert!(!legal(&g, A, r));
            assert!(legal(&g, A, equip));
            dm.to = Some(Target::Object(y));
            activate(&mut g, equip, &mut dm);
            pop(&mut g, &mut dm);
            assert_eq!(g.current_power(y), Some(3));
        }
        24792 => {
            let own = unit(&mut g, A, 1, 8);
            assert!(attack(&mut g, s));
            fund(&mut g, "1r");
            dm.to = Some(Target::Object(own));
            activate(&mut g, s, &mut dm);
            pop(&mut g, &mut dm);
            assert_eq!(g.damage_on(own), 1);
        }
        _ => unreachable!(),
    }
}
fn forgot(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let mut dm = Pick::default();
        match c.id {
            24802 => {
                let x = put(&mut g, &c.def, A);
                g.add_counters(x, P, 3).unwrap();
                let q = step(&mut g, true);
                stack(&mut g, q, 1, None);
                assert!(g.stack[0].targets.is_empty());
                let y = unit(&mut g, A, 1, 3);
                grant(&mut g, y, StaticAbility::shroud());
                pop(&mut g, &mut dm);
                let n = g.counter_count(y, P);
                assert!(n > 0);
                assert_eq!(n + g.counter_count(x, P), 3);
                break;
            }
            24806 => {
                let id = g.create_object_from_definition(&plain(), A, Zone::Graveyard);
                let key = g.object(id).unwrap().stable_id;
                for _ in 0..2 {
                    let x = g.find_object_by_stable_id(key).unwrap();
                    dm.choice = Some(x);
                    dm.decline = true;
                    let e = spell(&mut g, &c.def, A, vec![Target::Player(B)]);
                    g.push_to_stack(e);
                    pop(&mut g, &mut dm);
                    let y = g.find_object_by_stable_id(key).unwrap();
                    assert!(g.player(A).unwrap().hand.contains(&y));
                    g.move_object_by_effect(y, Zone::Graveyard).unwrap();
                }
                break;
            }
            24811 => {
                let s = put(&mut g, &c.def, A);
                resolve(&mut g, ability(c, s, true, true));
                assert!(g.current_is_creature(s));
                if alt {
                    grant(
                        &mut g,
                        s,
                        StaticAbility::can_block_additional_creature_each_combat(1),
                    );
                }
                g.turn.active_player = B;
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareBlockers);
                let mut cs = CombatState::default();
                let mut pairs = vec![];
                for _ in 0..3 {
                    let x = unit(&mut g, B, 2, 3);
                    cs.attackers.push(AttackerInfo {
                        creature: x,
                        target: AttackTarget::Player(A),
                    });
                    pairs.push((s, x));
                }
                g.combat = Some(cs.clone());
                assert!(
                    ironsmith::combat_state::declare_blockers(
                        &g,
                        &mut cs.clone(),
                        pairs[..2].to_vec()
                    )
                    .is_ok()
                );
                assert_eq!(
                    ironsmith::combat_state::declare_blockers(&g, &mut cs, pairs).is_ok(),
                    alt
                );
            }
            24830 => {
                let s = put(&mut g, &c.def, A);
                let x =
                    g.create_object_from_definition(&ty(Subtype::Spirit, 1, 1), A, Zone::Graveyard);
                let y =
                    g.create_object_from_definition(&ty(Subtype::Spirit, 1, 1), A, Zone::Graveyard);
                g.move_object_by_effect(s, Zone::Graveyard).unwrap();
                let mut q = pending(&mut g);
                assert_eq!(q.entries.len(), 2);
                for target in [x, if alt { y } else { x }] {
                    let mut one = TriggerQueue::new();
                    one.entries.push(q.entries.pop().unwrap());
                    dm.to = Some(Target::Object(target));
                    put_triggers_on_stack_with_dm(&mut g, &mut one, &mut dm).unwrap();
                }
                dm.to = None;
                pop(&mut g, &mut dm);
                pop(&mut g, &mut dm);
                assert_eq!(hand(&g, A), if alt { 2 } else { 1 });
            }
            24879 => {
                let s = put(&mut g, &c.def, A);
                let id = g.create_object_from_definition(&named("Plains", "plains"), A, Zone::Hand);
                action(&mut g, A, LegalAction::PlayLand { land_id: id }, &mut dm).unwrap();
                assert!(g.stack.is_empty());
                assert_eq!(drain(&mut g, s).entries.len(), 0);
                fund(&mut g, "1");
                play(&mut g, &named("Sol Ring", "sol-ring"), &mut dm);
                if g.stack.len() == 1 {
                    let mut q = drain(&mut g, s);
                    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
                }
                assert_eq!(g.stack.len(), 2);
                pop(&mut g, &mut dm);
                assert_eq!(life(&g, A), 22);
                break;
            }
            24898 => {
                let v = unit(&mut g, A, 1, 1);
                fund(&mut g, "2w");
                play(&mut g, &c.def, &mut dm);
                let mode = g.stack[0].chosen_modes.clone().unwrap();
                assert_eq!(mode.len(), 1);
                pop(&mut g, &mut dm);
                assert_eq!(
                    (g.current_power(v), g.current_toughness(v)),
                    if mode[0] == 0 {
                        (Some(3), Some(1))
                    } else {
                        (Some(1), Some(3))
                    }
                );
                break;
            }
            _ => unreachable!(),
        }
    }
}
fn few(c: &Case) {
    let mut g = game();
    let x = unit(&mut g, A, 1, 1);
    let y = unit(&mut g, B, 2, 2);
    let z = unit(&mut g, B, 1, 1);
    if c.id == 24906 {
        grant(&mut g, y, StaticAbility::indestructible());
    }
    let e = spell(&mut g, &c.def, A, vec![]);
    g.push_to_stack(e);
    let mut dm = Pick {
        choice: Some(y),
        ..Default::default()
    };
    // Both choices and the destruction must occur in a single completed resolution.
    let mut other = g.clone();
    pop(&mut g, &mut dm);
    assert!(dm.seen.iter().any(|v| v.contains(&y)));
    if c.id == 24909 {
        pop(
            &mut other,
            &mut Pick {
                choice: Some(z),
                ..Default::default()
            },
        );
        assert!(other.battlefield.contains(&x) && other.battlefield.contains(&z));
        assert!(!other.battlefield.contains(&y));
        assert!(g.stack.is_empty() && other.stack.is_empty());
    }
    assert!(g.battlefield.contains(&x));
    assert!(g.battlefield.contains(&y));
    assert!(!g.battlefield.contains(&z));
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "flesh" => flesh(c),
        "ward" => ward(c),
        "flood" => flood(c),
        "flower" => flower(c),
        "flurry" => flurry(c),
        "copies" => copies(c),
        "mana" => mana(c),
        "force" => force(c),
        "forge" => forge(c),
        "forgot" => forgot(c),
        "few" => few(c),
        _ => unreachable!(),
    }
}
