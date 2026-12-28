//! Named rulings from Grasping Giant through Grimgrin.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, ColorSet, CombatState, DecisionMaker,
    LegalAction, StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, NumberContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        execute_combat_damage_step, generate_and_queue_step_triggers,
        put_triggers_on_stack_with_dm, queue_combat_damage_triggers, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    rules::state_based::apply_state_based_actions_with,
};
const BF: Zone = Zone::Battlefield;
const P: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct Pick {
    all: bool,
    one: bool,
    by_type: bool,
    decisions: Vec<PlayerId>,
    skip: bool,
    last: bool,
    keyword: Option<&'static str>,
    choice: Option<ObjectId>,
    target: Option<Target>,
    decline: bool,
    number: Option<u32>,
}
impl Pick {
    fn target(t: Target) -> Self {
        Self {
            target: Some(t),
            ..Default::default()
        }
    }
}
impl DecisionMaker for Pick {
    fn decide_number(&mut self, g: &GameState, c: &NumberContext) -> u32 {
        self.number
            .map_or_else(|| First.decide_number(g, c), |n| n.clamp(c.min, c.max))
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.decline && c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.decisions.push(c.player);
        if self.by_type {
            return c
                .candidates
                .iter()
                .filter(|v| {
                    v.legal
                        && matches!(
                            g.object(v.id).unwrap().name.as_str(),
                            "Isamaru, Hound of Konda" | "Island" | "Sol Ring"
                        )
                })
                .map(|v| v.id)
                .collect();
        }
        if self.one {
            return c
                .candidates
                .iter()
                .filter(|x| x.legal)
                .take(1)
                .map(|x| x.id)
                .collect();
        }
        if self.skip && c.min == 0 {
            return vec![];
        }
        if self.all {
            return c
                .candidates
                .iter()
                .filter(|v| v.legal)
                .take(c.max.unwrap_or(usize::MAX))
                .map(|v| v.id)
                .collect();
        }
        if let Some(id) = self.choice
            && c.candidates.iter().any(|v| v.legal && v.id == id)
        {
            return vec![id];
        }
        First.decide_objects(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.skip {
            return vec![];
        }
        if let Some(t) = self.target.clone() {
            assert!(c.requirements[0].legal_targets.contains(&t));
            vec![t]
        } else {
            First.decide_targets(g, c)
        }
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if self.last {
            return vec![c.options.iter().rev().find(|o| o.legal).unwrap().index];
        }
        if let Some(w) = self.keyword
            && let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.description.to_lowercase().contains(w))
        {
            return vec![o.index];
        }
        if let Some(v) = c.options.iter().find(|v| {
            v.legal
                && if self.decline {
                    v.description.contains("return")
                } else {
                    self.choice.is_some() && v.object_id == self.choice
                }
        }) {
            return vec![v.index];
        }
        First.decide_options(g, c)
    }
}
fn d(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().split(|c:char|!c.is_ascii_alphanumeric()).filter(|s|!s.is_empty()).collect::<Vec<_>>().join("-"),"faces":[n]})).remove(0)
}
fn add(g: &mut GameState, n: &str, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(&d(n), p, BF)
}
fn resolve(g: &mut GameState, mut dm: Pick) {
    resolve_stack_entry_with(g, &mut dm)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn pop(g: &mut GameState) {
    resolve(g, Pick::default())
}
fn play(g: &mut GameState, def: &CardDefinition, ts: &[ObjectId], dm: Pick) -> ObjectId {
    let x = g.create_object_from_definition(def, A, Zone::Stack);
    let key = g.object(x).unwrap().stable_id;
    let mut e = StackEntry::new(x, A);
    e.targets = ts.iter().copied().map(Target::Object).collect();
    if ts.len() > 1 {
        let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            g,
            def.spell_effect.as_ref().unwrap(),
            A,
            Some(x),
            None,
        );
        e.target_assignments =
            ironsmith::game_loop::build_target_assignments(&req, &e.targets, 0).unwrap();
    }
    g.push_to_stack(e);
    resolve(g, dm);
    g.find_object_by_stable_id(key).unwrap()
}

fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue, x: ObjectId, n: usize, t: Option<Target>) {
    q.entries.retain(|v| v.source == x);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut Pick {
            target: t,
            ..Default::default()
        },
    )
    .unwrap();
}
const BEAR: &str = "Runeclaw Bear";
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let id = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(id, A, EffectTarget::Specific(x), m).until(Until::Forever),
    );
    g.refresh_continuous_state().unwrap();
}
fn permanent(g: &mut GameState, c: &Case) -> ObjectId {
    g.create_object_from_definition(&c.def, A, BF)
}
fn sba(g: &mut GameState) {
    apply_state_based_actions_with(g, &mut First).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn step(g: &mut GameState, x: ObjectId, s: Step, t: Option<ObjectId>) {
    g.turn.phase = if s == Step::End {
        Phase::Ending
    } else {
        Phase::Combat
    };
    g.turn.step = Some(s);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    stack(g, q, x, 1, t.map(Target::Object));
}
fn action(g: &GameState, x: ObjectId, n: usize) -> Option<LegalAction> {
    let i = g
        .current_abilities(x)?
        .iter()
        .enumerate()
        .filter(|(_, a)| matches!(&a.kind, AbilityKind::Activated(_)))
        .nth(n)?
        .0;
    ironsmith::compute_legal_actions(g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::ActivateAbility{source,ability_index,..}if *source==x&&*ability_index==i))
}
fn activate(g: &mut GameState, x: ObjectId, n: usize, cost: &str, t: Option<ObjectId>) {
    fund(g, cost);
    g.turn.priority_player = Some(A);
    g.refresh_continuous_state().unwrap();
    let a = action(g, x, n).expect("expected activation");
    let mut dm = Pick {
        target: t.map(Target::Object),
        ..Default::default()
    };
    act(g, A, a, &mut dm).unwrap();
}
fn attack(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    g.refresh_continuous_state().unwrap();
    let mut q = TriggerQueue::new();
    let mut combat = CombatState::default();
    let attacks: Vec<_> = ids
        .iter()
        .map(|&x| AttackerDeclaration {
            creature: x,
            target: AttackTarget::Player(B),
        })
        .collect();
    ironsmith::apply_attacker_declarations(g, &mut combat, &mut q, &attacks).unwrap();
    g.combat = Some(combat);
    q
}
fn pt(g: &mut GameState, x: ObjectId, a: i32, b: i32) {
    g.refresh_continuous_state().unwrap();
    assert_eq!(
        (g.current_power(x), g.current_toughness(x)),
        (Some(a), Some(b))
    );
}
fn out(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, Zone::Exile).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn bear(g: &mut GameState) -> ObjectId {
    add(g, BEAR, A)
}
fn give(g: &mut GameState, n: &str, z: Zone) -> ObjectId {
    g.create_object_from_definition(&d(n), A, z)
}
fn attackers(g: &mut GameState, x: ObjectId, ids: &[ObjectId]) {
    for &id in ids {
        g.remove_summoning_sickness(id);
        g.untap(id);
    }
    let q = attack(g, ids);
    stack(g, q, x, 1, None);
}

