//! Snapshot attack, block, resolution and damage-step values separately.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget as At, AttackerDeclaration, CombatState, DecisionMaker, StackEntry,
    StaticAbility as S, Step, Target, TriggerQueue, Until,
    combat_state::{declare_blockers, is_attacking, is_blocking},
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::{BlockerDeclaration, SelectFirstDecisionMaker as First},
    decisions::context::{BooleanContext, TargetsContext},
    game_loop::{
        apply_attacker_declarations_with_dm, apply_multiplayer_blocker_declarations,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with,
    },
    object::AttachmentTarget,
};
const C: PlayerId = PlayerId(2);
const D: PlayerId = PlayerId(3);
fn table(team: bool) -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
    if team {
        g.enable_two_headed_giant(vec![vec![A, B], vec![C, D]])
            .unwrap();
    }
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 3;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn named(name: &str) -> CardDefinition {
    let route = name.to_ascii_lowercase().replace(",", "").replace(' ', "-");
    subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn place(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Zone::Battlefield);
    g.remove_summoning_sickness(x);
    x
}
fn unit() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(3, 4))
        .build()
}
fn body(g: &mut GameState, p: PlayerId) -> ObjectId {
    place(g, p, &unit())
}
fn grant(g: &mut GameState, x: ObjectId, s: S) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(
            src,
            A,
            EffectTarget::Specific(x),
            Modification::AddAbility(s),
        )
        .until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
