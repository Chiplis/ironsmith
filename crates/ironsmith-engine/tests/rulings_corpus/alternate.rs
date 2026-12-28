//! Price selection for play permissions and cost calculation under CR 601.2f.
use super::*;
use ironsmith::{
    Ability, CastingMethod, ChooseSpec, DecisionMaker, Effect, EffectContext, LegalAction,
    ManaCost, ManaSymbol, ObjectFilter, PlayerFilter, PriorityLoopState, PriorityResponse,
    StackEntry, StaticAbility, Subtype, TotalCost, TriggerQueue, UnifiedObjectSnapshot, Value,
    costs::Cost,
    decision::{
        GameProgress, SelectFirstDecisionMaker as First,
        calculate_effective_mana_cost_for_casting_method as quote, spell_mana_cost_for_cast,
    },
    decisions::context::{BooleanContext, SelectOptionsContext},
    effects::execute_effect,
    game_loop::{
        CastStage, apply_decision_context_with_dm, apply_priority_response_with_dm,
        resolve_stack_entry,
    },
    static_abilities::{CostIncrease, CostReduction},
};
fn announce(g: &mut GameState, p: PlayerId, a: LegalAction, kicker: bool) {
    let method = match &a {
        LegalAction::CastSpell { casting_method, .. } => Some(casting_method.clone()),
        _ => None,
    };
    let mut q = TriggerQueue::new();
    let mut state = PriorityLoopState::new(g.players_in_game());
    let dm = &mut First;
    let mut progress = apply_priority_response_with_dm(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(a),
        dm,
    )
    .unwrap();
    for _ in 0..28 {
        if state.pending_method_selection.is_none()
            && state.pending_activation.is_none()
            && state.pending_cast.is_none()
        {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("interrupted alternative price")
        };
        // A generic number chooser may maximize an unbounded X prompt.
        progress = if matches!(&ctx, ironsmith::decisions::context::DecisionContext::Number(n) if n.is_x_value) {
            apply_priority_response_with_dm(g, &mut q, &mut state, &PriorityResponse::XValue(1), dm)
        } else if let Some(options) = &state.pending_method_selection {
            let index = options
                .available_methods
                .iter()
                .position(|opt| Some(&opt.method) == method.as_ref())
                .unwrap();
            apply_priority_response_with_dm(
                g,
                &mut q,
                &mut state,
                &PriorityResponse::CastingMethodChoice(index),
                dm,
            )
        } else if state
            .pending_cast
            .as_ref()
            .is_some_and(|p| p.stage == CastStage::ChoosingOptionalCosts)
        {
            let choice = if kicker { vec![(0, 1)] } else { vec![] };
            apply_priority_response_with_dm(
                g,
                &mut q,
                &mut state,
                &PriorityResponse::OptionalCosts(choice),
                dm,
            )
        } else {
            apply_decision_context_with_dm(g, &mut q, &mut state, &ctx, dm)
        }
        .unwrap();
    }
    assert!(
        state.pending_method_selection.is_none()
            && state.pending_activation.is_none()
            && state.pending_cast.is_none()
    );
    // Prowess may be above the spell when Elsha casts the instant.
    assert_eq!(g.stack.iter().filter(|e| !e.is_ability).count(), 1);
    assert!(!g.stack[0].is_ability);
    assert_eq!(g.player(p).unwrap().mana_pool.total(), 0);
}

