//! Life changes are grouped per source, not per recipient or point of damage.
use super::*;
use ironsmith::effects::{GainLifeEffect, LoseLifeEffect};
use ironsmith::events::{LifeGainEvent, LifeLossEvent};
use ironsmith::game_loop::{
    execute_combat_damage_step, queue_combat_damage_triggers, resolve_stack_entry,
};
use ironsmith::object::AttachmentTarget;
use ironsmith::{
    Ability, AbilityKind, AttackTarget, AttackerInfo, ChooseSpec, CombatState, EffectContext,
    EffectExecutor, ObjectFilter, PlayerFilter, StackEntry, StaticAbility, TriggerQueue, Value,
};

pub(super) fn run(c: &Case) {
    if c.scenario == "infect" || c.scenario.starts_with("toxic:") {
        poison(c);
    } else {
        let (method, kind) = c.scenario.split_once(':').unwrap();
        match method {
            "redundant" => redundant(c, kind),
            "combat" => combat(c, kind),
            "stack" => stack(c),
            "team" | "prior" | "event" => event(c, method, kind),
            _ => panic!("unknown life scenario"),
        }
    }
}

fn install(g: &mut GameState, c: &Case, kind: &str) -> ObjectId {
    let def = if kind == "back" { &c.faces[1] } else { &c.def };
    let src = g.create_object_from_definition(def, A, Zone::Battlefield);
    match kind {
        "aura" => {
            let host = creature(g, "Bearer", 1, 1);
            assert!(g.attach_object_to_target(src, AttachmentTarget::Object(host)));
            host
        }
        "pridemate" => {
            let make = g
                .current_abilities(src)
                .unwrap()
                .into_iter()
                .filter_map(|a| match a.kind {
                    AbilityKind::Activated(x) => Some(x.effects),
                    _ => None,
                })
                .nth(1)
                .expect("token ability");
            g.push_to_stack(StackEntry::ability(src, A, make));
            resolve_stack_entry(g).unwrap();
            *g.battlefield
                .iter()
                .find(|&&id| g.object(id).unwrap().name.as_str() == "Ajani's Pridemate")
                .unwrap()
        }
        "class" => {
            assert!(g.set_class_level(src, 2));
            src
        }
        _ => src,
    }
}

fn triggers(kind: &str, n: usize) -> usize {
    match kind {
        "bonus" | "double" => 0,
        "first" => n.min(1),
        "twice" => n * 2,
        _ => n,
    }
}

fn event(c: &Case, method: &str, kind: &str) {
    for player in [A, B] {
        // Exercise fixed amounts and amounts calculated from a collection.
        for amount in [1, 8, 4] {
            for loss in [false, true].into_iter().filter(|&l| !l || kind == "swing") {
                let mut g = game();
                if method == "team" {
                    g = GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
                    g.set_random_seed(810);
                    g.enable_two_headed_giant(vec![vec![A, B], vec![PlayerId(2), PlayerId(3)]])
                        .unwrap();
                    g.turn.active_player = A;
                }
                let source = g.new_object_id();
                let mut ctx = EffectContext::new_default(source, player);
                if method == "prior" {
                    let prior = GainLifeEffect::you(2).execute(&mut g, &mut ctx).unwrap();
                    for e in prior.events {
                        g.queue_trigger_event(e.provenance(), e);
                    }
                    ironsmith::game_loop::try_drain_pending_trigger_events(
                        &mut g,
                        &mut TriggerQueue::new(),
                    )
                    .unwrap();
                }
                let watcher = install(&mut g, c, kind);
                let value = if amount == 4 {
                    for _ in 0..4 {
                        creature(&mut g, "Witness", 1, 1);
                    }
                    Value::Count(ObjectFilter::creature().named("Witness"))
                } else {
                    Value::Fixed(amount)
                };
                let before = g.player(player).unwrap().life;
                let result = if loss {
                    LoseLifeEffect::new(value, ChooseSpec::Player(PlayerFilter::You))
                        .execute(&mut g, &mut ctx)
                } else {
                    GainLifeEffect::you(value).execute(&mut g, &mut ctx)
                }
                .unwrap();
                let delta = match (kind, player, loss) {
                    (_, _, true) => -amount,
                    ("bonus" | "class", A, _) => amount + 1,
                    ("double", A, _) => amount * 2,
                    _ => amount,
                };
                assert_eq!(g.player(player).unwrap().life, before + delta);
                if method == "team" {
                    assert_eq!(g.player(A).unwrap().life, g.player(B).unwrap().life);
                }
                let changes = result
                    .events
                    .iter()
                    .filter_map(|e| {
                        e.downcast::<LifeGainEvent>()
                            .map(|x| (x.player, x.amount as i32))
                            .or_else(|| {
                                e.downcast::<LifeLossEvent>()
                                    .map(|x| (x.player, -(x.amount as i32)))
                            })
                    })
                    .collect::<Vec<_>>();
                assert_eq!(changes, [(player, delta)]);
                let got = result
                    .events
                    .iter()
                    .flat_map(|e| ironsmith::check_triggers(&g, e))
                    .filter(|x| x.source == watcher)
                    .count();
                let reacts = method != "prior"
                    && if kind == "opponent" {
                        player == B
                    } else {
                        player == A
                    };
                assert_eq!(
                    got,
                    triggers(kind, usize::from(reacts)),
                    "{player:?}, {delta}"
                );
            }
        }
    }
}

