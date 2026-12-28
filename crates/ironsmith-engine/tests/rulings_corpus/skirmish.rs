//! Effects applied before and after declaration use identical combatants.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    Ability, AttackTarget, ChooseSpec, CombatState, DecisionMaker, Effect, EffectContext,
    EffectExecutor, LegalAction, ObjectFilter, SelectObjectsContext, StackEntry, StaticAbility,
    Step, Subtype, Target, TriggerQueue, TurnAction, TurnRunner, TurnRunnerState, Until,
    combat_state::{declare_attackers, declare_blockers, get_blockers, is_blocked, is_blocking},
    continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer},
    decision::{BlockerDeclaration, SelectFirstDecisionMaker as First},
    decisions::context::{SelectOptionsContext, TargetsContext},
    game_loop::{
        apply_multiplayer_blocker_declarations, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    marker::SectorDesignation::{Alpha, Beta, Gamma},
    rules::state_based::apply_state_based_actions_with,
    triggers::Trigger,
};
const P: CounterType = CounterType::PlusOnePlusOne;
fn body(g: &mut GameState, p: PlayerId, trigger: Option<Trigger>) -> ObjectId {
    let mut d = CardDefinitionBuilder::new(CardId::new(), "Fighter")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(1, 6))
        .subtypes(vec![Subtype::Merfolk, Subtype::Pirate, Subtype::Ninja]);
    if let Some(t) = trigger {
        d = d.with_trigger(t, vec![Effect::gain_life(1)]);
    }
    g.create_object_from_definition(&d.build(), p, Zone::Battlefield)
}
fn named(name: &str, route: &str) -> CardDefinition {
    subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn ready(g: &mut GameState, id: ObjectId) {
    g.untap(id);
    g.remove_summoning_sickness(id);
}
fn enter(g: &mut GameState, c: &Case, p: PlayerId) -> ObjectId {
    let x = g.create_object_from_definition(&c.def, p, Zone::Battlefield);
    ready(g, x);
    x
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let s = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(s, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn set(g: &mut GameState, x: ObjectId, n: i32) {
    change(
        g,
        x,
        Modification::SetPowerToughness {
            power: n.into(),
            toughness: n.into(),
            sublayer: PtSublayer::Setting,
        },
    );
}
fn start(g: &mut GameState, xs: &[ObjectId]) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    let mut combat = CombatState::default();
    for &x in xs {
        ready(g, x);
    }
    declare_attackers(
        g,
        &mut combat,
        xs.iter().map(|&x| (x, AttackTarget::Player(B))).collect(),
    )
    .unwrap();
    g.combat = Some(combat);
}
fn legal(g: &GameState, x: ObjectId, b: ObjectId) -> bool {
    let mut g = g.clone();
    g.turn.step = Some(Step::DeclareBlockers);
    declare_blockers(&g, &mut g.combat.clone().unwrap(), vec![(b, x)]).is_ok()
}
fn block(g: &mut GameState, ds: &[(ObjectId, ObjectId)]) -> TriggerQueue {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut combat = g.combat.take().unwrap();
    let ds = ds
        .iter()
        .map(|&(b, x)| BlockerDeclaration {
            blocker: b,
            blocking: x,
        })
        .collect::<Vec<_>>();
    let mut q = TriggerQueue::new();
    apply_multiplayer_blocker_declarations(g, &mut combat, &mut q, &ds).unwrap();
    assert!(combat.block_declaration_complete);
    g.combat = Some(combat);
    q
}
fn remains(g: &GameState, x: ObjectId, b: ObjectId) {
    let co = g.combat.as_ref().unwrap();
    assert!(is_blocked(co, x) && is_blocking(co, b) && get_blockers(co, x).contains(&b));
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, q: &mut TriggerQueue) {
    put_triggers_on_stack_with_dm(g, q, &mut First).unwrap();
}
struct Pick(Vec<ObjectId>);
impl DecisionMaker for Pick {
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.0.is_empty() {
            First.decide_targets(g, c)
        } else {
            self.0.iter().copied().map(Target::Object).collect()
        }
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if let Some(&id) = self
            .0
            .iter()
            .find(|&&x| c.candidates.iter().any(|a| a.id == x && a.legal))
        {
            vec![id]
        } else {
            First.decide_objects(g, c)
        }
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(a) = c
            .options
            .iter()
            .find(|o| o.legal && o.object_id.is_some_and(|x| self.0.contains(&x)))
        {
            vec![a.index]
        } else {
            First.decide_options(g, c)
        }
    }
}
fn activate(g: &mut GameState, src: ObjectId, p: PlayerId, n: usize, targets: Vec<ObjectId>) {
    g.turn.priority_player = Some(p);
    let actions = ironsmith::compute_legal_actions(g, p).unwrap();
    let a = actions
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==src))
        .nth(n)
        .expect("legal activation");
    act(g, p, a, &mut Pick(targets.clone())).unwrap();
    let entry = g
        .stack
        .iter()
        .find(|e| e.object_id == src && e.is_ability && e.targets.len() == targets.len())
        .unwrap();
    for t in targets {
        assert!(entry.targets.contains(&Target::Object(t)));
    }
}
fn use_grant(
    g: &mut GameState,
    c: &Case,
    key: &str,
    cost: &str,
    x: ObjectId,
    b: ObjectId,
    src: ObjectId,
) {
    let t = if matches!(key, "deny" | "forbid") {
        b
    } else {
        x
    };
    if matches!(key, "spell" | "forbid") {
        let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(spell, A).with_targets(vec![Target::Object(t)]));
    } else {
        fund(g, cost);
        let n = usize::from(c.name == "Escape Tunnel");
        activate(g, src, A, n, if key == "self" { vec![] } else { vec![t] });
    }
}
fn timing(c: &Case, k: &str, cost: &str) {
    let mut g = game();
    let src = if matches!(k, "spell" | "forbid") {
        g.new_object_id()
    } else {
        enter(&mut g, c, A)
    };
    if c.name == "Transwarp Hub" {
        g.add_counters(src, CounterType::Charge, 3);
        g.refresh_continuous_state().unwrap();
    }
    let x = if k == "self" {
        src
    } else {
        body(&mut g, A, None)
    };
    let b = body(&mut g, B, None);
    if c.id == 26500 {
        set(&mut g, b, 1);
    }
    start(&mut g, &[x]);
    assert!(legal(&g, x, b));
    let mut early = g.clone();
    use_grant(&mut early, c, k, cost, x, b, src);
    if k == "threshold" {
        let mut high = early.clone();
        set(&mut high, x, 6);
        resolve(&mut high);
        assert!(
            legal(&high, x, b),
            "target was no longer legal on resolution"
        );
        resolve(&mut early);
        set(&mut early, x, 6);
        assert!(!legal(&early, x, b), "power changed only after resolution");
        return;
    }
    if c.id == 57061 {
        let p = early.current_power(x).unwrap();
        resolve(&mut early);
        use_grant(&mut early, c, k, cost, x, b, src);
        resolve(&mut early);
        assert_eq!(early.current_power(x), Some(p + 2));
        assert!(!legal(&early, x, b));
        return;
    }
    while !early.stack.is_empty() {
        resolve(&mut early);
    }
    assert!(
        !legal(&early, x, b),
        "before declaration the block should be illegal"
    );
    block(&mut g, &[(b, x)]);
    use_grant(&mut g, c, k, cost, x, b, src);
    while !g.stack.is_empty() {
        resolve(&mut g);
    }
    remains(&g, x, b);
}
fn stats(c: &Case, key: &str) {
    let mut g = game();
    let id = enter(&mut g, c, if c.id == 77013 { B } else { A });
    if c.id == 16419 {
        change(
            &mut g,
            id,
            Modification::AddCardTypes(vec![CardType::Creature]),
        );
    }
    let (x, b) = if c.id == 77013 {
        (body(&mut g, A, None), id)
    } else {
        (id, body(&mut g, B, None))
    };
    let changed = if c.id == 77013 { x } else { b };
    let (old, new) = if key == "up" || matches!(c.id, 49936 | 77013) {
        (1, 10)
    } else {
        (10, 1)
    };
    set(&mut g, changed, old);
    start(&mut g, &[x]);
    assert!(legal(&g, x, b));
    let mut early = g.clone();
    set(&mut early, changed, new);
    assert!(!legal(&early, x, b));
    block(&mut g, &[(b, x)]);
    set(&mut g, changed, new);
    remains(&g, x, b);
}
fn static_grant(c: &Case) {
    let mut g = game();
    let src = enter(&mut g, c, A);
    let x = if c.id == 66243 {
        creature(&mut g, "Runner", 3, 3)
    } else {
        src
    };
    let b = body(&mut g, B, None);
    start(&mut g, &[x]);
    assert!(legal(&g, x, b));
    let modify = |g: &mut GameState| {
        match c.id {
            66243 => set(g, x, 1),
            59850 => {
                g.add_counters(x, P, 3);
            }
            _ => {
                let d = CardDefinitionBuilder::new(CardId::new(), "Key")
                    .card_types(vec![CardType::Artifact])
                    .build();
                g.create_object_from_definition(&d, A, Zone::Battlefield);
            }
        }
        g.refresh_continuous_state().unwrap();
    };
    let mut early = g.clone();
    modify(&mut early);
    assert!(!legal(&early, x, b));
    block(&mut g, &[(b, x)]);
    modify(&mut g);
    remains(&g, x, b);
}
fn menace(c: &Case) {
    let mut g = game();
    let x = enter(&mut g, c, A);
    if c.id == 27654 {
        g.set_renowned(x);
    }
    let b = body(&mut g, B, None);
    let d = body(&mut g, B, None);
    start(&mut g, &[x]);
    assert!(!legal(&g, x, b));
    block(&mut g, &[(b, x), (d, x)]);
    g.move_object_by_effect(b, Zone::Exile).unwrap();
    remains(&g, x, d);
    g.move_object_by_effect(d, Zone::Exile).unwrap();
    let combat = g.combat.as_ref().unwrap();
    assert!(is_blocked(combat, x) && get_blockers(combat, x).is_empty());
}
fn warlord(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let p = if c.id == 4970 && alt { B } else { A };
        let src = enter(&mut g, c, p);
        let a = body(&mut g, A, Some(Trigger::this_attacks_and_isnt_blocked()));
        let t = body(
            &mut g,
            A,
            Some(if c.id == 4972 {
                Trigger::this_becomes_blocked_by_object(ObjectFilter::creature())
            } else {
                Trigger::this_becomes_blocked()
            }),
        );
        let b = body(&mut g, B, Some(Trigger::this_blocks()));
        let other = body(&mut g, B, None);
        start(&mut g, &[a, t]);
        let mut ds = vec![(b, a)];
        if alt {
            if c.id == 4975 {
                ds.push((other, a));
            }
            if matches!(c.id, 4972 | 4973) {
                ds.push((other, t));
            }
        }
        let mut q = block(&mut g, &ds);
        assert!(q.entries.iter().any(|e| e.source == b));
        stack(&mut g, &mut q);
        while !g.stack.is_empty() {
            resolve(&mut g);
        }
        if alt && c.id == 4975 {
            g.move_object_by_effect(other, Zone::Exile).unwrap();
        }
        activate(&mut g, src, p, 0, vec![b]);
        let dest = if c.id == 4976 && !alt { a } else { t };
        resolve_stack_entry_with(&mut g, &mut Pick(vec![dest]))
            .unwrap()
            .expect_complete();
        remains(&g, dest, b);
        let combat = g.combat.clone().unwrap();
        assert_eq!(is_blocked(&combat, a), dest == a || (c.id == 4975 && alt));
        let q = pending(&mut g);
        let count = |x| q.entries.iter().filter(|e| e.source == x).count();
        match c.id {
            4971 => {
                assert_eq!(count(a), 0);
                let before = g.player(B).unwrap().life;
                ironsmith::execute_combat_damage_step(&mut g, &combat, false);
                assert_eq!(g.player(B).unwrap().life, before - 1);
            }
            4972 => assert_eq!(count(t), 1),
            4973 => assert_eq!(count(t), usize::from(!alt)),
            4974 => assert_eq!(count(b), 1),
            _ => {}
        }
    }
}
fn exchange(c: &Case) {
    let mut g = game();
    let src = enter(&mut g, c, A);
    let path = c.name == "Sorrow's Path";
    if c.id == 60876 {
        let who = body(&mut g, A, None);
        g.push_to_stack(StackEntry::ability(
            who,
            A,
            vec![Effect::tap(ChooseSpec::SpecificObject(src))],
        ));
        resolve(&mut g);
        let mut q = pending(&mut g);
        assert!(q.entries.iter().any(|e| e.source == src));
        stack(&mut g, &mut q);
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().life, 18);
        return;
    }
    let a = body(&mut g, A, None);
    let t = body(&mut g, A, None);
    let b = body(&mut g, B, Some(Trigger::this_blocks()));
    let d = body(&mut g, B, Some(Trigger::this_blocks()));
    start(&mut g, &[a, t]);
    let mut q = block(&mut g, &[(b, a), (d, t)]);
    assert_eq!(q.entries.len(), 2);
    stack(&mut g, &mut q);
    if c.id != 26173 {
        resolve(&mut g);
        resolve(&mut g);
    }
    if c.id == 60877 {
        g.move_object_by_effect(a, Zone::Graveyard).unwrap();
        g.turn.step = Some(Step::EndCombat);
        assert!(is_blocking(g.combat.as_ref().unwrap(), b));
    }
    if c.id == 60879 {
        g.tap(b);
    }
    activate(
        &mut g,
        src,
        A,
        0,
        if path { vec![b, d] } else { vec![a, t] },
    );
    if path {
        assert_eq!(g.stack.len(), 2);
        assert!(g.stack.last().unwrap().targets.is_empty());
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().life, 18);
        if c.id == 60880 {
            remains(&g, a, b);
            assert_eq!(g.damage_on(t), 2);
        }
    }
    if c.id == 60879 {
        g.untap(b);
    }
    if c.id == 60881 {
        g.tap(d);
    }
    if c.id == 60882 {
        g.move_object_by_effect(a, Zone::Graveyard).unwrap();
    }
    resolve(&mut g);
    if c.id == 60881 {
        remains(&g, a, b);
        remains(&g, t, d);
        return;
    }
    remains(&g, t, b);
    if matches!(c.id, 60877 | 60882) {
        assert!(!is_blocking(g.combat.as_ref().unwrap(), d));
        return;
    }
    remains(&g, a, d);
    let q = pending(&mut g);
    assert_eq!(
        q.entries
            .iter()
            .filter(|e| [b, d].contains(&e.source))
            .count(),
        if path { 2 } else { 0 }
    );
    if c.id == 26173 {
        assert_eq!(g.stack.len(), 2);
        resolve(&mut g);
        resolve(&mut g);
        assert_eq!(g.player(B).unwrap().life, 22);
    }
}
struct Sectors {
    picks: Vec<usize>,
    order: Vec<PlayerId>,
}
impl DecisionMaker for Sectors {
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        self.order.push(c.player);
        vec![self.picks.remove(0)]
    }
}
fn sectors(g: &mut GameState, picks: Vec<usize>) -> Vec<PlayerId> {
    let mut dm = Sectors {
        picks,
        order: vec![],
    };
    apply_state_based_actions_with(g, &mut dm).unwrap();
    assert!(dm.picks.is_empty());
    dm.order
}
fn space(c: &Case) {
    for ability in 1..=if c.id == 61163 { 2 } else { 1 } {
        let mut g = game();
        let src = enter(&mut g, c, A);
        g.add_counters(src, CounterType::Loyalty, 8);
        let x = body(&mut g, A, None);
        let b = body(&mut g, B, None);
        assert_eq!(sectors(&mut g, vec![0, 1]), vec![B, A]);
        assert_eq!(
            (g.sector_designation(b), g.sector_designation(x)),
            (Some(Alpha), Some(Beta))
        );
        match c.id {
            61159 => {
                let y = enter(&mut g, c, B);
                g.add_counters(y, CounterType::Loyalty, 5);
                sectors(&mut g, vec![]);
            }
            61160 => {
                g.set_current_controller(b, A).unwrap();
                sectors(&mut g, vec![]);
            }
            61161 | 61166 => {
                let z = body(&mut g, A, None);
                assert_eq!(g.sector_designation(z), None);
                assert_eq!(sectors(&mut g, vec![2]), vec![A]);
                assert_eq!(g.sector_designation(z), Some(Gamma));
            }
            61164 => {
                let mut ctx = EffectContext::new_default(g.new_object_id(), A);
                let result =
                    ironsmith::effects::CreateTokenCopyEffect::one(ChooseSpec::SpecificObject(x))
                        .execute(&mut g, &mut ctx)
                        .unwrap();
                let ironsmith::effect::OutcomeValue::Objects(ids) = result.value else {
                    panic!("no copy")
                };
                assert_eq!(g.sector_designation(ids[0]), None);
                sectors(&mut g, vec![2]);
                assert_eq!(g.sector_designation(ids[0]), Some(Gamma));
            }
            61163 => {
                activate(&mut g, src, A, ability, vec![]);
                let mut dm = Sectors {
                    picks: vec![1],
                    order: vec![],
                };
                resolve_stack_entry_with(&mut g, &mut dm)
                    .unwrap()
                    .expect_complete();
                assert_eq!(dm.order, vec![A]);
                if ability == 1 {
                    assert_eq!((g.counter_count(x, P), g.counter_count(b, P)), (1, 0));
                } else {
                    assert!(!g.battlefield.contains(&x) && g.battlefield.contains(&b));
                    continue;
                }
            }
            _ => {
                let mut before = g.clone();
                start(&mut before, &[x]);
                assert!(legal(&before, x, b));
                activate(&mut g, src, A, 0, vec![]);
                resolve(&mut g);
                start(&mut g, &[x]);
                assert!(!legal(&g, x, b));
                if c.id == 61162 {
                    g.move_object_by_effect(src, Zone::Exile).unwrap();
                    sectors(&mut g, vec![]);
                    assert_eq!(g.sector_designation(x), None);
                    assert!(legal(&g, x, b));
                    let y = enter(&mut g, c, A);
                    g.add_counters(y, CounterType::Loyalty, 5);
                    sectors(&mut g, vec![2, 2]);
                    assert_eq!(g.sector_designation(x), Some(Gamma));
                    continue;
                }
            }
        }
        assert_eq!(
            (g.sector_designation(b), g.sector_designation(x)),
            (Some(Alpha), Some(Beta))
        );
    }
}
fn cast(g: &mut GameState, p: PlayerId, x: ObjectId) -> Option<LegalAction> {
    g.turn.priority_player = Some(p);
    ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
}
fn observer(g: &mut GameState, t: Trigger) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Observer")
        .card_types(vec![CardType::Enchantment])
        .with_trigger(t, vec![Effect::gain_life(1)])
        .build();
    g.create_object_from_definition(&d, A, Zone::Battlefield)
}
fn foliage(c: &Case) {
    for blocked in [false, true] {
        if blocked && !matches!(c.id, 24261 | 24263) {
            break;
        }
        let mut g = game();
        let attacker = CardDefinitionBuilder::new(CardId::new(), "Attacker")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(3, 4))
            .with_trigger(Trigger::this_becomes_blocked(), vec![Effect::gain_life(1)])
            .with_trigger(
                Trigger::this_becomes_blocked_by_object(ObjectFilter::creature()),
                vec![Effect::gain_life(1)],
            );
        let attacker = if matches!(c.id, 24260 | 24262) {
            attacker.with_ability(Ability::static_ability(StaticAbility::flying()))
        } else {
            attacker
        };
        let x = g.create_object_from_definition(&attacker.build(), A, Zone::Battlefield);
        let b = body(&mut g, B, None);
        let watch = observer(&mut g, Trigger::blocks(ObjectFilter::creature()));
        let id = g.create_object_from_definition(&c.def, B, Zone::Hand);
        g.create_object_from_definition(&c.def, B, Zone::Library);
        let pool = &mut g.player_mut(B).unwrap().mana_pool;
        pool.green = 1;
        pool.colorless = 2;
        start(&mut g, &[x]);
        assert!(cast(&mut g, B, id).is_none());
        if matches!(c.id, 24260 | 24262) {
            assert!(!legal(&g, x, b));
        }
        let mut q = if blocked {
            block(&mut g, &[(b, x)])
        } else {
            block(&mut g, &[])
        };
        if blocked {
            assert!(q.entries.iter().any(|e| e.source == watch));
        }
        stack(&mut g, &mut q);
        while !g.stack.is_empty() {
            resolve(&mut g);
        }
        if c.id == 24259 {
            g.turn.step = Some(Step::CombatDamage);
            let state = g.combat.clone().unwrap();
            ironsmith::execute_combat_damage_step(&mut g, &state, false);
            assert_eq!(g.player(B).unwrap().life, 17);
        }
        let action = cast(&mut g, B, id).expect("prior declaration opens Foliage");
        act(&mut g, B, action, &mut Pick(vec![x])).unwrap();
        resolve(&mut g);
        let blockers = get_blockers(g.combat.as_ref().unwrap(), x);
        assert_eq!(blockers.len(), if blocked { 2 } else { 1 });
        let token = *blockers.iter().find(|&&z| z != b).unwrap();
        assert_eq!(g.current_power(token), Some(1));
        assert_eq!(g.damage_on(token), 0);
        assert_eq!(g.damage_on(x), 0);
        let q = pending(&mut g);
        assert!(!q.entries.iter().any(|e| e.source == watch));
        if c.id == 24261 {
            assert_eq!(
                q.entries.iter().filter(|e| e.source == x).count(),
                if blocked { 1 } else { 2 }
            );
        }
    }
}
fn peace(c: &Case) {
    for skip_end in [false, true] {
        if skip_end && c.id != 40659 {
            break;
        }
        let mut g = game();
        let marker = match c.id {
            40658 => Some(observer(&mut g, Trigger::exiled(ObjectFilter::default()))),
            40661 => Some(observer(
                &mut g,
                Trigger::spell_countered(None, ironsmith::PlayerFilter::Any),
            )),
            40655 => Some(observer(&mut g, Trigger::end_of_combat())),
            _ => None,
        };
        let a = body(&mut g, A, None);
        let b = body(&mut g, B, None);
        let spell = g.create_object_from_definition(&c.def, B, Zone::Hand);
        let stable = g.object(spell).unwrap().stable_id;
        let pool = &mut g.player_mut(B).unwrap().mana_pool;
        pool.colorless = 1;
        pool.white = 1;
        assert!(cast(&mut g, B, spell).is_none());
        start(&mut g, &[a]);
        block(&mut g, &[(b, a)]);
        if c.id == 40655 {
            let mut normal = g.clone();
            normal.turn.step = Some(Step::EndCombat);
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::generate_and_queue_step_triggers(&mut normal, &mut q);
            assert!(q.entries.iter().any(|e| Some(e.source) == marker));
        }
        let src = g.new_object_id();
        g.effect_store.continuous_effects.add_effect(
            ContinuousEffect::new(
                src,
                A,
                EffectTarget::Specific(a),
                Modification::ModifyPowerToughness {
                    power: 3,
                    toughness: 1,
                },
            )
            .until(Until::EndOfCombat),
        );
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.current_power(a), Some(4));
        let other = g.create_object_from_definition(
            &named("Supreme Verdict", "supreme-verdict"),
            A,
            Zone::Stack,
        );
        let other_key = g.object(other).unwrap().stable_id;
        g.push_to_stack(StackEntry::new(other, A));
        g.push_to_stack(StackEntry::ability(a, A, vec![Effect::gain_life(4)]));
        let response = CardDefinitionBuilder::new(CardId::new(), "Response")
            .card_types(vec![CardType::Instant])
            .mana_cost(ironsmith::ManaCost::from_generic(1))
            .with_spell_effect(vec![Effect::gain_life(1)])
            .build();
        let instant = g.create_object_from_definition(&response, A, Zone::Hand);
        g.player_mut(A).unwrap().mana_pool.colorless = 1;
        let action = cast(&mut g, B, spell).expect("legal during combat");
        act(&mut g, B, action, &mut First).unwrap();
        let reply = cast(&mut g, A, instant).expect("opponent may still respond");
        if c.id == 40660 {
            act(&mut g, A, reply, &mut First).unwrap();
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().life, 21);
        }
        if c.id == 40659 {
            g.turn_store.skip_current_turn_main_phases.insert(A);
            if skip_end {
                g.skip_next_step(A, Step::End);
            }
        }
        resolve(&mut g);
        assert!(g.stack.is_empty() && g.turn_store.end_combat_phase_procedure_pending);
        for key in [stable, other_key] {
            assert_eq!(
                g.object(g.find_object_by_stable_id(key).unwrap())
                    .unwrap()
                    .zone,
                Zone::Exile
            );
        }
        let mut runner = TurnRunner::from_state_for_sync(TurnRunnerState::DeclareBlockersPriority);
        let mut q = TriggerQueue::new();
        for _ in 0..32 {
            if skip_end
                && matches!(
                    runner.state(),
                    TurnRunnerState::CleanupDiscard | TurnRunnerState::CleanupApply
                )
            {
                break;
            }
            match runner.advance(&mut g, &mut q).unwrap() {
                TurnAction::Continue => {}
                TurnAction::RunPriority => break,
                _ => panic!("unexpected interruption"),
            }
        }
        if skip_end {
            assert!(matches!(
                runner.state(),
                TurnRunnerState::CleanupDiscard | TurnRunnerState::CleanupApply
            ));
            continue;
        }
        if c.id == 40659 {
            assert_eq!(g.turn.step, Some(Step::End));
            continue;
        }
        assert_eq!(g.turn.phase, Phase::NextMain);
        assert!(
            g.combat
                .as_ref()
                .is_none_or(|co| co.attackers.is_empty() && co.blockers.is_empty())
        );
        assert_eq!(g.current_power(a), Some(1));
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        if let Some(id) = marker {
            assert_eq!(
                q.entries.iter().any(|e| e.source == id)
                    || g.stack.iter().any(|e| e.object_id == id),
                c.id == 40658
            );
        }
        if matches!(c.id, 40657 | 40662) {
            g.player_mut(A).unwrap().mana_pool.colorless = 2;
            assert!(cast(&mut g, A, instant).is_none());
            let land = g.create_object_from_definition(&named("Island", "island"), A, Zone::Hand);
            let cycler = g.create_object_from_definition(
                &named("Street Wraith", "street-wraith"),
                A,
                Zone::Hand,
            );
            let legal = ironsmith::compute_legal_actions(&g, A).unwrap();
            assert!(legal.contains(&LegalAction::PlayLand { land_id: land }));
            assert!(
                legal.iter().any(
                    |a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==cycler)
                )
            );
        }
    }
}
pub(super) fn run(c: &Case) {
    let (key, cost) = c.scenario.split_once(':').unwrap_or((&c.scenario, ""));
    match key {
        "switch" => exchange(c),
        "foliage" => foliage(c),
        "warlord" => warlord(c),
        "space" => space(c),
        "peace" => peace(c),
        "up" | "down" => stats(c, key),
        "menace" => menace(c),
        "static" => static_grant(c),
        _ => timing(c, key, cost),
    }
}
