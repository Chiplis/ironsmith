//! Announce real loyalty activations and separate their costs from their effects.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, AttackerInfo, ChooseSpec, CombatState,
    DecisionMaker, Effect, LegalAction, StackEntry, Step, Subtype, Target, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, PartitionContext, SelectObjectsContext, SelectOptionsContext,
        TargetsContext,
    },
    game_loop::{
        generate_and_queue_step_triggers, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::ObjectKind,
    rules::state_based::apply_state_based_actions_with,
};
const BF: Zone = Zone::Battlefield;
const P: CounterType = CounterType::PlusOnePlusOne;
const L: CounterType = CounterType::Loyalty;
const C: PlayerId = PlayerId(2);
#[derive(Default)]
struct Pick {
    ts: Vec<Target>,
    choice: Option<ObjectId>,
    seen: Vec<PlayerId>,
    last: bool,
    split: bool,
    watch: Option<ObjectId>,
    max_exiled: usize,
    watch_hand: Option<ObjectId>,
    later_choice: Option<ObjectId>,
    cast_all: bool,
}
impl Pick {
    fn targets(ts: Vec<Target>) -> Self {
        Self {
            ts,
            ..Self::default()
        }
    }
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
        self.max_exiled = self.max_exiled.max(g.exile.len());
        if self.split && c.player == A {
            self.seen.push(c.player);
            return self.last && c.can_accept;
        }
        c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.max_exiled = self.max_exiled.max(g.exile.len());
        self.seen.push(c.player);
        if let Some(first) = self.watch_hand {
            assert_eq!(g.player(A).unwrap().hand.len(), 1, "Bolas draws first");
            assert!(
                g.player(B).unwrap().hand.contains(&first),
                "first choice must remain in hand until all opponents have chosen"
            );
        }
        if c.player == C
            && let Some(id) = self.later_choice
        {
            assert!(c.candidates.iter().any(|v| v.legal && v.id == id));
            return vec![id];
        }
        if c.player == C
            && let Some(watched) = self.watch
        {
            assert!(
                g.battlefield.contains(&watched),
                "earlier opponent sacrificed before all choices"
            );
        }
        if let Some(id) = self.choice
            && c.candidates.iter().any(|v| v.legal && v.id == id)
        {
            return vec![id];
        }
        if self.split && c.player == B {
            return vec![];
        }
        if c.min > 1 {
            return First.decide_objects(g, c);
        }
        c.candidates
            .iter()
            .filter(|v| v.legal)
            .take(if self.cast_all {
                c.max.unwrap_or(usize::MAX)
            } else {
                1
            })
            .map(|v| v.id)
            .collect()
    }
    fn decide_partition(&mut self, _: &GameState, c: &PartitionContext) -> Vec<ObjectId> {
        self.seen.push(c.player);
        vec![]
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        for t in &self.ts {
            assert!(
                c.requirements.iter().any(|r| r.legal_targets.contains(t)),
                "missing {t:?}"
            );
        }
        self.ts.clone()
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        self.max_exiled = self.max_exiled.max(g.exile.len());
        self.seen.push(c.player);
        let mut opts = c
            .options
            .iter()
            .filter(|v| v.legal)
            .map(|v| v.index)
            .collect::<Vec<_>>();
        if self.last {
            opts.reverse();
        }
        opts.truncate(c.min.max(1));
        opts
    }
}
fn named(n: &str) -> CardDefinition {
    let slug = n
        .to_lowercase()
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    subject(&json!({"route":slug,"faces":[n]})).remove(0)
}
fn add(g: &mut GameState, n: &str, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(&named(n), p, z)
}
fn fill(g: &mut GameState, p: PlayerId, n: usize) {
    let d = named("Forest");
    for _ in 0..n {
        g.create_object_from_definition(&d, p, Zone::Library);
    }
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn setup(c: &Case) -> (GameState, ObjectId) {
    let mut g = game();
    let x = g.create_object_from_definition(&c.def, A, BF);
    (g, x)
}
fn resolve(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn pop(g: &mut GameState) {
    resolve(g, &mut Pick::default())
}
fn drain(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn queue(g: &mut GameState, t: Vec<Target>) {
    let mut q = drain(g);
    put_triggers_on_stack_with_dm(g, &mut q, &mut Pick::targets(t)).unwrap();
}
fn actions(g: &GameState) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g, A).unwrap()
}
fn indexes(g: &GameState, x: ObjectId) -> Vec<usize> {
    g.current_abilities(x)
        .unwrap()
        .iter()
        .enumerate()
        .filter_map(|(i, a)| {
            matches!(&a.kind,AbilityKind::Activated(t)if t.is_loyalty_ability()).then_some(i)
        })
        .collect()
}
fn offered(g: &GameState, x: ObjectId) -> Vec<LegalAction> {
    let ix = indexes(g, x);
    actions(g).into_iter().filter(|a|matches!(a,LegalAction::ActivateAbility{source,ability_index} if *source==x&&ix.contains(ability_index))).collect()
}
fn activate(g: &mut GameState, x: ObjectId, n: usize, ts: Vec<Target>) {
    g.turn.priority_player = Some(A);
    let i = indexes(g, x)[n];
    let a = offered(g, x)
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{ability_index,..}if *ability_index==i))
        .unwrap_or_else(|| panic!("loyalty mode {n} on {:?} unavailable", g.current_name(x)));
    act(g, A, a, &mut Pick::targets(ts.clone())).unwrap();
    let e = g
        .stack
        .iter()
        .find(|e| e.object_id == x && e.ability_index == Some(i))
        .expect("activation on stack");
    assert_eq!(e.targets, ts);
}
fn use_mode(g: &mut GameState, x: ObjectId, n: usize, ts: Vec<Target>) {
    activate(g, x, n, ts);
    pop(g)
}
fn hit(g: &mut GameState, x: ObjectId, p: PlayerId, t: ChooseSpec, n: i32) {
    g.push_to_stack(StackEntry::ability(x, p, vec![Effect::deal_damage(n, t)]));
    pop(g);
}
fn leave(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, Zone::Graveyard).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn sba(g: &mut GameState) {
    apply_state_based_actions_with(g, &mut First).unwrap();
}
fn cast(g: &mut GameState, n: &str, cost: &str, ts: Vec<Target>) {
    let h = add(g, n, A, Zone::Hand);
    fund(g, cost);
    g.turn.priority_player = Some(A);
    let a = actions(g)
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==h))
        .unwrap();
    act(g, A, a, &mut Pick::targets(ts)).unwrap();
    queue(g, vec![]);
}
fn emblem(g: &mut GameState, x: ObjectId, ts: Vec<Target>) {
    g.add_counters(x, L, 8).unwrap();
    use_mode(g, x, 2, ts);
    assert!(
        g.command_zone
            .iter()
            .any(|&z| g.object(z).unwrap().kind == ObjectKind::Emblem)
    );
    leave(g, x);
}
fn bolas(c: &Case) {
    if matches!(c.id, 45153 | 45156) {
        let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
        g.turn.turn_number = 2;
        g.turn.active_player = A;
        g.turn.phase = Phase::FirstMain;
        g.turn.step = None;
        g.turn.priority_player = Some(A);
        let x = g.create_object_from_definition(&c.def, A, BF);
        fill(&mut g, A, 1);
        let y = add(&mut g, "Forest", B, Zone::Hand);
        let z = add(&mut g, "Island", C, BF);
        if c.id == 45153 {
            // A single legal option would be selected automatically.
            add(&mut g, "Mountain", B, Zone::Hand);
            add(&mut g, "Forest", C, BF);
        }
        if c.id == 45156 {
            let crawler = add(&mut g, "Psychosis Crawler", A, BF);
            g.add_counters(crawler, P, 1).unwrap();
        }
        activate(&mut g, x, 0, vec![]);
        let mut dm = Pick {
            choice: Some(y),
            watch_hand: (c.id == 45153).then_some(y),
            later_choice: (c.id == 45153).then_some(z),
            ..Default::default()
        };
        resolve(&mut g, &mut dm);
        assert_eq!(g.players[0].hand.len(), 1);
        assert!(!g.players[1].hand.contains(&y) && !g.battlefield.contains(&z));
        assert_eq!(g.exile.len(), 2);
        if c.id == 45156 {
            assert_eq!(life(&g, B), 20);
            queue(&mut g, vec![]);
            pop(&mut g);
            assert_eq!((life(&g, B), life(&g, C)), (19, 19));
        } else {
            dm.seen.dedup();
            assert_eq!(dm.seen, [B, C]);
        }
        return;
    }
    let (mut g, x) = setup(c);
    let own = indexes(&g, x).len();
    assert_eq!(own, 3);
    let y = add(&mut g, "Sarkhan the Mad", B, BF);
    g.refresh_continuous_state().unwrap();
    assert_eq!(indexes(&g, x).len(), own + 3);
    assert_eq!(indexes(&g, y).len(), 3);
    let z = add(&mut g, "Chandra, Fire Artisan", A, BF);
    g.refresh_continuous_state().unwrap();
    assert_eq!(indexes(&g, x).len(), own + 5);
    assert!(
        !g.current_abilities(x)
            .unwrap()
            .iter()
            .any(|a| matches!(&a.kind, AbilityKind::Triggered(_)))
    );
    if c.id == 45158 {
        let n = g.current_abilities(x).unwrap().len();
        add(&mut g, "Teferi, Time Raveler", B, BF);
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.current_abilities(x).unwrap().len(), n + 2);
    }
    let before = g.counter_count(x, L);
    let donor = g.counter_count(y, L);
    add(&mut g, "Runeclaw Bear", A, Zone::Library);
    use_mode(&mut g, x, own, vec![]);
    assert_eq!(g.counter_count(x, L), before - 2);
    assert_eq!(g.counter_count(y, L), donor);
    g.turn.priority_player = Some(A);
    assert!(offered(&g, x).is_empty());
    assert!(!offered(&g, z).is_empty());
    leave(&mut g, y);
    assert_eq!(indexes(&g, x).len(), if c.id == 45158 { 7 } else { 5 });
}
fn kenrith(c: &Case) {
    let (mut g, x) = setup(c);
    let will = c.name == "Will Kenrith";
    let twice = matches!(c.id, 55015 | 75303);
    emblem(&mut g, x, vec![Target::Player(A)]);
    if twice && will {
        let y = g.create_object_from_definition(&c.def, A, BF);
        emblem(&mut g, y, vec![Target::Player(A)]);
    } else if twice {
        // A's existing Rowan emblem copies A's activations. Have B give A
        // the second emblem so there are exactly two and no pending copies.
        let y = g.create_object_from_definition(&c.def, B, BF);
        g.add_counters(y, L, 8).unwrap();
        g.turn.active_player = B;
        g.turn.priority_player = Some(B);
        let last = indexes(&g, y)[2];
        let action = ironsmith::compute_legal_actions(&g,B).unwrap().into_iter()
            .find(|a|matches!(a, LegalAction::ActivateAbility{source,ability_index} if *source==y && *ability_index==last)).unwrap();
        act(
            &mut g,
            B,
            action,
            &mut Pick::targets(vec![Target::Player(A)]),
        )
        .unwrap();
        pop(&mut g);
        leave(&mut g, y);
        g.turn.active_player = A;
        g.turn.priority_player = Some(A);
        assert!(g.stack.is_empty());
        assert_eq!(
            g.command_zone
                .iter()
                .filter(|&&z| g.object(z).unwrap().kind == ObjectKind::Emblem)
                .count(),
            2
        );
    }
    fill(&mut g, A, 10);
    if will {
        cast(&mut g, "Divination", "2u", vec![]);
    } else {
        let mana = add(&mut g, "Sol Ring", A, BF);
        let a = actions(&g)
            .into_iter()
            .find(|a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==mana))
            .unwrap();
        act(&mut g, A, a, &mut First).unwrap();
        queue(&mut g, vec![]);
        assert!(g.stack.is_empty());
        let tome = add(&mut g, "Jayemdae Tome", A, BF);
        fund(&mut g, "2");
        let a = actions(&g)
            .into_iter()
            .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==tome))
            .unwrap();
        act(&mut g, A, a, &mut First).unwrap();
        queue(&mut g, vec![]);
    }
    let copies = 1 + usize::from(twice);
    assert_eq!(g.stack.len(), copies + 1);
    let original = g.stack[0].target_id();
    let counter = matches!(c.id, 55021 | 75307);
    if counter {
        let t = add(
            &mut g,
            if will { "Counterspell" } else { "Stifle" },
            B,
            Zone::Stack,
        );
        g.push_to_stack(StackEntry::new(t, B).with_targets(vec![Target::Object(original)]));
        pop(&mut g);
        assert_eq!(g.stack.len(), copies);
    }
    let size = if will { 2 } else { 1 };
    for i in 0..copies {
        pop(&mut g);
        queue(&mut g, vec![]);
        assert_eq!(g.stack.len(), copies - i + usize::from(!counter));
        assert_eq!(g.stack.last().unwrap().controller, A);
        pop(&mut g);
        assert_eq!(g.players[0].hand.len(), (i + 1) * size);
    }
    if !counter {
        assert_eq!(g.stack.last().unwrap().target_id(), original);
        pop(&mut g);
    }
    assert_eq!(
        g.players[0].hand.len(),
        (copies + usize::from(!counter)) * size
    );
    assert!(g.stack.is_empty());
}
fn jace(c: &Case) {
    let (mut g, x) = setup(c);
    if c.id == 34776 {
        use_mode(&mut g, x, 0, vec![]);
        g.next_turn();
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        g.mark_combat_phase_started();
        let mut q = TriggerQueue::new();
        let mut combat = CombatState::default();
        let a = add(&mut g, "Runeclaw Bear", B, BF);
        let b = add(&mut g, "Runeclaw Bear", B, BF);
        let witness = add(&mut g, "Runeclaw Bear", B, BF);
        for id in [a, b, witness] {
            g.remove_summoning_sickness(id);
        }
        ironsmith::apply_attacker_declarations(
            &mut g,
            &mut combat,
            &mut q,
            &[
                AttackerDeclaration {
                    creature: a,
                    target: AttackTarget::Player(A),
                },
                AttackerDeclaration {
                    creature: b,
                    target: AttackTarget::Planeswalker(x),
                },
            ],
        )
        .unwrap();
        g.combat = Some(combat);
        assert_eq!(q.entries.len(), 2);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        pop(&mut g);
        pop(&mut g);
        for id in [a, b] {
            assert_eq!(g.current_power(id), Some(1));
        }
        assert_eq!(g.current_power(witness), Some(2));
        return;
    }
    if matches!(c.id, 34777 | 34781) {
        fill(&mut g, A, 3);
        add(&mut g, "Leyline of Sanctity", B, BF);
        activate(&mut g, x, 1, vec![]);
        let mut outcomes = vec![];
        for last in [false, true] {
            let mut h = g.clone();
            let mut dm = Pick {
                split: true,
                last,
                ..Default::default()
            };
            resolve(&mut h, &mut dm);
            assert!(dm.seen.contains(&B));
            assert!(dm.seen.contains(&A));
            assert_eq!(h.players[0].hand.len() + h.players[0].library.len(), 3);
            outcomes.push(h.players[0].hand.len());
        }
        outcomes.sort();
        assert_eq!(outcomes, [0, 3]);
        return;
    }
    g.add_counters(x, L, 8).unwrap();
    let n = match c.id {
        34774 => "Murder",
        34778 => "Savage Beating",
        _ => "Runeclaw Bear",
    };
    let a = add(&mut g, n, A, Zone::Library);
    let key = g.object(a).unwrap().stable_id;
    add(&mut g, "Llanowar Elves", B, Zone::Library);
    activate(&mut g, x, 2, vec![]);
    let mut dm = Pick {
        cast_all: true,
        ..Default::default()
    };
    resolve(&mut g, &mut dm);
    if c.id == 34779 {
        assert_eq!(
            dm.max_exiled, 2,
            "both libraries searched before the first cast decision"
        );
    }
    assert!(g.players[0].library.is_empty() && g.players[1].library.is_empty());
    assert_eq!(
        g.stack.len(),
        if matches!(c.id, 34774 | 34778) { 1 } else { 2 }
    );
    if matches!(c.id, 34774 | 34778) {
        let id = g.find_object_by_stable_id(key).unwrap();
        assert!(g.exile.contains(&id));
        pop(&mut g);
        fund(&mut g, if c.id == 34774 { "1bb" } else { "3rr" });
        assert!(
            !actions(&g)
                .iter()
                .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        );
    } else {
        let first = g.object(g.stack[0].object_id).unwrap().stable_id;
        let last = g.object(g.stack[1].object_id).unwrap().stable_id;
        assert_ne!(first, last);
        assert!(g.stack.iter().all(|e| e.controller == A));
        pop(&mut g);
        assert!(
            g.battlefield
                .contains(&g.find_object_by_stable_id(last).unwrap())
        );
        assert_eq!(g.stack.len(), 1);
        pop(&mut g);
        assert!(
            g.battlefield
                .contains(&g.find_object_by_stable_id(first).unwrap())
        );
    }
}
fn ajani(c: &Case) {
    let mut g = if c.id == 1344 {
        let mut game = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
        game.turn.active_player = A;
        game.turn.priority_player = Some(A);
        game.turn.turn_number = 2;
        game.turn.phase = Phase::FirstMain;
        game.turn.step = None;
        game
    } else {
        game()
    };
    for f in &c.faces {
        g.register_linked_face_definition(f);
    }
    let x = g.create_object_from_definition(c.faces.last().unwrap(), A, BF);
    assert_eq!(indexes(&g, x).len(), 3);
    if c.id == 1345 {
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::EndCombat);
        assert!(offered(&g, x).is_empty());
        g.turn.phase = Phase::NextMain;
        g.turn.step = None;
        g.push_to_stack(StackEntry::ability(x, A, vec![Effect::gain_life(1)]));
        assert!(offered(&g, x).is_empty());
        pop(&mut g);
        activate(&mut g, x, 0, vec![]);
        return;
    }
    if matches!(c.id, 1338 | 1346) {
        for &mode in if c.id == 1346 {
            &[0, 1][..]
        } else {
            &[0, 1, 2, 3][..]
        } {
            let mut h = g.clone();
            if mode > 0 {
                add(&mut h, "Raging Goblin", A, BF);
            }
            if mode >= 2 {
                add(
                    &mut h,
                    if mode == 2 {
                        "Doubling Season"
                    } else {
                        "Divine Visitation"
                    },
                    A,
                    BF,
                );
            }
            use_mode(&mut h, x, 1, vec![]);
            let q = drain(&mut h);
            let n = match mode {
                1 => 1,
                2 => 2,
                _ => 0,
            };
            let cats = h
                .battlefield
                .iter()
                .filter(|&&id| h.current_has_subtype(id, Subtype::Cat) && h.current_is_creature(id))
                .count();
            assert_eq!(
                cats,
                match mode {
                    2 => 2,
                    3 => 0,
                    _ => 1,
                }
            );
            assert_eq!(
                q.entries.iter().filter(|e| e.source == x).count(),
                n,
                "replacement mode {mode}, {cats} Cats"
            );
            if mode == 1 {
                queue_existing(&mut h, q, vec![Target::Player(B)]);
                assert_eq!(life(&h, B), 20);
                if c.id == 1346 {
                    assert_eq!(h.stack.last().unwrap().targets, vec![Target::Player(B)]);
                    let response = add(&mut h, "Lightning Bolt", A, Zone::Hand);
                    h.turn.priority_player = Some(A);
                    fund(&mut h, "r");
                    assert!(actions(&h).iter().any(
                        |a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==response)
                    ));
                }
                pop(&mut h);
                assert_eq!(life(&h, B), 18);
            }
        }
        return;
    }
    g.add_counters(x, L, 5).unwrap();
    let mixed = add(&mut g, "Ornithopter", B, BF);
    let artifact = add(&mut g, "Sol Ring", B, BF);
    let body = add(&mut g, "Runeclaw Bear", B, BF);
    let land = add(&mut g, "Darksteel Citadel", B, BF);
    let other = add(&mut g, "Dryad Arbor", B, BF);
    let unwant = add(&mut g, "Llanowar Elves", B, BF);
    if c.id == 1344 {
        add(&mut g, "Runeclaw Bear", C, BF);
        add(&mut g, "Llanowar Elves", C, BF);
    }
    activate(&mut g, x, 2, vec![]);
    let mut dm = Pick {
        choice: Some(mixed),
        watch: Some(unwant),
        ..Default::default()
    };
    resolve(&mut g, &mut dm);
    assert!(
        g.battlefield.contains(&land)
            && g.battlefield.contains(&other)
            && g.battlefield.contains(&mixed)
    );
    for id in [artifact, body, unwant] {
        assert!(!g.battlefield.contains(&id));
    }
    assert_eq!(g.players[1].graveyard.len(), 3);
    if c.id == 1344 {
        dm.seen.dedup();
        assert_eq!(dm.seen, [B, C]);
        assert_eq!(g.players[2].graveyard.len(), 1);
    }
}
fn queue_existing(g: &mut GameState, mut q: TriggerQueue, ts: Vec<Target>) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut Pick::targets(ts)).unwrap();
}
fn steadfast(c: &Case) {
    let (mut g, x) = setup(c);
    let y = add(&mut g, "Gideon Blackblade", A, BF);
    let start = g.counter_count(x, L);
    if c.id == 1297 {
        use_mode(&mut g, x, 0, vec![]);
        assert_eq!(g.counter_count(x, L), start + 1);
        return;
    }
    if c.id == 1294 {
        let old = g.counter_count(y, L);
        assert!(g.current_is_creature(y));
        use_mode(&mut g, x, 1, vec![]);
        assert_eq!(g.counter_count(y, L), old + 1);
        assert_eq!(g.counter_count(y, P), 1);
        assert_eq!(g.counter_count(x, L), start - 2);
        return;
    }
    emblem(&mut g, x, vec![]);
    g.next_turn();
    let mut state = CombatState::default();
    for _ in 0..2 {
        let a = add(&mut g, "Centaur Courser", B, BF);
        state.attackers.push(AttackerInfo {
            creature: a,
            target: AttackTarget::Player(A),
        });
    }
    ironsmith::execute_combat_damage_step(&mut g, &state, false);
    assert_eq!(life(&g, A), 18);
    for p in [A, B] {
        let source = add(&mut g, "Runeclaw Bear", p, BF);
        let n = g.counter_count(y, L);
        hit(&mut g, source, p, ChooseSpec::SpecificObject(y), 3);
        assert_eq!(g.counter_count(y, L), n - 1);
    }
}
fn kiora(c: &Case) {
    let (mut g, x) = setup(c);
    if matches!(c.id, 36956 | 36958) {
        let v = add(
            &mut g,
            if c.id == 36956 {
                "Forest"
            } else {
                "Runeclaw Bear"
            },
            B,
            BF,
        );
        use_mode(&mut g, x, 0, vec![Target::Object(v)]);
        g.set_current_controller(v, A).unwrap();
        hit(&mut g, v, A, ChooseSpec::SpecificPlayer(B), 3);
        assert_eq!(life(&g, B), 20);
        if c.id == 36958 {
            let z = add(&mut g, "Runeclaw Bear", B, BF);
            hit(&mut g, z, B, ChooseSpec::SpecificObject(v), 2);
            assert_eq!(g.damage_on(v), 0);
        }
        return;
    }
    fill(&mut g, A, 1);
    let n = if c.id == 36959 {
        add(&mut g, "Rites of Flourishing", A, BF);
        3
    } else {
        2
    };
    activate(&mut g, x, 1, vec![]);
    if c.id == 36955 {
        leave(&mut g, x);
    }
    pop(&mut g);
    for i in 0..=n {
        let id = add(&mut g, "Forest", A, Zone::Hand);
        let a = LegalAction::PlayLand { land_id: id };
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::EndCombat);
        assert!(!actions(&g).contains(&a));
        g.turn.phase = Phase::NextMain;
        g.turn.step = None;
        assert_eq!(actions(&g).contains(&a), i < n);
        if i < n {
            act(&mut g, A, a, &mut First).unwrap();
        }
    }
}
fn sarkhan(c: &Case) {
    let (mut g, x) = setup(c);
    let start = g.counter_count(x, L);
    match c.id {
        56146 => {
            add(&mut g, "Runeclaw Bear", B, BF);
            add(&mut g, "Forest", A, Zone::Library);
            assert_eq!(indexes(&g, x).len(), 3);
            for (mode, ts, loss) in [
                (0, vec![], 0),
                (1, vec![Target::Object(*g.battlefield.last().unwrap())], 2),
                (2, vec![Target::Player(B)], 4),
            ] {
                let mut h = g.clone();
                use_mode(&mut h, x, mode, ts);
                assert_eq!(h.counter_count(x, L), start - loss);
            }
        }
        56141 | 56142 => {
            let v = add(&mut g, "Runeclaw Bear", B, BF);
            if c.id == 56141 {
                add(&mut g, "Tajuru Preserver", B, BF);
            }
            activate(&mut g, x, 1, vec![Target::Object(v)]);
            if c.id == 56142 {
                leave(&mut g, v);
            }
            pop(&mut g);
            assert_eq!(g.battlefield.contains(&v), c.id == 56141);
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&id| g.current_has_subtype(id, Subtype::Dragon)
                        && g.current_controller(id) == Some(B)
                        && g.current_power(id) == Some(5))
                    .count(),
                usize::from(c.id == 56141)
            );
        }
        56147 => {
            for _ in 0..2 {
                add(&mut g, "Shivan Dragon", A, BF);
            }
            add(&mut g, "Shivan Dragon", B, BF);
            use_mode(&mut g, x, 2, vec![Target::Player(B)]);
            assert_eq!(life(&g, B), 10);
        }
        _ => {
            if c.id == 56145 {
                let s = add(&mut g, "Safe Passage", A, Zone::Stack);
                g.push_to_stack(StackEntry::new(s, A));
                pop(&mut g);
            }
            add(&mut g, "Runeclaw Bear", A, Zone::Library);
            activate(&mut g, x, 0, vec![]);
            assert_eq!(g.counter_count(x, L), start);
            assert!(g.players[0].hand.is_empty());
            pop(&mut g);
            assert_eq!(g.counter_count(x, L), start - 2);
            assert_eq!(life(&g, A), 20);
            assert_eq!(g.players[0].hand.len(), 1);
        }
    }
}
fn grist(c: &Case) {
    let (mut g, x) = setup(c);
    match c.id {
        28928 => {
            assert!(!g.current_is_creature(x));
            assert!(g.current_has_card_type(x, CardType::Planeswalker));
            for z in [
                Zone::Hand,
                Zone::Stack,
                Zone::Exile,
                Zone::Graveyard,
                Zone::Library,
            ] {
                let v = g.create_object_from_definition(&c.def, A, z);
                assert!(
                    g.current_has_card_type(v, CardType::Creature)
                        && g.current_has_card_type(v, CardType::Planeswalker)
                );
                assert!(
                    g.current_has_subtype(v, Subtype::Insect)
                        && g.current_has_subtype(v, Subtype::Grist)
                );
                assert_eq!(
                    (g.current_power(v), g.current_toughness(v)),
                    (Some(1), Some(1))
                );
            }
        }
        28929 => {
            let n = g.counter_count(x, L);
            g.add_counters(x, L, 5 - n).unwrap();
            activate(&mut g, x, 2, vec![]);
            sba(&mut g);
            assert!(!g.battlefield.contains(&x));
            add(&mut g, "Forest", A, Zone::Graveyard);
            add(&mut g, "Runeclaw Bear", A, Zone::Graveyard);
            pop(&mut g);
            assert_eq!(life(&g, B), 18);
        }
        28930 => {
            let v = creature(&mut g, "Sacrifice", 1, 1);
            let other = add(&mut g, "Runeclaw Bear", B, BF);
            activate(&mut g, x, 1, vec![]);
            leave(&mut g, x);
            pop(&mut g);
            assert!(!g.battlefield.contains(&v) && g.battlefield.contains(&other));
            queue(&mut g, vec![Target::Object(other)]);
            pop(&mut g);
            assert!(!g.battlefield.contains(&other));
        }
        28932 => {
            fill(&mut g, A, 1);
            add(&mut g, "Deadly Insect", A, Zone::Library);
            activate(&mut g, x, 0, vec![]);
            leave(&mut g, x);
            pop(&mut g);
            assert!(g.players[0].library.is_empty());
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&id| g.current_has_subtype(id, Subtype::Insect))
                    .count(),
                2
            );
        }
        _ => unreachable!(),
    }
}
fn pyromaster(c: &Case) {
    let (mut g, x) = setup(c);
    let v = add(&mut g, "Runeclaw Bear", B, BF);
    let w = add(&mut g, "Runeclaw Bear", A, BF);
    let can = |g: &GameState| ironsmith::can_block(g.object(w).unwrap(), g.object(v).unwrap(), g);
    assert!(can(&g));
    if c.id == 10863 {
        use_mode(&mut g, x, 0, vec![Target::Player(B)]);
        assert_eq!(life(&g, B), 19);
        assert_eq!(g.damage_on(v), 0);
        assert!(can(&g));
    } else {
        let z = add(&mut g, "Safe Passage", B, Zone::Stack);
        g.push_to_stack(StackEntry::new(z, B));
        pop(&mut g);
        use_mode(&mut g, x, 0, vec![Target::Player(B), Target::Object(v)]);
        assert_eq!(g.damage_on(v), 0);
        assert_eq!(life(&g, B), 20);
        assert!(!can(&g));
    }
}
fn ablaze(c: &Case) {
    for card in [None, Some("Forest"), Some("Lightning Bolt")] {
        let (mut g, x) = setup(c);
        if c.id == 10752 {
            fill(&mut g, A, 3);
            fill(&mut g, B, 3);
            add(&mut g, "Island", B, Zone::Hand);
            use_mode(&mut g, x, 1, vec![]);
            for p in [A, B] {
                assert_eq!(g.player(p).unwrap().hand.len(), 3);
            }
            assert_eq!(g.players[1].graveyard.len(), 1);
            return;
        }
        if let Some(n) = card {
            add(&mut g, n, A, Zone::Hand);
        }
        activate(&mut g, x, 0, vec![Target::Player(B)]);
        assert_eq!(g.players[0].hand.len(), usize::from(card.is_some()));
        pop(&mut g);
        assert_eq!(g.players[0].graveyard.len(), usize::from(card.is_some()));
        assert_eq!(
            life(&g, B),
            if card == Some("Lightning Bolt") {
                16
            } else {
                20
            }
        );
    }
}
fn inferno(c: &Case) {
    let mut g = game();
    let n = if c.id == 10785 { 2 } else { 1 };
    for _ in 0..n {
        let x = g.create_object_from_definition(&c.def, A, BF);
        use_mode(&mut g, x, 0, vec![]);
        leave(&mut g, x);
    }
    assert_eq!(g.command_zone.len(), n);
    for &e in &g.command_zone {
        let o = g.object(e).unwrap();
        assert_eq!(o.kind, ObjectKind::Emblem);
        assert_eq!(o.owner, B);
        assert!(!g.battlefield.contains(&e));
    }
    for player in [A, B] {
        if player == B {
            g.next_turn();
        }
        g.turn.phase = Phase::Beginning;
        g.turn.step = Some(Step::Upkeep);
        let mut q = TriggerQueue::new();
        generate_and_queue_step_triggers(&mut g, &mut q);
        assert_eq!(q.entries.len(), if player == A { 0 } else { n });
        queue_existing(&mut g, q, vec![]);
        if player == B {
            for _ in 0..n {
                pop(&mut g);
            }
        }
    }
    assert_eq!(life(&g, B), 20 - n as i32);
    assert_eq!(life(&g, A), 20);
}
fn artisan(c: &Case) {
    let (mut g, x) = setup(c);
    let n = g.counter_count(x, L);
    if c.id == 10801 {
        let mut gone = g.clone();
        leave(&mut gone, x);
        assert!(drain(&mut gone).entries.is_empty());
        let mut paid = g.clone();
        paid.add_counters(x, L, 7).unwrap();
        let i = indexes(&paid, x)[1];
        let action = offered(&paid, x)
            .into_iter()
            .find(
                |a| matches!(a,LegalAction::ActivateAbility{ability_index,..}if *ability_index==i),
            )
            .unwrap();
        act(
            &mut paid,
            A,
            action,
            &mut Pick::targets(vec![Target::Player(B)]),
        )
        .unwrap();
        queue(&mut paid, vec![Target::Player(B)]);
        assert_eq!(paid.stack.len(), 2);
        let mut lost = g.clone();
        let s = add(&mut lost, "Vampire Hexmage", B, BF);
        let (_, event) = lost.remove_counters(x, L, 1, Some(s), Some(B)).unwrap();
        assert_eq!(
            ironsmith::check_triggers(&lost, &event)
                .iter()
                .filter(|e| e.source == x)
                .count(),
            1
        );
    }
    let total = if c.id == 10803 { n } else { 2 };
    if c.id == 10804 {
        let mut t = CombatState::default();
        for _ in 0..2 {
            let a = add(&mut g, "Llanowar Elves", B, BF);
            t.attackers.push(AttackerInfo {
                creature: a,
                target: AttackTarget::Planeswalker(x),
            });
        }
        g.turn.active_player = B;
        ironsmith::execute_combat_damage_step(&mut g, &t, false);
    } else {
        let src = add(&mut g, "Runeclaw Bear", B, BF);
        hit(&mut g, src, B, ChooseSpec::SpecificObject(x), total as i32);
    }
    let q = drain(&mut g);
    if c.id == 10804 {
        assert_eq!(g.counter_count(x, L), n - total);
        assert!(q.entries.iter().all(|e| e.source == x));
    }
    sba(&mut g);
    assert_eq!(g.battlefield.contains(&x), n > total);
    assert_eq!(q.entries.len(), 1);
    queue_existing(&mut g, q, vec![Target::Player(B)]);
    pop(&mut g);
    assert_eq!(life(&g, B), 20 - total as i32);
}
fn comet(c: &Case) {
    for roll in if c.id == 12462 {
        vec![4, 5]
    } else {
        vec![1, 3, 6]
    } {
        let (mut g, x) = setup(c);
        let init = g.counter_count(x, L);
        if c.id == 12462 {
            g.remove_counters(x, L, init - 1, None, None).unwrap();
        }
        let before = g.counter_count(x, L);
        g.force_next_die_roll(roll);
        activate(&mut g, x, 0, vec![]);
        assert_eq!(g.counter_count(x, L), before);
        if roll == 3 && c.id == 12464 {
            add(&mut g, "Runeclaw Bear", A, Zone::Graveyard);
        }
        let enemy = add(&mut g, "Runeclaw Bear", B, BF);
        resolve(
            &mut g,
            &mut Pick {
                choice: Some(enemy),
                ..Default::default()
            },
        );
        match roll {
            1 => {
                assert_eq!(g.counter_count(x, L), before + 2);
                assert_eq!(
                    g.battlefield
                        .iter()
                        .filter(|&&v| g.current_has_subtype(v, Subtype::Squirrel))
                        .count(),
                    2
                );
            }
            3 => {
                assert_eq!(g.counter_count(x, L), before - 1);
                assert_eq!(g.players[0].hand.len(), usize::from(c.id == 12464));
            }
            4 | 5 => {
                assert_eq!(g.counter_count(x, L), 0);
                assert_eq!(
                    g.damage_on(enemy) as i32 + 40 - life(&g, A) - life(&g, B),
                    1
                );
                sba(&mut g);
                assert!(!g.battlefield.contains(&x));
            }
            6 => {
                assert_eq!(g.counter_count(x, L), before + 1);
                assert!(!offered(&g, x).is_empty());
            }
            _ => unreachable!(),
        }
    }
}
fn dack(c: &Case) {
    let (mut g, x) = setup(c);
    if c.id == 15069 {
        fill(&mut g, B, 2);
        activate(&mut g, x, 0, vec![Target::Player(B)]);
        assert_eq!(g.players[1].library.len(), 2);
        pop(&mut g);
        assert!(g.players[1].hand.is_empty());
        assert_eq!(g.players[1].graveyard.len(), 2);
        return;
    }
    let v = add(&mut g, "Ornithopter", B, BF);
    if c.id == 15068 {
        use_mode(&mut g, x, 1, vec![Target::Object(v)]);
        leave(&mut g, x);
    } else {
        emblem(&mut g, x, vec![]);
        cast(&mut g, "Giant Growth", "g", vec![Target::Object(v)]);
        assert_eq!(g.stack.len(), 2);
        assert_eq!(g.current_controller(v), Some(B));
        pop(&mut g);
        assert_eq!(g.current_controller(v), Some(A));
        assert_eq!(g.current_power(v), Some(0));
        pop(&mut g);
        assert_eq!(g.current_power(v), Some(3));
    }
    ironsmith::turn::execute_cleanup_step(&mut g);
    g.next_turn();
    assert_eq!(g.current_controller(v), Some(A));
}
pub(super) fn run(c: &Case) {
    match c.id {
        1293..=1297 => steadfast(c),
        1332..=1346 => ajani(c),
        1361 => {
            for qualify in [false, true] {
                let (mut g, x) = setup(c);
                let y = add(&mut g, "Runeclaw Bear", B, BF);
                g.player_mut(A)
                    .unwrap()
                    .gain_life(if qualify { 14 } else { 15 });
                activate(&mut g, x, 2, vec![]);
                if qualify {
                    g.player_mut(A).unwrap().gain_life(1);
                } else {
                    g.player_mut(A).unwrap().lose_life(1);
                }
                pop(&mut g);
                assert_eq!(g.battlefield.contains(&y), !qualify);
                assert_eq!(g.battlefield.contains(&x), !qualify);
            }
        }
        10747..=10752 => ablaze(c),
        10785..=10791 => inferno(c),
        10801..=10804 => artisan(c),
        10859 | 10863 => pyromaster(c),
        12457..=12464 => comet(c),
        15067..=15069 => dack(c),
        28928..=28932 => grist(c),
        34774..=34781 => jace(c),
        34794 => {
            let (mut g, x) = setup(c);
            add(&mut g, "Emrakul, the Aeons Torn", A, Zone::Library);
            use_mode(&mut g, x, 1, vec![]);
            assert_eq!(g.players[0].hand.len(), 1);
            assert_eq!(g.counter_count(x, L), 0);
            sba(&mut g);
            assert!(!g.battlefield.contains(&x));
        }
        36955..=36959 => kiora(c),
        45153..=45160 => bolas(c),
        56141..=56147 => sarkhan(c),
        55015..=55024 | 75303..=75310 => kenrith(c),
        _ => unreachable!(),
    }
}
