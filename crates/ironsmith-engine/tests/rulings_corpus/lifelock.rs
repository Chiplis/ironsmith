//! Resolve printed protection effects and probe independent life, damage,
//! targeting, attachment and duration rules while they are active.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo, CastingMethod, ChooseSpec, Color, CombatState, Effect,
    EffectContext, EffectExecutor, LegalAction, ObjectFilter, OptionalCostsPaid, PlayerFilter,
    StackEntry, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    effects::DealDamageEffect,
    game_loop::{
        drain_pending_trigger_events_with_dm, execute_combat_damage_step, resolve_stack_entry_with,
    },
    object::AttachmentTarget,
    rules::state_based::apply_state_based_actions_with,
    triggers::Trigger,
    turn::{execute_cleanup_step, execute_untap_step},
};
fn fixture(name: &str, route: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
thread_local! {
 static WORDS:CardDefinition=fixture("Words of Worship","words-of-worship");
 static LICH:CardDefinition=fixture("Nefarious Lich","nefarious-lich");
 static INVIGORATE:CardDefinition=fixture("Invigorate","invigorate");
 static CURSE:CardDefinition=fixture("Curse of Opulence","curse-of-opulence");
 static GEAR:CardDefinition=fixture("Flayer Husk","flayer-husk");
 static AURA:CardDefinition=fixture("Holy Strength","holy-strength");
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn push(g: &mut GameState, e: StackEntry) {
    g.push_to_stack(e);
    resolve(g)
}
fn act(g: &mut GameState, src: ObjectId, p: PlayerId, effects: Vec<Effect>) {
    push(g, StackEntry::ability(src, p, effects))
}
fn ability(g: &GameState, id: ObjectId, trigger: bool, n: usize) -> StackEntry {
    let o = g.object(id).unwrap();
    let (i, effects) = o
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Triggered(t) if trigger => Some((i, t.effects.clone())),
            AbilityKind::Activated(t) if !trigger => Some((i, t.effects.clone())),
            _ => None,
        })
        .nth(n)
        .expect("printed instruction");
    StackEntry::ability(id, A, effects)
        .with_ability_index(i)
        .with_source_info(o.stable_id, o.name.to_string())
}
fn body() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Test creature")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(3, 5))
        .with_tap_ability(vec![Effect::gain_life(1)])
        .build()
}
fn source(g: &mut GameState, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(&body(), p, Zone::Battlefield)
}
fn sba(g: &mut GameState) {
    apply_state_based_actions_with(g, &mut First).unwrap();
}
fn shield(g: &mut GameState, c: &Case) {
    // A receives the effect in every case. Reproach is cast by opponent B.
    match c.name.as_str() {
        "Platinum Emperion" | "Protection of the Hekma" => {
            g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        }
        "The One Ring" | "The Stasis Coffin" => {
            let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            let ring = c.name == "The One Ring";
            // Begin at resolution of the Ring's cast-entry trigger or the paid Coffin ability.
            let e = ability(g, id, ring, 0);
            if !ring {
                g.move_object_by_effect(id, Zone::Exile).unwrap();
            }
            push(g, e);
        }
        _ => {
            let actor = if c.name == "Teferi's Reproach" { B } else { A };
            let id = g.create_object_from_definition(&c.def, actor, Zone::Stack);
            let mut e = StackEntry::new(id, actor);
            if actor == B {
                e = e.with_targets(vec![Target::Player(A)]);
            }
            if c.name == "Perch Protection" {
                let index = c
                    .def
                    .optional_costs
                    .iter()
                    .position(|v| v.kind == ironsmith_core::OptionalCostKind::Gift)
                    .unwrap();
                let mut paid = OptionalCostsPaid::from_costs(&c.def.optional_costs);
                paid.pay_times(index, 1);
                g.object_mut(id).unwrap().optional_costs_paid = paid.clone();
                g.set_chosen_player(id, B);
                e = e.with_optional_costs_paid(paid).with_chosen_player(Some(B));
            }
            push(g, e);
        }
    }
    g.refresh_continuous_state().unwrap();
}
fn hit(g: &mut GameState, id: ObjectId, to: ChooseSpec, bypass: bool) {
    let p = g.current_controller(id).unwrap();
    DealDamageEffect::new(3, to)
        .with_unpreventable(bypass)
        .execute(g, &mut EffectContext::new_default(id, p))
        .unwrap();
}
fn combat(g: &mut GameState, attackers: &[ObjectId]) {
    g.turn.active_player = B;
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    let mut combat = CombatState::default();
    for &x in attackers {
        g.remove_summoning_sickness(x);
        assert!(ironsmith::can_attack(g.object(x).unwrap(), g));
        combat.attackers.push(AttackerInfo {
            creature: x,
            target: AttackTarget::Player(A),
        });
    }
    execute_combat_damage_step(g, &combat, false);
}
fn damage(c: &Case, key: &str) {
    for active in [false, true] {
        let mut g = game();
        g.turn.active_player = B;
        if active {
            shield(&mut g, c);
        }
        let d = CardDefinitionBuilder::new(CardId::new(), "Source")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(3, 4))
            .lifelink()
            .build();
        let attacker = g.create_object_from_definition(&d, B, Zone::Battlefield);
        match key {
            "commander" => {
                g.set_commander_damage_loss_enabled(true);
                g.set_as_commander(attacker, B);
                combat(&mut g, &[attacker]);
                assert_eq!(g.player(A).unwrap().commander_damage_from(attacker), 3);
            }
            "hekma" => {
                let other = source(&mut g, B);
                let own = source(&mut g, A);
                hit(&mut g, other, ChooseSpec::SpecificObject(own), false);
                assert_eq!(g.damage_on(own), 3);
                combat(&mut g, &[attacker, other]);
                assert_eq!(life(&g, A), if active { 16 } else { 14 });
                continue;
            }
            "attack" => {
                g.create_object_from_definition(&body(), A, Zone::Hand);
                act(
                    &mut g,
                    attacker,
                    B,
                    vec![Effect::discard_player(1, PlayerFilter::Specific(A), false)],
                );
                assert!(g.player(A).unwrap().hand.is_empty());
                combat(&mut g, &[attacker]);
                assert_eq!(life(&g, B), if active { 20 } else { 23 });
            }
            "trigger" | "lifelink" | "bypass" => {
                let observer = CardDefinitionBuilder::new(CardId::new(), "Damage witness")
                    .card_types(vec![CardType::Enchantment])
                    .with_trigger(
                        Trigger::deals_damage_to_player(
                            ObjectFilter::creature(),
                            PlayerFilter::Specific(A),
                        ),
                        vec![Effect::gain_life(1)],
                    )
                    .build();
                let observer = g.create_object_from_definition(&observer, B, Zone::Battlefield);
                hit(
                    &mut g,
                    attacker,
                    ChooseSpec::SpecificPlayer(A),
                    key == "bypass",
                );
                let mut q = TriggerQueue::new();
                drain_pending_trigger_events_with_dm(&mut g, &mut q, &mut First).unwrap();
                assert_eq!(q.entries.iter().filter(|t| t.source == observer).count(), 1);
                assert_eq!(life(&g, B), 23);
                if key == "lifelink" {
                    let own = g.create_object_from_definition(&d, A, Zone::Battlefield);
                    assert_eq!(life(&g, A), if active { 20 } else { 17 });
                    hit(&mut g, own, ChooseSpec::SpecificPlayer(B), false);
                    assert_eq!([life(&g, A), life(&g, B)], [20, 20]);
                    continue;
                }
                if key == "bypass"
                    && !matches!(c.name.as_str(), "The One Ring" | "The Stasis Coffin")
                {
                    let infect = CardDefinitionBuilder::new(CardId::new(), "Infect")
                        .card_types(vec![CardType::Creature])
                        .power_toughness(PowerToughness::fixed(3, 3))
                        .infect()
                        .build();
                    let id = g.create_object_from_definition(&infect, B, Zone::Battlefield);
                    hit(&mut g, id, ChooseSpec::SpecificPlayer(A), true);
                    assert_eq!(g.player(A).unwrap().poison_counters, 3);
                }
            }
            _ => unreachable!(),
        }
        let loses = !active
            || (key == "bypass" && matches!(c.name.as_str(), "The One Ring" | "The Stasis Coffin"));
        assert_eq!(life(&g, A), if loses { 17 } else { 20 });
    }
}
fn life_changes(c: &Case, key: &str) {
    for active in [false, true] {
        let mut g = game();
        g.turn.active_player = B;
        if active {
            shield(&mut g, c);
        }
        let src = source(&mut g, A);
        for _ in 0..5 {
            g.create_object_from_definition(&body(), A, Zone::Library);
        }
        match key {
            "replace_draw" => {
                let words =
                    WORDS.with(|d| g.create_object_from_definition(d, A, Zone::Battlefield));
                let e = ability(&g, words, false, 0);
                push(&mut g, e);
                act(&mut g, src, A, vec![Effect::draw(1)]);
                assert!(g.player(A).unwrap().hand.is_empty());
                assert_eq!(life(&g, A), if active { 20 } else { 25 });
                act(&mut g, src, A, vec![Effect::draw(1)]);
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
            }
            "replace_gain" => {
                LICH.with(|d| g.create_object_from_definition(d, A, Zone::Battlefield));
                act(&mut g, src, A, vec![Effect::gain_life(3)]);
                assert_eq!(life(&g, A), 20);
                assert_eq!(g.player(A).unwrap().hand.len(), if active { 0 } else { 3 });
            }
            "cost" => {
                assert!(g.pay_life(A, 0).unwrap());
                assert_eq!(g.can_pay_life(A, 1), !active);
                let forest = CardDefinitionBuilder::new(CardId::new(), "Forest")
                    .card_types(vec![CardType::Land])
                    .subtypes(vec![Subtype::Forest])
                    .build();
                g.create_object_from_definition(&forest, B, Zone::Battlefield);
                let spell = INVIGORATE.with(|d| g.create_object_from_definition(d, B, Zone::Hand));
                g.turn.priority_player = Some(B);
                let offered=ironsmith::compute_legal_actions(&g,B).unwrap().iter().any(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method:CastingMethod::Alternative(_),..} if *spell_id==spell));
                assert_eq!(offered, !active, "Invigorate's gain-life cost");
            }
            "ordinary" => {
                act(
                    &mut g,
                    src,
                    A,
                    vec![Effect::gain_life(3), Effect::lose_life(5), Effect::draw(1)],
                );
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
                assert_eq!(life(&g, A), if active { 20 } else { 18 });
            }
            "exchange" | "set" => {
                g.write_life_total(B, 9);
                act(
                    &mut g,
                    src,
                    A,
                    vec![Effect::set_life_total(13), Effect::draw(1)],
                );
                assert_eq!(life(&g, A), if active { 20 } else { 13 });
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
                act(
                    &mut g,
                    src,
                    A,
                    vec![Effect::exchange_life_totals(
                        PlayerFilter::Specific(A),
                        PlayerFilter::Specific(B),
                    )],
                );
                assert_eq!(
                    [life(&g, A), life(&g, B)],
                    if active { [20, 9] } else { [9, 13] }
                );
            }
            _ => unreachable!(),
        }
    }
}
fn payment(c: &Case) {
    use ironsmith::costs::PaymentReason::CastSpell;
    let mut g = game();
    let p = if c.name == "Abyssal Persecutor" { B } else { A };
    g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    g.refresh_continuous_state().unwrap();
    if c.name == "Karn's Sylex" {
        assert!(g.can_pay_life_with_reason(A, 0, CastSpell));
        assert!(!g.can_pay_life_with_reason(A, 1, CastSpell));
    } else {
        if p == B {
            assert!(!g.can_lose_game(p));
            assert!(g.can_pay_life(p, 20));
            assert!(!g.can_pay_life(p, 21));
        }
        g.write_life_total(p, 0);
        assert!(!g.can_pay_life(p, 1));
    }
    assert!(g.pay_life(p, 0).unwrap());
}
fn protected(c: &Case) {
    for active in [false, true] {
        let mut g = game();
        let dealer = source(&mut g, B);
        let curse = CURSE.with(|d| g.create_object_from_definition(d, B, Zone::Battlefield));
        assert!(g.attach_object_to_target(curse, AttachmentTarget::Player(A)));
        assert!(g.can_target_player_from_source(A, dealer));
        if active {
            shield(&mut g, c);
        }
        sba(&mut g);
        assert_eq!(g.battlefield.contains(&curse), !active);
        assert_eq!(g.can_target_player_from_source(A, dealer), !active);
        hit(&mut g, dealer, ChooseSpec::SpecificPlayer(A), false);
        assert_eq!(life(&g, A), if active { 20 } else { 17 });
    }
}
fn target(c: &Case, player: bool) {
    for extra in [false, true] {
        for active in [false, true] {
            let mut g = game();
            let dealer = source(&mut g, B);
            let recipient = source(&mut g, A);
            let other = source(&mut g, B);
            let mut effects = vec![Effect::deal_damage(
                2,
                if player {
                    ChooseSpec::target_player()
                } else {
                    ChooseSpec::target_creature()
                },
            )];
            let mut targets = vec![if player {
                Target::Player(A)
            } else {
                Target::Object(recipient)
            }];
            if extra {
                effects.push(Effect::deal_damage(
                    1,
                    if player {
                        ChooseSpec::target_creature()
                    } else {
                        ChooseSpec::target_player()
                    },
                ));
                targets.push(if player {
                    Target::Object(other)
                } else {
                    Target::Player(B)
                });
            }
            effects.push(Effect::gain_life(4));
            g.push_to_stack(StackEntry::ability(dealer, B, effects).with_targets(targets));
            if active {
                shield(&mut g, c);
            }
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g);
            let resolves = !active || extra;
            assert_eq!(
                life(&g, B),
                20 + if resolves { 4 } else { 0 } - if !player && extra { 1 } else { 0 }
            );
            if player {
                assert_eq!(life(&g, A), if active { 20 } else { 18 });
                assert_eq!(g.damage_on(other), u32::from(extra));
            } else {
                assert_eq!(g.is_phased_out(recipient), active);
                assert_eq!(g.damage_on(recipient), if active { 0 } else { 2 });
            }
        }
    }
}
fn untap(g: &mut GameState, p: PlayerId) {
    for _ in 0..4 {
        g.next_turn();
        if g.turn.active_player == p {
            break;
        }
    }
    assert_eq!(g.turn.active_player, p);
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Untap);
    execute_untap_step(g);
}
fn attachments(c: &Case) {
    for remove in [false, true] {
        let mut g = game();
        let host = source(&mut g, B);
        let aura = AURA.with(|d| g.create_object_from_definition(d, A, Zone::Battlefield));
        let gear = GEAR.with(|d| g.create_object_from_definition(d, A, Zone::Battlefield));
        let curse = CURSE.with(|d| g.create_object_from_definition(d, A, Zone::Battlefield));
        for id in [aura, gear] {
            assert!(g.attach_object_to_target(id, AttachmentTarget::Object(host)));
        }
        assert!(g.attach_object_to_target(curse, AttachmentTarget::Player(B)));
        shield(&mut g, c);
        assert!(!g.is_phased_out(host));
        for id in [aura, gear, curse] {
            assert!(g.is_phased_out(id));
        }
        if remove {
            g.move_object_by_effect(host, Zone::Exile).unwrap();
        }
        untap(&mut g, A);
        for id in [aura, gear, curse] {
            assert!(!g.is_phased_out(id));
        }
        sba(&mut g);
        assert_eq!(g.battlefield.contains(&aura), !remove);
        assert_eq!(
            g.object(gear).unwrap().attached_to,
            (!remove).then_some(AttachmentTarget::Object(host))
        );
        assert_eq!(
            g.object(curse).unwrap().attached_to,
            Some(AttachmentTarget::Player(B))
        );
        if !remove {
            assert_eq!(
                g.object(aura).unwrap().attached_to,
                Some(AttachmentTarget::Object(host))
            );
        }
    }
}
fn returned(c: &Case) {
    let mut g = game();
    let id = source(&mut g, A);
    g.set_chosen_color(id, Color::Black);
    g.set_chosen_creature_type(id, Subtype::Elf);
    shield(&mut g, c);
    assert!(g.is_phased_out(id));
    untap(&mut g, A);
    assert!(!g.is_phased_out(id));
    assert_eq!(g.chosen_color(id), Some(Color::Black));
    assert_eq!(g.chosen_creature_type(id), Some(Subtype::Elf));
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.priority_player = Some(A);
    assert!(ironsmith::can_attack(g.object(id).unwrap(), &g));
    assert!(
        ironsmith::compute_legal_actions(&g, A)
            .unwrap()
            .iter()
            .any(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id))
    );
}
fn phase(g: &mut GameState, c: &Case, route: &str, id: ObjectId) {
    if route == "all" {
        shield(g, c);
        return;
    }
    if c.name == "U.S.S. Defiant, Mirror Migrant" {
        struct Pick(ObjectId);
        impl ironsmith::DecisionMaker for Pick {
            fn decide_targets(
                &mut self,
                _: &GameState,
                _: &ironsmith::decisions::context::TargetsContext,
            ) -> Vec<Target> {
                vec![Target::Object(self.0)]
            }
        }
        let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
        push(g, StackEntry::new(spell, A));
        let mut q = TriggerQueue::new();
        drain_pending_trigger_events_with_dm(g, &mut q, &mut First).unwrap();
        assert_eq!(q.entries.len(), 1);
        ironsmith::game_loop::put_triggers_on_stack_with_dm(g, &mut q, &mut Pick(id)).unwrap();
        resolve(g);
        return;
    }
    let spell = matches!(route, "spell" | "enemy");
    let src = g.create_object_from_definition(
        &c.def,
        A,
        if spell {
            Zone::Stack
        } else {
            Zone::Battlefield
        },
    );
    if route == "robe" {
        assert!(g.attach_object_to_target(src, AttachmentTarget::Object(id)));
    }
    let e = if spell {
        StackEntry::new(src, A)
    } else {
        ability(
            g,
            src,
            matches!(route, "trigger" | "mass"),
            match route {
                "master" => 1,
                "voyager" => 2,
                _ => 0,
            },
        )
    };
    let targets = match route {
        "robe" | "mass" => vec![],
        "voyager" => vec![Target::Player(B)],
        _ => vec![Target::Object(id)],
    };
    push(g, e.with_targets(targets).with_x(1));
}
fn duration(c: &Case, key: &str, route: &str) {
    let mut g = game();
    let (p, op) = if matches!(route, "enemy" | "master" | "voyager") {
        (B, A)
    } else {
        (A, B)
    };
    let id = source(&mut g, if key == "borrow" { op } else { p });
    let other = source(&mut g, op);
    if key == "expire" {
        // A temporary effect from the creature, independent of its printed abilities.
        g.effect_store.continuous_effects.add_effect(
            ContinuousEffect::new(
                id,
                p,
                EffectTarget::Specific(other),
                Modification::ModifyPowerToughness {
                    power: 2,
                    toughness: 2,
                },
            )
            .until(Until::YouStopControllingThis),
        );
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.calculated_power(other), Some(5));
    } else if key == "borrow" {
        let src = source(&mut g, p);
        act(
            &mut g,
            src,
            p,
            vec![Effect::gain_control_with_duration(
                ChooseSpec::SpecificObject(id),
                Until::EndOfTurn,
            )],
        );
        assert_eq!(g.current_controller(id), Some(p));
    } else {
        // A default chooser defers duration returns to the next priority
        // boundary. Use an answering chooser in both halves of this control.
        struct Respond;
        impl ironsmith::DecisionMaker for Respond {
            fn answers_player_choices(&self) -> bool {
                true
            }
        }
        let held = source(&mut g, op);
        let stable = g.object(held).unwrap().stable_id;
        act(
            &mut g,
            id,
            p,
            vec![Effect::exile_until_source_leaves(
                ChooseSpec::SpecificObject(held),
            )],
        );
        let held = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(g.object(held).unwrap().zone, Zone::Exile);
        let mut trial = g.clone();
        act(
            &mut trial,
            other,
            op,
            vec![Effect::new(ironsmith::effects::MoveToZoneEffect::new(
                ChooseSpec::SpecificObject(id),
                Zone::Exile,
                false,
            ))],
        );
        drain_pending_trigger_events_with_dm(&mut trial, &mut TriggerQueue::new(), &mut Respond)
            .unwrap();
        assert!(
            trial
                .battlefield
                .contains(&trial.find_object_by_stable_id(stable).unwrap())
        );
        phase(&mut g, c, route, id);
        assert!(g.is_phased_out(id));
        drain_pending_trigger_events_with_dm(&mut g, &mut TriggerQueue::new(), &mut Respond)
            .unwrap();
        assert_eq!(g.object(held).unwrap().zone, Zone::Exile);
        return;
    }
    phase(&mut g, c, route, id);
    assert!(g.is_phased_out(id));
    if key == "borrow" {
        if route == "voyager" {
            g.refresh_continuous_state().unwrap();
            assert!(
                !g.can_phase_in(id),
                "Teferi should prohibit phasing in immediately after his ability resolves"
            );
        }
        g.turn.phase = Phase::Ending;
        g.turn.step = Some(Step::Cleanup);
        execute_cleanup_step(&mut g);
        untap(&mut g, p);
        if route == "voyager" {
            assert!(
                g.is_phased_out(id),
                "Teferi must still prevent phasing in on the first opposing untap"
            );
            untap(&mut g, A);
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(Step::Cleanup);
            execute_cleanup_step(&mut g);
            untap(&mut g, p);
        }
        assert!(!g.is_phased_out(id));
        assert_eq!(g.current_controller(id), Some(op));
    } else {
        if !g.is_phased_out(other) {
            assert_eq!(g.calculated_power(other), Some(3));
        }
        if route == "voyager" {
            for _ in 0..3 {
                g.turn.phase = Phase::Ending;
                g.turn.step = Some(Step::Cleanup);
                execute_cleanup_step(&mut g);
                g.next_turn();
            }
        }
        if matches!(
            c.name.as_str(),
            "Out of Time" | "Oubliette" | "The Moment" | "The Phasing of Zhalfir" | "The Pandorica"
        ) {
            let src = *g
                .battlefield
                .iter()
                .find(|&&i| g.object(i).unwrap().name == c.name.as_str())
                .unwrap();
            g.move_object_by_effect(src, Zone::Graveyard).unwrap();
        }
        for _ in 0..3 {
            if !g.is_phased_out(id) {
                break;
            }
            untap(&mut g, p);
        }
        assert!(!g.is_phased_out(id));
        assert_eq!(
            g.calculated_power(other),
            Some(3),
            "expired control duration must not resume"
        );
    }
}
fn unusual(c: &Case, key: &str) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    if key == "empty" {
        let e = ability(&g, src, true, 0);
        push(&mut g, e);
        assert_eq!(g.counter_count(src, CounterType::Time), 0);
        sba(&mut g);
        assert!(g.battlefield.contains(&src) && !g.is_phased_out(src));
        return;
    }
    let id = source(&mut g, A);
    match key {
        "early" => {
            let out = c.name == "Out of Time";
            let mut e = ability(&g, src, true, 0);
            if out {
                g.tap(id);
            } else {
                e = e.with_targets(vec![Target::Object(id)]);
            }
            g.push_to_stack(e);
            g.move_object_by_effect(src, Zone::Graveyard).unwrap();
            resolve(&mut g);
            assert!(!g.is_tapped(id) && !g.is_phased_out(id));
        }
        "animated" => {
            let effect = g.new_object_id();
            g.effect_store.continuous_effects.add_effect(
                ContinuousEffect::new(
                    effect,
                    A,
                    EffectTarget::Specific(src),
                    Modification::AddCardTypes(vec![CardType::Creature]),
                )
                .until(Until::EndOfTurn),
            );
            g.refresh_continuous_state().unwrap();
            assert!(g.current_is_creature(src));
            let e = ability(&g, src, true, 0);
            push(&mut g, e);
            assert!(g.is_phased_out(src) && g.is_phased_out(id));
            execute_cleanup_step(&mut g);
            for _ in 0..2 {
                untap(&mut g, A);
                assert!(g.is_phased_out(src) && g.is_phased_out(id));
            }
        }
        "binding" => {
            let aura = AURA.with(|d| g.create_object_from_definition(d, A, Zone::Battlefield));
            assert!(g.attach_object_to_target(aura, AttachmentTarget::Object(id)));
            let e = ability(&g, src, false, 0).with_targets(vec![Target::Object(aura)]);
            push(&mut g, e);
            assert!(!g.can_phase_out(aura));
            act(
                &mut g,
                src,
                A,
                vec![Effect::phase_out(ChooseSpec::SpecificObject(id))],
            );
            assert!(g.is_phased_out(id) && !g.is_phased_out(aura));
            sba(&mut g);
            assert!(!g.battlefield.contains(&aura));
        }
        "equip" => {
            let other = source(&mut g, A);
            assert!(g.attach_object_to_target(src, AttachmentTarget::Object(id)));
            let equip = ability(&g, src, false, 1).with_targets(vec![Target::Object(other)]);
            let project = ability(&g, src, false, 0);
            g.push_to_stack(equip);
            push(&mut g, project);
            assert!(g.is_phased_out(id) && g.is_phased_out(src));
            resolve(&mut g);
            untap(&mut g, A);
            assert!(!g.is_phased_out(src));
            assert_eq!(
                g.object(src).unwrap().attached_to,
                Some(AttachmentTarget::Object(id))
            );
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        key @ ("trigger" | "lifelink" | "commander" | "bypass" | "attack" | "hekma") => {
            damage(c, key)
        }
        key @ ("ordinary" | "exchange" | "set" | "cost" | "replace_draw" | "replace_gain") => {
            life_changes(c, key)
        }
        "protect" => protected(c),
        "payment" => payment(c),
        "player" | "permanent" => target(c, c.scenario == "player"),
        "choice" | "untap" => returned(c),
        "attachments" => attachments(c),
        key @ ("early" | "empty" | "animated" | "equip" | "binding") => unusual(c, key),
        route => {
            let (key, route) = route.split_once(':').unwrap();
            duration(c, key, route);
        }
    }
}