fn actions(g: &GameState, p: PlayerId, id: ObjectId) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        .collect()
}
fn prices(c: &Case) {
    let air = c.scenario == "air";
    for kick in [false, true] {
        let mut g = game();
        let p = if air { B } else { A };
        let n = c.def.card.name.as_str();
        let mut b = CardDefinitionBuilder::new(CardId::new(), "Additional cost probe")
            .mana_cost(ManaCost::from_generic(if air { 6 } else { 2 }))
            .kicker(TotalCost::from_cost(Cost::life(2)));
        b = match n {
            "Precognition Field" | "Elsha of the Infinite" => b
                .card_types(vec![CardType::Instant])
                .with_spell_effect(vec![Effect::gain_life(1)])
                .overload(ManaCost::from_generic(1)),
            "Galea, Kindler of Hope" => b
                .card_types(vec![CardType::Artifact])
                .subtypes(vec![Subtype::Equipment])
                .dash(ManaCost::from_generic(1)),
            _ => b
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(4, 5))
                .subtypes(vec![Subtype::Rogue, Subtype::Dragon])
                .dash(if air {
                    ManaCost::new()
                } else {
                    ManaCost::from_generic(1)
                }),
        };
        let mut d = b.build();
        d.additional_cost = TotalCost::from_cost(Cost::life(3));
        let mut id = g.create_object_from_definition(
            &d,
            p,
            if air {
                Zone::Battlefield
            } else {
                Zone::Library
            },
        );
        if air {
            if matches!(
                n,
                "Appa, Loyal Sky Bison" | "Appa, Steadfast Guardian" | "Airbender's Reversal"
            ) {
                g.set_current_controller(id, A).unwrap();
            }
            for _ in 0..3 {
                g.create_object_from_definition(&d, A, Zone::Library);
            }
            let stable = g.object(id).unwrap().stable_id;
            super::detain::prepare(c, &mut g, id);
            id = g.find_object_by_stable_id(stable).unwrap();
            assert!(g.exile.contains(&id));
            g.turn.active_player = B;
            g.turn.priority_player = Some(B);
        } else {
            g.player_mut(A).unwrap().mana_pool.colorless = 2;
            assert!(actions(&g, A, id).is_empty());
            g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        }
        let cost = if air || !kick { 2 } else { 1 };
        g.player_mut(p).unwrap().mana_pool.colorless = if air { 1 } else { 0 };
        assert!(
            actions(&g, p, id).is_empty(),
            "unexpected cheaper alternative"
        );
        g.player_mut(p).unwrap().mana_pool.colorless = cost;
        g.player_mut(p).unwrap().life = 2;
        assert!(
            actions(&g, p, id).is_empty(),
            "mandatory life cost must remain payable"
        );
        g.player_mut(p).unwrap().life = 20;
        let action = actions(&g, p, id)
            .into_iter()
            .find(|a| {
                let LegalAction::CastSpell { casting_method, .. } = a else {
                    unreachable!()
                };
                let alt = matches!(
                    casting_method.origin_method(),
                    CastingMethod::Alternative(_)
                        | CastingMethod::PlayFrom {
                            use_alternative: Some(_),
                            ..
                        }
                );
                air || alt == kick
            })
            .expect("permission with selected price");
        announce(&mut g, p, action, kick);
        assert_eq!(g.player(p).unwrap().life, if kick { 15 } else { 17 });
        assert_eq!(g.stack[0].optional_costs_paid.was_kicked(), kick);
    }
}
fn modifier(g: &mut GameState, tax: bool, amount: i32) {
    let amount = Value::Fixed(amount);
    let ability = if tax {
        StaticAbility::new(CostIncrease::new(ObjectFilter::default(), amount))
    } else {
        StaticAbility::new(CostReduction::new(ObjectFilter::default(), amount))
    };
    let d = CardDefinitionBuilder::new(CardId::new(), if tax { "Tax" } else { "Discount" })
        .card_types(vec![CardType::Enchantment])
        .with_ability(Ability::static_ability(ability))
        .build();
    g.create_object_from_definition(&d, B, Zone::Battlefield);
}
fn flash(c: &Case) {
    let mut g = game();
    let d = CardDefinitionBuilder::new(CardId::new(), "Borrowed instant")
        .card_types(vec![CardType::Instant])
        .mana_cost(ManaCost::from_generic(3))
        .with_spell_effect(vec![Effect::gain_life(1)])
        .build();
    let id = g.create_object_from_definition(&d, A, Zone::Graveyard);
    g.player_mut(A).unwrap().mana_pool.colorless = 3;
    assert!(actions(&g, A, id).is_empty());
    match c.def.card.name.as_str() {
        "Iroh, Grand Lotus" | "Return the Past" | "Lier, Disciple of the Drowned" => {
            g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        }
        _ => super::detain::prepare(c, &mut g, id),
    }
    assert!(!actions(&g, A, id).is_empty());
    modifier(&mut g, true, 2);
    assert!(actions(&g, A, id).is_empty());
    modifier(&mut g, false, 4);
    g.player_mut(A).unwrap().mana_pool.colorless = 0;
    assert!(actions(&g, A, id).is_empty(), "3+2-4 must cost one");
    g.player_mut(A).unwrap().mana_pool.colorless = 1;
    let a = actions(&g, A, id)
        .pop()
        .expect("discount applies after increase");
    announce(&mut g, A, a, false);
    assert_eq!(
        UnifiedObjectSnapshot::from_object_id(&g, g.stack[0].object_id)
            .unwrap()
            .mana_value(),
        3
    );
}
fn modifier_case(c: &Case) {
    let k = c.scenario.trim_end_matches('2');
    let tax = k == "tax";
    let amount: u32 = if c.scenario.ends_with('2') { 2 } else { 1 };
    for alt in [false, true] {
        let mut g = game();
        let n = c.def.card.name.as_str();
        if matches!(n, "Naiad of Hidden Coves" | "Tithe Taker") {
            g.turn.active_player = B;
        }
        if n == "Gran-Gran" || k == "affinity" {
            let lesson = CardDefinitionBuilder::new(CardId::new(), "Enabler")
                .card_types(vec![if k == "affinity" {
                    CardType::Artifact
                } else {
                    CardType::Sorcery
                }])
                .subtypes(vec![Subtype::Lesson])
                .build();
            for _ in 0..if k == "affinity" { 2 } else { 3 } {
                g.create_object_from_definition(
                    &lesson,
                    A,
                    if k == "affinity" {
                        Zone::Battlefield
                    } else {
                        Zone::Graveyard
                    },
                );
            }
        }
        if n == "Ezzaroot Channeler" {
            // Turn history records the gain event, not direct life writes.
            let d = CardDefinitionBuilder::new(CardId::new(), "Gain life")
                .card_types(vec![CardType::Instant])
                .with_spell_effect(vec![Effect::gain_life(2)])
                .build();
            let x = g.create_object_from_definition(&d, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(x, A));
            ironsmith::game_loop::resolve_stack_entry_with(&mut g, &mut First)
                .unwrap()
                .expect_complete();
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            assert_eq!(
                g.turn_store
                    .turn_history
                    .total_life_gained_for_players(&[A]),
                2
            );
        }
        let ty = match k {
            "angel" | "demon" | "warrior" | "legend" | "creature" | "defender" => {
                CardType::Creature
            }
            "equipment" | "artifact" | "colorless" => CardType::Artifact,
            "enchantment" | "aura" => CardType::Enchantment,
            "walker" => CardType::Planeswalker,
            _ => CardType::Instant,
        };
        let pip = ManaCost::from_symbols(vec![if k == "colorless" {
            ManaSymbol::Colorless
        } else {
            ManaSymbol::Blue
        }]);
        let m = if k == "colorless" { 6 } else { 4 };
        let mut d = CardDefinitionBuilder::new(CardId::new(), "Total cost probe")
            .card_types(vec![ty])
            .mana_cost(pip.add_generic(m))
            .flashback(pip.add_generic(2));
        if ty == CardType::Creature {
            d = d.power_toughness(PowerToughness::fixed(1, 3));
        }
        d = match k {
            "angel" => d.subtypes(vec![Subtype::Angel]),
            "warrior" => d.subtypes(vec![Subtype::Warrior]),
            "demon" => d.subtypes(vec![Subtype::Demon]),
            "equipment" => d.subtypes(vec![Subtype::Equipment]),
            "aura" => d.subtypes(vec![Subtype::Aura]),
            "legend" => d.supertypes(vec![ironsmith::Supertype::Legendary]),
            _ => d,
        };
        let id = g.create_object_from_definition(&d.build(), A, Zone::Stack);
        let method = if alt {
            CastingMethod::Alternative(0)
        } else {
            CastingMethod::Normal
        };
        let mut e = StackEntry::new(id, A);
        e.casting_method = method.clone();
        g.stack.push(e);
        let start = spell_mana_cost_for_cast(
            &g,
            A,
            g.object(id).unwrap(),
            &method,
            if alt { Zone::Graveyard } else { Zone::Hand },
        )
        .unwrap();
        let check = |g: &GameState, expected: u32| {
            let cost = quote(g, A, g.object(id).unwrap(), &start, &method);
            assert_eq!(cost.generic_mana_total(), expected);
            assert_eq!(cost.reduce_generic(expected).pips(), pip.pips());
            assert_eq!(
                UnifiedObjectSnapshot::from_object_id(g, id)
                    .unwrap()
                    .mana_value(),
                m + 1
            );
        };
        let base = if alt { 2 } else { m };
        check(&g, base);
        let src =
            g.create_object_from_definition(&c.def, if tax { B } else { A }, Zone::Battlefield);
        if n == "Herald of War" {
            g.add_counters(src, CounterType::PlusOnePlusOne, 2).unwrap();
        }
        let changed = if tax { base + amount } else { base - amount };
        check(&g, changed);
        modifier(&mut g, false, changed as i32 + 1);
        check(&g, 0);
        modifier(&mut g, true, 2);
        check(&g, 1);
    }
}
struct Inset<'a>(&'a str);
impl DecisionMaker for Inset<'_> {
    fn decide_targets(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::TargetsContext,
    ) -> Vec<ironsmith::Target> {
        let mut targets = First.decide_targets(g, c);
        // A free spell fixes X at zero. No target can receive its
        // required minimum of one of the distributed counters.
        if self.0 == "Grove's Bounty" {
            return Vec::new();
        }
        if matches!(
            self.0,
            "Explosive Crystal" | "Stolen Goodies" | "Throw a Line"
        ) {
            targets.truncate(1);
        }
        targets
    }
    fn decide_distribute(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::DistributeContext,
    ) -> Vec<(ironsmith::Target, u32)> {
        if c.total == 0 {
            return vec![];
        }
        assert_eq!(c.targets.len(), 1);
        vec![(c.targets[0].target.clone(), c.total)]
    }
    fn decide_objects(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        First.decide_objects(g, c)
    }
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        true
    }
    fn decide_options(&mut self, _: &GameState, ctx: &SelectOptionsContext) -> Vec<usize> {
        ctx.options
            .iter()
            .find(|o| o.legal && o.description.contains(self.0))
            .map(|o| vec![o.index])
            .unwrap_or_else(|| {
                ctx.options
                    .iter()
                    .filter(|o| o.legal)
                    .take(ctx.min)
                    .map(|o| o.index)
                    .collect()
            })
    }
}
fn adventure(c: &Case) {
    let g = &mut game();
    for face in &c.faces {
        g.register_linked_face_definition(face);
    }
    let witness = CardDefinitionBuilder::new(CardId::new(), "Witness artifact")
        .card_types(vec![CardType::Artifact])
        .build();
    let source = g.create_object_from_definition(&witness, A, Zone::Battlefield);
    for _ in 0..4 {
        g.create_object_from_definition(&witness, A, Zone::Library);
    }
    let flyer = CardDefinitionBuilder::new(CardId::new(), "Flying witness")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 3))
        .flying()
        .build();
    let opponent = g.create_object_from_definition(&flyer, B, Zone::Battlefield);
    creature(g, "Tribute", 2, 2);
    creature(g, "Other", 3, 4);
    match c.def.card.name.as_str() {
        "Horned Loch-Whale" => {
            let mut state = ironsmith::CombatState::default();
            state.attackers.push(ironsmith::AttackerInfo {
                creature: opponent,
                target: ironsmith::AttackTarget::Player(A),
            });
            g.combat = Some(state);
            g.turn.phase = Phase::Combat;
            g.turn.active_player = B;
            g.turn.step = Some(ironsmith::Step::DeclareBlockers);
        }
        "Hypnotic Sprite" | "Spellscorn Coven" | "Sapphire Dragon" => {
            let pending = CardDefinitionBuilder::new(CardId::new(), "Pending spell")
                .card_types(vec![CardType::Instant])
                .mana_cost(ManaCost::from_generic(2))
                .with_spell_effect(vec![Effect::gain_life(1)])
                .build();
            let spell = g.create_object_from_definition(&pending, B, Zone::Stack);
            g.push_to_stack(StackEntry::new(spell, B));
        }
        "Virtue of Knowledge" | "Emerald Dragon" => {
            let other = g.create_object_from_definition(&witness, A, Zone::Battlefield);
            g.push_to_stack(StackEntry::ability(other, A, vec![Effect::gain_life(1)]));
        }
        _ => {}
    }
    let depth = g.stack.len();
    let inset = &c.faces[1].card;
    let hand = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let stable = g.object(hand).unwrap().stable_id;
    let spell = if matches!(c.scenario.as_str(), "copy" | "omen_copy" | "omen_resolve") {
        // Isolate resolution from the separate question of free-cast permission.
        use ironsmith::game_loop::{
            build_target_assignments, extract_target_requirements_from_program_with_modes,
        };
        let spell = g.move_object_by_effect(hand, Zone::Stack).unwrap();
        g.object_mut(spell)
            .unwrap()
            .apply_definition_face(&c.faces[1]);
        let mut e = StackEntry::new(spell, A).with_casting_method(CastingMethod::SplitOtherHalf);
        if inset.mana_cost.as_ref().is_some_and(|cost| cost.has_x()) {
            g.object_mut(spell).unwrap().x_value = Some(0);
            e.x_value = Some(0);
        }
        let reqs = extract_target_requirements_from_program_with_modes(
            g,
            c.faces[1].spell_effect.as_ref().unwrap(),
            A,
            Some(spell),
            None,
        );
        for req in &reqs {
            for _ in 0..req.min_targets {
                let t = req
                    .legal_targets
                    .iter()
                    .find(|t| !e.targets.contains(t))
                    .expect("missing legal target in copy fixture");
                e.targets.push(*t);
            }
        }
        if matches!(inset.name.as_str(), "Throw a Line" | "Explosive Crystal") {
            let req = &reqs[0];
            let t = req.legal_targets[0];
            e.targets = vec![t];
            e.target_distributions
                .push(ironsmith::game_state::TargetDistribution {
                    spec: req.spec.clone(),
                    range: 0..1,
                    allocations: vec![(t, if inset.name == "Throw a Line" { 2 } else { 4 })],
                });
        }
        e.target_assignments = build_target_assignments(&reqs, &e.targets, 0).unwrap();
        g.push_to_stack(e);
        spell
    } else {
        let filter = if c.scenario == "permission" {
            ObjectFilter::default().with_type(inset.card_types[0])
        } else {
            ObjectFilter::nonland()
        };
        let effect = Effect::may_cast_matching_spell_without_paying_mana_cost(
            PlayerFilter::You,
            filter,
            Zone::Hand,
        );
        let mut dm = Inset(&inset.name);
        execute_effect(g, &effect, &mut EffectContext::new(source, A, &mut dm)).unwrap();
        assert_eq!(g.stack.len(), depth + 1, "could not cast the Adventure");
        let entry = g.stack.last().unwrap();
        assert_eq!(entry.casting_method, CastingMethod::SplitOtherHalf);
        if inset.name == "Grove's Bounty" {
            assert!(entry.targets.is_empty());
            assert_eq!(entry.x_value.unwrap_or(0), 0);
        }
        assert_eq!(
            g.object(entry.object_id)
                .unwrap()
                .mana_spent_to_cast
                .total(),
            0
        );
        entry.object_id
    };
    let obj = g.object(spell).unwrap();
    assert_eq!(obj.name, inset.name);
    assert_eq!(obj.stable_id, stable);
    assert_eq!(obj.card_types, inset.card_types);
    if c.scenario == "copy" {
        g.push_to_stack(StackEntry::ability(
            source,
            A,
            vec![Effect::copy_spell(ChooseSpec::SpecificObject(spell))],
        ));
        resolve_stack_entry(g).unwrap();
        assert_eq!(g.stack.len(), depth + 2);
        let copied = g
            .object(g.stack.last().unwrap().object_id)
            .unwrap()
            .stable_id;
        assert_ne!(copied, stable);
        resolve_stack_entry(g).unwrap();
        let moved = g
            .find_object_by_stable_id(copied)
            .expect("copy moved before state-based actions");
        assert_eq!(g.object(moved).unwrap().zone, Zone::Exile);
        ironsmith::apply_state_based_actions(g).unwrap();
        assert!(g.find_object_by_stable_id(copied).is_none());
        assert_eq!(g.object(spell).unwrap().zone, Zone::Stack);
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "air" | "top" => prices(c),
        "flash" => flash(c),
        "adventure" | "copy" | "permission" => adventure(c),
        _ => modifier_case(c),
    }
}
