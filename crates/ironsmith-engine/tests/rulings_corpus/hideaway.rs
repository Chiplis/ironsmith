//! Observe private looks separately from public reveals. Entry triggers use
//! physical zone changes so that linked objects and controller history matter.
use super::*;
use ironsmith::{
    ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, ObjectFilter,
    PlayerFilter, StackEntry, Subtype, Supertype, Target, TriggerEvent, TriggerQueue, Until,
    check_triggers,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectObjectsContext, TargetsContext, ViewCardsContext},
    effects::{MoveToZoneEffect, SearchLibrarySlot},
    events::{DamageEvent, DamageTarget, EventCause},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
};
#[derive(Default)]
struct Observe {
    private: Vec<(PlayerId, Vec<ObjectId>)>,
    public: Vec<(PlayerId, Vec<ObjectId>)>,
    target: Option<PlayerId>,
}
impl DecisionMaker for Observe {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(p) = self.target {
            let t = Target::Player(p);
            assert!(c.requirements[0].legal_targets.contains(&t));
            vec![t]
        } else {
            First.decide_targets(g, c)
        }
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        First.decide_objects(g, c)
    }
    fn view_cards(
        &mut self,
        _: &GameState,
        viewer: PlayerId,
        ids: &[ObjectId],
        ctx: &ViewCardsContext,
    ) {
        if ctx.public {
            self.public.push((viewer, ids.to_vec()));
        } else {
            self.private.push((viewer, ids.to_vec()));
        }
    }
}

fn named(name: &str, route: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn resolve(g: &mut GameState, dm: &mut Observe) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn play(g: &mut GameState, dm: &mut Observe, src: ObjectId, effect: Effect) {
    g.push_to_stack(StackEntry::ability(src, A, vec![effect]));
    resolve(g, dm);
}
fn stack(g: &mut GameState, dm: &mut Observe, q: &mut TriggerQueue) {
    put_triggers_on_stack_with_dm(g, q, dm).unwrap();
}
fn gather(g: &mut GameState, dm: &mut Observe) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    stack(g, dm, &mut q);
}
fn enter(g: &mut GameState, dm: &mut Observe, d: &CardDefinition) -> ObjectId {
    let id = g.create_object_from_definition(d, A, Zone::Hand);
    let key = g.object(id).unwrap().stable_id;
    let src = g.new_object_id();
    play(
        g,
        dm,
        src,
        Effect::new(MoveToZoneEffect::new(
            ChooseSpec::SpecificObject(id),
            Zone::Battlefield,
            false,
        )),
    );
    g.find_object_by_stable_id(key).unwrap()
}
fn depart(g: &mut GameState, dm: &mut Observe, id: ObjectId) {
    let src = g.new_object_id();
    play(
        g,
        dm,
        src,
        Effect::move_to_zone(ChooseSpec::SpecificObject(id), Zone::Graveyard, false),
    );
    gather(g, dm);
}
fn control(g: &mut GameState, id: ObjectId) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(
            src,
            A,
            EffectTarget::Specific(id),
            Modification::ChangeController(B),
        )
        .until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn fill(g: &mut GameState, p: PlayerId, n: usize) {
    for i in 0..n {
        let d = CardDefinitionBuilder::new(CardId::new(), &format!("Specimen {i}"))
            .card_types(vec![CardType::Instant])
            .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Blue]))
            .with_spell_effect(vec![Effect::gain_life(1)])
            .build();
        g.create_object_from_definition(&d, p, Zone::Library);
    }
}
fn partner(c: &Case, route: &str, name: &str) {
    let partner = named(name, route);
    let ban = named("Stranglehold", "stranglehold");
    for (target, restricted) in [(B, false), (B, true), (A, true)] {
        let mut g = game();
        let mut dm = Observe {
            target: Some(target),
            ..Default::default()
        };
        if restricted {
            g.create_object_from_definition(&ban, A, Zone::Battlefield);
        }
        let matching = g.create_object_from_definition(&partner, target, Zone::Library);
        let key = g.object(matching).unwrap().stable_id;
        let other = g.create_object_from_definition(&c.def, target, Zone::Library);
        let source = enter(&mut g, &mut dm, &c.def);
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        q.entries.retain(|e|e.source==source&&e.ability.choices.iter().any(|s|matches!(s,ChooseSpec::Target(t) if matches!(t.as_ref(),ChooseSpec::Player(_)))));
        assert_eq!(q.entries.len(), 1);
        stack(&mut g, &mut dm, &mut q);
        assert_eq!(g.stack[0].targets, vec![Target::Player(target)]);
        resolve(&mut g, &mut dm);
        let allowed = !restricted || target == A;
        let now = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(
            g.object(now).unwrap().zone,
            if allowed { Zone::Hand } else { Zone::Library }
        );
        assert!(g.player(target).unwrap().library.contains(&other));
        assert_eq!(
            g.turn_store
                .turn_history
                .player_searched_library_this_turn(target),
            allowed
        );
        for viewer in [A, B] {
            assert_eq!(
                dm.public
                    .iter()
                    .any(|(p, ids)| *p == viewer && ids.contains(&matching)),
                allowed,
                "partner reveal for {viewer:?}"
            );
            assert!(!dm.public.iter().any(|(_, ids)| ids.contains(&other)));
        }
    }
}

