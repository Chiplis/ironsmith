//! Exercise the printed support, bolster, divided damage and protection rules.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo, CastingMethod, ChooseSpec, CombatState, Effect,
    LegalAction, ManaCost, ManaSymbol, PriorityLoopState, PriorityResponse, StackEntry, Target,
    TriggerQueue,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    decisions::context::DecisionContext,
    game_loop::{
        apply_decision_context_with_dm, apply_priority_response_with_dm, build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        resolve_stack_entry_with, validate_stack_entry_targets,
    },
    object::AttachmentTarget,
    resolution::ResolutionProgram as Program,
};
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn unit(g: &mut GameState, p: PlayerId, protected: bool) -> ObjectId {
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Unit")
        .card_types(vec![CardType::Creature])
        .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::White]))
        .flying()
        .power_toughness(PowerToughness::fixed(2, 12));
    if protected {
        b = b.hexproof()
    }
    g.create_object_from_definition(&b.build(), p, Zone::Battlefield)
}
fn grant_shroud(g: &mut GameState, id: ObjectId) {
    use ironsmith::{
        EffectContext, EffectExecutor, Modification, StaticAbility, Until,
        continuous::EffectTarget, effects::ApplyContinuousEffect,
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
fn programs(d: &CardDefinition) -> Vec<Program> {
    let mut v = Vec::new();
    if let Some(p) = &d.spell_effect {
        v.push(p.clone())
    }
    for ab in &d.abilities {
        match &ab.kind {
            AbilityKind::Triggered(t) => v.push(t.effects.clone()),
            AbilityKind::Activated(t) => v.push(t.effects.clone()),
            _ => {}
        }
    }
    v
}
fn bolster(c: &Case, n: u32) {
    // Isolate the actual printed keyword action. Other parts may require targets.
    fn find(e: &Effect) -> Option<Effect> {
        if e.downcast_ref::<ironsmith::effects::BolsterEffect>()
            .is_some()
        {
            return Some(e.clone());
        }
        let mut found = None;
        e.visit_child_effects(&mut |child| {
            if found.is_none() {
                found = find(child)
            }
        });
        found
    }
    let keyword = programs(&c.def)
        .iter()
        .find_map(|p| p.all_effects().into_iter().find_map(find))
        .unwrap();
    let mut g = game();
    let spell = c.def.spell_effect.is_some();
    let src = g.create_object_from_definition(
        &c.def,
        A,
        if spell {
            Zone::Stack
        } else if c.name == "Abzan Skycaptain" {
            Zone::Graveyard
        } else {
            Zone::Battlefield
        },
    );
    let original = creature(&mut g, "Original", 2, 10);
    let p = Program::from_effects(vec![keyword]);
    assert!(requirements(&g, &p, A, Some(src), None).is_empty());
    g.push_to_stack(StackEntry::ability(src, A, p));
    if c.name == "Dragonscale General" {
        g.tap(original);
    }
    if c.name == "Sunbringer's Touch" {
        g.create_object_from_definition(&c.def, A, Zone::Hand);
    }
    if g.battlefield.contains(&src) && g.current_is_creature(src) {
        let mut own = g.clone();
        resolve(&mut own);
        assert_eq!(own.counter_count(src, CounterType::PlusOnePlusOne), n);
    }
    // A newly arrived permanent with shroud and protection from white
    // is still eligible. Make its toughness uniquely lowest.
    let late = CardDefinitionBuilder::new(CardId::new(), "Protected")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(1, 1))
        .shroud()
        .protection_from(ironsmith::ColorSet::WHITE)
        .build();
    if g.current_is_creature(src) && g.battlefield.contains(&src) {
        g.add_counters(src, CounterType::PlusOnePlusOne, 2);
    }
    let id = g.create_object_from_definition(&late, A, Zone::Battlefield);
    resolve(&mut g);
    assert_eq!(g.counter_count(id, CounterType::PlusOnePlusOne), n);
    assert_eq!(g.counter_count(original, CounterType::PlusOnePlusOne), 0);
}
fn support(c: &Case) {
    let name = c.name.as_str();
    let spell = c.def.spell_effect.is_some();
    let masc = name == "Jubilant Mascot";
    let crowd = name == "The Crowd Goes Wild";
    let extra = matches!(name, "Nissa's Judgment" | "Press into Service");
    let mut g = game();
    let src = g.create_object_from_definition(
        &c.def,
        A,
        if spell {
            Zone::Stack
        } else {
            Zone::Battlefield
        },
    );
    let p = if name == "Soulblade Renewer" {
        programs(&c.def).pop().unwrap()
    } else {
        programs(&c.def).remove(0)
    };
    let mine = unit(&mut g, A, false);
    let other = unit(&mut g, B, false);
    let safe = unit(&mut g, B, true);
    let control = unit(&mut g, A, false);
    g.add_counters(control, CounterType::PlusOnePlusOne, 1);
    g.tap(mine);
    g.tap(control);
    g.create_object_from_definition(&c.def, A, Zone::Library);
    if crowd {
        g.object_mut(src).unwrap().x_value = Some(2);
    }
    let mut req = requirements(&g, &p, A, Some(src), None);
    let a = Target::Object(mine);
    let b = Target::Object(other);
    assert_eq!(req.len(), if extra { 2 } else { 1 });
    assert!(req[0].legal_targets.contains(&a) && req[0].legal_targets.contains(&b));
    assert!(!req[0].legal_targets.contains(&Target::Object(safe)));
    assert!(!req[0].legal_targets.contains(&Target::Object(src)));
    assert_eq!(req[0].min_targets, 0);
    let mut targets = vec![a, b];
    if extra {
        targets.push(b);
    }
    let mut duplicate = targets.clone();
    duplicate[0] = b;
    assert!(
        build_target_assignments(&req, &duplicate, 0).is_err(),
        "a single support action cannot repeat a target"
    );
    let mut entry = if spell {
        StackEntry::new(src, A)
    } else {
        StackEntry::ability(src, A, p)
    };
    if crowd {
        entry = entry.with_x(2);
    }
    entry.target_assignments = build_target_assignments(&req, &targets, 0).unwrap();
    entry.targets = targets;
    if c.id == 49969 {
        assert!(build_target_assignments(&req, &[a, b, a], 0).is_ok());
    }
    if c.comment.starts_with("If a spell with support") && !extra {
        // Add an independent targeting instruction to the printed support action.
        let tap = Program::from_effects(vec![Effect::tap(ChooseSpec::target(
            ChooseSpec::creature(),
        ))]);
        req.extend(requirements(&g, &tap, A, Some(src), None));
        let result = build_target_assignments(&req, &[a, b, b], 0).unwrap();
        assert_eq!(result.len(), 2);
    }
    if c.id == 66690 {
        g.object_mut(src).unwrap().x_value = Some(0);
        g.push_to_stack(StackEntry::new(src, A).with_x(0));
        resolve(&mut g);
        assert!(g.current_has_static_ability_id(
            control,
            ironsmith::static_abilities::StaticAbilityId::Trample
        ));
        assert_eq!(g.counter_count(mine, CounterType::PlusOnePlusOne), 0);
        return;
    }
    g.push_to_stack(entry);
    if masc {
        let mut poor = g.clone();
        resolve(&mut poor);
        assert_eq!(poor.counter_count(mine, CounterType::PlusOnePlusOne), 0);
        g.player_mut(A).unwrap().mana_pool.add(ManaSymbol::White, 4);
    }
    let masks: &[u8] = if matches!(c.id, 26202 | 35519 | 45524 | 49965 | 66683 | 66686 | 68880) {
        &[0, 1, 2, 3]
    } else {
        &[0]
    };
    for &mask in masks {
        let mut t = g.clone();
        if mask & 1 != 0 {
            grant_shroud(&mut t, mine)
        }
        if mask & 2 != 0 {
            grant_shroud(&mut t, other)
        }
        assert_eq!(
            validate_stack_entry_targets(&t, &t.stack[0]).unwrap().2,
            mask == 3
        );
        resolve(&mut t);
        for (id, bit) in [(mine, 1), (other, 2)] {
            assert_eq!(
                t.counter_count(id, CounterType::PlusOnePlusOne),
                u32::from(mask & bit == 0)
            );
        }
        assert_eq!(t.counter_count(safe, CounterType::PlusOnePlusOne), 0);
        match name {
            "Nissa's Judgment" => assert_eq!(
                t.damage_on(other),
                if mask & 2 != 0 {
                    0
                } else if mask & 1 == 0 {
                    6
                } else {
                    3
                }
            ),
            "Press into Service" => assert_eq!(
                t.current_controller(other),
                Some(if mask & 2 == 0 { A } else { B })
            ),
            "Shoulder to Shoulder" => assert_eq!(t.player(A).unwrap().hand.len(), 1),
            "Unity of Purpose" => assert!(!t.is_tapped(control) && !t.is_tapped(mine)),
            "The Crowd Goes Wild" => {
                use ironsmith::static_abilities::StaticAbilityId::Trample;
                assert_eq!(t.current_has_static_ability_id(control, Trample), mask != 3);
                t.add_counters(safe, CounterType::PlusOnePlusOne, 1);
                assert!(!t.current_has_static_ability_id(safe, Trample));
            }
            "Jubilant Mascot" if mask != 3 => assert_eq!(t.player(A).unwrap().mana_pool.total(), 0),
            _ => {}
        }
    }
    if c.id == 26203 {
        let third = unit(&mut g, B, false);
        g.stack[0].targets[0] = Target::Object(third);
        let mut q = TriggerQueue::new();
        let mut state = PriorityLoopState::new(g.players_in_game());
        for _ in 0..g.players_in_game() {
            apply_priority_response_with_dm(
                &mut g,
                &mut q,
                &mut state,
                &PriorityResponse::PriorityAction(LegalAction::PassPriority),
                &mut First,
            )
            .unwrap();
        }
        assert_eq!(
            q.entries.iter().filter(|e| e.source == src).count()
                + g.stack
                    .iter()
                    .filter(|e| e.object_id == src && e.is_ability)
                    .count(),
            2
        );
    }
}

struct Division {
    chosen: Vec<Target>,
    amount: u32,
    asked: bool,
}
impl Division {
    fn amounts(&self) -> Vec<(Target, u32)> {
        vec![(self.chosen[0], 1), (self.chosen[1], self.amount - 1)]
    }
}
impl ironsmith::DecisionMaker for Division {
    fn decide_targets(
        &mut self,
        _: &GameState,
        _: &ironsmith::decisions::context::TargetsContext,
    ) -> Vec<Target> {
        self.chosen.clone()
    }
    fn decide_distribute(
        &mut self,
        _: &GameState,
        ctx: &ironsmith::decisions::context::DistributeContext,
    ) -> Vec<(Target, u32)> {
        assert_eq!(ctx.total, self.amount);
        assert_eq!(ctx.min_per_target, 1);
        self.asked = true;
        self.amounts()
    }
}
fn divide(c: &Case, n: u32) {
    let mut g = game();
    let first = unit(&mut g, B, false);
    let second = unit(&mut g, B, false);
    let mut combat = CombatState::default();
    for creature in [first, second] {
        combat.attackers.push(AttackerInfo {
            creature,
            target: AttackTarget::Player(A),
        })
    }
    if matches!(
        c.name.as_str(),
        "Arrow Volley Trap" | "Deft Dismissal" | "Roil's Retribution"
    ) {
        g.combat = Some(combat);
    }
    let mut dm = Division {
        chosen: vec![Target::Object(first), Target::Object(second)],
        amount: n,
        asked: false,
    };
    let justice = c.name == "Fiery Justice";
    if justice {
        if c.id == 23599 {
            dm.chosen[1] = Target::Player(B);
            g.player_mut(B).unwrap().life = 2;
        }
        dm.chosen.push(Target::Player(B));
    }
    let card = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let mut q = TriggerQueue::new();
    if c.def.card.card_types.contains(&CardType::Creature) {
        g.move_object_by_effect(card, Zone::Battlefield).unwrap();
        ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        ironsmith::game_loop::put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
    } else {
        for pip in c.def.card.mana_cost.as_ref().unwrap().pips() {
            let (symbol, count) = match pip[0] {
                ManaSymbol::Generic(x) => (ManaSymbol::Colorless, x as u32),
                x => (x, 1),
            };
            g.player_mut(A).unwrap().mana_pool.add(symbol, count);
        }
        let mut state = PriorityLoopState::new(g.players_in_game());
        let action = LegalAction::CastSpell {
            spell_id: card,
            casting_method: CastingMethod::Normal,
            from_zone: Zone::Hand,
        };
        assert!(
            ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .contains(&action)
        );
        let mut progress = apply_priority_response_with_dm(
            &mut g,
            &mut q,
            &mut state,
            &PriorityResponse::PriorityAction(action),
            &mut dm,
        )
        .unwrap();
        for _ in 0..20 {
            if state.pending_cast.is_none() && state.pending_method_selection.is_none() {
                break;
            }
            let GameProgress::NeedsDecisionCtx(ctx) = progress else {
                panic!("cast paused")
            };
            progress = match &ctx {
                DecisionContext::Targets(_) => apply_priority_response_with_dm(
                    &mut g,
                    &mut q,
                    &mut state,
                    &PriorityResponse::Targets(dm.chosen.clone()),
                    &mut dm,
                ),
                DecisionContext::Distribute(d) => {
                    assert_eq!(d.total, n);
                    assert_eq!(d.min_per_target, 1);
                    dm.asked = true;
                    apply_priority_response_with_dm(
                        &mut g,
                        &mut q,
                        &mut state,
                        &PriorityResponse::Distribution(dm.amounts()),
                        &mut dm,
                    )
                }
                _ => apply_decision_context_with_dm(&mut g, &mut q, &mut state, &ctx, &mut First),
            }
            .unwrap();
        }
    }
    assert!(dm.asked, "damage must be divided before resolution");
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.stack[0].targets, dm.chosen);
    assert_eq!(g.stack[0].target_distributions[0].allocations, dm.amounts());
    g.create_object_from_definition(&c.def, A, Zone::Library);
    if c.id == 23599 {
        resolve(&mut g);
        assert_eq!(g.player(B).unwrap().life, 3);
        assert_eq!(g.damage_on(first), 1);
        return;
    }
    for mask in 0..4 {
        let mut trial = g.clone();
        if mask & 1 != 0 {
            grant_shroud(&mut trial, first)
        }
        if mask & 2 != 0 {
            grant_shroud(&mut trial, second)
        }
        resolve(&mut trial);
        assert_eq!(trial.damage_on(first), u32::from(mask & 1 == 0));
        assert_eq!(
            trial.damage_on(second),
            if mask & 2 == 0 { n - 1 } else { 0 }
        );
        if justice {
            assert_eq!(trial.player(B).unwrap().life, 25)
        }
        if c.name == "Electrolyze" {
            assert_eq!(trial.player(A).unwrap().hand.len(), usize::from(mask != 3))
        }
    }
}

