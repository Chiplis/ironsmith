use super::*;
use ironsmith::{
    ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, PriorityLoopState,
    PriorityResponse, StackEntry, Step, Subtype, Target, TriggerQueue, compute_legal_actions,
    decision::{GameProgress, SelectFirstDecisionMaker},
    decisions::context::{
        BooleanContext, DecisionContext, SelectObjectsContext, SelectOptionsContext,
        TargetsContext, ViewCardsContext,
    },
    game_loop::{
        CastStage, apply_decision_context_with_dm as answer,
        apply_priority_response_with_dm as respond, resolve_stack_entry_with,
    },
};
fn symbol(p: u8) -> ManaSymbol {
    use ManaSymbol::*;
    match p {
        b'C' => Colorless,
        b'U' => Blue,
        b'R' => Red,
        b'B' => Black,
        b'G' => Green,
        b'W' => White,
        _ => panic!("invalid color"),
    }
}
fn fund(g: &mut GameState, pips: &str) {
    for p in pips.bytes() {
        g.player_mut(A).unwrap().mana_pool.add(symbol(p), 1);
    }
}
fn body(types: Vec<Subtype>) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Subject")
        .card_types(vec![CardType::Creature])
        .subtypes(types)
        .power_toughness(PowerToughness::fixed(3, 3))
        .mana_cost(ManaCost::from_generic(1))
        .build()
}
fn cast(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
}
fn abilities(g: &GameState, id: ObjectId) -> Vec<LegalAction> {
    compute_legal_actions(g,A).unwrap().into_iter().filter(|a|matches!(a,LegalAction::ActivateAbility{source,..}|LegalAction::ActivateManaAbility{source,..} if *source==id)).collect()
}
fn activate(g: &GameState, id: ObjectId) -> LegalAction {
    abilities(g, id)
        .into_iter()
        .find(|a| matches!(a, LegalAction::ActivateAbility { .. }))
        .expect("ordinary activation")
}