fn hide(c: &Case, def: &CardDefinition, n: usize, count: usize, tapped: bool) {
    let mut g = game();
    g.set_random_seed(431);
    let mut dm = Observe::default();
    fill(&mut g, A, n * count + 3);
    let source = enter(&mut g, &mut dm, def);
    assert_eq!(g.is_tapped(source), tapped);
    gather(&mut g, &mut dm);
    assert_eq!(g.stack.len(), count);
    if c.scenario == "early" {
        depart(&mut g, &mut dm, source);
        assert_eq!(g.stack.len(), 2);
        resolve(&mut g, &mut dm);
        assert!(g.player(A).unwrap().hand.is_empty() && g.exile.is_empty());
        resolve(&mut g, &mut dm);
        assert!(g.stack.is_empty() && g.player(A).unwrap().hand.is_empty());
        assert_eq!(g.exile.len(), 1);
        assert!(g.is_face_down(g.exile[0]));
        return;
    }
    for index in 0..count {
        let old = g.player(A).unwrap().library.clone();
        let split = old.len() - n;
        let top = &old[split..];
        let seed = g.random_seed();
        dm.private.clear();
        resolve(&mut g, &mut dm);
        assert!(
            dm.private
                .iter()
                .any(|(p, v)| *p == A && v.len() == n && top.iter().all(|id| v.contains(id))),
            "look at exactly {n}"
        );
        assert!(dm.private.iter().all(|(p, _)| *p == A));
        assert!(dm.public.is_empty());
        assert_ne!(g.random_seed(), seed, "randomize remainder");
        assert_eq!(g.exile.len(), index + 1);
        let id = *g.exile.last().unwrap();
        assert!(g.is_face_down(id));
        assert!(g.can_player_look_at_face_down_exiled_card(id, A));
        assert!(!g.can_player_look_at_face_down_exiled_card(id, B));
        let library = &g.player(A).unwrap().library;
        assert_eq!(library.len(), old.len() - 1);
        assert_eq!(&library[n - 1..], &old[..split]);
        assert!(library[..n - 1].iter().all(|id| top.contains(id)));
    }
    let hidden = g.exile.clone();
    if c.scenario == "private" {
        let key = g.object(hidden[0]).unwrap().stable_id;
        depart(&mut g, &mut dm, source);
        resolve(&mut g, &mut dm);
        assert!(
            g.player(A)
                .unwrap()
                .hand
                .contains(&g.find_object_by_stable_id(key).unwrap())
        );
        assert!(dm.public.is_empty());
    } else {
        control(&mut g, source);
        for id in hidden {
            for p in [A, B] {
                assert!(
                    g.can_player_look_at_face_down_exiled_card(id, p),
                    "former and current controllers may look"
                );
            }
        }
    }
}

