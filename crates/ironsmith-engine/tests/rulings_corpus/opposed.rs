//! Exercise choices relative to the active player, controller, and individual opponents.
use super::myriad::{act, fund};
use super::*;
use Zone::{Battlefield as BF, Graveyard as GY, Hand, Library as Lib};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, CardType as T, CombatState, DecisionMaker,
    Effect, LegalAction, ManaCost, PlayerFilter, StackEntry, Step, Target, TriggerQueue,
    combat_state::declare_blockers,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectObjectsContext, TargetsContext},
    game_loop::{
        apply_attacker_declarations_with_dm, apply_multiplayer_blocker_declarations,
        check_and_apply_sbas, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    rules::state_based::{apply_legend_rule_choice, get_legend_rule_specs},
    triggers::Trigger,
    turn::{apply_cleanup_discard, get_cleanup_discard_spec},
};
const C: PlayerId = PlayerId(2);
fn table() -> GameState {
    let mut g = GameState::new(vec!["Alice".into(), "Bob".into(), "Carol".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g.turn.turn_number = 3;
    g.turn.step = None;
    g
}
fn named(n: &str) -> CardDefinition {
    let r = n.to_ascii_lowercase().replace(' ', "-");
    subject(&json!({"route":r,"faces":[n]})).remove(0)
}
fn carddef(types: Vec<T>) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(types)
        .mana_cost(ManaCost::from_generic(2))
        .power_toughness(PowerToughness::fixed(3, 5))
        .build()
}
fn put(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    let x = g.create_object_from_definition(d, p, BF);
    g.remove_summoning_sickness(x);
    x
}
fn one(g: &mut GameState, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(&carddef(vec![T::Creature]), p, z)
}
fn fill(g: &mut GameState, p: PlayerId, z: Zone, n: usize) {
    for _ in 0..n {
        one(g, p, z);
    }
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn grave(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().graveyard.len()
}
fn count(g: &GameState, p: PlayerId, t: T) -> usize {
    g.battlefield
        .iter()
        .filter(|&&x| g.current_controller(x) == Some(p) && g.object_has_card_type(x, t))
        .count()
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
#[derive(Default)]
struct Pick {
    ts: Vec<Target>,
    chooser: Option<PlayerId>,
    forbid: Option<PlayerId>,
    skip: bool,
    paid: Option<PlayerId>,
    log: Vec<PlayerId>,
    pay: bool,
}
impl DecisionMaker for Pick {
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(p) = self.chooser {
            assert_eq!(c.player, p, "player choosing targets");
        }
        if let Some(p) = self.forbid {
            assert!(
                !c.requirements
                    .iter()
                    .any(|r| r.legal_targets.contains(&Target::Player(p))),
                "ineligible target offered"
            );
        }
        if self.ts.is_empty() {
            return First.decide_targets(g, c);
        }
        let ts = self
            .ts
            .iter()
            .filter(|&t| c.requirements.iter().any(|r| r.legal_targets.contains(t)))
            .cloned()
            .collect::<Vec<_>>();
        assert!(!ts.is_empty(), "desired legal target absent");
        ts
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.log.push(c.player);
        c.can_accept
            && if self.pay {
                self.paid == Some(c.player)
            } else {
                !self.skip
            }
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let n = if self.skip {
            c.min
        } else {
            c.max.unwrap_or(c.candidates.len())
        };
        c.candidates
            .iter()
            .filter(|o| o.legal)
            .take(n)
            .map(|o| o.id)
            .collect()
    }
}
fn resolve(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn pop(g: &mut GameState) {
    resolve(g, &mut Pick::default())
}
fn spell(g: &mut GameState, p: PlayerId, d: &CardDefinition, ts: Vec<Target>) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Zone::Stack);
    g.push_to_stack(StackEntry::new(x, p).with_targets(ts));
    x
}
fn ability(g: &mut GameState, s: ObjectId, ts: Vec<Target>) {
    let (i, es) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .find_map(|(i, a)| {
            if let AbilityKind::Activated(a) = a.kind {
                Some((i, a.effects))
            } else {
                None
            }
        })
        .unwrap();
    let o = g.object(s).unwrap();
    let e = StackEntry::ability(s, g.current_controller(s).unwrap(), es)
        .with_ability_index(i)
        .with_source_info(o.stable_id, o.name.to_string())
        .with_targets(ts);
    g.push_to_stack(e)
}
fn step(g: &mut GameState, p: PlayerId, st: Step) -> TriggerQueue {
    g.turn.active_player = p;
    g.turn.priority_player = Some(p);
    g.turn.phase = if st == Step::End {
        Phase::Ending
    } else {
        Phase::Beginning
    };
    g.turn.step = Some(st);
    if st == Step::Upkeep {
        g.mark_upkeep_began(p);
    }
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn load(g: &mut GameState, mut q: TriggerQueue, s: ObjectId, n: usize, dm: &mut Pick) {
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), n, "source trigger count");
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
    assert_eq!(g.stack.len(), n, "stack count");
}
fn trigger(g: &mut GameState, q: TriggerQueue, s: ObjectId, n: usize) {
    load(g, q, s, n, &mut Pick::default())
}
fn activation(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
}
fn cast(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
}
fn activate(g: &mut GameState, x: ObjectId, ts: Vec<Target>) {
    let a = activation(g, x).expect("legal activation");
    act(
        g,
        A,
        a,
        &mut Pick {
            ts: ts.clone(),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(g.stack.last().unwrap().targets, ts);
    pop(g)
}
fn oath(c: &Case) {
    // B controls the enchantment. A takes the turn. B is a legal opponent of A.
    let mut g = table();
    let s = put(&mut g, B, &c.def);
    let mut dm = Pick {
        chooser: Some(A),
        forbid: Some(C),
        ..Default::default()
    };
    if c.id == 66472 {
        let first = one(&mut g, A, BF);
        let x = one(&mut g, A, BF);
        dm.ts = vec![Target::Object(x)];
        let q = step(&mut g, A, Step::Upkeep);
        load(&mut g, q, s, 1, &mut dm);
        assert_eq!(g.stack[0].controller, B);
        pop(&mut g);
        assert!(g.battlefield.contains(&first) && !g.battlefield.contains(&x));
        return;
    }
    let mut observer = None;
    match c.id {
        46101 | 46102 => {
            one(&mut g, B, BF);
            one(&mut g, A, Lib);
        }
        46109 | 46110 => {
            one(&mut g, A, GY);
            one(&mut g, C, GY);
        }
        46121..=46123 => {
            let w = CardDefinitionBuilder::new(CardId::new(), "Observer")
                .card_types(vec![T::Enchantment])
                .with_trigger(
                    Trigger::player_shuffles_library(PlayerFilter::You, false, false),
                    vec![Effect::gain_life(1)],
                )
                .build();
            observer = Some(put(&mut g, A, &w));
            put(&mut g, B, &named("Island"));
            fill(&mut g, A, Lib, 4);
            g.create_object_from_definition(&named("Plains"), A, Lib);
        }
        46128 | 46129 => {
            g.write_life_total(B, 21);
        }
        46133 | 46134 => {
            one(&mut g, B, Hand);
            fill(&mut g, A, Lib, 4);
        }
        _ => unreachable!(),
    }
    dm.ts = vec![Target::Player(B)];
    let q = step(&mut g, A, Step::Upkeep);
    load(&mut g, q, s, 1, &mut dm);
    assert_eq!(g.stack[0].targets, dm.ts);
    assert_eq!(g.stack[0].controller, B);
    for changed in [false, true] {
        let mut h = g.clone();
        if changed {
            match c.id {
                46101 | 46102 => {
                    one(&mut h, A, BF);
                }
                46109 | 46110 => {
                    one(&mut h, B, GY);
                }
                46121..=46123 => {
                    put(&mut h, A, &named("Forest"));
                }
                46128 | 46129 => {
                    h.write_life_total(B, 20);
                }
                _ => {
                    one(&mut h, A, Hand);
                }
            }
        }
        let mut yes = Pick::default();
        resolve(&mut h, &mut yes);
        match c.id {
            46101 | 46102 => {
                assert_eq!(h.player(A).unwrap().library.len(), usize::from(changed));
                assert_eq!(count(&h, A, T::Creature), 1);
            }
            46109 | 46110 => assert_eq!(hand(&h, A), usize::from(!changed)),
            46121..=46123 => {
                assert_eq!(count(&h, A, T::Land), 1);
                assert_eq!(count(&h, B, T::Land), 1);
                assert_eq!(
                    h.player(A).unwrap().library.len(),
                    if changed { 5 } else { 4 }
                );
                if c.id == 46122 {
                    let obs = observer.unwrap();
                    assert_eq!(
                        pending(&mut h)
                            .entries
                            .iter()
                            .filter(|e| e.source == obs)
                            .count(),
                        usize::from(!changed)
                    );
                    let mut skip = g.clone();
                    resolve(
                        &mut skip,
                        &mut Pick {
                            skip: true,
                            ..Default::default()
                        },
                    );
                    assert_eq!(count(&skip, A, T::Land), 0);
                    assert!(!pending(&mut skip).entries.iter().any(|e| e.source == obs));
                }
            }
            46128 | 46129 => {
                assert_eq!(life(&h, B), 20);
                assert_eq!(life(&h, A), 20);
            }
            _ => assert_eq!(hand(&h, A), if changed { 1 } else { 3 }),
        }
    }
}
fn keeper(c: &Case) {
    let mut g = table();
    let s = put(&mut g, A, &c.def);
    fill(&mut g, A, Lib, 5);
    if c.id == 54448 {
        for types in [
            vec![],
            vec![T::Artifact],
            vec![T::Enchantment],
            vec![T::Artifact, T::Enchantment],
        ] {
            let mut h = g.clone();
            if !types.is_empty() {
                put(&mut h, A, &carddef(types.clone()));
            }
            fund(&mut h, "2");
            activate(&mut h, s, vec![]);
            assert_eq!(hand(&h, A), types.len());
            assert!(!h.battlefield.contains(&s));
        }
        put(&mut g, A, &carddef(vec![T::Artifact]));
        put(&mut g, A, &carddef(vec![T::Enchantment]));
        fund(&mut g, "2");
        activate(&mut g, s, vec![]);
        assert_eq!(hand(&g, A), 2);
        return;
    }
    if c.id == 65567 {
        let x = put(&mut g, C, &carddef(vec![T::Land]));
        fund(&mut g, "1");
        for _ in 0..3 {
            put(&mut g, B, &named("Forest"));
        }
        assert!(activation(&g, s).is_none());
        put(&mut g, B, &named("Forest"));
        activate(&mut g, s, vec![Target::Object(x)]);
        assert!(!g.battlefield.contains(&x));
        assert_eq!(count(&g, B, T::Land), 4);
        return;
    }
    let mana = match c.id {
        36352 => "g",
        36354 => "b",
        36356 => "r",
        36361 => "w",
        36363 => "u",
        _ => unreachable!(),
    };
    fund(&mut g, mana);
    assert!(activation(&g, s).is_none());
    let targets = [B, C].map(|p| {
        g.write_life_total(p, 28);
        fill(&mut g, p, Hand, 4);
        fill(&mut g, p, BF, 3);
        one(&mut g, p, BF)
    });
    fill(&mut g, A, GY, 2);
    for (i, p) in [B, C].into_iter().enumerate() {
        if i == 1 {
            g.untap(s);
            fund(&mut g, mana);
        }
        let mut ts = vec![Target::Player(p)];
        if c.id == 36354 {
            ts.push(Target::Object(targets[i]));
        }
        activate(&mut g, s, ts);
        assert!(g.is_tapped(s));
        match c.id {
            36352 => assert_eq!(count(&g, A, T::Creature), i + 2),
            36354 => assert!(!g.battlefield.contains(&targets[i])),
            36356 => assert_eq!(life(&g, p), 26),
            36361 => assert_eq!(life(&g, A), 23 + i as i32 * 3),
            36363 => assert_eq!(hand(&g, A), i + 1),
            _ => unreachable!(),
        }
    }
}
fn legend(c: &Case) {
    let mut g = game();
    let s = put(&mut g, A, &c.def);
    if c.id == 46140 {
        let x = spell(
            &mut g,
            A,
            &carddef(vec![T::Creature, T::Enchantment]),
            vec![],
        );
        let id = g.object(x).unwrap().stable_id;
        pop(&mut g);
        let z = g.find_object_by_stable_id(id).unwrap();
        let q = pending(&mut g);
        load(
            &mut g,
            q,
            s,
            1,
            &mut Pick {
                ts: vec![Target::Object(z)],
                ..Default::default()
            },
        );
        pop(&mut g);
        assert_eq!(g.counter_count(z, CounterType::PlusOnePlusOne), 1);
        return;
    }
    let b = one(&mut g, B, BF);
    fill(&mut g, A, Lib, 6);
    let x = g.create_object_from_definition(&c.def, A, Hand);
    let id = g.object(x).unwrap().stable_id;
    fund(
        &mut g,
        match c.id {
            46096 | 46097 => "1r",
            46111 | 46112 => "2w",
            46114 | 46115 => "2u",
            46125 => "2b",
            _ => "g",
        },
    );
    let a = cast(&g, x).expect("second Oath castable");
    act(&mut g, A, a, &mut First).unwrap();
    pop(&mut g);
    let y = g.find_object_by_stable_id(id).unwrap();
    let q = pending(&mut g);
    let spec = get_legend_rule_specs(&g);
    assert_eq!(spec.len(), 1);
    assert!(spec[0].1.legends.contains(&s) && spec[0].1.legends.contains(&y));
    for keep in [s, y] {
        let mut h = g.clone();
        apply_legend_rule_choice(&mut h, keep).unwrap();
        assert!(h.battlefield.contains(&keep));
        assert_eq!(count(&h, A, T::Enchantment), 1);
        assert_eq!(grave(&h, A), 1);
    }
    apply_legend_rule_choice(&mut g, s).unwrap();
    trigger(&mut g, q, y, 1);
    pop(&mut g);
    match c.id {
        46096 | 46097 => assert_eq!(g.damage_on(b), 3),
        46111 | 46112 => assert_eq!(count(&g, A, T::Creature), 2),
        46114 | 46115 => {
            assert_eq!(hand(&g, A), 1);
            assert_eq!(grave(&g, A), 3);
        }
        46125 => assert!(!g.battlefield.contains(&b)),
        _ => assert_eq!(hand(&g, A), 1),
    }
}
fn walker(c: &Case) {
    if matches!(c.id, 46135 | 46138) {
        for second in [0, 1] {
            let mut g = game();
            put(&mut g, A, &c.def);
            if c.id == 46138 {
                put(&mut g, A, &named("Mirror Box"));
                put(&mut g, A, &c.def);
            }
            let s = put(&mut g, A, &named("Jace Beleren"));
            assert_eq!(
                g.counter_count(s, CounterType::Loyalty),
                3,
                "starting loyalty"
            );
            fill(&mut g, A, Lib, 4);
            fill(&mut g, B, Lib, 4);
            for idx in [0, second] {
                g.turn.priority_player = Some(A);
                let a=ironsmith::compute_legal_actions(&g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::ActivateAbility{source,ability_index,..} if *source==s&&*ability_index==idx)).expect("permitted loyalty activation");
                act(&mut g, A, a, &mut First).unwrap();
                pop(&mut g);
            }
            assert_eq!(
                g.counter_count(s, CounterType::Loyalty),
                if second == 0 { 7 } else { 4 }
            );
            assert!(activation(&g, s).is_none());
        }
        return;
    }
    if c.id == 46116 {
        let mut g = game();
        let s = put(&mut g, A, &c.def);
        let a = put(&mut g, A, &named("Knowledge and Power"));
        fill(&mut g, A, Lib, 4);
        let x = put(&mut g, A, &named("Jace Beleren"));
        let q = step(&mut g, A, Step::Upkeep);
        trigger(&mut g, q, s, 1);
        for keep in [false, true] {
            let mut h = g.clone();
            if !keep {
                h.move_object_by_effect(x, Zone::Exile).unwrap();
            }
            pop(&mut h);
            assert_eq!(pending(&mut h).entries.iter().any(|e| e.source == a), keep);
        }
        return;
    }
    for n in 0..=2 {
        let mut g = table();
        let mut xs = vec![];
        for _ in 0..n {
            let d = CardDefinitionBuilder::new(CardId::new(), "Walker")
                .card_types(vec![T::Planeswalker])
                .loyalty(3)
                .build();
            let x = spell(&mut g, A, &d, vec![]);
            let key = g.object(x).unwrap().stable_id;
            pop(&mut g);
            xs.push(g.find_object_by_stable_id(key).unwrap());
        }
        let s = put(&mut g, A, &c.def);
        if matches!(c.id, 46098 | 46126) {
            for x in xs {
                g.move_object_by_effect(x, Zone::Exile).unwrap();
            }
        }
        let q = step(&mut g, A, Step::End);
        trigger(&mut g, q, s, usize::from(n != 0));
        if n != 0 {
            pop(&mut g);
        }
        if matches!(c.id, 46098 | 46099) {
            assert_eq!(
                [B, C].map(|p| life(&g, p)),
                [if n == 0 { 20 } else { 18 }; 2]
            );
        } else {
            assert_eq!(count(&g, A, T::Creature), usize::from(n != 0));
        }
    }
}
fn threshold(c: &Case) {
    let mut g = table();
    match c.id {
        10330 | 33487 => {
            let x = g.create_object_from_definition(&c.def, A, Hand);
            for (b, d) in [(6, 6), (7, 0), (7, 7), (14, 0)] {
                let mut h = g.clone();
                for (p, n) in [(B, b), (C, d)] {
                    if c.id == 10330 {
                        for _ in 0..n {
                            put(&mut h, p, &carddef(vec![T::Artifact]));
                        }
                    } else {
                        fill(&mut h, p, GY, n);
                    }
                }
                fund(&mut h, if c.id == 10330 { "r" } else { "1uu" });
                assert!(cast(&h, x).is_none());
                fund(&mut h, if c.id == 10330 { "r" } else { "1" });
                assert_eq!(cast(&h, x).is_some(), b >= 7);
            }
        }
        34752 => {
            let x = put(&mut g, A, &c.def);
            fill(&mut g, B, GY, 9);
            fill(&mut g, C, GY, 9);
            for p in [B, C] {
                g.refresh_continuous_state().unwrap();
                assert_eq!(g.current_power(x), Some(1));
                let k = one(&mut g, p, GY);
                g.refresh_continuous_state().unwrap();
                assert_eq!(g.current_power(x), Some(5));
                g.move_object_by_effect(k, Zone::Exile).unwrap();
            }
        }
        15539 => {
            let x = put(&mut g, A, &c.def);
            one(&mut g, B, Hand);
            let q = step(&mut g, B, Step::Upkeep);
            trigger(&mut g, q, x, 1);
            let mut h = g.clone();
            pop(&mut h);
            assert_eq!(life(&h, B), 18);
            one(&mut g, B, Hand);
            pop(&mut g);
            assert_eq!(life(&g, B), 20);
        }
        54684 => {
            let s = put(&mut g, A, &c.def);
            g.write_life_total(B, 15);
            for v in [19, 20, 21] {
                let mut h = g.clone();
                h.write_life_total(C, v);
                h.refresh_continuous_state().unwrap();
                assert_eq!(h.current_toughness(s).unwrap() <= 0, v >= 20);
                check_and_apply_sbas(&mut h, &mut TriggerQueue::new()).unwrap();
                assert_eq!(grave(&h, A), usize::from(v >= 20));
            }
        }
        59688 => {
            let x = one(&mut g, B, BF);
            let y = one(&mut g, B, BF);
            fill(&mut g, C, BF, 2);
            let s = spell(&mut g, A, &c.def, vec![]);
            let k = g.object(s).unwrap().stable_id;
            pop(&mut g);
            let z = g.find_object_by_stable_id(k).unwrap();
            let q = pending(&mut g);
            load(
                &mut g,
                q,
                z,
                1,
                &mut Pick {
                    ts: vec![Target::Object(x)],
                    ..Default::default()
                },
            );
            let mut h = g.clone();
            pop(&mut h);
            assert_eq!(h.current_power(x), Some(3));
            g.move_object_by_effect(y, Zone::Exile).unwrap();
            pop(&mut g);
            assert_eq!(g.current_power(x), Some(1));
        }
        75805 => {
            let s = put(&mut g, A, &c.def);
            fill(&mut g, B, Hand, 4);
            fill(&mut g, C, Hand, 3);
            let q = step(&mut g, A, Step::Upkeep);
            trigger(&mut g, q, s, 1);
            for n in [0, 1, 2] {
                let mut h = g.clone();
                if n == 0 {
                    let k = h.player(B).unwrap().hand[0];
                    h.move_object_by_effect(k, GY).unwrap();
                }
                if n == 2 {
                    one(&mut h, C, Hand);
                }
                pop(&mut h);
                assert_eq!(count(&h, A, T::Creature), n);
            }
        }
        26775 => {
            for p in [A, B, C] {
                put(&mut g, p, &named("Island"));
            }
            for _ in 0..3 {
                g.create_object_from_definition(&named("Plains"), A, Lib);
            }
            for more in [false, true] {
                let mut h = g.clone();
                if more {
                    put(&mut h, C, &named("Forest"));
                }
                spell(&mut h, A, &c.def, vec![]);
                pop(&mut h);
                assert_eq!(hand(&h, A), if more { 3 } else { 0 });
            }
        }
        75534 | 75535 => {
            for tower_first in [true, false] {
                let mut h = g.clone();
                if tower_first && c.id == 75535 {
                    put(&mut h, B, &named("Reliquary Tower"));
                }
                put(&mut h, A, &c.def);
                if !tower_first && c.id == 75535 {
                    put(&mut h, B, &named("Reliquary Tower"));
                }
                h.refresh_continuous_state().unwrap();
                if c.id == 75535 {
                    assert!(h.player(B).unwrap().max_hand_size > 100);
                }
                for ty in [T::Creature, T::Land, T::Instant, T::Artifact] {
                    h.create_object_from_definition(&carddef(vec![ty]), A, GY);
                }
                h.refresh_continuous_state().unwrap();
                if c.id == 75535 && !tower_first {
                    assert!(h.player(B).unwrap().max_hand_size > 100);
                    continue;
                }
                assert_eq!(h.player(B).unwrap().max_hand_size, 3);
                if c.id == 75534 {
                    fill(&mut h, B, Hand, 4);
                    h.turn.active_player = B;
                    h.turn.phase = Phase::Ending;
                    h.turn.step = Some(Step::End);
                    check_and_apply_sbas(&mut h, &mut TriggerQueue::new()).unwrap();
                    assert_eq!(hand(&h, B), 4);
                    h.turn.step = Some(Step::Cleanup);
                    assert_eq!(get_cleanup_discard_spec(&h).unwrap().0, B);
                    let x = h.player(B).unwrap().hand[0];
                    apply_cleanup_discard(&mut h, &[x], &mut First).unwrap();
                    assert_eq!(hand(&h, B), 3);
                }
            }
        }
        _ => unreachable!(),
    }
}
fn empty(c: &Case) {
    for n in [0, 1] {
        let mut g = game();
        fill(&mut g, A, Lib, 6);
        if matches!(c.id, 49365..=49371) {
            let s = put(&mut g, A, &c.def);
            let x = one(&mut g, A, BF);
            let mut ts = vec![Target::Player(B)];
            if matches!(c.id, 49365 | 49371) {
                ts.push(Target::Object(x));
            }
            if n == 1 {
                g.create_object_from_definition(&carddef(vec![T::Instant]), B, Hand);
            }
            ability(&mut g, s, ts);
            pop(&mut g);
            match c.id {
                49365 | 49371 => {
                    let delta = if n == 0 {
                        0
                    } else if c.id == 49365 {
                        2
                    } else {
                        -2
                    };
                    assert_eq!(g.current_power(x), Some(3 + delta));
                    assert_eq!(g.current_toughness(x), Some(5 + delta));
                }
                49366 => assert_eq!(life(&g, B), 20 - 2 * n as i32),
                49367 => assert_eq!(life(&g, A), 20 + 2 * n as i32),
                49369 => {
                    assert_eq!(g.exile.len(), n);
                    assert_eq!(hand(&g, B), 0);
                }
                _ => unreachable!(),
            }
            continue;
        }
        if c.id == 42246 {
            fill(&mut g, B, Lib, n * 4);
            let x = g.create_object_from_definition(&c.def, A, Hand);
            fund(&mut g, "1u");
            let a = cast(&g, x).unwrap();
            act(&mut g, A, a, &mut First).unwrap();
            pop(&mut g);
            assert_eq!(grave(&g, B), n * 4);
            assert!(g.player(B).unwrap().library.is_empty());
            continue;
        }
        fill(&mut g, B, Hand, n);
        if c.id == 9231 {
            let x = spell(&mut g, A, &c.def, vec![]);
            let k = g.object(x).unwrap().stable_id;
            pop(&mut g);
            let s = g.find_object_by_stable_id(k).unwrap();
            let q = pending(&mut g);
            trigger(&mut g, q, s, 1);
            pop(&mut g);
        } else {
            spell(&mut g, A, &c.def, vec![Target::Player(B)]);
            pop(&mut g);
        }
        assert_eq!(hand(&g, B), 0);
        assert_eq!(grave(&g, B), n);
        if c.id == 42245 {
            assert_eq!(hand(&g, A), 0);
            g.turn.turn_number += 1;
            let mut q = step(&mut g, B, Step::Upkeep);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            assert_eq!(g.stack.len(), 1);
            pop(&mut g);
        }
        assert_eq!(
            hand(&g, A),
            match c.id {
                8198 | 42245 => 1,
                42286 => 2,
                _ => 0,
            }
        );
        if c.id == 50835 {
            assert_eq!(life(&g, A), 22);
        }
    }
}
fn attack(g: &mut GameState, x: ObjectId) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    g.refresh_continuous_state().unwrap();
    let mut co = CombatState::default();
    let mut q = TriggerQueue::new();
    apply_attacker_declarations_with_dm(
        g,
        &mut co,
        &mut q,
        &[AttackerDeclaration {
            creature: x,
            target: AttackTarget::Player(B),
        }],
        &mut First,
    )
    .unwrap();
    g.combat = Some(co);
    q
}
fn can_block(g: &GameState, b: ObjectId, x: ObjectId) -> bool {
    declare_blockers(g, &mut g.combat.clone().unwrap(), vec![(b, x)]).is_ok()
}
fn combat(c: &Case) {
    let mut g = table();
    let s = put(&mut g, A, &c.def);
    let b = one(&mut g, B, BF);
    if c.id == 36347 {
        g.set_monarch(Some(A)).unwrap();
        let q = step(&mut g, A, Step::Upkeep);
        trigger(&mut g, q, s, 1);
        pop(&mut g);
        let x = put(&mut g, A, &carddef(vec![T::Creature]));
        attack(&mut g, x);
        assert!(!can_block(&g, b, x));
        return;
    }
    if c.id == 36348 {
        assert!(attack(&mut g, s).entries.is_empty());
        g.turn.step = Some(Step::DeclareBlockers);
        for blocked in [false, true] {
            let mut h = g.clone();
            let mut co = h.combat.take().unwrap();
            let mut q = TriggerQueue::new();
            let ds = if blocked {
                vec![ironsmith::decision::BlockerDeclaration {
                    blocker: b,
                    blocking: s,
                }]
            } else {
                vec![]
            };
            apply_multiplayer_blocker_declarations(&mut h, &mut co, &mut q, &ds).unwrap();
            h.combat = Some(co);
            trigger(&mut h, q, s, usize::from(!blocked));
            if !blocked {
                pop(&mut h);
                assert_eq!(life(&h, B), 18);
            }
        }
        return;
    }
    if matches!(c.id, 66585 | 66586) {
        let x = put(&mut g, A, &carddef(vec![T::Creature]));
        g.write_life_total(B, 23);
        let mut h = g.clone();
        attack(&mut h, x);
        assert!(can_block(&h, b, x));
        g.untap(s);
        fund(&mut g, "1b");
        activate(&mut g, s, vec![Target::Object(x)]);
        g.write_life_total(C, 25);
        let late = one(&mut g, B, BF);
        attack(&mut g, x);
        assert!(!can_block(&g, b, x));
        assert!(!can_block(&g, late, x));
        return;
    }
    fill(&mut g, A, Lib, 3);
    for high in [false, true] {
        let mut h = g.clone();
        if !high {
            h.write_life_total(C, 25);
        }
        let q = attack(&mut h, s);
        let n = if !high {
            0
        } else if c.id == 71154 {
            1
        } else {
            2
        };
        trigger(&mut h, q, s, n);
        if c.id == 56769 && high {
            let mut control = h.clone();
            while !control.stack.is_empty() {
                pop(&mut control);
            }
            assert!(!control.is_tapped(s));
        }
        h.write_life_total(C, 30);
        while !h.stack.is_empty() {
            pop(&mut h);
        }
        match c.id {
            71154 => assert_eq!(can_block(&h, b, s), !high),
            56769 => {
                assert!(h.is_tapped(s));
                assert_eq!(
                    h.counter_count(s, CounterType::PlusOnePlusOne),
                    u32::from(high)
                );
            }
            _ => {
                assert_eq!(count(&h, A, T::Creature), 1 + usize::from(high));
                assert_eq!(hand(&h, A), usize::from(high));
                assert_eq!(life(&h, A), if high { 19 } else { 20 });
            }
        }
    }
}
fn rhystic(c: &Case) {
    for paid in [false, true] {
        let mut g = table();
        g.turn.active_player = B;
        g.turn.priority_player = Some(B);
        let x = one(&mut g, A, BF);
        let b = one(&mut g, B, BF);
        fill(&mut g, A, Lib, 4);
        for p in [A, B, C] {
            g.player_mut(p).unwrap().mana_pool.colorless = 2;
        }
        let mut dm = Pick {
            paid: paid.then_some(B),
            pay: true,
            ..Default::default()
        };
        match c.id {
            53844 => {
                let s = put(&mut g, A, &c.def);
                g.tap(s);
                ability(&mut g, s, vec![]);
            }
            53848 => {
                let s = put(&mut g, A, &c.def);
                ability(&mut g, s, vec![Target::Object(b)]);
            }
            53849 => {
                spell(&mut g, A, &c.def, vec![Target::Player(B)]);
            }
            53854 => {
                put(&mut g, A, &c.def);
                let id = g.create_object_from_definition(&carddef(vec![T::Creature]), B, Hand);
                g.player_mut(B).unwrap().mana_pool.colorless = 3;
                let a = ironsmith::compute_legal_actions(&g, B)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
                    .unwrap();
                act(&mut g, B, a, &mut First).unwrap();
                assert_eq!(g.stack.len(), 2);
                if !paid {
                    dm.paid = Some(A);
                }
            }
            _ => {
                spell(&mut g, A, &c.def, vec![]);
            }
        }
        resolve(&mut g, &mut dm);
        if matches!(c.id, 53844 | 53850 | 53851) && !paid {
            assert_eq!(dm.log, [B, C, A]);
        }
        match c.id {
            53844 => assert_eq!(
                g.player(A).unwrap().mana_pool.total(),
                if paid { 2 } else { 3 }
            ),
            53848 => {
                assert_eq!(dm.log, [B]);
                assert_eq!(g.is_tapped(b), !paid);
            }
            53849 => {
                assert_eq!(dm.log, [B]);
                assert_eq!(life(&g, B), if paid { 18 } else { 16 });
            }
            53850 => assert_eq!(hand(&g, A), if paid { 0 } else { 3 }),
            53851 | 53852 => {
                let y = one(&mut g, A, BF);
                assert_eq!(g.current_toughness(x), Some(if paid { 6 } else { 8 }));
                assert_eq!(g.current_toughness(y), Some(5));
                assert_eq!(g.current_toughness(b), Some(5));
            }
            53854 => {
                assert_eq!(dm.log, if paid { vec![B] } else { vec![B, A] });
                assert_eq!(hand(&g, A), usize::from(!paid));
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "oath" => oath(c),
        "keeper" => keeper(c),
        "legend" => legend(c),
        "walker" => walker(c),
        "threshold" => threshold(c),
        "empty" => empty(c),
        "combat" => combat(c),
        "rhystic" => rhystic(c),
        _ => unreachable!(),
    }
}
