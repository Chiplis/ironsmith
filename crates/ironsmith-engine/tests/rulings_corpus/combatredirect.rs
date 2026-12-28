//! Changing defenders and becoming blocked without a blocker.
use super::myriad::act;
use super::*;
use ironsmith::{
    AttackTarget as At, AttackerDeclaration, CardType as T, CombatState, DecisionMaker,
    SelectObjectsContext, StackEntry, StaticAbility as S, Step, Subtype, Target, TriggerQueue,
    Until,
    combat_state::{get_attack_target, get_blockers, is_attacking, is_blocked},
    continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer},
    decision::{BlockerDeclaration, SelectFirstDecisionMaker as First},
    decisions::context::{BooleanContext, SelectOptionsContext, TargetsContext},
    game_loop::{
        apply_attacker_declarations_with_dm, apply_multiplayer_blocker_declarations,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
const C: PlayerId = PlayerId(2);
const P: CounterType = CounterType::PlusOnePlusOne;
fn table(n: usize) -> GameState {
    let mut g = GameState::new((0..n).map(|i| format!("Player {i}")).collect(), 40);
    g.turn.active_player = A;
    g.turn.turn_number = 2;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn named(name: &str, route: &str) -> CardDefinition {
    subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn place(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Zone::Battlefield);
    g.remove_summoning_sickness(x);
    x
}
fn stack(g: &mut GameState, mut q: TriggerQueue, id: ObjectId) -> usize {
    q.entries.retain(|e| e.source == id);
    let n = q.entries.len();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    n
}
fn drain(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn ready(g: &mut GameState) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.refresh_continuous_state().unwrap();
}
fn attack(g: &mut GameState, ds: &[(ObjectId, At)]) -> TriggerQueue {
    ready(g);
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    let ds = ds
        .iter()
        .map(|(x, t)| AttackerDeclaration {
            creature: *x,
            target: t.clone(),
        })
        .collect::<Vec<_>>();
    apply_attacker_declarations_with_dm(g, &mut combat, &mut q, &ds, &mut First).unwrap();
    g.combat = Some(combat);
    q
}
fn walker(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Planeswalker])
        .loyalty(10)
        .build();
    g.create_object_from_definition(&d, p, Zone::Battlefield)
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
fn attach(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    g.refresh_continuous_state().unwrap();
}
fn fighter(g: &mut GameState, p: PlayerId, sub: Subtype) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Fighter")
        .card_types(vec![T::Creature])
        .subtypes(vec![sub])
        .power_toughness(PowerToughness::fixed(3, 3))
        .build();
    place(g, &d, p)
}
fn named_a(g: &mut GameState, n: &str, r: &str) -> ObjectId {
    place(g, &named(n, r), A)
}
fn vanilla(g: &mut GameState) -> ObjectId {
    fighter(g, A, Subtype::Goblin)
}
fn go(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    attack(
        g,
        &ids.iter().map(|&x| (x, At::Player(B))).collect::<Vec<_>>(),
    )
}
fn count(q: &TriggerQueue, id: ObjectId) -> usize {
    q.entries.iter().filter(|e| e.source == id).count()
}
fn targets(g: &mut GameState, q: TriggerQueue, id: ObjectId, n: usize) {
    assert_eq!(stack(g, q, id), n);
    assert_eq!(g.stack.len(), n);
}
fn filler(g: &mut GameState, p: PlayerId, t: T, z: Zone) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Filler")
        .card_types(vec![t])
        .build();
    g.create_object_from_definition(&d, p, z)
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
use ironsmith::decision::LegalAction;
struct Pick {
    target: Option<ObjectId>,
    allow: bool,
    defender: PlayerId,
    players_only: bool,
    forbid: Option<ObjectId>,
}
fn pick() -> Pick {
    Pick {
        target: None,
        allow: true,
        defender: C,
        players_only: false,
        forbid: None,
    }
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.allow && c.can_accept
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(t) = self.target {
            let mut out = Vec::new();
            for r in &c.requirements {
                if let Some(y) = self.forbid {
                    assert!(!r.legal_targets.contains(&Target::Object(y)));
                }
                if r.legal_targets.contains(&Target::Object(t)) {
                    out.push(Target::Object(t));
                } else if r.legal_targets.contains(&Target::Player(self.defender)) {
                    out.push(Target::Player(self.defender));
                }
            }
            if !out.is_empty() {
                return out;
            }
        }
        First.decide_targets(g, c)
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if self.players_only {
            assert!(
                !c.options
                    .iter()
                    .any(|o| o.legal && o.description == "Witness")
            );
        }
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.description == g.player(self.defender).unwrap().name.to_string())
        {
            return vec![o.index];
        }
        First.decide_options(g, c)
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if let Some(s) = self.target
            && c.candidates.iter().any(|o| o.legal && o.id == s)
        {
            return vec![s];
        }
        First.decide_objects(g, c)
    }
}
fn pop(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn finish(g: &mut GameState, dm: &mut Pick) {
    while !g.stack.is_empty() {
        pop(g, dm);
    }
}
fn enter(g: &mut GameState, c: &Case) -> (ObjectId, TriggerQueue) {
    let x = g.create_object_from_definition(&c.def, B, Zone::Stack);
    let key = g.object(x).unwrap().stable_id;
    g.push_to_stack(StackEntry::new(x, B));
    pop(g, &mut pick());
    let s = g.find_object_by_stable_id(key).unwrap();
    assert!(g.battlefield.contains(&s));
    (s, drain(g))
}
fn redirect(c: &Case) {
    let mut g = table(3);
    let x = named_a(&mut g, "Master of Diversion", "master-of-diversion");
    let b = fighter(&mut g, B, Subtype::Elf);
    let d = fighter(&mut g, C, Subtype::Elf);
    let observer = named_a(&mut g, "Druids' Repository", "druids-repository");
    let curse = named("Blood Reckoning", "blood-reckoning");
    let old = place(&mut g, &curse, B);
    let new = place(&mut g, &curse, C);
    place(&mut g, &named("Propaganda", "propaganda"), C);
    if matches!(c.id, 49709 | 49714) {
        let (s, q) = enter(&mut g.clone(), c);
        assert_eq!(count(&q, s), 0);
    }
    let mut q = go(&mut g, &[x]);
    assert_eq!(
        (count(&q, observer), count(&q, old), count(&q, new)),
        (1, 1, 0)
    );
    q.entries.retain(|e| e.source == old || e.source == x);
    let mut dm = pick();
    dm.target = Some(b);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
    assert_eq!(g.stack.len(), 2);
    let mut control = g.clone();
    finish(&mut control, &mut dm);
    assert!(control.is_tapped(b));
    let (s, mut tq) = enter(&mut g, c);
    tq.entries.retain(|e| e.source == s);
    assert_eq!(tq.entries.len(), 1);
    dm.target = Some(x);
    put_triggers_on_stack_with_dm(&mut g, &mut tq, &mut dm).unwrap();
    assert_eq!(g.stack.len(), 3);
    if (49710..=49714).contains(&c.id) {
        assert_eq!(
            g.stack.last().unwrap().targets,
            vec![Target::Player(C), Target::Object(x)],
            "Portal Manipulator must allow choosing C and A's attacker"
        );
    }
    pop(&mut g, &mut dm);
    assert_eq!(
        get_attack_target(g.combat.as_ref().unwrap(), x),
        Some(&At::Player(C))
    );
    let q = drain(&mut g);
    assert_eq!((count(&q, observer), count(&q, new)), (0, 0));
    finish(&mut g, &mut dm);
    assert_eq!(g.player(A).unwrap().life, 39);
    if matches!(c.id, 42829 | 49705 | 49710 | 70227 | 75434) {
        assert!(
            !g.is_tapped(b) && !g.is_tapped(d),
            "old defending player's creature is no longer legal"
        );
    }
}
fn activation(g: &mut GameState, s: ObjectId, p: PlayerId) -> Option<LegalAction> {
    g.player_mut(p).unwrap().mana_pool.colorless = 2;
    g.turn.priority_player = Some(p);
    ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==s))
}
fn capricopian(c: &Case) {
    let mut g = table(3);
    let s = place(&mut g, &c.def, A);
    g.add_counters(s, P, 3).unwrap();
    let w = walker(&mut g, B);
    let observer = named_a(&mut g, "Druids' Repository", "druids-repository");
    let curse = place(&mut g, &named("Blood Reckoning", "blood-reckoning"), B);
    place(&mut g, &named("Propaganda", "propaganda"), C);
    if c.id == 9712 {
        let mut h = g.clone();
        attack(&mut h, &[(s, At::Planeswalker(w))]);
        for p in [A, B, C] {
            assert!(activation(&mut h, s, p).is_none());
        }
    }
    let q = go(&mut g, &[s]);
    assert_eq!(count(&q, observer), 1);
    targets(&mut g, q, curse, 1);
    for (p, to, n) in [(B, C, 4), (C, B, 5)] {
        let a = activation(&mut g, s, p).expect("defending player may activate");
        let mut dm = pick();
        dm.defender = to;
        dm.players_only = true;
        act(&mut g, p, a, &mut dm).unwrap();
        pop(&mut g, &mut dm);
        assert_eq!(g.counter_count(s, P), n);
        assert_eq!(
            get_attack_target(g.combat.as_ref().unwrap(), s),
            Some(&At::Player(to))
        );
        assert_eq!(count(&drain(&mut g), observer), 0);
        if c.id != 9711 {
            break;
        }
    }
    finish(&mut g, &mut pick());
    assert_eq!(g.player(A).unwrap().life, 39);
}
fn harm(g: &mut GameState) {
    g.turn.step = Some(Step::CombatDamage);
    let combat = g.combat.clone().unwrap();
    let _ = ironsmith::execute_combat_damage_step(g, &combat, false);
}
fn artificial(g: &mut GameState, d: &CardDefinition, x: ObjectId) {
    block(g, &[]);
    assert!(!is_blocked(g.combat.as_ref().unwrap(), x));
    filler(g, B, T::Land, Zone::Library);
    let id = g.create_object_from_definition(d, B, Zone::Stack);
    let mut e = StackEntry::new(id, B).with_targets(vec![Target::Object(x)]);
    if d.card.name == "Choking Vines" {
        g.object_mut(id).unwrap().x_value = Some(1);
        e = e.with_x(1);
    }
    g.push_to_stack(e);
    pop(g, &mut pick());
    let co = g.combat.as_ref().unwrap();
    assert!(is_blocked(co, x) && get_blockers(co, x).is_empty());
}
fn trample(c: &Case) {
    for trample in [false, true] {
        let mut g = table(3);
        let x = vanilla(&mut g);
        if trample {
            change(&mut g, x, Modification::AddAbility(S::trample()));
        }
        go(&mut g, &[x]);
        artificial(&mut g, &c.def, x);
        harm(&mut g);
        assert_eq!(g.player(B).unwrap().life, if trample { 37 } else { 40 });
    }
}
fn laccolith(c: &Case) {
    let indirect = matches!(c.id, 37838 | 37844 | 37849 | 37853 | 37857);
    for allow in [true, false] {
        let mut g = table(3);
        let p = if c.id == 37840 { B } else { A };
        let s = place(&mut g, &c.def, p);
        let x = if matches!(c.id, 37839..=37845) {
            let x = if c.id == 37839 {
                named_a(&mut g, "Laccolith Grunt", "laccolith-grunt")
            } else {
                vanilla(&mut g)
            };
            attach(&mut g, s, x);
            x
        } else {
            s
        };
        let b = fighter(&mut g, B, Subtype::Elf);
        set(&mut g, b, 12);
        let t = fighter(&mut g, C, Subtype::Elf);
        set(&mut g, t, 20);
        let power = g.current_power(x).unwrap() as u32;
        go(&mut g, &[x]);
        let mut q = if indirect {
            artificial(&mut g, &named("Curtain of Light", "curtain-of-light"), x);
            drain(&mut g)
        } else {
            block(&mut g, &[(b, x)])
        };
        assert_eq!(count(&q, s), 1);
        assert_eq!(
            q.entries.iter().find(|e| e.source == s).unwrap().controller,
            p
        );
        let n = if c.id == 37839 {
            assert_eq!(count(&q, x), 1);
            2
        } else {
            1
        };
        let mut dm = pick();
        dm.target = Some(t);
        dm.allow = allow;
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
        assert_eq!(g.stack.len(), n);
        if c.id == 37845 {
            attach(&mut g, s, b);
        }
        finish(&mut g, &mut dm);
        assert_eq!(g.damage_on(t), if allow { power * n as u32 } else { 0 });
        harm(&mut g);
        assert_eq!(g.damage_on(b), if !allow && !indirect { power } else { 0 });
        assert_eq!(g.player(B).unwrap().life, 40);
    }
}
fn backgrounds(c: &Case) {
    for life in [38, 39, 40] {
        let mut g = table(3);
        g.player_mut(A).unwrap().life = 60;
        g.player_mut(B).unwrap().life = 39;
        g.player_mut(C).unwrap().life = life;
        place(&mut g, &c.def, A);
        let x = vanilla(&mut g);
        g.set_as_commander(x, A);
        vanilla(&mut g);
        let q = go(&mut g, &[x]);
        assert_eq!(count(&q, x), usize::from(life <= 39));
    }
}
fn walker_attack(c: &Case) {
    for pw in [false, true] {
        let mut g = table(3);
        g.player_mut(B).unwrap().life = 42;
        let w = walker(&mut g, B);
        let s = place(&mut g, &c.def, A);
        if c.id == 61021 {
            g.add_counters(s, P, 1).unwrap();
        }
        let dest = if pw {
            At::Planeswalker(w)
        } else {
            At::Player(B)
        };
        let mut q = attack(&mut g, &[(s, dest)]);
        if c.id == 41219 {
            q = block(&mut g, &[]);
        }
        assert_eq!(count(&q, s), usize::from(!pw));
    }
}
fn depart(c: &Case) {
    let mut g = table(3);
    let w = walker(&mut g, B);
    let s = place(&mut g, &c.def, A);
    match c.id {
        32229 | 32232 => {
            g.add_counters(s, P, 8).unwrap();
        }
        70881 | 70883 | 70886 => {
            g.add_counters(s, P, 2).unwrap();
        }
        _ => {}
    }
    let mut other = vec![];
    if matches!(c.id, 32229 | 70881 | 70886) {
        for _ in 0..2 {
            other.push(filler(&mut g, B, T::Land, Zone::Battlefield));
        }
    }
    let q = attack(&mut g, &[(s, At::Planeswalker(w))]);
    targets(&mut g, q, s, 1);
    if c.id == 70886 {
        g.remove_counters(s, P, 1, None, None).unwrap();
    }
    finish(&mut g, &mut pick());
    assert_eq!(g.turn.step, Some(Step::DeclareAttackers));
    let n = if matches!(c.id, 32229 | 70881) { 2 } else { 1 };
    assert_eq!(g.player(B).unwrap().graveyard.len() + g.exile.len(), n);
    if other.is_empty() {
        assert!(!g.battlefield.contains(&w));
        assert_eq!(g.exile.len(), usize::from(matches!(c.id, 5079 | 5080)));
        assert!(is_attacking(g.combat.as_ref().unwrap(), s));
        block(&mut g, &[]);
        harm(&mut g);
        assert_eq!(g.player(B).unwrap().life, 40);
    }
}
fn defender(c: &Case) {
    let mut g = table(3);
    let s = place(&mut g, &c.def, A);
    let w = walker(&mut g, B);
    let b = fighter(&mut g, B, Subtype::Elf);
    let d = fighter(&mut g, C, Subtype::Elf);
    let dst = At::Planeswalker(w);
    if matches!(c.id, 8907 | 9527) {
        g.set_attack_multiple_players(true);
        let x = vanilla(&mut g);
        let y = vanilla(&mut g);
        let z = vanilla(&mut g);
        let q = attack(&mut g, &[(x, dst), (y, At::Player(B)), (z, At::Player(C))]);
        targets(&mut g, q, s, 3);
        finish(&mut g, &mut pick());
        assert_eq!(
            (
                g.player(A).unwrap().life,
                g.player(B).unwrap().life,
                g.player(C).unwrap().life
            ),
            (43, 38, 39)
        );
        return;
    }
    if matches!(c.id, 52498 | 52504 | 52506) {
        let flies = |g: &GameState| {
            g.current_has_static_ability_id(s, ironsmith::static_abilities::StaticAbilityId::Flying)
        };
        for _ in 0..2 {
            filler(&mut g, B, T::Land, Zone::Hand);
        }
        let mut late = g.clone();
        filler(&mut late, B, T::Land, Zone::Hand);
        assert_eq!(count(&attack(&mut late, &[(s, dst.clone())]), s), 0);
        let q = attack(&mut g, &[(s, dst)]);
        targets(&mut g, q, s, 1);
        let mut late = g.clone();
        filler(&mut late, B, T::Land, Zone::Hand);
        finish(&mut late, &mut pick());
        assert!(!flies(&late));
        finish(&mut g, &mut pick());
        assert!(flies(&g));
        filler(&mut g, B, T::Land, Zone::Hand);
        assert!(flies(&g));
        return;
    }
    let x = if matches!(c.id, 30216 | 69713 | 44645 | 44647) {
        let x = vanilla(&mut g);
        let eq = if matches!(c.id, 44645 | 44647) {
            named_a(&mut g, "Bonesplitter", "bonesplitter")
        } else {
            s
        };
        attach(&mut g, eq, x);
        x
    } else {
        s
    };
    let n = if c.id == 44869 { 7 } else { 1 };
    for p in [B, C] {
        for _ in 0..n {
            filler(
                &mut g,
                p,
                if c.id == 27663 { T::Instant } else { T::Land },
                Zone::Library,
            );
        }
    }
    let b2 = if matches!(c.id, 37829 | 37831 | 64558 | 69226 | 75652) {
        Some(fighter(&mut g, B, Subtype::Elf))
    } else {
        None
    };
    let mut q = attack(&mut g, &[(x, dst)]);
    if matches!(c.id, 37829 | 37831) {
        q = block(&mut g, &[(b, x), (b2.unwrap(), x)]);
    }
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), 1);
    let mut dm = pick();
    dm.target = Some(b);
    dm.forbid = Some(d);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
    assert_eq!(g.stack.len(), 1);
    finish(&mut g, &mut dm);
    assert!(!g.is_tapped(d) && g.damage_on(d) == 0 && g.battlefield.contains(&d));
    assert_eq!(g.player(C).unwrap().library.len(), n);
    match c.id {
        27662 | 27663 => {
            assert_eq!(g.player(B).unwrap().hand.len(), usize::from(c.id == 27662));
            assert_eq!(
                g.player(B).unwrap().library.len(),
                usize::from(c.id == 27663)
            );
        }
        30216 | 30522 => assert_eq!(g.damage_on(b), 1),
        41221 | 44645 | 44647 => assert!(g.is_tapped(b)),
        44869 | 69713 => {
            assert_eq!(g.player(B).unwrap().graveyard.len(), n);
            assert!(g.player(B).unwrap().library.is_empty());
            if c.id == 69713 {
                assert_eq!(g.current_power(x), Some(4));
            }
        }
        64558 => assert_eq!((g.damage_on(b), g.damage_on(b2.unwrap())), (1, 1)),
        69226 => assert!(g.is_tapped(b) && g.is_tapped(b2.unwrap())),
        68107 | 75652 | 37829 | 37831 => {
            assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
            assert!(!g.battlefield.contains(&b));
            if let Some(t) = b2 {
                assert!(g.battlefield.contains(&t));
            }
            if matches!(c.id, 37829 | 37831) {
                assert_eq!(g.turn.step, Some(Step::DeclareBlockers));
                harm(&mut g);
                assert_eq!(g.damage_on(b2.unwrap()), g.current_power(x).unwrap() as u32);
            } else {
                assert_eq!(g.turn.step, Some(Step::DeclareAttackers));
            }
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "redirect" => redirect(c),
        "capricopian" => capricopian(c),
        "trample" => trample(c),
        "laccolith" => laccolith(c),
        "backgrounds" => backgrounds(c),
        "depart" => depart(c),
        "walker" => walker_attack(c),
        "defender" => defender(c),
        _ => unreachable!(),
    }
}
