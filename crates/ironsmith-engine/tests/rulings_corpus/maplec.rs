//! One with the Multiverse through Oswald Fiddlebender.
use super::myriad::{act, fund};
use super::*;
use CardType::*;
use Target::{Object as O, Player as P};
use ironsmith::{
    AbilityKind, AttackTarget, ChooseSpec, ColorSet, CombatState, DecisionMaker, Effect,
    LegalAction, ManaCost, ManaSymbol, ObjectFilter, StackEntry, StaticAbility, Step, Subtype,
    Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectObjectsContext, TargetsContext},
    game_loop::{
        build_target_assignments, execute_combat_damage_step,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, queue_combat_damage_triggers, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    triggers::Trigger,
};
use ironsmith::{
    CastingMethod, Color,
    decisions::context::{
        ColorsContext, DistributeContext, NumberContext, OrderContext, SelectOptionsContext,
    },
};
const BF: Zone = Zone::Battlefield;

const PLUS: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct Pick {
    no: bool,
    targets: Vec<Target>,
    ids: Vec<ObjectId>,
    all: bool,
    colors: usize,
    order: Vec<ObjectId>,
    players: Vec<PlayerId>,
    mode: Option<usize>,
    walk: bool,
    fuse: bool,
    discards: bool,
    normal_characteristics: bool,
}
impl DecisionMaker for Pick {
    fn decide_colors(&mut self, _: &GameState, c: &ColorsContext) -> Vec<Color> {
        self.colors += 1;
        vec![Color::Blue; c.count as usize]
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        if self.no {
            c.min
        } else {
            3.clamp(c.min, c.max)
        }
    }
    fn decide_distribute(&mut self, _: &GameState, c: &DistributeContext) -> Vec<(Target, u32)> {
        vec![(self.targets[0], c.total)]
    }
    fn decide_order(&mut self, _: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        self.order = c.items.iter().rev().map(|i| i.0).collect();
        self.order.clone()
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if self.normal_characteristics
            && c.options.iter().any(|o| o.description.starts_with("Prototype:"))
        {
            return Vec::new();
        }
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.description.eq_ignore_ascii_case("blue"))
        {
            self.colors += 1;
            return vec![o.index];
        }
        if self.discards {
            if let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.description.to_lowercase().contains("discard"))
            {
                return vec![o.index];
            }
        }
        if self.fuse {
            if let Some(o) = c.options.iter().find(|o| {
                o.legal
                    && (o.description.to_lowercase().contains("fuse")
                        || o.description.contains("Wear // Tear"))
            }) {
                return vec![o.index];
            }
        }
        if c.description.to_lowercase().contains("mode") {
            if let Some(m) = self.mode {
                return vec![m];
            }
        }
        if self.walk {
            if let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.description.contains("Walker"))
            {
                self.walk = false;
                return vec![o.index];
            }
        }
        First.decide_options(g, c)
    }

    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.no && c.can_accept
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.targets.is_empty() || self.fuse {
            return First.decide_targets(g, c);
        }
        for t in &self.targets {
            assert!(c.requirements.iter().any(|r| r.legal_targets.contains(t)))
        }
        self.targets.clone()
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if self.discards {
            assert_eq!(g.player(B).unwrap().hand.len(), 2);
            assert_eq!(g.player(C).unwrap().hand.len(), 2);
        }
        self.players.push(c.player);
        if self.no && c.min == 0 {
            return vec![];
        }
        if self.all || !self.ids.is_empty() {
            return c
                .candidates
                .iter()
                .filter(|x| x.legal && (self.all || self.ids.contains(&x.id)))
                .take(c.max.unwrap_or(usize::MAX))
                .map(|x| x.id)
                .collect();
        }
        First.decide_objects(g, c)
    }
}
fn named(r: &str, n: &str) -> CardDefinition {
    subject(&json!({"route":r,"faces":[n]})).remove(0)
}
fn piece(t: CardType) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Specimen")
        .card_types(vec![t])
        .mana_cost(ManaCost::from_generic(1))
        .power_toughness(PowerToughness::fixed(2, 6))
}
fn add(g: &mut GameState, p: PlayerId, t: CardType) -> ObjectId {
    g.create_object_from_definition(&piece(t).build(), p, BF)
}
fn fresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap()
}
fn pop(g: &mut GameState, d: &mut Pick) {
    resolve_stack_entry_with(g, d).unwrap().expect_complete();
    fresh(g)
}
fn drain(g: &mut GameState, d: &mut Pick) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, d).unwrap()
}
fn step(g: &mut GameState, t: Step, d: &mut Pick) {
    g.turn.phase = if t == Step::Upkeep {
        Phase::Beginning
    } else if t == Step::End {
        Phase::Ending
    } else {
        Phase::Combat
    };
    g.turn.step = Some(t);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    put_triggers_on_stack_with_dm(g, &mut q, d).unwrap()
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let s = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(s, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    fresh(g)
}
fn remove(g: &mut GameState, x: ObjectId) -> ObjectId {
    let z = g.move_object_by_effect(x, Zone::Exile).unwrap();
    fresh(g);
    z
}
fn stock(g: &mut GameState, z: Zone, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&piece(Artifact).build(), A, z);
    }
}
fn program(
    g: &mut GameState,
    s: ObjectId,
    activated: bool,
    n: usize,
    ts: Vec<Target>,
    m: Option<Vec<usize>>,
) {
    fresh(g);
    let (idx, p) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(a) if activated => Some((i, a.effects)),
            AbilityKind::Triggered(a) if !activated => Some((i, a.effects)),
            _ => None,
        })
        .nth(n)
        .unwrap();
    let r = requirements(g, &p, A, Some(s), m.as_deref());
    let o = g.object(s).unwrap();
    let mut e = StackEntry::ability(s, A, p)
        .with_ability_index(idx)
        .with_chosen_modes(m)
        .with_source_info(o.stable_id, o.name.to_string());
    e.target_assignments = build_target_assignments(&r, &ts, 0).unwrap();
    e.targets = ts;
    g.push_to_stack(e)
}
fn castable(g: &GameState, x: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
}
fn ability(g: &mut GameState, s: ObjectId, a: bool, n: usize, ts: Vec<Target>) {
    program(g, s, a, n, ts, None)
}
fn apply(g: &mut GameState, s: ObjectId, e: Effect) {
    g.push_to_stack(StackEntry::ability(s, A, vec![e]));
    pop(g, &mut Pick::default())
}
fn hit(g: &mut GameState, s: ObjectId, x: ObjectId, n: i32) {
    apply(g, s, Effect::deal_damage(n, ChooseSpec::SpecificObject(x)))
}
fn sba(g: &mut GameState) {
    for _ in 0..6 {
        if !ironsmith::rules::state_based::apply_state_based_actions_with(g, &mut First).unwrap() {
            fresh(g);
            return;
        }
    }
    panic!("sba loop")
}
fn cast(g: &mut GameState, s: ObjectId, d: &mut Pick) {
    let a = if g.object(s).unwrap().zone == Zone::Command {
        ironsmith::decision::compute_commander_actions(g, A)
    } else {
        ironsmith::compute_legal_actions(g, A)
    }
    .unwrap()
    .into_iter()
    .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==s))
    .unwrap();
    act(g, A, a, d).unwrap()
}
fn prototype(a: &LegalAction) -> bool {
    let LegalAction::CastSpell {
        casting_method: m, ..
    } = a
    else {
        unreachable!()
    };
    // The alternative selected by PlayFrom is the free permission.
    // The proposed prototype characteristics are selected separately.
    matches!(m, CastingMethod::AlternativePrice { prototype: Some(_), .. })
}
const C: PlayerId = PlayerId(2);
fn table(n: usize) -> GameState {
    let mut g = GameState::new((0..n).map(|k| format!("P{k}")).collect(), 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn activate(g: &mut GameState, s: ObjectId, d: &mut Pick) {
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==s))
        .expect("available activation");
    act(g, A, a, d).unwrap()
}
fn attacks(g: &mut GameState, ids: &[ObjectId], d: &mut Pick) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    let mut cs = CombatState::default();
    let mut q = TriggerQueue::new();
    let ds: Vec<_> = ids
        .iter()
        .map(|&x| {
            g.remove_summoning_sickness(x);
            ironsmith::AttackerDeclaration {
                creature: x,
                target: AttackTarget::Player(B),
            }
        })
        .collect();
    fresh(g);
    ironsmith::apply_attacker_declarations(g, &mut cs, &mut q, &ds).unwrap();
    g.combat = Some(cs);
    put_triggers_on_stack_with_dm(g, &mut q, d).unwrap()
}
fn one(c: &Case) {
    for alt in [true, false] {
        let mut g = game();
        let mut d = Pick::default();
        let s = g.create_object_from_definition(&c.def, A, BF);
        fresh(&mut g);
        match c.id {
            46859 => {
                d.normal_characteristics = !alt;
                d.no = !alt;
                let x = g.create_object_from_definition(
                    &named("frogmyr-enforcer", "Frogmyr Enforcer"),
                    A,
                    Zone::Hand,
                );
                let a = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| {
                        matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x)
                            && prototype(a) == alt
                    })
                    .expect("free casting method");
                act(&mut g, A, a, &mut d).unwrap();
                let o = g.object(g.stack[0].object_id).unwrap();
                assert_eq!(
                    o.mana_cost_owned().unwrap().mana_value(),
                    if alt { 4 } else { 7 }
                );
                assert_eq!(o.mana_spent_to_cast.total(), 0)
            }
            46862 | 46864 => {
                let def = if c.id == 46862 {
                    named("fervor", "Fervor")
                } else {
                    named("spikeshot-goblin", "Spikeshot Goblin")
                };
                stock(&mut g, Zone::Hand, 3);
                let x = g.create_object_from_definition(&def, A, BF);
                let count = g.current_abilities(x).unwrap().len();
                assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
                fresh(&mut g);
                assert_eq!(g.current_abilities(x).unwrap().len(), count);
                assert!(g.current_has_card_type(x, Enchantment) && !g.current_is_creature(x));
                assert_eq!((g.current_power(x), g.current_toughness(x)), (None, None));
                if c.id == 46862 {
                    let a = add(&mut g, A, Creature);
                    fresh(&mut g);
                    assert!(g.object_has_ability(a, &StaticAbility::haste()))
                } else {
                    ability(&mut g, x, true, 0, vec![P(B)]);
                    pop(&mut g, &mut d);
                    assert_eq!(g.player(B).unwrap().life, 20);
                    remove(&mut g, s);
                    ability(&mut g, x, true, 0, vec![P(B)]);
                    pop(&mut g, &mut d);
                    assert_eq!(g.player(B).unwrap().life, 19);
                }
            }
            46872 => {
                let x = add(&mut g, A, Creature);
                let b = g.create_object_from_definition(
                    &named("grizzly-bears", "Grizzly Bears"),
                    A,
                    Zone::Hand,
                );
                fund(&mut g, "1g");
                d.no = true;
                cast(&mut g, b, &mut d);
                assert_eq!(g.stack[1].targets, vec![O(x)]);
                pop(&mut g, &mut d);
                assert!(g.is_tapped(x))
            }
            46886 => {
                let x = add(&mut g, A, Creature);
                let y = add(&mut g, B, Creature);
                for _ in 0..if alt { 2 } else { 1 } {
                    ability(&mut g, s, true, 0, vec![O(x)]);
                    pop(&mut g, &mut d)
                }
                let watch = piece(Enchantment)
                    .with_trigger(
                        Trigger::dies(ObjectFilter::creature()),
                        vec![Effect::gain_life(1)],
                    )
                    .build();
                g.create_object_from_definition(&watch, A, BF);
                hit(&mut g, x, y, 1);
                sba(&mut g);
                drain(&mut g, &mut d);
                assert!(!g.battlefield.contains(&y));
                assert_eq!(g.stack.len(), 1)
            }
            46889 => {
                let def = piece(Creature).subtypes(vec![Subtype::Rogue]).build();
                let x =
                    g.create_object_from_definition(&def, if alt { B } else { A }, Zone::Graveyard);
                let k = g.object(x).unwrap().stable_id;
                let t = g.create_object_from_definition(
                    &named("reanimate", "Reanimate"),
                    A,
                    Zone::Stack,
                );
                g.push_to_stack(StackEntry::new(t, A).with_targets(vec![O(x)]));
                pop(&mut g, &mut d);
                let y = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.current_controller(y), Some(A));
                assert_eq!(g.counter_count(y, PLUS), 1)
            }
            46895 | 46896 => {
                let blue = piece(Instant)
                    .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Blue]))
                    .build();
                for _ in 0..3 {
                    g.create_object_from_definition(&blue, B, Zone::Library);
                }
                fund(&mut g, "3u");
                d.targets = vec![P(B)];
                activate(&mut g, s, &mut d);
                assert_eq!(d.colors, 0);
                assert_eq!(g.stack[0].targets, d.targets);
                pop(&mut g, &mut d);
                assert_eq!(d.colors, 1);
                assert_eq!(g.battlefield.len(), 4);
                assert!(
                    g.battlefield
                        .iter()
                        .all(|&i| g.current_controller(i) == Some(A))
                )
            }
            _ => unreachable!(),
        }
    }
}
fn opal(c: &Case) {
    for alt in [false, true] {
        let mut g = if c.id == 46960 { table(3) } else { game() };
        let mut d = Pick::default();
        let s = g.create_object_from_definition(
            &c.def,
            A,
            match c.id {
                46959 => Zone::Stack,
                46960 => Zone::Hand,
                _ => BF,
            },
        );
        fresh(&mut g);
        match c.id {
            46928 | 46930 | 46937 => {
                let id = g.create_object_from_definition(&piece(Creature).build(), B, Zone::Stack);
                if alt && c.id != 46937 {
                    assert!(g.set_face_down(id))
                }
                g.push_to_stack(StackEntry::new(id, B));
                let ev = ironsmith::TriggerEvent::new(
                    ironsmith::events::SpellCastEvent::from_completed_cast(id, B, Zone::Hand, &g),
                    Default::default(),
                );
                let mut q = TriggerQueue::new();
                q.entries.extend(ironsmith::check_triggers(&g, &ev));
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut d).unwrap();
                assert_eq!(g.stack.len(), 2);
                pop(&mut g, &mut d);
                g.effect_store.continuous_effects.cleanup_end_of_turn();
                fresh(&mut g);
                assert!(g.current_is_creature(s));
                if c.id == 46937 {
                    assert!(
                        !g.current_abilities(s)
                            .unwrap()
                            .iter()
                            .any(|a| matches!(&a.kind,AbilityKind::Static(t)if t.has_protection()))
                    )
                } else {
                    assert_eq!(g.current_power(s), Some(3))
                }
            }
            46932 | 46936 => {
                use ironsmith::{
                    ability::ActivatedAbilityRuntimeExt,
                    special_actions::perform_activate_mana_ability,
                };
                let twice = c.id == 46932;
                let n = if twice { 2 } else { 1 };
                let cmd = piece(Creature)
                    .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Blue; n]))
                    .supertypes(vec![ironsmith::Supertype::Legendary])
                    .build();
                let id = g.create_object_from_definition(&cmd, A, Zone::Command);
                let k = g.object(id).unwrap().stable_id;
                g.set_commander(id);
                g.player_mut(A).unwrap().add_commander(id);
                if twice {
                    g.create_object_from_definition(
                        &named("mana-reflection", "Mana Reflection"),
                        A,
                        BF,
                    );
                }
                if alt {
                    g.record_commander_cast_from_command_zone(id);
                }
                fresh(&mut g);
                fund(&mut g, "1");
                let idx = g
                    .current_abilities(s)
                    .unwrap()
                    .iter()
                    .enumerate()
                    .filter_map(|(i, a)| match &a.kind {
                        AbilityKind::Activated(t) if t.is_runtime_mana_ability(&g, s, A) => Some(i),
                        _ => None,
                    })
                    .nth(1)
                    .unwrap();
                perform_activate_mana_ability(&mut g, A, s, idx, &mut d).unwrap();
                assert_eq!(g.player(A).unwrap().mana_pool.blue, n as u64);
                if alt {
                    fund(&mut g, "2")
                }
                cast(&mut g, id, &mut d);
                pop(&mut g, &mut d);
                assert_eq!(
                    g.counter_count(g.find_object_by_stable_id(k).unwrap(), PLUS),
                    n as u32 * if alt { 2 } else { 1 }
                )
            }
            46959 => {
                let x = add(&mut g, A, Creature);
                for p in [A, B] {
                    g.create_object_from_definition(
                        &named("holy-strength", "Holy Strength"),
                        p,
                        Zone::Graveyard,
                    );
                }
                add(&mut g, B, Creature);
                g.push_to_stack(StackEntry::new(s, A));
                d.ids = vec![x];
                pop(&mut g, &mut d);
                assert_eq!(g.battlefield.len(), 4);
                assert_eq!(d.players, vec![A, B]);
                assert_eq!(g.current_power(x), Some(4))
            }
            46960 => {
                for _ in 0..4 {
                    g.create_object_from_definition(&named("island", "Island"), A, Zone::Library);
                }
                fund(&mut g, "3gg");
                cast(&mut g, s, &mut d);
                assert_eq!(g.stack[0].x_value, Some(3));
                if alt {
                    assert!(g.leave_game(C).unwrap())
                }
                pop(&mut g, &mut d);
                assert_eq!(g.battlefield.len(), 3);
                assert!(g.battlefield.iter().all(|&x| g.is_tapped(x)))
            }
            46964 => {
                step(&mut g, Step::Upkeep, &mut d);
                assert_eq!(g.stack.len(), 1);
                if alt {
                    g.create_object_from_definition(
                        &piece(Creature).subtypes(vec![Subtype::Snake]).build(),
                        A,
                        BF,
                    );
                }
                pop(&mut g, &mut d);
                assert_eq!(g.battlefield.len(), 2)
            }
            46968 | 46969 => {
                let def = piece(Creature)
                    .subtypes(vec![Subtype::Human])
                    .flying()
                    .with_trigger(
                        Trigger::dies(ObjectFilter::creature()),
                        vec![Effect::gain_life(1)],
                    )
                    .build();
                let x = g.create_object_from_definition(&def, B, BF);
                ability(&mut g, s, false, 0, vec![O(x)]);
                pop(&mut g, &mut d);
                assert_eq!(g.current_controller(x), Some(A));
                if alt {
                    change(&mut g, x, Modification::ChangeController(B))
                }
                assert!(!g.object_has_ability(x, &StaticAbility::flying()));
                g.remove_summoning_sickness(x);
                g.turn.active_player = if alt { B } else { A };
                assert!(!ironsmith::can_attack(g.object(x).unwrap(), &g));
                g.move_object_by_effect(s, Zone::Graveyard).unwrap();
                drain(&mut g, &mut d);
                assert!(g.stack.is_empty());
                fresh(&mut g);
                assert!(g.object_has_ability(x, &StaticAbility::flying()))
            }
            _ => unreachable!(),
        }
    }
}
fn oracle(c: &Case) {
    for alt in [true, false] {
        let mut g = game();
        let mut d = Pick::default();
        let s = g.create_object_from_definition(&c.def, A, BF);
        fresh(&mut g);
        match c.id {
            47006 => {
                let a = add(&mut g, B, Creature);
                let b = add(&mut g, B, Creature);
                d.ids = vec![a];
                ability(&mut g, s, true, 0, vec![P(B)]);
                pop(&mut g, &mut d);
                g.next_turn();
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                for i in [a, b] {
                    g.remove_summoning_sickness(i)
                }
                fresh(&mut g);
                let legal = |x| {
                    ironsmith::combat_state::declare_attackers(
                        &mut g.clone(),
                        &mut CombatState::default(),
                        vec![(x, AttackTarget::Player(A))],
                    )
                    .is_ok()
                };
                assert!(legal(a));
                assert!(!legal(b));
                g.tap(a);
                step(&mut g, Step::End, &mut d);
                pop(&mut g, &mut d);
                assert!(!g.battlefield.contains(&a) && g.battlefield.contains(&b))
            }
            47011 | 47012 => {
                g.turn.active_player = B;
                g.turn.priority_player = Some(A);
                g.turn.phase = Phase::Ending;
                g.turn.step = Some(Step::End);
                if c.id == 47011 {
                    let mut faces = subject(&json!({"route":"wear-tear","faces":["Wear","Tear"]}));
                    for f in &faces {
                        g.register_linked_face_definition(f)
                    }
                    let x = add(&mut g, B, Artifact);
                    let y = add(&mut g, B, Enchantment);
                    let id = g.create_object_from_definition(&faces.remove(0), A, Zone::Hand);
                    d.ids = vec![id];
                    d.targets = vec![O(x), O(y)];
                    d.fuse = true;
                    ability(&mut g, s, false, 0, vec![]);
                    pop(&mut g, &mut d);
                    assert_eq!(g.stack.len(), 1);
                    assert_eq!(g.stack[0].targets, d.targets);
                    pop(&mut g, &mut d);
                    assert!(!g.battlefield.contains(&x) && !g.battlefield.contains(&y))
                } else {
                    let def = if alt {
                        named("ponder", "Ponder")
                    } else {
                        named("savage-beating", "Savage Beating")
                    };
                    let id = g.create_object_from_definition(&def, A, Zone::Hand);
                    d.ids = vec![id];
                    ability(&mut g, s, false, 0, vec![]);
                    pop(&mut g, &mut d);
                    assert_eq!(g.stack.len(), usize::from(alt));
                    assert_eq!(g.player(A).unwrap().hand.contains(&id), !alt)
                }
            }
            47049 => {
                let a = add(&mut g, A, Creature);
                let b = add(&mut g, A, Creature);
                g.add_counters(a, PLUS, 1);
                attacks(&mut g, &[s, a, b], &mut d);
                assert_eq!(g.stack.len(), 1);
                g.remove_counters(a, PLUS, 1, None, None);
                g.add_counters(b, PLUS, 1);
                pop(&mut g, &mut d);
                assert_eq!((g.counter_count(a, PLUS), g.counter_count(b, PLUS)), (0, 2))
            }
            47057 | 47058 => {
                let mut v = vec![];
                for p in [A, B] {
                    let x = g.create_object_from_definition(
                        &piece(Creature)
                            .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Blue]))
                            .build(),
                        p,
                        Zone::Hand,
                    );
                    v.push(g.move_object_by_effect(x, BF).unwrap())
                }
                ability(&mut g, s, true, 1, vec![]);
                if alt {
                    for &x in &v {
                        change(&mut g, x, Modification::SetColors(ColorSet::GREEN))
                    }
                }
                pop(&mut g, &mut d);
                for x in v {
                    assert_eq!(g.counter_count(x, PLUS), u32::from(alt))
                }
            }
            47069 => {
                g.create_object_from_definition(&c.def, A, Zone::Library);
                if alt {
                    g.create_object_from_definition(
                        &piece(Creature).subtypes(vec![Subtype::Dragon]).build(),
                        A,
                        Zone::Library,
                    );
                }
                d.all = true;
                ability(&mut g, s, true, 1, vec![]);
                pop(&mut g, &mut d);
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(alt));
                if alt {
                    assert!(g.current_has_subtype(g.player(A).unwrap().hand[0], Subtype::Dragon))
                }
            }
            47074 => {
                let x = add(&mut g, B, Creature);
                let p = g.current_power(s).unwrap();
                d.targets = vec![O(x)];
                g.move_object_by_effect(s, Zone::Graveyard).unwrap();
                drain(&mut g, &mut d);
                assert_eq!(g.stack[0].targets, d.targets);
                if alt {
                    change(&mut g, x, Modification::AddAbility(StaticAbility::shroud()))
                }
                pop(&mut g, &mut d);
                assert_eq!(g.damage_on(x), if alt { 0 } else { p as u32 });
                assert_eq!(g.player(B).unwrap().life, 20)
            }
            _ => unreachable!(),
        }
    }
}
fn orc(c: &Case) {
    for alt in [false, true] {
        let mut g = if c.id == 47156 { table(4) } else { game() };
        let mut d = Pick::default();
        let s = g.create_object_from_definition(
            &c.def,
            A,
            match c.id {
                47113 => Zone::Hand,
                47156 => Zone::Stack,
                _ => BF,
            },
        );
        fresh(&mut g);
        match c.id {
            47102 => {
                stock(&mut g, Zone::Library, 8);
                ability(&mut g, s, true, 0, vec![]);
                pop(&mut g, &mut d);
                assert_eq!(d.order.len(), 4);
                assert_eq!(g.objects_in_zone(Zone::Exile).len(), 4);
                assert_eq!(
                    g.player(A)
                        .unwrap()
                        .library
                        .iter()
                        .rev()
                        .copied()
                        .collect::<Vec<_>>(),
                    d.order
                )
            }
            47110 | 47111 => {
                let l = add(&mut g, B, Land);
                d.targets = vec![O(l)];
                attacks(&mut g, &[s], &mut d);
                assert!(g.stack.is_empty());
                let mut cs = g.combat.clone().unwrap();
                g.turn.step = Some(Step::DeclareBlockers);
                let pairs = if c.id == 47110 && alt {
                    vec![(add(&mut g, B, Creature), s)]
                } else {
                    vec![]
                };
                ironsmith::combat_state::declare_blockers(&g, &mut cs, pairs.clone()).unwrap();
                g.combat = Some(cs.clone());
                let mut q = TriggerQueue::new();
                ironsmith::game_loop::queue_block_declaration_events(
                    &mut g, &cs, &mut q, &pairs, None,
                );
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut d).unwrap();
                assert_eq!(g.stack.len(), usize::from(pairs.is_empty()));
                if c.id == 47111 && alt {
                    change(&mut g, s, Modification::ChangeController(B))
                }
                if !g.stack.is_empty() {
                    pop(&mut g, &mut d)
                }
                assert_eq!(g.current_controller(l), Some(if alt { B } else { A }))
            }
            47113 => {
                fund(&mut g, "2br");
                d.no = true;
                d.mode = Some(0);
                let x = add(&mut g, B, Creature);
                cast(&mut g, s, &mut d);
                assert_eq!(g.stack[0].x_value, Some(0));
                pop(&mut g, &mut d);
                drain(&mut g, &mut d);
                assert_eq!(g.stack.len(), 1);
                pop(&mut g, &mut d);
                assert_eq!(g.current_power(x), Some(2));
                assert_eq!(g.player(A).unwrap().life, 20)
            }
            47156 => {
                let p = [A, B, C, PlayerId(3)];
                g.set_teams(vec![vec![A, B], vec![C, p[3]]]).unwrap();
                let ids = p.map(|k| add(&mut g, k, Creature));
                g.push_to_stack(StackEntry::new(s, A));
                pop(&mut g, &mut d);
                let ctrls = ids.map(|i| g.current_controller(i).unwrap());
                assert!(ctrls == [B, C, p[3], A] || ctrls == [p[3], A, B, C])
            }
            47177 => {
                g.create_object_from_definition(&named("plains", "Plains"), A, Zone::Library);
                ability(&mut g, s, false, 0, vec![]);
                if alt {
                    add(&mut g, B, Land);
                }
                d.all = true;
                pop(&mut g, &mut d);
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(alt))
            }
            47183 => {
                let x = g.create_object_from_definition(
                    &piece(Creature)
                        .power_toughness(PowerToughness::fixed(3, 3))
                        .build(),
                    B,
                    BF,
                );
                g.remove_summoning_sickness(s);
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                if alt {
                    g.tap(x)
                }
                fresh(&mut g);
                assert_eq!(super::myriad::attacks(&g, &[(s, B)]), alt)
            }
            47192 | 47193 => {
                let w = g.create_object_from_definition(
                    &CardDefinitionBuilder::new(CardId::new(), "Walker")
                        .card_types(vec![Planeswalker])
                        .loyalty(5)
                        .build(),
                    B,
                    BF,
                );
                let def = piece(Creature).subtypes(vec![Subtype::Assassin]).build();
                let x = g.create_object_from_definition(&def, A, BF);
                let y = g.create_object_from_definition(&def, A, BF);
                ability(&mut g, s, false, 2, vec![]);
                pop(&mut g, &mut d);
                attacks(&mut g, &[x, y], &mut d);
                assert_eq!(g.stack.len(), 2);
                d.walk = alt;
                pop(&mut g, &mut d);
                pop(&mut g, &mut d);
                let mut walkers = 0;
                let cs = g.combat.as_ref().unwrap();
                assert_eq!(cs.attackers.len(), 4);
                for a in &cs.attackers {
                    if ![x, y].contains(&a.creature) {
                        assert!(!g.creature_attacked_this_turn(a.creature));
                        assert!(g.is_tapped(a.creature));
                        walkers += usize::from(a.target == AttackTarget::Planeswalker(w))
                    }
                }
                assert_eq!(walkers, usize::from(alt));
                drain(&mut g, &mut d);
                assert!(g.stack.is_empty())
            }
            _ => unreachable!(),
        }
    }
}
fn ornate(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let mut d = Pick::default();
        let s = g.create_object_from_definition(
            &c.def,
            A,
            match c.id {
                47206 => Zone::Stack,
                47283 => Zone::Hand,
                _ => BF,
            },
        );
        fresh(&mut g);
        match c.id {
            47206 => {
                let a = g.create_object_from_definition(
                    &piece(Artifact)
                        .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Red]))
                        .build(),
                    B,
                    BF,
                );
                let x = g.create_object_from_definition(
                    &piece(Creature)
                        .protection_from(if alt { ColorSet::RED } else { ColorSet::BLUE })
                        .build(),
                    A,
                    BF,
                );
                let mut paid = ironsmith::OptionalCostsPaid::from_costs(&c.def.optional_costs);
                paid.pay_times(0, 1);
                g.object_mut(s).unwrap().optional_costs_paid = paid.clone();
                let mut e = StackEntry::new(s, A)
                    .with_optional_costs_paid(paid)
                    .with_targets(vec![O(a), O(x)]);
                let r = requirements(&g, c.def.spell_effect.as_ref().unwrap(), A, Some(s), None);
                e.target_assignments = build_target_assignments(&r, &e.targets, 0).unwrap();
                assert_eq!(
                    ironsmith::UnifiedObjectSnapshot::from_object_id(&g, a)
                        .unwrap()
                        .mana_value(),
                    1
                );
                g.push_to_stack(e);
                pop(&mut g, &mut d);
                assert_eq!(g.damage_on(x), 1);
                assert!(!g.battlefield.contains(&a))
            }
            47256 => {
                let id =
                    g.create_object_from_definition(&piece(Creature).build(), B, Zone::Library);
                let k = g.object(id).unwrap().stable_id;
                attacks(&mut g, &[s], &mut d);
                let cs = g.combat.clone().unwrap();
                g.turn.step = Some(Step::CombatDamage);
                let ev = execute_combat_damage_step(&mut g, &cs, false);
                let mut q = TriggerQueue::new();
                queue_combat_damage_triggers(&mut g, &ev, &mut q);
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut d).unwrap();
                pop(&mut g, &mut d);
                let x = g.find_object_by_stable_id(k).unwrap();
                assert!(g.is_face_down(x));
                assert!(g.can_player_look_at_face_down_permanent(x, A));
                assert!(!g.can_player_look_at_face_down_permanent(x, B))
            }
            47260 | 47261 => {
                let x = add(&mut g, A, Creature);
                g.set_summoning_sick(x);
                let p = g.current_power(s).unwrap();
                attacks(&mut g, &[s], &mut d);
                g.untap(s);
                d.ids = vec![if alt { s } else { x }];
                pop(&mut g, &mut d);
                assert_eq!(g.is_tapped(s), alt);
                assert_eq!(g.is_tapped(x), !alt);
                assert_eq!(g.current_power(s), Some(p + 1))
            }
            47283 => {
                let m = g.create_object_from_definition(&named("maro", "Maro"), A, BF);
                stock(&mut g, Zone::Hand, if alt { 10 } else { 9 });
                fresh(&mut g);
                assert!(g.current_toughness(m).unwrap() >= 10);
                fund(&mut g, "4u");
                cast(&mut g, s, &mut d);
                assert_eq!(
                    g.player(A).unwrap().mana_pool.total(),
                    if alt { 3 } else { 0 }
                );
                assert_eq!(g.current_toughness(m), Some(if alt { 10 } else { 9 }))
            }
            47285 | 47287 => {
                let x = add(&mut g, B, Creature);
                let walker = g.create_object_from_definition(
                    &CardDefinitionBuilder::new(CardId::new(), "Keeper")
                        .card_types(vec![Planeswalker])
                        .loyalty(4)
                        .build(),
                    A,
                    BF,
                );
                d.all = true;
                step(&mut g, Step::Upkeep, &mut d);
                pop(&mut g, &mut d);
                assert_eq!(g.counter_count(x, PLUS), 2);
                remove(&mut g, s);
                if alt {
                    remove(&mut g, x);
                } else {
                    g.remove_counters(x, PLUS, 2, None, None);
                }
                g.next_turn();
                let y = add(&mut g, B, Creature);
                g.remove_summoning_sickness(y);
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                fresh(&mut g);
                for t in [AttackTarget::Player(A), AttackTarget::Planeswalker(walker)] {
                    assert!(
                        ironsmith::combat_state::declare_attackers(
                            &mut g,
                            &mut CombatState::default(),
                            vec![(y, t)]
                        )
                        .is_err()
                    )
                }
            }
            _ => unreachable!(),
        }
    }
}
fn os(c: &Case) {
    for alt in [false, true] {
        let mut g = if c.id == 47321 { table(3) } else { game() };
        let mut d = Pick::default();
        let s = g.create_object_from_definition(
            &c.def,
            A,
            match c.id {
                47301 => Zone::Hand,
                47304 => Zone::Hand,
                _ => BF,
            },
        );
        fresh(&mut g);
        match c.id {
            47301 => {
                let x = add(&mut g, B, Creature);
                let y = add(&mut g, A, Creature);
                let s = g.move_object_by_effect(s, BF).unwrap();
                d.mode = Some(0);
                drain(&mut g, &mut d);
                pop(&mut g, &mut d);
                assert_eq!(g.current_power(y), Some(3));
                d.targets = vec![O(x)];
                g.move_object_by_effect(s, Zone::Graveyard).unwrap();
                drain(&mut g, &mut d);
                pop(&mut g, &mut d);
                d.targets.clear();
                d.mode = Some(1);
                let z = add(&mut g, B, Creature);
                g.move_object_by_effect(x, Zone::Graveyard).unwrap();
                drain(&mut g, &mut d);
                pop(&mut g, &mut d);
                assert_eq!(g.current_power(z), Some(1));
                assert_eq!(g.current_power(y), Some(3))
            }
            47303 => {
                for _ in 0..if alt { 3 } else { 1 } {
                    let x = add(&mut g, B, Creature);
                    g.move_object_by_effect(x, Zone::Graveyard).unwrap();
                }
                step(&mut g, Step::End, &mut d);
                assert_eq!(g.stack.len(), 1);
                pop(&mut g, &mut d);
                assert_eq!(g.counter_count(s, CounterType::Named("carrion".into())), 1)
            }
            47304 => {
                let k = g.object(s).unwrap().stable_id;
                if alt {
                    apply(&mut g, s, Effect::discard(1))
                } else {
                    g.move_object_by_effect(s, Zone::Graveyard).unwrap();
                }
                let x = g.find_object_by_stable_id(k).unwrap();
                let action = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::PlayLand{land_id}if *land_id==x));
                assert_eq!(action.is_some(), alt);
                if let Some(a) = action {
                    act(&mut g, A, a, &mut d).unwrap();
                    if g.stack.is_empty() {
                        drain(&mut g, &mut d)
                    }
                    pop(&mut g, &mut d);
                    assert_eq!(g.player(A).unwrap().life, 18)
                }
            }
            47315 => {
                let x = g.create_object_from_definition(
                    &named("grizzly-bears", "Grizzly Bears"),
                    A,
                    Zone::Hand,
                );
                let k = g.object(x).unwrap().stable_id;
                apply(&mut g, s, Effect::discard(1));
                drain(&mut g, &mut d);
                assert_eq!(g.stack.len(), 1);
                if alt {
                    fund(&mut g, "1g")
                }
                pop(&mut g, &mut d);
                assert_eq!(g.stack.len(), usize::from(alt));
                assert_eq!(
                    g.object(g.find_object_by_stable_id(k).unwrap())
                        .unwrap()
                        .zone,
                    if alt { Zone::Stack } else { Zone::Graveyard }
                );
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0)
            }
            47320 | 47321 => {
                for ty in [Land, Artifact, Enchantment, Creature] {
                    g.create_object_from_definition(&piece(ty).build(), A, Zone::Graveyard);
                }
                if c.id == 47321 {
                    for p in [B, C] {
                        g.create_object_from_definition(&piece(Instant).build(), p, Zone::Hand);
                        g.create_object_from_definition(&piece(Instant).build(), p, Zone::Hand);
                    }
                    d.all = true;
                    d.discards = true;
                }
                step(&mut g, Step::End, &mut d);
                assert_eq!(g.stack.len(), 1);
                g.add_counters(s, PLUS, 2);
                let p = g.current_power(s).unwrap();
                if alt {
                    remove(&mut g, s);
                }
                pop(&mut g, &mut d);
                if c.id == 47320 {
                    assert_eq!(g.player(B).unwrap().life, 20 - p)
                } else {
                    assert_eq!(d.players, vec![B, C]);
                    for player in [B, C] {
                        assert_eq!(g.player(player).unwrap().life, 20);
                        assert_eq!(g.player(player).unwrap().graveyard.len(), 1)
                    }
                }
            }
            47336 | 47338 => {
                use ironsmith::effects::{ApplyContinuousEffect, RuntimeModification};
                let copied = c.id == 47338 || alt;
                let donor = g.create_object_from_definition(
                    &piece(Artifact).mana_cost(ManaCost::from_generic(3)).build(),
                    A,
                    BF,
                );
                let x = if c.id == 47338 {
                    add(&mut g, A, Artifact)
                } else {
                    g.create_token_object_from_definition(
                        &CardDefinitionBuilder::new(CardId::new(), "Blank token")
                            .card_types(vec![Artifact])
                            .token()
                            .build(),
                        A,
                        BF,
                    )
                };
                if copied {
                    apply(
                        &mut g,
                        x,
                        Effect::new(ApplyContinuousEffect::new_runtime(
                            EffectTarget::Specific(x),
                            RuntimeModification::CopyOf {
                                source: ChooseSpec::SpecificObject(donor),
                                preserve_source_abilities: false,
                                name_override: None,
                                name_override_surface: None,
                                add_supertypes: vec![],
                                copy_exception_surface: None,
                            },
                            Until::EndOfTurn,
                        )),
                    )
                }
                let mut keys = vec![];
                for n in [1, 2, 4] {
                    let id = g.create_object_from_definition(
                        &piece(Artifact).mana_cost(ManaCost::from_generic(n)).build(),
                        A,
                        Zone::Library,
                    );
                    keys.push(g.object(id).unwrap().stable_id)
                }
                g.remove_summoning_sickness(s);
                fund(&mut g, "w");
                d.ids = vec![x];
                activate(&mut g, s, &mut d);
                assert!(!g.battlefield.contains(&x));
                d.ids.clear();
                d.all = true;
                pop(&mut g, &mut d);
                for (i, key) in keys.into_iter().enumerate() {
                    assert_eq!(
                        g.battlefield
                            .contains(&g.find_object_by_stable_id(key).unwrap()),
                        i == if copied { 2 } else { 0 }
                    )
                }
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "one" => one(c),
        "opal" => opal(c),
        "oracle" => oracle(c),
        "orc" => orc(c),
        "ornate" => ornate(c),
        "os" => os(c),
        _ => unreachable!(),
    }
}
