//! Distinguish declaration, response, combat damage and unblocked status.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AttackTarget as At, AttackerDeclaration, CardType as T, ChooseSpec, ColorSet, CombatState,
    DecisionMaker, EffectContext, EffectExecutor, LegalAction, SelectObjectsContext, StackEntry,
    StaticAbility as S, Step, Subtype, Target, TriggerQueue, Until,
    combat_state::{declare_blockers, get_blockers, is_blocked, is_blocking},
    continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer},
    decision::{BlockerDeclaration, SelectFirstDecisionMaker as First},
    decisions::context::{BooleanContext, SelectOptionsContext, TargetsContext},
    game_loop::{
        apply_attacker_declarations_with_dm, apply_multiplayer_blocker_declarations,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
const P: CounterType = CounterType::PlusOnePlusOne;
fn named(name: &str, route: &str) -> CardDefinition {
    subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn place(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Zone::Battlefield);
    g.remove_summoning_sickness(x);
    x
}
fn pw(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Walker")
        .card_types(vec![T::Planeswalker])
        .loyalty(7)
        .build();
    let x = place(g, &d, p);
    g.add_counters(x, CounterType::Loyalty, 7);
    x
}
fn give(g: &mut GameState, id: ObjectId, s: S) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(
            src,
            A,
            EffectTarget::Specific(id),
            Modification::AddAbility(s),
        )
        .until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, targets: Vec<Target>) {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, p).with_targets(targets));
    resolve(g);
}
fn stack(g: &mut GameState, mut q: TriggerQueue, id: ObjectId) -> usize {
    q.entries.retain(|e| e.source == id);
    let n = q.entries.len();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    n
}
fn ready(g: &mut GameState) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.refresh_continuous_state().unwrap();
}
fn attack(g: &mut GameState, ds: &[(ObjectId, At)]) -> TriggerQueue {
    ready(g);
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    let ds = ds
        .iter()
        .map(|(x, t)| AttackerDeclaration {
            creature: *x,
            target: t.clone(),
        })
        .collect::<Vec<_>>();
    apply_attacker_declarations_with_dm(g, &mut combat, &mut q, &ds, &mut First).unwrap();
    g.combat = Some(combat);
    g.refresh_continuous_state().unwrap();
    q
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let s = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(s, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn set(g: &mut GameState, x: ObjectId, n: i32) {
    change(
        g,
        x,
        Modification::SetPowerToughness {
            power: n.into(),
            toughness: n.into(),
            sublayer: PtSublayer::Setting,
        },
    );
}
fn attach(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    g.refresh_continuous_state().unwrap();
}
fn fighter(g: &mut GameState, p: PlayerId, sub: Subtype) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Fighter")
        .card_types(vec![T::Creature])
        .subtypes(vec![sub])
        .power_toughness(PowerToughness::fixed(3, 3))
        .build();
    place(g, &d, p)
}
fn filler(g: &mut GameState, p: PlayerId, t: T, z: Zone) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Filler")
        .card_types(vec![t])
        .build();
    g.create_object_from_definition(&d, p, z)
}
struct Pick(Vec<ObjectId>);
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.0.is_empty() {
            First.decide_targets(g, c)
        } else {
            self.0.iter().copied().map(Target::Object).collect()
        }
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if let Some(&id) = self
            .0
            .iter()
            .find(|&&x| c.candidates.iter().any(|a| a.id == x && a.legal))
        {
            vec![id]
        } else {
            First.decide_objects(g, c)
        }
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(a) = c
            .options
            .iter()
            .find(|o| o.legal && o.object_id.is_some_and(|x| self.0.contains(&x)))
        {
            vec![a.index]
        } else {
            First.decide_options(g, c)
        }
    }
}
fn activate(g: &mut GameState, src: ObjectId, p: PlayerId, n: usize, targets: Vec<ObjectId>) {
    g.turn.priority_player = Some(p);
    let actions = ironsmith::compute_legal_actions(g, p).unwrap();
    let a = actions
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==src))
        .nth(n)
        .expect("legal activation");
    act(g, p, a, &mut Pick(targets.clone())).unwrap();
    let entry = g
        .stack
        .iter()
        .find(|e| e.object_id == src && e.is_ability)
        .expect("activation must put the source ability on the stack");
    assert_eq!(
        entry.targets.len(),
        targets.len(),
        "targets declared on activation"
    );
    for t in targets {
        assert!(entry.targets.contains(&Target::Object(t)));
    }
}
fn body(g: &mut GameState, p: PlayerId) -> ObjectId {
    fighter(g, p, Subtype::Human)
}
fn start(g: &mut GameState, xs: &[ObjectId]) -> TriggerQueue {
    let q = attack(
        g,
        &xs.iter().map(|&x| (x, At::Player(B))).collect::<Vec<_>>(),
    );
    g.turn.step = Some(Step::DeclareBlockers);
    q
}
fn blocks(g: &GameState, ds: &[(ObjectId, ObjectId)]) -> bool {
    declare_blockers(g, &mut g.combat.clone().unwrap(), ds.to_vec()).is_ok()
}
fn block(g: &mut GameState, ds: &[(ObjectId, ObjectId)]) -> TriggerQueue {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut combat = g.combat.take().unwrap();
    let ds = ds
        .iter()
        .map(|&(b, x)| BlockerDeclaration {
            blocker: b,
            blocking: x,
        })
        .collect::<Vec<_>>();
    let mut q = TriggerQueue::new();
    // Complete the entire declaration. The single-defender API leaves
    // block_declaration_complete false until TurnRunner finalizes all players.
    apply_multiplayer_blocker_declarations(g, &mut combat, &mut q, &ds).unwrap();
    assert!(combat.block_declaration_complete);
    g.combat = Some(combat);
    g.refresh_continuous_state().unwrap();
    q
}
fn remains(g: &GameState, x: ObjectId, b: ObjectId) {
    let co = g.combat.as_ref().unwrap();
    assert!(is_blocked(co, x) && is_blocking(co, b) && get_blockers(co, x).contains(&b));
}
fn hit_queue(g: &mut GameState, first: bool) -> TriggerQueue {
    let state = g.combat.clone().unwrap();
    let e = ironsmith::execute_combat_damage_step(g, &state, first);
    let mut q = TriggerQueue::new();
    ironsmith::queue_combat_damage_triggers(g, &e, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn count(q: &TriggerQueue, s: ObjectId) -> usize {
    q.entries.iter().filter(|e| e.source == s).count()
}
fn hit(g: &mut GameState, s: ObjectId, x: ObjectId, n: i32) {
    let p = g.current_controller(s).unwrap();
    ironsmith::effects::DealDamageEffect::new(n, ChooseSpec::SpecificObject(x))
        .execute(g, &mut EffectContext::new_default(s, p))
        .unwrap();
}
fn end_combat(g: &mut GameState) {
    g.turn.phase = Phase::NextMain;
    g.turn.step = None;
    g.combat = None;
    g.refresh_continuous_state().unwrap();
}
fn unblocked(c: &Case) {
    let mut g = game();
    let mut x = fighter(&mut g, A, Subtype::Rogue);
    let b = body(&mut g, B);
    set(&mut g, b, 12);
    for _ in 0..4 {
        filler(&mut g, A, T::Land, Zone::Library);
    }
    filler(&mut g, B, T::Land, Zone::Hand);
    let delif = matches!(c.id, 16350 | 16352 | 16353 | 16355);
    let s = if c.id == 26091 {
        spell(&mut g, &c.def, A, vec![]);
        *g.player(A).unwrap().graveyard.last().unwrap()
    } else {
        place(
            &mut g,
            &c.def,
            if matches!(c.id, 13725 | 13726) { B } else { A },
        )
    };
    match c.id {
        11859 | 22837 | 22838 | 22841 => {
            attach(&mut g, s, x);
            if c.id == 22838 {
                let t = place(&mut g, &c.def, A);
                attach(&mut g, t, x);
            }
        }
        14306 | 64506 | 41214 | 41215 | 76673 => {
            x = s;
            give(&mut g, b, S::reach());
            if c.id == 76673 {
                give(&mut g, b, S::shadow());
            }
        }
        13725 | 13726 => g.tap(s),
        _ => {}
    }
    if matches!(c.id, 41215 | 22837) {
        place(&mut g, &named("Questing Beast", "questing-beast"), A);
    }
    let mut ds = vec![x];
    if matches!(c.id, 13725 | 13726) {
        ds.push(body(&mut g, A));
    }
    let q = start(&mut g, &ds);
    assert_eq!(count(&q, s), 0);
    if delif {
        let arm = |h: &mut GameState| {
            if matches!(c.id, 16353 | 16355) {
                fund(h, "2");
            }
            activate(h, s, A, 0, vec![x]);
            resolve(h);
        };
        let mut h = g.clone();
        assert!(block(&mut h, &[]).entries.is_empty());
        arm(&mut h);
        assert!(pending(&mut h).entries.is_empty());
        assert!(h.stack.is_empty());
        hit_queue(&mut h, false);
        assert_eq!(h.player(B).unwrap().life, 17);
        g.turn.step = Some(Step::DeclareAttackers);
        arm(&mut g);
    }
    let mut h = g.clone();
    let blocks = ds
        .iter()
        .map(|&a| (if a == x { b } else { body(&mut h, B) }, a))
        .collect::<Vec<_>>();
    let q = block(&mut h, &blocks);
    assert!(q.entries.is_empty());
    let mut q = block(&mut g, &[]);
    assert_eq!(
        q.entries.len(),
        if c.id == 22838 { 2 } else { 1 },
        "unblocked declaration trigger count"
    );
    let mut dm = Pick(if matches!(c.id, 22837 | 22838 | 22841 | 26091 | 76673) {
        vec![b]
    } else {
        vec![]
    });
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
    if c.id == 14306 {
        g.move_object_by_effect(x, Zone::Graveyard).unwrap();
    }
    if c.id == 62778 {
        spell(
            &mut g,
            &named("Curtain of Light", "curtain-of-light"),
            A,
            vec![Target::Object(x)],
        );
        assert!(is_blocked(g.combat.as_ref().unwrap(), x));
    }
    if c.id == 76673 {
        assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(b)]);
    }
    for _ in 0..g.stack.len() {
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
    }
    match c.id {
        14306 | 64506 => assert_eq!(g.player(B).unwrap().poison_counters, 1),
        13725 | 13726 => {
            assert_eq!(g.player(A).unwrap().hand.len(), 3);
            assert_eq!(g.current_controller(s), Some(A));
            assert!(!g.is_tapped(s));
            assert_eq!(g.player(B).unwrap().life, 20);
        }
        62778 => assert_eq!(g.current_power(x), Some(5)),
        41214 | 41215 => {
            assert_eq!(g.player(B).unwrap().life, 1);
            hit_queue(&mut g, true);
            assert_eq!(g.player(B).unwrap().life, 1);
        }
        _ => {
            match c.id {
                16350 | 16352 => assert_eq!(g.player(A).unwrap().life, 23),
                16353 | 16355 => assert_eq!(g.counter_count(s, CounterType::Cube), 1),
                11859 => assert!(g.player(B).unwrap().hand.is_empty()),
                22837 | 22841 => assert_eq!(g.damage_on(b), 5),
                22838 => assert_eq!(g.damage_on(b), 10),
                26091 => assert_eq!(g.damage_on(b), 3),
                76673 => assert_eq!(g.damage_on(b), 1),
                _ => unreachable!(),
            }
            hit_queue(&mut g, false);
            assert_eq!(g.player(B).unwrap().life, 20);
        }
    }
}
fn window(c: &Case) {
    let mut g = game();
    let a = fighter(&mut g, A, Subtype::Ninja);
    let y = fighter(&mut g, A, Subtype::Ninja);
    let b = body(&mut g, B);
    if c.id == 14873 {
        let s = g.create_object_from_definition(&c.def, A, Zone::Hand);
        fund(&mut g, "1w");
        filler(&mut g, A, T::Land, Zone::Library);
        let ok = |h: &GameState| {
            ironsmith::compute_legal_actions(h, A)
                .unwrap()
                .iter()
                .any(|x| matches!(x,LegalAction::CastSpell{spell_id,..}if *spell_id==s))
        };
        start(&mut g, &[a]);
        g.turn.step = Some(Step::DeclareAttackers);
        assert!(!ok(&g));
        let mut h = g.clone();
        block(&mut h, &[(b, a)]);
        assert!(!ok(&h));
        block(&mut g, &[]);
        assert!(ok(&g));
        end_combat(&mut g);
        assert!(!ok(&g));
        return;
    }
    let s = place(&mut g, &c.def, A);
    if c.id == 42077 {
        give(&mut g, a, S::double_strike());
        start(&mut g, &[a]);
        block(&mut g, &[]);
        for first in [true, false] {
            assert_eq!(count(&hit_queue(&mut g, first), s), 1);
        }
        return;
    }
    let witch = matches!(c.id, 33107..=33109);
    if witch {
        fund(&mut g, "2ub");
    }
    let ids = if witch { vec![a, y, s] } else { vec![a, y] };
    start(&mut g, &ids);
    g.turn.step = Some(Step::DeclareAttackers);
    let ok = |h: &GameState| {
        ironsmith::compute_legal_actions(h, A)
            .unwrap()
            .iter()
            .any(|x| matches!(x,LegalAction::ActivateAbility{source,..}if *source==s))
    };
    if c.id == 28162 {
        assert!(!ok(&g));
    }
    if witch {
        let mut h = g.clone();
        activate(&mut h, s, A, 0, vec![]);
        resolve(&mut h);
        assert_eq!(h.current_power(a), Some(3));
    }
    assert!(!g.object_has_ability(a, &S::lifelink()));
    block(&mut g, &[(b, y)]);
    g.refresh_continuous_state().unwrap();
    match c.id {
        28162 => {
            assert!(ok(&g));
            let mut h = g.clone();
            end_combat(&mut h);
            assert!(!ok(&h));
            activate(&mut g, s, A, 0, vec![a]);
            resolve(&mut g);
            hit_queue(&mut g, false);
            assert_eq!(g.player(B).unwrap().life, 20);
        }
        68256 | 68257 => {
            assert!(g.object_has_ability(a, &S::lifelink()));
            assert!(!g.object_has_ability(y, &S::lifelink()));
            end_combat(&mut g);
            assert!(!g.object_has_ability(a, &S::lifelink()));
        }
        _ => {
            activate(&mut g, s, A, 0, vec![]);
            resolve(&mut g);
            assert_eq!(g.current_power(y), Some(3));
            assert_eq!(g.current_power(s), Some(4));
            assert_eq!(g.current_toughness(a), Some(1));
            end_combat(&mut g);
            assert_eq!(g.current_power(a), Some(4));
        }
    }
}
fn response(c: &Case) {
    let mut g = game();
    let x = body(&mut g, A);
    let y = body(&mut g, A);
    let b = body(&mut g, B);
    let d = body(&mut g, B);
    start(&mut g, &[x, y]);
    block(&mut g, &[(b, x), (d, y)]);
    if c.id == 31305 {
        let v = g.create_object_from_definition(&c.def, A, Zone::Hand);
        let src = g.new_object_id();
        g.push_to_stack(StackEntry::ability(
            src,
            A,
            vec![ironsmith::Effect::new(
                ironsmith::effects::MoveToZoneEffect::new(
                    ChooseSpec::SpecificObject(v),
                    Zone::Battlefield,
                    false,
                ),
            )],
        ));
        resolve(&mut g);
        let mut q = pending(&mut g);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Pick(vec![b])).unwrap();
        resolve(&mut g);
    } else {
        if c.id == 35533 {
            for _ in 0..3 {
                g.create_object_from_definition(
                    &named("Serra Angel", "serra-angel"),
                    A,
                    Zone::Library,
                );
            }
        }
        let mut ts = vec![Target::Object(b)];
        if c.id == 17459 {
            ts.push(Target::Object(d));
        }
        if c.id == 17459 {
            let card = g.create_object_from_definition(&c.def, A, Zone::Hand);
            fund(&mut g, "3rr");
            g.turn.priority_player = Some(A);
            let cast = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==card))
                .expect("Dissension can target two blocking creatures");
            act(&mut g, A, cast, &mut Pick(vec![b, d])).unwrap();
            assert_eq!(g.stack.last().unwrap().targets, ts);
            resolve(&mut g);
        } else {
            spell(&mut g, &c.def, A, ts);
        }
        ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut TriggerQueue::new()).unwrap();
    }
    let co = g.combat.as_ref().unwrap();
    assert!(is_blocked(co, x) && get_blockers(co, x).is_empty());
    hit_queue(&mut g, false);
    assert_eq!(g.player(B).unwrap().life, 20);
}
fn many(c: &Case) {
    let mut g = game();
    let x = body(&mut g, A);
    let y = body(&mut g, A);
    let b = body(&mut g, B);
    let d = body(&mut g, B);
    let s = place(
        &mut g,
        &c.def,
        if matches!(c.id, 13944 | 13946 | 13947 | 36520) {
            B
        } else {
            A
        },
    );
    match c.id {
        5596 => {
            start(&mut g, &[s]);
            let q = block(&mut g, &[(b, s), (d, s)]);
            assert_eq!(stack(&mut g, q, s), 1);
            resolve(&mut g);
            assert_eq!(g.damage_on(b), 1);
            assert_eq!(g.damage_on(d), 1);
        }
        13944 | 13946 | 13947 => {
            let t = place(&mut g, &c.def, B);
            start(&mut g, &[x, y]);
            assert!(!blocks(&g, &[(s, x)]));
            assert!(blocks(&g, &[(s, x), (t, x)]));
            block(&mut g, &[(s, x), (t, y)]);
            g.move_object_by_effect(t, Zone::Exile).unwrap();
            remains(&g, x, s);
        }
        36520 => {
            start(&mut g, &[x, y]);
            assert!(!blocks(&g, &[(s, x), (s, y)]));
            let eq = place(&mut g, &named("Bonesplitter", "bonesplitter"), B);
            attach(&mut g, eq, s);
            block(&mut g, &[(s, x), (s, y)]);
            g.move_object_by_effect(eq, Zone::Exile).unwrap();
            remains(&g, x, s);
            remains(&g, y, s);
        }
        10654 => {
            give(&mut g, x, S::menace());
            start(&mut g, &[x]);
            assert!(blocks(&g, &[(b, x), (d, x)]));
            set(&mut g, x, 4);
            assert_eq!(g.current_power(x), Some(4));
            assert!(!blocks(&g, &[(b, x)]), "menace prohibits a single blocker");
            assert!(
                !blocks(&g, &[(b, x), (d, x)]),
                "Troll prohibits two blockers"
            );
        }
        42009 => {
            start(&mut g, &[x]);
            let mut h = g.clone();
            h.add_counters(x, P, 1).unwrap();
            assert!(!blocks(&h, &[(b, x), (d, x)]));
            block(&mut g, &[(b, x), (d, x)]);
            g.add_counters(x, P, 1).unwrap();
            remains(&g, x, b);
            remains(&g, x, d);
        }
        _ => unreachable!(),
    }
}
fn evasion(c: &Case) {
    let mut g = game();
    let b = body(&mut g, B);
    let a = fighter(
        &mut g,
        A,
        match c.id {
            9023 => Subtype::Detective,
            18570 => Subtype::Squirrel,
            28151 | 35981 => Subtype::Warrior,
            _ => Subtype::Goblin,
        },
    );
    let s = if c.id == 11116 {
        spell(&mut g, &c.faces[1], A, vec![Target::Object(a)]);
        a
    } else {
        place(&mut g, &c.def, A)
    };
    let x = if matches!(
        c.id,
        9023 | 11116 | 18570 | 28151 | 35012 | 35981 | 45883 | 47182 | 55476 | 67807 | 76076
    ) {
        a
    } else {
        s
    };
    let hand = filler(&mut g, A, T::Land, Zone::Hand);
    filler(&mut g, A, T::Land, Zone::Hand);
    match c.id {
        6311 | 40054 | 11116 => set(&mut g, b, 2),
        64253 => {
            fighter(&mut g, A, Subtype::Rogue);
        }
        23138 | 39402 => set(&mut g, x, 3),
        45151 => change(&mut g, b, Modification::AddCardTypes(vec![T::Artifact])),
        45883 | 55476 | 67807 | 76076 => {
            attach(&mut g, s, x);
            if c.id == 45883 {
                change(&mut g, b, Modification::AddCardTypes(vec![T::Artifact]));
            }
            if c.id == 55476 {
                set(&mut g, b, 4);
            }
            if c.id == 67807 {
                set(&mut g, x, 4);
            }
        }
        47182 => change(&mut g, x, Modification::AddCardTypes(vec![T::Artifact])),
        _ => {}
    }
    start(&mut g, &[x]);
    assert!(blocks(&g, &[(b, x)]));
    for late in [false, true] {
        let mut h = g.clone();
        if late {
            block(&mut h, &[(b, x)]);
        }
        match c.id {
            6311 | 11116 | 40054 => set(&mut h, b, 3),
            9023 => attach(&mut h, s, b),
            9839 => {
                h.move_object_by_effect(hand, Zone::Library).unwrap();
            }
            15023 => change(&mut h, b, Modification::AddSubtypes(vec![Subtype::Glimmer])),
            18521 => {
                fund(&mut h, "1b");
                activate(&mut h, s, A, 0, vec![]);
                resolve(&mut h);
                let q = pending(&mut h);
                assert_eq!(stack(&mut h, q, s), 1);
                resolve(&mut h);
            }
            23138 | 38376 | 55476 | 76076 => set(&mut h, b, 2),
            28151 | 35981 => change(&mut h, b, Modification::AddSubtypes(vec![Subtype::Coward])),
            35012 => give(&mut h, b, S::vigilance()),
            39402 => set(&mut h, b, 4),
            45151 | 45883 => change(&mut h, b, Modification::RemoveCardTypes(vec![T::Artifact])),
            45405 => {
                for _ in 0..8 {
                    filler(&mut h, B, T::Land, Zone::Graveyard);
                }
            }
            49645 => {
                assert!(h.set_face_down(b));
            }
            61262 => change(&mut h, b, Modification::AddCardTypes(vec![T::Artifact])),
            67807 => set(&mut h, x, 3),
            _ => {
                fund(
                    &mut h,
                    match c.id {
                        9723 | 47182 => "2",
                        18570 => "3b",
                        32453 => "3rr",
                        37487 => "1",
                        64253 => "",
                        _ => unreachable!(),
                    },
                );
                activate(&mut h, s, A, 0, vec![]);
                resolve(&mut h);
            }
        }
        h.refresh_continuous_state().unwrap();
        if late {
            remains(&h, x, b);
        } else {
            assert!(!blocks(&h, &[(b, x)]));
        }
    }
}
fn timing(c: &Case) {
    let mut g = game();
    let a = body(&mut g, A);
    let b = fighter(&mut g, B, Subtype::Wall);
    if c.id == 481 {
        start(&mut g, &[a]);
        assert!(g.is_tapped(a));
        spell(&mut g, &c.def, A, vec![Target::Object(a)]);
        assert!(!g.is_tapped(a) && g.current_power(a) == Some(5));
        return;
    }
    if matches!(c.id, 17499 | 27746 | 48201) {
        set(&mut g, a, 2);
        give(&mut g, a, S::vigilance());
        if c.id == 17499 {
            spell(&mut g, &c.def, A, vec![Target::Object(a)]);
        } else {
            let s = place(&mut g, &c.def, A);
            activate(&mut g, s, A, 0, vec![a]);
            if c.id == 48201 {
                let mut h = g.clone();
                set(&mut h, a, 4);
                resolve(&mut h);
                start(&mut h, &[a]);
                assert!(blocks(&h, &[(b, a)]));
            }
            resolve(&mut g);
        }
        set(&mut g, a, 4);
        change(&mut g, a, Modification::RemoveAllAbilities);
        start(&mut g, &[a]);
        assert!(!blocks(&g, &[(b, a)]));
        return;
    }
    if c.id == 63517 {
        filler(&mut g, A, T::Land, Zone::Library);
        start(&mut g, &[a]);
        block(&mut g, &[]);
        end_combat(&mut g);
        let src = g.create_object_from_definition(&c.def, A, Zone::Hand);
        fund(&mut g, "1r");
        let spell = ironsmith::compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .find(|x| matches!(x,LegalAction::CastSpell{spell_id,..}if *spell_id==src))
            .unwrap();
        act(&mut g, A, spell, &mut Pick(vec![a])).unwrap();
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
        return;
    }
    if matches!(c.id, 61204 | 76048) {
        let other = body(&mut g, B);
        give(&mut g, b, S::prevent_all_damage_to_self());
        spell(&mut g, &c.def, A, vec![Target::Object(b)]);
        assert_eq!(g.damage_on(b), 0);
        start(&mut g, &[a]);
        assert!(!blocks(&g, &[(b, a)]) && blocks(&g, &[(other, a)]));
        return;
    }
    let instant = c.id == 63516;
    let s = if instant { a } else { place(&mut g, &c.def, A) };
    let x = if matches!(c.id, 24793 | 44310 | 44311) {
        s
    } else {
        a
    };
    if c.id == 24793 {
        give(&mut g, b, S::reach());
    }
    filler(&mut g, A, T::Land, Zone::Library);
    filler(&mut g, A, T::Land, Zone::Hand);
    start(&mut g, &[x]);
    assert!(blocks(&g, &[(b, x)]));
    for late in [false, true] {
        let mut h = g.clone();
        if late {
            block(&mut h, &[(b, x)]);
        } else {
            h.turn.step = Some(Step::DeclareAttackers);
        }
        if instant {
            spell(&mut h, &c.def, A, vec![Target::Object(b)]);
        } else {
            fund(
                &mut h,
                match c.id {
                    23611 => "",
                    24793 => "1r",
                    37930 => "3r",
                    41718 => "2",
                    44310 | 44311 => "r",
                    _ => unreachable!(),
                },
            );
            activate(&mut h, s, A, 0, vec![b]);
            resolve(&mut h);
        }
        h.turn.step = Some(Step::DeclareBlockers);
        if late {
            remains(&h, x, b);
        } else {
            assert!(!blocks(&h, &[(b, x)]));
        }
    }
}
fn wave(c: &Case) {
    let mut g = game();
    let a = body(&mut g, A);
    let x = body(&mut g, B);
    if c.id == 24547 {
        let s = place(&mut g, &c.def, B);
        let y = body(&mut g, A);
        let mut h = g.clone();
        start(&mut h, &[a]);
        assert!(blocks(&h, &[(s, a)]));
        let q = start(&mut g, &[a, y]);
        assert_eq!(stack(&mut g, q, s), 1);
        resolve(&mut g);
        g.move_object_by_effect(y, Zone::Graveyard).unwrap();
        assert!(!blocks(&g, &[(s, a)]));
        return;
    }
    if c.id == 12706 {
        for n in [2, 3] {
            let mut h = g.clone();
            let mut cards = vec![];
            for _ in 0..n {
                cards.push(filler(&mut h, A, T::Artifact, Zone::Battlefield));
            }
            spell(&mut h, &c.def, A, vec![Target::Player(B)]);
            assert_eq!(h.player(B).unwrap().life, 16);
            let mut unchanged = h.clone();
            start(&mut unchanged, &[a]);
            assert_eq!(
                blocks(&unchanged, &[(x, a)]),
                n == 2,
                "unchanged artifact count {n}"
            );
            if n == 2 {
                filler(&mut h, A, T::Artifact, Zone::Battlefield);
            } else {
                h.move_object_by_effect(cards[0], Zone::Exile).unwrap();
            }
            start(&mut h, &[a]);
            assert_eq!(
                blocks(&h, &[(x, a)]),
                n == 2,
                "changed artifact count after resolving with {n}"
            );
        }
        return;
    }
    let limit = if c.id == 65945 {
        let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let mut e = StackEntry::new(id, A);
        e.chosen_modes = Some(vec![2]);
        g.push_to_stack(e);
        resolve(&mut g);
        start(&mut g, &[a]);
        3
    } else {
        let s = place(&mut g, &c.def, A);
        let q = start(&mut g, &[a, s]);
        assert_eq!(stack(&mut g, q, s), 2);
        resolve(&mut g);
        resolve(&mut g);
        1
    };
    let b = body(&mut g, B);
    set(&mut g, b, limit);
    assert!(!blocks(&g, &[(b, a)]));
    set(&mut g, b, limit + 1);
    assert!(blocks(&g, &[(b, a)]));
    block(&mut g, &[(b, a)]);
    set(&mut g, b, limit);
    remains(&g, a, b);
}
fn prevent(c: &Case) {
    let mut g = game();
    let a = fighter(&mut g, A, Subtype::Goblin);
    let b = fighter(&mut g, B, Subtype::Elf);
    if c.id == 34387 {
        place(&mut g, &c.def, A);
        let d = body(&mut g, B);
        let z = body(&mut g, A);
        start(&mut g, &[a]);
        block(&mut g, &[(b, a), (d, a)]);
        hit(&mut g, b, a, 1);
        hit(&mut g, b, z, 1);
        assert_eq!(g.damage_on(z), 1);
        hit_queue(&mut g, false);
        assert_eq!(g.damage_on(a), 0);
        return;
    }
    if matches!(c.id, 13693..=13696) {
        let s = place(&mut g, &c.def, B);
        g.add_counters(s, CounterType::Age, 1).unwrap();
        if c.id == 13694 {
            give(&mut g, a, S::double_strike());
            start(&mut g, &[a]);
            block(&mut g, &[]);
            hit_queue(&mut g, true);
            assert_eq!(g.player(B).unwrap().life, 18);
            hit_queue(&mut g, false);
            assert_eq!(g.player(B).unwrap().life, 16);
        } else if c.id == 13695 {
            give(&mut g, a, S::trample());
            set(&mut g, a, 6);
            start(&mut g, &[a]);
            block(&mut g, &[(b, a)]);
            hit_queue(&mut g, false);
            assert_eq!(g.damage_on(b) as i32 + 20 - g.player(B).unwrap().life, 5);
        } else {
            let x = body(&mut g, A);
            let y = body(&mut g, A);
            start(&mut g, &[a, x, y]);
            block(&mut g, &[(b, a)]);
            hit_queue(&mut g, false);
            assert_eq!(g.player(B).unwrap().life, 16);
            assert_eq!(g.damage_on(b), 2);
            assert_eq!(g.damage_on(a), 3);
        }
        return;
    }
    let targets = match c.id {
        6810 | 20651 => vec![Target::Player(A)],
        60913 => vec![Target::Object(a)],
        _ => vec![],
    };
    if c.id == 75431 {
        set(&mut g, b, 4);
    }
    spell(&mut g, &c.def, B, targets);
    let life = g.player(B).unwrap().life;
    if c.id == 20651 {
        let mut h = g.clone();
        start(&mut h, &[a]);
        block(&mut h, &[]);
        hit_queue(&mut h, false);
        assert_eq!(
            h.player(B).unwrap().life,
            life,
            "Fissure on existing attacker"
        );
    }
    let x = body(&mut g, A);
    match c.id {
        31827 => change(&mut g, a, Modification::SetColors(ColorSet::GREEN)),
        33295 => change(&mut g, a, Modification::AddCardTypes(vec![T::Enchantment])),
        43531 | 43532 => change(&mut g, a, Modification::AddSubtypes(vec![Subtype::Wolf])),
        65330 => give(&mut g, a, S::trample()),
        73093 => set(&mut g, a, 5),
        75431 => set(&mut g, b, 3),
        6922 | 60913 => {
            hit(&mut g, a, b, 1);
            assert_eq!(g.damage_on(b), 0);
        }
        _ => {}
    }
    let w = pw(&mut g, B);
    let y = body(&mut g, A);
    let loyalty = g.counter_count(w, CounterType::Loyalty);
    attack(
        &mut g,
        &[
            (a, At::Player(B)),
            (x, At::Player(B)),
            (y, At::Planeswalker(w)),
        ],
    );
    block(&mut g, &[(b, a)]);
    hit_queue(&mut g, false);
    let player = matches!(c.id, 6922 | 60913);
    let walker = matches!(c.id, 6922 | 60913 | 18746 | 54128);
    assert_eq!(g.player(B).unwrap().life, life - if player { 3 } else { 0 });
    assert_eq!(
        g.counter_count(w, CounterType::Loyalty),
        loyalty - if walker { 3 } else { 0 }
    );
    let from_blocker = matches!(c.id, 18746 | 20651 | 29898 | 54128 | 60913 | 75431);
    assert_eq!(g.damage_on(a), if from_blocker { 3 } else { 0 });
    assert_eq!(
        g.damage_on(b),
        match c.id {
            18746 | 31827 | 33295 | 43531 | 43532 | 54128 | 65330 => 3,
            73093 => 5,
            _ => 0,
        }
    );
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "unblocked" => unblocked(c),
        "window" => window(c),
        "response" => response(c),
        "many" => many(c),
        "evasion" => evasion(c),
        "timing" => timing(c),
        "wave" => wave(c),
        "prevent" => prevent(c),
        _ => unreachable!(),
    }
}