fn stack(c: &Case) {
    for n in 0..=3 {
        let mut g = game();
        for _ in 0..n {
            g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        }
        let src = g.new_object_id();
        GainLifeEffect::you(4)
            .execute(&mut g, &mut EffectContext::new_default(src, A))
            .unwrap();
        assert_eq!(g.player(A).unwrap().life, 24 + n);
    }
}

fn combat(c: &Case, kind: &str) {
    for count in [1, 2] {
        let mut g = game();
        let watcher = install(&mut g, c, kind);
        // These two cards carry the generic "whenever you gain life" ruling,
        // but their printed trigger has the extra "first time each turn" guard.
        // Check both against the very same simultaneous damage batch.
        let unqualified = (kind == "first").then(|| {
            let observer = CardDefinitionBuilder::new(CardId::new(), "Every gain")
                .card_types(vec![CardType::Enchantment])
                .with_trigger(
                    ironsmith::triggers::Trigger::you_gain_life(),
                    vec![ironsmith::Effect::gain_life(1)],
                )
                .build();
            g.create_object_from_definition(&observer, A, Zone::Battlefield)
        });
        let (attacker, defender) = if kind == "opponent" { (B, A) } else { (A, B) };
        g.turn.active_player = attacker;
        let mut combat = CombatState::default();
        let d = CardDefinitionBuilder::new(CardId::new(), "Attacker")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(3, 3))
            .with_ability(Ability::static_ability(StaticAbility::lifelink()))
            .with_ability(Ability::static_ability(StaticAbility::trample()))
            .build();
        let b = CardDefinitionBuilder::new(CardId::new(), "Blocker")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(0, 1))
            .build();
        let blocker = g.create_object_from_definition(&b, defender, Zone::Battlefield);
        for _ in 0..count {
            let src = g.create_object_from_definition(&d, attacker, Zone::Battlefield);
            combat.attackers.push(AttackerInfo {
                creature: src,
                target: AttackTarget::Player(defender),
            });
            if count == 1 {
                combat.blockers.insert(src, vec![blocker]);
            }
        }
        let events = execute_combat_damage_step(&mut g, &combat, false);
        let bonus = i32::from(matches!(kind, "bonus" | "class"));
        assert_eq!(
            g.player(attacker).unwrap().life,
            20 + (count as i32) * (3 + bonus)
        );
        assert_eq!(
            g.player(defender).unwrap().life,
            if count == 1 { 18 } else { 14 }
        );
        assert_eq!(g.damage_on(blocker), if count == 1 { 1 } else { 0 });
        assert_eq!(
            events
                .iter()
                .filter(|e| e.lifelink_outcome.is_some())
                .count(),
            count
        );
        let mut q = TriggerQueue::new();
        queue_combat_damage_triggers(&mut g, &events, &mut q);
        // Captured lifelink entries are distinct from damage and life-loss
        // receipts and reach the queue at the next priority checkpoint.
        ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        if let Some(any_gain) = unqualified {
            assert_eq!(
                q.entries.iter().filter(|x| x.source == any_gain).count(),
                count,
                "unqualified life gain triggers once per lifelink source"
            );
        }
        assert_eq!(
            q.entries.iter().filter(|x| x.source == watcher).count(),
            triggers(kind, count),
            "{count} sources"
        );
    }
}

