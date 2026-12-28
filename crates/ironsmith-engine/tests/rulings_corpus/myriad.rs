//! Unblocked substitutions, attacking tokens and successive combat phases.
use super::*;
use ironsmith::{
    Ability, AttackTarget, AttackerDeclaration, AttackerInfo, CastingMethod, CombatState,
    DecisionMaker, ManaSymbol, PlayerFilter, StaticAbility, Step, TriggerQueue,
    decision::{LegalAction, SelectFirstDecisionMaker},
    decisions::context::{BooleanContext, SelectOptionsContext},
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
fn named(g: &GameState, z: Zone, name: &str) -> Vec<ObjectId> {
    g.objects_in_zone(z)
        .into_iter()
        .filter(|&id| g.object(id).is_some_and(|o| o.name == name))
        .collect()
}
pub(super) fn fund(g: &mut GameState, cost: &str) {
    for pip in cost.chars() {
        use ManaSymbol::*;
        let (symbol, n) = match pip {
            'w' => (White, 1),
            'u' => (Blue, 1),
            'b' => (Black, 1),
            'r' => (Red, 1),
            'g' => (Green, 1),
            x => (Colorless, x.to_digit(10).unwrap()),
        };
        g.player_mut(A).unwrap().mana_pool.add(symbol, n);
    }
}
fn action(g: &GameState, id: ObjectId, sneak: bool) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| match a {
            LegalAction::CastSpell {
                spell_id,
                casting_method: CastingMethod::Alternative(_),
                ..
            } => sneak && *spell_id == id,
            LegalAction::ActivateAbility { source, .. } => !sneak && *source == id,
            _ => false,
        })
}
pub(super) fn act<D: DecisionMaker>(
    game: &mut GameState,
    player: PlayerId,
    action: LegalAction,
    dm: &mut D,
) -> Result<(), String> {
    use ironsmith::{PriorityLoopState, PriorityResponse};
    let requested_method = match &action {
        LegalAction::CastSpell { casting_method, .. } => Some(casting_method.clone()),
        _ => None,
    };
    let mut queue = TriggerQueue::new();
    let mut state = PriorityLoopState::new(game.players_in_game());
    game.turn.priority_player = Some(player);
    let mut result = ironsmith::game_loop::apply_priority_response_with_dm(
        game,
        &mut queue,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        dm,
    );
    for _ in 0..24 {
        if result.is_err()
            || (state.pending_cast.is_none()
                && state.pending_method_selection.is_none()
                && state.pending_mana_ability.is_none()
                && state.pending_activation.is_none())
        {
            break;
        }
        if let Some(pending) = &state.pending_method_selection {
            let index = pending
                .available_methods
                .iter()
                .position(|choice| Some(&choice.method) == requested_method.as_ref())
                .ok_or_else(|| "requested casting method lost".to_string())?;
            result = ironsmith::game_loop::apply_priority_response_with_dm(
                game,
                &mut queue,
                &mut state,
                &PriorityResponse::CastingMethodChoice(index),
                dm,
            );
        } else {
            let context = match &result {
                Ok(ironsmith::decision::GameProgress::NeedsDecisionCtx(context)) => context.clone(),
                other => return Err(format!("pending action has no decision: {other:?}")),
            };
            result = ironsmith::game_loop::apply_decision_context_with_dm(
                game, &mut queue, &mut state, &context, dm,
            );
        }
    }
    result.map_err(|error| format!("{error:?}"))?;
    if state.pending_cast.is_some()
        || state.pending_method_selection.is_some()
        || state.pending_mana_ability.is_some()
        || state.pending_activation.is_some()
    {
        return Err("action exceeded decision bound".into());
    }
    // Cast triggers live in the local queue.
    ironsmith::game_loop::put_triggers_on_stack_with_dm(game, &mut queue, dm).unwrap();
    Ok(())
}

