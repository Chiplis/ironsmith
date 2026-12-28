//! An exiled card and the spells cast or copied from it have different identities.
use super::*;
use ironsmith::{
    Ability, AbilityKind, AttackTarget, AttackerDeclaration, AttackerInfo, CastingMethod,
    ChooseSpec, CombatState, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol,
    ObjectFilter, PlayerFilter, PriorityLoopState, PriorityResponse, StackEntry, StaticAbility,
    Step, Target, TotalCost, TriggerQueue, Value, apply_attacker_declarations, check_triggers,
    compute_legal_actions,
    costs::Cost,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    decisions::context::{
        BooleanContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        apply_decision_context_with_dm, apply_priority_response_with_dm,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    generate_step_trigger_events,
    grant::Grantable,
    object::AttachmentTarget,
    triggers::{Trigger, check_delayed_triggers},
};
use std::sync::OnceLock;
const HELIX: &str = "Spellweaver Helix";
const POOL: &str = "Knowledge Pool";
const TAIGAM: &str = "Taigam, Ojutai Master";
const TIME: &str = "Cast Through Time";
const MIRROR: &str = "Panoptic Mirror";
struct Decide(bool);
impl DecisionMaker for Decide {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 && c.can_accept
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        c.options
            .iter()
            .filter(|i| i.legal)
            .map(|i| i.index)
            .take(if self.0 { c.min.max(1) } else { c.min })
            .collect()
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        First.decide_targets(g, c)
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if self.0 {
            c.candidates
                .iter()
                .filter(|i| i.legal)
                .map(|i| i.id)
                .take(c.min.max(1))
                .collect()
        } else {
            First.decide_objects(g, c)
        }
    }
}
fn resolve(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(g, &mut Decide(yes))
        .unwrap()
        .expect_complete();
}
fn drain(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn spell(n: &str, t: CardType) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), n)
        .card_types(vec![t])
        .mana_cost(ManaCost::new())
        .with_spell_effect(vec![Effect::gain_life(1)])
        .build()
}
fn restricted() -> &'static CardDefinition {
    static S: OnceLock<CardDefinition> = OnceLock::new();
    S.get_or_init(|| {
        subject(&json!({"route":"spinal-embrace","faces":["Spinal Embrace"]})).remove(0)
    })
}
fn victim(g: &mut GameState) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Opponent creature")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 4))
        .build();
    g.create_object_from_definition(&d, B, Zone::Battlefield)
}
fn counter(g: &mut GameState, id: ObjectId) {
    let marker = creature(g, "Stop", 1, 2);
    g.push_to_stack(StackEntry::ability(
        marker,
        B,
        vec![Effect::counter(ChooseSpec::SpecificObject(id))],
    ));
    resolve(g, false);
    assert!(!g.stack.iter().any(|e| e.object_id == id));
}
fn fund(g: &mut GameState, d: &CardDefinition) {
    for pip in d.card.mana_cost.as_ref().unwrap().pips() {
        let pool = &mut g.player_mut(A).unwrap().mana_pool;
        match pip[0] {
            ManaSymbol::Generic(n) => pool.add(ManaSymbol::Colorless, n as u32),
            ManaSymbol::X => pool.add(ManaSymbol::Colorless, 1),
            s => pool.add(s, 1),
        }
    }
}
fn offered(g: &GameState, id: ObjectId, right: bool) -> Option<LegalAction> {
    compute_legal_actions(g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method,..} if *spell_id==id &&
        matches!(casting_method.origin_method(),CastingMethod::SplitOtherHalf|CastingMethod::SplitOtherHalfPlayFrom{..})==right))
}