#[derive(Default)]
struct Pay {
    seen: Vec<ObjectId>,
    pick: Option<ObjectId>,
    many: bool,
    aim_player: bool,
}
impl DecisionMaker for Pay {
    fn view_cards(
        &mut self,
        _: &GameState,
        p: PlayerId,
        cards: &[ObjectId],
        ctx: &ViewCardsContext,
    ) {
        if ctx.public && p == B {
            self.seen.extend_from_slice(cards);
        }
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        for t in [
            self.pick.filter(|_| !self.aim_player).map(Target::Object),
            Some(Target::Player(B)),
        ]
        .into_iter()
        .flatten()
        {
            if c.requirements.len() == 1 && c.requirements[0].legal_targets.contains(&t) {
                return vec![t];
            }
        }
        SelectFirstDecisionMaker.decide_targets(g, c)
    }
    fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
        SelectFirstDecisionMaker.decide_boolean(g, c)
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if let Some(p) = self.pick {
            if c.min <= 1 && c.candidates.iter().any(|o| o.id == p && o.legal) {
                return vec![p];
            }
        }
        if self.many {
            return c
                .candidates
                .iter()
                .filter(|a| a.legal)
                .take(c.max.unwrap_or(usize::MAX))
                .map(|a| a.id)
                .collect();
        }
        SelectFirstDecisionMaker.decide_objects(g, c)
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(i) = c
            .options
            .iter()
            .position(|o| o.legal && o.description.contains("Witness"))
        {
            return vec![i];
        }
        SelectFirstDecisionMaker.decide_options(g, c)
    }
}
fn perform(g: &mut GameState, a: LegalAction, pick: Option<ObjectId>) -> Pay {
    let aim_player = matches!(&a,LegalAction::ActivateAbility{source,..} if g.object(*source).is_some_and(|o|o.name=="Siege-Gang Commander"));
    let optional = false;
    let mut dm = Pay {
        pick,
        aim_player,
        many: true,
        ..Pay::default()
    };
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let mut progress = respond(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(a),
        &mut dm,
    )
    .unwrap();
    for _ in 0..32 {
        if state.pending_cast.is_none()
            && state.pending_method_selection.is_none()
            && state.pending_activation.is_none()
            && state.pending_mana_ability.is_none()
        {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("announcement stalled")
        };
        assert_eq!(ctx.player(), A);
        assert_ne!(g.turn.priority_player, Some(B));
        progress = if state
            .pending_cast
            .as_ref()
            .is_some_and(|p| p.stage == CastStage::ChoosingOptionalCosts)
        {
            let costs = if optional { vec![(0, 1)] } else { vec![] };
            respond(
                g,
                &mut q,
                &mut state,
                &PriorityResponse::OptionalCosts(costs),
                &mut dm,
            )
        } else if matches!(&ctx,DecisionContext::Number(n) if n.is_x_value) {
            respond(g, &mut q, &mut state, &PriorityResponse::XValue(1), &mut dm)
        } else {
            answer(g, &mut q, &mut state, &ctx, &mut dm)
        }
        .unwrap();
    }
    assert!(
        state.pending_cast.is_none()
            && state.pending_method_selection.is_none()
            && state.pending_activation.is_none()
            && state.pending_mana_ability.is_none()
    );
    dm
}
fn announce(g: &mut GameState, id: ObjectId) -> Pay {
    let key = g.object(id).unwrap().stable_id;
    let action = cast(g, id).expect("spell is castable");
    let dm = perform(g, action, None);
    let spell = g.find_object_by_stable_id(key).unwrap();
    assert_eq!(g.object(spell).unwrap().zone, Zone::Stack);
    assert_eq!(g.stack.last().unwrap().object_id, spell);
    dm
}
fn attack(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    let list: Vec<_> = ids
        .iter()
        .map(|&creature| {
            g.remove_summoning_sickness(creature);
            AttackerDeclaration {
                creature,
                target: AttackTarget::Player(B),
            }
        })
        .collect();
    apply_attacker_declarations(g, &mut combat, &mut q, &list).unwrap();
    g.combat = Some(combat);
    q
}
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, CombatState, apply_attacker_declarations,
    game_loop::{put_triggers_on_stack_with_dm, try_drain_pending_trigger_events},
};
fn shared(name: &str, route: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn simple(t: CardType) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Other")
        .card_types(vec![t])
        .build()
}
fn resolve(g: &mut GameState, pick: Option<ObjectId>) {
    resolve_stack_entry_with(
        g,
        &mut Pay {
            pick,
            many: true,
            ..Pay::default()
        },
    )
    .unwrap()
    .expect_complete();
}
fn trigger(g: &mut GameState, c: &Case, x: ObjectId, last: bool, t: Vec<Target>) {
    let mut it = c.def.abilities.iter().filter_map(|a| match &a.kind {
        AbilityKind::Triggered(x) => Some(x.effects.clone()),
        _ => None,
    });
    let p = if last { it.last() } else { it.next() }.unwrap();
    let o = g.object(x).unwrap();
    g.push_to_stack(
        StackEntry::ability(x, A, p)
            .with_source_info(o.stable_id, o.name.to_string())
            .with_targets(t),
    );
}
fn as_cost(c: &Case, cost: &str) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    fund(&mut g, cost);
    let d = match c.id {
        159 => {
            let x = g.create_object_from_definition(
                &shared("Think Twice", "think-twice"),
                B,
                Zone::Stack,
            );
            g.push_to_stack(StackEntry::new(x, B));
            shared(
                "Merfolk of the Pearl Trident",
                "merfolk-of-the-pearl-trident",
            )
        }
        14106 => simple(CardType::Land),
        27656 => body(vec![Subtype::Goblin]),
        13503 => simple(CardType::Artifact),
        _ => body(vec![]),
    };
    let enemy = g.create_object_from_definition(&d, B, Zone::Battlefield);
    if matches!(c.id, 35735 | 35736) {
        g.create_object_from_definition(&d, A, Zone::Hand);
        g.create_object_from_definition(&d, A, Zone::Hand);
    } else {
        assert!(cast(&g, id).is_none());
    }
    let x = g.create_object_from_definition(&d, A, Zone::Battlefield);
    let y = g.create_object_from_definition(&d, A, Zone::Battlefield);
    let a = cast(&g, id).unwrap();
    perform(&mut g, a, if c.id == 9369 { Some(x) } else { None });
    assert!(g.battlefield.contains(&enemy));
    let paid = [x, y]
        .into_iter()
        .filter(|z| !g.battlefield.contains(z))
        .count();
    if matches!(c.id, 35735 | 35736) {
        assert_eq!(paid, 2);
        assert!(g.player(A).unwrap().hand.is_empty());
        resolve(&mut g, None);
        assert_eq!(g.player(B).unwrap().life, 15);
    } else {
        assert_eq!(paid, 1);
        assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
        if c.id == 9369 {
            assert_eq!(g.stack[0].targets, vec![Target::Object(x)]);
            assert!(!g.battlefield.contains(&x));
            resolve(&mut g, None);
            assert_eq!(g.current_power(y), Some(3));
        }
        if c.id == 27656 {
            resolve(&mut g, None);
            assert_eq!(g.player(B).unwrap().life, 15);
        }
        if c.id == 159 {
            resolve(&mut g, None);
            assert!(g.stack.is_empty());
        }
    }
}
fn self_cost(c: &Case, cost: &str) {
    let mut g = game();
    let mut d = c.def.clone();
    if matches!(c.id, 19952 | 59497) {
        let mut h = game();
        let s = h.create_object_from_definition(&d, A, Zone::Battlefield);
        h.remove_summoning_sickness(s);
        fund(&mut h, cost);
        assert!(abilities(&h, s).is_empty());
        d.card.card_types.push(CardType::Artifact);
    }
    let x = g.create_object_from_definition(&d, A, Zone::Battlefield);
    g.remove_summoning_sickness(x);
    fund(&mut g, cost);
    let n = match c.id {
        7613 => 10,
        8486 => 2,
        37704 => 3,
        _ => 1,
    };
    for _ in 1..n {
        g.create_object_from_definition(&simple(CardType::Artifact), A, Zone::Battlefield);
    }
    let pick = if matches!(c.id, 5305 | 23296 | 49202) {
        creature(&mut g, "Target", 2, 2)
    } else {
        x
    };
    g.create_object_from_definition(&body(vec![]), A, Zone::Library);
    let sacrifice = if matches!(c.id, 5305 | 23296) {
        pick
    } else {
        x
    };
    let stable = g.object(sacrifice).unwrap().stable_id;
    let a = activate(&g, x);
    perform(&mut g, a, Some(pick));
    let dead = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(dead).unwrap().zone, Zone::Graveyard);
    assert_eq!(g.player(A).unwrap().graveyard.len(), n);
    assert!(abilities(&g, sacrifice).is_empty());
    if matches!(c.id, 5305 | 23296 | 59596) {
        assert_eq!(g.stack[0].targets, vec![Target::Object(pick)]);
        assert!(!g.battlefield.contains(&pick));
    }
    if matches!(c.id, 22551 | 16230) {
        assert_eq!(
            g.turn_store.turn_history.total_creatures_died_this_turn(),
            1
        );
    }
    resolve(&mut g, None);
    assert_eq!(g.object(dead).unwrap().zone, Zone::Graveyard);
    assert_eq!(g.counter_count(dead, CounterType::PlusOnePlusOne), 0);
    match c.id {
        10517 | 10518 => {
            assert_eq!(g.battlefield.len(), 1);
            assert_eq!(g.current_power(g.battlefield[0]), Some(3));
        }
        26679 => {
            assert_eq!(g.player(A).unwrap().life, 21);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        7613 => assert_eq!(g.player(B).unwrap().life, 10),
        5305 => assert_eq!(g.player(B).unwrap().life, 20),
        49202 => assert_eq!(g.current_power(pick), Some(2)),
        _ => {}
    }
}
fn tribe(c: &Case, cost: &str) {
    for self_only in [false, true] {
        let mut g = game();
        let mut d = c.def.clone();
        if c.id == 35831 {
            d.card.subtypes.push(Subtype::Zombie);
        }
        let x = g.create_object_from_definition(
            &d,
            A,
            if c.id == 57467 {
                Zone::Graveyard
            } else {
                Zone::Battlefield
            },
        );
        g.remove_summoning_sickness(x);
        fund(&mut g, cost);
        if c.id == 61739 {
            creature(&mut g, "Non-spirit", 2, 2);
        }
        let sub = match c.id {
            11734 | 35831 => Subtype::Zombie,
            37223 => Subtype::Soldier,
            37359 => Subtype::Serpent,
            57467 | 61739 | 66394 => Subtype::Spirit,
            _ => Subtype::Goblin,
        };
        let donor = if c.id == 58023 {
            d.clone()
        } else {
            body(vec![sub])
        };
        let n = match c.id {
            57467 => 8,
            58023 => 6,
            _ => 1,
        };
        let mut paid = vec![];
        if c.id == 58023 || (self_only && matches!(c.id, 58995 | 59594 | 60084)) {
            paid.push(x);
        }
        while paid.len() < n {
            if !matches!(c.id, 58995 | 59594 | 60084) {
                assert!(abilities(&g, x).is_empty());
            }
            let z = if matches!(c.id, 11734 | 12431) {
                g.create_token_object_from_definition(&donor, A, Zone::Battlefield)
            } else {
                g.create_object_from_definition(&donor, A, Zone::Battlefield)
            };
            paid.push(z);
        }
        let a = abilities(&g, x).into_iter().next().unwrap();
        perform(&mut g, a, Some(paid[0]));
        for id in &paid {
            assert!(!g.battlefield.contains(id));
            assert!(abilities(&g, *id).is_empty());
        }
        if c.id == 59594 {
            if !self_only {
                let a = abilities(&g, x).into_iter().next().unwrap();
                perform(&mut g, a, Some(x));
            }
            assert_eq!(
                g.player(A).unwrap().mana_pool.total(),
                if self_only { 1 } else { 2 }
            );
            assert!(abilities(&g, x).is_empty());
        } else {
            resolve(&mut g, None);
            match c.id {
                11734 => assert_eq!(g.battlefield.len(), 3),
                12431 => assert!(g.battlefield.iter().any(|&p| g.current_power(p) == Some(4))),
                57467 => assert_eq!(g.battlefield.len(), 1),
                35831 => assert_eq!(g.counter_count(x, CounterType::PlusOnePlusOne), 2),
                58995 => assert_eq!(g.player(B).unwrap().life, 18),
                60084 => assert_eq!(g.player(B).unwrap().life, 19),
                _ => {}
            }
        }
        if !matches!(c.id, 58995 | 59594 | 60084) {
            break;
        }
    }
}
fn walker(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Planeswalker])
        .loyalty(10)
        .build();
    g.create_object_from_definition(&d, p, Zone::Battlefield)
}
fn gut(c: &Case) {
    let mut g = game();
    let mut d = c.def.clone();
    if c.id == 29387 {
        d.card.card_types.push(CardType::Artifact);
    }
    let gut = g.create_object_from_definition(&d, A, Zone::Battlefield);
    let a = creature(&mut g, "Attacker", 3, 3);
    let mut q = attack(&mut g, &[a]);
    q.entries.retain(|e| e.source == gut);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut SelectFirstDecisionMaker).unwrap();
    if c.id == 29381 {
        g.create_object_from_definition(&shared("Propaganda", "propaganda"), B, Zone::Battlefield);
    }
    let defender = if c.id == 29395 {
        AttackTarget::Planeswalker(walker(&mut g, B))
    } else {
        AttackTarget::Player(B)
    };
    let victim = if c.id == 29387 {
        gut
    } else {
        creature(&mut g, "Late arrival", 1, 1)
    };
    resolve(&mut g, Some(victim));
    assert!(!g.battlefield.contains(&victim));
    assert!(g.battlefield.contains(&a));
    let state = g.combat.as_ref().unwrap();
    assert!(!ironsmith::combat_state::is_attacking(state, gut));
    assert_eq!(state.attackers.len(), 2);
    let new = state.attackers.iter().find(|p| p.creature != a).unwrap();
    assert_eq!(new.target, defender);
    assert_eq!(g.current_power(new.creature), Some(4));
    assert!(g.is_tapped(new.creature));
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    assert!(q.entries.iter().all(|t| t.source != gut));
}
fn on_trigger(c: &Case) {
    let mut g = game();
    let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let before = g.current_power(x);
    let d = match c.id {
        62053 | 21839 | 66918 => shared("Mountain", "mountain"),
        20854 => simple(CardType::Enchantment),
        34445 => simple(CardType::Artifact),
        38678 => c.def.clone(),
        _ => body(vec![]),
    };
    let copies = match c.id {
        14314 | 18536 | 26990 | 37079 | 60341 | 66391 => 0,
        38678 | 60345 => 1,
        _ => 3,
    };
    let mut donors = vec![];
    for _ in 0..copies {
        donors.push(g.create_object_from_definition(&d, A, Zone::Battlefield));
    }
    let library = if c.id == 62053 {
        shared("Forest", "forest")
    } else {
        body(vec![])
    };
    for _ in 0..4 {
        g.create_object_from_definition(&library, A, Zone::Library);
    }
    if c.id == 14315 {
        for _ in 0..2 {
            g.create_object_from_definition(&body(vec![]), A, Zone::Hand);
        }
    }
    let victim = if matches!(c.id, 10308 | 7643 | 30224 | 66918) {
        Some(g.create_object_from_definition(&body(vec![]), B, Zone::Battlefield))
    } else {
        None
    };
    trigger(&mut g, c, x, matches!(c.id, 26990 | 66918), vec![]);
    if c.id == 18539 {
        let mut h = g.clone();
        fund(&mut h, "CR");
        resolve(&mut h, None);
        assert_eq!(h.player(A).unwrap().mana_pool.total(), 2);
        assert_eq!(h.battlefield.len(), 4);
    }
    if matches!(c.id, 18536 | 18538 | 18539) {
        fund(&mut g, "CCRCCR");
    }
    if c.id == 38678 || c.id == 60345 {
        let mut h = g.clone();
        h.move_object_by_effect(donors[0], Zone::Exile).unwrap();
        resolve(&mut h, None);
        if c.id == 38678 {
            assert!(h.battlefield.contains(&x));
            assert_eq!(h.player(A).unwrap().life, 13);
        } else {
            assert!(!h.battlefield.contains(&x));
        }
    }
    resolve(&mut g, None);
    assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
    if copies == 0 {
        assert!(!g.battlefield.contains(&x));
    }
    match c.id {
        7643 | 10308 | 30224 => {
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut SelectFirstDecisionMaker).unwrap();
            assert_eq!(g.stack.len(), 1);
        }
        8332 | 8333 | 17182 => {
            assert_eq!(g.current_power(x), Some(before.unwrap() + 2));
            assert!(g.stack.is_empty());
        }
        14314 | 21839 | 66391 => assert_eq!(g.player(A).unwrap().hand.len(), 1),
        14315 => assert_eq!(g.turn_store.turn_history.cards_drawn_by_player(A), 1),
        18536 | 18538 | 18539 => {
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 3);
            assert_eq!(g.player(A).unwrap().library.len(), 3);
        }
        20854 => assert_eq!(g.player(A).unwrap().library.len(), 3),
        22211 => assert_eq!(g.battlefield.len(), 4),
        34445 => {
            assert_eq!(g.counter_count(x, CounterType::PlusOnePlusOne), 2);
            assert_eq!(g.player(B).unwrap().life, 18);
        }
        38678 => {
            assert_eq!(g.player(A).unwrap().life, 20);
            assert!(g.battlefield.contains(&x));
        }
        62053 => assert_eq!(g.player(A).unwrap().library.len(), 2),
        66918 => assert_eq!(g.damage_on(victim.unwrap()), 3),
        _ => {}
    }
}
fn on_resolve(c: &Case, cost: &str) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    fund(&mut g, cost);
    if matches!(c.id, 72962 | 72963) {
        let one = g.create_object_from_definition(&body(vec![]), A, Zone::Graveyard);
        let two = g.create_object_from_definition(&body(vec![]), A, Zone::Graveyard);
        announce(&mut g, id);
        let victim = creature(&mut g, "Late arrival", 2, 2);
        for n in 0..=2 {
            let mut h = g.clone();
            for x in [one, two].into_iter().take(n) {
                h.move_object_by_effect(x, Zone::Exile).unwrap();
            }
            resolve(&mut h, None);
            assert_eq!(h.battlefield.contains(&victim), n == 2);
            assert_eq!(
                h.battlefield.iter().filter(|&&x| h.is_tapped(x)).count(),
                2 - n
            );
        }
        return;
    }
    let t = match c.id {
        30810 | 56498 => CardType::Land,
        _ => CardType::Artifact,
    };
    let x = g.create_object_from_definition(&simple(t), A, Zone::Battlefield);
    let y = g.create_object_from_definition(&simple(t), A, Zone::Battlefield);
    for _ in 0..2 {
        g.create_object_from_definition(&body(vec![]), A, Zone::Graveyard);
        g.create_object_from_definition(&simple(CardType::Land), A, Zone::Library);
    }
    announce(&mut g, id);
    assert!(g.battlefield.contains(&x) && g.battlefield.contains(&y));
    let mut h = g.clone();
    let src = h.new_object_id();
    let s = h.stack[0].object_id;
    h.push_to_stack(StackEntry::ability(
        src,
        B,
        vec![Effect::counter(ChooseSpec::SpecificObject(s))],
    ));
    resolve(&mut h, None);
    assert!(h.stack.is_empty());
    assert!(h.battlefield.contains(&x) && h.battlefield.contains(&y));
    resolve(&mut g, None);
    assert!(!g.battlefield.contains(&x) && !g.battlefield.contains(&y));
}
fn absent(c: &Case) {
    for stays in [true, false] {
        let mut g = game();
        let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let mut targets = vec![];
        match c.id {
            8678 => {
                targets.push(Target::Player(B));
                g.create_object_from_definition(&body(vec![]), B, Zone::Hand);
            }
            32539 => {
                for _ in 0..7 {
                    g.create_object_from_definition(&simple(CardType::Land), A, Zone::Battlefield);
                }
            }
            49339 => {
                for _ in 0..4 {
                    creature(&mut g, "Small", 1, 1);
                }
            }
            44155 => {
                g.add_counters(x, CounterType::PlusOnePlusOne, 2);
            }
            8741 => {
                g.object_mut(x).unwrap().owner = B;
            }
            _ => {}
        }
        if c.id == 44155 {
            let spell = g.create_object_from_definition(&shared("Shock", "shock"), B, Zone::Stack);
            g.push_to_stack(StackEntry::new(spell, B).with_targets(vec![Target::Object(x)]));
            let ev = ironsmith::TriggerEvent::new_with_provenance(
                ironsmith::events::BecomesTargetedEvent::from_stack_entry(
                    Target::Object(x),
                    &g.stack[0],
                ),
                Default::default(),
            );
            g.queue_trigger_event(ev.provenance(), ev);
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            ironsmith::game_loop::put_triggers_on_stack_with_dm(
                &mut g,
                &mut q,
                &mut SelectFirstDecisionMaker,
            )
            .unwrap();
            assert_eq!(g.stack.len(), 2);
        } else {
            trigger(&mut g, c, x, true, targets);
        }
        if !stays {
            g.move_object_by_effect(x, Zone::Exile).unwrap();
        }
        resolve(&mut g, None);
        assert!(!g.battlefield.contains(&x));
        match c.id {
            4629 => assert_eq!(g.battlefield.len(), usize::from(stays)),
            8678 => assert!(g.player(B).unwrap().hand.is_empty()),
            8741 => assert_eq!(g.player(A).unwrap().life, if stays { 13 } else { 20 }),
            32539 | 49339 => assert!(g.battlefield.is_empty()),
            44155 => assert_eq!(g.battlefield.len(), 6),
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    let (kind, cost) = c.scenario.split_once(':').unwrap();
    match kind {
        "cast" => as_cost(c, cost),
        "self" => self_cost(c, cost),
        "tribe" => tribe(c, cost),
        "gut" => gut(c),
        "on_trigger" => on_trigger(c),
        "resolve" => on_resolve(c, cost),
        "absent" => absent(c),
        _ => unreachable!(),
    }
}
