//! Make B and C distinguishable. Choices made during resolution are verified
//! through the deciding player's prompt and through the resulting state.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo,
    CardType::*,
    ColorSet, CombatState, DecisionMaker, LegalAction, ManaCost, ManaSymbol, OptionalCostsPaid,
    StackEntry, Step, Target, TriggerQueue, Until, compute_legal_actions,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, NumberContext, PartitionContext, SelectObjectsContext,
        SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        check_and_apply_sbas, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    static_abilities::StaticAbilityId as Kw,
};
const C: PlayerId = PlayerId(2);
const BF: Zone = Zone::Battlefield;
const GY: Zone = Zone::Graveyard;
const H: Zone = Zone::Hand;
const L: Zone = Zone::Library;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct Pick {
    no: bool,
    players: Vec<PlayerId>,
    chosen: Vec<(PlayerId, usize)>,
    priority: Vec<ObjectId>,
    selectors: Vec<PlayerId>,
    questions: Vec<PlayerId>,
    target: Option<Target>,
    count: u32,
    split: Option<PlayerId>,
    limit: Option<usize>,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.questions.push(c.player);
        !self.no && c.can_accept
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        assert_eq!(c.player, B);
        self.count
    }
    fn decide_partition(&mut self, _: &GameState, c: &PartitionContext) -> Vec<ObjectId> {
        self.split = Some(c.player);
        vec![c.cards[0].0]
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if !c.player_choices.is_empty() && !self.players.is_empty() {
            let p = self.players.remove(0);
            let i = c
                .player_choices
                .iter()
                .position(|&id| id == p)
                .expect("eligible opponent");
            self.chosen
                .push((c.player, g.player(A).unwrap().hand.len()));
            return vec![i];
        }
        First.decide_options(g, c)
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.selectors.push(c.player);
        let mut ids: Vec<_> = c
            .candidates
            .iter()
            .filter(|i| i.legal)
            .map(|i| i.id)
            .collect();
        ids.sort_by_key(|id| {
            self.priority
                .iter()
                .position(|v| v == id)
                .unwrap_or(usize::MAX)
        });
        let n = self.limit.unwrap_or(if self.no {
            c.min
        } else {
            c.max.unwrap_or(ids.len())
        });
        ids.truncate(n.max(c.min).min(c.max.unwrap_or(ids.len())));
        ids
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(t) = self.target {
            assert!(c.requirements[0].legal_targets.contains(&t));
            vec![t]
        } else {
            First.decide_targets(g, c)
        }
    }
}
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn pick(p: PlayerId) -> Pick {
    Pick {
        players: vec![p],
        ..Default::default()
    }
}
fn real(r: &str, n: &str) -> CardDefinition {
    subject(&json!({"route":r,"faces":[n]})).remove(0)
}
fn body(t: i32) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Creature])
        .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Green]))
        .power_toughness(PowerToughness::fixed(2, t))
}
fn add(g: &mut GameState, p: PlayerId, z: Zone, n: usize) -> Vec<ObjectId> {
    (0..n)
        .map(|_| g.create_object_from_definition(&body(3).build(), p, z))
        .collect()
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn hp(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn refresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap();
}
fn change(g: &mut GameState, x: ObjectId, p: PlayerId) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(
            src,
            A,
            EffectTarget::Specific(x),
            Modification::ChangeController(p),
        )
        .until(Until::EndOfTurn),
    );
    refresh(g);
    assert_eq!(g.current_controller(x), Some(p));
}
fn resolve(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    refresh(g)
}
fn pop(g: &mut GameState) {
    resolve(g, &mut Pick::default())
}
fn queue(g: &mut GameState, dm: &mut Pick) {
    let mut q = ironsmith::TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
}
fn enter(g: &mut GameState, c: &Case, dm: &mut Pick) -> ObjectId {
    let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let k = g.object(x).unwrap().stable_id;
    g.push_to_stack(StackEntry::new(x, A));
    assert!(g.stack[0].targets.is_empty());
    resolve(g, dm);
    let id = g.find_object_by_stable_id(k).unwrap();
    assert!(g.battlefield.contains(&id));
    id
}
fn stage(g: &mut GameState, c: &Case, ts: Vec<Target>) -> ObjectId {
    let spell = c.def.spell_effect.is_some();
    let x = g.create_object_from_definition(
        &c.def,
        A,
        if spell {
            Zone::Stack
        } else if c.id == 60138 {
            GY
        } else {
            BF
        },
    );
    let mut e = if spell {
        StackEntry::new(x, A)
    } else {
        let mut ps = c.def.abilities.iter().filter_map(|a| match &a.kind {
            AbilityKind::Triggered(t) => Some(t.effects.clone()),
            AbilityKind::Activated(t) => Some(t.effects.clone()),
            _ => None,
        });
        let p = match c.id {
            45167 => ps.nth(1),
            47942 => c.def.abilities.iter().find_map(|a| {
                if let AbilityKind::Activated(t) = &a.kind {
                    Some(t.effects.clone())
                } else {
                    None
                }
            }),
            _ => ps.next(),
        }
        .unwrap();
        StackEntry::ability(x, A, p)
            .with_source_info(g.object(x).unwrap().stable_id, c.def.card.name.clone())
    };
    if c.id == 6781 {
        e = e.with_chosen_modes(Some(vec![2]));
    }
    if c.id == 64795 {
        e = e.with_x(2);
        g.object_mut(x).unwrap().x_value = Some(2);
    }
    if c.id == 69761 {
        let mut paid = OptionalCostsPaid::from_costs(&c.def.optional_costs);
        paid.pay_times(0, 1);
        g.object_mut(x).unwrap().optional_costs_paid = paid.clone();
        e = e.with_optional_costs_paid(paid);
    }
    g.push_to_stack(e.with_targets(ts));
    x
}
fn tribute(c: &Case) {
    for pay in [false, true] {
        let mut g = three();
        let b = add(&mut g, B, BF, 1)[0];
        let z = add(&mut g, C, BF, 1)[0];
        let mut dm = pick(B);
        dm.no = !pay;
        let x = enter(&mut g, c, &mut dm);
        assert_eq!(dm.questions, vec![B]);
        let n = match c.id {
            22696 => 1,
            60401 | 68337 => 3,
            _ => 2,
        };
        assert_eq!(g.counter_count(x, PLUS), if pay { n } else { 0 });
        dm.target = Some(Target::Player(C));
        queue(&mut g, &mut dm);
        assert_eq!(g.stack.len(), usize::from(!pay));
        if !pay {
            assert_eq!(
                g.stack[0].targets,
                if c.id == 58791 {
                    vec![Target::Player(C)]
                } else {
                    vec![]
                }
            );
            pop(&mut g);
            match c.id {
                58791 => assert!(g.battlefield.contains(&b) && !g.battlefield.contains(&z)),
                22696 | 24107 | 68337 => assert!(g.current_has_static_ability_id(x, Kw::Haste)),
                47242 => assert_eq!(g.battlefield.len(), 5),
                48733 => assert_eq!((hp(&g, B), hp(&g, C)), (15, 15)),
                60401 => assert_eq!(hp(&g, A), 24),
                47009 => assert!(g.stack.is_empty()),
                _ => unreachable!(),
            }
        }
    }
}
fn bolster(c: &Case) {
    let mut g = game();
    let x = creature(&mut g, "Host", 1, 2);
    let n = if matches!(c.id, 46994 | 47002) { 2 } else { 1 };
    if c.id == 289 {
        let enchant = g.create_object_from_definition(
            &CardDefinitionBuilder::new(CardId::new(), "Enchanted")
                .card_types(vec![Creature, Enchantment])
                .power_toughness(PowerToughness::fixed(1, 1))
                .build(),
            A,
            BF,
        );
        stage(&mut g, c, vec![Target::Player(A)]);
        pop(&mut g);
        assert!(!g.battlefield.contains(&enchant));
        assert_eq!(g.counter_count(x, PLUS), 1);
        return;
    } else if n == 2 {
        let d = c
            .faces
            .iter()
            .find(|d| d.card.name.contains("Autobot Leader"))
            .unwrap();
        let s = g.create_object_from_definition(d, A, BF);
        let p = d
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
        g.push_to_stack(StackEntry::ability(s, A, p));
    } else {
        let s = g.create_object_from_definition(&c.def, A, BF);
        assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
        g.remove_summoning_sickness(x);
        fund(&mut g, "w");
        refresh(&mut g);
        let a = compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
            .unwrap();
        act(&mut g, A, a, &mut First).unwrap();
    }
    assert!(g.stack[0].targets.is_empty());
    let mut h = g.clone();
    pop(&mut h);
    assert_eq!(h.counter_count(x, PLUS), n);
    let y = g.create_object_from_definition(
        &body(2).shroud().protection_from(ColorSet::WHITE).build(),
        A,
        BF,
    );
    let mut dm = Pick {
        priority: vec![y],
        ..Default::default()
    };
    resolve(&mut g, &mut dm);
    assert_eq!(g.counter_count(y, PLUS), n);
    assert_eq!(g.counter_count(x, PLUS), 0);
}
fn resolving(c: &Case) {
    for opponent in [C, B] {
        let mut g = three();
        let skull = matches!(c.id, 59730 | 59732 | 59733 | 59734);
        let target = if skull {
            vec![Target::Object(add(&mut g, A, GY, 1)[0])]
        } else {
            vec![]
        };
        stage(&mut g, c, target);
        let mut dm = pick(opponent);
        if skull {
            let ids = add(&mut g, B, GY, 2);
            dm.priority.push(ids[1]);
            resolve(&mut g, &mut dm);
            assert_eq!(dm.chosen, vec![(A, 1)]);
            assert_eq!(hand(&g, A), 1);
            assert_eq!(hand(&g, B), usize::from(opponent == B));
            assert_eq!(hand(&g, C), 0);
            if opponent == B {
                assert!(dm.selectors.contains(&B));
                assert!(g.player(B).unwrap().graveyard.contains(&ids[0]));
            }
        } else {
            if c.id == 55995 {
                g.create_object_from_definition(
                    &real("thought-reflection", "Thought Reflection"),
                    A,
                    BF,
                );
            }
            add(&mut g, A, H, 2);
            add(&mut g, B, H, 1);
            add(&mut g, C, H, 5);
            add(&mut g, A, L, 9);
            resolve(&mut g, &mut dm);
            assert_eq!(dm.chosen, vec![(A, 2)]);
            assert_eq!(
                hand(&g, A),
                if opponent == B {
                    2
                } else if c.id == 55995 {
                    8
                } else {
                    5
                }
            );
        }
    }
}
fn offering(c: &Case) {
    let gl = matches!(c.id, 27437 | 27438);
    // With only three players, the final choice is forced.
    let mut g = if gl {
        GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20)
    } else {
        three()
    };
    let mut bodies = vec![];
    for p in [A, B, C] {
        add(&mut g, p, L, 4);
        if !(p == B && matches!(c.id, 27438 | 32954)) {
            let id = add(&mut g, p, BF, 1)[0];
            g.tap(id);
            bodies.push(id);
        }
    }
    let mut dm = Pick {
        players: if gl { vec![B, C, A] } else { vec![B, C] },
        ..Default::default()
    };
    if gl {
        if c.id == 27437 {
            dm.priority = add(&mut g, B, BF, 1);
        }
        stage(&mut g, c, vec![]);
        resolve(&mut g, &mut dm);
        if c.id == 27437 {
            assert!(dm.selectors.contains(&B));
            assert_eq!(g.counter_count(dm.priority[0], PLUS), 2);
        }
        assert_eq!(hand(&g, C), 1);
        assert_eq!(
            g.battlefield
                .iter()
                .filter(
                    |&&x| g.object(x).unwrap().kind == ironsmith::ObjectKind::Token
                        && g.current_controller(x) == Some(A)
                )
                .count(),
            2
        );
    } else {
        let ga = add(&mut g, A, GY, 2);
        let gc = add(&mut g, C, GY, 2);
        dm.priority = vec![ga[1], gc[1]];
        stage(&mut g, c, vec![]);
        resolve(&mut g, &mut dm);
        let totals = [A, B, C].map(|p| {
            g.battlefield
                .iter()
                .filter(|&&id| g.current_controller(id) == Some(p))
                .count()
        });
        match c.id {
            6053 => {
                assert_eq!(totals, [4, 4, 1]);
                assert_eq!([A, B, C].map(|p| hp(&g, p)), [28, 20, 22]);
            }
            33412 => {
                assert_eq!([A, B, C].map(|p| hand(&g, p)), [3, 3, 0]);
                assert_eq!(
                    bodies.iter().map(|&x| g.is_tapped(x)).collect::<Vec<_>>(),
                    vec![false, true, false]
                );
            }
            64795 => assert_eq!(totals, [4, 2, 3]),
            32954..=32956 => {
                assert_eq!(
                    [A, B, C].map(|p| hand(&g, p)),
                    [2, if c.id == 32954 { 0 } else { 2 }, 0]
                );
                assert_eq!(totals, [1, 0, 2]);
                assert!(!g.player(A).unwrap().graveyard.contains(&ga[1]));
                assert!(!g.player(C).unwrap().graveyard.contains(&gc[1]));
                assert!(g.player(C).unwrap().graveyard.contains(&gc[0]));
                if c.id == 32956 {
                    assert!(dm.selectors.ends_with(&[A, C]));
                }
            }
            _ => unreachable!(),
        }
    }
    assert!(dm.players.is_empty());
    assert!(dm.chosen.iter().all(|(p, _)| *p == A));
}
fn upkeep(g: &mut GameState, p: PlayerId) {
    g.turn.active_player = p;
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    let mut q = ironsmith::TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn entering(c: &Case) {
    let mut g = three();
    let mut dm = pick(B);
    if c.id == 54685 {
        g.player_mut(A).unwrap().life = 26;
        g.player_mut(C).unwrap().life = 17;
        let x = enter(&mut g, c, &mut dm);
        assert!(dm.chosen.is_empty());
        assert_eq!(g.calculated_power(x), Some(6));
        g.gain_life(C, 6);
        refresh(&mut g);
        assert_eq!(g.calculated_power(x), Some(3));
        assert_eq!(g.calculated_toughness(x), Some(3));
        return;
    }
    let cards = if c.id == 6542 { 6 } else { 5 };
    add(&mut g, B, H, cards);
    add(&mut g, C, H, 3);
    add(&mut g, B, GY, 2);
    add(&mut g, C, GY, 1);
    add(&mut g, B, BF, 2);
    add(&mut g, C, BF, 1);
    let x = enter(&mut g, c, &mut dm);
    assert_eq!(dm.chosen.len(), 1);
    if c.id == 9596 {
        assert_eq!(g.counter_count(x, CounterType::MinusOneMinusOne), 2);
        return;
    }
    if c.id == 46024 {
        add(&mut g, B, L, 2);
        for n in [2, 1, 0] {
            assert_eq!(g.calculated_toughness(x), Some(n));
            if n != 0 {
                g.draw_cards(B, 1);
                refresh(&mut g);
            }
        }
        for _ in 0..2 {
            let id = g.player(B).unwrap().hand[0];
            g.move_object_by_effect(id, GY).unwrap();
        }
        check_and_apply_sbas(&mut g, &mut TriggerQueue::new()).unwrap();
        assert!(g.battlefield.contains(&x));
        assert_eq!(g.calculated_toughness(x), Some(2));
        return;
    }
    if c.id == 46026 {
        assert_eq!(g.calculated_power(x), Some(2));
        change(&mut g, x, B);
        assert_eq!(g.calculated_power(x), Some(2));
        add(&mut g, B, H, 1);
        refresh(&mut g);
        assert_eq!(g.calculated_power(x), Some(1));
    } else {
        assert_eq!(c.id, 6542);
        upkeep(&mut g, B);
        assert_eq!(g.stack.len(), 1);
        let mut h = g.clone();
        pop(&mut h);
        assert_eq!(hp(&h, B), 18);
        for _ in 0..2 {
            let id = g.player(B).unwrap().hand[0];
            g.move_object_by_effect(id, GY).unwrap();
        }
        pop(&mut g);
        assert_eq!(hp(&g, B), 20);
    }
}
fn victim(c: &Case) {
    let mut g = game();
    if c.id == 33551 {
        let s = g.create_object_from_definition(&c.def, A, H);
        add(&mut g, A, L, 4);
        fund(&mut g, "2u");
        let can = |g: &GameState| {
            compute_legal_actions(g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==s))
        };
        let mut h = g.clone();
        h.create_object_from_definition(&real("leyline-of-sanctity", "Leyline of Sanctity"), B, BF);
        refresh(&mut h);
        assert!(can(&h).is_none());
        let a = can(&g).unwrap();
        act(&mut g, A, a, &mut First).unwrap();
        assert_eq!(g.stack[0].targets, vec![Target::Player(B)]);
        return;
    }
    if c.id == 3140 {
        g.turn.active_player = B;
        g.turn.phase = Phase::Ending;
        g.turn.step = Some(Step::End);
    }
    let ts = if matches!(c.id, 3140 | 45167) {
        vec![]
    } else {
        vec![Target::Player(B)]
    };
    if c.id == 3140 {
        g.create_object_from_definition(&c.def, A, BF);
        let mut q = ironsmith::TriggerQueue::new();
        ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        assert_eq!(g.stack.len(), 1);
        assert!(g.stack[0].targets.is_empty());
    } else {
        stage(&mut g, c, ts);
    }
    let mut dm = Pick::default();
    if c.id == 18822 {
        add(&mut g, A, L, 1);
        for no in [true, false] {
            let mut h = g.clone();
            let mut dm = Pick {
                no,
                limit: Some(1),
                ..Default::default()
            };
            resolve(&mut h, &mut dm);
            assert_eq!(h.battlefield.len(), 1);
            assert_eq!(
                h.current_controller(h.battlefield[0]),
                Some(if no { A } else { B })
            );
        }
        return;
    }
    if matches!(c.id, 45167 | 47942 | 28371) {
        let z = if c.id == 28371 { GY } else { H };
        let ids = add(&mut g, B, z, 3);
        dm.priority = vec![ids[2], ids[1]];
        let key = g.object(ids[2]).unwrap().stable_id;
        resolve(&mut g, &mut dm);
        assert_eq!(g.exile.len(), if c.id == 45167 { 2 } else { 1 });
        assert!(g.exile.contains(&g.find_object_by_stable_id(key).unwrap()));
        assert!(dm.selectors.contains(&B));
        return;
    }
    if c.id == 63186 {
        add(&mut g, B, GY, 2);
        let mut h = g.clone();
        pop(&mut h);
        assert_eq!(h.exile.len(), 2);
    }
    let a = add(&mut g, B, BF, 2);
    let x = g.create_object_from_definition(&body(3).shroud().build(), B, BF);
    dm.priority = vec![x, a[1]];
    if c.id == 6781 {
        let mut cs = CombatState::default();
        for id in [x, a[0]] {
            cs.attackers.push(AttackerInfo {
                creature: id,
                target: AttackTarget::Player(A),
            });
        }
        g.turn.active_player = B;
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        g.combat = Some(cs);
    }
    if matches!(c.id, 11282 | 11283) {
        for n in [1, 5] {
            for no in [true, false] {
                let mut h = g.clone();
                let mut dm = Pick {
                    count: n,
                    no,
                    priority: vec![x],
                    ..Default::default()
                };
                resolve(&mut h, &mut dm);
                assert_eq!(hp(&h, B), if no { 20 } else { 20 - n as i32 });
                assert_eq!(h.battlefield.len(), if no && n == 1 { 1 } else { 3 });
                if no && n == 1 {
                    assert!(dm.selectors.contains(&B));
                    assert!(h.battlefield.contains(&x));
                }
            }
        }
        return;
    }
    resolve(&mut g, &mut dm);
    assert!(dm.selectors.contains(&B));
    match c.id {
        3140 => assert!(
            !g.battlefield.contains(&a[0])
                && g.battlefield.contains(&x)
                && g.battlefield.contains(&a[1])
        ),
        6781 => {
            assert!(!g.battlefield.contains(&x));
            assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
        }
        31820 => assert!(g.current_has_static_ability_id(x, Kw::Deathtouch)),
        63186 => {
            assert!(!g.battlefield.contains(&x));
            assert_eq!(g.exile.len(), 3);
        }
        _ => unreachable!(),
    }
}
fn secret(c: &Case) {
    let mut g = three();
    let x = enter(&mut g, c, &mut pick(B));
    queue(&mut g, &mut pick(B));
    if c.id == 62253 {
        resolve(&mut g, &mut pick(B));
    }
    let other = add(&mut g, B, BF, 1)[0];
    if c.id == 20521 {
        let spell = g.create_object_from_definition(&real("shock", "Shock"), B, Zone::Stack);
        g.push_to_stack(StackEntry::new(spell, B).with_targets(vec![Target::Player(A)]));
    }
    if c.id == 62253 {
        let mut cs = CombatState::default();
        cs.attackers.push(AttackerInfo {
            creature: other,
            target: AttackTarget::Player(A),
        });
        g.combat = Some(cs);
        g.turn.active_player = B;
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
    }
    for p in [A, C] {
        if p == C {
            change(&mut g, x, C);
            if c.id == 62253 {
                g.combat.as_mut().unwrap().attackers[0].target = AttackTarget::Player(C);
            }
        }
        g.turn.priority_player = Some(p);
        refresh(&mut g);
        let can = compute_legal_actions(&g, p)
            .unwrap()
            .iter()
            .any(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x));
        assert_eq!(
            can,
            p == A,
            "only the original controller chose an opponent"
        );
    }
}
fn grave(c: &Case) {
    if c.id == 69761 {
        for n in [0, 2] {
            let mut g = game();
            let y = creature(&mut g, "Witness", 6, 7);
            for _ in 0..n {
                g.create_object_from_definition(&real("shock", "Shock"), A, GY);
            }
            stage(&mut g, c, vec![Target::Object(y)]);
            pop(&mut g);
            assert_eq!(g.calculated_power(y), Some(4 - n));
            assert_eq!(g.player(A).unwrap().graveyard.len(), n as usize + 1);
        }
        return;
    }
    let pia = c.id == 48998;
    let mut g = game();
    g.create_object_from_definition(&c.def, A, BF);
    let p = if pia { A } else { B };
    let x = g.create_object_from_definition(
        &CardDefinitionBuilder::new(CardId::new(), "Relic")
            .card_types(vec![Artifact])
            .build(),
        p,
        BF,
    );
    let k = g.object(x).unwrap().stable_id;
    let dead = g.move_object_by_effect(x, GY).unwrap();
    queue(
        &mut g,
        &mut Pick {
            target: Some(Target::Player(B)),
            ..Default::default()
        },
    );
    assert_eq!(g.stack.len(), 1);
    for no in [false, true] {
        let mut h = g.clone();
        let mut dm = Pick {
            no,
            ..Default::default()
        };
        resolve(&mut h, &mut dm);
        let y = h.find_object_by_stable_id(k).unwrap();
        assert_eq!(
            h.object(y).unwrap().zone,
            if !no {
                GY
            } else if pia {
                H
            } else {
                BF
            }
        );
        assert_eq!(hp(&h, B), if no { 20 } else { 17 });
        assert!(dm.questions.contains(&B));
        if no && !pia {
            assert_eq!(h.current_controller(y), Some(A));
        }
    }
    if pia {
        g.move_object_by_effect(dead, Zone::Exile).unwrap();
        resolve(
            &mut g,
            &mut Pick {
                no: true,
                ..Default::default()
            },
        );
        assert!(g.player(A).unwrap().hand.is_empty());
    }
}
fn piles(c: &Case) {
    let mut g = three();
    let grave = c.id == 7816;
    let n = if c.id == 71318 { 4 } else { 5 };
    let ids = add(&mut g, A, if grave { GY } else { L }, n);
    let pile_cards: Vec<_> = ids.iter().map(|id| g.object(*id).unwrap().stable_id).collect();
    let ts = if grave {
        ids.into_iter().map(Target::Object).collect()
    } else {
        vec![]
    };
    stage(&mut g, c, ts);
    assert!(
        g.stack[0]
            .targets
            .iter()
            .all(|t| matches!(t, Target::Object(_)))
    );
    for p in [B, C] {
        let mut h = g.clone();
        let mut dm = pick(p);
        dm.limit = Some(1);
        resolve(&mut h, &mut dm);
        assert_eq!(dm.chosen.len(), 1);
        // ChooseObjectsEffect also implements pile division through an object prompt.
        assert_eq!(
            dm.split.or_else(|| dm.selectors.first().copied()),
            Some(if c.id == 62579 { A } else { p })
        );
        // The resolved spell also goes to the graveyard. Verify the
        // destination of every original pile card by physical identity.
        if matches!(c.id, 7816 | 62579) {
            // Split off one card and choose pile one. The other four
            // join the spell itself in the graveyard.
            assert_eq!(if grave { h.battlefield.len() } else { hand(&h, A) }, 1);
            assert_eq!(h.player(A).unwrap().graveyard.len(), n);
        }
        for &key in &pile_cards {
            let id = h.find_object_by_stable_id(key).unwrap();
            assert!(h.player(A).unwrap().graveyard.contains(&id)
                || if grave {
                    h.battlefield.contains(&id)
                } else {
                    h.player(A).unwrap().hand.contains(&id)
                });
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "tribute" => tribute(c),
        "bolster" => bolster(c),
        "resolving" => resolving(c),
        "offering" => offering(c),
        "entering" => entering(c),
        "victim" => victim(c),
        "secret" => secret(c),
        "grave" => grave(c),
        "piles" => piles(c),
        _ => unreachable!(),
    }
}