fn begin(g: &mut GameState, x: ObjectId) {
    g.remove_summoning_sickness(x);
    attack(g, &[x]);
}
fn hit(g: &mut GameState, first: bool) -> TriggerQueue {
    g.turn.step = Some(Step::CombatDamage);
    let co = g.combat.clone().unwrap();
    let ev = execute_combat_damage_step(g, &co, first);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(g, &ev, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
use ironsmith::{ChooseSpec, Effect, ManaCost, ManaSymbol};
fn effect(g: &mut GameState, s: ObjectId, p: PlayerId, e: Effect) {
    g.push_to_stack(StackEntry::ability(s, p, vec![e]));
    pop(g);
}
fn unit(st: Subtype) -> CardDefinition {
    let mut d = d(BEAR);
    d.card.subtypes = vec![st];
    d
}
fn block(g: &mut GameState, att: ObjectId, b: ObjectId) -> TriggerQueue {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut combat = g.combat.take().unwrap();
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::apply_blocker_declarations(
        g,
        &mut combat,
        &mut q,
        &[ironsmith::decision::BlockerDeclaration {
            blocker: b,
            blocking: att,
        }],
        B,
    )
    .unwrap();
    g.combat = Some(combat);
    q
}
fn cast_action(g: &mut GameState, p: PlayerId, s: ObjectId, dm: &mut Pick) {
    g.turn.priority_player = Some(p);
    let a = ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==s))
        .unwrap();
    act(g, p, a, dm).unwrap();
}
use Zone::{Graveyard as GY, Library as LIB};
const M: CounterType = CounterType::MinusOneMinusOne;
fn etb(g: &mut GameState, c: &Case) -> ObjectId {
    let s = play(g, &c.def, &[], Pick::default());
    let q = pending(g);
    stack(g, q, s, 1, None);
    s
}
fn mana(g: &GameState, x: ObjectId) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateManaAbility{source,..} if *source==x))
        .collect()
}
fn grave(c: &Case) {
    let mut g = game();
    let s = permanent(&mut g, c);
    match c.id {
        28341 => {
            let b = add(&mut g, BEAR, B);
            begin(&mut g, s);
            let q = block(&mut g, s, b);
            stack(&mut g, q, s, 1, None);
            let mut h = g.clone();
            out(&mut h, s);
            pop(&mut h);
            assert!(h.battlefield.contains(&b));
            pop(&mut g);
            assert!(!g.battlefield.contains(&b));
        }
        28346 => {
            let a = bear(&mut g);
            attackers(&mut g, s, &[a]);
            let b = bear(&mut g);
            g.combat
                .as_mut()
                .unwrap()
                .attackers
                .push(ironsmith::AttackerInfo {
                    creature: b,
                    target: AttackTarget::Player(B),
                });
            pop(&mut g);
            for k in [StaticAbility::deathtouch(), StaticAbility::lifelink()] {
                assert!(g.object_has_ability(a, &k) && !g.object_has_ability(b, &k));
            }
        }
        28391 | 28393 => {
            let mut ids = vec![];
            for _ in 0..2 {
                ids.push(play(&mut g, &d(BEAR), &[], Pick::default()));
                let q = pending(&mut g);
                stack(&mut g, q, s, 1, None);
            }
            resolve(
                &mut g,
                Pick {
                    decline: true,
                    ..Default::default()
                },
            );
            assert!(!g.battlefield.contains(&s) && !g.battlefield.contains(&ids[1]));
            pop(&mut g);
            assert!(g.battlefield.contains(&ids[0]));
        }
        28415 => {
            let y = give(&mut g, "Sol Ring", GY);
            g.remove_summoning_sickness(s);
            activate(&mut g, s, 0, "b", Some(y));
            assert!(g.player(A).unwrap().graveyard.contains(&y));
            let mut h = g.clone();
            out(&mut h, y);
            pop(&mut h);
            assert_eq!(h.player(A).unwrap().life, 20);
            pop(&mut g);
            assert_eq!(g.exile.len(), 1);
            assert_eq!(g.player(A).unwrap().life, 22);
        }
        28441 => {
            begin(&mut g, s);
            let q = hit(&mut g, false);
            stack(&mut g, q, s, 1, None);
            let before = g.player(B).unwrap().life;
            for n in [BEAR, "Ornithopter", "Sol Ring"] {
                give(&mut g, n, GY);
            }
            pop(&mut g);
            assert_eq!(g.player(B).unwrap().life, before - 2);
        }
        28455 => {
            for (pip, n) in [("b", 2), ("r", 2), ("g", 1)] {
                let mut h = g.clone();
                fund(&mut h, pip);
                assert_eq!(mana(&h, s).len(), n);
                if n == 2 {
                    let LegalAction::ActivateManaAbility { ability_index, .. } =
                        mana(&h, s).pop().unwrap()
                    else {
                        unreachable!()
                    };
                    ironsmith::special_actions::perform_activate_mana_ability(
                        &mut h,
                        A,
                        s,
                        ability_index,
                        &mut First,
                    )
                    .unwrap();
                    assert!(h.is_tapped(s));
                    assert_eq!(h.player(A).unwrap().mana_pool.total(), 2);
                }
            }
        }
        28483 => {
            let a = g.create_object_from_definition(&d(BEAR), B, GY);
            let b = g.create_object_from_definition(&d("Sol Ring"), B, GY);
            fund(&mut g, "2");
            let x = action(&g, s, 0).unwrap();
            act(&mut g, A, x, &mut Pick::target(Target::Player(B))).unwrap();
            for (choice, n) in [(a, 22), (b, 20)] {
                let mut h = g.clone();
                resolve(
                    &mut h,
                    Pick {
                        choice: Some(choice),
                        ..Default::default()
                    },
                );
                assert_eq!(h.player(A).unwrap().life, n);
                assert_eq!(h.exile.len(), 1);
            }
        }
        28551 => {
            give(&mut g, BEAR, Zone::Hand);
            activate(&mut g, s, 0, "2r", None);
            resolve(
                &mut g,
                Pick {
                    skip: true,
                    number: Some(0),
                    ..Default::default()
                },
            );
            assert_eq!(g.counter_count(s, P), 1);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            assert!(g.player(A).unwrap().graveyard.is_empty());
        }
        28556 => {
            g.set_summoning_sick(s);
            assert!(mana(&g, s).is_empty());
            g.remove_summoning_sickness(s);
            let a = mana(&g, s).pop().unwrap();
            act(&mut g, A, a, &mut First).unwrap();
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
            assert!(g.is_tapped(s));
        }
        28558 => {
            give(&mut g, BEAR, LIB);
            let a = bear(&mut g);
            attackers(&mut g, s, &[a]);
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            assert_eq!(g.battlefield.len(), 3);
        }
        28572 => {
            for (color, ok) in [
                (ColorSet::BLUE, false),
                (ColorSet::BLACK, false),
                (ColorSet::RED, true),
            ] {
                let x = add(&mut g, "Bonesplitter", A);
                change(&mut g, x, Modification::SetColors(color));
                let _ = g.attach_object_to_target(x, AttachmentTarget::Object(s));
                sba(&mut g);
                assert_eq!(g.current_power(s), Some(if ok { 5 } else { 3 }));
            }
        }
        _ => unreachable!(),
    }
}
fn green(c: &Case) {
    let mut g = game();
    match c.id {
        28445 => {
            let y = give(&mut g, "Ornithopter", GY);
            let s = play(&mut g, &c.def, &[], Pick::default());
            let q = pending(&mut g);
            stack(&mut g, q, s, 1, Some(Target::Object(y)));
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        28456 => {
            add(&mut g, "Night of Souls' Betrayal", A);
            let a = bear(&mut g);
            let s = etb(&mut g, c);
            pop(&mut g);
            sba(&mut g);
            assert!(!g.battlefield.contains(&a) && g.battlefield.contains(&s));
        }
        28519 => {
            let y = give(&mut g, "Ornithopter", GY);
            let a = add(&mut g, "Gravedigger", A);
            let def = CardDefinitionBuilder::new(CardId::new(), "Gift")
                .card_types(vec![CardType::Instant])
                .mana_cost(ManaCost::new())
                .with_spell_effect(vec![Effect::gain_life(1)])
                .build();
            let x = g.create_object_from_definition(&def, A, Zone::Hand);
            cast_action(&mut g, A, x, &mut Pick::default());
            pop(&mut g);
            let s = permanent(&mut g, c);
            step(&mut g, s, Step::BeginCombat, Some(a));
            pop(&mut g);
            let t = *g.battlefield.iter().find(|&&x| x != s && x != a).unwrap();
            let q = pending(&mut g);
            stack(&mut g, q, t, 1, Some(Target::Object(y)));
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        28617 => {
            let s = permanent(&mut g, c);
            let y = add(&mut g, "Hill Giant", B);
            for z in [Zone::Stack, BF] {
                let x = g.create_object_from_definition(&unit(Subtype::Archer), A, z);
                effect(
                    &mut g,
                    x,
                    A,
                    Effect::deal_damage(1, ChooseSpec::SpecificObject(y)),
                );
                let q = pending(&mut g);
                stack(&mut g, q, s, usize::from(z == BF), None);
            }
            pop(&mut g);
            assert_eq!(g.player(B).unwrap().life, 19);
        }
        28643 => {
            let s = permanent(&mut g, c);
            let y = add(&mut g, BEAR, B);
            activate(&mut g, s, 0, "2r", Some(y));
            pop(&mut g);
            pt(&mut g, y, 2, 4);
            fund(&mut g, "r");
            assert!(action(&g, y, 0).is_none());
            g.turn.priority_player = Some(B);
            g.player_mut(B).unwrap().mana_pool.add(ManaSymbol::Red, 1);
            let a = ironsmith::compute_legal_actions(&g, B)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==y))
                .unwrap();
            act(&mut g, B, a, &mut First).unwrap();
            pop(&mut g);
            pt(&mut g, y, 3, 4);
        }
        28647 | 28648 => {
            let s = etb(&mut g, c);
            pop(&mut g);
            out(&mut g, s);
            let a = creature(&mut g, "Ram", 4, 5);
            change(
                &mut g,
                a,
                Modification::AddAbility(StaticAbility::trample()),
            );
            let b = add(&mut g, "Hill Giant", B);
            if c.id == 28647 {
                effect(
                    &mut g,
                    a,
                    A,
                    Effect::deal_damage(1, ChooseSpec::SpecificObject(b)),
                );
                let q = pending(&mut g);
                stack(&mut g, q, s, 1, None);
                pop(&mut g);
                assert!(!g.battlefield.contains(&b));
            } else {
                begin(&mut g, a);
                block(&mut g, a, b);
                hit(&mut g, false);
                assert_eq!(g.player(B).unwrap().life, 19);
            }
        }
        28649 => {
            let y = bear(&mut g);
            for _ in 0..3 {
                give(&mut g, BEAR, Zone::Hand);
                give(&mut g, BEAR, LIB);
            }
            effect(&mut g, y, A, Effect::discard(2));
            let s = permanent(&mut g, c);
            attackers(&mut g, s, &[s]);
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 3);
            assert_eq!(g.player(A).unwrap().hand.len(), 3);
        }
        28655 => {
            let x = add(&mut g, "Sol Ring", A);
            let a = mana(&g, x).pop().unwrap();
            act(&mut g, A, a, &mut First).unwrap();
            assert!(g.stack.is_empty());
            let s = play(&mut g, &c.def, &[], Pick::default());
            let q = pending(&mut g);
            put_triggers_on_stack_with_dm(&mut g, &mut q.clone(), &mut First).unwrap();
            assert!(g.stack.is_empty());
            assert!(g.battlefield.contains(&s) && g.battlefield.contains(&x));
        }
        28677 | 28678 => {
            let n = if c.id == 28677 { 1 } else { 2 };
            g.player_mut(A).unwrap().energy_counters = n;
            let s = etb(&mut g, c);
            resolve(
                &mut g,
                Pick {
                    decline: n == 2,
                    ..Default::default()
                },
            );
            assert_eq!(g.battlefield.contains(&s), n == 2);
            assert_eq!(
                g.player(A).unwrap().energy_counters,
                if n == 2 { 0 } else { 2 }
            );
            assert_eq!(g.player(A).unwrap().hand.len(), usize::from(n == 1));
        }
        28711 | 28712 => {
            let s = permanent(&mut g, c);
            let a = give(&mut g, BEAR, GY);
            let y = g.move_object_by_effect(s, GY).unwrap();
            let mut q = pending(&mut g);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Pick::target(Target::Object(a)))
                .unwrap();
            assert!(g.player(A).unwrap().graveyard.contains(&y));
            let mut h = g.clone();
            out(&mut h, a);
            pop(&mut h);
            assert!(h.player(A).unwrap().graveyard.contains(&y));
            let mut h = g.clone();
            resolve(
                &mut h,
                Pick {
                    decline: true,
                    ..Default::default()
                },
            );
            assert!(h.player(A).unwrap().hand.is_empty());
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            assert_eq!(g.exile.len(), 1);
        }
        28720 => {
            let x = add(&mut g, "Sol Ring", B);
            let s = permanent(&mut g, c);
            assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
            g.move_object_by_effect(x, GY).unwrap();
            let q = pending(&mut g);
            stack(&mut g, q, s, 1, None);
            pop(&mut g);
            let t = *g.battlefield.iter().find(|&&x| x != s).unwrap();
            assert_eq!(g.current_controller(t), Some(A));
            assert!(g.current_has_subtype(t, Subtype::Gremlin));
        }
        _ => unreachable!(),
    }
}
fn watch(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Observer")
        .card_types(vec![CardType::Enchantment])
        .with_trigger(
            ironsmith::triggers::Trigger::player_shuffles_library(
                ironsmith::PlayerFilter::Specific(p),
                false,
                false,
            ),
            vec![Effect::gain_life(1)],
        )
        .build();
    g.create_object_from_definition(&d, A, BF)
}
fn zenith(c: &Case) {
    let mut g = game();
    let a = watch(&mut g, A);
    let b = watch(&mut g, B);
    let p = if c.id == 28660 { B } else { A };
    let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.object_mut(x).unwrap().x_value = Some(2);
    if p == B {
        g.set_current_controller(x, p).unwrap();
    }
    let t = g.create_object_from_definition(&d(BEAR), p, LIB);
    let key = g.object(t).unwrap().stable_id;
    g.push_to_stack(StackEntry::new(x, p).with_x(2));
    if c.id == 28659 {
        effect(&mut g, b, B, Effect::counter(ChooseSpec::SpecificObject(x)));
        assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
        assert!(g.player(A).unwrap().library.contains(&t));
    } else {
        resolve(
            &mut g,
            Pick {
                choice: Some(t),
                ..Default::default()
            },
        );
        let z = g.find_object_by_stable_id(key).unwrap();
        assert!(g.battlefield.contains(&z));
        assert_eq!(g.current_controller(z), Some(p));
        assert_eq!(g.player(A).unwrap().library.len(), 1);
        assert!(g.player(B).unwrap().library.is_empty());
    }
    // The trigger specifically watches players shuffling their own libraries.
    // Foreign-library shuffles require checking the event's actor directly.
    if c.id == 28660 {
        let events = g
            .turn_store
            .turn_history
            .event_records
            .iter()
            .filter_map(|e| {
                e.event
                    .downcast::<ironsmith::events::other::ShuffleLibraryEvent>()
            })
            .map(|e| (e.player, e.shuffler))
            .collect::<Vec<_>>();
        assert_eq!(events, vec![(B, B), (A, B)]);
    }
    let q = pending(&mut g);
    for (observer, player) in [(a, A), (b, B)] {
        assert_eq!(
            q.entries.iter().filter(|e| e.source == observer).count(),
            if player == p && c.id != 28659 {
                if p == B { 1 } else { 2 }
            } else {
                0
            }
        );
    }
}
fn grenzo(c: &Case) {
    let mut g = game();
    match c.id {
        28727..=28730 => {
            let b = add(&mut g, "Ornithopter", B);
            let l = add(&mut g, "Forest", B);
            let spares = (c.id == 28729).then(|| [add(&mut g, BEAR, B), add(&mut g, BEAR, A)]);
            let selected = (c.id == 28729).then(|| add(&mut g, BEAR, A));
            if c.id == 28728 {
                change(
                    &mut g,
                    b,
                    Modification::AddAbility(StaticAbility::protection(
                        ironsmith_core::ProtectionFrom::Color(ColorSet::RED),
                    )),
                );
            }
            let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(x, A));
            let mut dm = Pick {
                choice: Some(b),
                ..Default::default()
            };
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            if c.id == 28729 {
                dm.decisions.dedup();
                assert_eq!(dm.decisions, vec![A, B]);
            }
            assert!(!g.battlefield.contains(&b) && !g.battlefield.contains(&l));
            if let Some([other_b, other_a]) = spares {
                assert_eq!(g.battlefield.len(), 3);
                assert!(g.battlefield.contains(&other_b));
                assert!(
                    g.battlefield.contains(&other_a) || g.battlefield.contains(&selected.unwrap())
                );
            } else {
                assert!(
                    g.battlefield.is_empty(),
                    "Ogre is the only creature B can choose"
                );
            }
        }
        28736 | 28737 => {
            if c.id == 28736 {
                add(&mut g, "Leyline of the Void", B);
            }
            let s = permanent(&mut g, c);
            let t = give(&mut g, BEAR, LIB);
            let key = g.object(t).unwrap().stable_id;
            let observer = add(&mut g, "Desecrated Tomb", A);
            activate(&mut g, s, 0, "2", None);
            pop(&mut g);
            let z = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(g.object(z).unwrap().zone, BF);
            let q = pending(&mut g);
            stack(&mut g, q, observer, usize::from(c.id == 28737), None);
        }
        28739..=28741 => {
            let s = permanent(&mut g, c);
            let land = c.id == 28740;
            let def = if land { d("Forest") } else { d("Ornithopter") };
            g.create_object_from_definition(&def, B, LIB);
            begin(&mut g, s);
            let mut q = hit(&mut g, false);
            put_triggers_on_stack_with_dm(
                &mut g,
                &mut q,
                &mut Pick {
                    last: true,
                    ..Default::default()
                },
            )
            .unwrap();
            pop(&mut g);
            assert_eq!(g.exile.len(), 1);
            let y = g.exile[0];
            assert!(!g.is_face_down(y));
            g.combat = None;
            g.turn.phase = Phase::NextMain;
            g.turn.step = None;
            g.turn.priority_player = Some(A);
            let acts = ironsmith::compute_legal_actions(&g, A).unwrap();
            assert_eq!(
                acts.iter()
                    .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==y)),
                !land
            );
            assert!(
                !acts
                    .iter()
                    .any(|a| matches!(a, LegalAction::PlayLand { .. }))
            );
            ironsmith::turn::execute_cleanup_step(&mut g);
            g.next_turn();
            assert!(g.exile.contains(&y));
        }
        28752 => {
            let s = permanent(&mut g, c);
            let b = add(&mut g, BEAR, B);
            let base = g.current_power(s).unwrap();
            effect(
                &mut g,
                b,
                B,
                Effect::deal_damage(2, ChooseSpec::SpecificPlayer(A)),
            );
            assert_eq!(g.current_power(s), Some(base + 2));
            effect(&mut g, s, A, Effect::pay_life(3));
            assert_eq!(g.current_power(s), Some(base + 5));
        }
        28760 => {
            let a = bear(&mut g);
            let s = play(&mut g, &c.def, &[], Pick::default());
            assert_eq!(g.counter_count(s, M), 4);
            g.move_object_by_effect(s, GY).unwrap();
            let mut q = pending(&mut g);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Pick::target(Target::Object(a)))
                .unwrap();
            resolve(
                &mut g,
                Pick {
                    decline: true,
                    ..Default::default()
                },
            );
            assert_eq!(g.counter_count(a, M), 4);
        }
        _ => unreachable!(),
    }
}
fn grim(c: &Case) {
    let mut g = game();
    match c.id {
        28783 => {
            let mut both = unit(Subtype::Vampire);
            both.card.subtypes.push(Subtype::Dinosaur);
            let y = g.create_object_from_definition(&both, A, GY);
            g.create_object_from_definition(&unit(Subtype::Dinosaur), A, GY);
            play(
                &mut g,
                &c.def,
                &[],
                Pick {
                    choice: Some(y),
                    ..Default::default()
                },
            );
            assert_eq!(g.player(A).unwrap().hand.len(), 2);
        }
        28795 => {
            let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(x, A));
            let y = give(&mut g, BEAR, GY);
            out(&mut g, y);
            for n in [BEAR, "Ornithopter", "Sol Ring"] {
                give(&mut g, n, GY);
                give(&mut g, n, LIB);
            }
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 2);
        }
        28818 => {
            let s = play(&mut g, &c.def, &[], Pick::default());
            assert!(action(&g, s, 0).is_none());
            let t = play(&mut g, &c.def, &[], Pick::default());
            activate(&mut g, s, 0, "", Some(t));
            pop(&mut g);
            assert_eq!((g.counter_count(s, M), g.counter_count(t, M)), (2, 4));
        }
        28820 => {
            let s = permanent(&mut g, c);
            effect(
                &mut g,
                s,
                A,
                Effect::deal_damage(1, ChooseSpec::SpecificPlayer(B)),
            );
            let y = g.move_object_by_effect(s, GY).unwrap();
            activate(&mut g, y, 0, "br", None);
            pop(&mut g);
            let t = g.battlefield[0];
            assert_eq!(g.counter_count(t, CounterType::Finality), 1);
        }
        28821 => {
            let x = g.create_object_from_definition(&c.def, A, Zone::Hand);
            fund(&mut g, "2b");
            let a = g.create_object_from_definition(&d(BEAR), A, Zone::Stack);
            g.push_to_stack(StackEntry::new(a, A));
            effect(&mut g, x, A, Effect::counter(ChooseSpec::SpecificObject(a)));
            let legal = |g: &GameState| {
                ironsmith::compute_legal_actions(g, A)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
            };
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            assert!(!legal(&g));
            let b = bear(&mut g);
            g.move_object_by_effect(b, GY).unwrap();
            assert!(legal(&g));
        }
        28834 => {
            let s = permanent(&mut g, c);
            for _ in 0..5 {
                give(&mut g, BEAR, Zone::Hand);
            }
            give(&mut g, BEAR, LIB);
            pt(&mut g, s, 1, 1);
            g.push_to_stack(StackEntry::ability(
                s,
                A,
                vec![Effect::draw(1), Effect::discard(1)],
            ));
            pop(&mut g);
            sba(&mut g);
            assert!(g.battlefield.contains(&s));
            pt(&mut g, s, 1, 1);
        }
        28838 => {
            let s = permanent(&mut g, c);
            g.remove_summoning_sickness(s);
            g.untap(s);
            let mut q = attack(&mut g, &[s]);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            assert!(g.stack.is_empty());
            assert_eq!(g.counter_count(s, P), 0);
        }
        _ => unreachable!(),
    }
}
fn unusual(c: &Case) {
    let mut g = game();
    match c.id {
        27947 => {
            permanent(&mut g, c);
            let t = add(&mut g, "Torbran, Thane of Red Fell", B);
            let mut results = vec![];
            for last in [false, true] {
                let mut h = g.clone();
                h.push_to_stack(StackEntry::ability(
                    t,
                    B,
                    vec![Effect::deal_damage(2, ChooseSpec::SpecificPlayer(A))],
                ));
                resolve(
                    &mut h,
                    Pick {
                        last,
                        ..Default::default()
                    },
                );
                results.push(h.player(A).unwrap().life);
            }
            results.sort();
            assert_eq!(results, [12, 14]);
        }
        28038 => {
            let s = play(
                &mut g,
                &c.def,
                &[],
                Pick {
                    keyword: Some("even"),
                    ..Default::default()
                },
            );
            give(&mut g, BEAR, LIB);
            let def = CardDefinitionBuilder::new(CardId::new(), "Gift")
                .card_types(vec![CardType::Instant])
                .mana_cost(ManaCost::new())
                .with_spell_effect(vec![Effect::gain_life(1)])
                .build();
            for n in 0..4 {
                let t = g.create_object_from_definition(&def, B, Zone::Hand);
                cast_action(&mut g, B, t, &mut Pick::default());
                assert_eq!(g.stack.len(), if n == 3 { 1 } else { 2 });
                if n < 3 {
                    pop(&mut g);
                }
                pop(&mut g);
            }
            assert!(g.battlefield.contains(&s));
            assert_eq!(g.counter_count(s, P), 1);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            assert_eq!(g.player(A).unwrap().life, 22);
        }
        28223 => {
            for d in [&c.def, &d("Midnight Scavengers"), &d("Chittering Host")] {
                g.register_linked_face_definition(d);
            }
            let s = permanent(&mut g, c);
            add(&mut g, "Midnight Scavengers", A);
            step(&mut g, s, Step::BeginCombat, None);
            pop(&mut g);
            let t = *g
                .battlefield
                .iter()
                .find(|&&x| g.object(x).unwrap().name == "Chittering Host")
                .unwrap();
            let q = pending(&mut g);
            stack(&mut g, q, t, 1, None);
            let a = bear(&mut g);
            pop(&mut g);
            let b = bear(&mut g);
            pt(&mut g, a, 3, 2);
            pt(&mut g, b, 2, 2);
            assert!(
                g.object_has_ability(a, &StaticAbility::menace())
                    && !g.object_has_ability(b, &StaticAbility::menace())
            );
        }
        28290 => {
            let s = g.create_object_from_definition(&c.def, B, BF);
            let a = bear(&mut g);
            g.remove_summoning_sickness(a);
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            let mut co = CombatState::default();
            ironsmith::apply_attacker_declarations(
                &mut g,
                &mut co,
                &mut TriggerQueue::new(),
                &[AttackerDeclaration {
                    creature: a,
                    target: AttackTarget::Planeswalker(s),
                }],
            )
            .unwrap();
            g.combat = Some(co);
            let n = g.counter_count(s, CounterType::Loyalty);
            g.add_counters(s, CounterType::Loyalty, 7 - n).unwrap();
            sba(&mut g);
            pt(&mut g, s, 7, 7);
            let mut h = g.clone();
            block(&mut h, a, s);
            hit(&mut h, false);
            assert_eq!(h.damage_on(s), 2);
            hit(&mut g, false);
            assert_eq!(g.damage_on(s), 0);
            assert_eq!(g.counter_count(s, CounterType::Loyalty), 7);
        }
        28657 => {
            for last in [false, true] {
                let mut h = g.clone();
                for _ in 0..4 {
                    give(&mut h, "Sol Ring", LIB);
                }
                give(&mut h, "Forest", LIB);
                give(&mut h, BEAR, LIB);
                let x = h.create_object_from_definition(&c.def, A, Zone::Stack);
                h.object_mut(x).unwrap().x_value = Some(5);
                h.push_to_stack(StackEntry::new(x, A).with_x(5));
                resolve(
                    &mut h,
                    Pick {
                        all: true,
                        last,
                        decline: last,
                        ..Default::default()
                    },
                );
                assert_eq!(h.battlefield.len() + h.player(A).unwrap().hand.len(), 2);
                assert_ne!(h.battlefield.len(), 1);
            }
        }
        28837 => {
            let s = permanent(&mut g, c);
            for n in [
                "Isamaru, Hound of Konda",
                BEAR,
                "Forest",
                "Island",
                "Sol Ring",
                "Bonesplitter",
            ] {
                g.create_object_from_definition(&d(n), B, GY);
            }
            attackers(&mut g, s, &[s]);
            resolve(
                &mut g,
                Pick {
                    by_type: true,
                    ..Default::default()
                },
            );
            assert_eq!(g.exile.len(), 3);
            assert_eq!(g.counter_count(s, P), 3);
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "grave" => grave(c),
        "green" => green(c),
        "grenzo" => grenzo(c),
        "grim" => grim(c),
        "unusual" => unusual(c),
        "zenith" => zenith(c),
        _ => unreachable!(),
    }
}
