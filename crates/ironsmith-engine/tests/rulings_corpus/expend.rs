//! Expend uses real generic payments. Color and total-spent scenarios start
//! after payment, with the corresponding receipt on the subject spell.
use super::*;
use ironsmith::{
    Ability,
    CardType::*,
    ChooseSpec, Color, Effect, EffectContext, LegalAction, ManaCost, ManaSymbol, ObjectFilter,
    ObjectKind, PriorityLoopState, PriorityResponse, StackEntry, StaticAbility, Step, Subtype,
    Target, TriggerQueue, Value,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    execute_effect,
    game_loop::{
        apply_decision_context_with_dm, apply_priority_response_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    static_abilities::{CostIncrease, CostReduction},
    triggers::Trigger,
};
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn pending(g: &mut GameState, id: ObjectId) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == id);
    q
}
fn dummy(g: &mut GameState, owner: PlayerId, zone: Zone, ty: CardType) -> ObjectId {
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Witness").card_types(vec![ty]);
    if ty == Creature {
        b = b.power_toughness(PowerToughness::fixed(3, 8));
    }
    g.create_object_from_definition(&b.build(), owner, zone)
}

fn spend(g: &mut GameState, printed: u32, actual: u32, source: Option<ObjectId>, expected: usize) {
    let d = CardDefinitionBuilder::new(CardId::new(), "Payment instant")
        .card_types(vec![Instant])
        .mana_cost(ManaCost::from_generic(printed))
        .with_spell_effect(vec![Effect::gain_life(1)])
        .build();
    let id = g.create_object_from_definition(&d, A, Zone::Hand);
    let key = g.object(id).unwrap().stable_id;
    g.turn.priority_player = Some(A);
    g.player_mut(A)
        .unwrap()
        .mana_pool
        .add(ManaSymbol::Colorless, actual);
    let action = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        .expect("payable spell");
    let mut q = TriggerQueue::new();
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut result = apply_priority_response_with_dm(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        &mut First,
    )
    .unwrap();
    for _ in 0..24 {
        if state.pending_cast.is_none() {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = result else {
            panic!("payment pending")
        };
        result = apply_decision_context_with_dm(g, &mut q, &mut state, &ctx, &mut First).unwrap();
    }
    assert!(state.pending_cast.is_none());
    let spell = g.find_object_by_stable_id(key).unwrap();
    assert_eq!(g.object(spell).unwrap().zone, Zone::Stack);
    assert_eq!(g.object(spell).unwrap().mana_spent_to_cast.total(), actual);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    let hits = q
        .entries
        .iter()
        .filter(|t| Some(t.source) == source)
        .count()
        + g.stack
            .iter()
            .filter(|e| e.is_ability && Some(e.object_id) == source)
            .count();
    assert_eq!(hits, expected, "printed {printed}, paid {actual}");
    // Only the trigger occurrence matters here. Counter the instant so its
    // payment's continued contribution is independent of its resolution.
    let counter = g.new_object_id();
    execute_effect(
        g,
        &Effect::counter(ChooseSpec::SpecificObject(spell)),
        &mut EffectContext::new_default(counter, B),
    )
    .unwrap();
    assert_eq!(
        g.object(g.find_object_by_stable_id(key).unwrap())
            .unwrap()
            .zone,
        Zone::Graveyard
    );
    while !g.stack.is_empty() {
        resolve(g);
    }
}
fn expend(c: &Case, mode: &str, args: &str) {
    let thresholds: Vec<u32> = args.split(',').map(|v| v.parse().unwrap()).collect();
    let max = *thresholds.last().unwrap();
    for below in [true, false] {
        let mut g = game();
        dummy(&mut g, B, Zone::Battlefield, Artifact);
        dummy(&mut g, A, Zone::Graveyard, Artifact);
        // Byway Barterer can opt to draw two. Keep its controller in
        // the game for the next payment after the threshold is crossed.
        if c.name == "Byway Barterer" {
            for _ in 0..4 {
                dummy(&mut g, A, Zone::Library, Artifact);
            }
        }
        let first = thresholds[0];
        let prior = if below { first - 1 } else { max };
        if mode == "late" {
            spend(&mut g, prior, prior, None, 0);
        }
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let mut total = if mode == "late" { prior } else { 0 };
        let charges = match mode {
            "late" => vec![1, max],
            "price" => {
                let adj = if below {
                    StaticAbility::new(CostReduction::new(ObjectFilter::default(), Value::Fixed(1)))
                } else {
                    StaticAbility::new(CostIncrease::new(ObjectFilter::default(), Value::Fixed(1)))
                };
                let modifier = CardDefinitionBuilder::new(CardId::new(), "Adjustment")
                    .card_types(vec![Enchantment])
                    .with_ability(Ability::static_ability(adj))
                    .build();
                g.create_object_from_definition(&modifier, B, Zone::Battlefield);
                if below {
                    vec![first - 1, 1, max]
                } else {
                    vec![first, max]
                }
            }
            _ => vec![prior, 2, max, max],
        };
        for amt in charges {
            let printed = if mode == "price" {
                if below { amt + 1 } else { amt - 1 }
            } else {
                amt
            };
            let hits = thresholds
                .iter()
                .filter(|&&n| total < n && n <= total + amt)
                .count();
            spend(&mut g, printed, amt, Some(src), hits);
            total += amt;
            assert_eq!(
                g.turn_store
                    .turn_history
                    .mana_spent_to_cast_spells_this_turn
                    .get(&A),
                Some(&total)
            );
        }
    }
}

fn symbol(s: &str) -> ManaSymbol {
    ManaSymbol::from_color(Color::from_mana_code_or_name(&s.to_ascii_lowercase()).unwrap())
}
fn receipt(g: &mut GameState, id: ObjectId, pips: &[(ManaSymbol, u32)]) {
    let obj = g.object_mut(id).unwrap();
    for &(pip, n) in pips {
        obj.mana_spent_to_cast.add(pip, n);
    }
    obj.caster_mana_spent_to_cast = Some(obj.mana_spent_to_cast.total());
}
fn copy(g: &mut GameState, id: ObjectId) -> ObjectId {
    let src = dummy(g, A, Zone::Battlefield, Artifact);
    let before = g.stack.len();
    g.push_to_stack(StackEntry::ability(
        src,
        A,
        vec![Effect::copy_spell_n(ChooseSpec::SpecificObject(id), 1)],
    ));
    resolve(g);
    assert_eq!(g.stack.len(), before + 1);
    let duplicate = g.stack.last().unwrap().object_id;
    assert_eq!(g.object(duplicate).unwrap().kind, ObjectKind::SpellCopy);
    assert_eq!(g.object(duplicate).unwrap().mana_spent_to_cast.total(), 0);
    assert!(g.object(id).unwrap().mana_spent_to_cast.total() > 0);
    duplicate
}
fn elemental(c: &Case, arg: &str) {
    let a = symbol(&arg[0..1]);
    let b = symbol(&arg[1..2]);
    for (x, y) in [(1, 1), (2, 1), (1, 2), (2, 2), (3, 2)] {
        let mut g = game();
        dummy(&mut g, B, Zone::Battlefield, Artifact);
        dummy(&mut g, A, Zone::Graveyard, Creature);
        let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let key = g.object(id).unwrap().stable_id;
        let total = c.def.card.mana_value().max(x + y);
        receipt(
            &mut g,
            id,
            &[(a, x), (b, y), (ManaSymbol::Colorless, total - x - y)],
        );
        g.push_to_stack(StackEntry::new(id, A));
        if arg.ends_with(":copy") {
            copy(&mut g, id);
            resolve(&mut g);
            let token = *g
                .battlefield
                .iter()
                .find(|&&i| g.object(i).unwrap().kind == ObjectKind::Token)
                .unwrap();
            assert_eq!(pending(&mut g, token).entries.len(), 0);
        }
        resolve(&mut g);
        let src = g.find_object_by_stable_id(key).unwrap();
        assert!(g.battlefield.contains(&src));
        let hits = pending(&mut g, src);
        assert_eq!(
            hits.entries.len(),
            usize::from(x >= 2) + usize::from(y >= 2),
            "paid {x}, {y}"
        );
    }
}
fn hybrid(c: &Case, arg: &str) {
    for (x, y) in [(1, 0), (0, 1), (2, 1)] {
        let mut g = game();
        let life = CardDefinitionBuilder::new(CardId::new(), "Gain observer")
            .card_types(vec![Enchantment])
            .with_trigger(Trigger::you_gain_life(), vec![Effect::gain_life(1)])
            .build();
        let watch = g.create_object_from_definition(&life, A, Zone::Battlefield);
        let body = dummy(&mut g, A, Zone::Battlefield, Creature);
        let flying = CardDefinitionBuilder::new(CardId::new(), "Flier")
            .card_types(vec![Creature])
            .power_toughness(PowerToughness::fixed(2, 8))
            .with_ability(Ability::static_ability(StaticAbility::flying()))
            .build();
        let flier = g.create_object_from_definition(&flying, B, Zone::Battlefield);
        let grave = dummy(&mut g, A, Zone::Graveyard, Creature);
        let key = g.object(grave).unwrap().stable_id;
        dummy(&mut g, B, Zone::Hand, Artifact);
        let ts = match c.name.as_str() {
            "River's Grasp" => vec![Target::Object(body), Target::Player(B)],
            "Torrent of Souls" => vec![Target::Object(grave), Target::Player(A)],
            "Repel Intruders" => {
                let spell = dummy(&mut g, B, Zone::Stack, Creature);
                g.push_to_stack(StackEntry::new(spell, B));
                vec![Target::Object(spell)]
            }
            _ => vec![],
        };
        let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let dawn = c.name == "Dawnglow Infusion";
        let price = if dawn { 5 } else { c.def.card.mana_value() };
        receipt(
            &mut g,
            spell,
            &[
                (symbol(&arg[0..1]), x),
                (symbol(&arg[1..2]), y),
                (ManaSymbol::Colorless, price - x - y),
            ],
        );
        g.push_to_stack(StackEntry::new(spell, A).with_targets(ts).with_x(if dawn {
            4
        } else {
            0
        }));
        if arg.ends_with(":copy") {
            copy(&mut g, spell);
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().life, 20);
            assert!(g.battlefield.contains(&body));
            assert_eq!(g.damage_on(body) + g.damage_on(flier), 0);
            assert_eq!(g.player(B).unwrap().hand.len(), 1);
            assert!(g.object(grave).is_some());
            assert!(
                !g.battlefield
                    .iter()
                    .any(|&id| g.object(id).unwrap().kind == ObjectKind::Token)
            );
        }
        resolve(&mut g);
        let (a, b) = (x != 0, y != 0);
        match c.name.as_str() {
            "Dawnglow Infusion" => {
                assert_eq!(
                    g.player(A).unwrap().life,
                    20 + 4 * (i32::from(a) + i32::from(b))
                );
                if c.comment.starts_with("If you spent both") {
                    assert_eq!(
                        pending(&mut g, watch).entries.len(),
                        1,
                        "one life gain event even with both colors"
                    );
                }
            }
            "Firespout" => {
                assert_eq!(g.damage_on(body), if a { 3 } else { 0 });
                assert_eq!(g.damage_on(flier), if b { 3 } else { 0 });
            }
            "River's Grasp" => {
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(a));
                assert_eq!(g.player(B).unwrap().hand.len(), usize::from(!b));
            }
            "Torrent of Souls" => {
                assert_eq!(g.current_power(body), Some(if b { 5 } else { 3 }));
                assert_eq!(
                    g.object(g.find_object_by_stable_id(key).unwrap())
                        .unwrap()
                        .zone,
                    if a {
                        Zone::Battlefield
                    } else {
                        Zone::Graveyard
                    }
                );
            }
            "Repel Intruders" => {
                assert_eq!(g.stack.len(), usize::from(!b));
                assert_eq!(
                    g.battlefield
                        .iter()
                        .filter(|&&i| g.object(i).unwrap().kind == ObjectKind::Token)
                        .count(),
                    2 * usize::from(a)
                );
            }
            _ => unreachable!(),
        }
    }
}
// Record the scry choice directly. Pending events can be drained before
// observation and do not establish whether drawing happened first.
#[derive(Default)]
struct Vision(Vec<usize>);
impl ironsmith::DecisionMaker for Vision {
    fn decide_partition(
        &mut self,
        g: &GameState,
        ctx: &ironsmith::decisions::context::PartitionContext,
    ) -> Vec<ObjectId> {
        assert_eq!(ctx.player, A);
        assert_eq!(g.player(A).unwrap().hand.len(), 3, "draw before scry");
        self.0.push(ctx.cards.len());
        Vec::new()
    }
}
fn bind_targets(g: &GameState, def: &CardDefinition, e: &mut StackEntry) {
    use ironsmith::game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes,
    };
    let req = extract_target_requirements_from_program_with_modes(
        g,
        def.spell_effect.as_ref().unwrap(),
        A,
        Some(e.object_id),
        None,
    );
    e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
    for a in &e.target_assignments {
        for target in &e.targets[a.range.clone()] {
            assert!(
                req.iter()
                    .any(|r| r.spec == a.spec && r.legal_targets.contains(target))
            );
        }
    }
}
fn adamant(c: &Case, color: &str) {
    for active in [false, true] {
        let mut g = game();
        let ally = if c.name == "Outmuscle" {
            creature(&mut g, "Fighter", 3, 2)
        } else {
            dummy(&mut g, A, Zone::Battlefield, Creature)
        };
        let foe = dummy(&mut g, B, Zone::Battlefield, Creature);
        for _ in 0..7 {
            dummy(&mut g, A, Zone::Library, Creature);
            dummy(&mut g, B, Zone::Library, Artifact);
        }
        let a = dummy(&mut g, A, Zone::Graveyard, Artifact);
        let b = dummy(&mut g, A, Zone::Graveyard, Land);
        let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let colored = if active { 3 } else { 2 };
        receipt(
            &mut g,
            id,
            &[
                (symbol(color), colored),
                (ManaSymbol::Colorless, c.def.card.mana_value() - colored),
            ],
        );
        let ts = match c.name.as_str() {
            "Foreboding Fruit" | "Slaying Fire" => vec![Target::Player(B)],
            "Once and Future" => vec![Target::Object(a), Target::Object(b)],
            "Outmuscle" => vec![Target::Object(ally), Target::Object(foe)],
            "Turn into a Pumpkin" | "Searing Barrage" => vec![Target::Object(foe)],
            _ => vec![],
        };
        let mut e = StackEntry::new(id, A).with_targets(ts);
        if c.name == "Once and Future" {
            bind_targets(&g, &c.def, &mut e);
        }
        g.push_to_stack(e);
        assert_eq!(g.player(B).unwrap().life, 20);
        assert_eq!(g.battlefield.len(), 2);
        let mut vision = Vision::default();
        if c.name == "Unexplained Vision" {
            resolve_stack_entry_with(&mut g, &mut vision)
                .unwrap()
                .expect_complete();
        } else if c.name == "Cauldron's Gift" {
            resolve_stack_entry_with(&mut g, &mut Accept)
                .unwrap()
                .expect_complete();
        } else {
            resolve(&mut g);
        }
        let food = g
            .battlefield
            .iter()
            .filter(|&&i| g.current_has_subtype(i, Subtype::Food))
            .count();
        match c.name.as_str() {
            "Foreboding Fruit" => {
                assert_eq!(g.player(B).unwrap().life, 18);
                assert_eq!(g.player(B).unwrap().hand.len(), 2);
                assert_eq!(food, usize::from(active));
            }
            "Turn into a Pumpkin" => {
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
                assert_eq!(g.player(B).unwrap().hand.len(), 1);
                assert_eq!(food, usize::from(active));
            }
            "Searing Barrage" => {
                assert_eq!(g.damage_on(foe), 5);
                assert_eq!(g.player(B).unwrap().life, if active { 17 } else { 20 });
            }
            "Slaying Fire" => assert_eq!(g.player(B).unwrap().life, if active { 16 } else { 17 }),
            "Silverflame Ritual" => {
                assert_eq!(g.counter_count(ally, CounterType::PlusOnePlusOne), 1);
                assert_eq!(
                    g.object_has_ability(ally, &StaticAbility::vigilance()),
                    active
                );
            }
            "Rally for the Throne" => {
                assert_eq!(g.battlefield.len(), 4);
                assert_eq!(g.player(A).unwrap().life, if active { 23 } else { 20 });
            }
            "Outmuscle" => {
                assert_eq!(g.damage_on(foe), 4);
                assert_eq!(g.damage_on(ally), 3);
                assert_eq!(
                    g.object_has_ability(ally, &StaticAbility::indestructible()),
                    active
                );
                ironsmith::apply_state_based_actions(&mut g).unwrap();
                assert_eq!(g.battlefield.contains(&ally), active);
            }
            "Once and Future" => {
                assert_eq!(g.player(A).unwrap().hand.len(), if active { 2 } else { 1 });
                assert_eq!(
                    g.player(A).unwrap().library.len(),
                    if active { 7 } else { 8 }
                );
            }
            "Cauldron's Gift" => {
                assert_eq!(
                    g.player(A).unwrap().library.len(),
                    if active { 3 } else { 7 }
                );
                assert_eq!(g.battlefield.len(), if active { 3 } else { 2 });
            }
            "Unexplained Vision" => {
                assert_eq!(g.player(A).unwrap().hand.len(), 3);
                assert_eq!(vision.0, if active { vec![3] } else { vec![] });
            }
            _ => unreachable!(),
        }
    }
}
struct Accept;
impl ironsmith::DecisionMaker for Accept {
    fn decide_boolean(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::BooleanContext,
    ) -> bool {
        c.can_accept
    }
    fn decide_objects(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|v| v.legal)
            .take(c.max.unwrap_or(c.candidates.len()))
            .map(|v| v.id)
            .collect()
    }
}
fn ferocious(name: &str, def: &CardDefinition) {
    for active in [false, true] {
        let mut g = game();
        let ally = dummy(&mut g, A, Zone::Battlefield, Creature);
        let foe = dummy(&mut g, B, Zone::Battlefield, Creature);
        let big = creature(&mut g, "Power four", 4, 5);
        for _ in 0..8 {
            dummy(&mut g, A, Zone::Library, Creature);
        }
        let target = match name {
            "Crater's Claws" | "Wild Slash" => vec![Target::Player(B)],
            "Force Away" | "Icy Blast" => vec![Target::Object(foe)],
            "Roar of Challenge" => vec![Target::Object(ally)],
            // The compiled program asks for the opposing fighter first.
            "Savage Punch" => vec![Target::Object(foe), Target::Object(ally)],
            "Stubborn Denial" => {
                let target = dummy(&mut g, B, Zone::Stack, Instant);
                g.push_to_stack(StackEntry::new(target, B));
                g.player_mut(B).unwrap().mana_pool.add(ManaSymbol::Blue, 1);
                vec![Target::Object(target)]
            }
            _ => vec![],
        };
        let id = g.create_object_from_definition(def, A, Zone::Stack);
        let stable = g.object(id).unwrap().stable_id;
        let mut e = StackEntry::new(id, A).with_targets(target).with_x(1);
        if name == "Savage Punch" {
            bind_targets(&g, def, &mut e);
        }
        g.push_to_stack(e);
        if !active {
            g.move_object_by_effect(big, Zone::Exile).unwrap();
        }
        let before = g.battlefield.len();
        resolve_stack_entry_with(&mut g, &mut Accept)
            .unwrap()
            .expect_complete();
        match name {
            "Feed the Clan" => assert_eq!(g.player(A).unwrap().life, if active { 30 } else { 25 }),
            "Barrage of Boulders" => {
                assert_eq!(g.damage_on(foe), 1);
                assert_eq!(g.damage_on(ally), 0);
                assert_eq!(g.can_block(ally), !active);
                assert_eq!(g.can_block(foe), !active);
            }
            "Crater's Claws" => assert_eq!(g.player(B).unwrap().life, if active { 17 } else { 19 }),
            "Frontier Mastodon" => assert_eq!(
                g.counter_count(
                    g.find_object_by_stable_id(stable).unwrap(),
                    CounterType::PlusOnePlusOne
                ),
                u32::from(active)
            ),
            "Wild Slash" => {
                assert_eq!(g.player(B).unwrap().life, 18);
                assert_eq!(g.can_prevent_damage_of_kind(false), !active);
            }
            "Force Away" => {
                assert_eq!(g.player(B).unwrap().hand.len(), 1);
                assert_eq!(g.player(A).unwrap().library.len(), 8 - usize::from(active));
                assert!(g.player(A).unwrap().hand.is_empty());
            }
            "Stubborn Denial" => {
                assert_eq!(g.stack.len(), usize::from(!active));
                assert_eq!(g.player(B).unwrap().mana_pool.total(), u32::from(active));
            }
            "Roar of Challenge" => {
                assert_eq!(
                    g.object_has_ability(ally, &StaticAbility::indestructible()),
                    active
                );
                assert!(g.must_block_attacker(foe, ally));
            }
            "Savage Punch" => {
                assert_eq!(g.damage_on(foe), if active { 5 } else { 3 });
                assert_eq!(g.damage_on(ally), 3);
            }
            "Icy Blast" => {
                assert!(g.is_tapped(foe));
                g.next_turn();
                g.turn.phase = Phase::Beginning;
                g.turn.step = Some(Step::Untap);
                ironsmith::turn::execute_untap_step(&mut g);
                assert_eq!(g.is_tapped(foe), active);
            }
            "See the Unwritten" => {
                assert_eq!(g.battlefield.len(), before + 1 + usize::from(active))
            }
            _ => unreachable!(),
        }
    }
}
fn total(c: &Case, mode: &str) {
    for extra in [0, 2] {
        let mut g = game();
        let jeleva = c.name.starts_with("Jeleva");
        if jeleva {
            for _ in 0..8 {
                for p in [A, B] {
                    dummy(&mut g, p, Zone::Library, Artifact);
                }
            }
        }
        let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let key = g.object(id).unwrap().stable_id;
        let x = if matches!(
            c.name.as_str(),
            "Marath, Will of the Wild" | "Jeleva, Nephalia's Scourge"
        ) {
            0
        } else {
            2
        };
        let paid = c.def.card.mana_value() + x + extra;
        let mut pips = vec![];
        for pip in c.def.card.mana_cost.as_ref().unwrap().pips() {
            if !matches!(pip[0], ManaSymbol::Generic(_) | ManaSymbol::X) {
                pips.push((pip[0], 1));
            }
        }
        pips.push((ManaSymbol::Colorless, paid - pips.len() as u32));
        receipt(&mut g, id, &pips);
        g.push_to_stack(StackEntry::new(id, A).with_x(x));
        if mode == "zero-copy" {
            copy(&mut g, id);
            resolve(&mut g);
            let token = *g
                .battlefield
                .iter()
                .find(|&&i| g.object(i).unwrap().kind == ObjectKind::Token)
                .unwrap();
            assert_eq!(g.counter_count(token, CounterType::PlusOnePlusOne), 0);
            ironsmith::apply_state_based_actions(&mut g).unwrap();
            assert!(!g.battlefield.contains(&token));
        }
        resolve(&mut g);
        let original = g.find_object_by_stable_id(key).unwrap();
        if jeleva {
            let mut q = pending(&mut g, original);
            ironsmith::put_triggers_on_stack(&mut g, &mut q).unwrap();
            resolve(&mut g);
            assert_eq!(g.exile.len(), 2 * paid as usize);
        } else {
            assert_eq!(g.counter_count(original, CounterType::PlusOnePlusOne), paid);
        }
        if mode == "uncast" {
            let exile = g.move_object_by_effect(original, Zone::Exile).unwrap();
            let back = g.move_object_by_effect(exile, Zone::Battlefield).unwrap();
            assert_eq!(g.counter_count(back, CounterType::PlusOnePlusOne), 0);
            if jeleva {
                let mut q = pending(&mut g, back);
                ironsmith::put_triggers_on_stack(&mut g, &mut q).unwrap();
                resolve(&mut g);
                assert_eq!(g.exile.len(), 2 * paid as usize);
            } else {
                ironsmith::apply_state_based_actions(&mut g).unwrap();
                assert_eq!(
                    g.object(g.find_object_by_stable_id(key).unwrap())
                        .unwrap()
                        .zone,
                    Zone::Graveyard
                );
            }
        }
    }
}
fn mythos(c: &Case, mode: &str) {
    for bonus in [false, true] {
        let mut g = game();
        let victim = dummy(&mut g, B, Zone::Battlefield, Artifact);
        let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let mut colors = match c.name.as_str() {
            "Mythos of Brokkos" => "GGUB",
            "Mythos of Illuna" => "UURG",
            "Mythos of Nethroi" => "BGW",
            "Mythos of Snapdax" => "WWBR",
            "Mythos of Vadrok" => "RRWU",
            "Graven Lore" => "UUUUU",
            _ => unreachable!(),
        }
        .to_owned();
        if !bonus {
            let last = colors.pop().unwrap();
            assert!(last.is_ascii_uppercase());
            colors.push('C');
        }
        for code in colors.chars() {
            receipt(
                &mut g,
                id,
                &[(
                    if code == 'C' {
                        ManaSymbol::Colorless
                    } else {
                        symbol(&code.to_string())
                    },
                    1,
                )],
            );
        }
        let targets = match c.name.as_str() {
            "Mythos of Illuna" | "Mythos of Nethroi" => vec![Target::Object(victim)],
            _ => vec![],
        };
        g.push_to_stack(StackEntry::new(id, A).with_targets(targets));
        if mode == "mythos" || mode == "lore" {
            copy(&mut g, id);
            if c.name == "Mythos of Nethroi" {
                resolve(&mut g);
                assert!(g.battlefield.contains(&victim));
            }
        }
        if c.name == "Mythos of Nethroi" {
            resolve(&mut g);
            assert_eq!(g.battlefield.contains(&victim), !bonus);
        }
        if mode == "lore" {
            for _ in 0..9 {
                dummy(&mut g, A, Zone::Library, Artifact);
            }
            for expected in [3, 6] {
                resolve(&mut g);
                assert_eq!(g.player(A).unwrap().hand.len(), expected);
                assert!(!scried(&mut g));
            }
        }
    }
}
fn scried(g: &mut GameState) -> bool {
    use ironsmith::events::{KeywordActionEvent, KeywordActionKind};
    g.take_pending_trigger_events().iter().any(|e| {
        e.downcast::<KeywordActionEvent>()
            .is_some_and(|a| a.action == KeywordActionKind::Scry && a.amount > 0)
    })
}
pub(super) fn run(c: &Case) {
    let (mode, arg) = c.scenario.split_once(':').unwrap_or((&c.scenario, ""));
    match mode {
        "late" | "cross" | "price" => expend(c, mode, arg),
        "elemental" => elemental(c, arg),
        "hybrid" => hybrid(c, arg),
        "adamant" => adamant(c, arg),
        "ferocious" => ferocious(&c.name, &c.def),
        "shared" => {
            let (route, name) = match arg {
                "instead" => ("feed-the-clan", "Feed the Clan"),
                "additional" => ("barrage-of-boulders", "Barrage of Boulders"),
                _ => unreachable!(),
            };
            let def = super::subject(&json!({"route":route,"faces":[name]})).remove(0);
            ferocious(name, &def);
        }
        "uncast" | "total" | "zero-copy" => total(c, mode),
        "mythos" | "nethroi" | "lore" => mythos(c, mode),
        _ => panic!("unknown scenario"),
    }
}
