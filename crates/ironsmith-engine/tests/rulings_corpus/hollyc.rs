//! Named rulings from Grimoire Thief through Gutter Grime.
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
    scry: usize,
    reveal: usize,
    public_exile: bool,
    saw_opponent: bool,
    all: bool,
    one: bool,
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
    fn decide_partition(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::PartitionContext,
    ) -> Vec<ObjectId> {
        self.scry += c.cards.len();
        vec![]
    }
    fn view_cards(
        &mut self,
        _: &GameState,
        _: PlayerId,
        ids: &[ObjectId],
        c: &ironsmith::decisions::context::ViewCardsContext,
    ) {
        if c.public {
            self.reveal += ids.len();
        }
    }

    fn decide_number(&mut self, g: &GameState, c: &NumberContext) -> u32 {
        self.number
            .map_or_else(|| First.decide_number(g, c), |n| n.clamp(c.min, c.max))
    }
    fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
        self.public_exile |= !g.exile.is_empty() && g.exile.iter().all(|&x| !g.is_face_down(x));
        !self.decline && c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.decisions.push(c.player);
        if c.player == A
            && g.battlefield
                .iter()
                .any(|&x| g.current_controller(x) == Some(B))
        {
            self.saw_opponent = true;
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
use ironsmith::{ChooseSpec, Effect};
fn effect(g: &mut GameState, s: ObjectId, p: PlayerId, e: Effect) {
    g.push_to_stack(StackEntry::ability(s, p, vec![e]));
    pop(g);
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
fn can(g: &GameState, x: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .any(|a| {
            matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x)
                | matches!(a,LegalAction::PlayLand{land_id}if *land_id==x)
        })
}
fn legal(g: &GameState, b: ObjectId, x: ObjectId) -> bool {
    ironsmith::combat_state::declare_blockers(g, &mut g.combat.clone().unwrap(), vec![(b, x)])
        .is_ok()
}
fn phase(g: &mut GameState, x: ObjectId, n: usize) {
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::End);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    stack(g, q, x, n, None)
}
fn pay(g: &mut GameState, s: ObjectId, n: usize, cost: &str, t: Target) {
    fund(g, cost);
    let a = action(g, s, n).unwrap();
    act(g, A, a, &mut Pick::target(t)).unwrap()
}
fn grimoire(c: &Case) {
    let mut g = game();
    let s = permanent(&mut g, c);
    match c.id {
        28842 | 28843 => {
            let z = permanent(&mut g, c);
            for (id, name) in [(s, "Opt"), (z, "Shock")] {
                for _ in 0..3 {
                    g.create_object_from_definition(&d(name), B, LIB);
                }
                effect(&mut g, id, A, Effect::tap(ChooseSpec::SpecificObject(id)));
                let q = pending(&mut g);
                stack(&mut g, q, id, 1, Some(Target::Player(B)));
                pop(&mut g);
            }
            assert_eq!(g.exile.len(), 6);
            assert!(g.exile.iter().all(|&x| g.is_face_down(x)));
            let mut keep = None;
            for (name, p) in [("Opt", A), ("Shock", B), ("Opt", B)] {
                let x = g.create_object_from_definition(&d(name), p, Zone::Stack);
                if name == "Shock" {
                    keep = Some(x);
                }
                g.push_to_stack(StackEntry::new(x, p).with_targets(if name == "Shock" {
                    vec![Target::Player(A)]
                } else {
                    vec![]
                }));
            }
            activate(&mut g, s, 0, "u", None);
            pop(&mut g);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(Some(g.stack[0].object_id), keep);
            assert_eq!(g.exile.iter().filter(|&&i| g.is_face_down(i)).count(), 3);
        }
        28846 => {
            for (n, p) in [("Ornithopter", B), (BEAR, A), ("Sol Ring", B)] {
                g.create_object_from_definition(&d(n), p, GY);
            }
            g.add_counters(s, CounterType::Study, 3).unwrap();
            activate(&mut g, s, 1, "", None);
            pop(&mut g);
            assert_eq!(g.battlefield.len(), 2);
            assert!(
                g.battlefield
                    .iter()
                    .all(|&i| g.current_controller(i) == Some(A)
                        && g.current_has_subtype(i, Subtype::Zombie))
            );
        }
        28866 => {
            g.create_object_from_definition(&d("Ornithopter"), B, LIB);
            pay(&mut g, s, 0, "2", Target::Player(B));
            pop(&mut g);
            let y = g.exile[0];
            assert!(can(&g, y));
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::BeginCombat);
            assert!(!can(&g, y));
        }
        28911 => {
            phase(&mut g, s, 1);
            pop(&mut g);
            let mut owners = vec![];
            for &x in &g.battlefield {
                if x != s {
                    let o = g.object(x).unwrap();
                    assert_eq!(Some(o.owner), g.current_controller(x));
                    assert!(g.current_has_subtype(x, Subtype::Plant));
                    owners.push(o.owner);
                }
            }
            assert_eq!(owners.len(), 2);
            assert!(owners.contains(&A) && owners.contains(&B));
        }
        28913 => {
            let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
            let s = permanent(&mut g, c);
            let y = g.create_token_object_from_definition(&d(BEAR), B, BF);
            g.player_mut(B).unwrap().life = 0;
            g.add_counters(y, CounterType::MinusOneMinusOne, 2).unwrap();
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut q).unwrap();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            stack(&mut g, q, s, 1, None);
            pop(&mut g);
            assert_eq!(g.counter_count(s, P), 1);
        }
        28953 | 29112 => {
            let b = add(&mut g, BEAR, B);
            let z = add(&mut g, BEAR, B);
            begin(&mut g, s);
            let base = g.current_power(s).unwrap();
            if c.id == 29112 {
                for _ in 0..2 {
                    activate(&mut g, s, 0, "r", None);
                    pop(&mut g);
                }
                assert!(!legal(&g, b, s));
            }
            g.turn.step = Some(Step::DeclareBlockers);
            let mut co = g.combat.take().unwrap();
            ironsmith::combat_state::declare_blockers(&g, &mut co, vec![(b, s), (z, s)]).unwrap();
            g.combat = Some(co);
            if c.id == 28953 {
                activate(&mut g, s, 0, "r", None);
                pop(&mut g);
                fund(&mut g, "r");
                assert!(action(&g, s, 0).is_none());
                assert_eq!(g.current_power(s), Some(base + 2));
            }
        }
        28961 => {
            for n in ["Forest", "Ornithopter", "Sol Ring"] {
                give(&mut g, n, LIB);
            }
            effect(&mut g, s, A, Effect::mill(3));
            let q = pending(&mut g);
            stack(&mut g, q, s, 3, None);
            for _ in 0..3 {
                pop(&mut g);
            }
            out(&mut g, s);
            let ys: Vec<_> = g
                .exile
                .iter()
                .copied()
                .filter(|&i| g.object(i).unwrap().name != c.name)
                .collect();
            fund(&mut g, "1");
            assert_eq!(ys.len(), 3);
            for &i in &ys {
                assert!(!can(&g, i));
            }
            permanent(&mut g, c);
            for &i in &ys {
                assert!(can(&g, i));
            }
        }
        28974 => {
            let a = bear(&mut g);
            let b = add(&mut g, BEAR, B);
            for x in [a, s] {
                g.remove_summoning_sickness(x);
            }
            let q = attack(&mut g, &[s, a]);
            stack(&mut g, q, s, 1, Some(Target::Object(b)));
            assert!(legal(&g, b, a));
            pop(&mut g);
            assert!(!legal(&g, b, a) && !legal(&g, b, s));
        }
        28985 | 28986 => {
            let t = give(&mut g, BEAR, GY);
            let a = give(&mut g, "Raise Dead", Zone::Hand);
            fund(&mut g, "b");
            assert!(!can(&g, a));
            let mut h = g.clone();
            out(&mut h, s);
            assert!(can(&h, a));
            let x = add(&mut g, "Tormod's Crypt", A);
            pay(&mut g, x, 0, "", Target::Player(A));
            pop(&mut g);
            assert!(!g.player(A).unwrap().graveyard.contains(&t));
            assert!(!g.exile.is_empty());
        }
        28987 => {
            for p in [A, B] {
                let mut h = g.clone();
                h.turn.active_player = p;
                phase(&mut h, s, 1);
                resolve(
                    &mut h,
                    Pick {
                        decline: true,
                        ..Default::default()
                    },
                );
                assert!(!h.battlefield.contains(&s));
                assert_eq!(h.player(A).unwrap().graveyard.len(), 1);
            }
        }
        _ => unreachable!(),
    }
}
fn spells(c: &Case) {
    let mut g = game();
    match c.id {
        28906 => {
            let b = add(&mut g, BEAR, B);
            g.add_counters(b, P, 2).unwrap();
            for _ in 0..6 {
                g.create_object_from_definition(&d(BEAR), B, LIB);
            }
            play(&mut g, &c.def, &[b], Pick::default());
            assert_eq!(g.player(B).unwrap().library.len(), 2);
            assert_eq!(g.player(B).unwrap().graveyard.len(), 5);
        }
        28948 => {
            let t = g.create_object_from_definition(&c.def, A, Zone::Hand);
            give(&mut g, BEAR, LIB);
            add(&mut g, "Ground Seal", A);
            activate(&mut g, t, 0, "2b", None);
            assert_eq!(g.stack.len(), 1);
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        29082 | 29085 => {
            give(&mut g, "Soul Warden", GY);
            if c.id == 29082 {
                give(&mut g, BEAR, GY);
            }
            give(&mut g, "Centaur Courser", GY);
            play(
                &mut g,
                &c.def,
                &[],
                Pick {
                    one: true,
                    ..Default::default()
                },
            );
            let n = if c.id == 29082 { 3 } else { 2 };
            assert_eq!(g.battlefield.len(), n);
            let q = pending(&mut g);
            assert_eq!(q.entries.len(), n - 1);
            stack(&mut g, q.clone(), q.entries[0].source, n - 1, None);
            for _ in 1..n {
                pop(&mut g);
            }
            assert_eq!(g.player(A).unwrap().life, 19 + n as i32);
        }
        29105 => {
            let a = g.create_token_object_from_definition(&d(BEAR), A, BF);
            let b = g.create_token_object_from_definition(&d(BEAR), B, BF);
            g.set_current_controller(a, B).unwrap();
            let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let mut e = StackEntry::new(s, A);
            e.chosen_modes = Some(vec![1]);
            g.push_to_stack(e);
            pop(&mut g);
            assert_eq!(g.current_controller(a), Some(A));
            assert_eq!(g.current_controller(b), Some(B));
        }
        29288 | 29289 => {
            for n in [BEAR, "Forest", "Island"] {
                give(&mut g, n, LIB);
            }
            let t = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(t, A));
            let mut dm = Pick::default();
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            assert!(dm.decisions.contains(&B));
            assert_eq!(g.player(A).unwrap().hand.len(), 2);
            assert_eq!(g.player(A).unwrap().library.len(), 1);
            if c.id == 29289 {
                assert!(dm.reveal >= 3);
            }
        }
        29292 => {
            let x = watch(&mut g, A);
            for skip in [true, false] {
                let mut h = g.clone();
                give(&mut h, BEAR, LIB);
                give(&mut h, BEAR, LIB);
                let y = give(&mut h, "Sol Ring", LIB);
                etb(&mut h, c);
                resolve(
                    &mut h,
                    Pick {
                        decline: skip,
                        skip,
                        choice: Some(y),
                        ..Default::default()
                    },
                );
                let q = pending(&mut h);
                stack(&mut h, q, x, usize::from(!skip), None);
                assert_eq!(h.battlefield.len(), if skip { 2 } else { 3 });
            }
        }
        29313 => {
            let a = bear(&mut g);
            let s = permanent(&mut g, c);
            assert!(g.attach_object_to_target(s, AttachmentTarget::Object(a)));
            for (n, damage) in [("Dryad Militant", 0), ("Savannah Lions", 1)] {
                let x = add(&mut g, n, B);
                effect(
                    &mut g,
                    x,
                    B,
                    Effect::deal_damage(1, ChooseSpec::SpecificObject(a)),
                );
                assert_eq!(g.damage_on(a), damage);
            }
        }
        29336 => {
            let a = creature(&mut g, "Probe", 5, 5);
            effect(&mut g, a, A, Effect::gain_life(3));
            effect(&mut g, a, A, Effect::lose_life(3));
            let s = play(&mut g, &c.def, &[], Pick::default());
            let q = pending(&mut g);
            stack(&mut g, q, s, 1, Some(Target::Object(a)));
            pop(&mut g);
            pt(&mut g, a, 2, 2);
        }
        29361 => {
            let s = play(&mut g, &c.def, &[], Pick::default());
            let mut q = pending(&mut g);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            assert!(g.stack.is_empty());
            add(&mut g, BEAR, B);
            play(&mut g, &c.def, &[], Pick::default());
            let mut q = pending(&mut g);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            assert_eq!(g.stack.len(), 1);
            assert!(g.battlefield.contains(&s));
        }
        29368 => {
            let a = add(&mut g, "Ornithopter", A);
            let b = add(&mut g, BEAR, B);
            give(&mut g, BEAR, LIB);
            let x = g.create_object_from_definition(&c.def, A, Zone::Hand);
            fund(&mut g, "1u");
            cast_action(&mut g, A, x, &mut Pick::target(Target::Object(b)));
            out(&mut g, a);
            pop(&mut g);
            assert_eq!(g.player(B).unwrap().hand.len(), 1);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        _ => unreachable!(),
    }
}
fn guard(c: &Case) {
    let mut g = game();
    for face in &c.faces {
        g.register_linked_face_definition(face);
    }
    let s = permanent(&mut g, c);
    match c.id {
        29041 => {
            let b = add(&mut g, "Groundbreaker", A);
            for _ in 0..3 {
                bear(&mut g);
            }
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(Step::End);
            let mut q = TriggerQueue::new();
            generate_and_queue_step_triggers(&mut g, &mut q);
            assert_eq!(q.entries.len(), 2);
            for first in [true, false] {
                let mut h = g.clone();
                for x in if first { [b, s] } else { [s, b] } {
                    stack(&mut h, q.clone(), x, 1, None);
                }
                pop(&mut h);
                pop(&mut h);
                assert!(!h.battlefield.contains(&b));
                assert_eq!(h.current_has_card_type(s, CardType::Land), first);
            }
        }
        29067 => {
            assert!(g.transform_permanent(s).unwrap());
            let a = creature(&mut g, "Frail", 1, 1);
            attackers(&mut g, s, &[s]);
            resolve(
                &mut g,
                Pick {
                    choice: Some(a),
                    ..Default::default()
                },
            );
            assert_eq!(g.current_toughness(a), Some(0));
            assert_eq!(g.battlefield.len(), 3);
            sba(&mut g);
            assert!(!g.battlefield.contains(&a));
            assert!(
                g.battlefield
                    .iter()
                    .any(|&x| x != a && g.object(x).unwrap().name == "Frail")
            );
        }
        29129 => {
            fund(&mut g, "1w");
            g.remove_summoning_sickness(s);
            let q = attack(&mut g, &[s]);
            stack(&mut g, q, s, 1, None);
            assert!(g.stack.is_empty());
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 2);
        }
        29140 | 29143 | 29144 => {
            for n in if c.id == 29140 {
                ["Forest", "Forest", BEAR]
            } else {
                ["Island", "Opt", BEAR]
            } {
                g.create_object_from_definition(&d(n), B, LIB);
            }
            begin(&mut g, s);
            let q = hit(&mut g, false);
            stack(&mut g, q, s, 1, None);
            let mut dm = Pick {
                decline: true,
                ..Default::default()
            };
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            assert_eq!(g.player(B).unwrap().library.len(), 3);
            assert!(g.exile.is_empty() && g.stack.is_empty());
            if c.id != 29140 {
                assert_eq!(
                    g.object(*g.player(B).unwrap().library.last().unwrap())
                        .unwrap()
                        .name,
                    "Island"
                );
            }
            if c.id == 29144 {
                assert!(dm.public_exile);
            }
        }
        29154 | 29155 => {
            let a = bear(&mut g);
            begin(&mut g, a);
            g.remove_summoning_sickness(s);
            activate(&mut g, s, 0, "2w", Some(a));
            assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(a)]);
            let y = bear(&mut g);
            let mut h = g.clone();
            resolve(
                &mut h,
                Pick {
                    choice: Some(y),
                    ..Default::default()
                },
            );
            change(&mut h, y, Modification::SetColors(ColorSet::WHITE));
            hit(&mut h, false);
            assert_eq!(h.player(B).unwrap().life, 20);
            resolve(
                &mut g,
                Pick {
                    choice: Some(s),
                    ..Default::default()
                },
            );
            change(&mut g, s, Modification::SetColors(ColorSet::GREEN));
            hit(&mut g, false);
            assert_eq!(g.player(B).unwrap().life, 18);
        }
        29165 => {
            let a = add(&mut g, "Sol Ring", A);
            assert!(g.object_has_ability(a, &StaticAbility::indestructible()));
            effect(&mut g, a, A, Effect::sacrifice_source());
            assert!(!g.battlefield.contains(&a));
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
        }
        29173 => {
            let a = bear(&mut g);
            play(&mut g, &d("Wrath of God"), &[], Pick::default());
            let mut q = pending(&mut g);
            assert_eq!(q.entries.len(), 1);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            pop(&mut g);
            assert!(!g.battlefield.contains(&s) && !g.battlefield.contains(&a));
            assert_eq!(g.player(A).unwrap().graveyard.len(), 3);
        }
        29237 | 29238 => {
            assert!(g.set_current_controller(s, B).is_ok());
            let a = bear(&mut g);
            attackers(&mut g, s, &[a]);
            pop(&mut g);
            for _ in 0..2 {
                g.combat = None;
                ironsmith::turn::execute_cleanup_step(&mut g);
                g.next_turn();
            }
            assert!(!g.object_has_ability(s, &StaticAbility::defender()));
            assert!(g.object_has_ability(s, &StaticAbility::trample()));
            g.untap(a);
            let q = attack(&mut g, &[a]);
            assert!(q.entries.iter().all(|e| e.source != s));
        }
        29269 => {
            use ironsmith::special_actions::{SpecialAction, TurnFaceUpMethod, perform};
            assert!(g.set_face_down(s));
            let b = add(&mut g, BEAR, B);
            begin(&mut g, s);
            block(&mut g, s, b);
            fund(&mut g, "u");
            g.turn.priority_player = Some(A);
            perform(
                SpecialAction::TurnFaceUp {
                    permanent_id: s,
                    method: TurnFaceUpMethod::MegamorphAbility,
                },
                &mut g,
                A,
                &mut First,
            )
            .unwrap();
            assert!(!g.is_face_down(s));
            hit(&mut g, false);
            assert_eq!(g.player(B).unwrap().life, 20);
            assert_eq!(g.damage_on(b), 2);
        }
        29285 => {
            g.player_mut(A).unwrap().energy_counters = 3;
            let a = bear(&mut g);
            attackers(&mut g, s, &[a]);
            pop(&mut g);
            let q = pending(&mut g);
            stack(&mut g, q, s, 1, Some(Target::Object(a)));
            pop(&mut g);
            out(&mut g, s);
            g.combat = None;
            ironsmith::turn::execute_cleanup_step(&mut g);
            g.next_turn();
            assert!(
                g.current_has_subtype(a, Subtype::Angel) && g.current_has_subtype(a, Subtype::Bear)
            );
        }
        29291 => {
            let a = add(&mut g, "Azure Mage", A);
            give(&mut g, BEAR, LIB);
            fund(&mut g, "3");
            g.tap(s);
            assert!(action(&g, a, 0).is_none());
            g.untap(s);
            g.remove_summoning_sickness(s);
            let ac = mana(&g, s).pop().unwrap();
            act(&mut g, A, ac, &mut First).unwrap();
            activate(&mut g, a, 0, "", None);
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        29309 => {
            for p in [A, B] {
                for _ in 0..3 {
                    g.create_object_from_definition(&d(BEAR), p, LIB);
                }
            }
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
            let mut q = TriggerQueue::new();
            generate_and_queue_step_triggers(&mut g, &mut q);
            stack(&mut g, q, s, 1, Some(Target::Player(B)));
            assert_eq!(g.stack.last().unwrap().targets, vec![Target::Player(B)]);
            let mut dm = Pick {
                one: true,
                ..Default::default()
            };
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            dm.decisions.dedup();
            assert_eq!(dm.decisions, vec![B, A]);
            assert!(dm.saw_opponent);
        }
        29326 => {
            effect(&mut g, s, B, Effect::lose_life(2));
            add(&mut g, "Bloodletter of Aclazotz", A);
            phase(&mut g, s, 1);
            pop(&mut g);
            assert_eq!(g.player(B).unwrap().life, 14);
            assert_eq!(g.player(A).unwrap().life, 24);
        }
        29362 | 29363 => {
            let b = add(&mut g, BEAR, B);
            let d = CardDefinitionBuilder::new(CardId::new(), "Walker")
                .card_types(vec![CardType::Planeswalker])
                .loyalty(10)
                .build();
            let w = g.create_object_from_definition(&d, B, BF);
            give(&mut g, BEAR, Zone::Hand);
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            g.remove_summoning_sickness(s);
            let mut co = CombatState::default();
            ironsmith::apply_attacker_declarations(
                &mut g,
                &mut co,
                &mut TriggerQueue::new(),
                &[AttackerDeclaration {
                    creature: s,
                    target: AttackTarget::Planeswalker(w),
                }],
            )
            .unwrap();
            g.combat = Some(co);
            block(&mut g, s, b);
            activate(&mut g, s, 0, "gg", None);
            for decline in [true, false] {
                let mut h = g.clone();
                resolve(
                    &mut h,
                    Pick {
                        decline,
                        ..Default::default()
                    },
                );
                // No assignment is submitted here. Accepting the ability
                // must already have fixed the recipient at resolution.
                h.turn.step = Some(Step::CombatDamage);
                let co = h.combat.clone().unwrap();
                ironsmith::execute_combat_damage_step_with_dm(
                    &mut h,
                    &co,
                    false,
                    &mut First,
                );
                assert_eq!(h.player(B).unwrap().life, 20);
                assert_eq!(
                    h.counter_count(w, CounterType::Loyalty),
                    if decline { 10 } else { 4 }
                );
            }
        }
        29372 => {
            give(&mut g, BEAR, Zone::Hand);
            activate(&mut g, s, 0, "", None);
            pop(&mut g);
            assert_eq!(g.exile.len(), 1);
            for lose in [false, true] {
                let mut h = g.clone();
                if lose {
                    h.set_current_controller(s, B).unwrap();
                } else {
                    h.move_object_by_effect(s, GY).unwrap();
                }
                let mut q = pending(&mut h);
                put_triggers_on_stack_with_dm(&mut h, &mut q, &mut First).unwrap();
                assert_eq!(h.stack.len(), 1);
                pop(&mut h);
                assert!(h.exile.is_empty());
                assert_eq!(
                    h.player(A).unwrap().graveyard.len(),
                    if lose { 1 } else { 2 }
                );
            }
        }
        29373 => {
            let a = creature(&mut g, "Small", 4, 4);
            let b = creature(&mut g, "Large", 4, 4);
            activate(&mut g, s, 0, "", None);
            assert!(g.stack.last().unwrap().targets.is_empty());
            g.add_counters(a, P, 1).unwrap();
            pop(&mut g);
            g.remove_counters(a, P, 1, None, None).unwrap();
            g.add_counters(b, P, 1).unwrap();
            assert!(
                g.object_has_ability(a, &StaticAbility::flying())
                    && !g.object_has_ability(b, &StaticAbility::flying())
            );
        }
        29384 | 29386 => {
            let a = bear(&mut g);
            let h = add(&mut g, "Halsin, Emerald Archdruid", A);
            attackers(&mut g, s, &[a]);
            resolve(
                &mut g,
                Pick {
                    choice: Some(a),
                    ..Default::default()
                },
            );
            let t = *g
                .battlefield
                .iter()
                .find(|&&x| g.current_has_subtype(x, Subtype::Skeleton))
                .unwrap();
            play(&mut g, &d("Diminish"), &[t], Pick::default());
            g.add_counters(t, P, 1).unwrap();
            play(&mut g, &d("Giant Growth"), &[t], Pick::default());
            pt(&mut g, t, 5, 5);
            activate(&mut g, h, 0, "1", Some(t));
            pop(&mut g);
            pt(&mut g, t, 8, 8);
            play(&mut g, &d("Diminish"), &[t], Pick::default());
            pt(&mut g, t, 5, 5);
        }
        _ => unreachable!(),
    }
}
fn ooze(c: &Case) {
    let mut g = game();
    let s = permanent(&mut g, c);
    let t = permanent(&mut g, c);
    let a = bear(&mut g);
    g.move_object_by_effect(a, GY).unwrap();
    let q = pending(&mut g);
    stack(&mut g, q.clone(), s, 1, None);
    stack(&mut g, q, t, 1, None);
    pop(&mut g);
    pop(&mut g);
    let mut tokens: Vec<_> = g
        .battlefield
        .iter()
        .copied()
        .filter(|&x| g.current_has_subtype(x, Subtype::Ooze))
        .collect();
    assert_eq!(tokens.len(), 2);
    g.add_counters(s, CounterType::Slime, 2).unwrap();
    tokens.sort_by_key(|&x| g.current_power(x));
    pt(&mut g, tokens[0], 1, 1);
    pt(&mut g, tokens[1], 3, 3);
    out(&mut g, s);
    pt(&mut g, tokens[1], 0, 0);
    sba(&mut g);
    assert!(!g.battlefield.contains(&tokens[1]) && g.battlefield.contains(&tokens[0]));
}
fn enlist(c: &Case) {
    for decline in [true, false] {
        let mut g = game();
        let s = permanent(&mut g, c);
        let a = bear(&mut g);
        for t in [s, a] {
            g.remove_summoning_sickness(t);
            give(&mut g, BEAR, LIB);
        }
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        let mut co = CombatState::default();
        let mut q = TriggerQueue::new();
        ironsmith::game_loop::apply_attacker_declarations_with_dm(
            &mut g,
            &mut co,
            &mut q,
            &[AttackerDeclaration {
                creature: s,
                target: AttackTarget::Player(B),
            }],
            &mut Pick {
                decline,
                skip: decline,
                choice: Some(a),
                ..Default::default()
            },
        )
        .unwrap();
        g.combat = Some(co);
        assert_eq!(g.is_tapped(a), !decline);
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        let mut dm = Pick::default();
        while !g.stack.is_empty() {
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
        }
        assert_eq!(dm.scry, if decline { 0 } else { 2 });
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "enlist" => enlist(c),
        "grimoire" => grimoire(c),
        "guard" => guard(c),
        "ooze" => ooze(c),
        "spells" => spells(c),
        _ => unreachable!(),
    }
}
