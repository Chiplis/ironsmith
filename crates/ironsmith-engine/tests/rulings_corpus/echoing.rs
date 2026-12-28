//! Distinguish double-faced permanents from meld pairs. Test the physical
//! components after zone changes and the recipient after copying abilities.
use super::*;
use ironsmith::{
    Ability, AbilityKind, ChooseSpec, ColorSet, DecisionMaker, Effect, EffectContext,
    EffectExecutor, LegalAction, ManaCost, ManaSymbol, StackEntry, Step, Subtype, Supertype,
    Target, TotalCost, TriggerQueue, UnifiedObjectSnapshot, Until,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, NumberContext, OrderContext, PriorityContext, SelectObjectsContext,
        SelectOptionsContext, TargetsContext,
    },
    effects::{CreateTokenCopyEffect, MeldEffect, MoveToZoneEffect},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, run_priority_loop_with,
        try_drain_pending_trigger_events,
    },
    rules::state_based::{apply_state_based_actions_with, get_legend_rule_specs},
    turn::execute_cleanup_step,
};
fn defs(route: &str, names: &[&str]) -> Vec<CardDefinition> {
    subject(&json!({"route":route,"faces":names}))
}
fn register(g: &mut GameState, d: &[CardDefinition]) {
    for f in d {
        g.register_linked_face_definition(f);
    }
}
fn named(route: &str, name: &str) -> CardDefinition {
    super::subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn face(g: &GameState, id: ObjectId, d: &CardDefinition) {
    assert_eq!(g.current_name(id).as_deref(), Some(d.card.name.as_str()));
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn run_effect(g: &mut GameState, id: ObjectId, e: Effect) {
    g.push_to_stack(StackEntry::ability(id, A, vec![e]));
    resolve(g);
}
struct Pick(ObjectId, bool);
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        self.1
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if !self.1 {
            if let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.description == "Don't copy")
            {
                return vec![o.index];
            }
        }
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.object_id == Some(self.0))
        {
            return vec![o.index];
        }
        c.options
            .iter()
            .filter(|o| o.legal)
            .take(c.min)
            .map(|o| o.index)
            .collect()
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if !self.1 && c.min == 0 {
            return vec![];
        }
        assert!(c.candidates.iter().any(|o| o.legal && o.id == self.0));
        vec![self.0]
    }
}
fn enter(g: &mut GameState, d: &CardDefinition, pick: ObjectId, yes: bool) -> ObjectId {
    let hand = g.create_object_from_definition(d, A, Zone::Hand);
    let s = g.object(hand).unwrap().stable_id;
    let step = g
        .move_object_with_etb_processing_with_dm(hand, Zone::Battlefield, &mut Pick(pick, yes))
        .unwrap();
    assert!(!step.pending && step.programs.is_empty());
    let x = g.find_object_by_stable_id(s).unwrap();
    assert!(g.battlefield.contains(&x));
    x
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn copy(g: &mut GameState, src: ObjectId) -> ObjectId {
    CreateTokenCopyEffect::one(ChooseSpec::SpecificObject(src))
        .execute(g, &mut EffectContext::new_default(src, A))
        .unwrap()
        .first_output_object()
        .unwrap()
}
fn put(g: &mut GameState, id: ObjectId, back: bool) -> ObjectId {
    let key = g.object(id).unwrap().stable_id;
    let src = creature(g, "Portal", 2, 2);
    let mut effect =
        MoveToZoneEffect::new(ChooseSpec::SpecificObject(id), Zone::Battlefield, false);
    if back {
        effect = effect.transformed();
    }
    run_effect(g, src, Effect::new(effect));
    g.find_object_by_stable_id(key).unwrap()
}
fn activate_program(g: &mut GameState, id: ObjectId, n: usize, targets: Vec<Target>) {
    let prog = g
        .current_abilities(id)
        .unwrap()
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Activated(x) => Some(x.effects.clone()),
            _ => None,
        })
        .nth(n)
        .unwrap();
    g.push_to_stack(StackEntry::ability(id, A, prog).with_targets(targets));
}
fn shared(k: &str) {
    let mut g = game();
    let ds = if k == "single" {
        defs(
            "crystal-fragments-summon-alexander",
            &["Crystal Fragments", "Summon: Alexander"],
        )
    } else {
        defs(
            "cecil-dark-knight-cecil-redeemed-paladin",
            &["Cecil, Dark Knight", "Cecil, Redeemed Paladin"],
        )
    };
    register(&mut g, &ds);
    let [a, b] = &ds[..] else { panic!() };
    if k == "single" {
        let real = g.create_object_from_definition(a, A, Zone::Battlefield);
        let clone = enter(
            &mut g,
            &named("sculpting-steel", "Sculpting Steel"),
            real,
            true,
        );
        face(&g, clone, a);
        for (obj, real_card) in [(clone, false), (real, true)] {
            let key = g.object(obj).unwrap().stable_id;
            activate_program(&mut g, obj, 0, vec![]);
            resolve(&mut g);
            let new = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(
                g.object(new).unwrap().zone,
                if real_card {
                    Zone::Battlefield
                } else {
                    Zone::Exile
                }
            );
            if real_card {
                face(&g, new, b);
            }
        }
        return;
    }
    for z in [
        Zone::Hand,
        Zone::Graveyard,
        Zone::Library,
        Zone::Exile,
        Zone::Stack,
    ] {
        let id = g.create_object_from_definition(a, A, z);
        if z == Zone::Stack {
            g.push_to_stack(StackEntry::new(id, A));
        }
        face(&g, id, a);
        assert_eq!(g.current_colors(id), Some(ColorSet::BLACK));
        if k == "identity" {
            assert_eq!(
                g.object_color_identity(g.object(id).unwrap()),
                ColorSet::WHITE.union(ColorSet::BLACK)
            );
        }
    }
    for back in [false, true] {
        let old = g.create_object_from_definition(a, A, Zone::Exile);
        let id = put(&mut g, old, back);
        assert!(g.battlefield.contains(&id));
        let snap = UnifiedObjectSnapshot::from_object_id(&g, id).unwrap();
        assert_eq!(snap.has_deathtouch(), !back);
        assert_eq!(snap.has_lifelink(), back);
        let d = &ds[usize::from(back)];
        face(&g, id, d);
        assert_eq!(
            g.current_colors(id),
            Some(if back {
                ColorSet::WHITE
            } else {
                ColorSet::BLACK
            })
        );
        assert_eq!(
            g.current_subtypes(id).unwrap().as_slice(),
            d.card.subtypes.as_slice()
        );
        assert_eq!(
            g.current_card_types(id).unwrap().as_slice(),
            d.card.card_types.as_slice()
        );
        if back {
            assert_eq!(g.current_colors(id), b.card.color_indicator);
        }
        if k == "value" {
            assert_eq!(
                UnifiedObjectSnapshot::from_object_id(&g, id)
                    .unwrap()
                    .mana_value(),
                a.card.mana_cost.as_ref().unwrap().mana_value()
            );
        }
        if k == "token" {
            let t = copy(&mut g, id);
            face(&g, t, d);
            assert!(g.transform_permanent(t).unwrap());
            face(&g, t, &ds[usize::from(!back)]);
            assert!(g.transform_permanent(t).unwrap());
            face(&g, t, d);
            if !back {
                let stored = g.create_object_from_definition(a, A, Zone::Graveyard);
                let other = copy(&mut g, stored);
                face(&g, other, a);
                assert!(g.transform_permanent(other).unwrap());
                face(&g, other, b);
            }
        }
        let x = g.move_object_by_effect(id, Zone::Graveyard).unwrap();
        face(&g, x, a);
    }
}
fn sorcery(c: &Case) {
    let mut g = game();
    register(&mut g, &c.faces);
    let id = g.create_object_from_definition(&c.def, A, Zone::Exile);
    let back = put(&mut g, id, true);
    assert!(g.battlefield.contains(&back));
    face(&g, back, &c.faces[1]);
    if c.id == 21356 {
        let t = copy(&mut g, back);
        face(&g, t, &c.faces[1]);
        assert!(!g.transform_permanent(t).unwrap());
    }
    run_effect(&mut g, back, Effect::transform(ChooseSpec::Source));
    face(&g, back, &c.faces[1]);
    let x = g.move_object_by_effect(back, Zone::Exile).unwrap();
    face(&g, x, &c.def);
    let still = put(&mut g, x, false);
    assert_eq!(g.object(still).unwrap().zone, Zone::Exile);
    assert!(!g.is_face_down(still));
    let again = put(&mut g, still, true);
    face(&g, again, &c.faces[1]);
    assert!(g.battlefield.contains(&again));
}
fn trio(g: &mut GameState, subject: Option<&Case>) -> [CardDefinition; 3] {
    let d = [
        subject
            .map(|c| c.def.clone())
            .unwrap_or_else(|| named("fang-fearless-l-cie", "Fang, Fearless l'Cie")),
        named("vanille-cheerful-l-cie", "Vanille, Cheerful l'Cie"),
        named(
            "ragnarok-divine-deliverance",
            "Ragnarok, Divine Deliverance",
        ),
    ];
    register(g, &d);
    d
}
fn pair(c: &Case) {
    for mode in 0..4 {
        let mut g = game();
        let [a, b, r] = trio(&mut g, Some(c));
        let x =
            g.create_object_from_definition(&a, if mode == 0 { B } else { A }, Zone::Battlefield);
        let y = g.create_object_from_definition(&b, A, Zone::Battlefield);
        let pool = &mut g.player_mut(A).unwrap().mana_pool;
        pool.add(ManaSymbol::Black, 1);
        pool.add(ManaSymbol::Green, 1);
        pool.add(ManaSymbol::Colorless, 3);
        let mut q = TriggerQueue::new();
        ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
        q.entries.retain(|e| e.source == y);
        assert_eq!(q.entries.len(), usize::from(mode != 0));
        if mode == 0 {
            continue;
        }
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        if mode < 3 {
            g.move_object_by_effect(if mode == 1 { x } else { y }, Zone::Graveyard)
                .unwrap();
        }
        resolve(&mut g);
        assert_eq!(
            g.player(A).unwrap().mana_pool.total(),
            if mode == 3 { 0 } else { 5 }
        );
        assert_eq!(
            g.battlefield
                .iter()
                .any(|&x| g.current_name(x).as_deref() == Some(r.card.name.as_str())),
            mode == 3
        );
    }
}
fn joined(g: &mut GameState, p: PlayerId) -> (ObjectId, [ironsmith::ids::StableId; 2]) {
    let [a, b, r] = trio(g, None);
    let x = g.create_object_from_definition(&a, p, Zone::Battlefield);
    let y = g.create_object_from_definition(&b, p, Zone::Battlefield);
    let keys = [x, y].map(|i| g.object(i).unwrap().stable_id);
    let id = MeldEffect::new(r.card.name.as_str())
        .execute(
            g,
            &mut EffectContext::new_default(y, p).with_decision_maker(&mut First),
        )
        .unwrap()
        .first_output_object()
        .unwrap();
    face(g, id, &r);
    assert_eq!(
        g.melded_permanent(g.object(id).unwrap().stable_id)
            .unwrap()
            .components
            .len(),
        2
    );
    (id, keys)
}
struct LibraryChoice {
    bottom: bool,
    reverse: bool,
    asked: bool,
    ordered: bool,
}
impl DecisionMaker for LibraryChoice {
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if c.options
            .iter()
            .any(|x| x.description == "Bottom of library")
        {
            assert_eq!(c.player, B);
            assert!(!self.asked);
            self.asked = true;
            return vec![usize::from(self.bottom)];
        }
        First.decide_options(g, c)
    }
    fn decide_order(&mut self, _: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        assert_eq!(c.player, B);
        assert!(c.private);
        assert_eq!(c.items.len(), 2);
        self.ordered = true;
        let mut ids: Vec<_> = c.items.iter().map(|x| x.0).collect();
        if self.reverse {
            ids.reverse();
        }
        ids
    }
}
fn library(c: &Case) {
    let mut base = game();
    let (id, keys) = joined(&mut base, B);
    for _ in 0..3 {
        base.create_object_from_definition(&named("forest", "Forest"), B, Zone::Library);
    }
    let t = vec![Target::Object(id)];
    if c.id == 43554 {
        let x = base.create_object_from_definition(&c.def, A, Zone::Hand);
        activate_program(&mut base, x, 1, t);
    } else {
        let d = if c.id == 31520 {
            base.turn.active_player = B;
            base.turn.phase = Phase::Combat;
            base.turn.step = Some(Step::DeclareAttackers);
            let mut combat = ironsmith::CombatState::default();
            combat.attackers.push(ironsmith::AttackerInfo {
                creature: id,
                target: ironsmith::AttackTarget::Player(A),
            });
            base.combat = Some(combat);
            &c.faces[1]
        } else {
            &c.def
        };
        let x = base.create_object_from_definition(d, A, Zone::Stack);
        let mut entry = StackEntry::new(x, A).with_targets(t);
        if c.id == 34962 {
            entry = entry.with_chosen_modes(Some(vec![1]));
        }
        base.push_to_stack(entry);
    }
    for bottom in [false, true] {
        let mut prior = None;
        for reverse in [false, true] {
            let mut dm = LibraryChoice {
                bottom,
                reverse,
                asked: false,
                ordered: false,
            };
            let mut g = base.clone();
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            assert!(dm.asked && dm.ordered);
            let cards: Vec<_> = g
                .player(B)
                .unwrap()
                .library
                .iter()
                .map(|&x| g.object(x).unwrap().stable_id)
                .collect();
            assert_eq!(cards.len(), 5);
            let start = if bottom {
                0
            } else if matches!(c.id, 16085 | 39661 | 65845) {
                2
            } else {
                3
            };
            let pair = [cards[start], cards[start + 1]];
            assert!(pair.iter().all(|k| keys.contains(k)));
            if let Some(prev) = prior {
                assert_eq!(prev, [pair[1], pair[0]]);
            }
            prior = Some(pair);
        }
    }
}
fn restore(c: &Case) {
    let mut g = game();
    let (id, keys) = joined(&mut g, A);
    for _ in 0..3 {
        g.create_object_from_definition(&named("forest", "Forest"), A, Zone::Library);
    }
    let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(spell, A).with_targets(vec![Target::Object(id)]));
    resolve(&mut g);
    if c.id == 47935 {
        for key in keys {
            assert!(
                g.player(A)
                    .unwrap()
                    .hand
                    .contains(&g.find_object_by_stable_id(key).unwrap())
            );
        }
        assert_eq!(
            g.player(A).unwrap().library.len(),
            1,
            "one draw per returned physical card"
        );
        assert_eq!(g.player(A).unwrap().hand.len(), 4);
        return;
    }
    let mut q = TriggerQueue::new();
    if c.id == 39487 {
        g.turn.phase = Phase::Ending;
        g.turn.step = Some(Step::End);
        ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
    } else {
        g.move_object_by_effect(id, Zone::Graveyard).unwrap();
        q = pending(&mut g);
    }
    q.entries.retain(|e| e.source == spell || e.source == id);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    assert!(!g.stack.is_empty());
    while !g.stack.is_empty() {
        resolve(&mut g);
    }
    for key in keys {
        let returned = g.find_object_by_stable_id(key).unwrap();
        assert!(
            g.battlefield.contains(&returned),
            "meld component failed to return"
        );
        if c.id == 45798 {
            assert!(g.is_tapped(returned));
        }
    }
    if c.id == 45798 {
        assert_eq!(
            g.battlefield
                .iter()
                .filter(|&&a| g.current_has_subtype(a, Subtype::Role))
                .count(),
            2,
            "one Role per returned component"
        );
    }
    for k in keys {
        let x = g.find_object_by_stable_id(k).unwrap();
        assert!(g.battlefield.contains(&x));
        if c.id == 39487 {
            assert_eq!(g.counter_count(x, CounterType::PlusOnePlusOne), 1);
        } else {
            assert!(
                g.battlefield
                    .iter()
                    .any(|&a| g.current_has_subtype(a, Subtype::Role)
                        && g.object(a).unwrap().attached_to
                            == Some(ironsmith::object::AttachmentTarget::Object(x)))
            );
        }
    }
}
fn hall(c: &Case) {
    if c.id == 29632 {
        let mut g = game();
        let hall = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let donor = g.create_object_from_definition(
            &named("phantom-nishoba", "Phantom Nishoba"),
            A,
            Zone::Battlefield,
        );
        g.add_counters(donor, CounterType::PlusOnePlusOne, 7)
            .unwrap();
        activate_program(&mut g, hall, 1, vec![Target::Object(donor)]);
        resolve(&mut g);
        assert_eq!(g.current_name(hall).as_deref(), Some("Phantom Nishoba"));
        assert_eq!(g.counter_count(hall, CounterType::PlusOnePlusOne), 0);
    }
    use ironsmith::object::AttachmentTarget;
    let mut g = game();
    let hall = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let d = CardDefinitionBuilder::new(CardId::new(), "The First")
        .card_types(vec![CardType::Creature])
        .supertypes(vec![Supertype::Legendary])
        .power_toughness(PowerToughness::fixed(3, 5))
        .with_ability(ironsmith::ability::etb_trigger(vec![Effect::gain_life(5)]))
        .build();
    let original = g.create_object_from_definition(&d, A, Zone::Battlefield);
    if c.id == 29637 {
        g.create_object_from_definition(&d, A, Zone::Battlefield);
        assert_eq!(get_legend_rule_specs(&g).len(), 1);
        assert!(g.stack.is_empty());
        ironsmith::rules::state_based::apply_legend_rule_choice(&mut g, original).unwrap();
        assert_eq!(g.players[0].graveyard.len(), 1);
        assert!(g.stack.is_empty());
        return;
    }
    let target = match c.id {
        29635 => {
            let donor = named("grizzly-bears", "Grizzly Bears");
            let x = g.create_object_from_definition(&donor, A, Zone::Battlefield);
            enter(&mut g, &named("clone", "Clone"), x, true)
        }
        29634 => {
            g.tap(original);
            g.add_counters(original, CounterType::PlusOnePlusOne, 2)
                .unwrap();
            let gear = g.create_object_from_definition(
                &named("bonesplitter", "Bonesplitter"),
                A,
                Zone::Battlefield,
            );
            assert!(g.attach_object_to_target(gear, AttachmentTarget::Object(original)));
            run_effect(
                &mut g,
                original,
                Effect::pump(3, 3, ChooseSpec::Source, Until::EndOfTurn),
            );
            assert_eq!(g.current_power(original), Some(10));
            original
        }
        _ => original,
    };
    let _ = pending(&mut g);
    // Start after the {5} payment.
    activate_program(&mut g, hall, 1, vec![Target::Object(target)]);
    resolve(&mut g);
    if c.id == 29635 {
        assert_eq!(g.current_name(hall).as_deref(), Some("Grizzly Bears"));
        return;
    }
    face(&g, hall, &d);
    assert_eq!(g.current_power(hall), Some(3));
    assert!(!g.is_tapped(hall));
    assert_eq!(g.counter_count(hall, CounterType::PlusOnePlusOne), 0);
    assert!(pending(&mut g).entries.iter().all(|e| e.source != hall));
    assert!(get_legend_rule_specs(&g).is_empty());
    let extras = matches!(c.id, 29636 | 29639);
    if extras {
        for _ in 0..2 {
            g.create_object_from_definition(&d, A, Zone::Battlefield);
        }
        g.refresh_continuous_state().unwrap();
        assert!(
            get_legend_rule_specs(&g).is_empty(),
            "later arrivals also ignore the legend rule this turn"
        );
    }
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::Cleanup);
    execute_cleanup_step(&mut g);
    face(&g, hall, &c.def);
    assert_eq!(get_legend_rule_specs(&g).len(), usize::from(extras));
    if extras {
        // The low-level SBA helper deliberately skips legend choices.
        ironsmith::rules::state_based::apply_legend_rule_choice(&mut g, original).unwrap();
    }
    apply_state_based_actions_with(&mut g, &mut First).unwrap();
    assert!(g.battlefield.contains(&hall));
    assert_eq!(
        g.player(A).unwrap().graveyard.len(),
        if extras { 2 } else { 0 }
    );
    assert_eq!(
        g.battlefield
            .iter()
            .filter(|&&x| g.current_name(x).as_deref() == Some("The First"))
            .count(),
        1
    );
}
use ironsmith::{
    PriorityLoopState, PriorityResponse,
    decision::GameProgress,
    game_loop::{CastStage, apply_decision_context_with_dm, apply_priority_response_with_dm},
};
fn body(mv: u32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature, CardType::Artifact])
        .subtypes(vec![
            Subtype::Dinosaur,
            Subtype::Vampire,
            Subtype::Pirate,
            Subtype::Merfolk,
        ])
        .power_toughness(PowerToughness::fixed(6, 7))
        .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Red]).add_generic(mv - 1))
        .with_ability(Ability::activated(
            TotalCost::free(),
            vec![Effect::gain_life(1)],
        ))
        .build()
}
fn mana(g: &mut GameState, s: &str) {
    for ch in s.chars() {
        let (x, n) = match ch {
            'B' => (ManaSymbol::Black, 1),
            'U' => (ManaSymbol::Blue, 1),
            'R' => (ManaSymbol::Red, 1),
            _ => (ManaSymbol::Colorless, ch.to_digit(10).unwrap()),
        };
        g.player_mut(A).unwrap().mana_pool.add(x, n);
    }
}
#[derive(Default)]
struct Picks {
    action: Option<LegalAction>,
    ids: Vec<ObjectId>,
    gnome: bool,
    saw_stack: bool,
}
impl DecisionMaker for Picks {
    fn on_auto_pass(&mut self, g: &GameState, _: PlayerId) {
        if self.gnome
            && g.player(A).unwrap().life == 21
            && g.player(A).unwrap().hand.len() == 1
            && g.stack.len() == 1
        {
            self.saw_stack = true;
        }
    }
    fn decide_priority(&mut self, g: &GameState, c: &PriorityContext) -> LegalAction {
        self.on_auto_pass(g, c.player);
        if c.player == A
            && let Some(a) = self.action.take()
        {
            assert!(c.actions.contains(&a));
            return a;
        }
        LegalAction::PassPriority
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|x| x.legal && (self.ids.is_empty() || self.ids.contains(&x.id)))
            .map(|x| x.id)
            .take(c.max.unwrap_or(usize::MAX))
            .collect()
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        c.min.max(2).min(c.max)
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        c.requirements
            .iter()
            .flat_map(|r| r.legal_targets.iter().copied().take(r.min_targets))
            .collect()
    }
}
fn announce(g: &mut GameState, action: LegalAction, pay: bool, dm: &mut Picks) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut progress = apply_priority_response_with_dm(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        dm,
    )
    .unwrap();
    for _ in 0..32 {
        if state.pending_activation.is_none()
            && state.pending_method_selection.is_none()
            && state.pending_cast.is_none()
        {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("interrupted announcement");
        };
        assert!(
            !matches!(
                &ctx,
                ironsmith::decisions::context::DecisionContext::Priority(_)
            ),
            "priority before payment completed"
        );
        progress = if state
            .pending_cast
            .as_ref()
            .is_some_and(|p| p.stage == CastStage::ChoosingOptionalCosts)
        {
            let option = if pay { vec![(0, 1)] } else { vec![] };
            apply_priority_response_with_dm(
                g,
                &mut q,
                &mut state,
                &PriorityResponse::OptionalCosts(option),
                dm,
            )
        } else {
            apply_decision_context_with_dm(g, &mut q, &mut state, &ctx, dm)
        }
        .unwrap();
    }
    assert!(state.pending_activation.is_none() && state.pending_cast.is_none());
    assert!(!g.stack.is_empty());
    q
}
fn craft(c: &Case) {
    // Reconstruct the post-craft links, including unusual multiple-component
    // configurations, independently of the printed front's cost restrictions.
    let mut g = game();
    register(&mut g, &c.faces);
    if c.id == 34889 {
        // Copy the Jewel on the front, pay its real craft cost, and let the
        // actual back face enter with the four materials linked to it.
        let jewel = defs(
            "the-enigma-jewel-locus-of-enlightenment",
            &["The Enigma Jewel", "Locus of Enlightenment"],
        );
        register(&mut g, &jewel);
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let key = g.object(src).unwrap().stable_id;
        let template = g.create_object_from_definition(&jewel[0], A, Zone::Battlefield);
        super::prepare::copy_as(&mut g, src, template);
        face(&g, src, &jewel[0]);
        let idx=g.current_abilities(src).unwrap().iter().position(|a|matches!(&a.kind,AbilityKind::Activated(t) if t.keyword==Some(ironsmith_core::ActivatedAbilityKeyword::Craft))).unwrap();
        let mut dm = Picks {
            action: Some(LegalAction::ActivateAbility {
                source: src,
                ability_index: idx,
            }),
            ..Default::default()
        };
        for n in [1, 2, 3, 4] {
            dm.ids
                .push(g.create_object_from_definition(&body(n), A, Zone::Graveyard));
        }
        mana(&mut g, "8U");
        run_priority_loop_with(&mut g, &mut TriggerQueue::new(), &mut dm)
            .unwrap()
            .expect_complete();
        assert!(dm.action.is_none());
        let back = g.find_object_by_stable_id(key).unwrap();
        face(&g, back, &c.faces[1]);
        assert_eq!(g.get_exiled_with_source_links(back).len(), 4);
        assert_eq!(g.player(A).unwrap().life, 30, "sum of the four mana values");
        return;
    }
    let id = g.create_object_from_definition(&c.faces[1], A, Zone::Battlefield);
    if matches!(c.id, 1850 | 55652) {
        let souls = g.create_object_from_definition(
            &named("souls-of-the-lost", "Souls of the Lost"),
            A,
            Zone::Exile,
        );
        g.add_exiled_with_source_link(id, souls);
        g.create_object_from_definition(&body(2), A, Zone::Graveyard);
        assert_eq!(g.current_power(id), Some(1));
        let extra = g.create_object_from_definition(&body(3), A, Zone::Graveyard);
        assert_eq!(g.current_power(id), Some(2));
        if c.id == 1850 {
            assert_eq!(g.current_toughness(id), Some(2));
        }
        g.move_object_by_effect(extra, Zone::Hand).unwrap();
        assert_eq!(g.current_power(id), Some(1));
    } else {
        let mut ids = vec![];
        for (route, name) in [
            ("grizzly-bears", "Grizzly Bears"),
            ("elvish-visionary", "Elvish Visionary"),
        ] {
            let x = g.create_object_from_definition(&named(route, name), A, Zone::Exile);
            g.add_exiled_with_source_link(id, x);
            ids.push(x);
        }
        let a = creature(&mut g, "A", 1, 1);
        let b = creature(&mut g, "B", 1, 1);
        for (host, n) in [(a, 0), (b, 0), (a, 1)] {
            g.push_to_stack(StackEntry::ability(
                id,
                A,
                vec![Effect::attach_to(ChooseSpec::SpecificObject(host))],
            ));
            resolve_stack_entry_with(&mut g, &mut Pick(ids[n], true))
                .unwrap()
                .expect_complete();
            assert_eq!(g.current_name(host), g.current_name(ids[n]));
        }
    }
}
fn jewel(c: &Case) {
    let mut g = game();
    register(&mut g, &c.faces);
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let key = g.object(src).unwrap().stable_id;
    let idx=g.current_abilities(src).unwrap().iter().position(|a|matches!(&a.kind,AbilityKind::Activated(t) if t.keyword==Some(ironsmith_core::ActivatedAbilityKeyword::Craft))).unwrap();
    let action = LegalAction::ActivateAbility {
        source: src,
        ability_index: idx,
    };
    let mut dm = Picks {
        action: Some(action.clone()),
        ..Default::default()
    };
    let mut d = body(2);
    match c.id {
        66845 => d = named("walking-ballista", "Walking Ballista"),
        66847 | 66848 => {
            let (cost, e) = if c.id == 66847 {
                (
                    TotalCost::mana(ManaCost::from_symbols(vec![ManaSymbol::X])),
                    Effect::gain_life(ironsmith::Value::X),
                )
            } else {
                let modes = [1, 3].map(|n| {
                    ironsmith::effect::EffectMode::new("Gain life", vec![Effect::gain_life(n)])
                });
                (
                    TotalCost::free(),
                    Effect::new(ironsmith::effects::ChooseModeEffect::choose_exactly(
                        1,
                        modes.to_vec(),
                    )),
                )
            };
            d = CardDefinitionBuilder::new(CardId::new(), "Material")
                .card_types(vec![CardType::Artifact])
                .with_ability(Ability::activated(cost, vec![e]))
                .build();
        }
        66850 => {
            d = CardDefinitionBuilder::new(CardId::new(), "Flying material")
                .card_types(vec![CardType::Creature])
                .flying()
                .with_ability(ironsmith::ability::etb_trigger(vec![Effect::gain_life(7)]))
                .with_ability(Ability::activated(
                    TotalCost::free(),
                    vec![Effect::gain_life(1)],
                ))
                .build();
        }
        _ => {}
    }
    for _ in 0..4 {
        dm.ids
            .push(g.create_object_from_definition(&d, A, Zone::Graveyard));
    }
    if c.id == 66843 {
        g.untap(src);
        let mi = ironsmith::compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .find_map(|a| match a {
                LegalAction::ActivateManaAbility {
                    source,
                    ability_index,
                    ..
                } if source == src => Some(ability_index),
                _ => None,
            })
            .unwrap();
        ironsmith::special_actions::perform_activate_mana_ability(&mut g, A, src, mi, &mut First)
            .unwrap();
        assert!(g.is_tapped(src));
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 2);
        mana(&mut g, "6U");
    } else {
        mana(&mut g, "8U");
    }
    run_priority_loop_with(&mut g, &mut TriggerQueue::new(), &mut dm)
        .unwrap()
        .expect_complete();
    assert!(dm.action.is_none());
    let id = g.find_object_by_stable_id(key).unwrap();
    face(&g, id, &c.faces[1]);
    assert_eq!(g.get_exiled_with_source_links(id).len(), 4);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    if c.id == 66843 {
        return;
    }
    g.turn.priority_player = Some(A);
    let options = |g: &GameState| {
        ironsmith::compute_legal_actions(g, A)
            .unwrap()
            .into_iter()
            .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id))
            .collect::<Vec<_>>()
    };
    if c.id == 66850 {
        let snapshot = UnifiedObjectSnapshot::from_object_id(&g, id).unwrap();
        assert!(!snapshot.has_flying());
        assert_eq!(g.player(A).unwrap().life, 20);
        assert_eq!(
            g.current_abilities(id)
                .unwrap()
                .iter()
                .filter(|a| matches!(a.kind, AbilityKind::Triggered(_)))
                .count(),
            1
        );
        assert_eq!(options(&g).len(), 4);
        return;
    }
    if c.id == 66845 {
        mana(&mut g, "4");
    } else if c.id == 66847 {
        mana(&mut g, "2");
    }
    for i in 0..if c.id == 66851 { 4 } else { 1 } {
        let opts = options(&g);
        if c.id == 66851 {
            assert_eq!(opts.len(), 4 - i);
        }
        let act = opts.into_iter().next().expect("granted ability");
        let mut q = announce(&mut g, act, false, &mut Picks::default());
        let original = g.stack[0].ability_id.unwrap();
        let more = pending(&mut g);
        q.entries.extend(more.entries);
        q.entries.retain(|e| e.source == id);
        // The priority loop can put the trigger on the stack before returning.
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        assert_eq!(
            g.stack.len(),
            2,
            "one copy trigger above the original activation"
        );
        assert_eq!(g.stack[1].object_id, id);
        assert!(g.stack[1].triggering_event.is_some());
        resolve(&mut g);
        assert_eq!(g.stack.len(), 2);
        assert_eq!(g.stack[0].ability_id, Some(original));
        assert_ne!(g.stack[1].ability_id, Some(original));
        assert!(pending(&mut g).entries.iter().all(|t| t.source != id));
        if c.id == 66847 {
            assert_eq!(g.stack[0].x_value, Some(2));
            assert_eq!(g.stack[1].x_value, Some(2));
        }
        if c.id == 66848 {
            assert!(g.stack[0].chosen_modes.is_some());
            assert_eq!(g.stack[0].chosen_modes, g.stack[1].chosen_modes);
        }
        let before = g.player(A).unwrap().life;
        resolve(&mut g);
        let first = g.player(A).unwrap().life - before;
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].ability_id, Some(original));
        resolve(&mut g);
        if c.id == 66845 {
            assert_eq!(g.counter_count(id, CounterType::PlusOnePlusOne), 2);
        } else {
            assert!(first > 0);
            assert_eq!(g.player(A).unwrap().life, before + 2 * first);
        }
    }
    if c.id == 66851 {
        assert!(options(&g).is_empty());
    }
}
pub(super) fn run(c: &Case) {
    if let Some(k) = c.scenario.strip_prefix("shared:") {
        return shared(k);
    }
    match c.scenario.as_str() {
        "sorcery" => sorcery(c),
        "pair" => pair(c),
        "hall" => hall(c),
        "library" => library(c),
        "restore" => restore(c),
        "craft" => craft(c),
        "jewel" => jewel(c),
        _ => panic!(),
    }
}
