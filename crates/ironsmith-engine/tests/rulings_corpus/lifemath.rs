//! Distinguish life payments, losses, and changes to a specified total.
use super::myriad::{act as action, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo,
    CardType::*,
    ChooseSpec, ColorSet, CombatState, DecisionMaker, Effect, LegalAction, ManaCost, StackEntry,
    Step, Subtype, Target, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, NumberContext, TargetsContext},
    game_loop::{
        execute_combat_damage_step, generate_and_queue_step_triggers,
        put_triggers_on_stack_with_dm, queue_combat_damage_triggers, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    rules::state_based::apply_state_based_actions_with,
};
const D: PlayerId = PlayerId(3);
const C: PlayerId = PlayerId(2);
fn table(team: bool) -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
    if team {
        g.enable_two_headed_giant(vec![vec![A, B], vec![C, PlayerId(3)]])
            .unwrap();
    }
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn play(g: &mut GameState, e: StackEntry) {
    g.push_to_stack(e);
    resolve(g);
}
fn act(g: &mut GameState, p: PlayerId, es: Vec<Effect>) {
    let src = g.create_object_from_definition(&body(), p, Zone::Exile);
    play(g, StackEntry::ability(src, p, es));
}
fn cast(g: &mut GameState, d: &CardDefinition, p: PlayerId, targets: Vec<Target>) -> ObjectId {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    let stable = g.object(id).unwrap().stable_id;
    play(g, StackEntry::new(id, p).with_targets(targets));
    g.find_object_by_stable_id(stable).unwrap()
}
fn body() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Guard")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(4, 9))
        .build()
}
fn named(n: &str, r: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":r,"faces":[n]})).remove(0)
}
fn put(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(d, p, Zone::Battlefield)
}
fn library(g: &mut GameState, p: PlayerId, n: usize) {
    let d = body();
    for _ in 0..n {
        g.create_object_from_definition(&d, p, Zone::Library);
    }
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn lost(g: &GameState, p: PlayerId) -> bool {
    g.player(p).unwrap().has_lost
}
fn sba(g: &mut GameState) {
    apply_state_based_actions_with(g, &mut First).unwrap();
}
fn drain(g: &mut GameState, id: ObjectId) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == id);
    q
}
fn ability(d: &CardDefinition, id: ObjectId, active: bool) -> StackEntry {
    let effects = d
        .abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Activated(x) if active && !x.is_mana_ability() => Some(x.effects.clone()),
            AbilityKind::Triggered(x) if !active => Some(x.effects.clone()),
            _ => None,
        })
        .last()
        .unwrap();
    StackEntry::ability(id, A, effects)
}
fn history(g: &GameState, p: PlayerId, gain: u32, loss: u32) {
    let h = &g.turn_store.turn_history;
    assert_eq!(
        (
            h.total_life_gained_for_players(&[p]),
            h.total_life_lost_for_players(&[p])
        ),
        (gain, loss)
    );
}
fn step(g: &mut GameState, upkeep: bool) -> TriggerQueue {
    g.turn.phase = if upkeep {
        Phase::Beginning
    } else {
        Phase::Ending
    };
    g.turn.step = Some(if upkeep { Step::Upkeep } else { Step::End });
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    q
}
fn queue(g: &mut GameState, mut q: TriggerQueue, id: ObjectId, n: usize) {
    q.entries.retain(|e| e.source == id);
    assert_eq!(q.entries.len(), n, "trigger count for {id:?}");
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    assert_eq!(g.stack.len(), n);
}
fn phase(g: &mut GameState, id: ObjectId, upkeep: bool, n: usize) {
    let q = step(g, upkeep);
    queue(g, q, id, n);
}
fn pending(g: &mut GameState, id: ObjectId, n: usize) {
    let q = drain(g, id);
    queue(g, q, id, n);
}
const P: CounterType = CounterType::PlusOnePlusOne;
const BF: Zone = Zone::Battlefield;
fn count(g: &GameState, p: PlayerId) -> usize {
    g.battlefield
        .iter()
        .filter(|&&x| g.current_controller(x) == Some(p))
        .count()
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn spell(g: &mut GameState, d: &CardDefinition, x: u32, ts: Vec<Target>) {
    let id = g.create_object_from_definition(d, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A).with_targets(ts).with_x(x));
}
fn legal(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
}
fn toss(g: &mut GameState, d: &CardDefinition, mana: &str, n: u32) -> ObjectId {
    let id = g.create_object_from_definition(d, A, Zone::Hand);
    fund(g, mana);
    let a = legal(g, id).expect("castable");
    action(
        g,
        A,
        a,
        &mut Pick {
            numbers: vec![n],
            ..Default::default()
        },
    )
    .unwrap();
    g.stack
        .iter()
        .find(|e| !e.is_ability && g.object(e.object_id).is_some_and(|o| o.name == d.card.name))
        .unwrap()
        .object_id
}
fn finish(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
#[derive(Default)]
struct Pick {
    numbers: Vec<u32>,
    history: Vec<(PlayerId, i32, u32)>,
    yes: Vec<bool>,
    decisions: Vec<(PlayerId, i32, i32, usize)>,
    target: Option<PlayerId>,
}
impl DecisionMaker for Pick {
    fn decide_number(&mut self, g: &GameState, c: &NumberContext) -> u32 {
        self.history.push((c.player, life(g, c.player), c.max));
        let n = if self.numbers.is_empty() {
            0
        } else {
            self.numbers.remove(0)
        };
        assert!(
            n <= c.max && n >= c.min,
            "{n} outside {}..={}",
            c.min,
            c.max
        );
        n
    }
    fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
        self.decisions
            .push((c.player, life(g, A), life(g, B), g.battlefield.len()));
        if self.yes.is_empty() {
            c.can_accept
        } else {
            self.yes.remove(0) && c.can_accept
        }
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(p) = self.target {
            assert!(c.requirements[0].legal_targets.contains(&Target::Player(p)));
            vec![Target::Player(p)]
        } else {
            First.decide_targets(g, c)
        }
    }
}
fn vermin(c: &Case) {
    let team = c.id == 49305;
    let mut g = if team { table(true) } else { game() };
    let order = if team { vec![A, B, C, D] } else { vec![A, B] };
    let numbers = match c.id {
        49305 => vec![2, 3, 1, 2, 0, 0, 0, 0],
        49306 => vec![0, 2, 1, 0, 0, 0],
        49307 => vec![3, 0, 0, 0],
        49304 => vec![1, 0, 2, 1, 3, 0, 0, 0],
        _ => vec![2, 1, 3, 2, 0, 0],
    };
    if c.id == 49307 {
        g.write_life_total(A, 4);
    }
    let before = order.iter().map(|&p| life(&g, p)).collect::<Vec<_>>();
    let witness = if c.id == 49304 {
        Some(put(
            &mut g,
            &named("Vilis, Broker of Blood", "vilis-broker-of-blood"),
            A,
        ))
    } else {
        None
    };
    spell(&mut g, &c.def, 0, vec![]);
    let mut dm = Pick {
        numbers: numbers.clone(),
        ..Default::default()
    };
    finish(&mut g, &mut dm);
    assert_eq!(dm.history.len(), numbers.len());
    let mut totals = vec![0; order.len()];
    let mut hp = before;
    for (i, &n) in numbers.iter().enumerate() {
        let (p, current, max) = dm.history[i];
        let slot = if team {
            // Each teammate gets a choice in every round. The shared-turn
            // controller can order teammates independently of player IDs.
            let start = i - i % order.len();
            assert!(!dm.history[start..i].iter().any(|choice| choice.0 == p));
            order.iter().position(|&id| id == p).unwrap()
        } else {
            i % order.len()
        };
        assert_eq!((p, current), (order[slot], hp[slot]));
        assert_eq!(max, current as u32);
        totals[slot] += n as usize;
        hp[slot] -= n as i32;
        if team {
            hp[slot ^ 1] -= n as i32;
        }
    }
    for (i, &p) in order.iter().enumerate() {
        assert_eq!(life(&g, p), hp[i]);
        let rats = g
            .battlefield
            .iter()
            .filter(|&&id| {
                g.current_controller(id) == Some(p)
                    && g.current_has_subtype(id, Subtype::Rat)
                    && g.object(id).unwrap().kind == ironsmith::ObjectKind::Token
            })
            .count();
        assert_eq!(rats, totals[i]);
    }
    if let Some(x) = witness {
        assert_eq!(drain(&mut g, x).entries.len(), 3);
    }
}
fn wave(c: &Case) {
    let mut g = game();
    match c.id {
        36763 => {
            let x = put(
                &mut g,
                &named("Sigarda, Host of Herons", "sigarda-host-of-herons"),
                B,
            );
            put(&mut g, &body(), B);
            spell(&mut g, &c.def, 3, vec![]);
            finish(
                &mut g,
                &mut Pick {
                    yes: vec![false, false],
                    ..Default::default()
                },
            );
            assert_eq!((count(&g, B), life(&g, B)), (2, 20));
            assert!(g.battlefield.contains(&x));
        }
        36764 => {
            g.write_life_total(B, 2);
            put(&mut g, &body(), B);
            put(&mut g, &body(), A);
            spell(&mut g, &c.def, 3, vec![]);
            finish(&mut g, &mut Pick::default());
            assert_eq!((count(&g, B), life(&g, B)), (0, 2));
            assert_eq!((count(&g, A), life(&g, A)), (1, 17));
        }
        _ => {
            for p in [A, A, B, B] {
                put(&mut g, &body(), p);
            }
            spell(&mut g, &c.def, 3, vec![]);
            let mut dm = Pick {
                yes: vec![true, false, false, true],
                ..Default::default()
            };
            finish(&mut g, &mut dm);
            assert_eq!(
                (life(&g, A), life(&g, B), count(&g, A), count(&g, B)),
                (17, 17, 1, 1)
            );
            if c.id == 36762 {
                assert_eq!(
                    dm.decisions,
                    vec![
                        (A, 20, 20, 4),
                        (A, 20, 20, 4),
                        (B, 20, 20, 4),
                        (B, 20, 20, 4)
                    ]
                );
            }
        }
    }
}
fn pay(c: &Case) {
    let mut g = game();
    let s = put(&mut g, &c.def, A);
    g.refresh_continuous_state().unwrap();
    match c.id {
        3847..=3849 => {
            library(&mut g, A, 5);
            g.write_life_total(A, 4);
            assert!(!g.can_pay_life(A, 5));
            assert!(!g.pay_life(A, 5).unwrap());
            assert_eq!(g.exile.len(), 0);
            assert!(g.pay_life(A, 3).unwrap());
            assert_eq!((life(&g, A), g.exile.len()), (4, 3));
            assert!(g.pay_life(A, 3).unwrap());
            assert_eq!((life(&g, A), g.exile.len()), (1, 3));
        }
        2293 | 36039 | 76315 => {
            fund(&mut g, "1b");
            let boon = named("Withering Boon", "withering-boon");
            let target = g.create_object_from_definition(&body(), B, Zone::Stack);
            g.push_to_stack(StackEntry::new(target, B));
            let bid = g.create_object_from_definition(&boon, A, Zone::Hand);
            assert!(legal(&g, bid).is_none());
            act(&mut g, A, vec![Effect::pay_life(3)]);
            assert_eq!(life(&g, A), 17);
            g.move_object_by_effect(s, Zone::Exile).unwrap();
            g.refresh_continuous_state().unwrap();
            assert!(legal(&g, bid).is_some());
        }
        24645 | 24646 => {
            act(
                &mut g,
                A,
                vec![
                    Effect::lose_life(2),
                    Effect::deal_damage(1, ChooseSpec::SpecificPlayer(A)),
                ],
            );
            pending(&mut g, s, 0);
            assert!(
                !ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==s))
            );
            act(&mut g, A, vec![Effect::pay_life(3)]);
            pending(&mut g, s, 1);
            assert_eq!(g.counter_count(s, CounterType::Blood), 0);
            resolve(&mut g);
            assert_eq!(g.counter_count(s, CounterType::Blood), 3);
        }
        73038 => {
            library(&mut g, A, 6);
            act(&mut g, A, vec![Effect::pay_life(3)]);
            history(&g, A, 0, 3);
            pending(&mut g, s, 1);
            resolve(&mut g);
            assert_eq!(hand(&g, A), 3);
        }
        72588 | 73039 => {
            library(&mut g, A, 6);
            let spell_id = toss(&mut g, &named("Hatred", "hatred"), "3bb", 2);
            assert_eq!(life(&g, A), 18);
            assert_eq!(hand(&g, A), 0);
            assert_eq!(g.counter_count(s, P), 0);
            assert_eq!(g.stack[0].object_id, spell_id);
            assert_eq!(g.stack[0].targets, vec![Target::Object(s)]);
            if g.stack.len() == 1 {
                let mut q = drain(&mut g, s);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            }
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g);
            assert_eq!(g.stack.len(), 1);
            if c.id == 73039 {
                assert_eq!(hand(&g, A), 2);
            } else {
                assert_eq!(g.counter_count(s, P), 1);
            }
        }
        _ => unreachable!(),
    }
}
fn cast_cost(c: &Case) {
    let mut g = game();
    match c.id {
        7718..=7720 => {
            g.write_life_total(A, if c.id == 7720 { 7 } else { 2 });
            let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
            fund(&mut g, if c.id == 7719 { "5b" } else { "2b" });
            let a = legal(&g, id).unwrap();
            let mut dm = Pick {
                numbers: vec![2],
                ..Default::default()
            };
            action(&mut g, A, a, &mut dm).unwrap();
            assert_eq!(
                (life(&g, A), life(&g, B)),
                (if c.id == 7720 { 5 } else { 0 }, 20)
            );
            // The priority loop may already have processed the player's
            // loss and removed the spell by the time it returns.
            if !lost(&g, A) {
                assert_eq!(g.stack.len(), 1);
            } else {
                assert_ne!(c.id, 7720);
                assert!(g.stack.is_empty());
            }
            if c.id == 7719 {
                assert_eq!(dm.history[0].2, 2);
            }
            if c.id == 7720 {
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                resolve(&mut g);
                assert_eq!(life(&g, B), 18);
            } else {
                if !lost(&g, A) {
                    sba(&mut g);
                }
                assert!(lost(&g, A));
                assert_eq!(life(&g, B), 20);
            }
        }
        30035 => {
            let y = put(&mut g, &body(), A);
            let x = toss(&mut g, &c.def, "3bb", 4);
            assert_eq!(life(&g, A), 16);
            act(
                &mut g,
                B,
                vec![Effect::counter(ChooseSpec::SpecificObject(x))],
            );
            assert!(g.stack.is_empty());
            assert_eq!((life(&g, A), g.current_power(y)), (16, Some(4)));
        }
        75685 => {
            let x = g.create_object_from_definition(&body(), B, Zone::Stack);
            g.push_to_stack(StackEntry::new(x, B));
            let id = toss(&mut g, &c.def, "1b", 0);
            assert_eq!(life(&g, A), 17);
            assert_eq!(g.stack.len(), 2);
            act(
                &mut g,
                B,
                vec![Effect::counter(ChooseSpec::SpecificObject(id))],
            );
            assert_eq!(life(&g, A), 17);
            assert_eq!(g.stack[0].object_id, x);
        }
        24960 | 57761 => {
            g.write_life_total(A, 1);
            toss(&mut g, &c.def, if c.id == 24960 { "bb" } else { "2b" }, 0);
            assert_eq!(life(&g, A), 1);
            resolve(&mut g);
            let x = g.battlefield[0];
            pending(&mut g, x, 1);
            assert_eq!(life(&g, A), 1);
            resolve(&mut g);
            assert_eq!(life(&g, A), if c.id == 24960 { -1 } else { -2 });
        }
        _ => unreachable!(),
    }
}
fn enter(c: &Case) {
    let mut g = game();
    let n = match c.id {
        48937 | 73508 => 0,
        73507 => 2,
        _ => 3,
    };
    if matches!(c.id, 44467 | 44468) {
        let white = CardDefinitionBuilder::new(CardId::new(), "White")
            .card_types(vec![Creature])
            .power_toughness(PowerToughness::fixed(1, 1))
            .color_indicator(ColorSet::WHITE)
            .build();
        for z in [BF, BF, Zone::Graveyard] {
            g.create_object_from_definition(&white, B, z);
        }
    }
    let mut dm = Pick {
        numbers: vec![n],
        target: Some(B),
        ..Default::default()
    };
    if matches!(c.id, 73507 | 73508) {
        for _ in 0..3 {
            g.create_object_from_definition(&body(), B, Zone::Hand);
        }
        let id = cast(&mut g, &c.def, A, vec![]);
        let mut q = drain(&mut g, id);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
        assert_eq!(g.stack.len(), 1);
        assert_eq!(life(&g, A), 20);
        assert!(dm.history.is_empty());
        finish(&mut g, &mut dm);
        assert_eq!(life(&g, A), 20 - n as i32);
        assert_eq!(hand(&g, B), if n == 0 { 3 } else { 2 });
        assert_eq!(g.exile.len(), usize::from(n > 0));
        return;
    }
    let id = if c.id == 44467 {
        let old = g.create_object_from_definition(&c.def, A, Zone::Graveyard);
        let key = g.object(old).unwrap().stable_id;
        let reanimate = named("Zombify", "zombify");
        spell(&mut g, &reanimate, 0, vec![Target::Object(old)]);
        finish(&mut g, &mut dm);
        g.find_object_by_stable_id(key).unwrap()
    } else {
        spell(&mut g, &c.def, 0, vec![]);
        let source = g.stack[0].object_id;
        let key = g.object(source).unwrap().stable_id;
        assert_eq!(life(&g, A), 20);
        let mut h = g.clone();
        act(
            &mut h,
            B,
            vec![Effect::counter(ChooseSpec::SpecificObject(source))],
        );
        assert!(h.stack.is_empty());
        assert_eq!(life(&h, A), 20);
        finish(&mut g, &mut dm);
        g.find_object_by_stable_id(key).unwrap()
    };
    assert!(g.battlefield.contains(&id));
    assert_eq!(life(&g, A), 20 - n as i32);
    assert_eq!(dm.history.len(), 1);
    if c.id == 48937 {
        g.turn.priority_player = Some(A);
        fund(&mut g, "4");
        let activate = ironsmith::compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a, LegalAction::ActivateAbility{source,..} if *source==id))
            .unwrap();
        action(&mut g, A, activate, &mut First).unwrap();
        assert!(g.is_tapped(id));
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        resolve(&mut g);
        assert_eq!(count(&g, A), 2);
        sba(&mut g);
        assert_eq!(count(&g, A), 1);
    } else {
        assert_eq!(
            (g.current_power(id), g.current_toughness(id)),
            (Some(3), Some(3))
        );
    }
}
fn immortal(g: &mut GameState, p: PlayerId) {
    put(g, &named("Platinum Angel", "platinum-angel"), p);
    g.refresh_continuous_state().unwrap();
}
fn halve(c: &Case) {
    for initial in [5, 6] {
        let mut g = game();
        match c.id {
            25062 | 49815 => {
                let third = c.id == 49815;
                g.write_life_total(A, initial);
                for _ in 0..initial {
                    g.create_object_from_definition(&body(), A, Zone::Hand);
                    put(&mut g, &body(), A);
                    if third {
                        put(&mut g, &named("Plains", "plains"), A);
                    }
                }
                cast(&mut g, &c.def, A, vec![]);
                let kept = if third { initial * 2 / 3 } else { initial / 2 };
                assert_eq!(life(&g, A), kept);
                assert_eq!(hand(&g, A), kept as usize);
                for ty in [Creature, Land] {
                    let actual = g
                        .battlefield
                        .iter()
                        .filter(|&&x| g.current_has_card_type(x, ty))
                        .count();
                    assert_eq!(
                        actual,
                        if ty == Creature || third {
                            kept as usize
                        } else {
                            0
                        }
                    );
                }
            }
            28761 => {
                let s = put(&mut g, &c.def, A);
                assert!(g.attach_object_to_target(s, AttachmentTarget::Player(B)));
                g.refresh_continuous_state().unwrap();
                g.write_life_total(B, 10);
                let n = initial - 4;
                act(
                    &mut g,
                    A,
                    vec![Effect::deal_damage(n, ChooseSpec::SpecificPlayer(B))],
                );
                pending(&mut g, s, 1);
                assert_eq!(life(&g, B), 10 - n);
                resolve(&mut g);
                assert_eq!(life(&g, B), (10 - n) / 2);
            }
            32945 | 19336 => {
                immortal(&mut g, A);
                let hp = if initial == 5 { -10 } else { 7 };
                g.write_life_total(A, hp);
                if c.id == 32945 {
                    library(&mut g, A, 5);
                    cast(&mut g, &c.def, A, vec![]);
                    assert_eq!(hand(&g, A), 4);
                } else {
                    let s = put(&mut g, &c.def, A);
                    let effects = c
                        .def
                        .abilities
                        .iter()
                        .find_map(|a| {
                            if let AbilityKind::Triggered(t) = &a.kind {
                                Some(t.effects.clone())
                            } else {
                                None
                            }
                        })
                        .unwrap();
                    play(&mut g, StackEntry::ability(s, A, effects));
                }
                assert_eq!(life(&g, A), if hp < 0 { hp } else { 3 });
            }
            _ => unreachable!(),
        }
    }
}
fn multiply(c: &Case) {
    for extra in [false, true] {
        let mut g = game();
        put(&mut g, &c.def, A);
        match c.id {
            1571 | 53824 | 67653 => {
                g.write_life_total(A, if extra { 15 } else { 3 });
                act(&mut g, A, vec![Effect::set_life_total(10)]);
                assert_eq!(life(&g, A), if extra { 10 } else { 17 });
            }
            53825 | 67655 => {
                if c.id == 67655 {
                    put(&mut g, &named("Mirror Box", "mirror-box"), A);
                }
                put(&mut g, &c.def, A);
                if extra {
                    put(&mut g, &c.def, A);
                }
                act(&mut g, A, vec![Effect::gain_life(2)]);
                assert_eq!(life(&g, A), if extra { 36 } else { 28 });
            }
            49276 => {
                if extra {
                    put(&mut g, &c.def, A);
                }
                act(&mut g, B, vec![Effect::gain_life(3)]);
                act(&mut g, A, vec![Effect::gain_life(3)]);
                assert_eq!((life(&g, A), life(&g, B)), (23, 17));
            }
            51657 | 7267 => {
                let d = CardDefinitionBuilder::new(CardId::new(), "Siphon")
                    .card_types(vec![Creature])
                    .power_toughness(PowerToughness::fixed(1, 1))
                    .lifelink()
                    .build();
                let x = put(&mut g, &d, A);
                let mut t = CombatState::default();
                t.attackers.push(AttackerInfo {
                    creature: x,
                    target: AttackTarget::Player(B),
                });
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::CombatDamage);
                let events = execute_combat_damage_step(&mut g, &t, false);
                let mut q = TriggerQueue::new();
                queue_combat_damage_triggers(&mut g, &events, &mut q);
                assert_eq!(
                    (life(&g, A), life(&g, B)),
                    (21, if c.id == 7267 { 18 } else { 19 })
                );
                if c.id == 51657 {
                    act(&mut g, A, vec![Effect::gain_life(2)]);
                    assert_eq!(life(&g, A), 19);
                }
                break;
            }
            51896 => {
                library(&mut g, A, 5);
                cast(&mut g, &named("Revitalize", "revitalize"), A, vec![]);
                assert_eq!((hand(&g, A), life(&g, A)), (1, 20));
                break;
            }
            _ => unreachable!(),
        }
    }
}
fn set(c: &Case) {
    for initial in [4, 25] {
        let mut g = game();
        g.write_life_total(A, initial);
        let goal = match c.id {
            40263 | 69180 => {
                let x = cast(&mut g, &c.def, A, vec![]);
                let mut q = drain(&mut g, x);
                assert_eq!(q.entries.len(), 1);
                put_triggers_on_stack_with_dm(
                    &mut g,
                    &mut q,
                    &mut Pick {
                        target: Some(A),
                        ..Default::default()
                    },
                )
                .unwrap();
                assert_eq!(g.stack[0].targets, vec![Target::Player(A)]);
                resolve(&mut g);
                10
            }
            46547 => {
                cast(&mut g, &c.def, A, vec![]);
                20
            }
            53354 => {
                let x = cast(&mut g, &c.def, A, vec![]);
                pending(&mut g, x, usize::from(initial < 20));
                if initial < 20 {
                    resolve(&mut g);
                }
                initial.max(20)
            }
            69253 => {
                let x = put(&mut g, &c.def, A);
                for _ in 0..5 {
                    put(&mut g, &body(), A);
                }
                phase(&mut g, x, true, 1);
                resolve(&mut g);
                6
            }
            73916 => {
                let x = put(&mut g, &c.def, A);
                play(
                    &mut g,
                    ability(&c.def, x, true).with_targets(vec![Target::Player(A)]),
                );
                1
            }
            39472 => {
                let mut ts = vec![];
                for n in 1..=8 {
                    let d = CardDefinitionBuilder::new(CardId::new(), "Test artifact")
                        .card_types(vec![Artifact])
                        .mana_cost(ManaCost::from_generic(n))
                        .build();
                    ts.push(Target::Object(g.create_object_from_definition(
                        &d,
                        A,
                        Zone::Graveyard,
                    )));
                }
                spell(&mut g, &c.def, 8, ts);
                resolve(&mut g);
                assert_eq!(hand(&g, A), 8);
                20
            }
            _ => unreachable!(),
        };
        assert_eq!(life(&g, A), goal);
        history(
            &g,
            A,
            (goal - initial).max(0) as u32,
            (initial - goal).max(0) as u32,
        );
    }
}
fn gain(c: &Case) {
    for changed in [false, true] {
        let mut g = game();
        match c.id {
            12812 => {
                put(&mut g, &body(), A);
                spell(&mut g, &c.def, 0, vec![Target::Player(B)]);
                if changed {
                    put(&mut g, &body(), B);
                }
                resolve(&mut g);
                assert_eq!(life(&g, B), if changed { 24 } else { 22 });
            }
            13501 => {
                let x = put(&mut g, &c.def, A);
                library(&mut g, A, 4);
                phase(&mut g, x, false, 1);
                if changed {
                    act(&mut g, A, vec![Effect::gain_life(1)]);
                }
                resolve(&mut g);
                assert_eq!(
                    (life(&g, A), hand(&g, A)),
                    if changed { (21, 1) } else { (22, 0) }
                );
            }
            13187 | 3422 => {
                for f in &c.faces {
                    g.register_linked_face_definition(f);
                }
                let start = if c.id == 3422 { 5 } else { 10 };
                let x = put(&mut g, &c.def, A);
                g.write_life_total(A, start + 1);
                let mut h = g.clone();
                phase(&mut h, x, true, 0);
                g.write_life_total(A, start);
                phase(&mut g, x, true, 1);
                if changed {
                    act(&mut g, A, vec![Effect::gain_life(2)]);
                }
                resolve(&mut g);
                if c.id == 3422 {
                    assert_eq!(
                        g.current_name(x).as_deref(),
                        Some(if changed {
                            "Arguel's Blood Fast"
                        } else {
                            "Temple of Aclazotz"
                        })
                    );
                } else {
                    assert_eq!(life(&g, A), if changed { 12 } else { 11 });
                }
            }
            56025 | 54010 => {
                let x = put(
                    &mut g,
                    &named("Karlov of the Ghost Council", "karlov-of-the-ghost-council"),
                    A,
                );
                let n = if c.id == 54010 { 3 } else { 1 };
                if c.id == 54010 {
                    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
                    play(
                        &mut g,
                        StackEntry::new(id, A).with_chosen_modes(Some(vec![2, 2, 2])),
                    );
                } else {
                    spell(&mut g, &c.def, 4, vec![]);
                    resolve(&mut g);
                }
                assert_eq!(life(&g, A), if c.id == 54010 { 35 } else { 28 });
                pending(&mut g, x, n);
                for _ in 0..n {
                    resolve(&mut g);
                }
                assert_eq!(g.counter_count(x, P), 2 * n as u32);
                break;
            }
            _ => unreachable!(),
        }
    }
}
fn limit(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        match c.id {
            15893 => {
                immortal(&mut g, A);
                g.write_life_total(A, if alt { 4 } else { -5 });
                let s = put(&mut g, &c.def, A);
                g.refresh_continuous_state().unwrap();
                assert_eq!(g.current_power(s), Some(if alt { 9 } else { 13 }));
            }
            54684 => {
                g.write_life_total(A, if alt { 18 } else { 20 });
                let s = put(&mut g, &c.def, A);
                sba(&mut g);
                assert!(!g.battlefield.contains(&s));
                assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            }
            6511 => {
                immortal(&mut g, A);
                g.write_life_total(A, if alt { 1 } else { 0 });
                let s = put(&mut g, &c.def, A);
                phase(&mut g, s, true, 1);
                resolve(&mut g);
                assert_eq!((life(&g, A), count(&g, A)), (if alt { 0 } else { -1 }, 3));
            }
            31024 => {
                g.write_life_total(B, 11);
                let x = toss(&mut g, &c.def, "3r", 0);
                let e = g.stack.iter().find(|e| e.object_id == x).unwrap();
                assert_eq!(e.targets.len(), 1);
                let Target::Player(p) = e.targets[0] else {
                    unreachable!()
                };
                assert_ne!(life(&g, p), 10);
                if alt {
                    g.write_life_total(p, 10);
                }
                let before = life(&g, p);
                resolve(&mut g);
                assert_eq!(life(&g, p), if alt { 0 } else { before });
            }
            65092 => {
                let s = put(&mut g, &c.def, A);
                g.write_life_total(A, 2);
                act(&mut g, A, vec![Effect::lose_life(if alt { 1 } else { 2 })]);
                sba(&mut g);
                assert_eq!(lost(&g, A), !alt);
                if alt {
                    assert!(
                        ironsmith::compute_legal_actions(&g, A).unwrap().iter().any(
                            |a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==s)
                        )
                    );
                }
            }
            62386 => {
                library(&mut g, A, if alt { 2 } else { 5 });
                spell(&mut g, &c.def, 3, vec![]);
                resolve(&mut g);
                assert_eq!(life(&g, A), 17);
                assert_eq!(g.player(A).unwrap().library.len(), 0);
                assert_eq!(hand(&g, A), if alt { 2 } else { 3 });
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "vermin" => vermin(c),
        "wave" => wave(c),
        "pay" => pay(c),
        "cast" => cast_cost(c),
        "enter" => enter(c),
        "halve" => halve(c),
        "multiply" => multiply(c),
        "set" => set(c),
        "gain" => gain(c),
        "limit" => limit(c),
        _ => unreachable!(),
    }
}
