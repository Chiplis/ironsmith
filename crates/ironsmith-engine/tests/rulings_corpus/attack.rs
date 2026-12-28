//! Attack-specific rules with explicit declaration and priority windows.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    Ability, AttackTarget, AttackerDeclaration, AttackerInfo, CombatState, DecisionMaker,
    LegalAction, StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue,
    combat_state::{combat_damage_assignment_player, declare_blockers, set_attacking_band},
    decision::{BlockerDeclaration, SelectFirstDecisionMaker as First},
    decisions::context::BooleanContext,
    object::AttachmentTarget,
};
const C: PlayerId = PlayerId(2);
fn three() -> GameState {
    let mut g = GameState::new(vec!["Alice".into(), "Bob".into(), "Carol".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn walker(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Planeswalker])
        .loyalty(10)
        .build();
    g.create_object_from_definition(&d, p, Zone::Battlefield)
}
fn body(g: &mut GameState, p: PlayerId, abilities: Vec<StaticAbility>) -> ObjectId {
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Combatant")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(3, 8));
    for a in abilities {
        b = b.with_ability(Ability::static_ability(a));
    }
    let x = g.create_object_from_definition(&b.build(), p, Zone::Battlefield);
    g.remove_summoning_sickness(x);
    x
}
fn fight(attacker: ObjectId, target: AttackTarget) -> CombatState {
    let mut combat = CombatState::default();
    combat.attackers.push(AttackerInfo {
        creature: attacker,
        target,
    });
    combat
}
struct Exert(bool);
impl DecisionMaker for Exert {
    fn decide_boolean(&mut self, _: &GameState, ctx: &BooleanContext) -> bool {
        self.0 && ctx.can_accept
    }
}
fn declare(g: &mut GameState, ds: &[(ObjectId, AttackTarget)], accept: bool) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    let ds = ds
        .iter()
        .map(|(id, target)| {
            g.remove_summoning_sickness(*id);
            AttackerDeclaration {
                creature: *id,
                target: target.clone(),
            }
        })
        .collect::<Vec<_>>();
    g.refresh_continuous_state().unwrap();
    ironsmith::game_loop::apply_attacker_declarations_with_dm(
        g,
        &mut combat,
        &mut q,
        &ds,
        &mut Exert(accept),
    )
    .unwrap();
    g.combat = Some(combat);
    q
}
fn stack(g: &mut GameState, q: &mut TriggerQueue) {
    ironsmith::game_loop::put_triggers_on_stack_with_dm(g, q, &mut First).unwrap();
}
fn finish(g: &mut GameState) {
    for _ in 0..12 {
        if g.stack.is_empty() {
            return;
        }
        ironsmith::game_loop::resolve_stack_entry_with(g, &mut First)
            .unwrap()
            .expect_complete();
    }
    panic!("unexpected trigger loop")
}
fn spell(g: &mut GameState, c: &Case, targets: Vec<Target>) {
    let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(x, A).with_targets(targets));
    finish(g);
}
fn begin(g: &mut GameState) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::BeginCombat);
    g.combat = Some(CombatState::default());
    g.mark_combat_phase_started();
}
fn window(c: &Case, key: &str, cost: &str) {
    let mut g = game();
    let active = if matches!(
        c.name.as_str(),
        "Nettling Imp" | "Siren's Call" | "Flash Foliage"
    ) {
        B
    } else {
        A
    };
    g.turn.active_player = active;
    let opposing = if active == A { B } else { A };
    let atk = body(&mut g, active, vec![]);
    let guard = body(&mut g, opposing, vec![]);
    let extra = body(&mut g, A, vec![]);
    g.tap(extra);
    let reserve = CardDefinitionBuilder::new(CardId::new(), "Returned")
        .card_types(vec![CardType::Creature])
        .supertypes(vec![ironsmith::Supertype::Legendary])
        .mana_cost(ironsmith::ManaCost::from_symbols(vec![
            ironsmith::ManaSymbol::Black,
        ]))
        .power_toughness(PowerToughness::fixed(1, 1))
        .build();
    g.create_object_from_definition(&reserve, A, Zone::Graveyard);
    let instant = c.def.card.is_instant();
    let x = g.create_object_from_definition(
        &c.def,
        A,
        if instant {
            Zone::Hand
        } else {
            Zone::Battlefield
        },
    );
    g.remove_summoning_sickness(x);
    fund(
        &mut g,
        match c.name.as_str() {
            "Acidic Dagger" => "4",
            "Arcum's Whistle" => "3",
            _ => cost,
        },
    );
    let available = |g: &GameState| {
        ironsmith::compute_legal_actions(g, A)
            .unwrap()
            .iter()
            .any(|a| match a {
                LegalAction::ActivateAbility { source, .. } => *source == x,
                LegalAction::CastSpell { spell_id, .. } => *spell_id == x,
                _ => false,
            })
    };
    let first = matches!(key, "first" | "ability");
    let end = matches!(key, "after" | "trap");
    for second in [false, true] {
        begin(&mut g);
        if first || matches!(key, "rapid" | "dagger") {
            assert_eq!(available(&g), !second, "begin combat");
        }
        g.turn.step = Some(Step::DeclareAttackers);
        g.combat = Some(fight(atk, AttackTarget::Player(opposing)));
        g.tap(atk);
        assert_eq!(
            available(&g),
            key == "before" || (!second && matches!(key, "rapid" | "dagger")),
            "after attackers"
        );
        g.turn.step = Some(Step::DeclareBlockers);
        g.combat.as_mut().unwrap().block_declaration_complete = true;
        assert_eq!(available(&g), end, "after blockers");
        g.untap(atk);
        g.turn.phase = Phase::NextMain;
        g.turn.step = None;
        g.combat = None;
        assert!(!available(&g), "postcombat main");
    }
    assert!(g.battlefield.contains(&guard));
}
fn exert(c: &Case) {
    for accept in [false, true] {
        let mut g = game();
        let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        if c.scenario == "exert_missing" {
            // Even the Crasher itself would otherwise be a legal target.
            use ironsmith::continuous::{ContinuousEffect, EffectTarget, Modification};
            let source = g.new_object_id();
            g.effect_store.continuous_effects.add_effect(
                ContinuousEffect::new(
                    source,
                    A,
                    EffectTarget::Specific(x),
                    Modification::AddAbility(StaticAbility::shroud()),
                )
                .until(ironsmith::Until::EndOfTurn),
            );
            g.refresh_continuous_state().unwrap();
        }
        let mut put = g.clone();
        put.turn.phase = Phase::Combat;
        put.turn.step = Some(Step::DeclareAttackers);
        put.combat = Some(fight(x, AttackTarget::Player(B)));
        assert!(!put.object_exerted_this_turn(x));
        let mut q = declare(&mut g, &[(x, AttackTarget::Player(B))], accept);
        assert_eq!(g.object_exerted_this_turn(x), accept);
        stack(&mut g, &mut q);
        g.turn.step = Some(Step::DeclareBlockers);
        assert!(
            !ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .iter()
                .any(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
        );
    }
}
fn untap(c: &Case) {
    let mut g = game();
    let y = creature(&mut g, "Wing", 2, 3);
    let mut ds = vec![(y, AttackTarget::Player(B))];
    let spell_source = c.def.card.is_instant() || c.name == "Village Bell-Ringer";
    if !spell_source {
        let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        ds.push((x, AttackTarget::Player(B)));
    }
    let mut q = declare(&mut g, &ds, true);
    assert!(g.is_tapped(y));
    if spell_source {
        spell(
            &mut g,
            c,
            if c.name == "Village Bell-Ringer" {
                vec![]
            } else {
                vec![Target::Object(y)]
            },
        );
        ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    }
    stack(&mut g, &mut q);
    finish(&mut g);
    assert!(!g.is_tapped(y));
    assert!(
        g.combat
            .as_ref()
            .unwrap()
            .attackers
            .iter()
            .any(|a| a.creature == y)
    );
    assert!(g.creature_attacked_this_turn(y));
}
fn sneak(c: &Case, cost: &str) {
    let mut g = game();
    let x = creature(&mut g, "Scout", 1, 1);
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let q = declare(&mut g, &[(x, AttackTarget::Player(B))], false);
    assert!(q.entries.is_empty());
    g.turn.step = Some(Step::DeclareBlockers);
    g.combat.as_mut().unwrap().block_declaration_complete = true;
    fund(&mut g, cost);
    let a=ironsmith::compute_legal_actions(&g,A).unwrap().into_iter().find(|a|matches!(a,
      LegalAction::CastSpell{spell_id,casting_method:ironsmith::CastingMethod::Alternative(_),..}if *spell_id==id)).unwrap();
    act(&mut g, A, a, &mut First).unwrap();
    finish(&mut g);
    let combat = g.combat.as_ref().unwrap();
    assert_eq!(combat.attackers.len(), 1);
    let y = combat.attackers[0].creature;
    assert_eq!(g.object(y).unwrap().name, c.name);
    assert_eq!(combat.attackers[0].target, AttackTarget::Player(B));
    assert!(g.is_tapped(y));
    assert!(!g.creature_attacked_this_turn(y));
}
fn afflict(c: &Case, key: &str, n: i32) {
    let mut g = three();
    let card = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let x = if c.name == "Dagger of the Worthy" {
        let y = creature(&mut g, "Attacker", 2, 2);
        assert!(g.attach_object_to_target(card, AttachmentTarget::Object(y)));
        if key == "twice" {
            let gear = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            assert!(g.attach_object_to_target(gear, AttachmentTarget::Object(y)));
        }
        y
    } else {
        if key == "twice" {
            g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        }
        card
    };
    let b1 = body(&mut g, B, vec![StaticAbility::lifelink()]);
    let b2 = body(&mut g, B, vec![]);
    let target = if key == "walker" {
        AttackTarget::Planeswalker(walker(&mut g, B))
    } else {
        AttackTarget::Player(B)
    };
    let before = if key == "lethal" { n } else { 20 };
    g.player_mut(B).unwrap().life = before;
    let mut q = declare(&mut g, &[(x, target)], false);
    stack(&mut g, &mut q);
    finish(&mut g);
    g.turn.step = Some(Step::DeclareBlockers);
    let mut combat = g.combat.take().unwrap();
    let ds = [b1, b2].map(|blocker| BlockerDeclaration {
        blocker,
        blocking: x,
    });
    ironsmith::game_loop::apply_blocker_declarations(&mut g, &mut combat, &mut q, &ds, B).unwrap();
    g.combat = Some(combat);
    stack(&mut g, &mut q);
    let count = if key == "twice" { 2 } else { 1 };
    assert_eq!(g.stack.len(), count);
    finish(&mut g);
    assert_eq!(g.player(B).unwrap().life, before - n * (count as i32));
    assert_eq!(g.player(C).unwrap().life, 20);
    assert_eq!(g.turn_store.turn_history.total_damage_to_player(B), 0);
    if key == "lethal" {
        ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut q).unwrap();
        assert!(!g.player(B).unwrap().is_in_game());
    }
}
fn dethrone(c: &Case, key: &str) {
    for direct in [false, true] {
        let mut g = game();
        let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        g.player_mut(B).unwrap().life = 25;
        let target = if direct {
            AttackTarget::Player(B)
        } else {
            AttackTarget::Planeswalker(walker(&mut g, B))
        };
        let mut q = declare(&mut g, &[(x, target)], false);
        assert_eq!(g.counter_count(x, CounterType::PlusOnePlusOne), 0);
        stack(&mut g, &mut q);
        if key == "life" {
            g.player_mut(B).unwrap().life = 10;
        }
        finish(&mut g);
        assert_eq!(g.turn.step, Some(Step::DeclareAttackers));
        assert_eq!(
            g.counter_count(x, CounterType::PlusOnePlusOne),
            u32::from(direct)
        );
    }
}
fn alone(c: &Case) {
    for single in [false, true] {
        let mut g = game();
        let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let d = CardDefinitionBuilder::new(CardId::new(), "Blade")
            .card_types(vec![CardType::Creature])
            .subtypes(vec![Subtype::Warrior])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        let y = if c.name == "Grunn, the Lonely King" {
            x
        } else {
            g.create_object_from_definition(&d, A, Zone::Battlefield)
        };
        if matches!(
            c.name.as_str(),
            "Bilbo's Ring" | "Sigil of Valor" | "Idolized"
        ) {
            assert!(g.attach_object_to_target(x, AttachmentTarget::Object(y)));
        }
        let other = creature(&mut g, "Other", 1, 2);
        let mut ds = vec![(y, AttackTarget::Player(B))];
        if !single {
            ds.push((other, AttackTarget::Player(B)));
        }
        let mut q = declare(&mut g, &ds, false);
        assert_eq!(!q.entries.is_empty(), single);
        if !single {
            g.move_object_by_effect(other, Zone::Graveyard).unwrap();
            ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            assert!(q.entries.is_empty());
        }
    }
}
fn melee(c: &Case) {
    let mut g = three();
    let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let y = creature(&mut g, "Wing", 1, 2);
    let z = creature(&mut g, "Partner", 1, 2);
    let p = g.calculated_power(x).unwrap();
    let mut q = declare(
        &mut g,
        &[
            (x, AttackTarget::Player(B)),
            (y, AttackTarget::Player(C)),
            (z, AttackTarget::Player(C)),
        ],
        false,
    );
    stack(&mut g, &mut q);
    finish(&mut g);
    assert_eq!(
        g.calculated_power(x),
        Some(
            p + if c.name == "Wulfgar of Icewind Dale" {
                4
            } else {
                2
            }
        )
    );
}
fn front(c: &Case, key: &str) {
    let mut g = three();
    let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let y = creature(&mut g, "Wing", 1, 1);
    let z = creature(&mut g, "Wing", 1, 1);
    let before = g.calculated_power(y).unwrap();
    let mut ds = vec![(y, AttackTarget::Player(B))];
    ds.push((
        z,
        if key == "walker" {
            AttackTarget::Planeswalker(walker(&mut g, C))
        } else {
            AttackTarget::Player(C)
        },
    ));
    if c.def.card.is_creature() {
        ds.push((x, AttackTarget::Player(B)));
    }
    let n = if key == "walker" { 1 } else { 2 };
    for _ in 0..3 {
        g.create_object_from_definition(&c.def, A, Zone::Library);
    }
    let mut q = declare(&mut g, &ds, false);
    stack(&mut g, &mut q);
    if key == "gone" {
        assert!(g.leave_game(C).unwrap());
    }
    finish(&mut g);
    match c.name.as_str() {
        "Worf, Defiant Commander" => assert_eq!(g.exile.len(), n),
        "Korok, Liberated Rage" => assert_eq!(g.calculated_power(y), Some(before + n as i32)),
        "Kurn, Son of Mogh" => {
            assert_eq!(g.player(A).unwrap().hand.len(), n);
            assert_eq!(g.player(A).unwrap().life, 20 - n as i32);
        }
        "Rite of Ascension" => assert_eq!(
            g.battlefield
                .iter()
                .filter(|&&id| g.object(id).unwrap().kind == ironsmith::ObjectKind::Token)
                .count(),
            n
        ),
        _ => unreachable!(),
    }
}
fn restrict(c: &Case) {
    let mut g = game();
    let x = creature(&mut g, "Raider", 2, 3);
    g.remove_summoning_sickness(x);
    let pw = walker(&mut g, B);
    let can = |g: &GameState, target| {
        ironsmith::apply_attacker_declarations(
            &mut g.clone(),
            &mut CombatState::default(),
            &mut TriggerQueue::new(),
            &[AttackerDeclaration {
                creature: x,
                target,
            }],
        )
        .is_ok()
    };
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    assert!(can(&g, AttackTarget::Player(B)));
    g.create_object_from_definition(&c.def, B, Zone::Battlefield);
    if c.name == "Collective Restraint" {
        let land = CardDefinitionBuilder::new(CardId::new(), "Forest")
            .card_types(vec![CardType::Land])
            .subtypes(vec![Subtype::Forest])
            .build();
        g.create_object_from_definition(&land, B, Zone::Battlefield);
    }
    if c.name == "Web of Inertia" {
        begin(&mut g);
        let mut q = TriggerQueue::new();
        ironsmith::game_loop::generate_and_queue_step_triggers(&mut g, &mut q);
        stack(&mut g, &mut q);
        finish(&mut g);
        g.turn.step = Some(Step::DeclareAttackers);
    }
    g.refresh_continuous_state().unwrap();
    assert!(!can(&g, AttackTarget::Player(B)));
    assert!(can(&g, AttackTarget::Planeswalker(pw)));
}
fn band_source(g: &mut GameState, c: &Case) -> ObjectId {
    let bird = CardDefinitionBuilder::new(CardId::new(), "Candidate")
        .card_types(vec![CardType::Creature])
        .subtypes(vec![Subtype::Bird])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    let y = g.create_object_from_definition(&bird, A, Zone::Battlefield);
    if c.def.card.is_instant() || c.def.card.is_sorcery() {
        spell(
            g,
            c,
            if c.name == "Formation" {
                vec![Target::Object(y)]
            } else {
                vec![]
            },
        );
        return if c.name == "Formation" {
            y
        } else {
            *g.battlefield.iter().find(|&&id| id != y).unwrap()
        };
    }
    let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    g.remove_summoning_sickness(x);
    let target = match c.name.as_str() {
        "Cooperation" => {
            assert!(g.attach_object_to_target(x, AttachmentTarget::Object(y)));
            y
        }
        "Dire Wolves" => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Plains")
                .card_types(vec![CardType::Land])
                .subtypes(vec![Subtype::Plains])
                .build();
            g.create_object_from_definition(&d, A, Zone::Battlefield);
            x
        }
        "Battering Ram" => {
            begin(g);
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::generate_and_queue_step_triggers(g, &mut q);
            stack(g, &mut q);
            finish(g);
            x
        }
        name => {
            let (cost, idx, subject) = match name {
                "Baton of Morale" => ("2", 0, y),
                "Helm of Chatzuk" => ("1", 0, y),
                "Soraya the Falconer" => ("1w", 0, y),
                "Beast Walkers" => ("g", 0, x),
                "Icatian Infantry" => ("1", 1, x),
                "Urza's Engine" => ("3", 0, x),
                _ => return x, // Innate banding is checked by the caller.
            };
            fund(g, cost);
            let a = ironsmith::compute_legal_actions(g, A)
                .unwrap()
                .into_iter()
                .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
                .nth(idx)
                .unwrap();
            act(g, A, a, &mut First).unwrap();
            finish(g);
            subject
        }
    };
    g.refresh_continuous_state().unwrap();
    target
}
fn band(c: &Case, g: &mut GameState, x: ObjectId) {
    let ally = body(g, A, vec![StaticAbility::banding()]);
    let plain = body(g, A, vec![]);
    let extra = body(g, A, vec![]);
    let blocker = body(g, B, vec![]);
    let mut combat = fight(x, AttackTarget::Player(B));
    for y in [ally, plain, extra] {
        combat.attackers.push(AttackerInfo {
            creature: y,
            target: AttackTarget::Player(B),
        });
    }
    g.refresh_continuous_state().unwrap();
    assert!(set_attacking_band(g, &mut combat.clone(), vec![x, plain]).is_ok());
    assert!(set_attacking_band(g, &mut combat.clone(), vec![x, ally, plain, extra]).is_err());
    let mut split = combat.clone();
    split.attackers[1].target = AttackTarget::Player(C);
    assert!(set_attacking_band(g, &mut split, vec![x, ally]).is_err());
    set_attacking_band(g, &mut combat, vec![x, ally, plain]).unwrap();
    declare_blockers(g, &mut combat, vec![(blocker, plain)]).unwrap();
    for member in [x, ally, plain] {
        assert!(combat.blockers[&member].contains(&blocker));
    }
    assert!(!combat.blockers.contains_key(&extra));
    assert_eq!(
        combat_damage_assignment_player(g, &combat, blocker),
        Some(A)
    );
    if c.scenario == "band:damage" {
        let mut reverse = fight(blocker, AttackTarget::Player(A));
        reverse.blockers.insert(blocker, vec![x]);
        g.turn.active_player = B;
        assert_eq!(
            combat_damage_assignment_player(g, &reverse, blocker),
            Some(A)
        );
    }
}
pub(super) fn run(c: &Case) {
    let p = c.scenario.split(':').collect::<Vec<_>>();
    match p[0] {
        "window" => window(c, p[1], p.get(2).copied().unwrap_or("")),
        "exert" | "exert_missing" => exert(c),
        "untap" => untap(c),
        "sneak" => sneak(c, p[1]),
        "afflict" => afflict(c, p[1], p[2].parse().unwrap()),
        "dethrone" => dethrone(c, p[1]),
        "alone" => alone(c),
        "melee" => melee(c),
        "front" => front(c, p[1]),
        "defense" => restrict(c),
        "band" => {
            let mut g = three();
            let x = band_source(&mut g, c);
            assert!(g.object_has_ability(x, &StaticAbility::banding()));
            band(c, &mut g, x);
        }
        _ => unreachable!(),
    }
}