struct Choose(bool, Option<ObjectId>);
impl DecisionMaker for Choose {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 && c.can_accept
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(t) = self.1 {
            assert!(c.requirements[0].legal_targets.contains(&Target::Object(t)));
            vec![Target::Object(t)]
        } else {
            First.decide_targets(g, c)
        }
    }
}
fn resolve(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(g, &mut Choose(yes, None))
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn entry(g: &GameState, s: ObjectId, activated: bool, n: usize, ts: Vec<Target>) -> StackEntry {
    let (i, es) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(a) if activated => Some((i, a.effects)),
            AbilityKind::Triggered(a) if !activated => Some((i, a.effects)),
            _ => None,
        })
        .nth(n)
        .expect("printed ability");
    let obj = g.object(s).unwrap();
    StackEntry::ability(s, g.current_controller(s).unwrap(), es)
        .with_ability_index(i)
        .with_source_info(obj.stable_id, obj.name.to_string())
        .with_targets(ts)
}
fn maze(g: &mut GameState, s: ObjectId, t: Target) {
    let len = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a.kind, AbilityKind::Activated(_)))
        .count();
    stage(g, s, true, len - 1, vec![t])
}
fn stage(g: &mut GameState, s: ObjectId, act: bool, n: usize, ts: Vec<Target>) {
    let e = entry(g, s, act, n, ts);
    g.push_to_stack(e);
    resolve(g, true);
}
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) {
    let s = g.create_object_from_definition(d, p, Zone::Stack);
    g.push_to_stack(StackEntry::new(s, p).with_targets(ts));
    resolve(g, true)
}
fn attack(g: &mut GameState, pairs: &[(ObjectId, At)]) -> Result<TriggerQueue, String> {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    g.refresh_continuous_state().unwrap();
    let mut co = CombatState::default();
    let mut q = TriggerQueue::new();
    let ds = pairs
        .iter()
        .map(|(x, t)| AttackerDeclaration {
            creature: *x,
            target: t.clone(),
        })
        .collect::<Vec<_>>();
    apply_attacker_declarations_with_dm(g, &mut co, &mut q, &ds, &mut Choose(true, None))
        .map_err(|e| format!("{e:?}"))?;
    g.combat = Some(co);
    g.refresh_continuous_state().unwrap();
    Ok(q)
}
fn start(g: &mut GameState, xs: &[ObjectId]) -> TriggerQueue {
    attack(
        g,
        &xs.iter().map(|&x| (x, At::Player(B))).collect::<Vec<_>>(),
    )
    .unwrap()
}
fn trig(g: &mut GameState, mut q: TriggerQueue, s: ObjectId, t: Option<ObjectId>, n: usize) {
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(g, &mut q, &mut Choose(true, t)).unwrap();
    assert_eq!(g.stack.len(), n);
}
fn legal(g: &GameState, ds: &[(ObjectId, ObjectId)]) -> bool {
    let mut h = g.clone();
    h.turn.step = Some(Step::DeclareBlockers);
    let mut co = h.combat.take().unwrap();
    h.combat = Some(co.clone());
    declare_blockers(&h, &mut co, ds.to_vec()).is_ok()
}
use ironsmith::{
    CardType as T, ChooseSpec, EffectContext, EffectExecutor, ManaCost, Subtype,
    combat_state::{get_attack_target, is_blocked},
    continuous::PtSublayer,
    decisions::context::{NumberContext, SelectObjectsContext, SelectOptionsContext},
    game_loop::{check_and_apply_sbas, try_drain_pending_trigger_events},
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn set(g: &mut GameState, x: ObjectId, p: i32, t: i32) {
    change(
        g,
        x,
        Modification::SetPowerToughness {
            power: p.into(),
            toughness: t.into(),
            sublayer: PtSublayer::Setting,
        },
    )
}
fn power(g: &GameState, x: ObjectId) -> i32 {
    g.current_power(x).unwrap()
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn block(g: &mut GameState, ds: &[(ObjectId, ObjectId)]) -> TriggerQueue {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut co = g.combat.take().unwrap();
    let mut q = TriggerQueue::new();
    let ds = ds
        .iter()
        .map(|&(blocker, blocking)| BlockerDeclaration { blocker, blocking })
        .collect::<Vec<_>>();
    apply_multiplayer_blocker_declarations(g, &mut co, &mut q, &ds).unwrap();
    g.combat = Some(co);
    g.refresh_continuous_state().unwrap();
    q
}
fn damage_step(g: &mut GameState, first: bool) -> TriggerQueue {
    g.turn.step = Some(Step::CombatDamage);
    let co = g.combat.clone().unwrap();
    let es = ironsmith::execute_combat_damage_step(g, &co, first);
    let mut q = TriggerQueue::new();
    ironsmith::queue_combat_damage_triggers(g, &es, &mut q);
    q
}
fn attach(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    g.refresh_continuous_state().unwrap();
}
fn leave(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, Zone::Exile).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn active(g: &GameState, x: ObjectId) -> bool {
    is_attacking(g.combat.as_ref().unwrap(), x)
}
fn sub(g: &mut GameState, p: PlayerId, t: Subtype) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Soldier")
        .card_types(vec![T::Creature])
        .subtypes(vec![t])
        .power_toughness(PowerToughness::fixed(3, 4))
        .build();
    place(g, p, &d)
}
fn sba(g: &mut GameState) {
    check_and_apply_sbas(g, &mut TriggerQueue::new()).unwrap();
}
fn resolve_all(g: &mut GameState) {
    while !g.stack.is_empty() {
        resolve(g, true)
    }
}
struct Mode(usize);
impl DecisionMaker for Mode {
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        3.clamp(c.min, c.max)
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if c.description.to_lowercase().contains("mode") {
            return vec![self.0];
        }
        if let Some(o) = c.options.iter().find(|o| {
            o.legal
                && (o.description.contains("Player 2")
                    || o.description == "C"
                    || o.description == "Attack C")
        }) {
            return vec![o.index];
        }
        First.decide_options(g, c)
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|a| a.legal)
            .take(c.max.unwrap_or(c.candidates.len()))
            .map(|a| a.id)
            .collect()
    }
}
fn dinosaur(c: &Case) {
    for mode in 0..=1 {
        if (mode == 1 && !matches!(c.id, 26373 | 26375)) || (mode == 0 && c.id == 26375) {
            continue;
        }
        let mut g = table(false);
        let s = place(&mut g, A, &c.def);
        let x = body(&mut g, A);
        let y = body(&mut g, A);
        let observer = place(&mut g, A, &named("Gleam of Battle"));
        let alone = matches!(c.id, 26374 | 26375);
        let ids = if alone { vec![s] } else { vec![s, x, y] };
        let mut q = start(&mut g, &ids);
        assert_eq!(
            q.entries.iter().filter(|e| e.source == observer).count(),
            if alone { 1 } else { 3 }
        );
        q.entries.retain(|e| e.source == s);
        assert_eq!(q.entries.len(), 1);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Mode(mode)).unwrap();
        assert_eq!(g.stack.len(), 1);
        if c.id == 26373 {
            leave(&mut g, y);
            set(&mut g, x, 7, 7);
        }
        resolve_stack_entry_with(&mut g, &mut Mode(mode))
            .unwrap()
            .expect_complete();
        g.refresh_continuous_state().unwrap();
        let ids = g
            .battlefield
            .iter()
            .copied()
            .filter(|&k| {
                g.current_has_subtype(
                    k,
                    if mode == 0 {
                        Subtype::Dinosaur
                    } else {
                        Subtype::Vampire
                    },
                ) && k != s
            })
            .collect::<Vec<_>>();
        if mode == 1 {
            assert_eq!(ids.len(), if alone { 0 } else { 1 });
            for id in ids {
                assert!(!active(&g, id) && g.object_has_ability(id, &S::lifelink()));
            }
            continue;
        }
        assert_eq!(ids.len(), 1);
        let z = ids[0];
        assert!(g.is_tapped(z) && active(&g, z));
        assert_eq!(
            power(&g, z),
            if alone {
                0
            } else if c.id == 26373 {
                7
            } else {
                3
            }
        );
        if c.id == 26376 {
            assert_eq!(
                get_attack_target(g.combat.as_ref().unwrap(), z),
                Some(&At::Player(C))
            );
        }
        assert!(!pending(&mut g).entries.iter().any(|e| e.source == observer));
        sba(&mut g);
        assert_eq!(g.battlefield.contains(&z), !alone);
    }
}
fn power_cases(c: &Case) {
    let mut g = game();
    if c.id == 62139 {
        let x = body(&mut g, A);
        let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let k = g.object(id).unwrap().stable_id;
        g.push_to_stack(StackEntry::new(id, A));
        resolve_stack_entry_with(&mut g, &mut Mode(0))
            .unwrap()
            .expect_complete();
        let s = g.find_object_by_stable_id(k).unwrap();
        // This choice belongs to the printed as-enters ability pair.
        let memory = g.numeric_choice_memory(s);
        assert_eq!(memory.len(), 1);
        assert_eq!(memory.values().next().unwrap().number, 3);
        // A creature that changed size and then left must use its final
        // characteristics, even though the original attacker qualified.
        for n in 0..=3 {
            let mut h = g.clone();
            if n == 0 {
                set(&mut h, x, 4, 4);
            }
            let q = start(&mut h, &[x]);
            trig(&mut h, q, s, None, usize::from(n != 0));
            if n != 0 {
                if n == 1 || n == 3 {
                    set(&mut h, x, 4, 4);
                }
                if n >= 2 {
                    leave(&mut h, x);
                }
                resolve(&mut h, true);
            }
            assert_eq!(
                h.player(B).unwrap().life,
                20 - if n == 2 { power(&h, s) } else { 0 }
            );
        }
        return;
    }
    let s = place(&mut g, A, &c.def);
    match c.id {
        511 => {
            let bomb = place(&mut g, A, &named("Raid Bombardment"));
            let other = body(&mut g, A);
            set(&mut g, other, 1, 2);
            assert_eq!(power(&g, s), 1);
            let q = start(&mut g, &[s, other]);
            assert_eq!(power(&g, s), 3);
            trig(&mut g, q, bomb, None, 1);
        }
        18440 | 18441 => {
            let mut d = CardDefinitionBuilder::new(CardId::new(), "Army")
                .card_types(vec![T::Creature])
                .subtypes(vec![Subtype::Zombie])
                .power_toughness(PowerToughness::fixed(5, 5))
                .build();
            d.card.is_token = true;
            let z = place(&mut g, A, &d);
            let gleam = place(&mut g, A, &named("Gleam of Battle"));
            for big in [false, true] {
                let mut h = g.clone();
                if big {
                    set(&mut h, z, 6, 6);
                }
                let q = start(&mut h, &[z]);
                assert_eq!(
                    q.entries.iter().filter(|e| e.source == s).count(),
                    usize::from(big)
                );
                if big {
                    trig(&mut h, q, s, None, 1);
                    set(&mut h, z, 3, 3);
                } else {
                    trig(&mut h, q, gleam, None, 1);
                }
                resolve(&mut h, true);
                assert_eq!(h.object_has_ability(z, &S::lifelink()), big);
                if !big {
                    assert_eq!(power(&h, z), 6);
                }
            }
        }
        28110 => {
            let x = body(&mut g, A);
            let y = place(&mut g, A, &named("Gleam of Battle"));
            let q = start(&mut g, &[s, x]);
            for boost in [false, true] {
                let mut h = g.clone();
                let mut q = q.clone();
                q.entries.retain(|e| e.source == if boost { y } else { s });
                put_triggers_on_stack_with_dm(&mut h, &mut q, &mut First).unwrap();
                resolve_all(&mut h);
                if boost {
                    stage(&mut h, s, false, 0, vec![]);
                }
                assert_eq!(h.object_has_ability(x, &S::trample()), boost);
            }
        }
        41202 => {
            let x = body(&mut g, A);
            set(&mut g, x, 3, 3);
            assert_eq!(
                (g.current_power(x), g.current_toughness(x)),
                (Some(3), Some(3))
            );
            let q = start(&mut g, &[x]);
            trig(&mut g, q, s, None, 1);
            set(&mut g, x, 2, 3);
            resolve(&mut g, true);
            assert!(g.object_has_ability(x, &S::trample()));
            set(&mut g, x, 1, 3);
            assert!(g.object_has_ability(x, &S::trample()));
        }
        58786 => {
            let x = body(&mut g, A);
            let y = body(&mut g, A);
            set(&mut g, y, 5, 5);
            let lands = (0..6)
                .map(|_| {
                    let id = place(&mut g, A, &named("Forest"));
                    g.tap(id);
                    id
                })
                .collect::<Vec<_>>();
            let q = start(&mut g, &[x, y]);
            trig(&mut g, q, s, None, 1);
            set(&mut g, y, 1, 1);
            leave(&mut g, y);
            set(&mut g, x, 2, 2);
            resolve_stack_entry_with(&mut g, &mut Mode(0))
                .unwrap()
                .expect_complete();
            assert_eq!(lands.iter().filter(|&&v| !g.is_tapped(v)).count(), 2);
        }
        65350 => {
            for equipped in [true, false] {
                let mut h = g.clone();
                let x = if equipped {
                    let x = body(&mut h, A);
                    attach(&mut h, s, x);
                    x
                } else {
                    s
                };
                let q = start(&mut h, &[x]);
                trig(&mut h, q, s, None, 1);
                for gone in [false, true] {
                    let mut k = h.clone();
                    set(&mut k, x, 7, 7);
                    if gone {
                        leave(&mut k, x);
                    }
                    resolve(&mut k, true);
                    assert_eq!(k.player(A).unwrap().mana_pool.green, 7);
                }
            }
        }
        73943 => {
            let x = sub(&mut g, A, Subtype::Phyrexian);
            let d = CardDefinitionBuilder::new(CardId::new(), "Relic")
                .card_types(vec![T::Artifact])
                .mana_cost(ManaCost::from_generic(5))
                .build();
            let y = g.create_object_from_definition(&d, A, Zone::Graveyard);
            let k = g.object(y).unwrap().stable_id;
            let q = start(&mut g, &[x]);
            trig(&mut g, q, s, Some(y), 1);
            for n in 0..4 {
                let mut h = g.clone();
                if n > 0 {
                    set(&mut h, x, 6, 6);
                }
                if n == 2 {
                    leave(&mut h, x);
                }
                if n == 3 {
                    change(
                        &mut h,
                        x,
                        Modification::RemoveSubtypes(vec![Subtype::Phyrexian]),
                    );
                }
                resolve(&mut h, true);
                let z = h.find_object_by_stable_id(k).unwrap();
                assert_eq!(h.battlefield.contains(&z), n > 0, "response branch {n}");
            }
        }
        _ => {
            set(&mut g, s, 2, 3);
            let large = body(&mut g, A);
            g.create_object_from_definition(&unit(), A, Zone::Library);
            let q = start(&mut g.clone(), &[s]);
            assert!(!q.entries.iter().any(|e| e.source == s));
            if c.id == 47229 {
                set(&mut g, s, 4, 4);
            } else {
                set(&mut g, large, 4, 4);
            }
            let p = power(&g, s);
            let q = start(&mut g, &[s]);
            trig(&mut g, q, s, None, 1);
            leave(&mut g, large);
            if c.id == 47230 {
                let mut h = g.clone();
                resolve(&mut h, true);
                assert_eq!(power(&h, s), p);
                let new = body(&mut g, A);
                set(&mut g, new, 4, 4);
            }
            resolve(&mut g, true);
            match c.id {
                13574 => {
                    assert!(g.object_has_ability(s, &S::menace()));
                    assert_eq!(power(&g, s), p + 1);
                }
                47229 | 47230 | 55090 => assert_eq!(power(&g, s), p + 2),
                52221 => assert_eq!(g.player(A).unwrap().life, 22),
                66662 => {
                    assert_eq!(g.player(A).unwrap().life, 19);
                    assert_eq!(g.player(A).unwrap().hand.len(), 1);
                }
                74272 => {
                    assert!(g.object_has_ability(s, &S::trample()));
                    assert_eq!(power(&g, s), p + 1);
                }
                75220 => assert_eq!(g.counter_count(s, PLUS), 1),
                _ => unreachable!(),
            }
        }
    }
}
fn static_attack(c: &Case) {
    let mut g = game();
    let s = place(&mut g, A, &c.def);
    let x = body(&mut g, A);
    match c.id {
        25585 => {
            for _ in 0..3 {
                place(&mut g, A, &named("Forest"));
            }
            place(&mut g, B, &named("Forest"));
            g.refresh_continuous_state().unwrap();
            assert_eq!(power(&g, s), 3);
            start(&mut g, &[s]);
            assert_eq!(power(&g, s), 1);
        }
        45639 | 60668 | 75405 => {
            let a = if c.id == 60668 { s } else { x };
            let boosted = |h: &GameState| match c.id {
                45639 => power(h, a) == 5,
                60668 => h.object_has_ability(a, &S::first_strike()),
                _ => h.object_has_ability(a, &S::lifelink()),
            };
            assert!(!boosted(&g));
            start(&mut g, &[a]);
            assert!(boosted(&g));
            if a != s {
                let mut h = g.clone();
                leave(&mut h, s);
                assert!(!boosted(&h));
            }
            let mut h = g.clone();
            let maze = place(&mut h, A, &named("Labyrinth of Skophos"));
            self::maze(&mut h, maze, Target::Object(a));
            assert!(!active(&h, a) && !boosted(&h));
            g.turn.phase = Phase::NextMain;
            g.turn.step = None;
            g.combat = None;
            g.refresh_continuous_state().unwrap();
            assert!(!boosted(&g));
        }
        56053 => {
            for yes in [false, true] {
                let mut h = g.clone();
                if yes {
                    change(&mut h, s, Modification::AddCardTypes(vec![T::Artifact]));
                }
                start(&mut h, &[s]);
                ironsmith::effects::DealDamageEffect::new(1, ChooseSpec::SpecificObject(s))
                    .execute(&mut h, &mut EffectContext::new_default(x, A))
                    .unwrap();
                assert_eq!(h.damage_on(s), if yes { 0 } else { 1 });
            }
        }
        _ => {
            if c.id == 60137 {
                g.create_object_from_definition(&unit(), A, Zone::Hand);
            }
            assert!(
                attack(&mut g.clone(), &[(s, At::Player(B))]).is_err(),
                "attack without enabler"
            );
            let mut aura = None;
            match c.id {
                8688 | 74247 => set(&mut g, x, 4, 4),
                18725 | 37931 => set(&mut g, s, 4, 4),
                36086 => set(&mut g, s, 5, 5),
                49104 => {
                    let y = place(&mut g, A, &named("Holy Strength"));
                    attach(&mut g, y, s);
                    aura = Some(y);
                }
                60137 => {
                    let id = g.player(A).unwrap().hand[0];
                    leave(&mut g, id);
                }
                67974 => {
                    g.add_counters(s, PLUS, 3).unwrap();
                }
                _ => unreachable!(),
            }
            start(&mut g, &[s]);
            match c.id {
                8688 | 74247 => leave(&mut g, x),
                49104 => leave(&mut g, aura.unwrap()),
                60137 => {
                    g.create_object_from_definition(&unit(), A, Zone::Hand);
                }
                67974 => {
                    g.remove_counters(s, PLUS, 3, None, None).unwrap();
                }
                _ => set(&mut g, s, 2, 2),
            }
            g.refresh_continuous_state().unwrap();
            assert!(active(&g, s));
        }
    }
}
fn menace(c: &Case) {
    let mut g = game();
    let b = body(&mut g, B);
    let d = body(&mut g, B);
    let x = match c.id {
        20738 | 59664 | 71127 | 54583 | 37830 => place(&mut g, A, &c.def),
        36601 => place(&mut g, A, &c.faces[1]),
        35776 => sub(&mut g, A, Subtype::Ninja),
        _ => body(&mut g, A),
    };
    let tx = Target::Object(x);
    match c.id {
        7057 => {
            let mut h = g.clone();
            spell(&mut h, &c.def, A, vec![Target::Object(b)]);
            assert!(!h.battlefield.contains(&b));
            assert!(h.object_has_ability(x, &S::menace()));
            return;
        }
        7532 | 23961 => {
            grant(&mut g, x, S::menace());
            let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let k = g.object(id).unwrap().stable_id;
            let mut e = StackEntry::new(id, A);
            if c.id == 7532 {
                let mut paid = ironsmith::OptionalCostsPaid::from_costs(&c.def.optional_costs);
                paid.pay_times(0, 1);
                g.object_mut(id).unwrap().optional_costs_paid = paid.clone();
                e.optional_costs_paid = paid;
            }
            g.push_to_stack(e);
            resolve(&mut g, true);
            let s = g.find_object_by_stable_id(k).unwrap();
            let q = pending(&mut g);
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
            assert!(g.object_has_ability(s, &S::menace()));
        }
        18598 => {
            grant(&mut g, x, S::menace());
            grant(&mut g, x, S::trample());
            for f in &c.faces {
                spell(&mut g, f, A, vec![]);
            }
            assert!(g.object_has_ability(x, &S::trample()));
        }
        20738 | 59664 | 71127 => {
            for _ in 0..2 {
                stage(&mut g, x, true, 0, vec![]);
            }
            if c.id == 20738 {
                for _ in 0..2 {
                    stage(&mut g, x, true, 1, vec![]);
                }
                assert!(g.object_has_ability(x, &S::deathtouch()));
            }
        }
        25380 => {
            grant(&mut g, x, S::menace());
            spell(&mut g, &c.def, A, vec![]);
        }
        33215 => {
            let s = place(&mut g, A, &c.def);
            let e = entry(&g, s, true, 0, vec![]).with_x(0);
            g.push_to_stack(e);
            resolve(&mut g, true);
            assert_eq!(power(&g, x), 3);
        }
        34581 => {
            let eq = place(&mut g, A, &named("Bonesplitter"));
            attach(&mut g, eq, x);
            let s = place(&mut g, A, &c.def);
            let q = start(&mut g, &[x]);
            trig(&mut g, q, s, Some(x), 1);
            let mut h = g.clone();
            leave(&mut h, eq);
            resolve(&mut h, true);
            assert!(!h.object_has_ability(x, &S::menace()));
            resolve(&mut g, true);
            leave(&mut g, eq);
        }
        35776 => {
            spell(&mut g, &c.def, A, vec![Target::Player(B)]);
            change(
                &mut g,
                x,
                Modification::RemoveSubtypes(vec![Subtype::Ninja]),
            );
            let y = sub(&mut g, A, Subtype::Rogue);
            assert!(!g.object_has_ability(y, &S::menace()));
        }
        36601 | 54583 => {
            let mut h = g.clone();
            start(&mut h, &[x]);
            assert!(legal(&h, &[(b, x)]) && !legal(&h, &[(b, x), (d, x)]));
            grant(&mut g, x, S::menace());
        }
        37830 => {
            let p = power(&g, x);
            stage(&mut g, x, true, 0, vec![]);
            assert_eq!(power(&g, x), p + 1);
            start(&mut g, &[x]);
            let q = block(&mut g, &[(b, x), (d, x)]);
            trig(&mut g, q, x, None, 1);
            resolve(&mut g, true);
            assert_ne!(g.battlefield.contains(&b), g.battlefield.contains(&d));
            return;
        }
        43496 => {
            let s = place(&mut g, A, &c.def);
            stage(&mut g, s, false, 0, vec![tx]);
            assert_eq!(power(&g, x), 3);
        }
        66010 => {
            let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
            super::myriad::fund(&mut g, "r");
            let cast = |h: &GameState| {
                ironsmith::compute_legal_actions(h,A).unwrap().into_iter().find(|a|matches!(a,ironsmith::LegalAction::CastSpell{spell_id,..} if *spell_id==id))
            };
            assert!(cast(&g).is_none());
            grant(&mut g, x, S::menace());
            let a = cast(&g).expect("discounted spell");
            super::myriad::act(&mut g, A, a, &mut Choose(true, Some(b))).unwrap();
            leave(&mut g, x);
            resolve(&mut g, true);
            assert_eq!(g.current_controller(b), Some(A));
            return;
        }
        _ => unreachable!(),
    }
    assert!(g.object_has_ability(x, &S::menace()));
    if g.combat.is_none() {
        start(&mut g, &[x]);
    }
    assert!(!legal(&g, &[(b, x)]));
    assert_eq!(
        legal(&g, &[(b, x), (d, x)]),
        !matches!(c.id, 25380 | 36601 | 54583)
    );
}
fn tap_case(c: &Case) {
    let mut g = game();
    let s = place(
        &mut g,
        if matches!(c.id, 32084 | 42522) { B } else { A },
        &c.def,
    );
    let x = if matches!(c.id, 34583 | 34584 | 41381 | 41383 | 32084 | 42522) {
        body(&mut g, A)
    } else {
        s
    };
    let b = body(&mut g, B);
    set(&mut g, b, 1, 15);
    if c.id == 42522 {
        let y = body(&mut g, A);
        start(&mut g, &[x, y]);
        g.tap(s);
        g.refresh_continuous_state().unwrap();
        assert!(active(&g, x) && active(&g, y));
        return;
    }
    if c.id == 38072 && g.counter_count(s, CounterType::Oil) == 0 {
        g.add_counters(s, CounterType::Oil, 2).unwrap();
    }
    let q = start(&mut g, &[x]);
    match c.id {
        38072 => {
            assert!(g.is_tapped(x));
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
            assert!(!g.is_tapped(x));
        }
        32084 => {
            g.tap(s);
            stage(&mut g, s, true, 0, vec![Target::Object(x)]);
            assert!(g.is_tapped(x));
        }
        2252 | 3736 | 73843 => {
            super::myriad::fund(&mut g, if c.id == 73843 { "0" } else { "2w" });
            let a = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(
                    |a| matches!(a,ironsmith::LegalAction::ActivateAbility{source,..}if *source==s),
                )
                .unwrap();
            super::myriad::act(&mut g, A, a, &mut Choose(true, Some(b))).unwrap();
            assert!(g.is_tapped(x));
            resolve(&mut g, true);
        }
        34583 | 34584 | 41381 | 41383 => {
            block(&mut g, &[(b, x)]);
            if matches!(c.id, 34583 | 41381) {
                g.untap(x);
            }
            g.tap(s);
            stage(&mut g, s, true, 0, vec![Target::Object(x)]);
            assert!(!g.is_tapped(x) && active(&g, x));
            damage_step(&mut g, false);
            assert_eq!((g.damage_on(x), g.damage_on(b)), (0, 0));
            return;
        }
        62561 | 41213 => {
            block(&mut g, &[(b, x)]);
            if c.id == 62561 {
                g.tap(x);
            }
            stage(&mut g, s, true, 0, vec![Target::Object(b)]);
            assert!(g.is_tapped(if c.id == 62561 { x } else { b }));
            assert!(active(&g, x) && is_blocking(g.combat.as_ref().unwrap(), b));
            let marked = g.damage_on(b);
            if c.id == 41213 {
                damage_step(&mut g, true);
            }
            damage_step(&mut g, false);
            assert_eq!(g.damage_on(x), 1);
            assert_eq!(g.damage_on(b), marked + power(&g, x) as u32);
            return;
        }
        _ => unreachable!(),
    }
    assert!(active(&g, x));
    block(&mut g, &[]);
    let p = power(&g, x);
    damage_step(&mut g, false);
    assert_eq!(g.player(B).unwrap().life, 20 - p);
}
fn trick(c: &Case) {
    let mut g = game();
    let b = body(&mut g, B);
    let x = match c.id {
        30647 | 49301 | 51892 => place(&mut g, A, &c.def),
        47937 => place(&mut g, A, &named("Merfolk of the Pearl Trident")),
        _ => body(&mut g, A),
    };
    let s = if matches!(c.id, 30647 | 49301 | 51892) {
        x
    } else if matches!(c.id, 16904 | 17718 | 76489) {
        g.new_object_id()
    } else {
        place(&mut g, A, &c.def)
    };
    if c.id == 3553 {
        attach(&mut g, s, x);
    }
    if c.id == 30647 {
        grant(&mut g, b, S::reach());
    }
    let q = start(&mut g, &[x]);
    if matches!(c.id, 3553 | 27159 | 30647) {
        let orig = power(&g, x);
        trig(&mut g, q, s, None, 1);
        resolve(&mut g, true);
        assert_eq!(g.counter_count(x, PLUS), 1);
        assert_eq!(power(&g, x), orig + 1);
        block(&mut g, &[]);
        damage_step(&mut g, false);
        assert_eq!(g.player(B).unwrap().life, 19 - orig);
        return;
    }
    let mut ds = vec![(b, x)];
    if matches!(c.id, 49301 | 51892) {
        ds.push((body(&mut g, B), x));
    }
    let q = block(&mut g, &ds);
    let tb = Target::Object(b);
    let tx = Target::Object(x);
    match c.id {
        3368 | 31457 | 60249 => stage(&mut g, s, false, usize::from(c.id == 31457), vec![tb]),
        14558 | 28536 | 45746 => {
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
            assert!(!active(&g, x) && !g.battlefield.contains(&x));
            if c.id == 45746 {
                assert_eq!(g.exile.len(), 1);
            } else {
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
            }
            damage_step(&mut g, false);
            assert_eq!(g.damage_on(b), 0);
            return;
        }
        16904 => {
            for st in [Step::DeclareBlockers, Step::CombatDamage, Step::EndCombat] {
                let mut h = g.clone();
                if st != Step::DeclareBlockers {
                    damage_step(&mut h, false);
                }
                h.turn.step = Some(st);
                spell(&mut h, &c.def, A, vec![tb]);
                assert!(!h.battlefield.contains(&b));
                assert_eq!(
                    h.damage_on(x),
                    if st == Step::DeclareBlockers { 0 } else { 3 }
                );
            }
            return;
        }
        17718 => {
            let aura = place(&mut g, B, &c.def);
            attach(&mut g, aura, x);
        }
        37832 | 37833 => {
            if c.id == 37832 {
                assert!(g.is_tapped(x));
                maze(&mut g, s, tx);
                assert!(!active(&g, x) && g.is_tapped(x));
            } else {
                maze(&mut g, s, tb);
                assert!(
                    !is_blocking(g.combat.as_ref().unwrap(), b)
                        && is_blocked(g.combat.as_ref().unwrap(), x)
                );
            }
            damage_step(&mut g, false);
            assert_eq!(g.player(B).unwrap().life, 20);
            assert_eq!(g.damage_on(b), 0);
            return;
        }
        47937 | 76716 => {
            stage(&mut g, s, c.id == 47937, 0, vec![tx]);
            assert!(g.object_has_ability(x, &S::flying()));
        }
        49301 => {
            trig(&mut g, q, s, None, 1);
            leave(&mut g, x);
            resolve(&mut g, true);
            for (z, _) in ds {
                assert_eq!(power(&g, z), 2);
            }
            return;
        }
        51892 => {
            let p = power(&g, x);
            leave(&mut g, ds[1].0);
            assert_eq!(power(&g, x), p + 2);
        }
        59231 => {
            let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let k = g.object(id).unwrap().stable_id;
            g.push_to_stack(StackEntry::new(id, A));
            resolve(&mut g, true);
            let source = g.find_object_by_stable_id(k).unwrap();
            let q = pending(&mut g);
            trig(&mut g, q, source, Some(x), 1);
            resolve(&mut g, true);
            assert!(g.object_has_ability(x, &S::shroud()));
        }
        76489 => {
            let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let mut e = StackEntry::new(id, A).with_targets(vec![tx]);
            e.chosen_modes = Some(vec![1]);
            g.push_to_stack(e);
            resolve(&mut g, true);
            assert_eq!(power(&g, x), 4);
        }
        _ => unreachable!(),
    }
    let co = g.combat.as_ref().unwrap();
    assert!(active(&g, x) && is_blocking(co, b) && is_blocked(co, x));
    damage_step(&mut g, false);
    assert_eq!(g.player(B).unwrap().life, 20);
    assert_eq!(g.damage_on(x), 3);
}
fn damage(c: &Case) {
    let mut g = game();
    let s = place(
        &mut g,
        if matches!(c.id, 16958 | 43129 | 57728) {
            B
        } else {
            A
        },
        if c.id == 36587 { &c.faces[1] } else { &c.def },
    );
    let x = if matches!(c.id, 9156 | 11012 | 36587 | 36588 | 60696) {
        s
    } else {
        body(&mut g, A)
    };
    let b = if matches!(c.id, 16958 | 43129 | 57728) {
        s
    } else if c.id == 75832 {
        sub(&mut g, B, Subtype::Vampire)
    } else {
        body(&mut g, B)
    };
    match c.id {
        16958 | 43129 | 57728 => {
            grant(&mut g, x, S::trample());
            let t = g.current_toughness(b).unwrap();
            set(&mut g, x, t + 2, 15);
        }
        11012 => set(&mut g, b, 1, 2),
        60696 => set(&mut g, b, 2, 1),
        65933 => {
            set(&mut g, x, 5, 6);
            spell(&mut g, &c.def, A, vec![Target::Object(x)]);
        }
        75832 => attach(&mut g, s, x),
        _ => (),
    }
    start(&mut g, &[x]);
    if matches!(c.id, 36587 | 36588) {
        let d = body(&mut g, B);
        let q = block(&mut g, &[(b, x), (d, x)]);
        trig(&mut g, q, s, None, 2);
        resolve_all(&mut g);
        for id in [b, d] {
            assert_eq!(g.damage_on(id), if c.id == 36587 { 2 } else { 1 });
        }
        assert_eq!(g.damage_on(x), 0);
        return;
    }
    let q = block(&mut g, &[(b, x)]);
    match c.id {
        9156 => {
            leave(&mut g, b);
            assert!(is_blocked(g.combat.as_ref().unwrap(), x));
            damage_step(&mut g, false);
            assert_eq!(g.player(B).unwrap().life, 20);
        }
        11012 => {
            let p = power(&g, x);
            damage_step(&mut g, false);
            assert_eq!(g.damage_on(b), 2);
            assert_eq!(g.player(B).unwrap().life, 20 - 2 * (p - 2));
        }
        16958 | 57728 | 43129 => {
            let mut q = damage_step(&mut g, false);
            assert_eq!(g.player(B).unwrap().life, 18);
            if c.id == 43129 {
                assert_eq!(g.damage_on(b), 1);
                q.entries.extend(pending(&mut g).entries);
                trig(&mut g, q, s, None, 1);
                resolve(&mut g, true);
                assert_eq!(g.player(A).unwrap().life, 19);
            } else {
                assert_eq!(g.damage_on(b), 0);
            }
        }
        60696 | 75832 => {
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
            sba(&mut g);
            assert!(!g.battlefield.contains(&b));
            damage_step(&mut g, false);
            assert_eq!(g.damage_on(x), 0);
        }
        65933 => {
            damage_step(&mut g, true);
            sba(&mut g);
            assert!(!g.battlefield.contains(&b));
            assert_eq!(g.player(B).unwrap().life, 19);
            damage_step(&mut g, false);
            assert_eq!(g.player(B).unwrap().life, 14);
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "dinosaur" => dinosaur(c),
        "power" => power_cases(c),
        "static_attack" => static_attack(c),
        "menace" => menace(c),
        "tap" => tap_case(c),
        "trick" => trick(c),
        "damage" => damage(c),
        _ => unreachable!(),
    }
}