fn pay(g: &mut GameState, id: ObjectId, sneak: bool) {
    let a = action(g, id, sneak).expect("expected payable action");
    act(g, A, a, &mut SelectFirstDecisionMaker).unwrap();
    assert!(!g.stack.is_empty());
}
fn resolve(g: &mut GameState) {
    ironsmith::game_loop::resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
}
fn swap(c: &Case, key: &str, cost: &str, sneak: bool) {
    let mut g = game();
    let x = creature(&mut g, "Scout", 1, 2);
    g.remove_summoning_sickness(x);
    g.tap(x);
    if sneak && key == "steps" {
        // Include legal targets for both removal and graveyard Techniques.
        let spare = creature(&mut g, "Reserve", 1, 1);
        g.move_object_by_effect(spare, Zone::Graveyard).unwrap();
        creature(&mut g, "Lookout", 1, 1);
    }
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let target = if key == "target" {
        AttackTarget::Planeswalker(walker(&mut g, B))
    } else {
        AttackTarget::Player(B)
    };
    let mut combat = CombatState::default();
    combat.attackers.push(AttackerInfo {
        creature: x,
        target: target.clone(),
    });
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.combat = Some(combat);
    fund(&mut g, cost);
    assert!(action(&g, id, sneak).is_none());
    g.turn.step = Some(Step::DeclareBlockers);
    g.combat.as_mut().unwrap().block_declaration_complete = true;
    assert!(action(&g, id, sneak).is_some());
    if key == "steps" {
        for step in [Step::CombatDamage, Step::EndCombat] {
            g.turn.step = Some(step);
            assert_eq!(action(&g, id, sneak).is_some(), !sneak);
        }
        g.turn.phase = Phase::Ending;
        g.turn.step = Some(Step::End);
        assert!(action(&g, id, sneak).is_none());
    } else if key != "before" {
        if key == "strike" {
            g.add_counters(x, CounterType::FirstStrike, 1).unwrap();
            g.turn.step = Some(Step::CombatDamage);
            let combat = g.combat.clone().unwrap();
            ironsmith::execute_combat_damage_step(&mut g, &combat, true);
            assert_eq!(g.player(B).unwrap().life, 19);
        }
        pay(&mut g, id, sneak);
        assert_eq!(named(&g, Zone::Hand, "Scout").len(), 1);
        if !sneak {
            assert!(g.is_revealed_by_pending_ninjutsu(id));
            assert_eq!(g.object(id).unwrap().zone, Zone::Hand);
        }
        resolve(&mut g);
        let ids = named(&g, Zone::Battlefield, &c.name);
        assert_eq!(ids.len(), 1);
        let ninja = ids[0];
        assert!(g.is_tapped(ninja));
        assert!(!g.creature_attacked_this_turn(ninja));
        let combat = g.combat.clone().unwrap();
        assert_eq!(combat.attackers.len(), 1);
        assert_eq!(combat.attackers[0].creature, ninja);
        assert_eq!(combat.attackers[0].target, target);
        if key == "strike" {
            ironsmith::execute_combat_damage_step(&mut g, &combat, false);
            assert!(g.player(B).unwrap().life < 19);
        }
    }
}
pub(super) fn attacks(g: &GameState, ds: &[(ObjectId, PlayerId)]) -> bool {
    let list = ds
        .iter()
        .map(|&(creature, p)| AttackerDeclaration {
            creature,
            target: AttackTarget::Player(p),
        })
        .collect::<Vec<_>>();
    ironsmith::apply_attacker_declarations(
        &mut g.clone(),
        &mut CombatState::default(),
        &mut TriggerQueue::new(),
        &list,
    )
    .is_ok()
}
fn encore(c: &Case, key: &str, cost: &str) {
    let mut g = three();
    let id = g.create_object_from_definition(&c.def, A, Zone::Graveyard);
    fund(&mut g, cost);
    pay(&mut g, id, false);
    assert_eq!(named(&g, Zone::Exile, &c.name).len(), 1);
    assert!(named(&g, Zone::Battlefield, &c.name).is_empty());
    if key == "cost" {
        return;
    }
    if key == "left" {
        g.player_mut(C).unwrap().has_lost = true;
    }
    resolve(&mut g);
    let ids = named(&g, Zone::Battlefield, &c.name);
    assert_eq!(ids.len(), if key == "left" { 1 } else { 2 });
    for &id in &ids {
        assert!(g.object_has_ability(id, &StaticAbility::haste()));
    }
    if key == "end" || key == "theft" {
        if key == "theft" {
            // Finish the entry window before changing control. In particular,
            // neither Lamentation can target another creature at entry.
            let mut arrivals = TriggerQueue::new();
            ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut arrivals).unwrap();
            ironsmith::put_triggers_on_stack(&mut g, &mut arrivals).unwrap();
            for _ in 0..8 {
                if g.stack.is_empty() {
                    break;
                }
                resolve(&mut g);
            }
            assert!(g.stack.is_empty());
            assert!(ids.iter().all(|id| g.battlefield.contains(id)));
            g.set_current_controller(ids[0], B).unwrap();
        }
        g.turn.phase = Phase::Ending;
        g.turn.step = Some(Step::End);
        let mut q = TriggerQueue::new();
        ironsmith::game_loop::generate_and_queue_step_triggers(&mut g, &mut q);
        ironsmith::put_triggers_on_stack(&mut g, &mut q).unwrap();
        for _ in 0..8 {
            if g.stack.is_empty() {
                break;
            }
            resolve(&mut g);
        }
        assert!(g.stack.is_empty());
        assert_eq!(
            named(&g, Zone::Battlefield, &c.name),
            if key == "theft" { vec![ids[0]] } else { vec![] }
        );
    } else if ids.len() == 2 {
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        let (x, y) = (ids[0], ids[1]);
        assert!(!attacks(&g, &[]));
        assert!(!attacks(&g, &[(x, B), (y, B)]));
        let direct = attacks(&g, &[(x, B), (y, C)]);
        assert_ne!(direct, attacks(&g, &[(x, C), (y, B)]));
        if key == "tapped" {
            g.tap(x);
            assert!(attacks(&g, &[(y, if direct { C } else { B })]));
            assert!(!attacks(&g, &[]));
            g.tap(y);
            assert!(attacks(&g, &[]));
        }
    }
}

