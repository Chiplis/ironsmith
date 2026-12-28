//! Named rulings from Gwenom through Haphazard Bombardment.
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
    orderers: Vec<PlayerId>,
    dest: Option<usize>,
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
    fn decide_order(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::OrderContext,
    ) -> Vec<ObjectId> {
        self.orderers.push(c.player);
        c.items.iter().rev().map(|v| v.0).collect()
    }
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
            assert!(
                c.requirements[0].legal_targets.contains(&t),
                "target {t:?} missing from {:?}, actual X {:?}",
                c.requirements[0].legal_targets,
                g.stack.first().and_then(|e| e.x_value)
            );
            vec![t]
        } else {
            First.decide_targets(g, c)
        }
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(i) = self.dest.as_mut()
            && c.options.len() >= 2
        {
            let answer = *i % 2;
            *i += 1;
            return vec![answer];
        }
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
fn part(g: &mut GameState, st: Step) -> TriggerQueue {
    g.turn.phase = if st == Step::Upkeep {
        Phase::Beginning
    } else {
        Phase::Combat
    };
    g.turn.step = Some(st);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    q
}
fn fire(g: &mut GameState, s: ObjectId, n: usize, cost: &str, t: Option<ObjectId>) {
    activate(g, s, n, cost, t);
    pop(g)
}
fn advance(g: &mut GameState) {
    g.combat = None;
    ironsmith::turn::execute_cleanup_step(g);
    g.next_turn()
}
fn gwenom(c: &Case) {
    let mut g = game();
    let s = permanent(&mut g, c);
    let top = give(
        &mut g,
        match c.id {
            29444 => "Village Rites",
            29446 => BEAR,
            _ => "Forest",
        },
        LIB,
    );
    let view = |g: &GameState| {
        g.effect_store
            .grant_registry
            .grants_private_library_top_view_of(g, A, A)
    };
    assert!(!view(&g));
    attackers(&mut g, s, &[s]);
    pop(&mut g);
    if c.id == 29441 {
        assert!(view(&g));
        g.turn.priority_player = Some(B);
        assert!(view(&g));
        advance(&mut g);
        assert!(!view(&g));
        return;
    }
    if c.id != 29444 {
        assert!(!can(&g, top));
    }
    g.combat = None;
    g.turn.phase = Phase::NextMain;
    g.turn.step = None;
    g.turn.priority_player = Some(A);
    assert!(can(&g, top));
    if c.id == 29444 {
        out(&mut g, s);
        assert!(!can(&g, top));
        let t = bear(&mut g);
        cast_action(
            &mut g,
            A,
            top,
            &mut Pick {
                choice: Some(t),
                ..Default::default()
            },
        );
        assert!(!g.battlefield.contains(&t));
        assert_eq!(g.player(A).unwrap().life, 19);
    } else if c.id == 29445 {
        let y = give(&mut g, "Island", Zone::Hand);
        act(&mut g, A, LegalAction::PlayLand { land_id: y }, &mut First).unwrap();
        assert!(!can(&g, top));
    } else {
        cast_action(&mut g, A, top, &mut Pick::default());
        assert_eq!(g.player(A).unwrap().life, 18);
    }
}
fn gwyndala(c: &Case) {
    let mut g = game();
    let s = etb(&mut g, c);
    pop(&mut g);
    let a = *g.battlefield.iter().find(|&&x| x != s).unwrap();
    let base = g.current_power(s).unwrap() - 1;
    let t = match c.id {
        29451 => add(&mut g, "Ancestral Blade", A),
        29453 => g.create_token_object_from_definition(&d("Bonesplitter"), A, BF),
        29454 => {
            let x = add(&mut g, "Bonesplitter", A);
            play(
                &mut g,
                &d("Sculpting Steel"),
                &[],
                Pick {
                    choice: Some(x),
                    ..Default::default()
                },
            )
        }
        _ => add(&mut g, "Bonesplitter", A),
    };
    g.add_counters(t, CounterType::Charge, 2).unwrap();
    change(&mut g, t, Modification::SetColors(ColorSet::BLUE));
    fire(&mut g, s, 0, "2", Some(t));
    assert_eq!(g.counter_count(a, CounterType::Charge), 0);
    assert_ne!(g.current_colors(a), Some(ColorSet::BLUE));
    if c.id == 29451 {
        let q = pending(&mut g);
        assert!(!q.entries.iter().any(|e| e.source == a));
    } else {
        assert_eq!(g.current_power(s), Some(base + 2));
        assert_eq!(g.current_name(a).unwrap(), "Bonesplitter");
    }
    ironsmith::turn::execute_cleanup_step(&mut g);
    assert_eq!(g.current_power(s), Some(base + 1));
}
fn haazda(c: &Case) {
    let mut g = game();
    match c.id {
        29465 => {
            let s = play(&mut g, &c.def, &[], Pick::default());
            phase(&mut g, s, 1);
            pop(&mut g);
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&x| g.current_has_subtype(x, Subtype::Food))
                    .count(),
                1
            );
        }
        29480 => {
            for replace in [false, true] {
                let mut g = game();
                if replace {
                    add(&mut g, "Leyline of the Void", A);
                }
                let x = g.create_object_from_definition(&d(BEAR), B, LIB);
                let key = g.object(x).unwrap().stable_id;
                for _ in 0..3 {
                    g.create_object_from_definition(&d("Forest"), B, LIB);
                }
                etb(&mut g, c);
                resolve(
                    &mut g,
                    Pick {
                        one: true,
                        ..Default::default()
                    },
                );
                let y = g.find_object_by_stable_id(key).unwrap();
                assert!(
                    g.battlefield.contains(&y),
                    "replacement={replace}, chosen card landed in {:?}, exile={}",
                    g.object(y).unwrap().zone,
                    g.exile.len()
                );
                assert_eq!(g.current_controller(y), Some(A));
                assert_eq!(g.exile.len(), if replace { 3 } else { 0 });
            }
        }
        29515 => {
            let s = permanent(&mut g, c);
            for skipped in [true, false] {
                let mut h = g.clone();
                if skipped {
                    add(&mut h, "Stranglehold", B);
                }
                effect(&mut h, s, A, Effect::extra_turn());
                advance(&mut h);
                assert_eq!(h.player_has_begun_extra_turn_this_game(A), !skipped);
                assert_eq!(h.turn.active_player, if skipped { B } else { A });
            }
        }
        29519 => {
            let s = permanent(&mut g, c);
            let mut d = d(BEAR);
            d.card.mana_cost = None;
            let y = g.create_token_object_from_definition(&d, B, BF);
            fund(&mut g, "3");
            let a = action(&g, s, 2).unwrap();
            act(
                &mut g,
                A,
                a,
                &mut Pick {
                    target: Some(Target::Object(y)),
                    number: Some(0),
                    ..Default::default()
                },
            )
            .unwrap();
            pop(&mut g);
            assert!(!g.battlefield.contains(&y));
            assert!(!g.battlefield.contains(&s));
        }
        29532 => {
            let s = permanent(&mut g, c);
            let a = bear(&mut g);
            let b = bear(&mut g);
            attackers(&mut g, s, &[s, a, b]);
            out(&mut g, a);
            out(&mut g, b);
            pop(&mut g);
            assert!(
                g.battlefield
                    .iter()
                    .any(|&x| x != s && g.current_has_subtype(x, Subtype::Soldier))
            );
        }
        29533 => {
            let s = permanent(&mut g, c);
            let a = add(&mut g, BEAR, B);
            g.remove_summoning_sickness(s);
            let q = attack(&mut g, &[s]);
            stack(&mut g, q, s, 1, Some(Target::Object(a)));
            assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(a)]);
            fund(&mut g, "w");
            let mut h = g.clone();
            resolve(
                &mut h,
                Pick {
                    decline: true,
                    ..Default::default()
                },
            );
            assert!(!h.is_tapped(a));
            pop(&mut g);
            assert!(g.is_tapped(a));
        }
        29570 => {
            let s = permanent(&mut g, c);
            let y = bear(&mut g);
            g.add_counters(y, P, 1).unwrap();
            fire(&mut g, s, 0, "4b", Some(y));
            sba(&mut g);
            pt(&mut g, y, 2, 2);
            assert_eq!(g.counter_count(y, P), 1);
            ironsmith::turn::execute_cleanup_step(&mut g);
            pt(&mut g, y, 3, 3);
        }
        29577 | 29581 => {
            let s = permanent(&mut g, c);
            let y = add(&mut g, "Merfolk of the Pearl Trident", A);
            give(&mut g, BEAR, LIB);
            give(&mut g, "Island", LIB);
            let q = part(&mut g, Step::BeginCombat);
            stack(&mut g, q, s, 1, None);
            assert_eq!(g.stack.len(), 1);
            for first in [y, s] {
                let mut h = g.clone();
                resolve(
                    &mut h,
                    Pick {
                        choice: Some(first),
                        ..Default::default()
                    },
                );
                assert_eq!(h.player(A).unwrap().hand.len(), 1);
                assert_eq!(h.counter_count(first, P), 0);
                assert_eq!(h.counter_count(if first == s { y } else { s }, P), 1);
            }
        }
        29585 | 29586 => {
            let s = permanent(&mut g, c);
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
            let y = give(
                &mut g,
                if c.id == 29585 {
                    "Utopia Sprawl"
                } else {
                    "Rancor"
                },
                GY,
            );
            activate(&mut g, s, 0, "uu", Some(y));
            if c.id == 29585 {
                pop(&mut g);
                assert!(g.player(A).unwrap().graveyard.contains(&y));
            } else {
                let z = give(&mut g, "Holy Strength", GY);
                activate(&mut g, s, 0, "uu", Some(z));
                pop(&mut g);
                pop(&mut g);
                assert_eq!(g.battlefield.len(), 3);
                assert!(g.player(A).unwrap().graveyard.is_empty());
            }
        }
        _ => unreachable!(),
    }
}
fn hall(c: &Case) {
    let mut g = game();
    let s = permanent(&mut g, c);
    match c.id {
        29608 | 29612 => {
            out(&mut g, s);
            let defs = if c.id == 29608 {
                subject(
                    &json!({"route":"bonecrusher-giant-stomp","faces":["Bonecrusher Giant","Stomp"]}),
                )
            } else {
                vec![d("Forest")]
            };
            for f in &defs {
                g.register_linked_face_definition(f);
            }
            let pako = add(&mut g, "Pako, Arcane Retriever", A);
            let top = g.create_object_from_definition(&defs[0], A, LIB);
            let key = g.object(top).unwrap().stable_id;
            give(&mut g, "Forest", Zone::Hand);
            g.create_object_from_definition(&d(BEAR), B, LIB);
            attackers(&mut g, pako, &[pako]);
            pop(&mut g);
            let x = g.find_object_by_stable_id(key).unwrap();
            assert!(g.exile.contains(&x));
            assert_eq!(g.counter_count(x, CounterType::Named("fetch".into())), 1);
            g.combat = None;
            g.turn.phase = Phase::NextMain;
            g.turn.step = None;
            fund(&mut g, "2r");
            assert!(!can(&g, x));
            let s = permanent(&mut g, c);
            g.refresh_continuous_state().unwrap();
            assert!(can(&g, x));
            if c.id == 29608 {
                cast_action(&mut g, A, x, &mut Pick::target(Target::Player(B)));
                pop(&mut g);
                assert_eq!(g.player(B).unwrap().life, 18);
            } else {
                out(&mut g, s);
                assert!(!can(&g, x));
            }
        }
        29625 => {
            let a = bear(&mut g);
            begin(&mut g, a);
            for before in [false, true] {
                let mut h = g.clone();
                if before {
                    h.add_counters(a, P, 1).unwrap();
                }
                let q = hit(&mut h, false);
                if !before {
                    h.add_counters(a, P, 1).unwrap();
                }
                stack(&mut h, q, s, usize::from(before), None);
            }
        }
        29640 | 29641 | 29643 => {
            let y = add(
                &mut g,
                match c.id {
                    29640 => "Ancient Ziggurat",
                    29641 => "Maze of Ith",
                    _ => "Wastes",
                },
                A,
            );
            let q = part(&mut g, Step::Upkeep);
            stack(&mut g, q, s, 1, None);
            pop(&mut g);
            if c.id == 29641 {
                assert!(mana(&g, y).is_empty());
            } else {
                let a = mana(&g, y).pop().unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                if c.id == 29643 {
                    assert_eq!(g.player(A).unwrap().mana_pool.colorless, 1);
                } else {
                    g.turn.phase = Phase::FirstMain;
                    g.turn.step = None;
                    let mut d = d(BEAR);
                    d.card.mana_cost = Some(ironsmith::ManaCost::from_generic(1));
                    let t = g.create_object_from_definition(&d, A, Zone::Hand);
                    let mut d = d_instant();
                    d.card.mana_cost = Some(ironsmith::ManaCost::from_generic(1));
                    let z = g.create_object_from_definition(&d, A, Zone::Hand);
                    assert!(can(&g, t) && !can(&g, z));
                }
            }
        }
        29649 | 29650 => {
            for _ in 0..if c.id == 29649 { 0 } else { 2 } {
                fire(&mut g, s, 1, "5u", None);
            }
            let t = g.create_object_from_definition(&d("Boomerang"), B, Zone::Hand);
            g.player_mut(B)
                .unwrap()
                .mana_pool
                .add(ironsmith::ManaSymbol::Blue, 2);
            cast_action(&mut g, B, t, &mut Pick::target(Target::Object(s)));
            assert_eq!(g.stack.len(), if c.id == 29649 { 1 } else { 3 });
            if c.id == 29649 {
                fire(&mut g, s, 1, "5u", None);
                assert_eq!(g.stack.len(), 1);
            }
        }
        29656 => {
            g.untap(s);
            let a = mana(&g, s).pop().unwrap();
            act(&mut g, A, a, &mut First).unwrap();
            let mut d = d(BEAR);
            d.card.mana_cost = Some(ironsmith::ManaCost::from_generic(1));
            let t = g.create_object_from_definition(&d, A, Zone::Hand);
            cast_action(&mut g, A, t, &mut Pick::default());
            pop(&mut g);
            let y = *g.battlefield.iter().find(|&&x| x != s).unwrap();
            advance(&mut g);
            assert!(g.object_has_ability(y, &StaticAbility::haste()));
        }
        29676 => {
            let x = g.move_object_by_effect(s, GY).unwrap();
            let mut q = pending(&mut g);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            for left in [true, false] {
                let mut h = g.clone();
                if left {
                    out(&mut h, x);
                }
                give(&mut h, BEAR, GY);
                pop(&mut h);
                assert_eq!(h.battlefield.len(), if left { 1 } else { 2 });
            }
        }
        _ => unreachable!(),
    }
}
fn d_instant() -> CardDefinition {
    d("Opt")
}
fn haven(c: &Case) {
    let mut g = game();
    match c.id {
        29658 => {
            let s = permanent(&mut g, c);
            g.add_counters(s, P, 2).unwrap();
            let x = give(&mut g, "Kavu Titan", Zone::Hand);
            fund(&mut g, "1g2g");
            cast_action(
                &mut g,
                A,
                x,
                &mut Pick {
                    keyword: Some("kicker"),
                    ..Default::default()
                },
            );
            assert_eq!(g.stack.len(), 2);
            let mut h = g.clone();
            out(&mut h, s);
            pop(&mut h);
            assert_eq!(h.player(B).unwrap().life, 18);
            pop(&mut g);
            assert_eq!(g.counter_count(s, P), 3);
            assert_eq!(g.player(B).unwrap().life, 17);
        }
        29661 => {
            let mut ids = vec![];
            for p in [A, B] {
                let mut group = vec![];
                for n in [BEAR, "Ornithopter"] {
                    let y = g.create_object_from_definition(&d(n), p, BF);
                    g.set_current_controller(y, if p == A { B } else { A })
                        .unwrap();
                    group.push(g.object(y).unwrap().stable_id);
                }
                ids.push(group);
            }
            let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(x, A));
            let mut dm = Pick::default();
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            for (p, group) in [A, B].into_iter().zip(ids) {
                assert!(dm.orderers.contains(&p));
                assert_eq!(g.player(p).unwrap().library.len(), 2);
                for y in group {
                    assert!(
                        g.player(p)
                            .unwrap()
                            .library
                            .contains(&g.find_object_by_stable_id(y).unwrap())
                    );
                }
            }
        }
        29669 => {
            give(&mut g, BEAR, LIB);
            play(&mut g, &c.def, &[], Pick::default());
            let a = give(&mut g, "Ornithopter", Zone::Hand);
            cast_action(&mut g, A, a, &mut Pick::default());
            pop(&mut g);
            assert_eq!(g.battlefield.len(), 1);
            let y = give(&mut g, BEAR, GY);
            let source = g.battlefield[0];
            effect(
                &mut g,
                source,
                A,
                Effect::new(ironsmith::effects::MoveToZoneEffect::new(
                    ChooseSpec::SpecificObject(y),
                    BF,
                    false,
                )),
            );
            assert_eq!(g.battlefield.len(), 1);
            assert_eq!(g.exile.len(), 1);
        }
        29692 => {
            let y = give(&mut g, "Pact of Negation", GY);
            let s = etb(&mut g, c);
            assert!(g.stack.last().unwrap().targets.is_empty());
            resolve(
                &mut g,
                Pick {
                    number: Some(0),
                    ..Default::default()
                },
            );
            let q = pending(&mut g);
            stack(&mut g, q, s, 1, Some(Target::Object(y)));
            assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(y)]);
        }
        29726 => {
            let s = g.create_object_from_definition(&c.faces[1], A, BF);
            let a = bear(&mut g);
            assert!(g.attach_object_to_target(s, AttachmentTarget::Object(a)));
            let y = g.move_object_by_effect(a, GY).unwrap();
            let q = pending(&mut g);
            stack(&mut g, q, s, 1, None);
            let mut h = g.clone();
            out(&mut h, y);
            pop(&mut h);
            assert!(h.player(A).unwrap().hand.is_empty());
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        29737 | 29739 => {
            let name = if c.id == 29737 {
                "Mind Spring"
            } else {
                "Divination"
            };
            for n in [name, "Forest", "Island"] {
                g.create_object_from_definition(&d(n), B, LIB);
            }
            for _ in 0..5 {
                give(&mut g, BEAR, LIB);
            }
            let s = play(&mut g, &c.def, &[], Pick::default());
            let q = pending(&mut g);
            stack(&mut g, q, s, 1, Some(Target::Player(B)));
            resolve(
                &mut g,
                Pick {
                    one: true,
                    ..Default::default()
                },
            );
            let y = g.exile[0];
            fund(&mut g, if c.id == 29737 { "4" } else { "1uu" });
            let actions: Vec<_> = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .filter(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==y))
                .collect();
            assert_eq!(actions.len(), 1);
            act(
                &mut g,
                A,
                actions[0].clone(),
                &mut Pick {
                    number: Some(2),
                    ..Default::default()
                },
            )
            .unwrap();
            if c.id == 29737 {
                assert_eq!(g.stack[0].x_value.unwrap_or(0), 0);
            }
            pop(&mut g);
            assert_eq!(
                g.player(A).unwrap().hand.len(),
                if c.id == 29737 { 0 } else { 2 }
            );
        }
        29753 => {
            permanent(&mut g, c);
            let b = add(&mut g, "Hill Giant", B);
            add(&mut g, BEAR, B);
            let t = give(&mut g, "Walking Ballista", Zone::Hand);
            fund(&mut g, "4");
            cast_action(
                &mut g,
                A,
                t,
                &mut Pick {
                    target: Some(Target::Object(b)),
                    number: Some(2),
                    ..Default::default()
                },
            );
            assert_eq!(g.stack.len(), 2);
            pop(&mut g);
            assert!(!g.battlefield.contains(&b));
            assert_eq!(g.player(B).unwrap().hand.len(), 1);
        }
        29754 | 29755 => {
            let s = permanent(&mut g, c);
            let a = bear(&mut g);
            let b = add(&mut g, BEAR, B);
            add(&mut g, "Island", B);
            if c.id == 29755 {
                change(
                    &mut g,
                    a,
                    Modification::AddAbility(StaticAbility::landwalk(Subtype::Island)),
                );
            }
            begin(&mut g, a);
            assert_eq!(legal(&g, b, a), c.id == 29754);
            fire(&mut g, s, 1, "", Some(a));
            assert!(legal(&g, b, a));
            pt(&mut g, a, 2, 2);
        }
        29767 => {
            g.create_object_from_definition(&d(BEAR), B, Zone::Hand);
            let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.set_current_controller(s, B).unwrap();
            g.push_to_stack(StackEntry::new(s, B).with_targets(vec![Target::Player(A)]));
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().life, 18);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            assert!(g.player(B).unwrap().hand.is_empty());
            assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
        }
        29768 => {
            let s = permanent(&mut g, c);
            let mut d = d(BEAR);
            d.card.subtypes = vec![Subtype::Zombie, Subtype::Mutant];
            let t = g.create_object_from_definition(&d, A, BF);
            let b = bear(&mut g);
            g.add_counters(s, CounterType::Charge, 2).unwrap();
            pt(&mut g, t, 4, 4);
            pt(&mut g, b, 2, 2);
        }
        29774 => {
            let s = permanent(&mut g, c);
            g.remove_summoning_sickness(s);
            let ys = [0, 1, 2].map(|_| add(&mut g, "Savannah Lions", A));
            activate(&mut g, s, 0, "", Some(ys[0]));
            assert!(ys.iter().all(|&i| g.is_tapped(i)));
            pop(&mut g);
            assert!(!g.battlefield.contains(&ys[0]));
        }
        29776 => {
            let s = permanent(&mut g, c);
            let a = bear(&mut g);
            let mut d = d(BEAR);
            d.card.name = "Vecna".into();
            let b = g.create_object_from_definition(&d, A, BF);
            give(&mut g, BEAR, Zone::Hand);
            assert!(g.attach_object_to_target(s, AttachmentTarget::Object(a)));
            let q = part(&mut g, Step::BeginCombat);
            stack(&mut g, q, s, 1, None);
            assert!(g.stack[0].targets.is_empty());
            for t in [a, b] {
                let mut h = g.clone();
                resolve(
                    &mut h,
                    Pick {
                        choice: Some(t),
                        ..Default::default()
                    },
                );
                assert_eq!(h.current_power(t), Some(3));
                assert_eq!(h.current_power(if t == a { b } else { a }), Some(2));
            }
        }
        _ => unreachable!(),
    }
}
fn hans(c: &Case) {
    let mut g = game();
    let s = permanent(&mut g, c);
    let w = CardDefinitionBuilder::new(CardId::new(), "Walker")
        .card_types(vec![CardType::Planeswalker])
        .loyalty(4)
        .build();
    let y = g.create_object_from_definition(&w, B, BF);
    give(&mut g, BEAR, LIB);
    g.remove_summoning_sickness(s);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut co = CombatState::default();
    let mut q = TriggerQueue::new();
    ironsmith::apply_attacker_declarations(
        &mut g,
        &mut co,
        &mut q,
        &[AttackerDeclaration {
            creature: s,
            target: if c.id == 29807 {
                AttackTarget::Planeswalker(y)
            } else {
                AttackTarget::Player(B)
            },
        }],
    )
    .unwrap();
    g.combat = Some(co);
    stack(&mut g, q, s, 1, None);
    pop(&mut g);
    let a = g
        .combat
        .as_ref()
        .unwrap()
        .attackers
        .iter()
        .find(|i| i.creature != s)
        .unwrap();
    assert!(
        matches!(a.target, AttackTarget::Player(B)) || a.target == AttackTarget::Planeswalker(y)
    );
    let t = a.creature;
    let q = pending(&mut g);
    stack(&mut g, q, s, 1, None);
    let mut h = g.clone();
    out(&mut h, t);
    pop(&mut h);
    assert_eq!(h.damage_on(s), 0);
    pop(&mut g);
    assert_eq!(g.damage_on(s), 2);
}
fn hanweir(c: &Case) {
    let mut g = game();
    let mut s = permanent(&mut g, c);
    if c.id <= 29811 {
        for f in [
            &c.def,
            &d("Hanweir Garrison"),
            &d("Hanweir, the Writhing Township"),
        ] {
            g.register_linked_face_definition(f);
        }
        add(&mut g, "Hanweir Garrison", A);
        fire(&mut g, s, 2, "3rr", None);
        s = *g
            .battlefield
            .iter()
            .find(|&&x| g.object(x).unwrap().name == "Hanweir, the Writhing Township")
            .unwrap();
    }
    let w = CardDefinitionBuilder::new(CardId::new(), "Walker")
        .card_types(vec![CardType::Planeswalker])
        .loyalty(4)
        .build();
    let pw = g.create_object_from_definition(&w, B, BF);
    let observer = add(&mut g, "Hellrider", A);
    let y = add(&mut g, "Accorder Paladin", A);
    for t in [y, s] {
        g.remove_summoning_sickness(t);
    }
    let q = attack(&mut g, &[s, y]);
    assert_eq!(q.entries.iter().filter(|e| e.source == observer).count(), 2);
    for before in [true, false] {
        let mut h = g.clone();
        for x in if before { [y, s] } else { [s, y] } {
            stack(&mut h, q.clone(), x, 1, None);
        }
        let mut dm = Pick {
            dest: Some(0),
            ..Default::default()
        };
        for _ in 0..2 {
            resolve_stack_entry_with(&mut h, &mut dm)
                .unwrap()
                .expect_complete();
        }
        let attacks = &h.combat.as_ref().unwrap().attackers;
        assert_eq!(attacks.len(), 4);
        for t in attacks
            .iter()
            .filter(|t| t.creature != y && t.creature != s)
        {
            assert!(h.is_tapped(t.creature));
            let n = if c.id == 29814 { 1 } else { 3 };
            assert_eq!(h.current_power(t.creature), Some(n + i32::from(before)));
        }
        if matches!(c.id, 29811 | 29824) {
            assert!(
                attacks
                    .iter()
                    .any(|a| a.target == AttackTarget::Planeswalker(pw))
            );
            assert!(attacks.iter().any(|a| a.creature != s
                && a.creature != y
                && a.target == AttackTarget::Player(B)));
        }
        assert!(!pending(&mut h).entries.iter().any(|e| e.source == observer));
    }
}
fn hapatra(c: &Case) {
    let mut g = game();
    if c.id == 29827 {
        let s = permanent(&mut g, c);
        effect(
            &mut g,
            s,
            A,
            Effect::put_counters(
                CounterType::MinusOneMinusOne,
                2,
                ChooseSpec::SpecificObject(s),
            ),
        );
        sba(&mut g);
        assert!(!g.battlefield.contains(&s));
        let q = pending(&mut g);
        stack(&mut g, q, s, 1, None);
        pop(&mut g);
        assert!(
            g.battlefield
                .iter()
                .any(|&t| g.current_has_subtype(t, Subtype::Snake))
        );
    } else if c.id == 29828 {
        let s = permanent(&mut g, c);
        let t = permanent(&mut g, c);
        let a = add(&mut g, BEAR, B);
        let b = add(&mut g, BEAR, B);
        for (x, y) in [(s, a), (t, b)] {
            effect(
                &mut g,
                x,
                A,
                Effect::put_counters(CounterType::Aim, 1, ChooseSpec::SpecificObject(y)),
            );
        }
        phase(&mut g, s, 1);
        pop(&mut g);
        assert_ne!(g.battlefield.contains(&a), g.battlefield.contains(&b));
    } else {
        let ys = [0, 1, 2, 3].map(|_| add(&mut g, BEAR, B));
        change(
            &mut g,
            ys[0],
            Modification::AddAbility(StaticAbility::hexproof()),
        );
        etb(&mut g, c);
        assert!(g.stack[0].targets.is_empty());
        resolve(
            &mut g,
            Pick {
                all: true,
                ..Default::default()
            },
        );
        for t in ys {
            assert_eq!(g.counter_count(t, CounterType::Aim), 1);
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "gwenom" => gwenom(c),
        "gwyndala" => gwyndala(c),
        "haazda" => haazda(c),
        "hall" => hall(c),
        "hans" => hans(c),
        "hanweir" => hanweir(c),
        "hapatra" => hapatra(c),
        "haven" => haven(c),
        _ => unreachable!(),
    }
}
