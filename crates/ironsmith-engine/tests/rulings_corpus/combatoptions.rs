//! Legality of complete attack/block assignments under restrictions and requirements.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AttackTarget as At, AttackerDeclaration, CardType as T, CombatState, DecisionMaker,
    LegalAction, SelectObjectsContext, StackEntry, StaticAbility as S, Step, Subtype, Target,
    TriggerQueue, Until,
    combat_state::{declare_attackers, declare_blockers, get_blockers, is_attacking},
    continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{SelectOptionsContext, TargetsContext},
    game_loop::{
        apply_attacker_declarations_with_dm, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with,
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
fn pw(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Walker")
        .card_types(vec![T::Planeswalker])
        .loyalty(7)
        .build();
    let x = place(g, &d, p);
    g.add_counters(x, CounterType::Loyalty, 7);
    x
}
fn give(g: &mut GameState, id: ObjectId, s: S) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(
            src,
            A,
            EffectTarget::Specific(id),
            Modification::AddAbility(s),
        )
        .until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, targets: Vec<Target>) {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, p).with_targets(targets));
    resolve(g);
}
fn stack(g: &mut GameState, mut q: TriggerQueue, id: ObjectId) -> usize {
    q.entries.retain(|e| e.source == id);
    let n = q.entries.len();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    n
}
fn ready(g: &mut GameState) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.refresh_continuous_state().unwrap();
}
fn legal(g: &GameState, ds: &[(ObjectId, At)]) -> bool {
    let mut h = g.clone();
    ready(&mut h);
    declare_attackers(&mut h, &mut CombatState::default(), ds.to_vec()).is_ok()
}
fn may(g: &GameState, x: ObjectId, t: At) -> bool {
    legal(g, &[(x, t)])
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
fn filler(g: &mut GameState, p: PlayerId, t: T, z: Zone) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Filler")
        .card_types(vec![t])
        .build();
    g.create_object_from_definition(&d, p, z)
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
fn body(g: &mut GameState, p: PlayerId) -> ObjectId {
    fighter(g, p, Subtype::Human)
}
fn start(g: &mut GameState, xs: &[ObjectId]) -> TriggerQueue {
    let q = attack(
        g,
        &xs.iter().map(|&x| (x, At::Player(B))).collect::<Vec<_>>(),
    );
    g.turn.step = Some(Step::DeclareBlockers);
    q
}
fn blocks(g: &GameState, ds: &[(ObjectId, ObjectId)]) -> bool {
    declare_blockers(g, &mut g.combat.clone().unwrap(), ds.to_vec()).is_ok()
}
fn lock(g: &mut GameState, x: ObjectId, b: ObjectId) {
    let mut co = g.combat.take().unwrap();
    declare_blockers(g, &mut co, vec![(b, x)]).unwrap();
    g.combat = Some(co);
}
fn one(c: &Case) {
    let mut g = game();
    let typed = match c.id {
        368..=371 => Some(Subtype::Dalek),
        59972..=59975 => Some(Subtype::Eldrazi),
        _ => None,
    };
    let a = body(&mut g, A);
    let b = fighter(&mut g, B, typed.unwrap_or(Subtype::Orc));
    let d = fighter(&mut g, B, typed.unwrap_or(Subtype::Orc));
    let x = match c.id {
        368..=371 | 59972..=59975 => {
            for _ in 0..if matches!(c.id, 369 | 59973) { 2 } else { 1 } {
                let s = place(&mut g, &c.def, A);
                attach(&mut g, s, a);
            }
            a
        }
        12557 | 12558 | 15792 | 20855 | 20856 | 34475 | 34477 => {
            filler(&mut g, A, T::Land, Zone::Library);
            spell(&mut g, &c.def, A, vec![Target::Object(a)]);
            a
        }
        39352 | 39353 | 56261 | 56262 => {
            let s = place(&mut g, &c.def, A);
            let piper = c.id > 50000;
            fund(&mut g, if piper { "3g" } else { "2g" });
            activate(&mut g, s, A, 0, if piper { vec![a] } else { vec![] });
            resolve(&mut g);
            if piper { a } else { s }
        }
        65316..=65318 => place(&mut g, &c.faces[1], A),
        _ => place(&mut g, &c.def, A),
    };
    assert!(legal(&g, &[]));
    if c.id == 56262 {
        let y = place(&mut g, &named("Canopy Stalker", "canopy-stalker"), A);
        start(&mut g, &[x, y]);
        assert!(!blocks(&g, &[(b, x), (d, x)]));
        assert!(blocks(&g, &[(b, x), (d, y)]) && blocks(&g, &[(b, y), (d, x)]));
        return;
    }
    start(&mut g, &[x]);
    assert!(!blocks(&g, &[]));
    assert!(blocks(&g, &[(b, x), (d, x)]));
    let gorm = matches!(c.id, 28140 | 28141);
    assert_eq!(blocks(&g, &[(b, x)]), !gorm);
    assert_eq!(blocks(&g, &[(d, x)]), !gorm);
    assert_eq!(g.combat_choice_controller_for_blockers(), None);
    g.tap(d);
    assert!(blocks(&g, &[(b, x)]));
    g.tap(b);
    assert!(blocks(&g, &[]));
    if typed.is_some() {
        let z = body(&mut g, B);
        assert!(blocks(&g, &[]));
        g.untap(b);
        assert!(!blocks(&g, &[(z, x)]) && blocks(&g, &[(b, x), (z, x)]));
    }
}
fn lure(c: &Case) {
    let mut g = game();
    let a = body(&mut g, A);
    let b = body(&mut g, B);
    let d = body(&mut g, B);
    let x = match c.id {
        16034 => {
            spell(&mut g, &c.def, A, vec![Target::Object(a)]);
            a
        }
        32863 | 32864 => {
            let s = place(&mut g, &c.def, A);
            attach(&mut g, s, a);
            a
        }
        _ => place(&mut g, &c.def, A),
    };
    if matches!(c.id, 44900 | 50292 | 69685) {
        let y = place(&mut g, &c.def, A);
        start(&mut g, &[x, y]);
        assert!(!blocks(&g, &[(b, x)]));
        assert!(blocks(&g, &[(b, x), (d, y)]) && blocks(&g, &[(b, y), (d, x)]));
        return;
    }
    start(&mut g, &[x]);
    assert!(blocks(&g, &[(b, x), (d, x)]));
    assert!(!blocks(&g, &[(b, x)]));
    g.tap(d);
    assert!(blocks(&g, &[(b, x)]));
    give(&mut g, x, S::flying());
    assert!(blocks(&g, &[]));
    give(&mut g, b, S::reach());
    assert!(!blocks(&g, &[]));
    assert!(blocks(&g, &[(b, x)]));
}
fn assign(c: &Case) {
    let mut g = game();
    let a = body(&mut g, A);
    let y = body(&mut g, A);
    let b = body(&mut g, B);
    let marked = matches!(c.id, 40962 | 40964);
    let existing = marked.then(|| body(&mut g, B));
    if marked {
        g.tap(b);
    }
    let mut x = a;
    match c.id {
        13682 | 13684 => {
            let s = place(&mut g, &c.def, A);
            activate(&mut g, s, A, 1, vec![b]);
            resolve(&mut g);
        }
        65305 | 65309 | 65311 | 65313 | 73882 => {
            x = place(&mut g, &c.def, A);
            fund(&mut g, if c.id == 73882 { "3uu" } else { "g" });
            activate(&mut g, x, A, usize::from(c.id == 73882), vec![b]);
            resolve(&mut g);
        }
        31796 => spell(
            &mut g,
            &c.def,
            A,
            vec![Target::Object(b), Target::Object(a)],
        ),
        35442 | 35443 | 49914 | 49916 | 49917 | 49918 => spell(&mut g, &c.def, A, vec![]),
        _ => spell(&mut g, &c.def, A, vec![Target::Object(b)]),
    }
    if marked {
        assert!(
            !g.is_tapped(b),
            "Mark for Death must untap the marked creature"
        );
    }
    let d = existing.unwrap_or_else(|| body(&mut g, B));
    if c.id == 65313 {
        fund(&mut g, "g");
        activate(&mut g, x, A, 0, vec![d]);
        resolve(&mut g);
    }
    assert!(legal(&g, &[]));
    start(&mut g, &[x, y]);
    assert!(!blocks(&g, &[]));
    match c.id {
        35442 | 35443 => {
            assert!(blocks(&g, &[(b, x), (d, y)]) && blocks(&g, &[(b, y), (d, x)]));
            assert!(!blocks(&g, &[(b, x), (d, x)]));
        }
        49914 | 49916 | 49917 | 49918 => {
            assert!(!blocks(&g, &[(b, x)]));
            assert!(blocks(&g, &[(b, x), (d, y)]) && blocks(&g, &[(b, y), (d, x)]));
            g.tap(d);
            assert!(blocks(&g, &[(b, x)]));
        }
        65313 => {
            assert!(blocks(&g, &[(b, x), (d, x)]));
            assert!(!blocks(&g, &[(b, x), (d, y)]));
        }
        31796 | 65305 | 65309 | 65311 | 73882 => {
            assert!(blocks(&g, &[(b, x)]));
            assert!(!blocks(&g, &[(b, y)]));
            give(&mut g, x, S::flying());
            assert!(blocks(&g, &[]) && blocks(&g, &[(b, y)]));
        }
        _ => {
            assert!(blocks(&g, &[(b, x)]) && blocks(&g, &[(b, y)]));
            assert_eq!(g.combat_choice_controller_for_blockers(), None);
            if matches!(c.id, 40962 | 40964) {
                assert!(!blocks(&g, &[(b, x), (d, y)]));
            }
        }
    }
    g.tap(b);
    g.tap(d);
    assert!(blocks(&g, &[]));
}
fn force(c: &Case) {
    let mut g = table(3);
    if c.id == 72912 {
        let s = place(&mut g, &c.def, A);
        let x = body(&mut g, A);
        assert!(legal(&g, &[]) && may(&g, x, At::Player(B)));
        assert!(!may(&g, s, At::Player(B)));
        assert!(legal(&g, &[(s, At::Player(B)), (x, At::Player(C))]));
        g.tap(x);
        assert!(may(&g, s, At::Player(B)));
        return;
    }
    let x = match c.id {
        1157 => {
            let x = body(&mut g, A);
            spell(&mut g, &c.def, B, vec![Target::Player(A)]);
            assert_eq!(g.damage_on(x), 1);
            x
        }
        29325 | 32540 => {
            let x = body(&mut g, A);
            let s = place(&mut g, &c.def, B);
            attach(&mut g, s, x);
            x
        }
        25391 | 25392 | 66408 | 66409 | 74299 => {
            place(&mut g, &c.def, B);
            body(&mut g, A)
        }
        6224 | 6225 | 8963 | 13681 | 13683 | 27612 | 27613 | 30352 | 58628 => {
            let x = body(&mut g, A);
            let s = place(&mut g, &c.def, B);
            let pool = &mut g.player_mut(B).unwrap().mana_pool;
            match c.id {
                6224 | 6225 | 58628 => {
                    pool.colorless = 1;
                    pool.blue = 1;
                }
                8963 => pool.colorless = 2,
                30352 => {
                    pool.colorless = 2;
                    pool.red = 1;
                }
                _ => {}
            }
            activate(
                &mut g,
                s,
                B,
                0,
                if matches!(c.id, 6224 | 6225 | 27612 | 27613) {
                    vec![]
                } else {
                    vec![x]
                },
            );
            resolve(&mut g);
            x
        }
        _ => {
            let x = place(&mut g, &c.def, A);
            if c.id == 46145 {
                g.add_counters(x, P, 4).unwrap();
            }
            x
        }
    };
    assert!(!legal(&g, &[]));
    let w = pw(&mut g, B);
    assert!(
        may(&g, x, At::Player(B)) && may(&g, x, At::Player(C)) && may(&g, x, At::Planeswalker(w))
    );
    assert_eq!(g.combat_choice_controller_for_attackers(), None);
    for i in 0..3 {
        let mut h = g.clone();
        match i {
            0 => h.tap(x),
            1 => h.set_summoning_sick(x),
            _ => give(&mut h, x, S::cant_attack()),
        }
        let unable = i != 1 || !h.object_has_ability(x, &S::haste());
        assert_eq!(legal(&h, &[]), unable);
        assert_eq!(may(&h, x, At::Player(B)), !unable);
    }
    let prison = named("Ghostly Prison", "ghostly-prison");
    g.move_object_by_effect(w, Zone::Graveyard).unwrap();
    for p in [B, C] {
        place(&mut g, &prison, p);
    }
    fund(&mut g, "2");
    assert!(legal(&g, &[]), "player may decline to pay");
    if c.id == 34426 {
        let mut h = game();
        let x = body(&mut h, A);
        let b = place(&mut h, &c.def, B);
        start(&mut h, &[x]);
        assert!(!blocks(&h, &[]));
        h.tap(b);
        assert!(blocks(&h, &[]));
    }
}
fn cost(c: &Case) {
    let mut g = game();
    let x = body(&mut g, A);
    let w = pw(&mut g, B);
    let s = place(&mut g, &c.def, B);
    if matches!(c.id, 8202..=8204) {
        attach(&mut g, s, x);
    }
    if matches!(c.id, 45769 | 50436) {
        place(&mut g, &c.def, B);
    }
    if matches!(c.id, 45766 | 45769 | 45771) {
        let mut ds = vec![(x, At::Planeswalker(w))];
        if c.id == 45766 {
            ds.push((body(&mut g, A), At::Player(B)));
        }
        if c.id == 45771 {
            let mut h = g.clone();
            attack(&mut h, &ds);
            assert_eq!(h.player(A).unwrap().life, 18);
        }
        g.player_mut(A).unwrap().life = if c.id == 45771 { 1 } else { 3 };
        fund(&mut g, "w");
        attack(&mut g, &ds);
        assert_eq!(g.player(A).unwrap().life, 1);
        assert_eq!(g.player(A).unwrap().mana_pool.white, 0);
        return;
    }
    if c.id == 75398 {
        attack(&mut g, &[(x, At::Planeswalker(w))]);
        assert!(is_attacking(g.combat.as_ref().unwrap(), x));
        return;
    }
    let cost = match c.id {
        8202..=8204 => 3,
        50436 => 4,
        _ => 2,
    };
    for round in 0..if matches!(c.id, 8202 | 50435) { 2 } else { 1 } {
        if round == 1 {
            g.combat = None;
            g.untap(x);
        }
        g.mark_combat_phase_started();
        ready(&mut g);
        let mut short = g.clone();
        short.player_mut(A).unwrap().mana_pool.colorless = cost - 1;
        assert!(
            apply_attacker_declarations_with_dm(
                &mut short,
                &mut CombatState::default(),
                &mut TriggerQueue::new(),
                &[AttackerDeclaration {
                    creature: x,
                    target: At::Player(B)
                }],
                &mut First
            )
            .is_err()
        );
        g.player_mut(A).unwrap().mana_pool.colorless = cost;
        attack(&mut g, &[(x, At::Player(B))]);
        assert_eq!(g.player(A).unwrap().mana_pool.colorless, 0);
        assert!(g.stack.is_empty() && is_attacking(g.combat.as_ref().unwrap(), x));
    }
}
fn choice(c: &Case) {
    let mut g = table(3);
    let x = body(&mut g, A);
    let y = body(&mut g, A);
    give(&mut g, y, S::flying());
    let w = pw(&mut g, B);
    let mut ids = vec![x, y];
    let mut odric = None;
    let chooser = match c.id {
        41209..=41211 => {
            spell(&mut g, &c.def, C, vec![]);
            assert_eq!(g.combat_choice_controller_for_attackers(), Some(C));
            assert!(may(&g, x, At::Player(B)) && may(&g, x, At::Planeswalker(w)));
            C
        }
        46400 | 46402 => {
            let s = place(&mut g, &c.def, A);
            odric = Some(s);
            ids.extend([s, body(&mut g, A)]);
            A
        }
        _ => {
            for p in if c.id == 8906 { vec![C, A] } else { vec![A] } {
                let s = place(&mut g, &c.def, p);
                let pool = &mut g.player_mut(p).unwrap().mana_pool;
                pool.red = 2;
                pool.colorless = 3;
                activate(&mut g, s, p, 0, vec![]);
                resolve(&mut g);
                assert_eq!(g.combat_choice_controller_for_blockers(), Some(p));
            }
            A
        }
    };
    let b = body(&mut g, B);
    let q = start(&mut g, &ids);
    if let Some(s) = odric {
        assert_eq!(stack(&mut g, q, s), 1);
        resolve(&mut g);
    }
    assert_eq!(g.combat_choice_controller_for_blockers(), Some(chooser));
    assert!(blocks(&g, &[(b, x)]));
    assert!(!blocks(&g, &[(b, y)]));
    assert_eq!(blocks(&g, &[]), !matches!(c.id, 8904 | 8906 | 8908));
}
fn enabler(g: &mut GameState, c: &Case, p: PlayerId, s: ObjectId) -> ObjectId {
    let opp = if p == A { B } else { A };
    let (owner, z, n) = match c.id {
        23215 => return fighter(g, p, Subtype::Minotaur),
        31680 => return place(g, &c.def, p),
        42302 => return fighter(g, p, Subtype::Vampire),
        46652 | 46653 => return fighter(g, p, Subtype::Orc),
        39735 => {
            set(g, s, 1);
            return s;
        }
        39742 | 39744 => {
            let y = body(g, p);
            set(g, y, 1);
            return y;
        }
        46536 | 46537 => {
            body(g, p);
            body(g, p);
            return body(g, p);
        }
        53004 | 53005 => (opp, Zone::Graveyard, 8),
        53794 | 53795 => {
            let y = body(g, p);
            set(g, y, 4);
            return y;
        }
        54364 => (p, Zone::Graveyard, 5),
        69383 => {
            let eq = place(g, &named("Bonesplitter", "bonesplitter"), p);
            attach(g, eq, s);
            return eq;
        }
        72184 | 72185 if p == A => (opp, Zone::Graveyard, 7),
        72185 => (p, Zone::Hand, 4),
        74175 => {
            change(g, s, Modification::AddSubtypes(vec![Subtype::Knight]));
            return s;
        }
        74176 => return fighter(g, p, Subtype::Soldier),
        _ => unreachable!(),
    };
    for _ in 1..n {
        filler(g, owner, T::Land, z);
    }
    filler(g, owner, T::Land, z)
}
fn threshold(c: &Case) {
    if !matches!(c.id, 23215 | 31680 | 42302 | 46652 | 46653 | 53005) {
        let mut g = game();
        let s = place(&mut g, &c.def, A);
        let target = if c.id == 72184 {
            At::Planeswalker(pw(&mut g, B))
        } else {
            At::Player(B)
        };
        assert!(!may(&g, s, target.clone()));
        let y = enabler(&mut g, c, A, s);
        assert!(may(&g, s, target.clone()));
        attack(&mut g, &[(s, target)]);
        if y != s {
            g.move_object_by_effect(y, Zone::Library).unwrap();
        }
        assert!(is_attacking(g.combat.as_ref().unwrap(), s));
    }
    if matches!(
        c.id,
        23215 | 31680 | 42302 | 46536 | 46652 | 46653 | 53005 | 53794 | 69383 | 72185
    ) {
        let mut g = game();
        let s = place(&mut g, &c.def, B);
        let a = body(&mut g, A);
        start(&mut g, &[a]);
        assert!(!blocks(&g, &[(s, a)]));
        let y = enabler(&mut g, c, B, s);
        g.refresh_continuous_state().unwrap();
        if c.id == 31680 {
            assert!(blocks(&g, &[(s, a), (y, a)]));
        }
        lock(&mut g, a, s);
        g.move_object_by_effect(y, Zone::Library).unwrap();
        assert!(get_blockers(g.combat.as_ref().unwrap(), a).contains(&s));
    }
}
fn restrict(g: &mut GameState, c: &Case, x: ObjectId) {
    match c.id {
        1530 | 8507 => {
            let s = place(g, &c.def, A);
            if c.id == 8507 {
                g.add_counters(s, CounterType::Gem, 1).unwrap();
            }
            fund(g, "1");
            activate(g, s, A, 0, vec![x]);
            resolve(g);
        }
        8112 => {
            let s = place(g, &c.def, A);
            attach(g, s, x);
        }
        6912 | 10882 => {
            filler(g, A, T::Land, Zone::Library);
            spell(g, &c.def, A, vec![Target::Object(x)]);
        }
        _ => unreachable!(),
    }
}
fn late(c: &Case) {
    if matches!(c.id, 1530 | 8112 | 8507 | 10882) {
        let mut g = game();
        let a = body(&mut g, A);
        let mut before = g.clone();
        restrict(&mut before, c, a);
        assert!(!may(&before, a, At::Player(B)));
        start(&mut g, &[a]);
        restrict(&mut g, c, a);
        assert!(is_attacking(g.combat.as_ref().unwrap(), a));
    }
    if c.id == 10882 {
        return;
    }
    let mut g = game();
    let a = body(&mut g, A);
    let b = body(&mut g, B);
    let s = if matches!(c.id, 10322 | 10668 | 10669) {
        place(&mut g, &c.def, A)
    } else {
        a
    };
    if c.id == 10322 {
        fund(&mut g, "3g");
        activate(&mut g, s, A, 0, vec![]);
        resolve(&mut g);
    }
    let x = if c.id == 10322 { s } else { a };
    start(&mut g, &[x]);
    assert!(blocks(&g, &[(b, x)]));
    for past in [false, true] {
        let mut h = g.clone();
        if past {
            lock(&mut h, x, b);
        }
        match c.id {
            10322 => set(&mut h, b, 2),
            10668 | 10669 => set(&mut h, s, 4),
            _ => restrict(&mut h, c, b),
        }
        if past {
            assert!(get_blockers(h.combat.as_ref().unwrap(), x).contains(&b));
        } else {
            assert!(!blocks(&h, &[(b, x)]));
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "one" => one(c),
        "lure" => lure(c),
        "assign" => assign(c),
        "force" => force(c),
        "cost" => cost(c),
        "choice" => choice(c),
        "threshold" => threshold(c),
        "late" => late(c),
        _ => unreachable!(),
    }
}