fn cast(g: &mut GameState, a: LegalAction) {
    let depth = g.stack.len();
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let dm = &mut First;
    let mut p = apply_priority_response_with_dm(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(a),
        dm,
    )
    .unwrap();
    for _ in 0..28 {
        if state.pending_cast.is_none() && state.pending_method_selection.is_none() {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = p else {
            panic!("interrupted proposal")
        };
        // An X prompt can have an unbounded maximum. Choose the value
        // budgeted by fund() rather than maximizing the payment.
        p = if matches!(&ctx, ironsmith::decisions::context::DecisionContext::Number(n) if n.is_x_value) {
            apply_priority_response_with_dm(g, &mut q, &mut state, &PriorityResponse::XValue(1), dm)
        } else {
            apply_decision_context_with_dm(g, &mut q, &mut state, &ctx, dm)
        }.unwrap();
    }
    assert!(state.pending_cast.is_none() && state.pending_method_selection.is_none());
    // The final priority response can already have stacked cast triggers.
    // The announced spell must occupy the next slot below any such triggers.
    assert!(g.stack.len() > depth && !g.stack[depth].is_ability);
    assert!(g.stack.iter().skip(depth + 1).all(|entry| entry.is_ability));
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
}
fn grant(g: &mut GameState, zone: Zone, src: ObjectId, filter: ObjectFilter) {
    g.effect_store
        .grant_registry
        .grant_to_filter_until_end_of_turn(
            filter,
            zone,
            A,
            Grantable::play_from(),
            src,
            g.turn.turn_number,
        );
}

fn from_hand(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let id = g.create_object_from_definition(d, A, Zone::Hand);
    let key = g.object(id).unwrap().stable_id;
    g.turn.priority_player = Some(A);
    fund(g, d);
    let a = offered(g, id, false).expect("cast from hand");
    cast(g, a);
    let now = g.find_object_by_stable_id(key).unwrap();
    assert_eq!(g.object(now).unwrap().zone, Zone::Stack);
    now
}
fn upkeep(g: &mut GameState) {
    g.turn.turn_number += 2;
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    g.turn.priority_player = Some(A);
    let event = generate_step_trigger_events(g).unwrap();
    let mut q = TriggerQueue::new();
    q.entries.extend(check_triggers(g, &event));
    q.entries.extend(check_delayed_triggers(g, &event));
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn after(c: &Case, k: &str) {
    let mut g = game();
    for f in &c.faces {
        g.register_linked_face_definition(f);
    }
    let left = &c.faces[0];
    let right = &c.faces[1];
    let src = creature(&mut g, "Permission source", 1, 4);
    creature(&mut g, "Sacrifice witness", 1, 3);
    victim(&mut g);
    let needs_front = !matches!(k, "leave" | "moved");
    let name = left.card.name.as_str();
    if name == "Farm" && needs_front {
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareBlockers);
        g.combat = Some(CombatState {
            attackers: vec![AttackerInfo {
                creature: src,
                target: AttackTarget::Player(B),
            }],
            ..Default::default()
        });
    } else if name == "Refuse" || needs_front {
        let pending =
            g.create_object_from_definition(&spell("Pending", CardType::Instant), B, Zone::Stack);
        g.push_to_stack(StackEntry::new(pending, B));
    }
    let zone = match k {
        "other" => Zone::Exile,
        "leave" | "moved" | "grave" => Zone::Graveyard,
        _ => Zone::Hand,
    };
    let id = g.create_object_from_definition(left, A, zone);
    let key = g.object(id).unwrap().stable_id;
    fund(&mut g, left);
    fund(&mut g, right);
    if k == "grave" || k == "other" {
        assert!(offered(&g, id, false).is_none());
        grant(&mut g, zone, src, ObjectFilter::default());
    }
    if needs_front {
        let a = offered(&g, id, false).expect("front spell available");
        if k != "grave" {
            assert!(offered(&g, id, true).is_none());
        }
        if k == "other" {
            return;
        }
        if k != "grave" {
            cast(&mut g, a);
            let spell_id = g.stack.last().unwrap().object_id;
            assert_eq!(g.object(spell_id).unwrap().name, left.card.name);
            let mut q = TriggerQueue::new();
            let mut state = PriorityLoopState::new(g.players_in_game());
            for p in [A, B] {
                assert_eq!(g.turn.priority_player, Some(p));
                apply_priority_response_with_dm(
                    &mut g,
                    &mut q,
                    &mut state,
                    &PriorityResponse::PriorityAction(LegalAction::PassPriority),
                    &mut First,
                )
                .unwrap();
            }
            assert_eq!(g.turn.priority_player, Some(A));
            let grave = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(g.object(grave).unwrap().zone, Zone::Graveyard);
            assert!(offered(&g, grave, false).is_none());
            if name == "Farm" {
                assert!(offered(&g, grave, true).is_none(), "sorcery in combat");
                g.turn.phase = Phase::NextMain;
                g.turn.step = None;
                g.combat = None;
            }
            assert!(offered(&g, grave, true).is_some());
            return;
        }
    }
    if k == "grave" && name != "Refuse" {
        // Failure and Reduce require a spell on the stack, while Farm
        // requires combat. Give their sorcery halves a legal main phase.
        if name == "Farm" {
            g.cleanup_effects_end_of_combat();
            g.turn.phase = Phase::NextMain;
            g.turn.step = None;
            g.combat = None;
        } else {
            resolve(&mut g, false);
        }
        g.turn.priority_player = Some(A);
        assert!(g.stack.is_empty());
    }
    let a = offered(&g, id, true).expect("aftermath half");
    cast(&mut g, a);
    let spell = g.find_object_by_stable_id(key).unwrap();
    assert!(!g.player(A).unwrap().graveyard.contains(&id));
    assert_eq!(g.stack.last().unwrap().object_id, spell);
    assert_eq!(g.object(spell).unwrap().name, right.card.name);
    assert_eq!(g.turn.priority_player, Some(A));
    if k == "moved" {
        return;
    }
    for method in 0..3 {
        let mut h = g.clone();
        match method {
            0 => resolve(&mut h, false),
            1 => counter(&mut h, spell),
            _ => {
                h.push_to_stack(StackEntry::ability(
                    src,
                    B,
                    vec![Effect::move_to_zone(
                        ChooseSpec::SpecificObject(spell),
                        Zone::Hand,
                        false,
                    )],
                ));
                resolve(&mut h, false);
            }
        }
        assert!(
            h.exile.contains(&h.find_object_by_stable_id(key).unwrap()),
            "leaving the stack by method {method}"
        );
    }
}
// Restriction caches are rebuilt at resolution. Supply an actual
// battlefield source so the prohibition survives the refresh.
fn prohibit_casting(g: &mut GameState) {
    let lock = CardDefinitionBuilder::new(CardId::new(), "Spell lock")
        .card_types(vec![CardType::Enchantment])
        .with_ability(Ability::static_ability(StaticAbility::opponents_cant_cast_spells()))
        .build();
    g.create_object_from_definition(&lock, B, Zone::Battlefield);
    g.refresh_continuous_state().unwrap();
    assert!(!g.can_cast_spells(A));
}
fn through(c: &Case) {
    let k = c.scenario.as_str();
    for variant in [false, true] {
        let mut g = game();
        let taigam = c.name == TAIGAM;
        let src = g.create_object_from_definition(
            &c.def,
            if k == "teferi" { B } else { A },
            if k == "finish" && variant {
                Zone::Hand
            } else {
                Zone::Battlefield
            },
        );
        if taigam {
            g.remove_summoning_sickness(src);
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            let mut combat = CombatState::default();
            let mut q = TriggerQueue::new();
            apply_attacker_declarations(
                &mut g,
                &mut combat,
                &mut q,
                &[AttackerDeclaration {
                    creature: src,
                    target: AttackTarget::Player(B),
                }],
            )
            .unwrap();
            g.turn.phase = Phase::NextMain;
            g.turn.step = None;
            if k == "left" && !variant {
                g.move_object_by_effect(src, Zone::Graveyard).unwrap();
            }
        }
        let mut b = CardDefinitionBuilder::new(CardId::new(), "Returning spell")
            .card_types(vec![CardType::Instant])
            .mana_cost(ManaCost::new());
        if k == "flashback" {
            b = b.flashback(ManaCost::new());
        }
        if matches!(k, "twice" | "teferi") {
            b = b.rebound();
        }
        let mut e = vec![Effect::gain_life(1)];
        if k == "self" {
            e.push(Effect::move_to_zone(ChooseSpec::Source, Zone::Exile, false));
        }
        if k == "finish" {
            e.push(Effect::move_to_zone(
                ChooseSpec::SpecificObject(src),
                if variant {
                    Zone::Battlefield
                } else {
                    Zone::Graveyard
                },
                false,
            ));
        }
        let mut d = b.with_spell_effect(e).build();
        if k == "restricted" {
            d = restricted().clone();
            victim(&mut g);
            victim(&mut g);
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareBlockers);
        }
        let id = from_hand(&mut g, &d);
        let stable = g.object(id).unwrap().stable_id;
        let trigger = taigam || c.name.starts_with("Ojer");
        let missing = k == "left" && !variant;
        if trigger && !missing {
            assert_eq!(g.stack.len(), 2);
            if k == "died" || k == "fail" && taigam {
                g.move_object_by_effect(src, Zone::Graveyard).unwrap();
            }
            resolve(&mut g, false);
            if k == "left" && variant {
                g.move_object_by_effect(src, Zone::Graveyard).unwrap();
            }
        }
        let fail = k == "fail" && variant;
        if fail {
            counter(&mut g, id);
        } else {
            resolve(&mut g, false);
        }
        let no = missing || fail || k == "finish" && !variant;
        let zone = |g: &GameState| {
            g.object(g.find_object_by_stable_id(stable).unwrap())
                .unwrap()
                .zone
        };
        if k == "finish" {
            assert_eq!(
                g.battlefield
                    .iter()
                    .any(|&id| g.object(id).unwrap().name.as_str() == TIME),
                variant,
                "Cast Through Time at completion"
            );
        }
        assert_eq!(zone(&g), if no { Zone::Graveyard } else { Zone::Exile });
        if k == "gone" && variant {
            g.move_object_by_effect(src, Zone::Graveyard).unwrap();
        }
        upkeep(&mut g);
        if no || k == "self" {
            assert!(g.stack.is_empty());
            continue;
        }
        assert_eq!(g.stack.len(), 1);
        let decline = k == "mandatory" && !variant || k == "optional" && !variant;
        if k == "optional" && variant {
            prohibit_casting(&mut g);
        }
        resolve(&mut g, !decline);
        if decline || matches!(k, "restricted" | "optional" | "teferi") {
            assert!(g.stack.is_empty());
            assert_eq!(zone(&g), Zone::Exile);
            upkeep(&mut g);
            assert!(g.stack.is_empty());
            continue;
        }
        assert_eq!(g.stack.len(), 1);
        assert_eq!(zone(&g), Zone::Stack);
        resolve(&mut g, false);
        assert_eq!(zone(&g), Zone::Graveyard);
        assert_eq!(g.player(A).unwrap().life, 22);
        if k == "flashback" {
            let grave = g.find_object_by_stable_id(stable).unwrap();
            g.turn.priority_player = Some(A);
            let a = offered(&g, grave, false).expect("third cast via flashback");
            cast(&mut g, a);
            resolve(&mut g, false);
            assert_eq!(zone(&g), Zone::Exile);
            assert_eq!(g.player(A).unwrap().life, 23);
        }
    }
}
fn agreed(g: &mut GameState, src: ObjectId, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let id = g.create_object_from_definition(d, p, Zone::Exile);
    g.add_exiled_with_source_link(src, id);
    g.imprint_card(src, id);
    id
}
fn price() -> CardDefinition {
    let mut d = CardDefinitionBuilder::new(CardId::new(), "Variable price")
        .card_types(vec![CardType::Sorcery])
        .mana_cost(ManaCost::from_symbols(vec![
            ManaSymbol::X,
            ManaSymbol::Green,
        ]))
        .overload(ManaCost::new())
        .with_spell_effect(vec![Effect::gain_life(Value::X)])
        .build();
    d.additional_cost = TotalCost::from_cost(Cost::life(3));
    d
}
fn link(c: &Case) {
    let mut g = game();
    let k = c.scenario.as_str();
    let name = c.name.as_str();
    let src = g.create_object_from_definition(
        &c.def,
        A,
        if name == HELIX {
            Zone::Hand
        } else {
            Zone::Battlefield
        },
    );
    let original = spell("First sorcery", CardType::Sorcery);
    let mut other = spell("Second sorcery", CardType::Sorcery);
    other.card.mana_cost = Some(ManaCost::from_generic(4));
    if k == "price" {
        other = price();
    }
    if k == "same" {
        other = original.clone();
    }
    if k == "targets" {
        other = CardDefinitionBuilder::new(CardId::new(), "Must tap")
            .card_types(vec![CardType::Sorcery])
            .mana_cost(ManaCost::from_generic(3))
            .with_spell_effect(vec![Effect::tap(ChooseSpec::target(ChooseSpec::Object(
                ObjectFilter::default()
                    .with_type(CardType::Creature)
                    .in_zone(Zone::Battlefield),
            )))])
            .build();
    }
    if name == HELIX {
        // Resolve the real imprint trigger, preserving the source's
        // linked exile identity and the identity of both target cards.
        let mut test = original.clone();
        let first = if k == "split" {
            let faces =
                subject(&json!({"route":"breaking-entering","faces":["Breaking","Entering"]}));
            for f in &faces {
                g.register_linked_face_definition(f);
            }
            test.card.name = "Entering".into();
            faces[0].clone()
        } else {
            original.clone()
        };
        let mut keys = Vec::new();
        for d in [&first, &other] {
            let x = g.create_object_from_definition(d, A, Zone::Graveyard);
            keys.push(g.object(x).unwrap().stable_id);
        }
        let src = g.move_object_by_effect(src, Zone::Battlefield).unwrap();
        drain(&mut g);
        assert_eq!(g.stack.len(), 1, "Helix imprint trigger");
        assert_eq!(
            g.stack[0].targets.len(),
            2,
            "two sorceries from one graveyard"
        );
        resolve(&mut g, true);
        let imprinted: Vec<_> = keys
            .into_iter()
            .map(|key| g.find_object_by_stable_id(key).unwrap())
            .collect();
        assert!(
            imprinted.iter().all(|x| g.exile.contains(x)),
            "Helix imprint must exile both"
        );
        let partner = imprinted[1];
        if k == "one" {
            g.move_object_by_effect(partner, Zone::Graveyard).unwrap();
        }
        let trigger = from_hand(&mut g, &test);
        if k == "one" {
            if g.stack.len() == 2 {
                resolve(&mut g, true);
            }
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].object_id, trigger);
            return;
        }
        assert_eq!(g.stack.len(), 2);
        assert_eq!(g.stack[1].object_id, src);
        if k == "lost" {
            g.move_object_by_effect(partner, Zone::Graveyard).unwrap();
        }
        if k == "removed" {
            g.move_object_by_effect(src, Zone::Graveyard).unwrap();
        }
        if k == "prohibit" {
            prohibit_casting(&mut g);
        }
        if k == "choice" {
            let mut h = g.clone();
            resolve(&mut h, false);
            assert_eq!(h.stack.len(), 1);
            struct CopyOnly(usize);
            impl DecisionMaker for CopyOnly {
                fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
                    self.0 += 1;
                    self.0 == 1
                }
            }
            let mut h = g.clone();
            let mut dm = CopyOnly(0);
            resolve_stack_entry_with(&mut h, &mut dm)
                .unwrap()
                .expect_complete();
            assert_eq!(h.stack.len(), 1);
            assert!(dm.0 >= 2);
        }
        resolve(&mut g, true);
        assert_eq!(g.stack[0].object_id, trigger);
        if matches!(k, "lost" | "prohibit" | "targets") {
            assert_eq!(g.stack.len(), 1);
            return;
        }
        assert_eq!(g.stack.len(), 2);
        assert!(g.exile.contains(&partner));
    } else if name == MIRROR {
        if k == "empty" {
            upkeep(&mut g);
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g, true);
            assert!(g.stack.is_empty());
            agreed(&mut g, src, &original, A);
        }
        agreed(&mut g, src, &other, A);
        upkeep(&mut g);
        assert_eq!(g.stack.len(), 1);
        resolve(&mut g, true);
        assert_eq!(g.stack.len(), 1);
    } else {
        unreachable!()
    }
    let copy = g.stack.last().unwrap();
    assert_eq!(copy.controller, A);
    let obj = g.object(copy.object_id).unwrap();
    if k != "empty" {
        assert_eq!(obj.name, other.card.name);
    }
    assert_eq!(obj.mana_spent_to_cast.total(), 0);
    if k == "price" {
        assert_eq!(g.player(A).unwrap().life, 17);
        assert_eq!(copy.x_value.unwrap_or_default(), 0);
        assert!(!matches!(
            copy.casting_method.origin_method(),
            CastingMethod::Alternative(_)
        ));
        resolve(&mut g, false);
        assert_eq!(g.player(A).unwrap().life, 17);
    }
}
fn scepter(c: &Case) {
    for gone in [true, false] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let d = spell("Imprint", CardType::Instant);
        let ex = agreed(&mut g, src, &d, A);
        let (i, prog) = c
            .def
            .abilities
            .iter()
            .enumerate()
            .find_map(|(i, a)| match &a.kind {
                AbilityKind::Activated(a) => Some((i, a.effects.clone())),
                _ => None,
            })
            .unwrap();
        let e = StackEntry::ability(src, A, prog)
            .with_ability_index(i)
            .with_source_info(g.object(src).unwrap().stable_id, c.name.clone())
            .with_source_snapshot(ironsmith::UnifiedObjectSnapshot::from_object(
                g.object(src).unwrap(),
                &g,
            ));
        g.push_to_stack(e);
        g.move_object_by_effect(if gone { src } else { ex }, Zone::Graveyard)
            .unwrap();
        resolve(&mut g, true);
        assert_eq!(g.stack.len(), usize::from(gone));
        if gone {
            assert_eq!(g.object(g.stack[0].object_id).unwrap().name, d.card.name);
            assert!(g.exile.contains(&ex));
        }
    }
}
fn pool(c: &Case) {
    let k = c.scenario.as_str();
    for variant in [false, true] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let mut prize = spell("Loan", CardType::Sorcery);
        prize.card.mana_cost = Some(ManaCost::from_generic(5));
        match k {
            "land" => {
                prize = CardDefinitionBuilder::new(CardId::new(), "Land")
                    .card_types(vec![CardType::Land])
                    .build();
            }
            "timing" => {
                victim(&mut g);
                prize = if variant {
                    restricted().clone()
                } else {
                    CardDefinitionBuilder::new(CardId::new(), "Borrowed creature")
                        .mana_cost(ManaCost::from_generic(4))
                        .card_types(vec![CardType::Creature])
                        .power_toughness(PowerToughness::fixed(3, 4))
                        .build()
                };
            }
            "required" => {
                prize.additional_cost = TotalCost::from_cost(Cost::life(3));
                if variant {
                    g.player_mut(A).unwrap().life = 2;
                }
            }
            "kicker" => {
                prize
                    .optional_costs
                    .push(ironsmith::OptionalCost::kicker(TotalCost::from_cost(
                        Cost::life(2),
                    )))
            }
            _ => {}
        }
        let ex = if k == "theirs" && variant {
            // A spell exiled by the triggered exchange is also linked.
            let id = g.create_object_from_definition(&prize, B, Zone::Hand);
            let stable = g.object(id).unwrap().stable_id;
            g.turn.active_player = B;
            g.turn.priority_player = Some(B);
            g.player_mut(B).unwrap().mana_pool.colorless = 5;
            let a = compute_legal_actions(&g, B)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
                .unwrap();
            cast(&mut g, a);
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g, false);
            assert!(g.stack.is_empty());
            let linked = g.find_object_by_stable_id(stable).unwrap();
            assert!(g.exile.contains(&linked));
            linked
        } else {
            agreed(&mut g, src, &prize, B)
        };
        let second = if k == "multiple" {
            let second = g.create_object_from_definition(
                &c.def,
                if variant { B } else { A },
                Zone::Battlefield,
            );
            agreed(&mut g, second, &spell("Other pool", CardType::Sorcery), A);
            Some(second)
        } else {
            None
        };
        let mut original = spell("Hand spell", CardType::Instant);
        if k == "uncounterable" {
            original = CardDefinitionBuilder::new(CardId::new(), "Uncounterable")
                .card_types(vec![CardType::Instant])
                .mana_cost(ManaCost::new())
                .with_spell_effect(vec![Effect::gain_life(8)])
                .with_ability(Ability::static_ability(StaticAbility::uncounterable()).in_zones(vec![Zone::Stack]))
                .build();
        }
        let watcher = if k == "another" {
            let w = CardDefinitionBuilder::new(CardId::new(), "Cast watcher")
                .card_types(vec![CardType::Enchantment])
                .with_trigger(
                    Trigger::spell_cast(None, PlayerFilter::You),
                    vec![Effect::gain_life(2)],
                )
                .build();
            Some(g.create_object_from_definition(&w, A, Zone::Battlefield))
        } else {
            None
        };
        g.turn.active_player = B;
        g.turn.priority_player = Some(A);
        let id = from_hand(&mut g, &original);
        let stable = g.object(id).unwrap().stable_id;
        assert_eq!(
            g.stack.len(),
            if second.is_some() || watcher.is_some() {
                3
            } else {
                2
            }
        );
        if let Some(w) = watcher {
            assert!(g.stack.iter().any(|e| e.object_id == w && e.is_ability));
            if g.stack[2].object_id == w {
                g.stack.swap(1, 2);
            }
            resolve(&mut g, false);
            resolve(&mut g, false);
            assert_eq!(g.player(A).unwrap().life, 22);
            assert!(g.stack.is_empty());
            continue;
        }
        if k == "uncounterable" {
            assert!(!g.can_be_countered(id));
        }
        if k == "countered" && variant {
            counter(&mut g, id);
            resolve(&mut g, true);
            assert!(g.stack.is_empty());
            assert!(g.exile.contains(&ex));
            continue;
        }
        let winner = g.stack.last().unwrap().object_id;
        if k == "multiple" && variant {
            // B is active. A's Pool goes on top.
            assert_eq!(winner, src);
        }
        resolve(&mut g, true);
        assert!(
            g.exile
                .contains(&g.find_object_by_stable_id(stable).unwrap())
        );
        let denied = k == "land" || variant && matches!(k, "required" | "timing");
        if denied {
            assert!(g.stack.is_empty());
            assert!(g.exile.contains(&ex));
            continue;
        }
        assert_eq!(g.stack.len(), if second.is_some() { 2 } else { 1 });
        let entry = g.stack.last().unwrap();
        assert_eq!(entry.controller, A);
        let obj = g.object(entry.object_id).unwrap();
        assert_eq!(
            obj.name,
            if winner == src {
                prize.card.name.as_str()
            } else {
                "Other pool"
            }
        );
        assert_eq!(obj.mana_spent_to_cast.total(), 0);
        if k == "theirs" {
            assert_eq!(obj.owner, B);
        }
        if k == "required" {
            assert_eq!(g.player(A).unwrap().life, 17);
        }
        if k == "kicker" {
            assert!(entry.optional_costs_paid.was_kicked());
            assert_eq!(g.player(A).unwrap().life, 18);
        }
        if second.is_some() {
            resolve(&mut g, false);
            resolve(&mut g, true);
            assert!(g.stack.is_empty());
        }
    }
}
fn mastery(c: &Case) {
    let k = c.scenario.as_str();
    for variant in [false, true] {
        let mut g = game();
        let three = c.name == "Mnemonic Deluge";
        let mut d = spell("Loan", CardType::Sorcery);
        d.card.mana_cost = Some(ManaCost::from_generic(5));
        let restricted_case = k == "timing" && !three && variant;
        if restricted_case {
            d = restricted().clone();
            victim(&mut g);
        }
        if k == "x" {
            d = CardDefinitionBuilder::new(CardId::new(), "Variable loan")
                .card_types(vec![CardType::Sorcery])
                .mana_cost(ManaCost::from_symbols(vec![
                    ManaSymbol::X,
                    ManaSymbol::Green,
                ]))
                .with_spell_effect(vec![Effect::gain_life(Value::X)])
                .build();
            g.player_mut(A).unwrap().mana_pool.colorless = 2;
        }
        let original =
            g.create_object_from_definition(&d, if three { B } else { A }, Zone::Graveyard);
        let stable = g.object(original).unwrap().stable_id;
        let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(id, A).with_targets(vec![Target::Object(original)]));
        let accept = k != "decline" || variant;
        resolve(&mut g, accept);
        let ex = g.find_object_by_stable_id(stable).unwrap();
        assert!(g.exile.contains(&ex));
        let expected = if !accept || restricted_case {
            0
        } else if three {
            3
        } else {
            1
        };
        assert_eq!(g.stack.len(), expected);
        for entry in &g.stack {
            let obj = g.object(entry.object_id).unwrap();
            assert_ne!(obj.stable_id, stable);
            assert_eq!(obj.name, d.card.name);
            assert_eq!(entry.controller, A);
            assert_eq!(obj.mana_spent_to_cast.total(), 0);
            if k == "x" {
                assert_eq!(entry.x_value.unwrap_or_default(), 0);
            }
        }
        for _ in 0..expected {
            if k == "remain" && variant {
                let id = g.stack.last().unwrap().object_id;
                counter(&mut g, id);
            } else {
                resolve(&mut g, false);
            }
        }
        ironsmith::apply_state_based_actions(&mut g).unwrap();
        assert!(g.exile.contains(&ex));
        assert_eq!(
            g.exile
                .iter()
                .filter(|&&i| g.object(i).unwrap().name == d.card.name)
                .count(),
            1
        );
        assert!(!compute_legal_actions(&g,A).unwrap().into_iter().any(|a|matches!(a,LegalAction::CastSpell{spell_id,..} if g.object(spell_id).unwrap().name==d.card.name)));
    }
}
fn hive(c: &Case) {
    let third = PlayerId(2);
    for active in [A, B, third] {
        let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
        g.turn.active_player = active;
        g.turn.priority_player = Some(A);
        g.turn.turn_number = 2;
        g.turn.phase = Phase::FirstMain;
        let src = g.create_object_from_definition(&c.def, B, Zone::Battlefield);
        if c.name == "Curse of Echoes" {
            assert!(g.attach_object_to_target(src, AttachmentTarget::Player(A)));
        }
        let d = CardDefinitionBuilder::new(CardId::new(), "Echoed boon")
            .card_types(vec![CardType::Instant])
            .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::X]))
            .with_spell_effect(vec![Effect::gain_life(Value::X)])
            .build();
        let id = from_hand(&mut g, &d);
        assert_eq!(g.stack.len(), 2);
        assert_eq!(g.stack[1].object_id, src);
        if c.name == "Curse of Echoes" {
            let mut decline = g.clone();
            resolve(&mut decline, false);
            assert_eq!(decline.stack.len(), 1, "each player may decline to copy");
        }
        resolve(&mut g, c.name == "Curse of Echoes");
        assert_eq!(g.stack.len(), 3);
        let order = if active == third {
            [A, third, B]
        } else {
            [A, B, third]
        };
        for (i, p) in order.iter().copied().enumerate() {
            assert_eq!(g.stack[i].controller, p);
            assert_eq!(g.stack[i].x_value, Some(1));
            assert_eq!(
                g.turn_store.turn_history.spells_cast_by_player(p),
                u32::from(p == A)
            );
        }
        assert_eq!(g.stack[0].object_id, id);
        for p in order.into_iter().rev() {
            assert_eq!(g.stack.last().unwrap().controller, p);
            assert_eq!(g.player(p).unwrap().life, 20);
            resolve(&mut g, false);
            assert_eq!(g.player(p).unwrap().life, 21);
        }
    }
}
fn eye(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    if c.scenario == "restricted" {
        victim(&mut g);
        agreed(&mut g, src, restricted(), B);
    }
    let id = from_hand(&mut g, &spell("Normal", CardType::Instant));
    let key = g.object(id).unwrap().stable_id;
    assert_eq!(g.stack.len(), 2);
    resolve(&mut g, true);
    drain(&mut g);
    assert!(g.exile.contains(&g.find_object_by_stable_id(key).unwrap()));
    assert_eq!(g.stack.len(), 1, "casting a card copy cannot trigger Eye");
    assert_eq!(g.object(g.stack[0].object_id).unwrap().name, "Normal");
    assert_eq!(g.turn_store.turn_history.spells_cast_by_player(A), 2);
    resolve(&mut g, false);
    assert_eq!(g.player(A).unwrap().life, 21);
}
fn bombard(c: &Case) {
    let mut g = game();
    let d = spell("Trigger", CardType::Instant);
    if c.scenario == "prior" {
        from_hand(&mut g, &d);
        resolve(&mut g, false);
    }
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    if c.scenario == "prior" {
        from_hand(&mut g, &d);
        assert_eq!(g.stack.len(), 1);
        return;
    }
    let old = spell("Borrowed", CardType::Sorcery);
    let grave = g.create_object_from_definition(&old, A, Zone::Graveyard);
    let stable = g.object(grave).unwrap().stable_id;
    let id = from_hand(&mut g, &d);
    assert_eq!(g.stack.len(), 2);
    resolve(&mut g, true);
    assert_eq!(g.stack[0].object_id, id);
    assert_eq!(g.stack.len(), 2);
    let ex = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.exile.contains(&ex));
    assert_eq!(g.object(g.stack[1].object_id).unwrap().name, old.card.name);
    if c.scenario == "reset" {
        let exile = g.move_object_by_effect(src, Zone::Exile).unwrap();
        let new = g.move_object_by_effect(exile, Zone::Battlefield).unwrap();
        assert!(g.exile.contains(&ex));
        assert!(!g.get_exiled_with_source_links(new).contains(&ex));
    }
}
fn dove(c: &Case) {
    for trial in 0..3 {
        let mut g = game();
        g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let split = c.scenario == "split";
        let d = if split {
            let faces =
                subject(&json!({"route":"breaking-entering","faces":["Breaking","Entering"]}));
            for f in &faces {
                g.register_linked_face_definition(f);
            }
            faces[0].clone()
        } else {
            let mut b = CardDefinitionBuilder::new(CardId::new(), "Three")
                .card_types(vec![CardType::Instant])
                .mana_cost(ManaCost::from_generic(3))
                .with_spell_effect(vec![Effect::gain_life(1)]);
            if trial == 1 {
                b = b.with_ability(Ability::static_ability(StaticAbility::uncounterable()));
            }
            b.build()
        };
        let spell = from_hand(&mut g, &d);
        assert_eq!(g.stack.len(), 2);
        if !split && trial == 2 {
            counter(&mut g, spell);
        }
        resolve(&mut g, false);
        assert_eq!(g.stack.len(), usize::from(!split && trial == 1));
        assert_eq!(
            g.battlefield
                .iter()
                .filter(|&&id| g.current_has_subtype(id, ironsmith::Subtype::Bird))
                .count(),
            if split { 2 } else { 3 }
        );
    }
}
fn buyback(c: &Case) {
    struct Select(bool);
    impl DecisionMaker for Select {
        fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
            let mut options = c
                .options
                .iter()
                .filter(|o| o.legal)
                .map(|o| o.index)
                .collect::<Vec<_>>();
            if self.0 {
                options.reverse();
            }
            options.truncate(c.min);
            options
        }
    }
    let mut zones = vec![];
    for reverse in [true, false] {
        let mut g = game();
        g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let d = CardDefinitionBuilder::new(CardId::new(), "Returning loan")
            .card_types(vec![CardType::Instant])
            .mana_cost(ManaCost::new())
            .buyback_mana(ManaCost::from_generic(1))
            .with_spell_effect(vec![Effect::gain_life(1)])
            .build();
        let id = g.create_object_from_definition(&d, A, Zone::Stack);
        let key = g.object(id).unwrap().stable_id;
        let mut paid = ironsmith::OptionalCostsPaid::from_costs(&d.optional_costs);
        paid.pay_times(0, 1);
        g.object_mut(id).unwrap().optional_costs_paid = paid.clone();
        g.push_to_stack(StackEntry::new(id, A).with_optional_costs_paid(paid));
        resolve_stack_entry_with(&mut g, &mut Select(reverse))
            .unwrap()
            .expect_complete();
        let zone = g
            .object(g.find_object_by_stable_id(key).unwrap())
            .unwrap()
            .zone;
        zones.push(zone);
        upkeep(&mut g);
        assert_eq!(g.stack.len(), usize::from(zone == Zone::Exile));
    }
    assert!(zones.contains(&Zone::Hand) && zones.contains(&Zone::Exile));
}
pub(super) fn run(c: &Case) {
    if let Some(k) = c.scenario.strip_prefix("after:") {
        return after(c, k);
    }
    match c.name.as_str() {
        HELIX | MIRROR => link(c),
        "Isochron Scepter" => scepter(c),
        POOL => pool(c),
        "Mizzix's Mastery" | "Mnemonic Deluge" => mastery(c),
        "Hive Mind" | "Curse of Echoes" => hive(c),
        "Eye of the Storm" => eye(c),
        "Arcane Bombardment" => bombard(c),
        "Dovescape" => dove(c),
        TIME if c.scenario == "buyback" => buyback(c),
        _ => through(c),
    }
}
