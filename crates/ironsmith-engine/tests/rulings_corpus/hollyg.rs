//! Named rulings from Henzie through Horizon Chimera.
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
    asks: usize,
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
        self.asks += 1;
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

use Zone::{Graveyard as GY, Library as LIB};

fn etb(g: &mut GameState, c: &Case) -> ObjectId {
    let s = play(g, &c.def, &[], Pick::default());
    let q = pending(g);
    stack(g, q, s, 1, None);
    s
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

fn bf(g: &mut GameState, n: &str) -> ObjectId {
    add(g, n, A)
}
fn trigger(g: &mut GameState, s: ObjectId, n: usize) {
    let q = pending(g);
    stack(g, q, s, n, None);
}
fn alts(g: &GameState, t: ObjectId) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g,A).unwrap().into_iter().filter(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method,..} if *spell_id==t&&!matches!(casting_method,ironsmith::CastingMethod::Normal))).collect()
}

fn hoard(c: &Case) {
    let mut g = game();
    match c.id {
        30586 => {
            let faces = subject(
                &json!({"route":"shaile-dean-of-radiance-embrose-dean-of-shadow","faces":["Shaile, Dean of Radiance","Embrose, Dean of Shadow"]}),
            );
            for f in &faces {
                g.register_linked_face_definition(f);
            }
            let x = g.create_object_from_definition(&faces[0], A, Zone::Hand);
            fund(&mut g, "2bb");
            let back = |g: &GameState| {
                alts(g,x).into_iter().filter(|v|matches!(v,LegalAction::CastSpell{casting_method,..} if matches!(casting_method.origin_method(),ironsmith::CastingMethod::SplitOtherHalf | ironsmith::CastingMethod::SplitOtherHalfPlayFrom { .. }))).collect::<Vec<_>>()
            };
            assert_eq!(back(&g).len(), 1);
            permanent(&mut g, c);
            g.refresh_continuous_state().unwrap();
            let a = back(&g).into_iter().find(|v| matches!(v, LegalAction::CastSpell { casting_method, .. }
                if casting_method.is_alternative() || matches!(casting_method.without_exact_permission(),
                    ironsmith::CastingMethod::SplitOtherHalfPlayFrom { use_alternative: Some(_), .. })))
                .expect("Embrose should be eligible for blitz");
            act(&mut g, A, a, &mut Pick::default()).unwrap();
            pop(&mut g);
            let t = *g
                .battlefield
                .iter()
                .find(|&&z| g.object(z).unwrap().name == "Embrose, Dean of Shadow")
                .unwrap();
            assert!(g.object_has_ability(t, &StaticAbility::haste()));
        }
        31217 | 31219 => {
            let mut dragons = vec![];
            for n in ["Sol Ring", "Mind Stone"] {
                let t = give(&mut g, n, LIB);
                let s = etb(&mut g, c);
                resolve(
                    &mut g,
                    Pick {
                        choice: Some(t),
                        ..Default::default()
                    },
                );
                assert_eq!(g.exile.len(), dragons.len() + 1);
                let x = *g
                    .exile
                    .iter()
                    .find(|&&z| g.object(z).unwrap().name == n)
                    .unwrap();
                assert!(!g.is_face_down(x));
                dragons.push((s, x));
            }
            if c.id == 31217 {
                for i in 0..2 {
                    let mut h = g.clone();
                    h.move_object_by_effect(dragons[i].0, GY).unwrap();
                    trigger(&mut h, dragons[i].0, 1);
                    pop(&mut h);
                    assert_eq!(h.exile, vec![dragons[1 - i].1]);
                    assert_eq!(h.player(A).unwrap().hand.len(), 1);
                }
            }
        }
        31240 => {
            let s = permanent(&mut g, c);
            let t = bf(&mut g, "Spitemare");
            advance(&mut g);
            advance(&mut g);
            for entered in [false, true] {
                let mut h = g.clone();
                if entered {
                    play(&mut h, &d("Raging Goblin"), &[], Pick::default());
                }
                fire(&mut h, s, 0, "r", Some(t));
                assert_eq!(h.damage_on(t), entered as u32);
                trigger(&mut h, t, entered as usize);
            }
        }
        31252 => {
            permanent(&mut g, c);
            let t = bear(&mut g);
            for now in [false, true] {
                let mut h = g.clone();
                if now {
                    h.add_counters(t, P, 1).unwrap();
                }
                let mut q = part(&mut h, Step::BeginCombat);
                put_triggers_on_stack_with_dm(&mut h, &mut q, &mut First).unwrap();
                assert_eq!(h.stack.len(), now as usize);
                if now {
                    pop(&mut h);
                } else {
                    h.add_counters(t, P, 1).unwrap();
                }
                assert_eq!(h.object_has_ability(t, &StaticAbility::menace()), now);
            }
        }
        31265 | 31266 => {
            let t = bf(&mut g, "Soul Warden");
            let s = play(&mut g, &c.def, &[t], Pick::default());
            trigger(&mut g, s, 1);
            pop(&mut g);
            assert!(g.is_tapped(t));
            if c.id == 31266 {
                ironsmith::turn::execute_untap_step(&mut g);
                assert!(g.is_tapped(t));
                effect(&mut g, s, A, Effect::untap(ChooseSpec::SpecificObject(t)));
                assert!(!g.is_tapped(t));
            } else {
                let lord = bf(&mut g, "Glorious Anthem");
                let a = play(&mut g, &d("Serra Angel"), &[], Pick::default());
                trigger(&mut g, t, 1);
                pop(&mut g);
                assert_eq!(g.player(A).unwrap().life, 21);
                play(&mut g, &c.def, &[a], Pick::default());
                assert!(g.object_has_ability(a, &StaticAbility::flying()));
                assert_eq!(g.current_power(a), Some(5));
                out(&mut g, lord);
                assert_eq!(g.current_power(a), Some(4));
            }
        }
        31294 | 31295 => {
            let s = permanent(&mut g, c);
            for _ in 0..3 {
                g.create_object_from_definition(&d(BEAR), B, Zone::Hand);
            }
            begin(&mut g, s);
            let q = hit(&mut g, false);
            stack(&mut g, q, s, 1, None);
            for n in [2, 0] {
                let mut h = g.clone();
                fund(&mut h, "2");
                let mut dm = Pick {
                    number: Some(n),
                    all: true,
                    ..Default::default()
                };
                resolve_stack_entry_with(&mut h, &mut dm)
                    .unwrap()
                    .expect_complete();
                if c.id == 31295 {
                    assert_eq!(dm.asks, 1);
                    assert_eq!(h.player(A).unwrap().mana_pool.total(), 2 - n);
                }
                assert_eq!(h.player(B).unwrap().hand.len(), if n == 0 { 3 } else { 2 });
            }
        }
        _ => unreachable!(),
    }
}
fn hollow(c: &Case) {
    let mut g = game();
    match c.id {
        31302 => {
            let s = permanent(&mut g, c);
            give(&mut g, BEAR, Zone::Hand);
            advance(&mut g);
            assert_eq!(g.turn.active_player, B);
            for timing in 0..3 {
                let mut h = g.clone();
                let card = d("Opt");
                if timing == 1 {
                    h.create_object_from_definition(&card, B, Zone::Hand);
                }
                h.mark_upkeep_began(B);
                let q = part(&mut h, Step::Upkeep);
                stack(&mut h, q, s, (timing != 1) as usize, None);
                if timing == 2 {
                    h.create_object_from_definition(&card, B, Zone::Hand);
                }
                if timing != 1 {
                    pop(&mut h);
                }
                assert_eq!(h.player(B).unwrap().life, if timing == 0 { 18 } else { 20 });
            }
        }
        31306 => {
            let a = bear(&mut g);
            begin(&mut g, a);
            assert!(g.is_tapped(a));
            let s = play(&mut g, &c.def, &[], Pick::default());
            let q = pending(&mut g);
            stack(&mut g, q, s, 1, Some(Target::Object(a)));
            pop(&mut g);
            assert!(g.is_tapped(a));
            assert!(!ironsmith::combat_state::is_attacking(
                g.combat.as_ref().unwrap(),
                a
            ));
        }
        31311 => {
            for replace in [false, true] {
                let mut h = game();
                if replace {
                    permanent(&mut h, c);
                }
                let a = bf(&mut h, "Geist of Saint Traft");
                attackers(&mut h, a, &[a]);
                pop(&mut h);
                let t = *h
                    .battlefield
                    .iter()
                    .find(|&&x| h.object(x).unwrap().kind == ironsmith::ObjectKind::Token)
                    .unwrap();
                assert!(
                    h.is_tapped(t)
                        && ironsmith::combat_state::is_attacking(h.combat.as_ref().unwrap(), t)
                );
                assert_eq!(h.object_has_ability(t, &StaticAbility::flying()), !replace);
                assert_eq!(h.current_has_card_type(t, CardType::Artifact), replace);
                assert_eq!(h.current_has_subtype(t, Subtype::Illusion), replace);
                assert_eq!(
                    h.current_colors(t) == Some(ironsmith::ColorSet::COLORLESS),
                    replace
                );
                let power = if replace { 3 } else { 4 };
                pt(&mut h, t, power, power);
                let mut q = part(&mut h, Step::EndCombat);
                put_triggers_on_stack_with_dm(&mut h, &mut q, &mut First).unwrap();
                pop(&mut h);
                assert!(!h.battlefield.contains(&t));
            }
        }
        31317 => {
            let s = permanent(&mut g, c);
            let a = play(&mut g, &d("Holy Strength"), &[s], Pick::default());
            fire(&mut g, s, 0, "u", None);
            sba(&mut g);
            assert!(g.object_has_ability(s, &StaticAbility::shroud()));
            assert_eq!(
                g.object(a).unwrap().attached_to,
                Some(AttachmentTarget::Object(s))
            );
        }
        31336 => {
            let s = permanent(&mut g, c);
            let a = give(&mut g, "Muscle Sliver", Zone::Hand);
            let b = give(&mut g, "Winged Sliver", Zone::Hand);
            fund(&mut g, "3");
            let cycles = |g: &GameState, id| {
                ironsmith::compute_legal_actions(g, A)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id))
            };
            assert!(cycles(&g, a) && cycles(&g, b));
            change(
                &mut g,
                s,
                Modification::RemoveSubtypes(vec![Subtype::Sliver]),
            );
            assert!(cycles(&g, a) && cycles(&g, b));
            change(
                &mut g,
                a,
                Modification::RemoveSubtypes(vec![Subtype::Sliver]),
            );
            assert!(!g.current_has_subtype(a, Subtype::Sliver));
            assert!(!cycles(&g, a) && cycles(&g, b));
        }
        31344 => {
            for f in &c.faces {
                g.register_linked_face_definition(f);
            }
            let t = g.create_object_from_definition(&c.def, A, LIB);
            let k = g.object(t).unwrap().stable_id;
            give(&mut g, BEAR, LIB);
            play(
                &mut g,
                &d("Time of Need"),
                &[],
                Pick {
                    choice: Some(t),
                    ..Default::default()
                },
            );
            let x = g.find_object_by_stable_id(k).unwrap();
            assert!(g.player(A).unwrap().hand.contains(&x));
            let s = g.move_object_by_effect(x, BF).unwrap();
            assert!(g.current_has_supertype(s, ironsmith::Supertype::Legendary));
            g.move_object_by_effect(s, GY).unwrap();
            trigger(&mut g, s, 1);
            pop(&mut g);
            let y = g.find_object_by_stable_id(k).unwrap();
            assert!(
                g.battlefield.contains(&y) && g.current_has_card_type(y, CardType::Enchantment)
            );
            assert!(g.current_has_supertype(y, ironsmith::Supertype::Legendary));
        }
        31347 => {
            let t = add(&mut g, "Serra Angel", B);
            change(
                &mut g,
                t,
                Modification::AddAbility(StaticAbility::trample()),
            );
            assert!(g.object_has_ability(t, &StaticAbility::trample()));
            play(&mut g, &c.def, &[t], Pick::default());
            pt(&mut g, t, 1, 1);
            assert!(!g.object_has_ability(t, &StaticAbility::flying()));
            assert!(!g.object_has_ability(t, &StaticAbility::trample()));
            change(&mut g, t, Modification::AddAbility(StaticAbility::haste()));
            assert!(g.object_has_ability(t, &StaticAbility::haste()));
        }
        _ => unreachable!(),
    }
}
fn horde(c: &Case) {
    let mut g = game();
    match c.id {
        31399 => {
            let s = permanent(&mut g, c);
            g.remove_summoning_sickness(s);
            for active in [true, false] {
                let mut h = g.clone();
                let w = add(&mut h, "Chandra Nalaar", B);
                h.add_counters(w, CounterType::Loyalty, 5).unwrap();
                if !active {
                    change(
                        &mut h,
                        s,
                        Modification::RemoveAbility(StaticAbility::deathtouch()),
                    );
                }
                let q = attack(&mut h, &[s]);
                stack(&mut h, q, s, active as usize, None);
                if active {
                    pop(&mut h);
                }
                assert_eq!(h.player(B).unwrap().life, 20 - active as i32);
                effect(
                    &mut h,
                    s,
                    A,
                    Effect::deal_damage(1, ChooseSpec::SpecificObject(w)),
                );
                trigger(&mut h, s, active as usize);
                if active {
                    pop(&mut h);
                }
                assert_eq!(h.battlefield.contains(&w), !active);
            }
        }
        31419 | 31463 => {
            let s = permanent(&mut g, c);
            let watcher = bf(&mut g, "Ajani's Pridemate");
            for _ in 0..4 {
                give(&mut g, BEAR, LIB);
            }
            effect(&mut g, s, A, Effect::draw(4));
            trigger(&mut g, s, 4);
            for n in 1..=4 {
                pop(&mut g);
                if c.id == 31419 {
                    assert_eq!(g.counter_count(s, CounterType::Hoofprint), n);
                } else {
                    assert_eq!(g.player(A).unwrap().life, 20 + n as i32);
                    trigger(&mut g, watcher, 1);
                    pop(&mut g);
                    assert_eq!(g.counter_count(watcher, P), n);
                }
            }
        }
        31453 => {
            use ironsmith::special_actions::{SpecialAction, TurnFaceUpMethod, perform};
            for down in [false, true] {
                let mut h = game();
                let a = bear(&mut h);
                let s = h.create_object_from_definition(&c.def, B, BF);
                h.create_object_from_definition(&d("Shock"), B, Zone::Hand);
                if down {
                    h.set_face_down(s);
                }
                begin(&mut h, a);
                let q = block(&mut h, a, s);
                stack(&mut h, q, s, (!down) as usize, None);
                if down {
                    h.turn.priority_player = Some(B);
                    perform(
                        SpecialAction::TurnFaceUp {
                            permanent_id: s,
                            method: TurnFaceUpMethod::TurnFaceUpAbility,
                        },
                        &mut h,
                        B,
                        &mut First,
                    )
                    .unwrap();
                    assert!(!h.is_face_down(s));
                    let q = pending(&mut h);
                    stack(&mut h, q, s, 1, Some(Target::Object(a)));
                }
                pop(&mut h);
                assert_eq!(h.player(B).unwrap().life, if down { 20 } else { 19 });
            }
        }
        31460 => {
            let s = permanent(&mut g, c);
            let x = give(&mut g, "Mulldrifter", GY);
            let key = g.object(x).unwrap().stable_id;
            activate(&mut g, s, 0, "wubrg", Some(x));
            fund(&mut g, "2u");
            resolve(
                &mut g,
                Pick {
                    keyword: Some("evoke"),
                    ..Default::default()
                },
            );
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 3);
            pop(&mut g);
            let t = g.find_object_by_stable_id(key).unwrap();
            assert!(g.battlefield.contains(&t));
            trigger(&mut g, t, 1);
        }
        31462 => {
            let s = permanent(&mut g, c);
            for _ in 0..3 {
                give(&mut g, BEAR, LIB);
            }
            for doubled in [false, true] {
                let mut h = g.clone();
                if doubled {
                    bf(&mut h, "Teferi's Ageless Insight");
                }
                begin(&mut h, s);
                let q = hit(&mut h, false);
                stack(&mut h, q, s, 1, None);
                pop(&mut h);
                assert_eq!(h.player(A).unwrap().graveyard.len(), 1);
                assert_eq!(h.player(A).unwrap().hand.len(), doubled as usize);
            }
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "hoard" => hoard(c),
        "hollow" => hollow(c),
        "horde" => horde(c),
        _ => unreachable!(),
    }
}