fn ingest(c: &Case) {
    for n in [0, 2] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        fill(&mut g, B, n);
        let top = g
            .player(B)
            .unwrap()
            .library
            .last()
            .map(|id| g.object(*id).unwrap().stable_id);
        let mut dm = Observe::default();
        for combat in [false, true] {
            let e = TriggerEvent::new_with_provenance(
                DamageEvent::with_cause(
                    src,
                    DamageTarget::Player(B),
                    1,
                    combat,
                    if combat {
                        EventCause::combat_damage(src)
                    } else {
                        EventCause::effect()
                    },
                ),
                Default::default(),
            );
            let mut q = TriggerQueue::new();
            for t in check_triggers(&g, &e) {
                if t.source == src {
                    q.add(t)
                }
            }
            assert_eq!(q.entries.len(), usize::from(combat));
            stack(&mut g, &mut dm, &mut q);
        }
        resolve(&mut g, &mut dm);
        assert_eq!(g.exile.len(), usize::from(n != 0));
        assert!(g.player(B).unwrap().is_in_game());
        if let Some(key) = top {
            assert_eq!(g.object(g.exile[0]).unwrap().stable_id, key);
            assert!(!g.is_face_down(g.exile[0]));
        }
    }
}
fn search(c: &Case) {
    let mut g = game();
    g.set_random_seed(591);
    let mut dm = Observe::default();
    fill(&mut g, A, 9);
    let library = g.player(A).unwrap().library.to_vec();
    g.create_object_from_definition(&c.def, B, Zone::Battlefield);
    let src = creature(&mut g, "Searcher", 2, 2);
    let kind = c.scenario.as_str();
    let filter = ObjectFilter::default().with_type(CardType::Instant);
    let effect = match kind {
        // "May search" makes the search itself optional, not just the find.
        "optional" => Effect::may(vec![Effect::search_library_to_hand(filter, true)]),
        "multiple" => Effect::search_library_slots_to_hand(
            vec![SearchLibrarySlot::required(filter); 2],
            PlayerFilter::You,
            true,
            "slots",
        ),
        _ => Effect::search_library_to_hand(filter, true),
    };
    let before = g.random_seed();
    play(&mut g, &mut dm, src, effect);
    let blocked = matches!(kind, "optional" | "prohibit");
    assert_eq!(
        g.turn_store
            .turn_history
            .player_searched_library_this_turn(A),
        !blocked
    );
    assert_eq!(
        g.random_seed() != before,
        kind != "optional",
        "shuffle after search"
    );
    if blocked {
        assert!(g.player(A).unwrap().hand.is_empty());
        assert!(dm.private.is_empty());
        let top = *g.player(A).unwrap().library.last().unwrap();
        play(
            &mut g,
            &mut dm,
            src,
            Effect::look_at_top_cards(PlayerFilter::You, 1, "looked"),
        );
        assert!(dm.private.iter().any(|(p, v)| *p == A && v == &vec![top]));
    } else if kind == "redirect" {
        assert!(g.player(A).unwrap().hand.is_empty());
        assert_eq!(g.exile.len(), 1);
        assert_eq!(g.controlling_player_for(A), A);
    } else {
        assert_eq!(
            g.player(A).unwrap().hand.len(),
            if kind == "multiple" { 2 } else { 1 }
        );
        let top = &library[5..];
        assert!(
            dm.private
                .iter()
                .any(|(p, v)| *p == A && v.len() == 4 && v.iter().all(|id| top.contains(id)))
        );
        assert!(
            dm.private
                .iter()
                .all(|(_, v)| v.iter().all(|id| top.contains(id)))
        );
        assert!(
            dm.public
                .iter()
                .all(|(_, v)| v.iter().all(|id| top.contains(id)))
        );
        assert!(
            g.player(A)
                .unwrap()
                .library
                .iter()
                .take(5)
                .any(|id| top.contains(id)),
            "the shuffle includes the lower library"
        );
    }
}