fn targetable(g: &GameState, id: ObjectId, src: ObjectId, player: PlayerId) -> bool {
    ironsmith::targeting::can_target_object(g, id, src, player).is_legal()
}
fn opposite(c: &Case) {
    let mut g = game();
    let marked = unit(&mut g, B, false);
    let other = unit(&mut g, B, false);
    let friend = unit(&mut g, A, false);
    let sources = [A, B].map(|p| unit(&mut g, p, false));
    if c.id == 73104 {
        let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(spell, A).with_targets(vec![Target::Object(marked)]));
        resolve(&mut g);
    } else {
        let aura = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        assert!(g.attach_object_to_target(aura, AttachmentTarget::Object(marked)));
    }
    g.refresh_continuous_state().unwrap();
    assert_eq!(g.current_controller(marked), Some(B));
    for (src, p) in sources.into_iter().zip([A, B]) {
        assert_eq!(targetable(&g, marked, src, p), p == A);
        assert!(targetable(&g, friend, src, p) && targetable(&g, other, src, p));
    }
}
fn hexproof(c: &Case) {
    use ironsmith::{
        EffectContext, EffectExecutor, Modification, StaticAbility, Until,
        continuous::EffectTarget, effects::ApplyContinuousEffect,
        static_abilities::StaticAbilityId::Hexproof,
    };
    let mut g = game();
    let id = unit(&mut g, B, true);
    let src = unit(&mut g, A, false);
    assert!(!targetable(&g, id, src, A));
    let obj = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    if c.id != 27095 {
        g.push_to_stack(StackEntry::ability(obj, A, programs(&c.def).pop().unwrap()));
        resolve(&mut g);
    }
    g.refresh_continuous_state().unwrap();
    assert!(targetable(&g, id, src, A));
    assert_eq!(g.current_has_static_ability_id(id, Hexproof), c.id == 27095);
    if c.id == 27095 {
        g.move_object_by_effect(obj, Zone::Exile).unwrap();
        assert!(!targetable(&g, id, src, A));
    } else {
        ApplyContinuousEffect::new(
            EffectTarget::Specific(id),
            Modification::AddAbility(StaticAbility::hexproof()),
            Until::EndOfTurn,
        )
        .execute(&mut g, &mut EffectContext::new_default(id, B))
        .unwrap();
        g.push_to_stack(StackEntry::ability(
            id,
            B,
            vec![Effect::pump(
                1,
                1,
                ChooseSpec::SpecificObject(id),
                Until::EndOfTurn,
            )],
        ));
        resolve(&mut g);
        assert_eq!(g.calculated_power(id), Some(3));
        assert_eq!(targetable(&g, id, src, A), c.id == 2983);
    }
}
fn everything(c: &Case) {
    let mut g = game();
    let src = unit(&mut g, A, false);
    let id = g.create_object_from_definition(&c.def, B, Zone::Battlefield);
    let other = unit(&mut g, B, false);
    for target in [id, other] {
        assert_eq!(targetable(&g, target, src, A), target == other);
        assert_eq!(
            ironsmith::can_block(g.object(target).unwrap(), g.object(src).unwrap(), &g),
            target == other
        );
        g.push_to_stack(StackEntry::ability(
            src,
            A,
            vec![Effect::deal_damage(3, ChooseSpec::SpecificObject(target))],
        ));
        resolve(&mut g);
        assert_eq!(g.damage_on(target), if target == id { 0 } else { 3 });
    }
    for (route, n) in [("bonesplitter", "Bonesplitter"), ("pacifism", "Pacifism")] {
        let d = subject(&json!({"route":route,"faces":[n]})).remove(0);
        let attachment = g.create_object_from_definition(&d, A, Zone::Battlefield);
        // The low-level setter can stage an illegal attachment. State-based
        // actions must detach the Equipment or put the Aura in the graveyard.
        let mut invalid = g.clone();
        assert!(invalid.attach_object_to_target(attachment, AttachmentTarget::Object(id)));
        ironsmith::apply_state_based_actions(&mut invalid).unwrap();
        assert!(
            !invalid
                .object(attachment)
                .is_some_and(|x| x.attached_to == Some(AttachmentTarget::Object(id)))
        );
        assert!(g.attach_object_to_target(attachment, AttachmentTarget::Object(other)));
        ironsmith::apply_state_based_actions(&mut g).unwrap();
        assert_eq!(
            g.object(attachment).unwrap().attached_to,
            Some(AttachmentTarget::Object(other))
        );
    }
    g.push_to_stack(StackEntry::ability(
        src,
        A,
        vec![Effect::destroy_all(ironsmith::ObjectFilter::creature())],
    ));
    resolve(&mut g);
    assert!(!g.battlefield.contains(&id));
}
fn untargeted(c: &Case) {
    let mut g = game();
    let shielded = unit(&mut g, B, true);
    let own = creature(&mut g, "Control", 2, 12);
    let by_name = matches!(c.id, 6312 | 31333 | 34713 | 38366);
    let spell = c.def.spell_effect.is_some();
    let src = g.create_object_from_definition(
        &c.def,
        A,
        if spell {
            Zone::Stack
        } else {
            Zone::Battlefield
        },
    );
    assert!(!targetable(&g, shielded, src, A));
    let p = programs(&c.def).remove(usize::from(c.id == 55019));
    let target = if by_name {
        let other = unit(&mut g, B, false);
        if c.id == 38366 {
            let helm =
                subject(&json!({"route":"leyline-of-sanctity","faces":["Leyline of Sanctity"]}))
                    .remove(0);
            g.create_object_from_definition(&helm, B, Zone::Battlefield);
            let d = CardDefinitionBuilder::new(CardId::new(), "Unit")
                .card_types(vec![CardType::Creature])
                .build();
            for zone in [Zone::Hand, Zone::Graveyard] {
                g.create_object_from_definition(&d, B, zone);
            }
        }
        Target::Object(other)
    } else {
        Target::Player(B)
    };
    if matches!(c.id, 28571 | 55019) {
        g.tap(shielded);
    }
    if c.id == 28571 {
        grant_shroud(&mut g, shielded)
    }
    let req = requirements(&g, &p, A, Some(src), None);
    assert_eq!(req.len(), 1);
    assert!(req[0].legal_targets.contains(&target));
    let mut entry = if spell {
        StackEntry::new(src, A)
    } else {
        StackEntry::ability(src, A, p)
    };
    entry.target_assignments = build_target_assignments(&req, &[target], 0).unwrap();
    entry.targets = vec![target];
    if c.id == 7823 {
        g.object_mut(src).unwrap().x_value = Some(3);
        entry = entry.with_x(3);
    }
    g.push_to_stack(entry);
    resolve(&mut g);
    assert_eq!(g.damage_on(own), 0);
    assert_eq!(g.calculated_power(own), Some(2));
    match c.id {
        6312 => assert_eq!(g.calculated_power(shielded), Some(-1)),
        7427 | 8394 | 38366 => {
            assert!(!g.battlefield.contains(&shielded));
            if c.id == 38366 {
                assert!(
                    g.player(B).unwrap().hand.is_empty()
                        && g.player(B).unwrap().graveyard.is_empty()
                )
            }
        }
        28571 => {
            assert!(!g.is_tapped(shielded));
            assert_eq!(g.calculated_power(shielded), Some(4));
        }
        41150 => {
            assert_eq!(g.calculated_power(shielded), Some(1));
            assert_eq!(g.calculated_toughness(shielded), Some(1));
        }
        65753 => assert!(g.is_tapped(shielded)),
        _ => assert_eq!(
            g.damage_on(shielded),
            match c.id {
                1155 | 10757 | 34713 | 51475 => 1,
                10755 => 2,
                7823 | 55019 => 3,
                31333 => 4,
                _ => unreachable!(),
            }
        ),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "support" => support(c),
        "opponent" => opposite(c),
        "everything" => everything(c),
        "hexproof" => hexproof(c),
        "untargeted" => untargeted(c),
        s if s.starts_with("divide:") => divide(c, s[7..].parse().unwrap()),
        s if s.starts_with("bolster:") => bolster(c, s[8..].parse().unwrap()),
        _ => unreachable!(),
    }
}
