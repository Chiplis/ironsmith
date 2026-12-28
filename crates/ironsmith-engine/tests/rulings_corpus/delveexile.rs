//! Card characteristics before and after exile, and graveyard costs.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind,
    CardType::*,
    ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, StackEntry, Step, Subtype, Supertype,
    Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    effects::{ApplyContinuousEffect, RuntimeModification},
    game_loop::{
        build_target_assignments, drain_pending_trigger_events_with_dm,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with,
    },
    grant_registry::{GrantSource, PlayFromConstraints},
    object::AttachmentTarget::Object,
};
fn real(name: &str) -> CardDefinition {
    subject(&json!({"route":name.to_lowercase().replace('\'',"-").replace(',',"").replace(' ',"-"),"faces":[name]}))
        .remove(0)
}
fn piece(types: &[CardType]) -> CardDefinition {
    let b = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(types.to_vec())
        .mana_cost(ManaCost::from_generic(1));
    if types.contains(&Creature) {
        b.power_toughness(PowerToughness::fixed(1, 4)).build()
    } else {
        b.build()
    }
}
fn add(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, p, Zone::Battlefield)
}
fn unit(g: &mut GameState, p: PlayerId) -> ObjectId {
    add(g, p, &piece(&[Creature]))
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let id = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(id, A, EffectTarget::Specific(x), m).until(Until::Forever),
    );
    g.refresh_continuous_state().unwrap();
}
fn ability(g: &mut GameState, x: ObjectId, act: bool, index: usize, ts: Vec<Target>) {
    let (i, p) = g
        .current_abilities(x)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(t) if act => Some((i, t.effects)),
            AbilityKind::Triggered(t) if !act => Some((i, t.effects)),
            _ => None,
        })
        .nth(index)
        .unwrap();
    let mut e = StackEntry::ability(x, A, p.clone())
        .with_ability_index(i)
        .with_source_info(
            g.object(x).unwrap().stable_id,
            g.object(x).unwrap().name.to_string(),
        );
    if !ts.is_empty() {
        let req = requirements(g, &p, A, Some(x), None);
        e.target_assignments = build_target_assignments(&req, &ts, 0).unwrap();
        e.targets = ts;
    }
    g.push_to_stack(e);
}
fn place(g: &mut GameState, d: &CardDefinition, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, p, z)
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    // Duration-end returns need a decision maker for entry choices.
    drain_pending_trigger_events_with_dm(g, &mut q, &mut Choose(true)).unwrap();
    q
}
fn hits(q: &TriggerQueue, x: ObjectId) -> usize {
    q.entries.iter().filter(|e| e.source == x).count()
}
fn top(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    place(g, d, p, Zone::Library)
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
struct Choose(bool);
impl DecisionMaker for Choose {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 && c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|i| i.legal)
            .map(|i| i.id)
            .take(c.min.max(usize::from(self.0)))
            .collect()
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        c.options
            .iter()
            .filter(|i| i.legal)
            .map(|i| i.index)
            .take(c.min.max(usize::from(self.0)))
            .collect()
    }
}
fn choose(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(g, &mut Choose(yes))
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}

fn options(g: &GameState, x: ObjectId) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
        .collect()
}
fn use_one(g: &mut GameState, x: ObjectId) {
    let a = options(g, x)
        .into_iter()
        .next()
        .expect("payable activation");
    act(g, A, a, &mut First).unwrap();
}
fn fire(g: &mut GameState, id: ObjectId, active: bool, i: usize, target: Option<ObjectId>) {
    ability(
        g,
        id,
        active,
        i,
        target.into_iter().map(Target::Object).collect(),
    );
    choose(g, true);
}
fn finish(g: &mut GameState) {
    for _ in 0..10 {
        if g.stack.is_empty() {
            return;
        }
        resolve(g);
    }
    panic!("undrained stack");
}
fn cast(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) -> ObjectId {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    let mut e = StackEntry::new(id, p).with_targets(ts);
    if !e.targets.is_empty() {
        let req = requirements(g, d.spell_effect.as_ref().unwrap(), p, Some(id), None);
        e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
    }
    g.push_to_stack(e);
    id
}

