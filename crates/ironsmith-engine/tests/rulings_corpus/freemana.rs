//! A free mana cost does not erase additional costs, sources of permission,
//! explicit timing restrictions or the fact that a spell was cast.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind,
    CardType::*,
    DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, StackEntry, Step, Subtype, Supertype,
    Target, TriggerEvent, TriggerQueue, compute_legal_actions,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, DistributeContext, NumberContext, OrderContext, SelectObjectsContext,
        SelectOptionsContext, TargetsContext,
    },
    events::SpellCastEvent,
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
};
const BF: Zone = Zone::Battlefield;
const GY: Zone = Zone::Graveyard;
const H: Zone = Zone::Hand;
const L: Zone = Zone::Library;
#[derive(Default)]
struct Pick {
    no: bool,
    n: u32,
    targets: Vec<Target>,
    many: bool,
    reverse: bool,
    copy: Option<ObjectId>,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.no && c.can_accept
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        self.n.max(c.min).min(c.max)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.targets.is_empty() {
            First.decide_targets(g, c)
        } else {
            self.targets.clone()
        }
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut ids: Vec<_> = c
            .candidates
            .iter()
            .filter(|t| t.legal)
            .map(|t| t.id)
            .collect();
        if self.reverse {
            ids.reverse();
        }
        ids.truncate(if self.no {
            c.min
        } else if self.many {
            c.max.unwrap_or(ids.len())
        } else {
            c.min.max(1)
        });
        ids
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(id) = self.copy
            && c.description == "Choose what to copy as this permanent enters"
        {
            return vec![c.options.iter().find(|o| o.legal && o.object_id == Some(id))
                .expect("the cascaded creature is a legal copy source").index];
        }
        let mut options: Vec<_> = c
            .options
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.index)
            .collect();
        if self.reverse && c.options.iter().any(|o| o.object_id.is_some()) {
            options.reverse();
        }
        options.truncate(if self.no { c.min } else { c.min.max(1) });
        options
    }
    fn decide_order(&mut self, _: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        let mut order: Vec<_> = c.items.iter().map(|item| item.0).collect();
        if self.reverse {
            order.reverse();
        }
        order
    }
    fn decide_distribute(&mut self, _: &GameState, _: &DistributeContext) -> Vec<(Target, u32)> {
        assert_eq!(self.targets, vec![Target::Player(B)]);
        vec![(Target::Player(B), 7)]
    }
}
fn resolve(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn pop(g: &mut GameState) {
    resolve(g, &mut Pick::default());
}
fn queue(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut Pick::default()).unwrap();
}
fn real(r: &str, n: &str) -> CardDefinition {
    subject(&json!({"route":r,"faces":[n]})).remove(0)
}
fn body(n: u32) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Creature")
        .card_types(vec![Creature])
        .mana_cost(ManaCost::from_generic(n))
        .power_toughness(PowerToughness::fixed(2, 4))
}
fn probe(n: i32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), format!("Gain {n}"))
        .card_types(vec![Sorcery])
        .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Red]))
        .with_spell_effect(vec![Effect::gain_life(n)])
        .build()
}
fn offer(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
}
fn cast(g: &mut GameState, id: ObjectId, dm: &mut Pick) -> ObjectId {
    let k = g.object(id).unwrap().stable_id;
    let a = offer(g, id).expect("expected a legal cast");
    act(g, A, a, dm).unwrap();
    let x = g.find_object_by_stable_id(k).unwrap();
    assert_eq!(g.object(x).unwrap().zone, Zone::Stack);
    x
}
fn plot(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let x = g.create_object_from_definition(d, A, Zone::Exile);
    g.set_plotted_on_turn(x, A, 1);
    x
}
fn paid(g: &GameState, x: ObjectId) -> u32 {
    g.object(x).unwrap().mana_spent_to_cast.total()
}
fn budget(g: &mut GameState, d: &CardDefinition) {
    for pip in d.card.mana_cost.as_ref().unwrap().pips() {
        let (m, n) = match pip[0] {
            ManaSymbol::X => continue,
            ManaSymbol::Generic(n) => (ManaSymbol::Colorless, n as u32),
            s => (s, 1),
        };
        g.player_mut(A).unwrap().mana_pool.add(m, n);
    }
}
fn legend(c: &Case) {
    let mut g = game();
    let target = creature(&mut g, "Victim", 3, 4);
    let relic = CardDefinitionBuilder::new(CardId::new(), "Relic")
        .supertypes(vec![Supertype::Legendary])
        .card_types(vec![Artifact])
        .build();
    g.create_object_from_definition(&relic, A, BF);
    let d = body(1).supertypes(vec![Supertype::Legendary]).build();
    g.create_object_from_definition(&d, B, BF);
    let x = g.create_object_from_definition(&c.def, A, H);
    budget(&mut g, &c.def);
    assert!(offer(&g, x).is_none());
    let mut h = g.clone();
    let w = CardDefinitionBuilder::new(CardId::new(), "Walker")
        .supertypes(vec![Supertype::Legendary])
        .card_types(vec![Planeswalker])
        .loyalty(5)
        .build();
    h.create_object_from_definition(&w, A, BF);
    assert!(offer(&h, x).is_some());
    g.create_object_from_definition(&d, A, BF);
    let turn = g.turn.turn_number;
    for i in 0..2 {
        let id = if i == 0 {
            x
        } else {
            budget(&mut g, &c.def);
            g.create_object_from_definition(&c.def, A, H)
        };
        let targets = match c.id {
            34519 | 34520 => vec![Target::Object(target)],
            35051 | 36042 => vec![Target::Player(B)],
            _ => vec![],
        };
        let spell = cast(
            &mut g,
            id,
            &mut Pick {
                targets,
                ..Default::default()
            },
        );
        assert_eq!(
            g.turn_store.turn_history.total_spells_cast_this_turn(),
            i + 1
        );
        // Counter each copy to keep the original targets and legendary enabler.
        g.push_to_stack(
            StackEntry::ability(
                target,
                B,
                vec![Effect::counter(ironsmith::ChooseSpec::SpecificObject(
                    spell,
                ))],
            )
            .with_targets(vec![Target::Object(spell)]),
        );
        pop(&mut g);
        assert!(g.stack.is_empty());
        assert_eq!(g.turn.turn_number, turn);
    }
}
fn additional(c: &Case) {
    let mut g = game();
    let x = match c.id {
        10207 => {
            fund(&mut g, "1r");
            g.create_object_from_definition(&c.def, A, H)
        }
        13328 => {
            fund(&mut g, "3ub");
            g.create_object_from_definition(&c.def, A, GY)
        }
        _ => plot(&mut g, &c.def),
    };
    let mut dm = Pick {
        n: 2,
        many: true,
        ..Default::default()
    };
    let victim = |g: &mut GameState| g.create_object_from_definition(&body(1).build(), B, BF);
    match c.id {
        120 | 10207 => {
            let zone = if c.id == 120 { GY } else { H };
            let n = if c.id == 120 { 6 } else { 2 };
            for _ in 1..n {
                g.create_object_from_definition(&probe(1), A, zone);
            }
            assert!(offer(&g, x).is_none());
            g.create_object_from_definition(&probe(1), A, zone);
        }
        10912 | 44393 => {
            for _ in 0..2 {
                g.create_object_from_definition(&probe(1), A, H);
            }
            let y = victim(&mut g);
            if c.id == 10912 {
                dm.targets.push(Target::Player(A));
            }
            dm.targets.push(Target::Object(y));
        }
        19933 => {
            for _ in 0..2 {
                creature(&mut g, "Donor", 1, 1);
                dm.targets.push(Target::Object(victim(&mut g)));
            }
        }
        22885 => {
            victim(&mut g);
            assert!(offer(&g, x).is_none());
            creature(&mut g, "Donor", 1, 1);
        }
        13328 => {
            creature(&mut g, "Donor", 3, 4);
        }
        46434 => {
            let mut h = g.clone();
            let y = cast(
                &mut h,
                x,
                &mut Pick {
                    targets: vec![Target::Player(B)],
                    ..Default::default()
                },
            );
            assert_eq!(paid(&h, y), 0);
            fund(&mut g, "wu");
            dm.targets = vec![Target::Player(A), Target::Player(B)];
        }
        69320 => {
            creature(&mut g, "Witness", 3, 4);
        }
        _ => unreachable!(),
    }
    let s = cast(&mut g, x, &mut dm);
    let p = g.player(A).unwrap();
    assert_eq!(
        paid(&g, s),
        match c.id {
            10207 | 46434 => 2,
            13328 => 5,
            _ => 0,
        }
    );
    match c.id {
        120 => {
            assert!(p.graveyard.is_empty());
            assert_eq!(g.exile.len(), 6);
        }
        10912 | 44393 | 10207 => {
            assert!(p.hand.is_empty());
            assert_eq!(p.graveyard.len(), 2);
        }
        19933 => {
            assert_eq!(p.graveyard.len(), 2);
            assert_eq!(g.stack[0].targets.len(), 2);
            pop(&mut g);
            assert!(g.battlefield.is_empty());
        }
        22885 | 13328 => assert_eq!(p.graveyard.len(), 1),
        46434 => assert_eq!(g.stack[0].targets.len(), 2),
        69320 => {
            assert_eq!(p.life, 18);
            pop(&mut g);
            assert_eq!(g.calculated_power(g.battlefield[0]), Some(1));
        }
        _ => unreachable!(),
    }
}
fn ability(g: &mut GameState, x: ObjectId, i: usize) -> StackEntry {
    let o = g.object(x).unwrap();
    let mut ps = o.abilities.iter().filter_map(|a| match &a.kind {
        AbilityKind::Triggered(t) => Some(t.effects.clone()),
        AbilityKind::Activated(t) => Some(t.effects.clone()),
        _ => None,
    });
    let p = if i == usize::MAX {
        ps.last()
    } else {
        ps.nth(i)
    }
    .expect("printed ability");
    StackEntry::ability(x, A, p).with_source_info(o.stable_id, o.name.to_string())
}
fn bestow(c: &Case) {
    let mut g = game();
    creature(&mut g, "Host", 1, 1);
    let x = plot(&mut g, &c.def);
    let mut h = g.clone();
    fund(&mut h, "5ggwwu");
    let y = h.create_object_from_definition(&c.def, A, H);
    let count = |g: &GameState, id| {
        compute_legal_actions(g, A)
            .unwrap()
            .iter()
            .filter(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
            .count()
    };
    assert!(count(&h, y) >= 2);
    assert_eq!(count(&h, x), 1);
    let s = cast(&mut g, x, &mut Pick::default());
    assert_eq!(paid(&g, s), 0);
    assert!(g.stack[0].targets.is_empty());
    pop(&mut g);
    assert_eq!(
        g.battlefield
            .iter()
            .filter(|&&id| g.current_is_creature(id))
            .count(),
        2
    );
}
fn mana(c: &Case) {
    for mode in 0..3 {
        let mut g = game();
        let s = g.create_object_from_definition(&c.def, B, BF);
        let x = if mode == 2 {
            let d = real("think-twice", "Think Twice");
            fund(&mut g, "2u");
            g.create_object_from_definition(&d, A, GY)
        } else {
            if mode == 1 {
                g.create_object_from_definition(
                    &real("thorn-of-amethyst", "Thorn of Amethyst"),
                    B,
                    BF,
                );
                fund(&mut g, "1");
            }
            plot(&mut g, &probe(2))
        };
        let spell = cast(&mut g, x, &mut Pick::default());
        assert_eq!(paid(&g, spell), [0, 1, 3][mode]);
        assert_eq!(
            g.stack
                .iter()
                .filter(|e| e.is_ability && e.object_id == s)
                .count(),
            usize::from(mode == 0)
        );
        if mode == 0 {
            pop(&mut g);
            assert!(g.stack.is_empty());
        } else {
            assert_eq!(g.stack.len(), 1);
        }
    }
}
fn scalable(c: &Case) {
    for cast_it in [true, false] {
        if !cast_it && matches!(c.id, 41585 | 64078) {
            continue;
        }
        let mut g = game();
        let y = creature(&mut g, "Witness", 2, 4);
        let cheap = g.create_object_from_definition(&body(0).build(), A, GY);
        let costly = g.create_object_from_definition(&body(2).build(), A, GY);
        for _ in 0..4 {
            g.create_object_from_definition(&probe(2), A, L);
        }
        let x = plot(&mut g, &c.def);
        let key = g.object(x).unwrap().stable_id;
        if cast_it {
            fund(&mut g, if c.id == 64078 { "rrrrrrr" } else { "2" });
            let mut dm = Pick {
                n: 2,
                ..Default::default()
            };
            if c.id == 64078 {
                dm.targets.push(Target::Player(B));
            }
            let id = cast(&mut g, x, &mut dm);
            assert_eq!(paid(&g, id), 0);
            assert_eq!(g.object(id).unwrap().x_value.unwrap_or(0), 0);
            pop(&mut g);
        } else {
            let moved = g
                .move_object_with_etb_processing_with_dm(x, BF, &mut First)
                .unwrap();
            assert!(!moved.pending);
        }
        let id = g.find_object_by_stable_id(key).unwrap();
        queue(&mut g);
        match c.id {
            41585 => {
                assert_eq!(g.player(A).unwrap().library.len(), 4);
                assert!(g.player(A).unwrap().hand.is_empty());
            }
            64078 => {
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 7);
                assert_eq!(g.player(B).unwrap().life, 13);
            }
            18888 => {
                assert_eq!(g.stack.len(), 1);
                assert_eq!(g.stack[0].targets, vec![Target::Object(cheap)]);
                pop(&mut g);
                assert!(g.player(A).unwrap().graveyard.contains(&costly));
            }
            38910 => assert_eq!(g.calculated_power(id), Some(2)),
            60198 => {
                assert_eq!(g.counter_count(id, CounterType::Stun), 3);
                assert!(g.is_tapped(id));
            }
            67186 => {
                assert_eq!(g.stack.len(), 1);
                pop(&mut g);
                assert_eq!(g.calculated_power(y), Some(2));
                assert_eq!(g.calculated_toughness(y), Some(4));
            }
            _ => unreachable!(),
        }
    }
}
fn grant(c: &Case) {
    let mut g = game();
    let s = g.create_object_from_definition(&c.def, A, BF);
    if matches!(c.id, 340 | 10823) {
        for _ in 0..7 {
            g.create_object_from_definition(&probe(2), A, L);
        }
        if c.id == 340 {
            // Supply the actual draw-step player to “that player”.
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Draw);
            let mut q = TriggerQueue::new();
            ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
            assert_eq!(q.entries.len(), 1);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        } else {
            let e = ability(&mut g, s, usize::MAX);
            g.push_to_stack(e);
        }
        pop(&mut g);
        g.turn.phase = Phase::FirstMain;
        g.turn.step = None;
        g.turn.priority_player = Some(A);
        assert_eq!(
            g.player(A).unwrap().hand.len(),
            if c.id == 340 { 1 } else { 7 }
        );
    }
    if matches!(c.id, 340 | 26112) {
        let x = plot(&mut g, &body(4).build());
        assert!(offer(&g, x).is_none());
        if c.id == 340 {
            fund(&mut g, "1");
            assert!(offer(&g, x).is_none());
        }
        fund(&mut g, "1");
        let y = cast(&mut g, x, &mut Pick::default());
        assert_eq!(paid(&g, y), if c.id == 340 { 2 } else { 1 });
    } else {
        if c.id == 46858 {
            g.create_object_from_definition(&c.def, A, BF);
            for _ in 0..3 {
                g.create_object_from_definition(&probe(2), A, H);
            }
        }
        for _ in 0..2 {
            let x = g.player(A).unwrap().hand[0];
            let y = cast(&mut g, x, &mut Pick::default());
            assert_eq!(paid(&g, y), 0);
            pop(&mut g);
        }
        assert_eq!(g.player(A).unwrap().life, 24);
        assert_eq!(
            offer(&g, g.player(A).unwrap().hand[0]).is_some(),
            c.id == 10823
        );
    }
}
fn cast_event(g: &GameState, x: ObjectId) -> TriggerEvent {
    TriggerEvent::new_with_provenance(
        SpellCastEvent::from_completed_cast(x, A, H, g),
        Default::default(),
    )
}
fn cascade(c: &Case) {
    let mut g = game();
    if matches!(c.id, 13456 | 37887) {
        let s = g.create_object_from_definition(&c.def, if c.id == 13456 { B } else { A }, BF);
        let src = g.create_object_from_definition(
            &real("bloodbraid-elf", "Bloodbraid Elf"),
            A,
            Zone::Stack,
        );
        g.push_to_stack(StackEntry::new(src, A));
        let mut q = TriggerQueue::new();
        for t in ironsmith::check_triggers(&g, &cast_event(&g, src)) {
            if t.source == src {
                q.add(t)
            }
        }
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        assert_eq!(g.stack.len(), 2);
        for i in 4..7 {
            g.create_object_from_definition(&body(i).build(), A, L);
        }
        pop(&mut g);
        assert_eq!(g.player(A).unwrap().library.len(), 3);
        assert!(g.exile.is_empty());
        queue(&mut g);
        assert_eq!(
            g.stack.iter().filter(|e| e.object_id == s).count(),
            if c.id == 13456 { 0 } else { 3 }
        );
        return;
    }
    if matches!(c.id, 55743 | 66928) {
        let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(s, A));
        let mut q = TriggerQueue::new();
        for t in ironsmith::check_triggers(&g, &cast_event(&g, s)) {
            if t.source == s {
                q.add(t)
            }
        }
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        assert_eq!(g.stack.len(), 2);
        let d = body(1).subtypes(vec![Subtype::Sliver]).build();
        g.create_object_from_definition(&d, A, L);
        pop(&mut g);
        queue(&mut g);
        assert_eq!(g.stack.len(), 2);
        assert_eq!(g.stack[0].object_id, s);
        pop(&mut g);
        assert_eq!(g.battlefield.len(), 1);
        if c.id == 55743 {
            let sliver = g.battlefield[0];
            resolve(&mut g, &mut Pick { copy: Some(sliver), ..Default::default() });
            assert_eq!(g.battlefield.len(), 2);
            assert!(
                g.battlefield
                    .iter()
                    .all(|&x| g.current_has_subtype(x, Subtype::Sliver))
            );
        } else {
            pop(&mut g);
            let x = plot(&mut g, &d);
            cast(&mut g, x, &mut Pick::default());
            assert_eq!(g.stack.len(), 2);
        }
        return;
    }
    let creature_spell = matches!(c.id, 60175 | 30682 | 45715);
    let grant = if c.id == 15337 || c.id == 60175 {
        c.def.clone()
    } else if creature_spell {
        real("sloppity-bilepiper", "Sloppity Bilepiper")
    } else {
        real("dark-apostle", "Dark Apostle")
    };
    let src = g.create_object_from_definition(&grant, A, BF);
    g.remove_summoning_sickness(src);
    if creature_spell {
        creature(&mut g, "Payment", 1, 1);
    }
    fund(&mut g, if creature_spell { "2" } else { "3" });
    let a = compute_legal_actions(&g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==src))
        .unwrap();
    act(&mut g, A, a, &mut First).unwrap();
    pop(&mut g);
    let inherent = c.scenario == "grant_cascade";
    let d = if inherent {
        c.def.clone()
    } else if creature_spell {
        body(3).build()
    } else {
        CardDefinitionBuilder::new(CardId::new(), "Spell")
            .card_types(vec![Sorcery])
            .mana_cost(ManaCost::from_generic(3))
            .with_spell_effect(vec![Effect::gain_life(1)])
            .build()
    };
    for i in 0..2 {
        let x = plot(&mut g, &d);
        let s = cast(&mut g, x, &mut Pick::default());
        assert_eq!(g.stack[0].object_id, s);
        assert_eq!(
            g.stack.len(),
            1 + usize::from(inherent) + usize::from(i == 0)
        );
        while g.stack.len() > 1 {
            pop(&mut g);
        }
        g.pop_from_stack().unwrap();
        g.move_object_by_effect(s, GY).unwrap();
    }
}
fn immediate(c: &Case) {
    use ironsmith::events::{DamageEvent, DamageTarget, EventCause};
    let mut g = game();
    let k = c.id;
    // A sorcery must be cast on resolution despite an active combat, a nonempty
    // stack, or another player's turn. The declined branch checks the next main.
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareBlockers);
    let watch = matches!(k, 5180 | 36954 | 52082);
    let spell = c.def.spell_effect.is_some();
    let s = g.create_object_from_definition(&c.def, A, if spell { Zone::Stack } else { BF });
    let mut e = if spell {
        StackEntry::new(s, A)
    } else {
        ability(
            &mut g,
            s,
            match k {
                10824 => 1,
                10751 | 75253 | 49374 => usize::MAX,
                _ => 0,
            },
        )
    };
    if watch {
        let d = if k == 36954 {
            body(3).subtypes(vec![Subtype::Kraken]).build()
        } else {
            CardDefinitionBuilder::new(CardId::new(), "Original")
                .card_types(vec![Sorcery])
                .mana_cost(ManaCost::from_generic(3))
                .with_spell_effect(vec![Effect::gain_life(1)])
                .build()
        };
        let x = g.create_object_from_definition(&d, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(x, A));
        e = e.with_triggering_event(cast_event(&g, x));
    }
    if matches!(k, 19546 | 29145) {
        e = e.with_triggering_event(TriggerEvent::new_with_provenance(
            DamageEvent::with_cause(
                s,
                DamageTarget::Player(B),
                2,
                true,
                EventCause::combat_damage(s),
            ),
            Default::default(),
        ));
    }
    if k == 52082 {
        g.create_object_from_definition(
            &CardDefinitionBuilder::new(CardId::new(), "Relic")
                .card_types(vec![Artifact])
                .build(),
            A,
            BF,
        );
    }
    if k == 60642 {
        for _ in 0..2 {
            g.create_object_from_definition(&real("mountain", "Mountain"), A, BF);
        }
    }
    if k == 19781 {
        g.object_mut(s).unwrap().x_value = Some(2);
        e = e.with_x(2);
    }
    let owner = if matches!(k, 10968 | 13783 | 23465 | 29145 | 52082 | 65185) {
        B
    } else {
        A
    };
    let z = match k {
        5180 | 19781 | 75253 => H,
        10751 | 10824 | 19546 => GY,
        _ => L,
    };
    let x = g.create_object_from_definition(&probe(3), owner, z);
    let key = g.object(x).unwrap().stable_id;
    let ts = match k {
        10968 | 13783 | 19781 | 52082 | 65185 => vec![Target::Player(B)],
        10824 | 19546 => vec![Target::Object(x)],
        _ => vec![],
    };
    if k == 10824 {
        fund(&mut g, "r");
    }
    if matches!(k, 65185 | 71331) {
        let mut h = g.clone();
        h.move_object_by_effect(x, Zone::Exile).unwrap();
        let restricted = real("mandate-of-peace", "Mandate of Peace");
        h.create_object_from_definition(&restricted, owner, L);
        h.turn.phase = Phase::FirstMain;
        h.turn.step = None;
        h.push_to_stack(e.clone().with_targets(ts.clone()));
        pop(&mut h);
        assert!(
            h.stack.is_empty(),
            "card-specific timing restriction must still apply"
        );
    }
    g.push_to_stack(e.with_targets(ts));
    if !matches!(k, 10751 | 52082) {
        let mut h = g.clone();
        resolve(
            &mut h,
            &mut Pick {
                no: true,
                ..Default::default()
            },
        );
        assert_eq!(h.stack.len(), usize::from(watch), "declined cast");
        if watch {
            pop(&mut h);
        }
        h.turn.phase = Phase::FirstMain;
        h.turn.step = None;
        h.turn.priority_player = Some(A);
        let id = h.find_object_by_stable_id(key).unwrap();
        if k == 60642 {
            // The declined card goes to hand. The Mountains could fund
            // an ordinary cast, so tap them before checking for a free cast.
            assert_eq!(h.object(id).unwrap().zone, H);
            for x in h.battlefield.to_vec() {
                h.tap(x);
            }
            assert!(offer(&h, id).is_none(), "free permission must not persist");
            fund(&mut h, "r");
            let spell = cast(&mut h, id, &mut Pick::default());
            assert_eq!(paid(&h, spell), 1);
        } else {
            assert!(offer(&h, id).is_none(), "permission must not persist");
        }
    }
    pop(&mut g);
    assert_eq!(g.stack.len(), 1 + usize::from(watch));
    let top = g.stack.last().unwrap();
    assert_eq!(top.controller, A);
    assert_eq!(g.object(top.object_id).unwrap().stable_id, key);
    assert_eq!(paid(&g, top.object_id), u32::from(k == 10824));
    assert_eq!(g.player(A).unwrap().life, 20);
    pop(&mut g);
    assert_eq!(g.player(A).unwrap().life, 23);
    assert_eq!(g.stack.len(), usize::from(watch));
}
fn multiple(c: &Case) {
    let mut g = game();
    let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let mut e = StackEntry::new(s, A);
    if c.id == 21071 {
        g.object_mut(s).unwrap().x_value = Some(2);
        e = e.with_x(2);
    }
    g.push_to_stack(e);
    let z = if c.id == 34306 { GY } else { L };
    for i in 1..=2 {
        g.create_object_from_definition(&probe(i), A, z);
    }
    let mut orders = vec![];
    for reverse in [false, true] {
        let mut h = g.clone();
        resolve(
            &mut h,
            &mut Pick {
                many: true,
                reverse,
                ..Default::default()
            },
        );
        assert_eq!(h.stack.len(), 2);
        assert_eq!(h.player(A).unwrap().life, 20);
        let top = h.stack.last().unwrap().object_id;
        let expected = if h.object(top).unwrap().name == "Gain 1" {
            1
        } else {
            2
        };
        orders.push(expected);
        pop(&mut h);
        assert_eq!(h.player(A).unwrap().life, 20 + expected);
        pop(&mut h);
        assert_eq!(h.player(A).unwrap().life, 23);
    }
    if c.id == 12260 {
        assert_ne!(orders[0], orders[1]);
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "legend" => legend(c),
        "bestow" => bestow(c),
        "additional" => additional(c),
        "mana" => mana(c),
        "scalable" => scalable(c),
        "grant" => grant(c),
        "cascade" | "grant_cascade" => cascade(c),
        "immediate" => immediate(c),
        "multiple" => multiple(c),
        _ => unreachable!(),
    }
}
