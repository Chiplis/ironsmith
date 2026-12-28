//! Three seats with deliberately different decisions and payment resources.
use super::*;
use ironsmith::{
    AbilityKind, DecisionMaker, Effect, ManaCost, ObjectFilter, StackEntry, Subtype, Target,
    TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, SelectObjectsContext, SelectOptionsContext, ViewCardsContext,
    },
    events::SpellCastEvent,
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    triggers::Trigger,
};
const C: PlayerId = PlayerId(2);
const ALL: [PlayerId; 3] = [A, B, C];
fn three() -> GameState {
    let mut g = GameState::new(vec!["Alice".into(), "Bob".into(), "Carol".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 3;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn body(name: &str) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Creature])
        .mana_cost(ManaCost::from_generic(3))
        .power_toughness(PowerToughness::fixed(2, 2))
}
fn put(g: &mut GameState, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(&body("Resource").build(), p, z)
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn real(g: &mut GameState, c: &Case) -> ObjectId {
    g.create_object_from_definition(&c.def, A, Zone::Battlefield)
}
fn ability(g: &mut GameState, x: ObjectId, activated: bool, n: usize) {
    if g.object(x).unwrap().name == "Rottenmouth Viper" {
        // The combined enters-or-attacks ability binds its object from the event.
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(ironsmith::Step::DeclareAttackers);
        g.remove_summoning_sickness(x);
        let mut combat = ironsmith::CombatState::default();
        let mut q = TriggerQueue::new();
        ironsmith::apply_attacker_declarations(
            g,
            &mut combat,
            &mut q,
            &[ironsmith::AttackerDeclaration {
                creature: x,
                target: ironsmith::AttackTarget::Player(B),
            }],
        )
        .unwrap();
        g.combat = Some(combat);
        q.entries.retain(|t| t.source == x);
        assert_eq!(q.entries.len(), 1);
        put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
        return;
    }
    let (i, p) = g
        .current_abilities(x)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Triggered(t) if !activated => Some((i, t.effects)),
            AbilityKind::Activated(t) if activated => Some((i, t.effects)),
            _ => None,
        })
        .nth(n)
        .expect("printed ability");
    let o = g.object(x).unwrap();
    let e = StackEntry::ability(x, A, p)
        .with_ability_index(i)
        .with_source_info(o.stable_id, o.name.to_string());
    g.push_to_stack(e);
}
#[derive(Default)]
struct Decisions {
    yes: Vec<PlayerId>,
    order: Vec<PlayerId>,
    offers: Vec<PlayerId>,
    choices: [Vec<ObjectId>; 3],
    watch: Vec<ObjectId>,
    hidden: bool,
    show: Vec<ObjectId>,
    diplomacy: bool,
    incremental: bool,
    discard_first: bool,
    draw_after: bool,
    decline: bool,
    seen: Vec<ObjectId>,
}
impl Decisions {
    fn note(&mut self, g: &GameState, p: PlayerId) {
        assert!(self.order.len() < 64);
        if self.order.last() != Some(&p) {
            self.order.push(p);
        }
        // Onyx repeats seven times. Only monitor the first round, because
        // chosen resources should already have moved by the next round.
        if self.order.len() <= 2 {
            for &x in &self.watch {
                assert!(
                    g.object(x).is_some(),
                    "prior player's choice already moved {x:?}"
                );
            }
        }
        if self.draw_after {
            assert!(g.player(A).unwrap().hand.is_empty());
        }
    }
    fn take(&mut self, p: PlayerId, id: ObjectId) {
        self.choices[p.0 as usize].push(id)
    }
}
impl DecisionMaker for Decisions {
    fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
        self.note(g, c.player);
        if self.diplomacy {
            assert_eq!(self.show.len(), 3, "all three cards must be revealed first");
        }
        if self.incremental {
            assert_eq!(g.player(A).unwrap().library.len() + self.offers.len(), 1);
        }
        if self.discard_first {
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            assert!(g.stack.is_empty());
        }
        if c.can_accept {
            self.offers.push(c.player);
        }
        c.can_accept && self.yes.contains(&c.player)
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.note(g, c.player);
        let legal: Vec<_> = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect();
        self.seen.extend(&legal);
        let wants = &mut self.choices[c.player.0 as usize];
        if let Some(&x) = wants.first() {
            assert!(legal.contains(&x), "wanted {x:?} in {legal:?}");
            wants.remove(0);
            return vec![x];
        }
        if !self.yes.contains(&c.player) && c.min == 0 {
            return vec![];
        }
        legal.into_iter().take(c.min.max(1)).collect()
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        self.note(g, c.player);
        let options: Vec<_> = c.options.iter().filter(|o| o.legal).collect();
        let discard = self.choices[c.player.0 as usize]
            .first()
            .is_some_and(|id| g.player(c.player).unwrap().hand.contains(id));
        let key = if !self.yes.contains(&c.player) {
            "lose"
        } else if discard {
            "discard"
        } else {
            "sacrifice"
        };
        if let Some(o) = options
            .iter()
            .find(|o| o.description.to_lowercase().contains(key))
        {
            return vec![o.index];
        }
        if self.decline && c.min == 0 {
            return vec![];
        }
        First.decide_options(g, c)
    }
    fn view_cards(
        &mut self,
        _: &GameState,
        _: PlayerId,
        cards: &[ObjectId],
        ctx: &ViewCardsContext,
    ) {
        if ctx.public {
            assert!(!self.hidden || cards.is_empty(), "premature reveal");
            for &id in cards {
                if !self.show.contains(&id) {
                    self.show.push(id)
                }
            }
        }
    }
}
fn resolve(g: &mut GameState, dm: &mut Decisions) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn counter(c: &Case) {
    let brain = matches!(c.id, 8175..=8177);
    let dash = matches!(c.id, 15465..=15467);
    let phantom = matches!(c.id, 48661..=48663);
    let short = matches!(c.id, 8177 | 15467 | 48663);
    for accept in [false, true] {
        let mut g = three();
        let mut targets = vec![];
        if dash {
            let d = CardDefinitionBuilder::new(CardId::new(), "Earlier spell")
                .card_types(vec![CardType::Instant])
                .with_spell_effect(vec![Effect::gain_life(1)])
                .build();
            let t = g.create_object_from_definition(&d, B, Zone::Stack);
            let e = StackEntry::new(t, B);
            targets.push(Target::Object(e.target_id()));
            g.push_to_stack(e);
        }
        for p in ALL {
            if brain && !(short && p == B) {
                put(&mut g, p, Zone::Battlefield);
                put(&mut g, p, Zone::Battlefield);
            }
            if phantom {
                for _ in 0..if short && p == B { 2 } else { 4 } {
                    put(&mut g, p, Zone::Hand);
                }
            }
            g.player_mut(p).unwrap().life = if dash && short && p == B { 4 } else { 19 };
        }
        let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(spell, A).with_targets(targets));
        let event = ironsmith::TriggerEvent::new_with_provenance(
            SpellCastEvent::new(spell, A, Zone::Hand),
            Default::default(),
        );
        let mut q = TriggerQueue::new();
        for e in ironsmith::check_triggers(&g, &event)
            .into_iter()
            .filter(|e| e.source == spell)
        {
            q.add(e)
        }
        assert_eq!(q.entries.len(), 1);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        assert_eq!(g.stack.len(), 2 + usize::from(dash));
        assert_eq!(g.stack.last().unwrap().object_id, spell);
        assert!(g.stack.last().unwrap().is_ability);
        assert!(!g.stack[g.stack.len() - 2].is_ability);
        assert_eq!(g.stack[g.stack.len() - 2].object_id, spell);
        if matches!(c.id, 8176 | 15466 | 48662 | 65855) {
            continue;
        }
        let mut dm = Decisions {
            yes: if accept { vec![B, C] } else { vec![] },
            ..Default::default()
        };
        resolve(&mut g, &mut dm);
        if short {
            assert!(!dm.offers.contains(&B), "unpayable choice offered");
        } else {
            assert_eq!(dm.order, ALL);
        }
        assert_eq!(g.stack.iter().any(|e| e.object_id == spell), !accept);
        for p in ALL {
            let paid = accept && p != A && !(p == B && short);
            let pl = g.player(p).unwrap();
            if brain {
                assert_eq!(
                    pl.graveyard.len(),
                    usize::from(paid) + usize::from(accept && p == A)
                );
            } else if phantom {
                assert_eq!(
                    pl.hand.len(),
                    if paid {
                        1
                    } else if short && p == B {
                        2
                    } else {
                        4
                    }
                );
            } else {
                assert_eq!(
                    pl.life,
                    if paid {
                        if dash { 14 } else { 9 }
                    } else if short && p == B {
                        4
                    } else {
                        19
                    }
                )
            }
        }
    }
}
fn offer(c: &Case) {
    for accept in [false, true] {
        let mut g = three();
        let mut dm = Decisions {
            yes: if accept { vec![B, C] } else { vec![] },
            ..Default::default()
        };
        match c.id {
            840 | 841 => {
                let x = real(&mut g, c);
                let watcher = body("Observer")
                    .with_trigger(Trigger::you_discard_card(), vec![Effect::gain_life(1)])
                    .build();
                let w = g.create_object_from_definition(&watcher, A, Zone::Battlefield);
                put(&mut g, A, Zone::Hand);
                ability(&mut g, x, false, 0);
                dm.discard_first = true;
                dm.yes.retain(|p| *p == C);
                resolve(&mut g, &mut dm);
                assert_eq!(g.player(A).unwrap().graveyard.len(), usize::from(accept));
                assert_eq!(g.battlefield.len(), if accept { 2 } else { 3 });
                assert_eq!(life(&g, C), if accept { 15 } else { 20 });
                if c.id == 840 {
                    assert_eq!(dm.order, ALL);
                }
                let mut q = TriggerQueue::new();
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                assert_eq!(q.entries.iter().filter(|e| e.source == w).count(), 1);
            }
            53328 => {
                let x = real(&mut g, c);
                let ids = [B, C].map(|p| {
                    put(&mut g, p, Zone::Battlefield);
                    let y = put(&mut g, p, Zone::Battlefield);
                    if accept {
                        dm.take(p, y)
                    }
                    y
                });
                ability(&mut g, x, false, 0);
                resolve(&mut g, &mut dm);
                assert_eq!(dm.order, [B, C]);
                assert_eq!(g.is_tapped(x), accept);
                for y in ids {
                    assert_eq!(g.is_tapped(y), accept);
                }
                assert_eq!(
                    g.battlefield
                        .iter()
                        .filter(|&&id| g.current_has_subtype(id, Subtype::Fish))
                        .count(),
                    usize::from(accept)
                );
            }
            59351 | 72845 => {
                let x = real(&mut g, c);
                put(&mut g, A, Zone::Library);
                ability(&mut g, x, false, 0);
                resolve(&mut g, &mut dm);
                if c.id == 59351 {
                    assert_eq!(dm.order, if accept { vec![B] } else { vec![B, C] });
                    assert_eq!(life(&g, B), if accept { 17 } else { 20 });
                    assert_eq!(life(&g, C), 20);
                    assert_eq!(g.player(A).unwrap().hand.len(), usize::from(!accept));
                    assert_eq!(g.player(A).unwrap().graveyard.len(), usize::from(accept));
                } else {
                    assert_eq!(dm.order, [B, C]);
                    for p in [B, C] {
                        assert_eq!(life(&g, p), if accept { 16 } else { 20 });
                    }
                    assert_eq!(g.battlefield.contains(&x), !accept);
                }
            }
            59504 => {
                let x = real(&mut g, c);
                for _ in 0..2 {
                    put(&mut g, A, Zone::Library);
                }
                dm.incremental = true;
                dm.yes = if accept { vec![C] } else { vec![B] };
                ability(&mut g, x, true, 0);
                resolve(&mut g, &mut dm);
                assert_eq!(dm.order, [B, C]);
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
                assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
                for p in [B, C] {
                    assert_eq!(life(&g, p), if dm.yes.contains(&p) { 17 } else { 20 });
                }
            }
            64730 | 64731 => {
                let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
                for _ in 0..3 {
                    put(&mut g, A, Zone::Library);
                }
                g.push_to_stack(StackEntry::new(x, A));
                dm.diplomacy = true;
                dm.yes = if accept { vec![C] } else { vec![] };
                resolve(&mut g, &mut dm);
                assert_eq!(dm.show.len(), 3);
                if c.id == 64730 {
                    assert_eq!(dm.offers, [B, C, B, C, B, C]);
                }
                assert_eq!(g.player(A).unwrap().hand.len(), if accept { 0 } else { 3 });
                assert_eq!(g.exile.len(), if accept { 3 } else { 0 });
                assert_eq!(life(&g, C), if accept { 11 } else { 20 });
            }
            _ => unreachable!(),
        }
    }
}
fn spell(g: &mut GameState, c: &Case, n: u32, ts: Vec<Target>) {
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let mut e = StackEntry::new(id, A).with_x(n);
    if !ts.is_empty() {
        let p = c.def.spell_effect.as_ref().unwrap();
        let r = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            g,
            p,
            A,
            Some(id),
            None,
        );
        e.target_assignments = ironsmith::game_loop::build_target_assignments(&r, &ts, 0).unwrap();
    }
    g.push_to_stack(e.with_targets(ts));
}
fn aura(g: &mut GameState, x: ObjectId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Aura")
        .card_types(vec![CardType::Enchantment])
        .subtypes(vec![Subtype::Aura])
        .build();
    let a = g.create_object_from_definition(&d, B, Zone::Battlefield);
    assert!(g.attach_object_to_target(a, AttachmentTarget::Object(x)));
    a
}
fn torment(c: &Case) {
    if c.id == 69184 {
        let mut g = game();
        let d = body("Watcher")
            .with_trigger(
                Trigger::dies(ObjectFilter::creature()),
                vec![Effect::gain_life(1)],
            )
            .build();
        let a = put(&mut g, B, Zone::Battlefield);
        let b = g.create_object_from_definition(&d, B, Zone::Battlefield);
        let z = put(&mut g, B, Zone::Battlefield);
        let mut dm = Decisions {
            yes: vec![B],
            ..Default::default()
        };
        for x in [a, b, z] {
            dm.take(B, x)
        }
        spell(&mut g, c, 3, vec![]);
        resolve(&mut g, &mut dm);
        assert_eq!(g.player(B).unwrap().graveyard.len(), 3);
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        // Watcher sees the first death and its own, but not the third.
        assert_eq!(q.entries.iter().filter(|e| e.source == b).count(), 2);
        assert_eq!(life(&g, B), 20);
        return;
    }
    if matches!(c.id, 69188 | 69191) {
        let mut g = game();
        let x = put(&mut g, B, Zone::Battlefield);
        let a = aura(&mut g, x);
        let mut dm = Decisions {
            yes: vec![B],
            ..Default::default()
        };
        if c.id == 69188 {
            dm.take(B, x);
            spell(&mut g, c, 2, vec![]);
        } else {
            spell(&mut g, c, 0, vec![Target::Object(x)]);
        }
        dm.take(B, a);
        resolve(&mut g, &mut dm);
        assert_eq!(life(&g, B), 20);
        assert!(!g.battlefield.contains(&a));
        if c.id == 69191 {
            assert!(g.battlefield.contains(&x));
            assert_eq!(g.counter_count(x, CounterType::MinusOneMinusOne), 3);
        } else {
            assert!(!g.battlefield.contains(&x));
        }
        return;
    }
    if c.id == 54960 {
        let mut g = three();
        let x = real(&mut g, c);
        g.add_counters(x, CounterType::Named("blight".into()), 2)
            .unwrap();
        ability(&mut g, x, false, 0);
        g.move_object_by_effect(x, Zone::Exile).unwrap();
        resolve(&mut g, &mut Decisions::default());
        for p in [B, C] {
            assert_eq!(life(&g, p), 12);
        }
        return;
    }
    if c.id == 69185 {
        let mut g = three();
        put(&mut g, B, Zone::Hand);
        put(&mut g, C, Zone::Battlefield);
        spell(&mut g, c, 0, vec![]);
        let mut dm = Decisions::default();
        resolve(&mut g, &mut dm);
        assert!(dm.order.is_empty());
        assert_eq!(g.player(B).unwrap().hand.len(), 1);
        assert_eq!(g.battlefield.len(), 1);
        for p in ALL {
            assert_eq!(life(&g, p), 20);
        }
        return;
    }
    let multi = matches!(c.id, 13613 | 45174 | 48462 | 49599 | 50352 | 54961 | 69187);
    let discard_only = matches!(c.id, 13613 | 50352);
    for route in 0..=if discard_only { 1 } else { 2 } {
        let mut g = if multi { three() } else { game() };
        let mut dm = Decisions {
            hidden: true,
            ..Default::default()
        };
        let players = if multi { vec![B, C] } else { vec![B] };
        let mut resources = vec![];
        for &p in &players {
            let h = put(&mut g, p, Zone::Hand);
            let b = put(&mut g, p, Zone::Battlefield);
            let choice = if p == C && route == 0 { 1 } else { route };
            if choice > 0 {
                dm.yes.push(p);
                dm.take(p, if choice == 1 { h } else { b });
            }
            if multi {
                dm.watch.extend([h, b]);
            }
            resources.push((p, h, b, choice));
        }
        let mut target = None;
        match c.id {
            69187 | 69189 => spell(&mut g, c, 1, vec![]),
            69193 => {
                let t = put(&mut g, B, Zone::Battlefield);
                target = Some(t);
                spell(&mut g, c, 0, vec![Target::Object(t)]);
            }
            _ => {
                let x = real(&mut g, c);
                if c.id == 69190 {
                    assert!(g.attach_object_to_target(x, AttachmentTarget::Player(B)));
                    g.turn.active_player = B;
                }
                if matches!(c.id, 48462 | 48466) {
                    g.mark_creature_attacked_this_turn(x);
                }
                ability(
                    &mut g,
                    x,
                    matches!(c.id, 45174 | 45175 | 49599 | 49601 | 50352),
                    match c.id {
                        13613 => 1,
                        50352 => 2,
                        _ => 0,
                    },
                );
            }
        }
        resolve(&mut g, &mut dm);
        if multi {
            assert!(
                dm.order.starts_with(&[B, C]),
                "expected B then C, got {:?}",
                dm.order
            );
        }
        if let Some(t) = target {
            assert_eq!(g.counter_count(t, CounterType::MinusOneMinusOne), 3);
            assert!(g.battlefield.contains(&t));
        }
        for (p, h, b, choice) in resources {
            assert_eq!(g.player(p).unwrap().hand.contains(&h), choice != 1);
            assert_eq!(g.battlefield.contains(&b), choice != 2);
            let loss = if matches!(c.id, 54959..=54962) { 4 } else { 3 };
            let times = if c.id == 50352 { 7 } else { 1 };
            assert_eq!(life(&g, p), 20 - loss * (times - i32::from(choice != 0)));
        }
    }
}
fn decoy(c: &Case) {
    let mut g = three();
    let b = put(&mut g, B, Zone::Battlefield);
    let z = put(&mut g, C, Zone::Battlefield);
    put(&mut g, A, Zone::Library);
    spell(&mut g, c, 0, vec![Target::Object(b), Target::Object(z)]);
    match c.id {
        16056 => {
            g.move_object_by_effect(b, Zone::Exile).unwrap();
        }
        16057 => {
            let src = g.new_object_id();
            g.effect_store.continuous_effects.add_effect(
                ContinuousEffect::new(
                    src,
                    A,
                    EffectTarget::Specific(b),
                    Modification::ChangeController(A),
                )
                .until(Until::EndOfTurn),
            );
            g.refresh_continuous_state().unwrap();
            assert_eq!(g.current_controller(b), Some(A));
        }
        _ => (),
    }
    let mut dm = Decisions {
        yes: vec![C],
        draw_after: true,
        ..Default::default()
    };
    if c.id == 16055 {
        dm.watch.push(b);
    }
    resolve(&mut g, &mut dm);
    assert_eq!(dm.order, if c.id == 16055 { vec![B, C] } else { vec![C] });
    assert_eq!(g.player(A).unwrap().hand.len(), 1);
    assert!(g.battlefield.contains(&z));
    assert_eq!(g.player(B).unwrap().hand.len(), usize::from(c.id == 16055));
    assert_eq!(g.battlefield.contains(&b), c.id == 16057);
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "counter" => counter(c),
        "offer" => offer(c),
        "torment" => torment(c),
        "decoy" => decoy(c),
        _ => unreachable!(),
    }
}
