//! Announce modal spells via the priority loop, deliberately selecting later
//! modes first. Observe both the announced order and the resulting game.
use super::myriad::act;
use super::*;
use CardType::{Artifact, Creature, Enchantment, Land};
use CounterType::PlusOnePlusOne as Plus;
use Target::{Object as O, Player as P};
use Zone::{Battlefield as BF, Exile, Graveyard as GY, Hand, Library, Stack};
use ironsmith::{
    DecisionMaker, EffectContext, LegalAction, ManaSymbol, StackEntry, StaticAbility, Subtype,
    Target, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, NumberContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{resolve_stack_entry_with, try_drain_pending_trigger_events},
};
#[derive(Default)]
struct Menu {
    modes: Vec<usize>,
    ts: Vec<Target>,
    legal: Vec<usize>,
    weights: Vec<u32>,
    repeat: bool,
    max: usize,
    pick: Option<ObjectId>,
    resolving: bool,
    x: bool,
    announce_x: bool,
    excluded: Option<Target>,
}
impl DecisionMaker for Menu {
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if c.description.to_lowercase().contains("choose mode") {
            assert!(!self.resolving);
            assert!(self.weights.is_empty());
            self.weights = c.options.iter().map(|o| o.point_cost).collect();
            self.repeat = c.options.iter().all(|o| o.repeatable);
            self.max = c.max;
            self.legal = c
                .options
                .iter()
                .filter(|o| o.legal)
                .map(|o| o.index)
                .collect();
            self.modes.clone()
        } else if self.resolving
            && let Some(o) = c
                .options
                .iter()
                .find(|o| o.description.eq_ignore_ascii_case("artifact"))
        {
            vec![o.index]
        } else {
            First.decide_options(g, c)
        }
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        if !self.resolving {
            assert!(!self.weights.is_empty(), "modes precede targets");
        }
        if self.x {
            assert!(self.announce_x);
        }
        if let Some(t) = self.excluded {
            assert!(!c.requirements.iter().any(|r| r.legal_targets.contains(&t)));
        }
        for t in &self.ts {
            assert!(
                c.requirements.iter().any(|r| r.legal_targets.contains(t)),
                "missing {t:?}"
            );
        }
        // The casting UI can ask for targets in the order the modes were
        // clicked. Bind the intended objects to those slots, retaining their
        // order within identical repeated modes. Resolution still has to
        // execute the printed order with the correct targets.
        if !self.resolving && self.ts.len() == c.requirements.len() && self.ts.len() <= 4 {
            fn bind(c: &TargetsContext, available: &[Target], chosen: &mut Vec<Target>) -> bool {
                if available.is_empty() {
                    return ironsmith::targeting::assigned_target_ranges(&c.requirements, chosen)
                        .is_some();
                }
                for (i, &t) in available.iter().enumerate() {
                    if !c.requirements[chosen.len()].legal_targets.contains(&t) {
                        continue;
                    }
                    let mut rest = available.to_vec();
                    rest.remove(i);
                    chosen.push(t);
                    if bind(c, &rest, chosen) {
                        return true;
                    }
                    chosen.pop();
                }
                false
            }
            let mut order = vec![];
            if bind(c, &self.ts, &mut order) {
                self.ts = order;
            }
        }
        self.ts.clone()
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        if self.x {
            assert!(
                !self.weights.is_empty(),
                "X requested before mode: {}",
                c.description
            );
            self.announce_x = true;
        }
        2.clamp(c.min, c.max)
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if let Some(id) = self.pick
            && c.candidates.iter().any(|o| o.legal && o.id == id)
        {
            return vec![id];
        }
        if self.resolving {
            return c
                .candidates
                .iter()
                .filter(|o| o.legal)
                .take(c.min.max(1))
                .map(|o| o.id)
                .collect();
        }
        First.decide_objects(g, c)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.resolving && c.can_accept
    }
}
fn announce(g: &mut GameState, c: &Case, m: &[usize], ts: Vec<Target>) -> Menu {
    let s = g.create_object_from_definition(&c.def, A, Hand);
    for pip in c.def.card.mana_cost.as_ref().unwrap().pips() {
        let (sym, n) = match pip[0] {
            ManaSymbol::Generic(n) => (ManaSymbol::Colorless, n as u32),
            ManaSymbol::X => (ManaSymbol::Colorless, 2),
            v => (v, 1),
        };
        g.player_mut(A).unwrap().mana_pool.add(sym, n);
    }
    g.turn.priority_player = Some(A);
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==s))
        .expect("castable modal spell");
    let mut dm = Menu {
        modes: m.to_vec(),
        ts,
        x: c.id == 34315,
        ..Default::default()
    };
    act(g, A, a, &mut dm).unwrap();
    let e = g.stack.last().unwrap();
    let mut ordered = m.to_vec();
    ordered.sort_unstable();
    assert_eq!(e.chosen_modes.as_deref(), Some(ordered.as_slice()));
    assert_eq!(e.targets, dm.ts);
    assert!(!dm.weights.is_empty());
    assert!(m.iter().all(|v| dm.legal.contains(v)));
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    dm
}
fn finish(g: &mut GameState, dm: &mut Menu) {
    dm.resolving = true;
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn obj(g: &mut GameState, p: PlayerId, t: CardType, z: Zone) -> ObjectId {
    let mut d = CardDefinitionBuilder::new(CardId::new(), "Piece").card_types(vec![t]);
    if t == Creature {
        d = d.power_toughness(PowerToughness::fixed(2, 8));
    }
    g.create_object_from_definition(&d.build(), p, z)
}
fn pile(g: &mut GameState, p: PlayerId) {
    for _ in 0..6 {
        obj(g, p, Land, Library);
    }
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|id| g.object(*id).unwrap().kind == ironsmith::ObjectKind::Token)
        .collect()
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn real(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace(',',"").replace([' ','\''],"-"),"faces":[n]}))
        .remove(0)
}
fn shroud(g: &mut GameState, id: ObjectId) {
    use ironsmith::{
        EffectExecutor, Modification, StaticAbility, Until, continuous::EffectTarget,
        effects::ApplyContinuousEffect,
    };
    ApplyContinuousEffect::new(
        EffectTarget::Specific(id),
        Modification::AddAbility(StaticAbility::shroud()),
        Until::EndOfTurn,
    )
    .execute(g, &mut EffectContext::new_default(id, A))
    .unwrap();
    g.refresh_continuous_state().unwrap();
}
fn pawprints(c: &Case) {
    let mut g = game();
    pile(&mut g, A);
    for _ in 0..6 {
        obj(&mut g, A, Creature, BF);
    }
    for n in [1, 5] {
        let mut dm = announce(&mut g, c, &vec![0; n], vec![]);
        assert_eq!(dm.weights, [1, 2, 3]);
        assert_eq!(dm.max, 5);
        assert!(dm.repeat);
        let before = (g.battlefield.len(), hand(&g, A), tokens(&g).len());
        finish(&mut g, &mut dm);
        match c.id {
            57149 => assert_eq!(
                g.battlefield
                    .iter()
                    .map(|&x| g.counter_count(x, Plus))
                    .sum::<u32>(),
                if n == 1 { 1 } else { 6 }
            ),
            57160 => assert_eq!(g.battlefield.len() + n, before.0),
            57173 => assert_eq!(hand(&g, A), before.1 + n),
            _ => assert_eq!(tokens(&g).len(), before.2 + n),
        }
    }
}
fn timing(c: &Case) {
    let mut g = game();
    match c.id {
        57143 | 57172 | 26985 => {
            let mut dm = announce(
                &mut g,
                c,
                match c.id {
                    57143 => &[1, 0],
                    57172 => &[1],
                    _ => &[2, 0],
                },
                vec![],
            );
            let late = creature(&mut g, "Late", 4, 6);
            shroud(&mut g, late);
            dm.pick = Some(late);
            let a = obj(&mut g, A, Artifact, BF);
            let e = obj(&mut g, A, Enchantment, BF);
            obj(&mut g, A, Creature, GY);
            finish(&mut g, &mut dm);
            if c.id == 57172 {
                let ts = tokens(&g);
                assert_eq!(ts.len(), 1);
                assert_eq!(g.current_name(ts[0]).unwrap(), "Late");
            } else {
                assert_eq!(
                    g.counter_count(late, Plus),
                    if c.id == 57143 { 1 } else { 2 }
                );
                if c.id == 57143 {
                    assert!(!g.battlefield.contains(&a));
                    assert!(g.battlefield.contains(&e));
                } else {
                    assert_eq!(hand(&g, A), 1);
                }
            }
        }
        36262 => {
            let mut dm = announce(&mut g, c, &[1, 0], vec![]);
            finish(&mut g, &mut dm);
            let x = tokens(&g)[0];
            assert_eq!(g.counter_count(x, Plus), 1);
            assert!(g.object_has_ability(x, &StaticAbility::double_strike()));
        }
        13489 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Cave")
                .card_types(vec![Land])
                .subtypes(vec![Subtype::Cave])
                .build();
            g.create_object_from_definition(&d, A, Library);
            let mut dm = announce(&mut g, c, &[1, 1, 0], vec![]);
            finish(&mut g, &mut dm);
            assert_eq!(g.battlefield.len(), 1);
            let x = g.battlefield[0];
            assert_eq!(g.current_power(x), Some(6));
            assert!(g.is_tapped(x));
        }
        57180 => {
            pile(&mut g, A);
            let mut dm = announce(&mut g, c, &[1, 0, 1], vec![]);
            finish(&mut g, &mut dm);
            let t = tokens(&g);
            assert_eq!(t.len(), 1);
            assert!(g.is_tapped(t[0]));
            assert_eq!(g.exile.len(), 4);
        }
        57191 => {
            for reverse in [false, true] {
                let mut h = game();
                pile(&mut h, A);
                pile(&mut h, B);
                let mut ids = [obj(&mut h, A, Artifact, BF), obj(&mut h, B, Creature, BF)];
                if reverse {
                    ids.reverse()
                }
                let keys = ids.map(|x| h.object(x).unwrap().stable_id);
                let mut dm = announce(&mut h, c, &[1, 1, 0], ids.map(O).to_vec());
                finish(&mut h, &mut dm);
                assert_eq!(tokens(&h).len(), 1);
                assert_eq!((hand(&h, A), hand(&h, B)), (1, 1));
                assert_eq!(
                    h.exile.as_slice(),
                    &keys.map(|k| h.find_object_by_stable_id(k).unwrap())
                );
            }
        }
        57185 => {
            let mut dm = announce(&mut g, c, &[2], vec![]);
            finish(&mut g, &mut dm);
            assert!(g.stack.is_empty());
            let x = obj(&mut g, B, Creature, BF);
            let s = g.create_object_from_definition(&real("Ornithopter"), A, Hand);
            let action = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==s))
                .unwrap();
            dm.ts = vec![O(x)];
            act(&mut g, A, action, &mut dm).unwrap();
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack[1].targets, vec![O(x)]);
            assert_eq!(g.damage_on(x), 0);
            finish(&mut g, &mut dm);
            assert_eq!(g.damage_on(x), 2);
        }
        _ => unreachable!(),
    }
}
// Run the printed-order control before clicking later modes first. Keep
// game objects, mana and intended targets identical between both branches.
fn choose(printed: bool, g: &mut GameState, c: &Case, m: &[usize], ts: Vec<Target>) -> Menu {
    let mut modes = m.to_vec();
    if printed {
        modes.sort_unstable();
    }
    announce(g, c, &modes, ts)
}
fn legal(c: &Case, printed: bool) {
    let mut g = game();
    match c.id {
        3111..=3113 | 8730 => {
            let mode = usize::from(c.id != 8730);
            for mask in 0..3 {
                let mut h = game();
                if mask & 1 != 0 {
                    obj(&mut h, A, Creature, BF);
                }
                if mask & 2 != 0 {
                    obj(&mut h, B, Creature, BF);
                }
                let dm = choose(printed, &mut h, c, &[if mode == 0 { 2 } else { 0 }], vec![]);
                assert!(!dm.legal.contains(&mode));
            }
            let a = obj(&mut g, A, Creature, BF);
            let b = obj(&mut g, B, Creature, BF);
            let mut dm = choose(printed, &mut g, c, &[mode], vec![O(a), O(b)]);
            for mask in 0..3 {
                let mut h = g.clone();
                if mask != 0 {
                    shroud(&mut h, if mask == 1 { a } else { b });
                }
                finish(&mut h, &mut dm);
                assert_eq!(h.damage_on(b), if mask == 0 { 3 } else { 0 });
                assert_eq!(h.counter_count(a, Plus), u32::from(mode == 1 && mask != 1));
            }
        }
        8269 | 24064 | 15558 | 10149 | 10150 => {
            let casualties = matches!(c.id, 10149 | 10150);
            for mask in 1..=3 {
                let mut h = game();
                let a = match c.id {
                    8269 => h.create_object_from_definition(
                        &CardDefinitionBuilder::new(CardId::new(), "Flyer")
                            .card_types(vec![Creature])
                            .flying()
                            .power_toughness(PowerToughness::fixed(1, 8))
                            .build(),
                        A,
                        BF,
                    ),
                    15558 => obj(&mut h, A, Enchantment, GY),
                    _ => obj(&mut h, A, Artifact, BF),
                };
                let b = obj(
                    &mut h,
                    A,
                    match c.id {
                        15558 => Enchantment,
                        24064 => Land,
                        _ => Creature,
                    },
                    BF,
                );
                if mask & 1 == 0 {
                    if c.id == 15558 {
                        h.move_object_by_effect(a, Exile).unwrap();
                    } else {
                        shroud(&mut h, a);
                    }
                }
                if mask & 2 == 0 {
                    shroud(&mut h, b);
                }
                let mut dm = choose(
                    printed,
                    &mut h,
                    c,
                    match mask {
                        1 => &[0],
                        2 => &[1],
                        _ => &[1, 0],
                    },
                    [a, b]
                        .into_iter()
                        .enumerate()
                        .filter(|(i, _)| mask & (1 << i) != 0)
                        .map(|(_, x)| O(x))
                        .collect(),
                );
                assert_eq!(dm.legal.contains(&0), mask & 1 != 0);
                assert_eq!(dm.legal.contains(&1), mask & 2 != 0);
                assert!(!dm.repeat);
                if mask == 3 && c.id == 15558 {
                    for lost in 1..=3 {
                        let mut trial = h.clone();
                        if lost & 1 != 0 {
                            trial.move_object_by_effect(a, Exile).unwrap();
                        }
                        if lost & 2 != 0 {
                            shroud(&mut trial, b);
                        }
                        assert_eq!(
                            ironsmith::game_loop::validate_stack_entry_targets(
                                &trial,
                                &trial.stack[0]
                            )
                            .unwrap()
                            .2,
                            lost == 3
                        );
                        finish(&mut trial, &mut dm);
                        assert_eq!(hand(&trial, A), usize::from(lost & 1 == 0));
                        assert_eq!(trial.battlefield.contains(&b), lost & 2 != 0);
                    }
                }
                let keys = [a, b].map(|x| h.object(x).map(|o| o.stable_id));
                finish(&mut h, &mut dm);
                if c.id == 8269 {
                    assert_eq!(
                        [a, b].map(|x| h.damage_on(x)),
                        [1, 2].map(|k| if mask & k != 0 { 3 } else { 0 })
                    );
                } else {
                    if c.id != 15558 {
                        assert_eq!(h.battlefield.contains(&a), mask & 1 == 0);
                    }
                    assert_eq!(h.battlefield.contains(&b), mask & 2 == 0);
                    if casualties && mask == 3 {
                        let v = &h.player(A).unwrap().graveyard;
                        assert!(
                            v.iter()
                                .position(|x| h.object(*x).unwrap().stable_id == keys[0].unwrap())
                                .unwrap()
                                < v.iter()
                                    .position(
                                        |x| h.object(*x).unwrap().stable_id == keys[1].unwrap()
                                    )
                                    .unwrap()
                        );
                    }
                }
            }
        }
        34291 | 43323 | 18633 => {
            let a = obj(&mut g, A, Creature, BF);
            let b = obj(&mut g, B, Creature, BF);
            let mut dm = match c.id {
                34291 => choose(printed, &mut g, c, &[1], vec![O(a), O(b)]),
                43323 => choose(printed, &mut g, c, &[0], vec![O(a)]),
                _ => choose(printed, &mut g, c, &[2, 1], vec![P(B), O(a)]),
            };
            shroud(&mut g, b);
            finish(&mut g, &mut dm);
            assert_eq!(g.current_power(a), Some(if c.id == 34291 { 4 } else { 3 }));
            assert_eq!(g.current_power(b), Some(2));
            if c.id == 34291 {
                assert!(g.object_has_ability(a, &StaticAbility::trample()));
            }
            if c.id == 43323 {
                assert!(g.object_has_ability(a, &StaticAbility::indestructible()));
            }
        }
        _ => unreachable!(),
    }
}
fn repeated(c: &Case, printed: bool) {
    for reverse in [false, true] {
        let mut g = game();
        pile(&mut g, A);
        let (ty, z) = match c.id {
            13486 => (Enchantment, BF),
            19708 | 44186 | 44188 => (Creature, BF),
            _ => (Creature, GY),
        };
        let mut ids = [obj(&mut g, A, ty, z), obj(&mut g, A, ty, z)];
        if reverse {
            ids.reverse();
        }
        let keys = ids.map(|id| g.object(id).unwrap().stable_id);
        let mut ts = ids.map(O).to_vec();
        let modes = match c.id {
            13486 => vec![2, 2, 0],
            19708 | 44186 | 44188 => vec![2, 1, 1],
            49381 | 49382 => vec![3, 1, 1, 0],
            _ => {
                let x = obj(&mut g, A, Artifact, BF);
                ts.insert(0, O(x));
                vec![1, 1, 0]
            }
        };
        let mut dm = choose(printed, &mut g, c, &modes, ts);
        assert!(dm.repeat);
        if c.id == 49381 {
            for lost in 1..=2 {
                let mut h = g.clone();
                for id in &ids[..lost] {
                    h.move_object_by_effect(*id, Exile).unwrap();
                }
                finish(&mut h, &mut dm);
                assert_eq!(hand(&h, A), 2 - lost);
                assert_eq!(tokens(&h).len(), 2 - lost);
                assert_eq!(h.player(A).unwrap().life, if lost == 2 { 20 } else { 24 });
            }
        }
        finish(&mut g, &mut dm);
        let order = keys.map(|k| g.find_object_by_stable_id(k).unwrap());
        let p = g.player(A).unwrap();
        match c.id {
            13486 => assert_eq!(&p.graveyard[..2], &order),
            19708 => {
                assert_eq!(&g.battlefield[..2], &order);
                assert!(order.iter().all(|&id| g.is_tapped(id)));
                assert_eq!(tokens(&g).len(), 1);
            }
            44186 | 44188 => {
                assert_eq!(&p.hand[..2], &order);
                assert_eq!(p.hand.len(), 3);
            }
            49381 | 49382 => {
                assert_eq!(&p.hand[..], &order);
                assert_eq!(tokens(&g).len(), 1);
                assert_eq!(p.life, 24);
            }
            _ => {
                assert_eq!(&g.battlefield[..], &order);
                assert_eq!(p.graveyard.len(), 2);
            }
        }
    }
}
fn ordered(c: &Case, printed: bool) {
    let mut g = game();
    pile(&mut g, A);
    let (m, t) = match c.id {
        4092 => {
            obj(&mut g, A, Creature, BF);
            (vec![3, 1], vec![])
        }
        4380 => {
            g.create_object_from_definition(&real("Blood Artist"), A, BF);
            obj(&mut g, A, Creature, BF);
            g.create_object_from_definition(&real("Craw Wurm"), B, BF);
            (vec![3, 2], vec![])
        }
        18629 => {
            let a = obj(&mut g, A, Creature, BF);
            let b = obj(&mut g, B, Creature, BF);
            (vec![3, 2], vec![O(a), O(a), O(b)])
        }
        22814 | 23678 => {
            obj(&mut g, A, Artifact, BF);
            obj(&mut g, A, Creature, BF);
            obj(&mut g, A, Enchantment, GY);
            (
                if c.id == 22814 {
                    vec![3, 1, 0]
                } else {
                    vec![3, 0]
                },
                vec![],
            )
        }
        37327 => {
            let a = obj(&mut g, A, Creature, GY);
            (vec![1, 0], vec![O(a), P(A)])
        }
        46507 => (vec![3, 1], vec![]),
        50084 | 50085 => {
            let a = obj(&mut g, A, Artifact, BF);
            obj(&mut g, A, Creature, GY);
            (vec![2, 1], vec![O(a), P(A)])
        }
        54010 => {
            g.create_object_from_definition(&real("Karlov of the Ghost Council"), A, BF);
            (vec![2, 2, 2], vec![])
        }
        54011 => {
            let a = obj(&mut g, B, Enchantment, BF);
            (vec![2, 1, 0], vec![O(a)])
        }
        59205 => {
            let a = obj(&mut g, A, Creature, BF);
            (vec![2, 1], vec![O(a), O(a)])
        }
        63559 => {
            let a = g.create_object_from_definition(&real("Ornithopter"), B, Stack);
            g.push_to_stack(StackEntry::new(a, B));
            let b = g.create_object_from_definition(&real("Spirit of the Labyrinth"), A, BF);
            (vec![4, 2, 0], vec![O(a), O(b), P(A)])
        }
        72690 => {
            let a = obj(&mut g, A, Creature, BF);
            let b = obj(&mut g, A, Artifact, GY);
            (vec![1, 0, 0], vec![O(a), O(a), O(b)])
        }
        76094 => {
            let a = obj(&mut g, A, Creature, BF);
            let b = obj(&mut g, A, Creature, GY);
            (vec![2, 1, 0], vec![P(A), O(a), O(b)])
        }
        54836 => {
            let a = obj(&mut g, A, Creature, BF);
            obj(&mut g, B, Artifact, BF);
            (vec![3, 2, 0], vec![O(a), P(A), P(B)])
        }
        17901 => {
            obj(&mut g, A, Creature, BF);
            obj(&mut g, B, Creature, BF);
            (vec![1, 0], vec![])
        }
        _ => unreachable!(),
    };
    let mut dm = choose(printed, &mut g, c, &m, t);
    finish(&mut g, &mut dm);
    let p = g.player(A).unwrap();
    match c.id {
        4092 => {
            assert_eq!(g.current_power(g.battlefield[0]), Some(3));
            assert_eq!(g.player(B).unwrap().life, 17);
        }
        4380 => {
            assert!(g.battlefield.is_empty());
            assert_eq!(pending(&mut g).entries.len(), 2);
        }
        18629 => assert_eq!(
            [g.damage_on(g.battlefield[0]), g.damage_on(g.battlefield[1])],
            [2, 3]
        ),
        22814 | 23678 => {
            assert_eq!(p.graveyard.len(), 1);
            assert_eq!(g.exile.len(), if c.id == 22814 { 3 } else { 2 });
            assert_eq!(g.battlefield.len(), usize::from(c.id == 23678));
        }
        37327 => {
            assert!(p.hand.is_empty());
            assert_eq!(p.graveyard.len(), 2);
        }
        46507 => assert_eq!((p.life, p.hand.len()), (24, 1)),
        50084 | 50085 => {
            assert_eq!((p.library.len(), p.graveyard.len()), (8, 1));
            assert_eq!(g.current_name(p.graveyard[0]).unwrap(), "Primal Command");
        }
        54010 => {
            assert_eq!(p.life, 35);
            assert_eq!(pending(&mut g).entries.len(), 3);
        }
        54011 => assert_eq!((tokens(&g).len(), g.exile.len(), p.life), (1, 1, 25)),
        59205 => assert_eq!((p.hand.len(), g.battlefield.len()), (1, 0)),
        63559 => {
            assert!(g.stack.is_empty());
            assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
            assert_eq!(p.hand.len(), 2);
        }
        72690 => {
            assert_eq!(g.current_power(g.battlefield[0]), Some(6));
            assert_eq!(p.hand.len(), 1);
        }
        76094 => {
            assert_eq!(g.current_power(g.battlefield[0]), Some(0));
            assert_eq!((p.life, p.hand.len()), (19, 2));
        }
        54836 => {
            assert_eq!(g.current_power(g.battlefield[0]), Some(4));
            assert_eq!(tokens(&g).len(), 1);
            assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
        }
        17901 => {
            assert_eq!(g.battlefield.len(), 1);
            assert_eq!(g.current_power(g.battlefield[0]), Some(3));
        }
        _ => unreachable!(),
    }
}
fn partial(c: &Case, printed: bool) {
    for lost in [false, true] {
        let mut g = game();
        let a = obj(&mut g, A, Creature, BF);
        obj(&mut g, B, Creature, GY);
        let mut dm = match c.id {
            39631 => choose(printed, &mut g, c, &[2, 0], vec![O(a), P(B)]),
            68773 => choose(printed, &mut g, c, &[2, 0], vec![P(B)]),
            72686 => choose(printed, &mut g, c, &[3, 0], vec![P(A), P(B)]),
            _ => {
                let x = obj(&mut g, A, Land, if lost { GY } else { Library });
                let key = g.object(x).unwrap().stable_id;
                obj(&mut g, A, Creature, Library);
                obj(&mut g, A, Creature, Library);
                let mut dm = choose(printed, &mut g, c, &[3, 0], vec![P(A), P(B)]);
                finish(&mut g, &mut dm);
                assert_eq!(hand(&g, A), 1);
                assert_eq!(
                    g.object(g.player(A).unwrap().hand[0]).unwrap().stable_id,
                    key
                );
                continue;
            }
        };
        if lost {
            g.create_object_from_definition(&real("Leyline of Sanctity"), B, BF);
            shroud(&mut g, a);
        }
        finish(&mut g, &mut dm);
        let n = usize::from(!lost);
        match c.id {
            39631 => {
                assert_eq!(tokens(&g).len(), n);
                assert_eq!(g.damage_on(a), 3 * n as u32);
                assert_eq!(g.player(B).unwrap().life, 20 + 3 * n as i32);
            }
            68773 => {
                assert_eq!(tokens(&g).len(), 2 * n);
                assert_eq!(g.exile.len(), n);
                assert_eq!(g.player(A).unwrap().life, 20 + n as i32);
            }
            _ => {
                assert_eq!(tokens(&g).len(), 2);
                assert_eq!(g.player(B).unwrap().life, 20 + 3 * n as i32);
            }
        }
    }
}
fn blast(c: &Case) {
    for mode in 0..2 {
        let mut g = game();
        if c.id == 34315 {
            pile(&mut g, A);
            let mut dm = announce(
                &mut g,
                c,
                &[mode],
                if mode == 0 { vec![] } else { vec![P(B)] },
            );
            assert!(dm.announce_x);
            finish(&mut g, &mut dm);
            assert_eq!(hand(&g, A), if mode == 0 { 2 } else { 0 });
            assert_eq!(g.player(B).unwrap().life, if mode == 0 { 20 } else { 18 });
            continue;
        }
        if c.id == 15545 {
            let a = obj(&mut g, A, Creature, BF);
            let bolt = g.create_object_from_definition(&real("Electrolyze"), B, Stack);
            g.push_to_stack(StackEntry::new(bolt, B).with_targets(if mode == 0 {
                vec![P(A), O(a)]
            } else {
                vec![O(a), P(A)]
            }));
            let mut dm = announce(&mut g, c, &[2], vec![O(bolt)]);
            finish(&mut g, &mut dm);
            assert!(g.stack.is_empty());
            assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
            continue;
        }
        let d = real(if c.id == 50965 {
            "Merfolk of the Pearl Trident"
        } else {
            "Raging Goblin"
        });
        let [a, b, x, y] =
            [Stack, Stack, BF, BF].map(|z| g.create_object_from_definition(&d, B, z));
        for id in [a, b] {
            g.push_to_stack(StackEntry::new(id, B));
        }
        let (old, new, forbidden) = if mode == 0 { (a, b, x) } else { (x, y, a) };
        let mut dm = announce(&mut g, c, &[mode], vec![O(old)]);
        let id = g.stack.last().unwrap().object_id;
        let s = g.create_object_from_definition(&real("Redirect"), B, Stack);
        g.push_to_stack(StackEntry::new(s, B).with_targets(vec![O(id)]));
        dm.ts = vec![O(new)];
        dm.excluded = Some(O(forbidden));
        finish(&mut g, &mut dm);
        assert_eq!(g.stack.last().unwrap().targets, vec![O(new)]);
        assert_eq!(g.stack.last().unwrap().chosen_modes, Some(vec![mode]));
        finish(&mut g, &mut dm);
        assert!(g.object(old).is_some());
        assert!(g.object(new).is_none());
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "pawprints" => pawprints(c),
        "timing" => timing(c),
        "legal" => {
            legal(c, true);
            legal(c, false);
        }
        "ordered" => {
            ordered(c, true);
            ordered(c, false);
        }
        "repeated" => {
            repeated(c, true);
            repeated(c, false);
        }
        "partial" => {
            partial(c, true);
            partial(c, false);
        }
        "blast" => blast(c),
        _ => unreachable!(),
    }
}
