//! Named rulings from Happily Ever After through Hellish Rebuke.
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
    public_choices: Vec<(PlayerId, ObjectId)>,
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
        viewer: PlayerId,
        ids: &[ObjectId],
        c: &ironsmith::decisions::context::ViewCardsContext,
    ) {
        if c.public {
            self.public_choices.extend(ids.iter().map(|&id| (viewer, id)));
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
        if self.keyword == Some("discard")
            && c.requirements[0].legal_targets.len() == 1
            && self.target.as_ref() != c.requirements[0].legal_targets.first()
        {
            return c.requirements[0].legal_targets.clone();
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
fn harald(c: &Case) {
    let mut g = game();
    let s = permanent(&mut g, c);
    let a = bf(&mut g, "Llanowar Elves");
    let i = if c.id == 29848 { 1 } else { 2 };
    let effects = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .filter_map(|a| match a.kind {
            AbilityKind::Triggered(t) => Some(t.effects),
            _ => None,
        })
        .nth(i)
        .unwrap();
    g.push_to_stack(StackEntry::ability(s, A, effects));
    pop(&mut g);
    let b = bf(&mut g, "Llanowar Elves");
    if c.id == 29848 {
        assert_eq!(g.counter_count(a, P), 1);
        assert_eq!(g.counter_count(b, P), 0);
    } else {
        let y = add(&mut g, "Savannah Lions", B);
        g.remove_summoning_sickness(b);
        let q = attack(&mut g, &[b]);
        stack(&mut g, q, s, 1, Some(Target::Object(y)));
        pop(&mut g);
        sba(&mut g);
        assert_eq!(g.turn.step, Some(Step::DeclareAttackers));
        assert!(!g.battlefield.contains(&y));
    }
}
fn nonmana(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
}
fn only(g: &mut GameState, x: ObjectId) {
    let a = nonmana(g, x).expect("nonmana activation");
    act(g, A, a, &mut Pick::default()).unwrap();
}
fn harness(c: &Case) {
    let mut g = game();
    let s = permanent(&mut g, c);
    match c.id {
        29860 => {
            let a = bear(&mut g);
            g.remove_summoning_sickness(a);
            give(&mut g, BEAR, LIB);
            assert!(g.attach_object_to_target(s, AttachmentTarget::Object(a)));
            activate(&mut g, a, 0, "", None);
            out(&mut g, s);
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            assert!(g.player(A).unwrap().library.is_empty());
        }
        29869 | 29871 => {
            let y = give(
                &mut g,
                if c.id == 29869 {
                    "Watchwolf"
                } else {
                    "Gemrazer"
                },
                Zone::Hand,
            );
            bear(&mut g);
            fund(&mut g, if c.id == 29869 { "g" } else { "gg" });
            assert!(!can(&g, y));
            attackers(&mut g, s, &[s]);
            pop(&mut g);
            g.turn.phase = Phase::NextMain;
            g.turn.step = None;
            g.combat = None;
            if c.id == 29869 {
                assert!(!can(&g, y));
                fund(&mut g, "w");
                assert!(can(&g, y));
            } else {
                assert!(ironsmith::compute_legal_actions(&g,A).unwrap().iter().any(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method:ironsmith::CastingMethod::Alternative(_),..} if *spell_id==y)));
            }
        }
        29884 => {
            let a = bf(&mut g, "Isamaru, Hound of Konda");
            g.set_as_commander(a, A);
            let y = bear(&mut g);
            g.remove_summoning_sickness(a);
            let q = attack(&mut g, &[a]);
            stack(&mut g, q, a, 1, Some(Target::Object(y)));
            play(&mut g, &d("Disorient"), &[a], Pick::default());
            assert!(g.current_power(a).unwrap() < 0);
            pop(&mut g);
            pt(&mut g, y, 2, 2);
        }
        29943 => {
            let a = give(&mut g, "Lightning Axe", Zone::Hand);
            let t = give(&mut g, "Lightning Axe", GY);
            let x = bear(&mut g);
            give(&mut g, BEAR, Zone::Hand);
            fund(&mut g, "rr");
            cast_action(
                &mut g,
                A,
                a,
                &mut Pick {
                    target: Some(Target::Object(x)),
                    keyword: Some("discard"),
                    ..Default::default()
                },
            );
            assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(t)]);
            let mut h = g.clone();
            give(&mut h, BEAR, Zone::Hand);
            resolve(&mut g, Pick::target(Target::Object(x)));
            assert_eq!(g.stack.len(), 1);
            resolve(
                &mut h,
                Pick {
                    target: Some(Target::Object(x)),
                    keyword: Some("discard"),
                    ..Default::default()
                },
            );
            assert_eq!(h.stack.len(), 2);
            assert!(h.player(A).unwrap().hand.is_empty());
            assert!(h.battlefield.contains(&s));
        }
        29973 => {
            upkeep(&mut g, s, Some(Target::Object(s)));
            pop(&mut g);
            assert!(g.is_tapped(s));
        }
        29979 | 29980 => {
            let cycling = c.id == 29979;
            let y = g.create_object_from_definition(
                &d(if cycling {
                    "Tranquil Thicket"
                } else {
                    "Walking Atlas"
                }),
                B,
                if cycling { Zone::Hand } else { BF },
            );
            g.remove_summoning_sickness(y);
            g.player_mut(B)
                .unwrap()
                .mana_pool
                .add(ironsmith::ManaSymbol::Green, 1);
            g.turn.priority_player = Some(B);
            let a = ironsmith::compute_legal_actions(&g, B)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==y))
                .unwrap();
            act(&mut g, B, a, &mut First).unwrap();
            assert_eq!(g.stack.len(), if cycling { 1 } else { 2 });
            if !cycling {
                assert_eq!(g.stack.last().unwrap().object_id, s);
                pop(&mut g);
                assert_eq!(g.player(B).unwrap().life, 18);
                assert_eq!(g.stack.len(), 1);
            }
        }
        30009 | 30011 => {
            let a = creature(&mut g, "First", 1, 2);
            let b = creature(&mut g, "Other", 4, 4);
            let z = add(&mut g, BEAR, B);
            let q = part(&mut g, Step::BeginCombat);
            stack(&mut g, q, s, 1, None);
            if c.id == 30009 {
                out(&mut g, b);
            }
            pop(&mut g);
            if c.id == 30011 {
                out(&mut g, b);
            }
            begin(&mut g, s);
            assert_eq!(legal(&g, z, s), c.id == 30009);
            assert!(g.battlefield.contains(&a));
        }
        30015 => {
            attackers(&mut g, s, &[s]);
            fund(&mut g, "2");
            for pay in [false, true] {
                let mut h = g.clone();
                resolve(
                    &mut h,
                    Pick {
                        decline: !pay,
                        ..Default::default()
                    },
                );
                assert_eq!(h.player(A).unwrap().life, if pay { 20 } else { 17 });
                assert_eq!(
                    h.player(A).unwrap().mana_pool.total(),
                    if pay { 0 } else { 2 }
                );
            }
        }
        30034 => {
            let a = bear(&mut g);
            let x = bf(&mut g, "Holy Strength");
            assert!(g.attach_object_to_target(x, AttachmentTarget::Object(a)));
            give(&mut g, BEAR, LIB);
            play(&mut g, &d("Planar Cleansing"), &[], Pick::default());
            assert!(g.battlefield.is_empty());
            let mut q = pending(&mut g);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            assert_eq!(g.stack.len(), 1);
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        30040 => {
            let chosen = give(&mut g, BEAR, GY);
            fund(&mut g, "3");
            only(&mut g, s);
            let mut dm = Pick::default();
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            assert_eq!(dm.public_choices, vec![(A, chosen), (B, chosen)]);
        }
        30054 => {
            let y = permanent(&mut g, c);
            activate(&mut g, s, 0, "", None);
            fire(&mut g, y, 0, "", None);
            pop(&mut g);
            for x in [s, y] {
                pt(&mut g, x, 4, 4);
                assert!(!g.current_has_subtype(x, Subtype::Equipment));
            }
        }
        30057 => {
            fund(&mut g, "7");
            only(&mut g, s);
            pop(&mut g);
            fund(&mut g, "7");
            assert!(nonmana(&g, s).is_none());
            let x = g.move_object_by_effect(s, Zone::Exile).unwrap();
            let t = g.move_object_by_effect(x, BF).unwrap();
            only(&mut g, t);
            pop(&mut g);
            assert_eq!(g.counter_count(t, P), 7);
        }
        30060 => {
            let b = add(&mut g, BEAR, B);
            begin(&mut g, s);
            block(&mut g, s, b);
            let t = give(&mut g, "Giant Growth", Zone::Hand);
            fund(&mut g, "g");
            cast_action(&mut g, A, t, &mut Pick::target(Target::Object(s)));
            pop(&mut g);
            hit(&mut g, false);
            assert_eq!(g.player(B).unwrap().life, 20);
            assert!(g.damage_on(b) > 0);
        }
        30069 => {
            bf(&mut g, "March of the Machines");
            for n in ["Sol Ring", BEAR] {
                let x = bf(&mut g, n);
                assert!(g.set_face_down(x));
                fire(&mut g, s, 0, "1g", Some(x));
                assert_eq!(g.is_face_down(x), n == "Sol Ring");
            }
        }
        30088 => {
            give(&mut g, BEAR, GY);
            g.remove_summoning_sickness(s);
            fire(&mut g, s, 0, "2u", None);
            let z = *g.battlefield.iter().find(|&&x| x != s).unwrap();
            assert_eq!(g.counter_count(z, P), 1);
            pt(&mut g, z, 3, 3);
        }
        30089 => {
            attackers(&mut g, s, &[s]);
            pop(&mut g);
            assert!(g.battlefield.contains(&s));
            assert!(g.player(A).unwrap().hand.is_empty());
        }
        30095 => {
            let t = bf(&mut g, "Akroma, Angel of Wrath");
            let a = play(
                &mut g,
                &d("Sakashima the Impostor"),
                &[],
                Pick {
                    choice: Some(t),
                    ..Default::default()
                },
            );
            assert!(g.current_has_static_ability_id(
                a,
                ironsmith::static_abilities::StaticAbilityId::Flying
            ));
            let y = g.move_object_by_effect(a, GY).unwrap();
            let q = pending(&mut g);
            stack(&mut g, q, s, 1, Some(Target::Object(y)));
            pop(&mut g);
            assert!(g.player(A).unwrap().graveyard.is_empty());
        }
        30107 => {
            let a = bear(&mut g);
            assert!(action(&g, s, 0).is_none());
            effect(&mut g, a, A, Effect::sacrifice_source());
            let q = pending(&mut g);
            stack(&mut g, q, s, 1, Some(Target::Player(B)));
            assert_eq!(g.player(B).unwrap().life, 20);
            pop(&mut g);
            assert_eq!(g.player(B).unwrap().life, 19);
        }
        _ => unreachable!(),
    }
}
fn haze(c: &Case) {
    let mut g = game();
    match c.id {
        29900 => {
            for p in [A, B] {
                for n in ["Glorious Anthem", "Propaganda"] {
                    add(&mut g, n, p);
                }
            }
            let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(x, A));
            let mut dm = Pick::default();
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            for p in [A, B] {
                assert!(dm.orderers.contains(&p));
                assert_eq!(g.player(p).unwrap().library.len(), 2);
            }
        }
        29933 => {
            let x = bf(&mut g, "Bone Miser");
            give(&mut g, BEAR, Zone::Hand);
            give(&mut g, "Island", GY);
            let mut h = g.clone();
            effect(&mut h, x, A, Effect::discard(1));
            assert!(pending(&mut h).entries.iter().any(|e| e.source == x));
            play(&mut g, &c.def, &[], Pick::default());
            let q = pending(&mut g);
            assert!(q.entries.iter().all(|e| e.source != x));
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            assert_eq!(
                g.object(g.player(A).unwrap().hand[0]).unwrap().name,
                "Island"
            );
        }
        29991 => {
            let y = bear(&mut g);
            let s = etb(&mut g, c);
            pt(&mut g, s, 2, 3);
            let mut h = g.clone();
            out(&mut h, y);
            resolve(
                &mut h,
                Pick {
                    decline: true,
                    ..Default::default()
                },
            );
            pt(&mut h, s, 2, 3);
            resolve(
                &mut g,
                Pick {
                    choice: Some(y),
                    ..Default::default()
                },
            );
            assert!(!g.battlefield.contains(&y));
            pt(&mut g, s, 4, 5);
        }
        30130 => {
            let s = permanent(&mut g, c);
            let t = g.create_token_object_from_definition(&d(BEAR), A, BF);
            g.tap(t);
            g.add_counters(t, P, 2).unwrap();
            let e = bf(&mut g, "Bonesplitter");
            assert!(g.attach_object_to_target(e, AttachmentTarget::Object(t)));
            pt(&mut g, t, 6, 4);
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(Step::End);
            let mut q = TriggerQueue::new();
            generate_and_queue_step_triggers(&mut g, &mut q);
            stack(&mut g, q, s, 1, Some(Target::Object(t)));
            pop(&mut g);
            let y = *g
                .battlefield
                .iter()
                .find(|&&x| ![s, t, e].contains(&x))
                .unwrap();
            pt(&mut g, y, 2, 2);
            assert_eq!(g.counter_count(y, P), 0);
            assert!(!g.is_tapped(y));
        }
        30133 | 30134 => {
            let a = give(&mut g, "Shivan Dragon", GY);
            let s = play(&mut g, &c.def, &[], Pick::default());
            let q = pending(&mut g);
            stack(&mut g, q, s, 1, Some(Target::Object(a)));
            pop(&mut g);
            let food = *g
                .battlefield
                .iter()
                .find(|&&x| g.current_has_subtype(x, Subtype::Food))
                .unwrap();
            assert!(!g.object_has_ability(food, &StaticAbility::flying()));
            bf(&mut g, "March of the Machines");
            change(
                &mut g,
                food,
                Modification::SetPowerToughness {
                    power: 2.into(),
                    toughness: 2.into(),
                    sublayer: ironsmith::continuous::PtSublayer::Setting,
                },
            );
            let base = g.current_power(s).unwrap();
            fund(&mut g, "r");
            let a = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==food))
                .unwrap();
            act(&mut g, A, a, &mut First).unwrap();
            pop(&mut g);
            assert_eq!(g.current_power(s), Some(base));
            assert_eq!(g.current_power(food), Some(3));
        }
        30141 | 30143 => {
            bf(&mut g, "Island");
            let s = etb(&mut g, c);
            pop(&mut g);
            let mut d = d(BEAR);
            d.card.subtypes = vec![Subtype::Sand, Subtype::Warrior];
            let a = g.create_object_from_definition(&d, B, BF);
            d.card.subtypes = vec![Subtype::Warrior];
            let b = g.create_object_from_definition(&d, B, BF);
            out(&mut g, s);
            let mut q = pending(&mut g);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            pop(&mut g);
            assert!(!g.battlefield.contains(&a) && g.battlefield.contains(&b));
            advance(&mut g);
            advance(&mut g);
            let mut q = part(&mut g, Step::Upkeep);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            pop(&mut g);
            assert!(
                g.battlefield
                    .iter()
                    .any(|&x| g.current_has_subtype(x, Subtype::Sand))
            );
        }
        30173 => {
            let t = add(&mut g, "Doomed Traveler", B);
            let mut h = g.clone();
            h.move_object_by_effect(t, GY).unwrap();
            assert_eq!(pending(&mut h).entries.len(), 1);
            permanent(&mut g, c);
            let key = g.object(t).unwrap().stable_id;
            play(&mut g, &d("Wrath of God"), &[], Pick::default());
            let y = g.find_object_by_stable_id(key).unwrap();
            assert!(g.exile.contains(&y));
            assert!(
                pending(&mut g)
                    .entries
                    .iter()
                    .all(|e| e.source != t && e.source != y)
            );
        }
        30181 => {
            let a = bf(&mut g, "Mentor of the Meek");
            bf(&mut g, "Glorious Anthem");
            etb(&mut g, c);
            pop(&mut g);
            let q = pending(&mut g);
            stack(&mut g, q, a, 1, None);
            let t = *g
                .battlefield
                .iter()
                .find(|&&x| g.current_has_subtype(x, Subtype::Assassin))
                .unwrap();
            pt(&mut g, t, 3, 2);
        }
        30218 | 30219 => {
            let a = creature(&mut g, "Tribute", 4, 2);
            let s = etb(&mut g, c);
            assert!(g.stack[0].targets.is_empty());
            let mut h = g.clone();
            effect(&mut h, a, A, Effect::sacrifice_source());
            pop(&mut h);
            assert!(pending(&mut h).entries.is_empty());
            resolve(
                &mut g,
                Pick {
                    choice: Some(a),
                    ..Default::default()
                },
            );
            let q = pending(&mut g);
            stack(&mut g, q, s, 1, Some(Target::Player(B)));
            assert_eq!(g.player(B).unwrap().life, 20);
            pop(&mut g);
            assert_eq!(g.player(B).unwrap().life, 16);
        }
        _ => unreachable!(),
    }
}
fn heart(c: &Case) {
    let mut g = game();
    match c.id {
        29835 => {
            use ironsmith::{TurnRunner, TurnRunnerState as R};
            let s = permanent(&mut g, c);
            bf(&mut g, "Transguild Courier");
            bf(&mut g, "Forest");
            give(&mut g, "Opt", GY);
            give(&mut g, "Divination", GY);
            let mut runner = TurnRunner::from_state_for_sync(R::Untap);
            let mut q = TriggerQueue::new();
            for _ in 0..6 {
                if matches!(runner.state(), R::UpkeepPriority) {
                    break;
                }
                runner.advance(&mut g, &mut q).unwrap();
            }
            assert!(matches!(runner.state(), R::UpkeepPriority));
            assert_eq!(g.turn.step, Some(Step::Upkeep));
            assert!(
                q.entries.iter().any(|e| e.source == s) || g.stack.iter().any(|e| e.object_id == s)
            );
        }
        30186 => {
            let a = add(&mut g, BEAR, B);
            let b = add(&mut g, "Hill Giant", B);
            let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(s, A).with_targets(vec![Target::Player(A)]));
            resolve(
                &mut g,
                Pick {
                    choice: Some(a),
                    ..Default::default()
                },
            );
            assert_eq!(g.player(A).unwrap().life, 23);
            for (source, life) in [(a, 23), (b, 22), (a, 22)] {
                effect(
                    &mut g,
                    source,
                    B,
                    Effect::deal_damage(1, ChooseSpec::SpecificPlayer(A)),
                );
                assert_eq!(g.player(A).unwrap().life, life);
            }
        }
        30227 => {
            let s = permanent(&mut g, c);
            let a = bf(&mut g, "Ancient Ziggurat");
            let action = mana(&g, a).pop().unwrap();
            act(&mut g, A, action, &mut First).unwrap();
            if g.player(A).unwrap().mana_pool.total() != 2 {
                if g.stack.is_empty() {
                    let q = pending(&mut g);
                    stack(&mut g, q, s, 1, None);
                }
                pop(&mut g);
            }
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 2);
            let mut d = d("Opt");
            d.card.mana_cost = Some(ironsmith::ManaCost::from_generic(1));
            let y = g.create_object_from_definition(&d, A, Zone::Hand);
            cast_action(&mut g, A, y, &mut Pick::default());
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
        }
        30246 => {
            permanent(&mut g, c);
            let x = give(&mut g, "Lightning Bolt", Zone::Hand);
            fund(&mut g, "r");
            cast_action(&mut g, A, x, &mut Pick::target(Target::Player(A)));
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().life, 20);
        }
        30265 | 30266 => {
            let s = permanent(&mut g, c);
            g.add_counters(s, CounterType::Charge, 2).unwrap();
            let land = bf(&mut g, "Forest");
            for _ in 0..2 {
                give(&mut g, "Forest", LIB);
            }
            if c.id == 30265 {
                g.turn.active_player = B;
            } else {
                bf(&mut g, "Icetill Explorer");
            }
            fund(&mut g, "1");
            let a = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==s))
                .last()
                .unwrap();
            act(
                &mut g,
                A,
                a,
                &mut Pick {
                    choice: Some(land),
                    ..Default::default()
                },
            )
            .unwrap();
            assert!(!g.battlefield.contains(&land));
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 2);
            for i in 0..4 {
                let x = give(&mut g, "Island", Zone::Hand);
                let expected = i < 3 && c.id == 30266;
                assert_eq!(can(&g, x), expected);
                if expected {
                    act(&mut g, A, LegalAction::PlayLand { land_id: x }, &mut First).unwrap();
                    // Icetill's landfall trigger has to finish before
                    // another land can be played at sorcery speed.
                    assert_eq!(g.stack.len(), 1);
                    pop(&mut g);
                }
            }
        }
        30297 => {
            let a = bf(&mut g, "Azure Mage");
            give(&mut g, BEAR, LIB);
            bf(&mut g, "Suppression Field");
            fund(&mut g, "4u");
            assert!(action(&g, a, 0).is_none());
            permanent(&mut g, c);
            fire(&mut g, a, 0, "", None);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        }
        30333 => {
            let a = bf(&mut g, "Ornithopter");
            let b = creature(&mut g, "Ground", 3, 5);
            for (i, n) in [(0, 1), (1, 3)] {
                let t = g.create_object_from_definition(&c.faces[i], A, Zone::Stack);
                g.object_mut(t).unwrap().x_value = Some(n);
                g.push_to_stack(StackEntry::new(t, A).with_x(n));
                pop(&mut g);
            }
            assert_eq!(g.damage_on(a), 1);
            assert_eq!(g.damage_on(b), 3);
        }
        30348 | 30350 => {
            for n in [3, 4] {
                for decline in [true, false] {
                    let mut h = g.clone();
                    for _ in 0..n {
                        bear(&mut h);
                    }
                    let s = etb(&mut h, c);
                    assert_eq!(h.battlefield.len(), n + 1);
                    resolve(
                        &mut h,
                        Pick {
                            decline,
                            all: !decline,
                            skip: decline,
                            ..Default::default()
                        },
                    );
                    let paid = n == 4 && !decline;
                    assert_eq!(h.battlefield.contains(&s), paid);
                    assert_eq!(h.battlefield.len(), if paid { 1 } else { n });
                }
            }
        }
        30364 => {
            let s = permanent(&mut g, c);
            for z in [GY, Zone::Hand] {
                g.create_object_from_definition(&c.def, A, z);
            }
            let x = g.create_object_from_definition(&c.def, A, Zone::Exile);
            for face in [true, false] {
                let mut h = g.clone();
                if !face {
                    assert!(h.set_face_down(x));
                }
                upkeep(&mut h, s, None);
                pop(&mut h);
                assert_eq!(h.player(B).unwrap().has_lost, face);
            }
        }
        30392 => {
            let s = permanent(&mut g, c);
            let a = bf(&mut g, "Buzzard-Wasp Colony");
            let b = bear(&mut g);
            g.add_counters(s, P, 3).unwrap();
            g.move_object_by_effect(s, GY).unwrap();
            let q = pending(&mut g);
            assert_eq!(q.entries.len(), 2);
            for t in [a, b] {
                let mut h = g.clone();
                let mut q = q.clone();
                put_triggers_on_stack_with_dm(&mut h, &mut q, &mut Pick::target(Target::Object(t)))
                    .unwrap();
                pop(&mut h);
                pop(&mut h);
                assert_eq!(h.counter_count(a, P), if t == a { 6 } else { 3 });
                assert_eq!(h.counter_count(b, P), if t == a { 0 } else { 3 });
            }
        }
        _ => unreachable!(),
    }
}
fn heliod(c: &Case) {
    let mut g = game();
    match c.id {
        30426 => {
            let a = bf(&mut g, "Ajani's Pridemate");
            let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.object_mut(s).unwrap().x_value = Some(3);
            let mut e = StackEntry::new(s, A)
                .with_x(3)
                .with_targets(vec![Target::Player(A)]);
            e.chosen_modes = Some(vec![1]);
            g.push_to_stack(e);
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().life, 26);
            let q = pending(&mut g);
            stack(&mut g, q, a, 1, None);
            pop(&mut g);
            assert_eq!(g.counter_count(a, P), 1);
        }
        30427 => {
            let t = give(&mut g, "Hopeful Eidolon", LIB);
            etb(&mut g, c);
            resolve(
                &mut g,
                Pick {
                    choice: Some(t),
                    ..Default::default()
                },
            );
            assert!(g.player(A).unwrap().hand.is_empty());
            give(&mut g, "Rancor", LIB);
            etb(&mut g, c);
            resolve(
                &mut g,
                Pick {
                    one: true,
                    ..Default::default()
                },
            );
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        30428 => {
            let a = bear(&mut g);
            g.remove_summoning_sickness(a);
            let s = play(&mut g, &c.def, &[a], Pick::default());
            let t = play(&mut g, &c.def, &[a], Pick::default());
            assert!(action(&g, a, 1).is_none());
            fire(&mut g, a, 0, "", None);
            assert_eq!(g.counter_count(s, CounterType::Task), 4);
            assert_eq!(g.counter_count(t, CounterType::Task), 3);
        }
        30430 => {
            let x = bf(&mut g, "Lhurgoyf");
            give(&mut g, BEAR, GY);
            pt(&mut g, x, 1, 2);
            play(&mut g, &c.def, &[x], Pick::default());
            pt(&mut g, x, 0, 1);
        }
        30447 => {
            let s = permanent(&mut g, c);
            effect(&mut g, s, A, Effect::gain_life(1));
            let q = pending(&mut g);
            stack(&mut g, q, s, 1, Some(Target::Object(s)));
            pop(&mut g);
            assert_eq!(g.counter_count(s, P), 1);
        }
        30472 => {
            let s = permanent(&mut g, c);
            g.add_counters(s, CounterType::Tower, 100).unwrap();
            upkeep(&mut g, s, None);
            for enough in [false, true] {
                let mut h = g.clone();
                if !enough {
                    h.remove_counters(s, CounterType::Tower, 1, None, None)
                        .unwrap();
                }
                out(&mut h, s);
                pop(&mut h);
                // WinTheGameEffect eliminates every opponent immediately.
                // The remaining player's win flag is set in a later check.
                assert!(!h.player(A).unwrap().has_lost);
                assert_eq!(h.player(B).unwrap().has_lost, enough);
            }
        }
        30499 => {
            for exile in [false, true] {
                let mut h = g.clone();
                if exile {
                    bf(&mut h, "Rest in Peace");
                }
                let a = bear(&mut h);
                play(&mut h, &c.def, &[], Pick::default());
                assert!(!h.battlefield.contains(&a));
                assert_eq!(
                    h.exile
                        .iter()
                        .any(|&t| h.current_name(t).as_deref() == Some(BEAR)),
                    exile
                );
                assert_eq!(h.player(A).unwrap().life, if exile { 17 } else { 16 });
            }
        }
        _ => unreachable!(),
    }
}
fn demon(c: &Case) {
    let mut g = game();
    let s = permanent(&mut g, c);
    let y = if c.id == 30493 {
        permanent(&mut g, c)
    } else {
        bf(&mut g, "Forest")
    };
    give(&mut g, BEAR, Zone::Hand);
    for _ in 0..if c.id == 30493 { 12 } else { 6 } {
        give(&mut g, if c.id == 30496 { BEAR } else { "Island" }, LIB);
    }
    let ids = if c.id == 30493 { vec![s, y] } else { vec![s] };
    for &i in &ids {
        g.remove_summoning_sickness(i);
    }
    attack(&mut g, &ids);
    let mut q = hit(&mut g, false);
    assert_eq!(q.entries.len(), ids.len());
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    resolve(
        &mut g,
        Pick {
            decline: c.id != 30496,
            choice: None,
            one: true,
            ..Default::default()
        },
    );
    assert_eq!(
        g.exile.len() + g.stack.len(),
        if c.id == 30493 { 7 } else { 6 }
    );
    assert!(g.player(A).unwrap().hand.is_empty());
    assert_eq!(g.battlefield.len(), 1);
    assert!(g.exile.iter().all(|&i| !g.is_face_down(i)));
    if c.id == 30493 {
        pop(&mut g);
        assert_eq!(g.exile.len(), 12);
        assert!(g.battlefield.is_empty());
    }
    if c.id == 30496 {
        assert!(!g.stack.is_empty());
        assert_eq!(g.turn.step, Some(Step::CombatDamage));
        pop(&mut g);
        assert_eq!(g.battlefield.len(), 2);
    }
}
fn rebuke(c: &Case) {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    let third = PlayerId(2);
    g.turn.active_player = A;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.priority_player = Some(A);
    let s = g.create_object_from_definition(&d(BEAR), third, BF);
    for p in if c.id == 30510 {
        vec![A, B]
    } else if c.id == 30508 {
        vec![A, A]
    } else {
        vec![A]
    } {
        let t = g.create_object_from_definition(&c.def, p, Zone::Hand);
        let pool = &mut g.player_mut(p).unwrap().mana_pool;
        pool.add(ironsmith::ManaSymbol::Black, 1);
        pool.add(ironsmith::ManaSymbol::Colorless, 2);
        cast_action(&mut g, p, t, &mut Pick::default());
        let spell = g.stack.last().unwrap().object_id;
        if c.id == 30509 {
            g.set_current_controller(spell, B).unwrap();
            g.stack.last_mut().unwrap().controller = B;
        }
        if c.id == 30507 {
            effect(
                &mut g,
                s,
                A,
                Effect::copy_spell(ChooseSpec::SpecificObject(spell)),
            );
            assert_eq!(g.stack.len(), 2);
            pop(&mut g);
            effect(
                &mut g,
                s,
                third,
                Effect::counter(ChooseSpec::SpecificObject(spell)),
            );
        } else {
            pop(&mut g);
        }
    }
    for target in [A, B] {
        let mut h = g.clone();
        effect(
            &mut h,
            s,
            third,
            Effect::deal_damage(1, ChooseSpec::SpecificPlayer(target)),
        );
        let q = pending(&mut h);
        let n = if c.id == 30507 {
            0
        } else if c.id == 30510 {
            1
        } else if target == B {
            0
        } else if c.id == 30508 {
            2
        } else {
            1
        };
        stack(&mut h, q, s, n, None);
        if n == 0 {
            assert!(h.battlefield.contains(&s));
            continue;
        }
        if c.id == 30511 {
            out(&mut h, s);
        }
        for _ in 0..n {
            pop(&mut h);
        }
        assert_eq!(h.player(third).unwrap().life, 20 - 2 * n as i32);
        assert!(!h.battlefield.contains(&s));
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "demon" => demon(c),
        "harald" => harald(c),
        "harness" => harness(c),
        "haze" => haze(c),
        "heart" => heart(c),
        "heliod" => heliod(c),
        "rebuke" => rebuke(c),
        _ => unreachable!(),
    }
}