fn declare(g: &mut GameState, ids: &[ObjectId], target: AttackTarget) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    let mut q = TriggerQueue::new();
    let mut combat = CombatState::default();
    let ds = ids
        .iter()
        .map(|&creature| {
            g.remove_summoning_sickness(creature);
            AttackerDeclaration {
                creature,
                target: target.clone(),
            }
        })
        .collect::<Vec<_>>();
    g.refresh_continuous_state().unwrap();
    ironsmith::apply_attacker_declarations(g, &mut combat, &mut q, &ds).unwrap();
    g.combat = Some(combat);
    ironsmith::put_triggers_on_stack(g, &mut q).unwrap();
}
struct ChooseWalker(bool);
impl DecisionMaker for ChooseWalker {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(walker) = c
            .options
            .iter()
            .find(|o| o.description.contains("Attack Witness"))
        {
            if self.0 {
                self.0 = false;
                return vec![walker.index];
            }
        }
        SelectFirstDecisionMaker.decide_options(g, c)
    }
}
fn myriad(c: &Case, key: &str, shared: bool) {
    let mut g = if key == "duel" { game() } else { three() };
    let id = if shared {
        let d = CardDefinitionBuilder::new(CardId::new(), "Replica")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .myriad()
            .build();
        g.create_object_from_definition(&d, A, Zone::Battlefield)
    } else {
        g.create_object_from_definition(&c.def, A, Zone::Battlefield)
    };
    let instances = if c.name == "Scurry of Squirrels" {
        2
    } else {
        1
    };
    let target = if key == "defender" {
        AttackTarget::Planeswalker(walker(&mut g, B))
    } else {
        AttackTarget::Player(B)
    };
    let other = matches!(key, "walker" | "double").then(|| walker(&mut g, C));
    if key == "double" {
        let d = CardDefinitionBuilder::new(CardId::new(), "Doubler")
            .card_types(vec![CardType::Enchantment])
            .with_ability(Ability::static_ability(
                StaticAbility::double_token_creation_replacement(
                    PlayerFilter::You,
                    "Double tokens".into(),
                ),
            ))
            .build();
        g.create_object_from_definition(&d, A, Zone::Battlefield);
    }
    declare(&mut g, &[id], target);
    assert!(!g.stack.is_empty());
    let mut dm = ChooseWalker(true);
    for _ in 0..8 {
        if g.stack.is_empty() {
            break;
        }
        ironsmith::game_loop::resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
    }
    assert!(g.stack.is_empty());
    let mut walkers = 0;
    let mut players = 0;
    let name = if shared { "Replica" } else { c.name.as_str() };
    let copies = named(&g, Zone::Battlefield, name);
    let expected = instances
        * match key {
            "duel" => 0,
            "double" => 2,
            _ => 1,
        };
    assert_eq!(copies.len(), 1 + expected);
    for t in copies.into_iter().filter(|&t| t != id) {
        assert!(g.is_tapped(t));
        assert!(!g.creature_attacked_this_turn(t));
        let info = g
            .combat
            .as_ref()
            .unwrap()
            .attackers
            .iter()
            .find(|a| a.creature == t)
            .unwrap();
        match &info.target {
            AttackTarget::Player(p) => {
                assert_eq!(*p, C);
                players += 1;
            }
            AttackTarget::Planeswalker(p) => {
                assert_eq!(Some(*p), other);
                walkers += 1;
            }
            t => panic!("unexpected defender {t:?}"),
        }
    }
    assert_eq!(walkers, usize::from(other.is_some()));
    assert_eq!(players, expected - walkers);
}
fn mobilize(c: &Case, n: usize) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    declare(&mut g, &[id], AttackTarget::Player(B));
    for _ in 0..6 {
        if g.stack.is_empty() {
            break;
        }
        resolve(&mut g);
    }
    assert!(g.creature_attacked_this_turn(id));
    let combat = g.combat.as_ref().unwrap();
    assert_eq!(combat.attackers.len(), 1 + n);
    for a in combat.attackers.iter().filter(|a| a.creature != id) {
        assert!(g.is_tapped(a.creature));
        assert!(!g.creature_attacked_this_turn(a.creature));
        assert_eq!(a.target, AttackTarget::Player(B));
    }
}
fn battalion(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let x = creature(&mut g, "Left", 1, 1);
    let y = creature(&mut g, "Right", 1, 1);
    let before = g.calculated_power(id).unwrap();
    declare(&mut g, &[id, x, y], AttackTarget::Player(B));
    assert_eq!(g.stack.len(), 1);
    g.move_object_by_effect(x, Zone::Graveyard).unwrap();
    g.move_object_by_effect(y, Zone::Graveyard).unwrap();
    resolve(&mut g);
    let ability = match c.name.as_str() {
        "Wojek Halberdiers" => Some(StaticAbility::first_strike()),
        "Legion Loyalist" => Some(StaticAbility::trample()),
        "Daring Skyjek" => Some(StaticAbility::flying()),
        "Ordruun Veteran" => Some(StaticAbility::double_strike()),
        "Boros Mastiff" => Some(StaticAbility::lifelink()),
        "Frontline Medic" => Some(StaticAbility::indestructible()),
        _ => None,
    };
    if let Some(a) = ability {
        assert!(g.object_has_ability(id, &a));
    } else {
        let bonus = match c.name.as_str() {
            "Tajic, Blade of the Legion" => 5,
            "Boros Elite" | "Warmind Infantry" => 2,
            "Nav Squad Commandos" => 1,
            _ => unreachable!(),
        };
        assert_eq!(g.calculated_power(id), Some(before + bonus));
    }
}
fn boast(c: &Case, cost: &str) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    fund(&mut g, cost);
    assert!(action(&g, id, false).is_none());
    declare(&mut g, &[id], AttackTarget::Player(B));
    pay(&mut g, id, false);
    resolve(&mut g);
    g.combat = None;
    g.untap(id);
    declare(&mut g, &[id], AttackTarget::Player(B));
    assert_eq!(g.creature_attack_count_this_turn(id), 2);
    fund(&mut g, cost);
    assert!(action(&g, id, false).is_none());
}
pub(super) fn run(c: &Case) {
    let scenario = c.scenario.trim_start_matches("shared:");
    let parts = scenario.split(':').collect::<Vec<_>>();
    match parts[0] {
        "ninja" | "sneak" => swap(c, parts[1], parts[2], parts[0] == "sneak"),
        "encore" => encore(c, parts[1], parts[2]),
        "myriad" => myriad(c, parts[1], scenario != c.scenario),
        "mobilize" => mobilize(c, parts[1].parse().unwrap()),
        "battalion" => battalion(c),
        "boast" => boast(c, parts[2]),
        _ => panic!("unexpected scenario {scenario}"),
    }
}