fn poison(c: &Case) {
    let toxic = c
        .scenario
        .strip_prefix("toxic:")
        .map(|n| n.parse::<u32>().unwrap());
    for grant in [false, true] {
        let mut g = game();
        let mut d = c.def.clone();
        if grant {
            d.abilities
                .push(Ability::static_ability(StaticAbility::lifelink()));
        }
        let src = g.create_object_from_definition(&d, A, Zone::Battlefield);
        let power = g.calculated_power(src).unwrap();
        assert!(power > 0);
        let mut combat = CombatState::default();
        combat.attackers.push(AttackerInfo {
            creature: src,
            target: AttackTarget::Player(B),
        });
        let first = g.object_has_ability(src, &StaticAbility::first_strike())
            || g.object_has_ability(src, &StaticAbility::double_strike());
        let events = execute_combat_damage_step(&mut g, &combat, first);
        assert_eq!(events.len(), 1);
        assert_eq!(
            g.player(B).unwrap().life,
            if toxic.is_some() { 20 - power } else { 20 }
        );
        assert_eq!(
            g.player(B).unwrap().poison_counters,
            toxic.unwrap_or(power as u32)
        );
        let lifelink = grant || c.name == "Venser, Corpse Puppet";
        assert_eq!(
            g.player(A).unwrap().life,
            if lifelink { 20 + power } else { 20 }
        );
    }
}

// Compare the compiled grant on a vanilla body with the same interaction
// on one that already has lifelink. Damage and actual life gain must coincide.
fn redundant(c: &Case, kind: &str) {
    use ironsmith::{Subtype, Target};
    for native in [false, true] {
        let mut g = game();
        let mut d = c.def.clone();
        let mut body = CardDefinitionBuilder::new(CardId::new(), "Bearer")
            .card_types(vec![CardType::Creature])
            .subtypes(vec![
                Subtype::Human,
                Subtype::Cleric,
                Subtype::Angel,
                Subtype::Pegasus,
                Subtype::Cat,
            ])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        if native {
            let target = if kind == "self" { &mut d } else { &mut body };
            target
                .abilities
                .push(Ability::static_ability(StaticAbility::lifelink()));
        }
        let spell = matches!(kind, "spell" | "team");
        let src = g.create_object_from_definition(
            &d,
            A,
            if spell {
                Zone::Stack
            } else {
                Zone::Battlefield
            },
        );
        let dealer = if kind == "self" {
            src
        } else {
            g.create_object_from_definition(&body, A, Zone::Battlefield)
        };
        match kind {
            "attach" => assert!(g.attach_object_to_target(src, AttachmentTarget::Object(dealer))),
            "self" | "activated" => {
                let index = usize::from(c.name == "Brightling");
                let effects = g
                    .current_abilities(src)
                    .unwrap()
                    .into_iter()
                    .filter_map(|a| match a.kind {
                        AbilityKind::Activated(x) => Some(x.effects),
                        _ => None,
                    })
                    .nth(index)
                    .expect("lifelink ability");
                let mut entry = StackEntry::ability(src, A, effects);
                if kind == "activated" {
                    entry.targets.push(Target::Object(dealer));
                }
                g.push_to_stack(entry);
                resolve_stack_entry(&mut g).unwrap();
            }
            "team" | "spell" => {
                let mut entry = StackEntry::new(src, A);
                if kind == "spell" {
                    entry.targets.push(Target::Object(dealer));
                }
                if c.name == "Azorius Charm" {
                    entry.chosen_modes = Some(vec![0]);
                }
                g.push_to_stack(entry);
                resolve_stack_entry(&mut g).unwrap();
            }
            "static" => {}
            _ => panic!("unknown grant"),
        }
        assert!(g.object_has_ability(dealer, &StaticAbility::lifelink()));
        let mut combat = CombatState::default();
        combat.attackers.push(AttackerInfo {
            creature: dealer,
            target: AttackTarget::Player(B),
        });
        let first = g.object_has_ability(dealer, &StaticAbility::first_strike());
        let power = g.calculated_power(dealer).unwrap();
        let events = execute_combat_damage_step(&mut g, &combat, first);
        assert!(power > 0);
        assert_eq!(events.len(), 1);
        assert_eq!(g.player(B).unwrap().life, 20 - power);
        assert_eq!(g.player(A).unwrap().life, 20 + power);
    }
}
