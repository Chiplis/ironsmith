//! Individual control and timing scenarios from Scriv through Selvala.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget as At, AttackerDeclaration, CombatState, DecisionMaker, StackEntry,
    StaticAbility as S, Step, Target, TriggerQueue, Until,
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
use ironsmith::{
    CardType as T, ChooseSpec, Effect, Subtype,
    continuous::PtSublayer,
    decisions::context::SelectObjectsContext,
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
    try_drain_pending_trigger_events(g, &mut q).unwrap();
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
fn table() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 3;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn deal(g: &mut GameState, x: ObjectId, t: ChooseSpec, n: i32) -> TriggerQueue {
    let p = g.current_controller(x).unwrap();
    g.push_to_stack(StackEntry::ability(x, p, vec![Effect::deal_damage(n, t)]));
    resolve(g, true);
    pending(g)
}
fn fill(g: &mut GameState, p: PlayerId, z: Zone, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&unit(), p, z);
    }
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn count(q: &TriggerQueue, x: ObjectId) -> usize {
    q.entries.iter().filter(|e| e.source == x).count()
}
fn pw(g: &mut GameState, p: PlayerId, l: u32) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Walker")
        .card_types(vec![T::Planeswalker])
        .loyalty(l)
        .build();
    let x = place(g, p, &d);
    assert_eq!(g.counter_count(x, CounterType::Loyalty), l);
    x
}
fn combat(g: &mut GameState, x: ObjectId, b: Option<ObjectId>, first: bool) -> TriggerQueue {
    start(g, &[x]);
    block(g, &b.into_iter().map(|b| (b, x)).collect::<Vec<_>>());
    damage_step(g, first)
}
use super::myriad::{act, fund};
use ironsmith::{
    Color, LegalAction,
    ability::ProtectionFrom,
    decisions::context::{ColorsContext, NumberContext, OrderContext, SelectOptionsContext},
};
#[derive(Default)]
struct Picks {
    prefer: Option<ObjectId>,
    order: Vec<ObjectId>,
    both: bool,
}
impl DecisionMaker for Picks {
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        First.decide_targets(g, c)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut ids = c
            .candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .collect::<Vec<_>>();
        ids.sort_by_key(|&i| Some(i) != self.prefer);
        ids.truncate(c.max.unwrap_or(ids.len()));
        ids
    }
    fn decide_order(&mut self, _: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        assert_eq!(c.player, A);
        self.order = c.items.iter().rev().map(|v| v.0).collect();
        self.order.clone()
    }
    fn decide_colors(&mut self, _: &GameState, c: &ColorsContext) -> Vec<Color> {
        vec![Color::Red, Color::Green][..c.count as usize].to_vec()
    }
    fn decide_number(&mut self, _: &GameState, _: &NumberContext) -> u32 {
        5
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if c.ballot.is_some() {
            return vec![usize::from(c.player == C)];
        }
        if self.both && c.max == 2 && c.options.len() == 2 {
            return vec![0, 1];
        }
        First.decide_options(g, c)
    }
}
fn execute(g: &mut GameState, dm: &mut Picks) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn cast(g: &mut GameState, d: &CardDefinition) {
    let x = g.create_object_from_definition(d, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(x, A));
}
fn action(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| match a {
            LegalAction::ActivateAbility { source, .. }
            | LegalAction::ActivateManaAbility { source, .. } => *source == x,
            LegalAction::CastSpell { spell_id, .. } => *spell_id == x,
            LegalAction::PlayLand { land_id } => *land_id == x,
            _ => false,
        })
}
fn step(g: &mut GameState, up: bool) -> TriggerQueue {
    g.turn.phase = if up { Phase::Beginning } else { Phase::Ending };
    g.turn.step = Some(if up { Step::Upkeep } else { Step::End });
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn scroll(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        match c.id {
            56883 => {
                let s = place(&mut g, A, &c.def);
                let x = body(&mut g, B);
                if alt {
                    grant(
                        &mut g,
                        x,
                        S::protection(ProtectionFrom::CardType(T::Enchantment)),
                    )
                }
                let q = start(&mut g, &[s]);
                trig(&mut g, q, s, Some(x), 1);
                resolve(&mut g, true);
                assert_eq!(g.battlefield.len(), if alt { 2 } else { 3 });
                if !alt {
                    assert!(
                        g.battlefield
                            .iter()
                            .any(|&i| g.object(i).unwrap().attached_to
                                == Some(AttachmentTarget::Object(x)))
                    )
                }
            }
            56885 => {
                let s = place(&mut g, A, &c.def);
                fill(&mut g, A, Zone::Library, 2);
                let q = combat(&mut g, s, None, false);
                trig(&mut g, q, s, None, 1);
                resolve(&mut g, alt);
                assert_eq!(hand(&g, A), 1)
            }
            56887 | 56888 => {
                let s = place(&mut g, A, &c.def);
                let angel = c.id == 56887;
                let ty = if angel {
                    Subtype::Angel
                } else {
                    Subtype::Demon
                };
                let old = alt.then(|| sub(&mut g, A, ty));
                fill(&mut g, A, Zone::Library, 1);
                fill(&mut g, B, Zone::Hand, 1);
                fund(&mut g, "1");
                let a = action(&g, s).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                assert!(!g.battlefield.contains(&s));
                if let Some(x) = old {
                    leave(&mut g, x)
                } else {
                    sub(&mut g, A, ty);
                }
                resolve(&mut g, true);
                if angel {
                    assert_eq!((hand(&g, A), life(&g, A)), (1, if alt { 20 } else { 25 }))
                } else {
                    assert_eq!((hand(&g, B), life(&g, B)), (0, if alt { 20 } else { 17 }))
                }
            }
            56892 | 56894 => {
                let s = place(&mut g, A, &c.def);
                let x = place(&mut g, B, &named("Bonesplitter"));
                let e = entry(&g, s, false, 0, vec![Target::Object(x)]);
                g.push_to_stack(e);
                if alt {
                    if c.id == 56892 {
                        leave(&mut g, s)
                    } else {
                        grant(&mut g, x, S::shroud())
                    }
                }
                resolve(&mut g, true);
                assert_eq!(g.current_controller(x), Some(if alt { B } else { A }));
                assert_eq!(g.ring_temptations(A), u32::from(!alt || c.id == 56892));
            }
            56909 | 56910 => {
                let b = body(&mut g, B);
                let y = body(&mut g, B);
                set(&mut g, y, 5, 5);
                cast(&mut g, &c.def);
                assert!(g.stack.last().unwrap().targets.is_empty());
                if alt {
                    let x = body(&mut g, A);
                    grant(&mut g, x, S::shroud());
                    grant(&mut g, b, S::shroud());
                }
                execute(&mut g, &mut Picks::default());
                assert!(g.battlefield.contains(&b));
                assert_eq!(g.battlefield.contains(&y), !alt);
                assert_eq!(g.battlefield.len(), 2);
            }
            56988 => {
                let mut g = table();
                let s = place(&mut g, A, &c.def);
                g.create_object_from_definition(&named("Grizzly Bears"), B, Zone::Hand);
                g.create_object_from_definition(
                    &named(if alt { "Opt" } else { "Grizzly Bears" }),
                    C,
                    Zone::Hand,
                );
                let q = combat(&mut g, s, None, false);
                let n = life(&g, B);
                trig(&mut g, q, s, None, 1);
                resolve(&mut g, true);
                assert_eq!((hand(&g, B), hand(&g, C)), (0, 0));
                assert_eq!(
                    (life(&g, B), life(&g, C)),
                    (n - 2, if alt { 20 } else { 18 })
                );
            }
            56990 => {
                let s = place(&mut g, A, &c.def);
                let x = body(&mut g, A);
                attach(&mut g, s, x);
                let b = if alt {
                    let y = place(&mut g, B, &named("Bonesplitter"));
                    change(&mut g, y, Modification::AddCardTypes(vec![T::Creature]));
                    set(&mut g, y, 1, 1);
                    y
                } else {
                    body(&mut g, B)
                };
                let key = g.object(b).unwrap().stable_id;
                let mut q = deal(&mut g, x, ChooseSpec::SpecificObject(b), 5);
                check_and_apply_sbas(&mut g, &mut q).unwrap();
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                trig(&mut g, q, s, None, 1);
                resolve(&mut g, true);
                let y = g.find_object_by_stable_id(key).unwrap();
                assert_eq!(g.current_controller(y), Some(A));
                assert_eq!(
                    g.object(s).unwrap().attached_to,
                    Some(AttachmentTarget::Object(if alt { x } else { y }))
                );
            }
            _ => unreachable!(),
        }
    }
}
fn seal(c: &Case) {
    let mut g = game();
    match c.id {
        57070 => {
            let s = place(&mut g, A, &c.def);
            let x = body(&mut g, B);
            let key = g.object(x).unwrap().stable_id;
            stage(&mut g, s, false, 0, vec![Target::Object(x)]);
            let get = |g: &GameState| {
                g.object(g.find_object_by_stable_id(key).unwrap())
                    .unwrap()
                    .zone
            };
            assert_eq!(get(&g), Zone::Exile);
            spell(&mut g, &named("Disenchant"), A, vec![Target::Object(s)]);
            assert_eq!(get(&g), Zone::Battlefield);
            assert!(g.stack.is_empty())
        }
        57072 => {
            for (a, b) in [(T::Artifact, T::Enchantment), (T::Enchantment, T::Artifact)] {
                let s = place(&mut g, A, &c.def);
                let x = body(&mut g, B);
                change(&mut g, x, Modification::AddCardTypes(vec![a]));
                let ac = action(&g, s).unwrap();
                act(&mut g, A, ac, &mut Choose(true, Some(x))).unwrap();
                change(&mut g, x, Modification::RemoveCardTypes(vec![a]));
                change(&mut g, x, Modification::AddCardTypes(vec![b]));
                resolve(&mut g, true);
                assert!(!g.battlefield.contains(&x));
            }
        }
        57075 => {
            use ironsmith::{ManaCost, ManaSymbol::*};
            cast(&mut g, &c.def);
            let mut dm = Picks::default();
            execute(&mut g, &mut dm);
            let d = CardDefinitionBuilder::new(CardId::new(), "Variable")
                .card_types(vec![T::Creature])
                .mana_cost(ManaCost::from_symbols(vec![X, Red, Green]))
                .power_toughness(PowerToughness::fixed(1, 1))
                .build();
            let x = g.create_object_from_definition(&d, A, Zone::Hand);
            fund(&mut g, "3rg");
            let ac = action(&g, x).unwrap();
            act(&mut g, A, ac, &mut dm).unwrap();
            assert_eq!(g.stack.last().unwrap().x_value, Some(5));
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        }
        57081 => {
            fill(&mut g, B, Zone::Library, 3);
            let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(
                StackEntry::new(x, A)
                    .with_x(3)
                    .with_targets(vec![Target::Player(B)]),
            );
            let mut dm = Picks::default();
            execute(&mut g, &mut dm);
            assert_eq!(dm.order.len(), 2);
            assert_eq!(
                g.player(B)
                    .unwrap()
                    .library
                    .iter()
                    .rev()
                    .copied()
                    .collect::<Vec<_>>(),
                dm.order
            );
        }
        _ => unreachable!(),
    }
}
fn city(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let land = c.id != 57117 || alt;
        let d = named(if land { "Forest" } else { "Opt" });
        let s = place(&mut g, A, &c.def);
        for _ in 0..if c.id == 57116 { 1 } else { 5 } {
            g.create_object_from_definition(&d, A, Zone::Library);
        }
        stage(&mut g, s, false, 0, vec![]);
        assert!(g.player(A).unwrap().library.is_empty());
        let x = g.create_object_from_definition(&d, A, Zone::Hand);
        fund(&mut g, "u");
        let ac = action(&g, x).unwrap();
        act(&mut g, A, ac, &mut Choose(true, None)).unwrap();
        let mut q = pending(&mut g);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        assert_eq!(g.stack.len(), if land { 1 } else { 2 });
        if c.id == 57116 && alt {
            leave(&mut g, s)
        }
        execute(&mut g, &mut Picks::default());
        if c.id == 57116 {
            if !alt {
                assert_eq!(hand(&g, A), 1);
                assert!(!g.battlefield.contains(&s));
            }
            assert_eq!(g.turn_store.extra_turns.len(), usize::from(!alt));
            assert!(!g.battlefield.contains(&s));
        } else {
            assert_eq!(hand(&g, A), 1);
            assert!(g.battlefield.contains(&s));
        }
    }
}
fn token(g: &mut GameState, mut d: CardDefinition) -> ObjectId {
    d.card.is_token = true;
    place(g, A, &d)
}
fn season(c: &Case) {
    let mut g = game();
    match c.id {
        57196 | 57197 => {
            let s = place(&mut g, B, &c.def);
            let x = body(&mut g, A);
            let y = body(&mut g, A);
            grant(&mut g, x, S::vigilance());
            let sick = g.create_object_from_definition(&unit(), A, Zone::Battlefield);
            g.set_summoning_sick(sick);
            g.create_object_from_definition(&named("Crimson Wisps"), A, Zone::Hand);
            fund(&mut g, "r");
            start(&mut g, &[x]);
            block(&mut g, &[]);
            damage_step(&mut g, false);
            g.combat = None;
            let q = step(&mut g, false);
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
            assert!(g.battlefield.contains(&sick), "summoning sick creature");
            assert!(g.battlefield.contains(&x), "vigilant attacker");
            assert!(!g.battlefield.contains(&y));
        }
        57212 => {
            let s = place(&mut g, A, &c.def);
            let x = token(&mut g, unit());
            let n = power(&g, s);
            let q = start(&mut g, &[s]);
            trig(&mut g, q, s, None, 1);
            leave(&mut g, x);
            resolve(&mut g, true);
            assert_eq!(power(&g, s), n + 2)
        }
        57216 => {
            cast(&mut g, &c.def);
            assert!(g.stack[0].targets.is_empty());
            fill(&mut g, A, Zone::Graveyard, 1);
            execute(&mut g, &mut Picks::default());
            assert_eq!(hand(&g, A), 1);
        }
        57222 => {
            let s = place(&mut g, A, &c.def);
            g.player_mut(A).unwrap().life = 5;
            let q = step(&mut g, true);
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, false);
            assert_eq!(g.turn_store.extra_turns.len(), 1);
            assert!(!g.battlefield.contains(&s))
        }
        57229 | 57230 => {
            let x = token(&mut g, unit());
            let y = token(&mut g, named("Bonesplitter"));
            g.tap(x);
            set(&mut g, x, 7, 7);
            g.add_counters(x, PLUS, 2).unwrap();
            attach(&mut g, y, x);
            spell(&mut g, &c.def, A, vec![]);
            assert_eq!(g.battlefield.len(), 4);
            for &i in &g.battlefield {
                if i != x && i != y {
                    let o = g.object(i).unwrap();
                    if o.name.as_str() == "Witness" {
                        assert_eq!(power(&g, i), 3);
                        assert_eq!(g.counter_count(i, PLUS), 0);
                        assert!(!g.is_tapped(i))
                    } else {
                        assert_eq!(o.name.as_str(), "Bonesplitter");
                        assert!(o.attached_to.is_none())
                    }
                }
            }
        }
        _ => unreachable!(),
    }
}
fn see(c: &Case) {
    let mut g = game();
    match c.id {
        57335 => {
            let x = g.create_object_from_definition(&named("Forest"), A, Zone::Hand);
            let key = g.object(x).unwrap().stable_id;
            fill(&mut g, A, Zone::Library, 2);
            cast(&mut g, &c.def);
            execute(
                &mut g,
                &mut Picks {
                    prefer: Some(x),
                    ..Default::default()
                },
            );
            assert_eq!(hand(&g, A), 2);
            assert_eq!(
                g.player(A).unwrap().library.as_slice(),
                &[g.find_object_by_stable_id(key).unwrap()]
            );
        }
        57346 | 57350 => {
            let mut g = table();
            let y = body(&mut g, A);
            let b = g.create_object_from_definition(&unit(), B, Zone::Stack);
            g.push_to_stack(StackEntry::new(b, B));
            fill(&mut g, B, Zone::Graveyard, 8);
            let x = g.create_object_from_definition(&c.def, A, Zone::Hand);
            fund(&mut g, "2uu");
            let ac = action(&g, x).unwrap();
            act(
                &mut g,
                A,
                ac,
                &mut Picks {
                    both: true,
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(g.stack.last().unwrap().targets.len(), 2);
            if c.id == 57346 {
                for i in g.player(B).unwrap().graveyard.clone() {
                    leave(&mut g, i)
                }
            }
            resolve(&mut g, true);
            assert_eq!(g.stack.len(), 2);
            assert!(g.battlefield.contains(&y));
            assert_eq!(g.battlefield.len(), 2);
        }
        57351 => {
            for attacked in [false, true] {
                let mut g = game();
                let s = place(&mut g, A, &c.def);
                let x = body(&mut g, A);
                attach(&mut g, s, x);
                let y = body(&mut g, A);
                if attacked {
                    start(&mut g, &[y]);
                    g.combat = None
                }
                let q = step(&mut g, false);
                trig(&mut g, q, s, None, usize::from(!attacked));
                resolve_all(&mut g);
                assert_eq!(g.battlefield.contains(&s), attacked)
            }
        }
        57354 | 57358 => {
            for ferocious in [false, true] {
                let mut g = game();
                let x = body(&mut g, A);
                if ferocious {
                    set(&mut g, x, 4, 4)
                }
                for _ in 0..6 {
                    g.create_object_from_definition(&named("Forest"), A, Zone::Library);
                }
                // An initial fatty cannot turn ferocious on. A Warden entering alongside it sees it.
                for name in ["Soul Warden", "Woolly Loxodon"] {
                    g.create_object_from_definition(&named(name), A, Zone::Library);
                }
                cast(&mut g, &c.def);
                let top = *g.player(A).unwrap().library.last().unwrap();
                execute(
                    &mut g,
                    &mut Picks {
                        prefer: Some(top),
                        ..Default::default()
                    },
                );
                assert_eq!(g.battlefield.len(), 2 + usize::from(ferocious));
                assert!(g.battlefield.iter().any(|&y| power(&g, y) == 6));
                let q = pending(&mut g);
                assert_eq!(q.entries.len(), usize::from(ferocious));
            }
        }
        57359 => {
            let s = place(&mut g, A, &c.def);
            fill(&mut g, A, Zone::Graveyard, 1);
            g.move_object_by_effect(s, Zone::Graveyard).unwrap();
            let q = pending(&mut g);
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
            let x = g.battlefield[0];
            assert_eq!(power(&g, x), 2);
            fill(&mut g, A, Zone::Graveyard, 2);
            g.refresh_continuous_state().unwrap();
            assert_eq!((power(&g, x), g.current_toughness(x)), (2, Some(2)));
        }
        57374 => {
            let s = place(&mut g, A, &c.def);
            let ac = action(&g, s).unwrap();
            act(&mut g, A, ac, &mut Choose(true, Some(s))).unwrap();
            assert!(g.is_tapped(s));
            resolve(&mut g, true);
            assert!(!g.is_tapped(s))
        }
        _ => unreachable!(),
    }
}
fn seize(c: &Case) {
    let mut g = game();
    match c.id {
        57413 => {
            let s = place(&mut g, A, &c.def);
            let x = g.create_object_from_definition(&named("Mind Spring"), A, Zone::Graveyard);
            let q = combat(&mut g, s, None, false);
            trig(&mut g, q, s, Some(x), 1);
            resolve(&mut g, true);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].x_value.unwrap_or(0), 0);
            resolve(&mut g, true);
            assert_eq!(hand(&g, A), 0)
        }
        57421 | 57422 => {
            for p in [A, C] {
                let mut g = table();
                let s = place(&mut g, p, &c.def);
                let x = body(&mut g, A);
                let b = body(&mut g, B);
                let y = body(&mut g, B);
                start(&mut g, &[x]);
                let q = block(&mut g, &[(b, x), (y, x)]);
                trig(&mut g, q, s, None, 1);
                leave(&mut g, b);
                resolve(&mut g, true);
                assert!(g.object_has_ability(x, &S::deathtouch()))
            }
        }
        57428 => {
            for main in [true, false] {
                let mut g = game();
                g.turn.active_player = B;
                if !main {
                    g.turn.phase = Phase::Beginning;
                    g.turn.step = Some(Step::Upkeep)
                }
                let x = body(&mut g, B);
                g.tap(x);
                spell(&mut g, &c.def, A, vec![Target::Object(x)]);
                assert!(!g.is_tapped(x));
                assert_eq!(g.turn.active_player, B);
                assert_eq!(
                    g.turn_store.additional_phases.first(),
                    main.then_some(&Phase::Combat)
                );
                assert_eq!(
                    g.turn_store.additional_phases.len(),
                    if main { 2 } else { 0 }
                )
            }
        }
        57443 => {
            let x = body(&mut g, B);
            let y = body(&mut g, B);
            spell(&mut g, &c.def, A, vec![Target::Object(x)]);
            let mut q = pending(&mut g);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Choose(true, Some(y))).unwrap();
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g, true);
            assert_eq!(g.battlefield.len(), 2);
            g.move_object_by_effect(y, Zone::Graveyard).unwrap();
            let mut q = pending(&mut g);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            resolve_all(&mut g);
            assert_eq!(g.battlefield.len(), 1);
        }
        57446 | 57448 => {
            spell(&mut g, &c.def, A, vec![]);
            sba(&mut g);
            let x = g.battlefield[0];
            assert_eq!((power(&g, x), g.current_toughness(x)), (1, Some(1)));
            if c.id == 57448 {
                let z = g.player(A).unwrap().graveyard[0];
                fund(&mut g, "6r");
                let ac = action(&g, z).unwrap();
                act(&mut g, A, ac, &mut First).unwrap();
                assert_eq!(g.stack.len(), 1);
                sba(&mut g);
                assert!(!g.battlefield.contains(&x))
            }
        }
        _ => unreachable!(),
    }
}
fn selvala(c: &Case) {
    let mut g = game();
    match c.id {
        57470 => {
            for name in ["Youthful Knight", "Storm Crow"] {
                let mut g = game();
                fill(&mut g, A, Zone::Library, 5);
                g.create_object_from_definition(&named(name), A, Zone::Library);
                g.create_object_from_definition(&named("Razorfoot Griffin"), A, Zone::Library);
                cast(&mut g, &c.def);
                execute(&mut g, &mut Picks::default());
                assert_eq!((hand(&g, A), g.battlefield.len()), (1, 1));
            }
        }
        57478 => {
            let s = place(&mut g, A, &c.def);
            fund(&mut g, "2g");
            g.create_object_from_definition(&named("Opt"), B, Zone::Graveyard);
            assert!(action(&g, s).is_none());
            fill(&mut g, B, Zone::Graveyard, 1);
            assert!(action(&g, s).is_some());
        }
        57508 => {
            let s = place(&mut g, A, &c.def);
            g.player_mut(B).unwrap().life = 7;
            let x = g.create_object_from_definition(&named("Serra Avatar"), B, Zone::Graveyard);
            stage(&mut g, s, true, 0, vec![Target::Object(x)]);
            assert_eq!(g.damage_on(s), 7)
        }
        57513 => {
            let x = body(&mut g, A);
            let y = pw(&mut g, B, 4);
            let card = g.create_object_from_definition(&c.faces[1], A, Zone::Stack);
            g.push_to_stack(StackEntry::new(card, A));
            execute(
                &mut g,
                &mut Picks {
                    prefer: Some(x),
                    ..Default::default()
                },
            );
            assert_eq!(g.battlefield.len(), 1);
            assert!(g.battlefield.contains(&x) || g.battlefield.contains(&y))
        }
        57529 | 57534 => {
            let mut g = table();
            for _ in 0..2 {
                g.create_object_from_definition(&named("Soul Warden"), A, Zone::Library);
            }
            fill(&mut g, A, Zone::Hand, 1);
            let other = place(&mut g, B, &named("Soul Warden"));
            cast(&mut g, &c.def);
            execute(&mut g, &mut Picks::default());
            assert_eq!(g.battlefield.len(), 4);
            assert_eq!(hand(&g, A), 0);
            assert!(g.stack.is_empty());
            let mut q = pending(&mut g);
            assert_eq!(count(&q, other), 3);
            assert_eq!(q.entries.len(), 7);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            assert_eq!(g.stack.len(), 7);
            resolve(&mut g, true);
            assert_eq!((life(&g, A), life(&g, B)), (20, 21));
            resolve_all(&mut g);
            assert_eq!((life(&g, A), life(&g, B)), (24, 23))
        }
        57538 => {
            let s = place(&mut g, A, &c.def);
            let x = body(&mut g, A);
            let y = body(&mut g, A);
            let z = body(&mut g, A);
            set(&mut g, x, 6, 6);
            set(&mut g, y, 6, 6);
            set(&mut g, z, 7, 7);
            let ac = action(&g, s).unwrap();
            act(&mut g, A, ac, &mut Picks::default()).unwrap();
            resolve_all(&mut g);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 3);
        }
        57542 | 57544 => {
            for high in [false, true] {
                let mut g = game();
                let s = place(&mut g, A, &c.def);
                let o = body(&mut g, A);
                set(&mut g, o, 1, 1);
                fill(&mut g, B, Zone::Library, 1);
                spell(&mut g, &unit(), B, vec![]);
                let x = *g.battlefield.last().unwrap();
                let q = pending(&mut g);
                trig(&mut g, q, s, None, 1);
                if c.id == 57542 {
                    if !high {
                        set(&mut g, x, 1, 1)
                    }
                    leave(&mut g, x)
                } else if !high {
                    set(&mut g, o, 3, 3)
                }
                resolve(&mut g, true);
                assert_eq!(hand(&g, B), usize::from(high));
                assert_eq!(hand(&g, A), 0);
            }
        }
        _ => unreachable!(),
    }
}
fn mismatch(c: &Case) {
    let mut g = game();
    let s = place(&mut g, B, &c.def);
    match c.id {
        56963 | 56964 => {
            let x = body(&mut g, A);
            let other = place(&mut g, B, &named("Search the Premises"));
            let q = start(&mut g, &[x]);
            assert_eq!(count(&q, s), 0);
            trig(&mut g, q, other, None, 1);
            resolve(&mut g, true);
            assert!(
                g.battlefield
                    .iter()
                    .any(|&i| g.current_has_subtype(i, ironsmith::Subtype::Clue))
            );
        }
        57243 => {
            let x = body(&mut g, A);
            g.move_object_by_effect(x, Zone::Graveyard).unwrap();
            let q = step(&mut g, false);
            assert_eq!(count(&q, s), 0);
        }
        _ => unreachable!(),
    }
    assert!(c.scenario.starts_with("unsupported:"));
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "scroll" => scroll(c),
        "seal" => seal(c),
        "city" => city(c),
        "season" => season(c),
        "see" => see(c),
        "seize" => seize(c),
        "selvala" => selvala(c),
        "unsupported:subject-mismatch" => mismatch(c),
        _ => unreachable!(),
    }
}
