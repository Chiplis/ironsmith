//! Declaration-time checks, combat costs and blocking permissions.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, AttackerInfo, CombatState, DecisionMaker,
    LegalAction, ManaSymbol, PriorityLoopState, PriorityResponse, SelectObjectsContext,
    StaticAbility, Step, TriggerQueue, Until,
    combat_state::{declare_blockers, is_blocking},
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::{GameProgress, SelectFirstDecisionMaker},
    decisions::context::{BooleanContext, DecisionContext},
    object::AttachmentTarget,
};
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let source = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(source, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn attack(g: &GameState, x: ObjectId) -> bool {
    g.current_is_creature(x) && ironsmith::can_attack(g.object(x).unwrap(), g)
}
fn offered(g: &GameState, x: ObjectId, i: usize) -> bool {
    ironsmith::compute_legal_actions(g,A).unwrap().iter().any(|a|matches!(a,
   LegalAction::ActivateAbility{source,ability_index}|LegalAction::ActivateManaAbility{source,ability_index}
    if *source==x&&*ability_index==i))
}
struct Pick(Vec<ObjectId>);
impl DecisionMaker for Pick {
    fn decide_objects(&mut self, _: &GameState, ctx: &SelectObjectsContext) -> Vec<ObjectId> {
        self.0
            .iter()
            .copied()
            .filter(|x| ctx.candidates.iter().any(|c| c.legal && c.id == *x))
            .collect()
    }
}
fn activate(g: &mut GameState, x: ObjectId, i: usize, objects: Vec<ObjectId>) {
    g.turn.priority_player = Some(A);
    assert!(offered(g, x, i), "activation not offered");
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let mut dm = Pick(objects);
    let a = LegalAction::ActivateAbility {
        source: x,
        ability_index: i,
    };
    let mut progress = ironsmith::game_loop::apply_priority_response_with_dm(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(a),
        &mut dm,
    )
    .unwrap();
    for _ in 0..32 {
        if state.pending_activation.is_none() {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("pending activation has no decision")
        };
        assert!(
            !matches!(ctx, DecisionContext::Priority(_)),
            "priority during payment"
        );
        progress = ironsmith::game_loop::apply_decision_context_with_dm(
            g, &mut q, &mut state, &ctx, &mut dm,
        )
        .unwrap();
    }
    assert!(state.pending_activation.is_none());
    assert!(!g.stack.is_empty());
}
fn resolve(g: &mut GameState) {
    ironsmith::game_loop::resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
    g.turn.priority_player = Some(A);
    g.refresh_continuous_state().unwrap();
}
fn fund(g: &mut GameState, cost: &str) {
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
fn keyword_index(g: &GameState, x: ObjectId, saddle: bool) -> usize {
    g.current_abilities(x)
        .unwrap()
        .iter()
        .position(|a| {
            let AbilityKind::Activated(act) = &a.kind else {
                return false;
            };
            act.mana_cost.costs().iter().any(|cost| {
                cost.effect_ref().is_some_and(|e| {
                    if saddle {
                        e.downcast_ref::<ironsmith::effects::SaddleCostEffect>()
                            .is_some()
                    } else {
                        e.downcast_ref::<ironsmith::effects::CrewCostEffect>()
                            .is_some()
                    }
                })
            })
        })
        .expect("printed keyword")
}
fn attack_triggers(g: &mut GameState, x: ObjectId) -> usize {
    g.remove_summoning_sickness(x);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    ironsmith::apply_attacker_declarations(
        g,
        &mut combat,
        &mut q,
        &[AttackerDeclaration {
            creature: x,
            target: AttackTarget::Player(B),
        }],
    )
    .unwrap();
    g.combat = Some(combat);
    q.entries.iter().filter(|e| e.source == x).count()
}
fn saddle(c: &Case, key: &str, n: i32) {
    let mut g = game();
    let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    // The battlefield fixture starts after entry, including Mascot's
    // replacement effect. The printed base creature is a 0/0.
    if c.name == "District Mascot" {
        g.add_counters(x, CounterType::PlusOnePlusOne, 1).unwrap();
    }
    let i = keyword_index(&g, x, true);
    let first = creature(&mut g, "Rider", n - 1, 2);
    assert!(!offered(&g, x, i));
    let second = creature(&mut g, "Partner", 1, 2);
    g.tap(second);
    assert!(!offered(&g, x, i));
    g.untap(second);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::BeginCombat);
    assert!(!offered(&g, x, i));
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    if key == "attack" {
        let mut unsaddled = g.clone();
        assert_eq!(attack_triggers(&mut unsaddled, x), 0);
        unsaddled.set_saddled_until_end_of_turn(x);
        let mut q = TriggerQueue::new();
        ironsmith::game_loop::try_drain_pending_trigger_events(&mut unsaddled, &mut q).unwrap();
        assert!(!q.entries.iter().any(|e| e.source == x));
    }
    let riders = if n > 1 {
        vec![first, second]
    } else {
        vec![second]
    };
    activate(&mut g, x, i, riders.clone());
    assert!(riders.iter().all(|&r| g.is_tapped(r)));
    assert!(!g.is_saddled(x));
    resolve(&mut g);
    assert!(g.is_saddled(x));
    match key {
        "repeat" => {
            let other = creature(&mut g, "Reserve", n, 2);
            activate(&mut g, x, i, vec![other]);
            assert!(g.is_tapped(other));
            resolve(&mut g);
            assert!(g.is_saddled(x));
        }
        "attack" => assert_eq!(attack_triggers(&mut g, x), 1),
        "status" => {
            change(&mut g, x, Modification::RemoveAllAbilities);
            assert!(g.is_saddled(x));
            let mut blink = g.clone();
            let exiled = blink.move_object_by_effect(x, Zone::Exile).unwrap();
            let returned = blink
                .move_object_by_effect(exiled, Zone::Battlefield)
                .unwrap();
            assert!(!blink.is_saddled(returned));
            g.next_turn();
            assert!(!g.is_saddled(x));
        }
        "cost" => {
            g.next_turn();
            assert!(!g.is_saddled(x));
        }
        _ => unreachable!(),
    }
}
thread_local! {
    static VEHICLE:CardDefinition=ironsmith_compiler_runtime::compile_to_runtime_definition(
        "Wagon","Mana cost: {2}\nType: Artifact — Vehicle\nPower/Toughness: 3/3\nCrew 1",false).unwrap();
}
fn crew(c: &Case) {
    if c.scenario == "crew_aura" {
        let mut g = game();
        let vehicle = VEHICLE.with(|d| g.create_object_from_definition(d, A, Zone::Battlefield));
        let i = keyword_index(&g, vehicle, false);
        let pilot = creature(&mut g, "Driver", 2, 2);
        assert!(offered(&g, vehicle, i));
        let aura = g.create_object_from_definition(&c.def, B, Zone::Battlefield);
        assert!(g.attach_object_to_target(aura, AttachmentTarget::Object(pilot)));
        g.refresh_continuous_state().unwrap();
        assert!(!offered(&g, vehicle, i));
        let substitute = creature(&mut g, "Reserve", 2, 2);
        activate(&mut g, vehicle, i, vec![substitute]);
        assert!(!g.is_tapped(pilot) && g.is_tapped(substitute));
    } else {
        for (assassin, leaves) in [(false, false), (true, false), (false, true), (true, true)] {
            let mut g = game();
            let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            let i = keyword_index(&g, x, false);
            let d = CardDefinitionBuilder::new(CardId::new(), "Driver")
                .card_types(vec![CardType::Creature])
                .subtypes(if assassin {
                    vec![ironsmith::Subtype::Assassin]
                } else {
                    vec![]
                })
                .power_toughness(PowerToughness::fixed(2, 2))
                .build();
            let pilot = g.create_object_from_definition(&d, A, Zone::Battlefield);
            activate(&mut g, x, i, vec![pilot]);
            resolve(&mut g);
            assert!(g.is_tapped(pilot));
            if leaves {
                g.move_object_by_effect(pilot, Zone::Graveyard).unwrap();
            }
            assert_eq!(
                attack_triggers(&mut g, x),
                usize::from(assassin),
                "Assassin={assassin}, departed={leaves}"
            );
        }
    }
}
fn action_index(g: &GameState, x: ObjectId) -> usize {
    g.current_abilities(x)
        .unwrap()
        .iter()
        .position(|a| matches!(&a.kind, AbilityKind::Activated(_)))
        .unwrap()
}
fn untap_cost(c: &Case, key: &str, cost: &str) {
    let mut g = game();
    let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let i = action_index(&g, x);
    let y = creature(&mut g, "Reserve", 2, 2);
    g.add_counters(y, CounterType::PlusOnePlusOne, 1).unwrap();
    let z = creature(&mut g, "Fallen", 1, 1);
    g.move_object_by_effect(z, Zone::Graveyard).unwrap();
    fund(&mut g, cost);
    g.remove_summoning_sickness(x);
    assert!(!offered(&g, x, i));
    g.tap(x);
    assert!(offered(&g, x, i));
    match key {
        "ready" => {
            g.untap(x);
            assert!(!offered(&g, x, i));
        }
        "sick" => {
            g.set_summoning_sick(x);
            assert!(!offered(&g, x, i));
            change(&mut g, x, Modification::AddAbility(StaticAbility::haste()));
            assert!(offered(&g, x, i));
        }
        "pay" => {
            activate(&mut g, x, i, vec![y, x]);
            assert!(!g.is_tapped(x));
            assert_eq!(g.stack.len(), 1);
        }
        _ => unreachable!(),
    }
}
fn land(c: &Case, cost: &str) {
    let mut g = game();
    let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    g.untap(x);
    g.set_summoning_sick(x);
    fund(&mut g, cost);
    let before = g
        .turn_store
        .turn_history
        .entered_battlefield_snapshots_this_turn()
        .len();
    let mana = |g: &GameState| {
        ironsmith::compute_legal_actions(g, A)
            .unwrap()
            .iter()
            .any(|a| matches!(a,LegalAction::ActivateManaAbility{source,..} if *source==x))
    };
    assert!(mana(&g));
    let i = ironsmith::compute_legal_actions(&g, A)
        .unwrap()
        .into_iter()
        .find_map(|a| match a {
            LegalAction::ActivateAbility {
                source,
                ability_index,
            } if source == x => Some(ability_index),
            _ => None,
        })
        .expect("animation");
    activate(&mut g, x, i, vec![]);
    assert!(!g.current_is_creature(x));
    resolve(&mut g);
    assert!(g.current_is_creature(x));
    assert_eq!(
        before,
        g.turn_store
            .turn_history
            .entered_battlefield_snapshots_this_turn()
            .len()
    );
    assert!(!attack(&g, x) && !mana(&g));
    g.remove_summoning_sickness(x);
    assert!(attack(&g, x) && mana(&g));
}
fn fighter(g: &mut GameState, p: PlayerId, keyword: StaticAbility) -> ObjectId {
    let def = CardDefinitionBuilder::new(CardId::new(), "Guard")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(4, 4))
        .with_ability(ironsmith::Ability::static_ability(keyword))
        .build();
    g.create_object_from_definition(&def, p, Zone::Battlefield)
}
fn blocks(g: &GameState, a: ObjectId, b: ObjectId) -> bool {
    ironsmith::can_block(g.object(a).unwrap(), g.object(b).unwrap(), g)
}
fn evade(c: &Case) {
    let mut g = game();
    let horse = c.scenario == "horse";
    let x = g.create_object_from_definition(&c.def, if horse { A } else { B }, Zone::Battlefield);
    let y = if horse {
        x
    } else {
        fighter(&mut g, A, StaticAbility::horsemanship())
    };
    let reach = if horse {
        fighter(&mut g, B, StaticAbility::reach())
    } else {
        x
    };
    let flying = fighter(&mut g, B, StaticAbility::flying());
    let rider = fighter(&mut g, B, StaticAbility::horsemanship());
    let bird = fighter(&mut g, A, StaticAbility::flying());
    g.refresh_continuous_state().unwrap();
    assert!(!blocks(&g, y, flying));
    assert!(!blocks(&g, y, reach));
    assert!(blocks(&g, y, rider));
    change(&mut g, y, Modification::AddAbility(StaticAbility::flying()));
    assert!(!blocks(&g, y, rider));
    change(
        &mut g,
        rider,
        Modification::AddAbility(StaticAbility::reach()),
    );
    assert!(blocks(&g, y, rider));
    if c.name != "Sun Quan, Lord of Wu" {
        assert!(blocks(&g, bird, reach));
        assert!(blocks(&g, bird, flying));
    }
}
struct Choice(bool);
impl DecisionMaker for Choice {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 && c.can_accept
    }
}
fn unleash(c: &Case, key: &str) {
    if key == "stack" || key == "zones" {
        let zones = if key == "stack" {
            vec![Zone::Stack]
        } else {
            vec![Zone::Hand, Zone::Graveyard, Zone::Exile]
        };
        for z in zones {
            for choose in [false, true] {
                let mut g = game();
                let x = g.create_object_from_definition(&c.def, A, z);
                let stable = g.object(x).unwrap().stable_id;
                assert_eq!(g.counter_count(x, CounterType::PlusOnePlusOne), 0);
                if z == Zone::Stack {
                    g.push_to_stack(ironsmith::StackEntry::new(x, A));
                    ironsmith::game_loop::resolve_stack_entry_with(&mut g, &mut Choice(choose))
                        .unwrap()
                        .expect_complete();
                    assert!(g.stack.is_empty());
                } else {
                    let e = g
                        .move_object_with_etb_processing_with_dm(
                            x,
                            Zone::Battlefield,
                            &mut Choice(choose),
                        )
                        .unwrap();
                    assert!(!e.pending && e.programs.is_empty());
                }
                let id = g.find_object_by_stable_id(stable).unwrap();
                assert_eq!(g.object(id).unwrap().zone, Zone::Battlefield);
                assert_eq!(
                    g.counter_count(id, CounterType::PlusOnePlusOne),
                    u32::from(choose)
                );
            }
        }
    } else {
        let mut g = game();
        let a = creature(&mut g, "Attacker", 2, 4);
        let b = g.create_object_from_definition(&c.def, B, Zone::Battlefield);
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareBlockers);
        assert_eq!(g.counter_count(b, CounterType::PlusOnePlusOne), 0);
        assert!(blocks(&g, a, b));
        let mut combat = CombatState::default();
        combat.attackers.push(AttackerInfo {
            creature: a,
            target: AttackTarget::Player(B),
        });
        if key == "block" {
            declare_blockers(&mut g, &mut combat, vec![(b, a)]).unwrap();
            assert!(is_blocking(&combat, b));
            g.combat = Some(combat.clone());
        }
        g.add_counters(b, CounterType::PlusOnePlusOne, 1).unwrap();
        assert!(!blocks(&g, a, b));
        if key == "block" {
            let combat = g.combat.clone().unwrap();
            assert!(is_blocking(&combat, b));
            ironsmith::execute_combat_damage_step(&mut g, &combat, true);
            ironsmith::execute_combat_damage_step(&mut g, &combat, false);
            assert_eq!(g.player(B).unwrap().life, 20);
        } else {
            assert!(declare_blockers(&mut g, &mut combat, vec![(b, a)]).is_err());
        }
    }
}
fn menace(c: &Case, cost: &str) {
    let mut g = game();
    let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    if c.name == "Hagra Constrictor" && g.counter_count(x, CounterType::PlusOnePlusOne) == 0 {
        g.add_counters(x, CounterType::PlusOnePlusOne, 2).unwrap();
    }
    if cost != "-" {
        fund(&mut g, cost);
        let i = action_index(&g, x);
        activate(&mut g, x, i, vec![]);
        resolve(&mut g);
        if c.name == "Dreamdrinker Vampire" {
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            ironsmith::put_triggers_on_stack(&mut g, &mut q).unwrap();
            resolve(&mut g);
        }
    }
    assert!(g.object_has_ability(x, &StaticAbility::menace()));
    let y = fighter(&mut g, B, StaticAbility::reach());
    let z = fighter(&mut g, B, StaticAbility::reach());
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareBlockers);
    let mut combat = CombatState::default();
    combat.attackers.push(AttackerInfo {
        creature: x,
        target: AttackTarget::Player(B),
    });
    for second in [false, true] {
        if second {
            change(&mut g, x, Modification::AddAbility(StaticAbility::menace()));
        }
        assert!(declare_blockers(&mut g.clone(), &mut combat.clone(), vec![(y, x)]).is_err());
        declare_blockers(&mut g.clone(), &mut combat.clone(), vec![(y, x), (z, x)]).unwrap();
    }
}
pub(super) fn run(c: &Case) {
    let p = c.scenario.split(':').collect::<Vec<_>>();
    match p[0] {
        "saddle" => saddle(c, p[1], p[2].parse().unwrap()),
        "crew_aura" | "assassin" => crew(c),
        "horse" | "reach" => evade(c),
        "land" => land(c, p[2]),
        "untap" => untap_cost(c, p[1], p[2]),
        "menace" => menace(c, p[1]),
        "unleash" => unleash(c, p[1]),
        _ => unreachable!(),
    }
}