fn linked(c: &Case) {
    let sum = c.scenario == "sum";
    let mut carrier = if sum {
        named("Elite Arcanist", "elite-arcanist")
    } else {
        named("Tidehollow Sculler", "tidehollow-sculler")
    };
    // Give the same recipient the characteristics required by tribal doublers.
    match c.name.as_str() {
        "Naban, Dean of Iteration" => carrier.card.subtypes.push(Subtype::Wizard),
        "Twinflame Travelers" => carrier.card.subtypes.push(Subtype::Elemental),
        "Katara, the Fearless" => carrier.card.subtypes.push(Subtype::Ally),
        "Traveling Chocobo" => carrier.card.subtypes.push(Subtype::Bird),
        "Annie Joins Up" => carrier.card.supertypes.push(Supertype::Legendary),
        _ => {}
    }
    for doubled in [false, true] {
        let mut g = game();
        let mut dm = Observe::default();
        if doubled {
            g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        }
        let n = if doubled { 2 } else { 1 };
        let owner = if sum { A } else { B };
        for _ in 0..n {
            let d = CardDefinitionBuilder::new(CardId::new(), "Exile me")
                .card_types(vec![CardType::Instant])
                .mana_cost(ManaCost::from_generic(2))
                .with_spell_effect(vec![Effect::gain_life(1)])
                .build();
            g.create_object_from_definition(&d, owner, Zone::Hand);
        }
        let src = enter(&mut g, &mut dm, &carrier);
        gather(&mut g, &mut dm);
        assert_eq!(g.stack.len(), n);
        for _ in 0..n {
            resolve(&mut g, &mut dm);
        }
        assert_eq!(g.exile.len(), n);
        assert!(g.player(owner).unwrap().hand.is_empty());
        if sum {
            g.remove_summoning_sickness(src);
            let can = |g: &GameState| {
                ironsmith::compute_legal_actions(g, A)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==src))
            };
            g.player_mut(A)
                .unwrap()
                .mana_pool
                .add(ManaSymbol::Colorless, (2 * n - 1) as u32);
            assert!(!can(&g), "must pay the full sum");
            g.player_mut(A)
                .unwrap()
                .mana_pool
                .add(ManaSymbol::Colorless, 1);
            assert!(can(&g));
        } else {
            depart(&mut g, &mut dm, src);
            assert!(!g.stack.is_empty());
            resolve(&mut g, &mut dm);
            assert!(
                g.exile.is_empty(),
                "one leaves trigger returns every linked card"
            );
            assert_eq!(g.player(B).unwrap().hand.len(), n);
        }
    }
}
fn hidden(c: &Case) {
    let k = c.scenario.as_str();
    let mut g = game();
    let mut dm = Observe::default();
    let p = if matches!(k, "thief" | "gonti") { B } else { A };
    fill(&mut g, p, 9);
    let src = enter(&mut g, &mut dm, &c.def);
    match k {
        "draw" => play(&mut g, &mut dm, src, Effect::draw(1)),
        "thief" => play(
            &mut g,
            &mut dm,
            src,
            Effect::tap(ChooseSpec::SpecificObject(src)),
        ),
        _ => {}
    }
    gather(&mut g, &mut dm);
    while !g.stack.is_empty() {
        resolve(&mut g, &mut dm);
    }
    assert_eq!(
        g.exile.len(),
        match k {
            "thief" => 3,
            "plans" => 7,
            _ => 1,
        }
    );
    let ids = g.exile.to_vec();
    for id in &ids {
        assert!(g.is_face_down(*id));
        assert!(!g.can_player_look_at_face_down_exiled_card(*id, B));
        if k != "shell" {
            assert_eq!(
                g.can_player_look_at_face_down_exiled_card(*id, A),
                k != "draw"
            );
        }
    }
    if matches!(k, "thief" | "gonti" | "shell") {
        control(&mut g, src);
        for id in &ids {
            assert_eq!(
                g.can_player_look_at_face_down_exiled_card(*id, B),
                k == "thief"
            );
        }
    }
    let can = |g: &GameState| {
        ironsmith::compute_legal_actions(g, A)
            .unwrap()
            .iter()
            .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if ids.contains(spell_id)))
    };
    g.player_mut(A).unwrap().mana_pool.add(
        if k == "gonti" {
            ManaSymbol::Red
        } else {
            ManaSymbol::Blue
        },
        1,
    );
    if k == "plans" {
        assert!(can(&g));
    }
    depart(&mut g, &mut dm, src);
    while !g.stack.is_empty() {
        resolve(&mut g, &mut dm);
    }
    if k == "shell" {
        assert_eq!(g.exile.len(), 1);
        assert!(!g.is_face_down(g.exile[0]));
    } else {
        for id in ids.iter().copied() {
            assert!(g.exile.contains(&id) && g.is_face_down(id));
            assert_eq!(
                g.can_player_look_at_face_down_exiled_card(id, A),
                k != "draw"
            );
            assert_eq!(
                g.can_player_look_at_face_down_exiled_card(id, B),
                k == "thief"
            );
        }
        assert_eq!(can(&g), k == "gonti");
        if k == "draw" {
            let new = enter(&mut g, &mut dm, &c.def);
            assert_ne!(src, new);
            assert!(
                ids.iter()
                    .all(|id| !g.can_player_look_at_face_down_exiled_card(*id, A))
            );
        }
    }
}
pub(super) fn run(c: &Case) {
    let fields: Vec<_> = c
        .scenario
        .trim_start_matches("shared:")
        .split(':')
        .collect();
    match fields[0] {
        "partner" => partner(c, fields[1], fields[2]),
        "hide" => {
            let def = if c.scenario.starts_with("shared:") {
                named("Clive's Hideaway", "clive-s-hideaway")
            } else {
                c.def.clone()
            };
            hide(
                c,
                &def,
                fields[1].parse().unwrap(),
                fields[2].parse().unwrap(),
                fields[3] == "tapped",
            );
        }
        "private" | "early" => hide(c, &c.def, 4, 1, true),
        "ingest" => ingest(c),
        "linked" | "sum" => linked(c),
        "limit" | "multiple" | "prohibit" | "optional" | "redirect" => search(c),
        "draw" | "thief" | "gonti" | "shell" | "plans" => hidden(c),
        _ => panic!("unknown hideaway scenario"),
    }
}