fn die(g: &mut GameState, x: ObjectId) -> ObjectId {
    g.move_object_by_effect(x, Zone::Graveyard).unwrap()
}
fn drain(g: &mut GameState) {
    let q = pending(g);
    stack(g, q);
    finish(g);
}
fn sba(g: &mut GameState) {
    for _ in 0..6 {
        if !ironsmith::apply_state_based_actions(g).unwrap() {
            return;
        }
    }
    panic!("state-based actions failed to settle")
}
fn attach(g: &mut GameState, id: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(id, Object(x)));
    g.refresh_continuous_state().unwrap();
}
fn animate(g: &mut GameState, x: ObjectId) {
    for m in [
        Modification::AddCardTypes(vec![Creature]),
        Modification::SetPowerToughness {
            power: 3.into(),
            toughness: 3.into(),
            sublayer: ironsmith::continuous::PtSublayer::Setting,
        },
    ] {
        let src = g.new_object_id();
        g.effect_store.continuous_effects.add_effect(
            ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
        );
    }
    g.refresh_continuous_state().unwrap();
    assert!(g.object_has_card_type(x, Creature));
}
fn arrive(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    let x = place(g, d, p, Zone::Hand);
    let k = g.object(x).unwrap().stable_id;
    let e = g
        .move_object_with_etb_processing(x, Zone::Battlefield)
        .unwrap();
    assert!(!e.pending && e.programs.is_empty());
    g.refresh_continuous_state().unwrap();
    let y = g.find_object_by_stable_id(k).unwrap();
    assert!(g.battlefield.contains(&y));
    y
}
fn action(g: &GameState, p: PlayerId, id: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| {
            matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id)
                || matches!(a,LegalAction::PlayLand{land_id} if *land_id==id)
        })
}
fn legal(g: &GameState, id: ObjectId) -> bool {
    action(g, A, id).is_some()
}
fn probe(ty: CardType, n: u32) -> CardDefinition {
    let b = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![ty])
        .mana_cost(ManaCost::from_generic(n));
    match ty {
        CardType::Creature => b.power_toughness(PowerToughness::fixed(2, 3)),
        CardType::Instant | CardType::Sorcery => b.with_spell_effect(vec![Effect::gain_life(1)]),
        _ => b,
    }
    .build()
}

