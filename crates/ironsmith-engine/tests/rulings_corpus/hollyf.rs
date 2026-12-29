//! Named rulings from Hellkite Charger through Hivestone.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, CombatState, DecisionMaker, LegalAction,
    StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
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
        self.decisions.push(c.player);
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
        self.decisions.push(c.player);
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
fn upkeep(g: &mut GameState, s: ObjectId, t: Option<Target>) {
    g.mark_upkeep_began(A);
    let q = part(g, Step::Upkeep);
    stack(g, q, s, 1, t)
}
fn bf(g: &mut GameState, n: &str) -> ObjectId {
    add(g, n, A)
}
fn ability(g: &mut GameState, s: ObjectId, n: usize, cost: &str, mut dm: Pick) {
    fund(g, cost);
    g.turn.priority_player = Some(A);
    let a = action(g, s, n).unwrap();
    act(g, A, a, &mut dm).unwrap()
}
fn trigger(g: &mut GameState, s: ObjectId, n: usize) {
    let q = pending(g);
    stack(g, q, s, n, None);
}
fn alts(g: &GameState, t: ObjectId) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g,A).unwrap().into_iter().filter(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method,..} if *spell_id==t&&!matches!(casting_method,ironsmith::CastingMethod::Normal))).collect()
}
fn mode(g: &mut GameState, d: &CardDefinition, m: usize, ts: Vec<Target>) {
    let x = g.create_object_from_definition(d, A, Zone::Stack);
    let mut e = StackEntry::new(x, A).with_targets(ts);
    e.chosen_modes = Some(vec![m]);
    g.push_to_stack(e);
}
fn helm(c: &Case) {
    let mut g = game();
    match c.id {
        30513 | 30515 => {
            let x = permanent(&mut g, c);
            let y = permanent(&mut g, c);
            let mut q = attack(&mut g, &[x, y]);
            assert_eq!(q.entries.len(), 2);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            assert!(g.is_tapped(x) && g.is_tapped(y));
            for i in 0..2 {
                fund(&mut g, "5rr");
                let mut h = g.clone();
                resolve(
                    &mut h,
                    Pick {
                        decline: true,
                        ..Default::default()
                    },
                );
                assert_eq!(h.turn_store.additional_phases.len(), i);
                pop(&mut g);
                assert!(!g.is_tapped(x) && !g.is_tapped(y));
                assert_eq!(g.turn_store.additional_phases.len(), i + 1);
            }
            g.combat = None;
            attack(&mut g, &[x]);
            assert!(g.is_tapped(x));
            g.combat = None;
            assert!(!ironsmith::can_attack(g.object(x).unwrap(), &g));
        }
        30519 => {
            let y = bear(&mut g);
            let s = play(
                &mut g,
                &c.def,
                &[],
                Pick {
                    choice: Some(y),
                    number: Some(1),
                    ..Default::default()
                },
            );
            assert!(g.object_has_ability(s, &StaticAbility::flying()));
            let t = bear(&mut g);
            play(&mut g, &d("Mirrorweave"), &[s], Pick::default());
            assert_eq!(g.current_name(t), g.current_name(s));
            assert!(!g.object_has_ability(t, &StaticAbility::flying()));
            assert!(!g.object_has_ability(t, &StaticAbility::trample()));
        }
        30545 => {
            let s = permanent(&mut g, c);
            bf(&mut g, "Sword of Kaldra");
            bf(&mut g, "Shield of Kaldra");
            fire(&mut g, s, 0, "1", None);
            let t = *g
                .battlefield
                .iter()
                .find(|&&x| g.current_name(x).unwrap() == "Kaldra")
                .unwrap();
            assert!(
                g.current_has_supertype(t, ironsmith::Supertype::Legendary)
                    && g.current_has_subtype(t, Subtype::Avatar)
            );
        }
        30547 | 30548 => {
            let s = permanent(&mut g, c);
            if c.id == 30547 {
                bf(&mut g, "Leyline of the Void");
            }
            for n in ["Forest", "Island", BEAR] {
                g.create_object_from_definition(&d(n), B, LIB);
            }
            ability(
                &mut g,
                s,
                0,
                "2",
                Pick {
                    number: Some(2),
                    target: Some(Target::Player(B)),
                    ..Default::default()
                },
            );
            if c.id == 30548 {
                out(&mut g, s);
            }
            pop(&mut g);
            if c.id == 30547 {
                assert_eq!(g.exile.len(), 3);
                assert!(g.player(B).unwrap().library.is_empty() && g.battlefield.contains(&s));
            } else {
                assert_eq!(g.player(B).unwrap().library.len(), 2);
                let y = g.battlefield[0];
                assert_eq!(g.current_name(y).unwrap(), BEAR);
                assert_eq!(g.current_controller(y), Some(A));
            }
        }
        30551 => {
            let s = permanent(&mut g, c);
            let a = bear(&mut g);
            assert!(g.attach_object_to_target(s, AttachmentTarget::Object(a)));
            give(&mut g, BEAR, LIB);
            g.create_object_from_definition(&d(BEAR), B, Zone::Hand);
            change(
                &mut g,
                a,
                Modification::SetColors(
                    ironsmith::ColorSet::BLUE.union(ironsmith::ColorSet::BLACK),
                ),
            );
            effect(
                &mut g,
                a,
                A,
                Effect::deal_damage(1, ChooseSpec::SpecificPlayer(B)),
            );
            trigger(&mut g, a, 2);
            out(&mut g, s);
            pop(&mut g);
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            assert_eq!(g.player(B).unwrap().hand.len(), 0);
        }
        30562 => {
            let s = permanent(&mut g, c);
            let a = bear(&mut g);
            let b = add(&mut g, "Hill Giant", B);
            let t = bear(&mut g);
            out(&mut g, t);
            fire(&mut g, s, 0, "1", Some(a));
            g.untap(s);
            fire(&mut g, s, 1, "7", Some(b));
            assert_eq!(g.exile.len(), 3);
            g.move_object_by_effect(s, GY).unwrap();
            let mut q = pending(&mut g);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            pop(&mut g);
            assert_eq!(g.exile.len(), 1);
            assert_eq!(g.battlefield.len(), 2);
            for &x in &g.battlefield {
                assert_eq!(g.current_controller(x), Some(g.object(x).unwrap().owner));
            }
        }
        30581 => {
            for human in [true, false] {
                let mut h = g.clone();
                let mut d = d("Hill Giant");
                if human {
                    d.card.subtypes = vec![Subtype::Human];
                }
                let y = h.create_object_from_definition(&d, A, BF);
                give(&mut h, BEAR, LIB);
                let s = etb(&mut h, c);
                resolve(
                    &mut h,
                    Pick {
                        choice: Some(y),
                        ..Default::default()
                    },
                );
                assert!(!h.battlefield.contains(&y));
                trigger(&mut h, s, usize::from(!human));
                if !human {
                    pop(&mut h);
                }
                assert_eq!(h.player(A).unwrap().hand.len(), usize::from(!human));
                assert_eq!(h.battlefield.len(), if human { 1 } else { 2 });
            }
        }
        30595 | 30596 => {
            let s = permanent(&mut g, c);
            let t = bf(&mut g, "Ainok Bond-Kin");
            g.remove_summoning_sickness(s);
            activate(&mut g, s, 0, "2w", None);
            let mut q = pending(&mut g);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            assert_eq!(g.stack.len(), 2);
            pop(&mut g);
            assert_eq!(g.battlefield.len(), 3);
            assert_eq!(g.counter_count(s, P), 0);
            pop(&mut g);
            assert_eq!(g.counter_count(s, P), 1);
            assert!(g.object_has_ability(s, &StaticAbility::first_strike()));
            g.add_counters(t, P, 1).unwrap();
            assert!(g.object_has_ability(t, &StaticAbility::first_strike()));
        }
        30608 | 30609 => {
            let s = permanent(&mut g, c);
            g.player_mut(A).unwrap().life = 0;
            sba(&mut g);
            assert!(g.player(A).unwrap().is_in_game());
            effect(&mut g, s, A, Effect::lose_the_game());
            effect(&mut g, s, B, Effect::win_the_game());
            assert!(!g.player(A).unwrap().has_lost);
            if c.id == 30609 {
                assert!(g.concede_game(A).unwrap());
            } else {
                out(&mut g, s);
                sba(&mut g);
            }
            assert!(g.player(A).unwrap().has_lost);
        }
        _ => unreachable!(),
    }
}
fn herald(c: &Case) {
    let mut g = game();
    match c.id {
        30622 => {
            let s = permanent(&mut g, c);
            g.add_counters(s, P, 3).unwrap();
            let t = give(&mut g, "Serra Angel", Zone::Hand);
            fund(&mut g, "3ww");
            cast_action(&mut g, A, t, &mut Pick::default());
            assert_eq!(g.stack.len(), 2);
            let mut h = g.clone();
            out(&mut h, s);
            pop(&mut h);
            assert_eq!(h.player(B).unwrap().life, 17);
            pop(&mut g);
            assert_eq!(g.player(B).unwrap().life, 15);
        }
        30644 | 30738 => {
            let d = if c.id == 30738 {
                d("Herald of Torment")
            } else {
                c.def.clone()
            };
            let t = add(&mut g, BEAR, B);
            let y = g.create_object_from_definition(&d, A, Zone::Hand);
            fund(&mut g, "2bb");
            assert!(alts(&g, y).is_empty());
            if c.id == 30738 {
                permanent(&mut g, c);
            } else {
                let mut h = g.clone();
                let s = permanent(&mut h, c);
                upkeep(&mut h, s, None);
                pop(&mut h);
                assert_eq!(h.player(A).unwrap().life, 19);
                fund(&mut g, "1");
            }
            let a = alts(&g, y).pop().unwrap();
            act(&mut g, A, a, &mut Pick::target(Target::Object(t))).unwrap();
            pop(&mut g);
            let s = *g
                .battlefield
                .iter()
                .find(|&&x| g.current_has_subtype(x, Subtype::Aura))
                .unwrap();
            upkeep(&mut g, s, None);
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().life, 19);
            assert_eq!(g.player(B).unwrap().life, 20);
        }
        30663 => {
            let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
            g.turn.active_player = A;
            let s = permanent(&mut g, c);
            attackers(&mut g, s, &[s]);
            pop(&mut g);
            let t = *g.battlefield.iter().find(|&&x| x != s).unwrap();
            assert!(g.is_tapped(t) && !g.is_tapped(s));
            assert!(g.object_has_ability(t, &StaticAbility::vigilance()));
        }
        30686 => {
            let s = permanent(&mut g, c);
            let y = creature(&mut g, "Large", 4, 3);
            fire(&mut g, s, 1, "", Some(y));
            play(&mut g, &d("Diminish"), &[y], Pick::default());
            pt(&mut g, y, 1, 1);
            assert!(g.object_has_ability(y, &StaticAbility::trample()));
            give(&mut g, BEAR, LIB);
            begin(&mut g, y);
            let q = hit(&mut g, false);
            stack(&mut g, q, y, 1, None);
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        30695 => {
            let t = bf(&mut g, "Elvish Visionary");
            for _ in 0..3 {
                give(&mut g, BEAR, LIB);
            }
            let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.object_mut(x).unwrap().x_value = Some(2);
            let mut e = StackEntry::new(x, A)
                .with_x(2)
                .with_targets(vec![Target::Player(A), Target::Object(t)]);
            let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                &g,
                c.def.spell_effect.as_ref().unwrap(),
                A,
                Some(x),
                None,
            );
            e.target_assignments =
                ironsmith::game_loop::build_target_assignments(&req, &e.targets, 0).unwrap();
            g.push_to_stack(e);
            pop(&mut g);
            let y = *g.battlefield.iter().find(|&&x| x != t).unwrap();
            trigger(&mut g, y, 1);
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 3);
        }
        30697 | 30699 | 30700 => {
            let s = permanent(&mut g, c);
            let count = if c.id == 30699 { 2 } else { 3 };
            for _ in 1..count {
                give(&mut g, "Forest", LIB);
            }
            let n = match c.id {
                30697 => {
                    give(&mut g, "Island", LIB);
                    0
                }
                30699 => {
                    give(&mut g, BEAR, LIB);
                    2
                }
                _ => {
                    let d=subject(&json!({"route":"delver-of-secrets-insectile-aberration","faces":["Delver of Secrets","Insectile Aberration"]})).remove(0);
                    g.create_object_from_definition(&d, A, LIB);
                    1
                }
            };
            ability(&mut g, s, 0, "3r", Pick::target(Target::Player(B)));
            resolve(&mut g, Pick::target(Target::Player(B)));
            assert_eq!(g.player(B).unwrap().life, 20 - n);
            assert_eq!(g.player(A).unwrap().graveyard.len(), count);
        }
        30702 | 30703 => {
            let s = permanent(&mut g, c);
            let t = give(
                &mut g,
                if c.id == 30703 {
                    "Hill Giant"
                } else {
                    "Elder Deep-Fiend"
                },
                Zone::Hand,
            );
            if c.id == 30703 {
                fund(&mut g, "r");
            } else {
                fund(&mut g, "uu");
            }
            g.refresh_continuous_state().unwrap();
            let choices = alts(&g, t);
            assert_eq!(choices.len(), if c.id == 30702 { 2 } else { 1 });
            for a in choices {
                let mut h = g.clone();
                act(
                    &mut h,
                    A,
                    a,
                    &mut Pick {
                        choice: Some(s),
                        ..Default::default()
                    },
                )
                .unwrap();
                assert!(!h.battlefield.contains(&s));
                // Elder Deep-Fiend also puts a cast trigger above the spell.
                assert_eq!(h.stack.len(), if c.id == 30702 { 2 } else { 1 });
                assert!(!h.stack[0].is_ability);
                if c.id == 30702 {
                    assert!(h.stack[1].is_ability);
                    assert_eq!(h.stack[1].object_id, h.stack[0].object_id);
                }
            }
        }
        30729 | 30730 | 30732 => {
            let s = permanent(&mut g, c);
            if c.id == 30732 {
                g.add_counters(s, CounterType::Charge, 10).unwrap();
                for t in [
                    Subtype::Angel,
                    Subtype::God,
                    Subtype::Human,
                    Subtype::Warrior,
                ] {
                    assert!(g.current_has_subtype(s, t));
                }
                assert!(
                    g.object_has_ability(s, &StaticAbility::indestructible())
                        && g.object_has_ability(s, &StaticAbility::flying())
                );
            } else {
                let y = if c.id == 30729 {
                    give(&mut g, BEAR, Zone::Hand)
                } else {
                    g.create_token_object_from_definition(&d(BEAR), B, BF)
                };
                effect(
                    &mut g,
                    s,
                    if c.id == 30729 { B } else { A },
                    Effect::exile(ChooseSpec::SpecificObject(y)),
                );
                trigger(&mut g, s, 1);
                pop(&mut g);
                assert_eq!(g.counter_count(s, P), 1);
            }
        }
        30744 => {
            let s = permanent(&mut g, c);
            let t = give(&mut g, "Giant Growth", Zone::Hand);
            fund(&mut g, "g");
            cast_action(&mut g, A, t, &mut Pick::target(Target::Object(s)));
            assert_eq!(g.stack.len(), 2);
            fund(&mut g, "3");
            resolve(
                &mut g,
                Pick {
                    number: Some(3),
                    ..Default::default()
                },
            );
            assert_eq!(g.counter_count(s, P), 3);
            assert_eq!(g.stack.len(), 1);
        }
        30786 => {
            give(&mut g, "Forest", LIB);
            give(&mut g, "Island", LIB);
            mode(&mut g, &c.def, 0, vec![]);
            pop(&mut g);
            assert_eq!(g.exile.len(), 2);
            assert_eq!(g.exile.iter().filter(|&&x| can(&g, x)).count(), 1);
            advance(&mut g);
            advance(&mut g);
            advance(&mut g);
            assert_eq!(g.exile.len(), 2);
            assert!(g.exile.iter().all(|&x| !can(&g, x)));
        }
        30787 => {
            let a = bear(&mut g);
            let b = bear(&mut g);
            for both in [true, false] {
                let mut h = g.clone();
                let mut ts = vec![Target::Object(a)];
                if both {
                    ts.push(Target::Object(b));
                }
                mode(&mut h, &c.def, 1, ts);
                pop(&mut h);
                pt(&mut h, a, 3, 2);
                pt(&mut h, b, if both { 3 } else { 2 }, 2);
                assert_eq!(
                    h.object_has_ability(b, &StaticAbility::first_strike()),
                    both
                );
            }
        }
        _ => unreachable!(),
    }
}
fn hidden(c: &Case) {
    let mut g = game();
    match c.id {
        30799 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Siege")
                .card_types(vec![CardType::Battle])
                .subtypes(vec![Subtype::Siege])
                .defense(5)
                .build();
            let x = g.create_object_from_definition(&d, A, BF);
            assert!(g.set_battle_protector(x, B));
            play(&mut g, &c.def, &[], Pick::default());
            assert!(g.object_has_ability(x, &StaticAbility::indestructible()));
            let a = add(&mut g, BEAR, B);
            effect(
                &mut g,
                a,
                B,
                Effect::deal_damage(3, ChooseSpec::SpecificObject(x)),
            );
            assert_eq!(g.counter_count(x, CounterType::Defense), 2);
            effect(
                &mut g,
                a,
                B,
                Effect::deal_damage(2, ChooseSpec::SpecificObject(x)),
            );
            assert_eq!(g.counter_count(x, CounterType::Defense), 0);
            let mut q = pending(&mut g);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            pop(&mut g);
            assert!(!g.battlefield.contains(&x));
        }
        30801 | 30802 => {
            let s = permanent(&mut g, c);
            bf(&mut g, "Savannah Lions");
            let x = bf(&mut g, "Raging Goblin");
            begin(&mut g, x);
            activate(&mut g, s, 0, "", None);
            for pay in [true, false] {
                let mut h = g.clone();
                fund(&mut h, "2r");
                resolve(
                    &mut h,
                    Pick {
                        decline: !pay,
                        ..Default::default()
                    },
                );
                assert_eq!(
                    h.player(A).unwrap().mana_pool.total(),
                    if pay { 0 } else { 3 }
                );
                if pay {
                    let mut t = h.clone();
                    play(&mut t, &d("Fog"), &[], Pick::default());
                    hit(&mut t, false);
                    assert_eq!(t.player(B).unwrap().life, 20);
                }
                hit(&mut h, false);
                assert_eq!(h.player(B).unwrap().life, if pay { 19 } else { 20 });
            }
        }
        30808 => {
            let s = permanent(&mut g, c);
            let y = give(&mut g, "Forest", Zone::Hand);
            act(&mut g, A, LegalAction::PlayLand { land_id: y }, &mut First).unwrap();
            assert!(g.stack.is_empty() && g.battlefield.contains(&s));
            let t = give(&mut g, "Ornithopter", Zone::Hand);
            cast_action(&mut g, A, t, &mut Pick::default());
            assert_eq!(g.stack.len(), 2);
            pop(&mut g);
            assert!(g.stack.is_empty() && !g.battlefield.contains(&s));
        }
        30809 => {
            bf(&mut g, "Forest");
            bf(&mut g, "Island");
            give(&mut g, "Ichor Wellspring", LIB);
            give(&mut g, "Plains", LIB);
            play(
                &mut g,
                &c.def,
                &[],
                Pick {
                    all: true,
                    number: Some(2),
                    ..Default::default()
                },
            );
            assert_eq!(g.battlefield.len(), 2);
            assert!(
                g.battlefield
                    .iter()
                    .any(|&x| g.current_has_subtype(x, Subtype::Plains))
            );
            let q = pending(&mut g);
            assert_eq!(q.entries.len(), 1);
            assert_eq!(
                g.current_name(q.entries[0].source).unwrap(),
                "Ichor Wellspring"
            );
            assert!(g.player(A).unwrap().hand.is_empty());
        }
        30878 | 30887 | 30919 | 30928 | 30963 => {
            let s = permanent(&mut g, c);
            g.untap(s);
            bf(&mut g, "Sphere of Resistance");
            let a = give(&mut g, "Hill Giant", LIB);
            let key = g.object(a).unwrap().stable_id;
            give(&mut g, "Mulldrifter", LIB);
            let pip = match c.id {
                30878 => "4u",
                30887 => "4w",
                30919 => "4b",
                30928 => "4g",
                _ => "4r",
            };
            activate(&mut g, s, 1, pip, None);
            resolve(
                &mut g,
                Pick {
                    decline: true,
                    keyword: Some("hand"),
                    ..Default::default()
                },
            );
            assert!(
                g.player(A)
                    .unwrap()
                    .hand
                    .contains(&g.find_object_by_stable_id(key).unwrap())
            );
            assert_eq!(g.player(A).unwrap().library.len(), 1);
        }
        30939 | 30940 => {
            let s = permanent(&mut g, c);
            let a = bear(&mut g);
            let w = CardDefinitionBuilder::new(CardId::new(), "Walker")
                .card_types(vec![CardType::Planeswalker])
                .loyalty(5)
                .build();
            let y = g.create_object_from_definition(&w, A, BF);
            give(&mut g, BEAR, Zone::Hand);
            let mut h = g.clone();
            h.push_to_stack(StackEntry::ability(
                a,
                B,
                vec![Effect::deal_damage(2, ChooseSpec::SpecificPlayer(A))],
            ));
            assert!(action(&h, s, 0).is_none());
            for t in [Target::Player(A), Target::Object(a), Target::Object(y)] {
                let mut h = g.clone();
                let z = h.create_object_from_definition(&d("Lightning Bolt"), B, Zone::Stack);
                h.push_to_stack(StackEntry::new(z, B).with_targets(vec![t]));
                fire(&mut h, s, 0, "", Some(z));
                pop(&mut h);
                assert_eq!(h.player(A).unwrap().life, 20);
                assert_eq!(h.damage_on(a), 0);
                assert_eq!(h.counter_count(y, CounterType::Loyalty), 5);
            }
        }
        30942 | 30943 => {
            for flying in [true, false] {
                let mut h = g.clone();
                let s = h.create_object_from_definition(&c.def, B, BF);
                bf(&mut h, "Levitation");
                let t = give(
                    &mut h,
                    if flying { "Suntail Hawk" } else { BEAR },
                    Zone::Hand,
                );
                fund(&mut h, if flying { "w" } else { "1g" });
                cast_action(&mut h, A, t, &mut Pick::default());
                assert_eq!(h.stack.len(), if flying { 2 } else { 1 });
                if flying {
                    pop(&mut h);
                    assert!(h.object_has_ability(s, &StaticAbility::reach()));
                }
                pop(&mut h);
                assert_eq!(h.current_has_card_type(s, CardType::Creature), flying);
                let a = *h
                    .battlefield
                    .iter()
                    .find(|&&x| x != s && h.current_has_card_type(x, CardType::Creature))
                    .unwrap();
                begin(&mut h, a);
                assert_eq!(legal(&h, s, a), flying);
            }
        }
        31012 | 31018 => {
            let s = g.create_object_from_definition(&c.faces[1], A, BF);
            let y = add(
                &mut g,
                if c.id == 31012 {
                    "Serra Angel"
                } else {
                    "Savannah Lions"
                },
                B,
            );
            if c.id == 31018 {
                let mut h = g.clone();
                effect(
                    &mut h,
                    s,
                    A,
                    Effect::deal_damage(1, ChooseSpec::SpecificObject(y)),
                );
                trigger(&mut h, s, 1);
                pop(&mut h);
                assert_eq!(h.counter_count(s, P), 1);
            }
            begin(&mut g, s);
            block(&mut g, s, y);
            let q = hit(&mut g, false);
            sba(&mut g);
            stack(&mut g, q, s, 1, None);
            pop(&mut g);
            if c.id == 31012 {
                assert!(!g.battlefield.contains(&s));
            } else {
                assert!(g.player(B).unwrap().life < 20);
                assert_eq!(g.counter_count(s, P), 1);
            }
        }
        31029 => {
            let a = bear(&mut g);
            g.add_counters(a, P, 8).unwrap();
            let x = g.create_object_from_definition(&c.def, A, Zone::Hand);
            fund(&mut g, "g");
            assert!(!can(&g, x));
            fund(&mut g, "g");
            cast_action(
                &mut g,
                A,
                x,
                &mut Pick {
                    choice: Some(a),
                    keyword: Some("additional"),
                    number: Some(8),
                    ..Default::default()
                },
            );
            assert_eq!(g.counter_count(a, P), 0);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        }
        31038 => {
            let [a, b, t] = [0, 1, 2].map(|_| bear(&mut g));
            let [x, y, z] = [0, 1, 2].map(|_| add(&mut g, BEAR, B));
            for i in [a, b, t] {
                g.remove_summoning_sickness(i);
            }
            attack(&mut g, &[a, b, t]);
            let ds = vec![(x, a), (x, b), (y, b), (y, t), (z, t)];
            let mut co = g.combat.clone().unwrap();
            assert!(ironsmith::combat_state::declare_blockers(&g, &mut co, ds.clone()).is_err());
            g.create_object_from_definition(&c.def, B, BF);
            let mut co = g.combat.clone().unwrap();
            ironsmith::combat_state::declare_blockers(&g, &mut co, ds).unwrap();
            g.combat = Some(co);
            for (s, p, q) in [(x, a, b), (y, b, t)] {
                g.turn_store
                    .combat_damage_assignments
                    .insert(s, [(p, 1), (q, 1)].into_iter().collect());
            }
            hit(&mut g, false);
            assert_eq!([a, b, t].map(|s| g.damage_on(s)), [1, 2, 3]);
        }
        31068 | 31069 => {
            for n in [1, 3] {
                let mut h = g.clone();
                let y = h.create_object_from_definition(&d("Earthquake"), B, Zone::Stack);
                h.object_mut(y).unwrap().x_value = Some(n);
                h.push_to_stack(StackEntry::new(y, B).with_x(n));
                let x = h.create_object_from_definition(&c.def, A, Zone::Hand);
                fund(&mut h, "uu");
                assert_eq!(can(&h, x), n == 1);
                fund(&mut h, "1u");
                cast_action(
                    &mut h,
                    A,
                    x,
                    &mut Pick {
                        keyword: Some("kicker"),
                        target: Some(Target::Object(y)),
                        ..Default::default()
                    },
                );
                pop(&mut h);
                assert!(h.stack.is_empty());
            }
        }
        _ => unreachable!(),
    }
}
fn hive(c: &Case) {
    let mut g = game();
    match c.id {
        31104 => {
            for n in 0..3 {
                let mut h = g.clone();
                for _ in 0..2 {
                    give(&mut h, BEAR, LIB);
                }
                if n == 1 {
                    give(&mut h, BEAR, Zone::Hand);
                }
                if n == 2 {
                    bf(&mut h, "Forest");
                }
                play(
                    &mut h,
                    &c.def,
                    &[],
                    Pick {
                        keyword: Some(if n == 2 { "sacrifice" } else { "discard" }),
                        one: true,
                        ..Default::default()
                    },
                );
                assert_eq!(h.player(A).unwrap().hand.len(), if n == 0 { 0 } else { 2 });
                assert!(h.battlefield.is_empty());
            }
        }
        31105 | 31106 => {
            let s = permanent(&mut g, c);
            let first = c.id == 31105;
            if first {
                change(
                    &mut g,
                    s,
                    Modification::AddAbility(StaticAbility::first_strike()),
                );
            }
            let card = give(&mut g, "Ninja of the Deep Hours", LIB);
            let key = g.object(card).unwrap().stable_id;
            begin(&mut g, s);
            g.turn.step = Some(Step::DeclareBlockers);
            g.combat.as_mut().unwrap().block_declaration_complete = true;
            let q = hit(&mut g, first);
            stack(&mut g, q, s, 1, None);
            resolve(
                &mut g,
                Pick {
                    choice: Some(card),
                    ..Default::default()
                },
            );
            let x = g.find_object_by_stable_id(key).unwrap();
            assert!(g.player(A).unwrap().hand.contains(&x));
            let life = g.player(B).unwrap().life;
            fund(&mut g, "1u");
            let a = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
                .unwrap();
            act(
                &mut g,
                A,
                a,
                &mut Pick {
                    choice: Some(s),
                    ..Default::default()
                },
            )
            .unwrap();
            pop(&mut g);
            let t = g.find_object_by_stable_id(key).unwrap();
            assert!(g.battlefield.contains(&t));
            if first {
                hit(&mut g, false);
            }
            assert_eq!(g.player(B).unwrap().life, life - if first { 2 } else { 0 });
        }
        31108 | 31109 => {
            let s = permanent(&mut g, c);
            let t = give(&mut g, "Kodama's Reach", Zone::Hand);
            fund(&mut g, "2g");
            cast_action(&mut g, A, t, &mut Pick::default());
            assert_eq!(g.stack.len(), 2);
            for decline in [true, false] {
                let mut h = g.clone();
                resolve(
                    &mut h,
                    Pick {
                        decline,
                        ..Default::default()
                    },
                );
                assert_eq!(h.battlefield.contains(&s), decline);
                assert_eq!(h.stack.len(), 1);
                pop(&mut h);
                if !decline {
                    h.turn.phase = Phase::Ending;
                    h.turn.step = Some(Step::End);
                    let mut q = TriggerQueue::new();
                    generate_and_queue_step_triggers(&mut h, &mut q);
                    put_triggers_on_stack_with_dm(&mut h, &mut q, &mut First).unwrap();
                    pop(&mut h);
                    assert_eq!(h.battlefield.len(), 1);
                }
            }
        }
        31121 => {
            for face in &c.faces {
                g.register_linked_face_definition(face);
            }
            let s = permanent(&mut g, c);
            let x = g.move_object_by_effect(s, GY).unwrap();
            let mut q = pending(&mut g);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            pop(&mut g);
            assert!(!can(&g, x));
            fund(&mut g, "2b");
            assert!(can(&g, x));
            // Gentleman's Rise is an instant Adventure.
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::BeginCombat);
            assert!(can(&g, x));
            cast_action(&mut g, A, x, &mut Pick::default());
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            assert_eq!(
                g.current_name(g.stack[0].object_id).as_deref(),
                Some("Gentleman's Rise")
            );
        }
        31124 => {
            for last in [false, true] {
                let mut h = g.clone();
                h.create_object_from_definition(&d("Island"), B, LIB);
                let x = h.create_object_from_definition(&d("Opt"), B, Zone::Stack);
                let key = h.object(x).unwrap().stable_id;
                h.push_to_stack(StackEntry::new(x, B));
                let y = h.create_object_from_definition(&c.def, A, Zone::Stack);
                h.push_to_stack(StackEntry::new(y, A).with_targets(vec![Target::Object(x)]));
                let mut dm = Pick {
                    last,
                    decline: last,
                    ..Default::default()
                };
                resolve_stack_entry_with(&mut h, &mut dm)
                    .unwrap()
                    .expect_complete();
                assert!(dm.decisions.contains(&A) && !dm.decisions.contains(&B));
                let z = h.find_object_by_stable_id(key).unwrap();
                assert!(h.player(B).unwrap().library.contains(&z));
                assert_eq!(h.player(B).unwrap().library.last() == Some(&z), !last);
            }
        }
        31132 => {
            let a = bear(&mut g);
            let b = bear(&mut g);
            g.add_counters(a, P, 1).unwrap();
            play(&mut g, &c.def, &[], Pick::default());
            g.remove_counters(a, P, 1, None, None).unwrap();
            g.add_counters(b, P, 1).unwrap();
            for t in [a, b] {
                g.remove_summoning_sickness(t);
            }
            attack(&mut g, &[a, b]);
            hit(&mut g, false);
            assert_eq!(g.player(B).unwrap().life, 17);
        }
        31147 => {
            let s = permanent(&mut g, c);
            let y = bf(&mut g, "The Akroan War");
            for n in 1..=3 {
                let mut q = TriggerQueue::new();
                ironsmith::game_loop::add_lore_counters_and_check_chapters(&mut g, y, 1, &mut q)
                    .unwrap();
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                // Keep the actual chapter trigger in the queue so observers can see it.
                assert!(q.entries.iter().any(|e| e.source == y));
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                let mut more = pending(&mut g);
                put_triggers_on_stack_with_dm(&mut g, &mut more, &mut First).unwrap();
                assert_eq!(
                    g.stack.iter().filter(|e| e.object_id == s).count(),
                    usize::from(n == 3)
                );
                while !g.stack.is_empty() {
                    pop(&mut g);
                }
            }
            assert!(
                g.battlefield
                    .iter()
                    .any(|&t| g.current_has_subtype(t, Subtype::Angel))
            );
        }
        31166 => {
            for _ in 0..4 {
                give(&mut g, BEAR, LIB);
            }
            give(&mut g, "Island", LIB);
            etb(&mut g, c);
            let mut dm = Pick {
                skip: true,
                decline: true,
                ..Default::default()
            };
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            assert!(dm.reveal >= 5);
            assert!(
                g.battlefield
                    .iter()
                    .any(|&t| g.current_has_subtype(t, Subtype::Island) && g.is_tapped(t))
            );
            assert_eq!(g.player(A).unwrap().graveyard.len(), 4);
        }
        31176 => {
            give(&mut g, "Shrapnel Blast", LIB);
            play(&mut g, &c.def, &[], Pick::default());
            assert!(g.stack.is_empty());
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&x| g.current_has_subtype(x, Subtype::Treasure) && g.is_tapped(x))
                    .count(),
                8
            );
        }
        31178 => {
            for n in [0, 1] {
                let mut h = g.clone();
                let s = permanent(&mut h, c);
                give(&mut h, "Forest", LIB);
                fire(&mut h, s, n, if n == 0 { "1" } else { "2" }, None);
                assert_eq!(h.current_controller(s), Some(B));
            }
        }
        31192 => {
            let s = permanent(&mut g, c);
            for _ in 0..2 {
                fire(&mut g, s, 1, "3b", None);
            }
            for _ in 0..2 {
                g.create_object_from_definition(&d(BEAR), B, GY);
            }
            g.remove_summoning_sickness(s);
            let q = attack(&mut g, &[s]);
            stack(&mut g, q, s, 2, None);
            assert_eq!(g.stack.len(), 2);
            pop(&mut g);
            pop(&mut g);
            assert!(!g.exile.is_empty());
        }
        31194 => {
            permanent(&mut g, c);
            let x = give(&mut g, BEAR, Zone::Hand);
            assert!(!g.current_has_subtype(x, Subtype::Sliver));
            let x = g.move_object_by_effect(x, Zone::Stack).unwrap();
            assert!(!g.current_has_subtype(x, Subtype::Sliver));
            let x = g.move_object_by_effect(x, BF).unwrap();
            assert!(g.current_has_subtype(x, Subtype::Sliver));
            let y = g.move_object_by_effect(x, GY).unwrap();
            assert!(!g.current_has_subtype(y, Subtype::Sliver));
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "helm" => helm(c),
        "herald" => herald(c),
        "hidden" => hidden(c),
        "hive" => hive(c),
        _ => unreachable!(),
    }
}
