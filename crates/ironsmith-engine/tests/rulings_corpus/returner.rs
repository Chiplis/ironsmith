//! Named resolution programs. Distinguish targets chosen at announcement,
//! choices on resolution and delayed returns linked to a particular object.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo, ChooseSpec, CombatState, DecisionMaker, Effect,
    ManaCost, ManaSymbol, StackEntry, Subtype, Supertype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectObjectsContext, ViewCardsContext},
    effects::{ApplyContinuousEffect, RuntimeModification},
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes as reqs,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    resolution::ResolutionProgram as Program,
};
fn real(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace(' ',"-"),"faces":[n]})).remove(0)
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn sba(g: &mut GameState) {
    for _ in 0..8 {
        if !ironsmith::rules::state_based::apply_state_based_actions_with(g, &mut First).unwrap() {
            return;
        }
    }
    panic!("SBA loop")
}
fn ability(c: &Case, i: usize) -> Program {
    c.def
        .abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Triggered(t) => Some(t.effects.clone()),
            AbilityKind::Activated(t) => Some(t.effects.clone()),
            _ => None,
        })
        .nth(i)
        .expect("named program")
}
fn stack(g: &mut GameState, mut e: StackEntry, p: &Program, targets: Vec<Target>) {
    let req = reqs(g, p, A, Some(e.object_id), e.chosen_modes.as_deref());
    if targets.is_empty() {
        assert!(req.is_empty(), "resolution choice must not target")
    }
    e.target_assignments = build_target_assignments(&req, &targets, 0).unwrap();
    e.targets = targets;
    g.push_to_stack(e);
}
fn triggers(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn one(g: &mut GameState, source: ObjectId) {
    let mut q = triggers(g);
    q.entries.retain(|e| e.source == source);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn witness() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature, CardType::Artifact])
        .mana_cost(ManaCost::from_symbols(vec![
            ManaSymbol::Green,
            ManaSymbol::Red,
            ManaSymbol::Black,
        ]))
        .subtypes(vec![
            Subtype::Faerie,
            Subtype::Minotaur,
            Subtype::Goblin,
            Subtype::Knight,
        ])
        .power_toughness(PowerToughness::fixed(3, 4))
        .build()
}
struct Pick {
    chosen: Option<ObjectId>,
    seen: Vec<ObjectId>,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.chosen.is_some() && c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let legal = c
            .candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .collect::<Vec<_>>();
        self.seen.extend(&legal);
        if let Some(id) = self.chosen.filter(|id| legal.contains(id)) {
            return vec![id];
        }
        legal.into_iter().take(c.min).collect()
    }
    fn view_cards(
        &mut self,
        _: &GameState,
        viewer: PlayerId,
        ids: &[ObjectId],
        _: &ViewCardsContext,
    ) {
        if viewer == A {
            self.seen.extend(ids)
        }
    }
}
fn optional(c: &Case) {
    for take in [false, true] {
        let mut g = game();
        let land = matches!(c.id, 23925 | 37628 | 59894 | 66115);
        let card = if land { real("Forest") } else { witness() };
        let option = g.create_object_from_definition(&card, A, Zone::Hand);
        let key = g.object(option).unwrap().stable_id;
        let bad = g.create_object_from_definition(&real("Shock"), A, Zone::Hand);
        let spell = c.def.spell_effect.is_some();
        let zone = if spell {
            Zone::Stack
        } else if c.id == 58541 {
            Zone::Exile
        } else if matches!(c.id, 13223 | 37628) {
            Zone::Graveyard
        } else {
            Zone::Battlefield
        };
        let id = g.create_object_from_definition(&c.def, A, zone);
        if c.id == 5891 {
            g.set_chosen_creature_type(id, Subtype::Knight);
        }
        let p = if spell {
            c.def.spell_effect.clone().unwrap()
        } else {
            ability(c, usize::from(matches!(c.id, 41677 | 66115)))
        };
        let mut e = if spell {
            StackEntry::new(id, A)
        } else {
            StackEntry::ability(id, A, p.clone())
        };
        if c.id == 41677 {
            e = e.with_x(3)
        }
        stack(&mut g, e, &p, vec![]);
        let mut dm = Pick {
            chosen: take.then_some(option),
            seen: vec![],
        };
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        let new = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(
            g.object(new).unwrap().zone,
            if take { Zone::Battlefield } else { Zone::Hand }
        );
        assert!(g.player(A).unwrap().hand.contains(&bad));
        assert!(!dm.seen.contains(&bad));
        if take && c.id == 66115 {
            assert!(g.is_tapped(new));
        }
    }
}
fn bounce(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let count = match c.id {
        19093 => 3,
        63078 => 2,
        _ => 1,
    };
    let p = ability(c, 0);
    stack(&mut g, StackEntry::ability(src, A, p.clone()), &p, vec![]);
    if count == 1 {
        // This candidate enters after the trigger. It is owned by the opponent
        // but controlled by A, and its shroud does not prevent a nontarget choice.
        let mut branch = g.clone();
        let mut body = witness();
        body.card.mana_cost = Some(ManaCost::from_symbols(vec![
            ManaSymbol::White,
            ManaSymbol::Blue,
            ManaSymbol::Green,
            ManaSymbol::Black,
            ManaSymbol::Red,
        ]));
        let id = branch.create_object_from_definition(&body, B, Zone::Battlefield);
        branch.set_current_controller(id, A).unwrap();
        change(
            &mut branch,
            id,
            Modification::AddAbility(ironsmith::StaticAbility::shroud()),
        );
        let mut dm = Pick {
            chosen: Some(id),
            seen: vec![],
        };
        resolve_stack_entry_with(&mut branch, &mut dm)
            .unwrap()
            .expect_complete();
        assert!(branch.battlefield.contains(&src));
        assert_eq!(branch.player(B).unwrap().hand.len(), 1);
    }
    for _ in 1..count {
        creature(&mut g, "Other", 2, 2);
    }
    resolve(&mut g);
    assert!(!g.battlefield.contains(&src));
    assert_eq!(g.player(A).unwrap().hand.len(), count);
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn twin(c: &Case) {
    let mut g = game();
    let mut d = witness();
    d.card.supertypes = vec![Supertype::Legendary];
    let a = g.create_object_from_definition(&d, A, Zone::Graveyard);
    d.card.subtypes = vec![Subtype::Knight, Subtype::Elf];
    let b = g.create_object_from_definition(&d, A, Zone::Graveyard);
    d.card.subtypes = vec![Subtype::Wizard];
    let x = g.create_object_from_definition(&d, A, Zone::Graveyard);
    let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let p = c.def.spell_effect.as_ref().unwrap();
    let req = reqs(&g, p, A, Some(src), Some(&[1]));
    assert!(build_target_assignments(&req, &[Target::Object(a), Target::Object(x)], 0).is_err());
    stack(
        &mut g,
        StackEntry::new(src, A).with_chosen_modes(Some(vec![1])),
        p,
        vec![Target::Object(a), Target::Object(b)],
    );
    for mask in 0..4 {
        let mut t = g.clone();
        for (card, bit) in [(a, 1), (b, 2)] {
            if mask & bit != 0 {
                t.move_object_by_effect(card, Zone::Exile).unwrap();
            }
        }
        resolve(&mut t);
        assert!(t.player(A).unwrap().graveyard.contains(&x));
        for (card, bit) in [(a, 1), (b, 2)] {
            let new = t
                .find_object_by_stable_id(g.object(card).unwrap().stable_id)
                .unwrap();
            assert_eq!(
                t.object(new).unwrap().zone,
                if mask & bit == 0 {
                    Zone::Hand
                } else {
                    Zone::Exile
                }
            );
        }
    }
}
fn exile(c: &Case) {
    let mut g = game();
    let spell = c.id == 32405;
    let src = g.create_object_from_definition(
        &c.def,
        A,
        if spell {
            Zone::Stack
        } else {
            Zone::Battlefield
        },
    );
    if c.def.card.subtypes.contains(&Subtype::Aura) {
        let mut h = witness();
        h.card.card_types.push(CardType::Land);
        h.card.supertypes = vec![Supertype::Basic, Supertype::Snow];
        h.card.subtypes.push(Subtype::Mountain);
        let host = g.create_object_from_definition(&h, A, Zone::Battlefield);
        assert!(g.attach_object_to_target(src, AttachmentTarget::Object(host)));
    }
    let anchor = if c.id == 9345 {
        g.create_object_from_definition(&real("Glorious Anthem"), A, Zone::Battlefield)
    } else {
        src
    };
    let hand = c.scenario == "hand";
    let blink = c.scenario == "blink_token";
    let token = blink || c.scenario == "token";
    let origin = if hand { Zone::Hand } else { Zone::Battlefield };
    let victim = if token {
        g.create_token_object_from_definition(&witness(), if blink { A } else { B }, origin)
    } else {
        let d = if hand { real("Shock") } else { witness() };
        g.create_object_from_definition(&d, B, origin)
    };
    let key = g.object(victim).unwrap().stable_id;
    if c.id == 30566 {
        g.tap(victim);
    }
    if matches!(c.id, 59097 | 59098) {
        let mut combat = CombatState::default();
        combat.attackers.push(AttackerInfo {
            creature: victim,
            target: AttackTarget::Player(A),
        });
        g.combat = Some(combat);
    }
    let p = if spell {
        c.def.spell_effect.clone().unwrap()
    } else {
        let n = match c.id {
            2249 | 2250 | 2253 | 12943 | 12945 | 9345 => 1,
            13787 | 40555 => {
                c.def
                    .abilities
                    .iter()
                    .filter(|a| {
                        matches!(
                            &a.kind,
                            AbilityKind::Triggered(_) | AbilityKind::Activated(_)
                        )
                    })
                    .count()
                    - 1
            }
            _ => 0,
        };
        ability(c, n)
    };
    let e = if spell {
        StackEntry::new(src, A)
    } else {
        StackEntry::ability(src, A, p.clone())
    };
    let mut targets = vec![if hand {
        Target::Player(B)
    } else {
        Target::Object(victim)
    }];
    if anchor != src {
        targets.push(Target::Object(anchor));
    }
    if c.id == 9345 {
        // Exercise the actual announcement path for the two targets. This
        // keeps all targeting and duration evidence generated by the engine.
        struct Calix(Target, Target);
        impl DecisionMaker for Calix {
            fn decide_targets(
                &mut self,
                _: &GameState,
                ctx: &ironsmith::decisions::context::TargetsContext,
            ) -> Vec<Target> {
                assert_eq!(
                    ctx.requirements.len(),
                    2,
                    "Calix requires a victim and a duration source"
                );
                ctx.requirements
                    .iter()
                    .map(|r| {
                        let legal: Vec<_> = [self.0, self.1]
                            .into_iter()
                            .filter(|t| r.legal_targets.contains(t))
                            .collect();
                        assert_eq!(
                            legal.len(),
                            1,
                            "each of these targets belongs to a distinct requirement"
                        );
                        legal[0]
                    })
                    .collect()
            }
        }
        let loyalty = CounterType::Loyalty;
        let mut before = g.counter_count(src, loyalty);
        if before == 0 {
            g.add_counters(src, loyalty, 4).unwrap();
            before = 4;
        }
        let ability_index = c
            .def
            .abilities
            .iter()
            .enumerate()
            .filter(|(_, a)| matches!(&a.kind, AbilityKind::Activated(_)))
            .nth(1)
            .unwrap()
            .0;
        super::myriad::act(
            &mut g,
            A,
            ironsmith::LegalAction::ActivateAbility {
                source: src,
                ability_index,
            },
            &mut Calix(targets[0], targets[1]),
        )
        .unwrap();
        assert_eq!(g.counter_count(src, loyalty), before - 3);
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].targets.len(), 2);
        assert!(targets.iter().all(|t| g.stack[0].targets.contains(t)));
        let mut illegal = g.clone();
        change(
            &mut illegal,
            anchor,
            Modification::AddAbility(ironsmith::StaticAbility::shroud()),
        );
        resolve(&mut illegal);
        assert!(illegal.battlefield.contains(&victim));
    } else if c.id == 16126 {
        // Bind the explicit choice once despite repeated references.
        let choices = c
            .def
            .abilities
            .iter()
            .filter_map(|a| match &a.kind {
                AbilityKind::Triggered(t) => Some(&t.choices),
                AbilityKind::Activated(t) => Some(&t.choices),
                _ => None,
            })
            .next()
            .unwrap();
        assert_eq!(choices.len(), targets.len());
        let mut entry = e.with_targets(targets);
        entry.target_assignments = choices
            .iter()
            .enumerate()
            .map(|(i, spec)| {
                assert!(
                    ironsmith::compute_legal_targets(&g, spec, A, Some(src))
                        .contains(&entry.targets[i])
                );
                ironsmith::game_state::TargetAssignment {
                    spec: spec.clone(),
                    range: i..i + 1,
                }
            })
            .collect();
        g.push_to_stack(entry);
    } else {
        stack(&mut g, e, &p, targets);
    }
    if !blink && !token {
        let mut early = g.clone();
        if c.id == 64438 {
            change(
                &mut early,
                victim,
                Modification::AddAbility(ironsmith::StaticAbility::shroud()),
            );
        } else {
            early.move_object_by_effect(anchor, Zone::Exile).unwrap();
        }
        let mut dm = Pick {
            chosen: Some(victim),
            seen: vec![],
        };
        resolve_stack_entry_with(&mut early, &mut dm)
            .unwrap()
            .expect_complete();
        assert_eq!(early.object(victim).unwrap().zone, origin);
        if hand {
            assert!(
                dm.seen.contains(&victim)
                    || early.public_card_reveals().any(|r| r.stable_id == key)
            );
        }
        if c.id == 64438 {
            assert!(early.battlefield.contains(&src));
        }
        if c.id == 59097 {
            assert!(
                early
                    .combat
                    .as_ref()
                    .unwrap()
                    .attackers
                    .iter()
                    .any(|a| a.creature == victim)
            );
        }
    }
    let mut dm = Pick {
        chosen: Some(victim),
        seen: vec![],
    };
    resolve_stack_entry_with(&mut g, &mut dm)
        .unwrap()
        .expect_complete();
    if token {
        assert!(!g.battlefield.contains(&victim));
        sba(&mut g);
        if !blink {
            g.move_object_by_effect(anchor, Zone::Exile).unwrap();
        }
        assert!(g.find_object_by_stable_id(key).is_none());
    } else {
        let ex = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(g.object(ex).unwrap().zone, Zone::Exile);
        g.move_object_by_effect(anchor, Zone::Exile).unwrap();
        // Process the duration's endpoint with a player decision channel,
        // before putting triggers on the stack or applying any SBAs.
        ironsmith::game_loop::drain_pending_trigger_events_with_dm(
            &mut g,
            &mut TriggerQueue::new(),
            &mut dm,
        )
        .unwrap();
        let returned = g.find_object_by_stable_id(key).unwrap();
        assert_ne!(returned, victim);
        assert_eq!(g.object(returned).unwrap().zone, origin);
        if hand {
            assert!(g.player(B).unwrap().hand.contains(&returned));
        }
    }
}
fn apply(g: &mut GameState, src: ObjectId, e: Effect) {
    g.push_to_stack(StackEntry::ability(src, A, vec![e]));
    resolve(g);
}
fn copy_as(g: &mut GameState, subject: ObjectId, donor: ObjectId) {
    apply(
        g,
        subject,
        Effect::new(ApplyContinuousEffect::new_runtime(
            EffectTarget::Specific(subject),
            RuntimeModification::CopyOf {
                source: ChooseSpec::SpecificObject(donor),
                preserve_source_abilities: false,
                name_override: None,
                name_override_surface: None,
                add_supertypes: vec![],
                copy_exception_surface: None,
            },
            Until::EndOfTurn,
        )),
    );
    assert_eq!(g.current_name(subject), g.current_name(donor));
}
fn enduring(c: &Case) {
    let mut g = game();
    let token = c.scenario == "enduring-token";
    let body = if token {
        g.create_token_object_from_definition(&c.def, A, Zone::Battlefield)
    } else {
        let donor = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        if c.scenario == "enduring-copy" {
            let other = creature(&mut g, "Copy", 2, 2);
            copy_as(&mut g, other, donor);
            other
        } else {
            donor
        }
    };
    assert!(
        g.current_card_types(body)
            .unwrap()
            .contains(&CardType::Creature)
    );
    let key = g.object(body).unwrap().stable_id;
    g.move_object_by_effect(body, Zone::Graveyard).unwrap();
    sba(&mut g);
    one(&mut g, body);
    resolve(&mut g);
    if token {
        assert!(g.find_object_by_stable_id(key).is_none());
    } else {
        let id = g.find_object_by_stable_id(key).unwrap();
        assert!(g.battlefield.contains(&id));
        assert_eq!(
            g.current_card_types(id).unwrap(),
            vec![CardType::Enchantment]
        );
        assert!(g.current_subtypes(id).unwrap().is_empty());
    }
}
fn incarnation(c: &Case) {
    let zones = if c.scenario == "zones" {
        vec![
            Zone::Hand,
            Zone::Library,
            Zone::Battlefield,
            Zone::Exile,
            Zone::Stack,
        ]
    } else {
        vec![Zone::Battlefield]
    };
    for zone in zones {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, zone);
        let key = g.object(id).unwrap().stable_id;
        if c.scenario == "lost" {
            change(&mut g, id, Modification::RemoveAllAbilities);
            let mut suppressed = g.clone();
            suppressed.create_object_from_definition(&real("Yixlid Jailer"), B, Zone::Battlefield);
            let gy = suppressed
                .move_object_by_effect(id, Zone::Graveyard)
                .unwrap();
            assert!(
                triggers(&mut suppressed)
                    .entries
                    .iter()
                    .all(|e| e.source != gy && e.source != id)
            );
        }
        if c.scenario == "removed" {
            let mut replaced = g.clone();
            let rip = replaced.create_object_from_definition(
                &real("Rest in Peace"),
                A,
                Zone::Battlefield,
            );
            apply(
                &mut replaced,
                rip,
                Effect::destroy(ChooseSpec::SpecificObject(id)),
            );
            let ex = replaced.find_object_by_stable_id(key).unwrap();
            assert_eq!(replaced.object(ex).unwrap().zone, Zone::Exile);
            assert!(
                triggers(&mut replaced)
                    .entries
                    .iter()
                    .all(|e| e.source != id && e.source != ex)
            );
        }
        let grave = g.move_object_by_effect(id, Zone::Graveyard).unwrap();
        one(&mut g, grave);
        if c.scenario == "removed" {
            let ex = g.move_object_by_effect(grave, Zone::Exile).unwrap();
            for _ in 0..4 {
                g.create_object_from_definition(&witness(), A, Zone::Library);
            }
            let order = g.player(A).unwrap().library.to_vec();
            let reversed = order.iter().copied().rev().collect::<Vec<_>>();
            g.queue_transcript_library_shuffle_order(A, order, reversed.clone());
            resolve(&mut g);
            assert_eq!(g.object(ex).unwrap().zone, Zone::Exile);
            assert_eq!(g.player(A).unwrap().library, reversed);
        } else {
            resolve(&mut g);
            assert!(
                g.player(A)
                    .unwrap()
                    .library
                    .contains(&g.find_object_by_stable_id(key).unwrap())
            );
        }
    }
}
fn trial(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let key = g.object(src).unwrap().stable_id;
    creature(&mut g, "Enchanted", 3, 3);
    let cart = g.create_object_from_definition(&real("Cartouche of Knowledge"), A, Zone::Hand);
    g.move_object_by_effect(cart, Zone::Battlefield).unwrap();
    one(&mut g, src);
    let mut gone = g.clone();
    let gy = gone.move_object_by_effect(src, Zone::Graveyard).unwrap();
    resolve(&mut gone);
    assert!(gone.player(A).unwrap().graveyard.contains(&gy));
    resolve(&mut g);
    assert!(
        g.player(A)
            .unwrap()
            .hand
            .contains(&g.find_object_by_stable_id(key).unwrap())
    );
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "trial" => trial(c),
        "grave" | "lost" | "removed" | "zones" => incarnation(c),
        "enduring" | "enduring-copy" | "enduring-token" => enduring(c),
        "self" | "bounce" => bounce(c),
        "optional" => optional(c),
        "twin" => twin(c),
        "exile" | "token" | "hand" | "blink_token" => exile(c),
        _ => unreachable!(),
    }
}