struct Aim(Target);
impl DecisionMaker for Aim {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        assert!(
            c.requirements
                .iter()
                .any(|r| r.legal_targets.contains(&self.0)),
            "target not offered"
        );
        vec![self.0]
    }
}
fn target(g: &mut GameState, t: Target) {
    let mut q = pending(g);
    put_triggers_on_stack_with_dm(g, &mut q, &mut Aim(t)).unwrap();
    assert_eq!(g.stack.last().unwrap().targets, vec![t]);
}
fn mutate(g: &mut GameState, y: ObjectId, n: i32) {
    change(
        g,
        y,
        Modification::ModifyPowerToughness {
            power: n,
            toughness: n,
        },
    );
}
fn permit(g: &mut GameState, x: ObjectId) {
    let src = g.new_object_id();
    let z = g.object(x).unwrap().zone;
    g.effect_store.grant_registry.grant_play_from_to_card(
        x,
        z,
        A,
        PlayFromConstraints::default(),
        GrantSource::Effect {
            source_id: src,
            expires_end_of_turn: g.turn.turn_number,
        },
    );
}
fn copy_as(g: &mut GameState, id: ObjectId, other: ObjectId) {
    let e = Effect::new(ApplyContinuousEffect::new_runtime(
        EffectTarget::Specific(id),
        RuntimeModification::CopyOf {
            source: ChooseSpec::SpecificObject(other),
            preserve_source_abilities: false,
            name_override: None,
            name_override_surface: None,
            add_supertypes: vec![],
            copy_exception_surface: None,
        },
        Until::EndOfTurn,
    ));
    g.push_to_stack(StackEntry::ability(id, A, vec![e]));
    resolve(g);
    assert_eq!(g.current_name(id), g.current_name(other));
}
fn key(g: &GameState, id: ObjectId) -> ironsmith::ids::StableId {
    g.object(id).unwrap().stable_id
}
fn get(g: &GameState, k: ironsmith::ids::StableId, z: Zone) -> ObjectId {
    let x = g.find_object_by_stable_id(k).unwrap();
    assert_eq!(g.object(x).unwrap().zone, z);
    x
}
fn damage(g: &mut GameState, src: ObjectId) {
    use ironsmith::{
        TriggerEvent,
        events::{DamageEvent, DamageTarget, EventCause},
    };
    let ev = TriggerEvent::new_with_provenance(
        DamageEvent::with_cause(
            src,
            DamageTarget::Player(B),
            2,
            true,
            EventCause::combat_damage(src),
        ),
        Default::default(),
    );
    let mut q = TriggerQueue::new();
    q.entries.extend(ironsmith::check_triggers(g, &ev));
    stack(g, q);
}
fn play(g: &mut GameState, x: ObjectId) {
    let a = action(g, A, x).expect("expected permission to play");
    act(g, A, a, &mut First).unwrap();
}
use CounterType::PlusOnePlusOne as Plus;
use Zone::{Battlefield as F, Exile as X, Graveyard as G, Hand as H, Stack as S};
fn stat(g: &GameState, x: ObjectId, p: i32, t: i32) {
    assert_eq!(
        (g.current_power(x), g.current_toughness(x)),
        (Some(p), Some(t))
    );
}
fn ent(g: &mut GameState, x: ObjectId, dm: &mut dyn DecisionMaker) -> ObjectId {
    let k = key(g, x);
    let e = g.move_object_with_etb_processing_with_dm(x, F, dm).unwrap();
    assert!(!e.pending && e.programs.is_empty());
    g.refresh_continuous_state().unwrap();
    get(g, k, F)
}
fn agony(c: &Case) {
    let mut g = game();
    let (cards, n): (&[&str], u32) = match c.id {
        20293 => (
            &[
                "Force of Will",
                "Air Elemental",
                "Grizzly Bears",
                "Kavu Titan",
            ],
            2,
        ),
        20295 => (
            &["Ancestral Vision", "Lotus Bloom", "Ornithopter", "Memnite"],
            1,
        ),
        20296 => (
            &["Rakdos Cackler", "Deathmark", "Shock", "Rakdos Cackler"],
            3,
        ),
        20297 => (&["Forest", "Island", "Shock"], 2),
        _ => (&["Ral's Outburst", "Shock"], 2),
    };
    for d in cards {
        place(&mut g, &real(d), A, G);
    }
    if c.id == 20298 {
        let fs = subject(&json!({"route":"fire-ice","faces":["Fire","Ice"]}));
        for f in &fs {
            g.register_linked_face_definition(f);
        }
        place(&mut g, &fs[0], A, G);
    }
    place(&mut g, &real("Serra Angel"), B, G);
    let x = place(&mut g, &c.def, A, if c.id == 20297 { G } else { H });
    let y = ent(&mut g, x, &mut First);
    assert_eq!(g.counter_count(y, Plus), n);
}
struct Pick {
    want: ObjectId,
    yes: bool,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.yes && c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut v = c
            .candidates
            .iter()
            .filter(|d| d.legal)
            .map(|d| d.id)
            .collect::<Vec<_>>();
        v.sort_by_key(|x| *x != self.want);
        v.truncate(if self.yes {
            c.max.unwrap_or(2).min(2)
        } else {
            c.min
        });
        v
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        // Copy choices include an explicit "don't copy" option first.
        // Pick the requested source, including the ordered exile pair.
        if self.yes && let Some(choice) = c.options.iter().find(|o| o.legal && o.object_id == Some(self.want)) {
            return vec![choice.index];
        }
        c.options
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.index)
            .take(c.min.max(usize::from(self.yes)))
            .collect()
    }
}
fn mime(c: &Case) {
    for same in [false, true] {
        let mut g = game();
        let m = c.id >= 67000;
        let d = real(match c.id {
            67213 => "Phantom Centaur",
            67215 | 7509 => "Elvish Visionary",
            _ => "Grizzly Bears",
        });
        let x = place(&mut g, &d, A, G);
        let kx = key(&g, x);
        let y = if m && c.id != 67216 {
            Some(place(
                &mut g,
                &real("Serra Angel"),
                if same { A } else { B },
                G,
            ))
        } else {
            None
        };
        let v = cast(&mut g, &c.def, A, vec![]);
        let k = key(&g, v);
        let want = if c.id == 67217 && same { y.unwrap() } else { x };
        resolve_stack_entry_with(&mut g, &mut Pick{want,yes:c.id!=7510}).unwrap().expect_complete();
        g.refresh_continuous_state().unwrap();
        let z = get(&g, k, F);
        if matches!(c.id, 7510 | 67216) {
            assert!(g.exile.is_empty());
            stat(&g, z, 0, 0);
            sba(&mut g);
            get(&g, k, G);
            continue;
        }
        assert_eq!(g.exile.len(), if m { 2 } else { 0 });
        get(&g, kx, if m { X } else { G });
        assert_eq!(
            g.current_name(z).as_deref(),
            Some(if want == x {
                d.card.name.as_str()
            } else {
                "Serra Angel"
            })
        );
        assert_eq!(
            g.counter_count(z, Plus),
            match c.id {
                7509 => 0,
                67213 => 7,
                67217 if same => 2,
                _ => 4,
            }
        );
        if matches!(c.id, 7509 | 67215) {
            top(&mut g, A, &real("Island"));
            drain(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
    }
}
fn set_pt(g: &mut GameState, x: ObjectId, n: i32) {
    change(
        g,
        x,
        Modification::SetPowerToughness {
            power: n.into(),
            toughness: n.into(),
            sublayer: ironsmith::continuous::PtSublayer::Setting,
        },
    );
}
fn mv(g: &GameState, x: ObjectId) -> u32 {
    ironsmith::UnifiedObjectSnapshot::from_object_id(g, x)
        .unwrap()
        .mana_value()
}
fn triad(c: &Case) {
    let mut g = game();
    if matches!(c.id, 66617 | 66624) {
        let s = add(&mut g, A, &c.def);
        let x = unit(&mut g, A);
        let y = unit(&mut g, B);
        if c.id == 66617 {
            mutate(&mut g, x, 2);
            g.add_counters(x, Plus, 1).unwrap();
        } else {
            set_pt(&mut g, x, 3);
        }
        let z = place(&mut g, &probe(Artifact, 30), A, G);
        let k = key(&g, z);
        use_one(&mut g, s);
        get(&g, k, X);
        resolve(&mut g);
        stat(&g, y, 1, 4);
        let late = unit(&mut g, A);
        stat(&g, late, 9, 9);
        if c.id == 66617 {
            stat(&g, x, 12, 12);
            mutate(&mut g, x, -1);
            stat(&g, x, 11, 11);
        } else {
            stat(&g, x, 9, 9);
            set_pt(&mut g, x, 5);
            stat(&g, x, 5, 5);
        }
        return;
    }
    let from = c.id == 66625;
    let x = place(&mut g, &c.def, A, if from { G } else { H });
    let k = key(&g, x);
    if from {
        permit(&mut g, x);
    }
    let n = c.def.card.mana_cost.as_ref().unwrap().mana_value();
    assert_eq!(mv(&g, x), n);
    for _ in 0..3 {
        place(&mut g, &probe(Artifact, 1), A, G);
    }
    place(&mut g, &probe(Creature, 1), A, G);
    assert_eq!(mv(&g, x), n);
    g.player_mut(A)
        .unwrap()
        .mana_pool
        .add(ironsmith::ManaSymbol::Colorless, n - 3);
    play(&mut g, x);
    let cast = get(&g, k, S);
    assert_eq!(mv(&g, cast), n);
    assert_eq!(g.object(cast).unwrap().mana_spent_to_cast.total(), n - 3);
}
fn funeral(c: &Case) {
    let mut g = game();
    let d = CardDefinitionBuilder::new(CardId::new(), "Regent")
        .card_types(vec![Creature])
        .supertypes(vec![Supertype::Legendary])
        .mana_cost(ManaCost::from_generic(3))
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    let t = place(&mut g, &d, A, G);
    let k = key(&g, t);
    let x = place(&mut g, &d, A, H);
    let kx = key(&g, x);
    for _ in 0..3 {
        top(&mut g, A, &real("Island"));
    }
    let s = add(&mut g, A, &c.def);
    fire(&mut g, s, false, 0, Some(t));
    let ex = get(&g, k, X);
    fund(&mut g, "2");
    assert!(legal(&g, x));
    let mut h = g.clone();
    die(&mut h, ex);
    assert!(!legal(&h, x));
    play(&mut g, x);
    let y = get(&g, kx, S);
    assert_eq!(mv(&g, y), 3);
    assert_eq!(g.object(y).unwrap().mana_cost_owned(), d.card.mana_cost);
    assert_eq!(g.object(y).unwrap().mana_spent_to_cast.total(), 2);
}
fn locked(c: &Case) {
    let mut g = game();
    let mut donor = CardDefinitionBuilder::new(CardId::new(), "Sacrificial source")
        .card_types(vec![Artifact])
        .taps_for(ironsmith::ManaSymbol::Colorless)
        .build();
    let AbilityKind::Activated(a) = &mut donor.abilities[0].kind else {
        panic!()
    };
    a.mana_cost = ironsmith::TotalCost::from_costs(vec![
        ironsmith::costs::Cost::tap(),
        ironsmith::costs::Cost::sacrifice_self(),
    ]);
    let s = add(&mut g, A, &donor);
    let ks = key(&g, s);
    let x = place(&mut g, &c.def, A, H);
    let k = key(&g, x);
    let n = mv(&g, x);
    g.player_mut(A)
        .unwrap()
        .mana_pool
        .add(ironsmith::ManaSymbol::Colorless, n - 1);
    play(&mut g, x);
    get(&g, ks, G);
    let y = get(&g, k, S);
    assert_eq!(g.object(y).unwrap().mana_spent_to_cast.total(), n);
}
fn imprint(c: &Case) {
    let mut g = game();
    let blade = c.id < 20000;
    let s = add(&mut g, A, &c.def);
    let w = if blade {
        let x = unit(&mut g, A);
        attach(&mut g, s, x);
        x
    } else {
        s
    };
    let y = match c.id {
        18077 | 48909 => {
            let y = add(&mut g, B, &real("Forest"));
            animate(&mut g, y);
            y
        }
        18078 | 48908 => add(&mut g, A, &real("Battle Squadron")),
        _ => add(&mut g, B, &real("Grizzly Bears")),
    };
    let k = key(&g, y);
    if c.id == 48910 {
        let a = add(&mut g, A, &real("Holy Strength"));
        let e = add(&mut g, B, &real("Leonin Scimitar"));
        attach(&mut g, a, y);
        attach(&mut g, e, y);
        g.add_counters(y, Plus, 1).unwrap();
        stat(&g, y, 5, 6);
    }
    fire(&mut g, s, false, 0, Some(y));
    get(&g, k, X);
    match c.id {
        18076 => {
            stat(&g, w, 3, 4);
            let z = add(&mut g, B, &real("Serra Angel"));
            fire(&mut g, s, false, 0, Some(z));
            stat(&g, w, 7, 4);
        }
        18077 => stat(&g, w, 1, 4),
        18078 => {
            stat(&g, w, 2, 4);
            unit(&mut g, A);
            stat(&g, w, 3, 4);
        }
        48908 => {
            stat(&g, w, 4, 4);
            unit(&mut g, A);
            stat(&g, w, 5, 5);
        }
        48909 => stat(&g, w, 3, 3),
        _ => stat(&g, w, 5, 5),
    }
}
fn curie(c: &Case) {
    let mut g = game();
    let s = add(&mut g, A, &c.def);
    let t = add(&mut g, A, &real(if c.id == 14633 { "Master of Etherium" } else { "Myr Enforcer" }));
    let k = key(&g, t);
    if c.id == 14630 {
        let y = add(&mut g, A, &real("Juggernaut"));
        copy_as(&mut g, t, y);
    }
    if c.id == 14633 {
        // Keep a second artifact without another Master providing +1/+1.
        add(&mut g, A, &real("Sol Ring"));
    }
    g.tap(t);
    g.add_counters(t, Plus, 3).unwrap();
    mutate(&mut g, t, 2);
    fund(&mut g, "1u");
    let a = options(&g, s).remove(0);
    act(&mut g, A, a, &mut Pick { want: t, yes: true }).unwrap();
    get(&g, k, X);
    resolve(&mut g);
    g.refresh_continuous_state().unwrap();
    assert!(!g.is_tapped(s));
    assert_eq!(g.counter_count(s, Plus), 0);
    let n = match c.id {
        14630 => {
            stat(&g, s, 5, 3);
            5
        }
        14633 => {
            stat(&g, s, 2, 2);
            2
        }
        14635 => {
            set_pt(&mut g, s, 3);
            3
        }
        _ => {
            stat(&g, s, 4, 4);
            4
        }
    };
    mutate(&mut g, s, 1);
    g.add_counters(s, Plus, 1).unwrap();
    for _ in 0..9 {
        top(&mut g, A, &real("Island"));
    }
    damage(&mut g, s);
    resolve(&mut g);
    assert_eq!(g.player(A).unwrap().hand.len(), n);
}
fn lazav(c: &Case) {
    let mut g = game();
    let s = add(&mut g, A, &c.def);
    let x = add(&mut g, B, &real("Thragtusk"));
    let k = key(&g, x);
    mutate(&mut g, x, 2);
    g.add_counters(x, Plus, 4).unwrap();
    die(&mut g, x);
    drain(&mut g);
    assert!(pending(&mut g).entries.is_empty());
    let life = g.player(A).unwrap().life;
    mutate(&mut g, s, 2);
    g.add_counters(s, Plus, 1).unwrap();
    fire(&mut g, s, false, 0, None);
    get(&g, k, X);
    assert_eq!(g.current_name(s).as_deref(), Some("Thragtusk"));
    stat(&g, s, 9, 7);
    assert_eq!(g.counter_count(s, Plus), 2);
    assert!(pending(&mut g).entries.is_empty());
    assert_eq!(g.player(A).unwrap().life, life);
}
fn taxi(c: &Case) {
    let mut g = game();
    let ace = add(&mut g, A, &real("Gearshift Ace"));
    let y = unit(&mut g, A);
    let copy = c.id == 16637;
    if copy {
        place(&mut g, &real("Grizzly Bears"), B, G);
    }
    let x = place(&mut g, &c.def, A, H);
    let s = ent(&mut g, x, &mut First);
    use_one(&mut g, s);
    assert!(g.is_tapped(ace) && g.is_tapped(y));
    assert_eq!(hits(&pending(&mut g), ace), 0);
    resolve(&mut g);
    assert_eq!(g.object_has_card_type(s, Creature), copy);
    assert!(g.object_has_card_type(s, Artifact));
    assert!(g.current_has_subtype(s, Subtype::Vehicle));
    if copy {
        stat(&g, s, 2, 2);
    }
}
fn griffin(c: &Case) {
    for z in [H, X] {
        let mut g = game();
        let x = place(&mut g, &c.def, A, z);
        let k = key(&g, x);
        assert!(!legal(&g, x));
        fund(&mut g, "2uu");
        assert!(options(&g, x).is_empty());
        assert!(legal(&g, x));
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::BeginCombat);
        assert!(!legal(&g, x));
        g.turn.phase = Phase::FirstMain;
        g.turn.step = None;
        play(&mut g, x);
        get(&g, k, S);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        resolve(&mut g);
        get(&g, k, F);
    }
}
fn counters(c: &Case) {
    let mut g = game();
    let slime = c.id > 60000;
    let d = if slime {
        real("Scavenging Ooze")
    } else {
        real("Shock")
    };
    place(&mut g, &d, A, G);
    place(&mut g, &c.def, A, X);
    let hidden = place(&mut g, &d, A, X);
    assert!(g.set_face_down(hidden));
    place(&mut g, &d, B, X);
    place(&mut g, &real("Forest"), A, G);
    let x = cast(&mut g, &c.def, A, vec![]);
    let k = key(&g, x);
    resolve(&mut g);
    get(&g, k, G);
    let tok = g.battlefield[0];
    assert_eq!(g.counter_count(tok, Plus), if slime { 4 } else { 3 });
}
fn cemetery(c: &Case) {
    for matches in [false, true] {
        let mut g = game();
        let s = add(&mut g, A, &c.def);
        let d = CardDefinitionBuilder::new(CardId::new(), "Historical")
            .card_types(vec![Artifact])
            .supertypes(vec![Supertype::Legendary])
            .mana_cost(ManaCost::from_generic(2))
            .build();
        for _ in 0..if c.id == 10475 { 2 } else { 1 } {
            let id = place(&mut g, &d, B, G);
            let k = key(&g, id);
            fire(&mut g, s, false, 0, None);
            get(&g, k, X);
        }
        let mut t = probe(if matches { Artifact } else { Creature }, 2);
        if !matches {
            t.card.supertypes.push(Supertype::Legendary);
        }
        let x = place(&mut g, &t, A, if c.id == 10471 { Zone::Library } else { H });
        if c.id == 10474 || c.id == 10475 {
            assert!(!legal(&g, x));
            fund(&mut g, "1");
            assert_eq!(legal(&g, x), matches);
            continue;
        }
        fund(&mut g, "2");
        if c.id == 10471 {
            assert_eq!(legal(&g, x), matches);
            continue;
        }
        play(&mut g, x);
        let q = pending(&mut g);
        let already = g.stack.len() - 1;
        assert_eq!(hits(&q, s) + already, usize::from(matches));
        stack(&mut g, q);
        if matches {
            resolve(&mut g);
            if c.id == 10470 {
                assert_eq!(g.player(A).unwrap().life, 18);
            } else {
                assert!(
                    g.battlefield
                        .iter()
                        .any(|&i| g.current_has_subtype(i, Subtype::Human))
                );
            }
        }
    }
}
fn storm(c: &Case) {
    for snow in [false, true] {
        let mut g = game();
        let s = add(&mut g, A, &c.def);
        let n = g.current_power(s).unwrap();
        let x = top(
            &mut g,
            A,
            &real(if snow {
                "Snow-Covered Island"
            } else {
                "Island"
            }),
        );
        let k = key(&g, x);
        fund(&mut g, "u");
        let mut actions = options(&g, s);
        assert_eq!(actions.len(), 2);
        assert!(g.player(A).unwrap().library.contains(&x));
        let mut h = g.clone();
        act(&mut h, A, actions.remove(0), &mut First).unwrap();
        get(&h, k, X);
        resolve(&mut h);
        assert!(h.is_tapped(s));
        act(&mut g, A, actions.remove(0), &mut First).unwrap();
        get(&g, k, X);
        resolve(&mut g);
        assert!(!g.is_tapped(s));
        assert_eq!(g.current_power(s), Some(n + i32::from(snow)));
    }
}
fn grimoire(c: &Case) {
    let mut g = game();
    let s = add(&mut g, A, &c.def);
    let x = place(&mut g, &real("Island"), A, G);
    let k = key(&g, x);
    fund(&mut g, "4");
    let mut h = g.clone();
    add(&mut h, B, &real("Leyline of Sanctity"));
    h.refresh_continuous_state().unwrap();
    if c.id == 48903 {
        assert!(options(&h, s).is_empty());
    }
    use_one(&mut g, s);
    assert_eq!(g.stack.last().unwrap().targets, vec![Target::Player(B)]);
    resolve(&mut g);
    get(&g, k, X);
    assert!(g.player(A).unwrap().hand.is_empty());
}
fn delve(c: &Case) {
    let mut g = game();
    let x = place(&mut g, &c.def, A, H);
    let cost = c.def.card.mana_cost.as_ref().unwrap();
    for n in 0..=6 {
        let paid =
            ironsmith::decision::calculate_delve_exile_count(&g, A, g.object(x).unwrap(), cost);
        assert_eq!(paid, n.min(4));
        place(&mut g, &real("Serra Angel"), A, G);
    }
    fund(&mut g, "bb");
    play(&mut g, x);
    assert_eq!(g.exile.len(), 4);
    assert_eq!(g.player(A).unwrap().graveyard.len(), 3);
}
fn faceup(c: &Case) {
    for owner in [A, B] {
        let mut g = game();
        let hidden = place(&mut g, &real("Forest"), owner, X);
        assert!(g.set_face_down(hidden));
        let x = place(&mut g, &real("Island"), owner, X);
        let k = key(&g, x);
        if c.id == 53986 {
            arrive(&mut g, A, &c.def);
            target(&mut g, Target::Object(x));
            resolve(&mut g);
            get(&g, k, Zone::Library);
        } else {
            let spell = place(&mut g, &c.def, A, H);
            fund(&mut g, "w");
            play(&mut g, spell);
            assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(x)]);
            resolve(&mut g);
            get(&g, k, G);
        }
        assert!(g.exile.contains(&hidden));
    }
}
fn devour(c: &Case) {
    let mut g = game();
    let s = add(&mut g, A, &c.def);
    let k = key(&g, s);
    top(&mut g, A, &probe(Artifact, 6));
    use_one(&mut g, s);
    resolve(&mut g);
    assert_eq!(g.current_power(s), Some(7));
    let check = |g: &mut GameState| {
        let mut q = TriggerQueue::new();
        ironsmith::check_and_apply_sbas(g, &mut q).unwrap();
        let n = hits(&q, s);
        stack(g, q);
        n
    };
    assert_eq!(check(&mut g), 1);
    assert_eq!(check(&mut g), 0);
    let id = g.stack[0].target_id();
    let from = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        from,
        B,
        vec![Effect::counter(ChooseSpec::SpecificObject(id))],
    ));
    resolve(&mut g);
    assert!(g.stack.is_empty());
    assert_eq!(check(&mut g), 1);
    mutate(&mut g, s, -1);
    assert_eq!(g.current_power(s), Some(6));
    resolve(&mut g);
    get(&g, k, G);
}

pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "agony" => agony(c),
        "mime" => mime(c),
        "triad" => triad(c),
        "locked" => locked(c),
        "funeral" => funeral(c),
        "imprint" => imprint(c),
        "curie" => curie(c),
        "lazav" => lazav(c),
        "taxi" => taxi(c),
        "griffin" => griffin(c),
        "counters" => counters(c),
        "cemetery" => cemetery(c),
        "storm" => storm(c),
        "grimoire" => grimoire(c),
        "delve" => delve(c),
        "faceup" => faceup(c),
        "devour" => devour(c),
        _ => unreachable!(),
    }
}
