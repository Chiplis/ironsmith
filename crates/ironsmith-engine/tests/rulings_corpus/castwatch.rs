//! Start at the completed-cast event except for second-spell history and
//! exiled card copies, which go through the casting procedure itself.
use super::*;
use ironsmith::{
    CardType::*,
    ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, ObjectFilter,
    PlayerFilter, PriorityLoopState, PriorityResponse, StackEntry, Subtype, Supertype, Target,
    TriggerQueue, check_triggers,
    decision::{GameProgress, SelectFirstDecisionMaker},
    decisions::context::BooleanContext,
    effects::MoveToZoneEffect,
    events::SpellCastEvent,
    game_loop::{
        apply_decision_context_with_dm, apply_priority_response_with_dm, put_triggers_on_stack,
        resolve_stack_entry, try_drain_pending_trigger_events,
    },
    special_actions::{SpecialAction, perform},
    triggers::{Trigger, TriggerEvent},
};

fn witness(kind: &str, targets: usize) -> CardDefinition {
    let types = match kind {
        "artifact" | "historic" | "artifact_or_enchantment" | "both" => vec![Artifact],
        "enchantment" | "saga" => vec![Enchantment],
        "creature" | "elf" | "wizard" | "dragon" | "legendary" => vec![Creature],
        "hybrid" => vec![Creature, Artifact],
        "land" => vec![Land],
        "sorcery" => vec![Sorcery],
        _ => vec![Instant],
    };
    let mut d = CardDefinitionBuilder::new(CardId::new(), "Witness").card_types(types.clone());
    if types.contains(&Creature) {
        d = d
            .power_toughness(PowerToughness::fixed(2, 2))
            .subtypes(vec![Subtype::Elf, Subtype::Wizard, Subtype::Dragon]);
    }
    if kind == "saga" {
        d = d
            .subtypes(vec![Subtype::Saga])
            .with_chapter(1, vec![Effect::gain_life(1)]);
    }
    if matches!(kind, "land" | "legendary" | "both") {
        d = d.supertypes(vec![Supertype::Legendary]);
    }
    if types.contains(&Instant) || types.contains(&Sorcery) {
        let e = match targets {
            0 => vec![Effect::gain_life(3)],
            1 => vec![Effect::tap(ChooseSpec::target(ChooseSpec::creature()))],
            _ => vec![
                Effect::tap(ChooseSpec::target(ChooseSpec::creature())),
                Effect::untap(ChooseSpec::target(ChooseSpec::creature())),
            ],
        };
        d = d.with_spell_effect(e);
    }
    let mana = match kind {
        "white" => vec![ManaSymbol::White],
        "blue" => vec![ManaSymbol::Blue],
        "black" => vec![ManaSymbol::Black],
        "red" => vec![ManaSymbol::Red],
        "green" => vec![ManaSymbol::Green],
        "multicolored" => vec![ManaSymbol::Green, ManaSymbol::Red],
        _ => vec![],
    };
    d.mana_cost(ManaCost::from_symbols(mana)).build()
}

fn observer(g: &mut GameState, c: &Case) -> ObjectId {
    let d=match c.scenario.as_str(){
        "shared:historic"|"shared:ordinary"=>{
            let filter=(c.scenario=="shared:historic").then(||ObjectFilter::default().historic());
            CardDefinitionBuilder::new(CardId::new(),"Cast observer")
                .card_types(vec![Enchantment])
                .with_trigger(Trigger::spell_cast(filter,PlayerFilter::You),vec![Effect::gain_life(1)]).build()
        }
        "shared:archmage"=>ironsmith_compiler_runtime::compile_to_runtime_definition(
            "Archmage Emeritus","Mana cost: {2}{U}{U}\nType: Creature — Human Wizard\nPower/Toughness: 2/2\nMagecraft — Whenever you cast or copy an instant or sorcery spell, draw a card.",false
        ).unwrap(),
        _=>c.def.clone(),
    };
    g.create_object_from_definition(
        &d,
        A,
        if c.name == "Lingering Phantom" {
            Zone::Graveyard
        } else {
            Zone::Battlefield
        },
    )
}

fn prepare(g: &mut GameState) {
    // Legal choices for triggers that target a player, an opposing creature,
    // a card in a graveyard, a land, or a small permanent.
    for p in [A, B] {
        let mut body = witness("hybrid", 0);
        body.card.card_types.push(Enchantment);
        let flyer = CardDefinitionBuilder::new(CardId::new(), "Flying recipient")
            .card_types(vec![Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .flying()
            .build();
        g.create_object_from_definition(&flyer, p, Zone::Battlefield);
        g.create_object_from_definition(&witness("instant", 0), p, Zone::Graveyard);
        for z in [Zone::Battlefield, Zone::Graveyard, Zone::Library] {
            g.create_object_from_definition(&body, p, z);
        }
        g.create_object_from_definition(&witness("land", 0), p, Zone::Battlefield);
    }
}

fn completed(
    g: &mut GameState,
    who: PlayerId,
    d: &CardDefinition,
    targets: Vec<Target>,
    observer: Option<ObjectId>,
) -> (ObjectId, TriggerQueue) {
    let spell = g.create_object_from_definition(d, who, Zone::Stack);
    g.push_to_stack(StackEntry::new(spell, who).with_targets(targets));
    let event = TriggerEvent::new_with_provenance(
        SpellCastEvent::from_completed_cast(spell, who, Zone::Hand, g),
        Default::default(),
    );
    let mut q = TriggerQueue::new();
    for t in check_triggers(g, &event) {
        if t.source == observer.unwrap_or(spell) {
            q.add(t);
        }
    }
    (spell, q)
}

fn counter(g: &mut GameState, spell: ObjectId) {
    let responder = creature(g, "Counter source", 1, 1);
    g.push_to_stack(StackEntry::ability(
        responder,
        A,
        vec![Effect::counter(ChooseSpec::SpecificObject(spell))],
    ));
    resolve_stack_entry(g).unwrap();
    assert!(
        !g.stack
            .iter()
            .any(|e| !e.is_ability && e.object_id == spell)
    );
}

fn timing(c: &Case, who: PlayerId, kind: &str) {
    let mut g = game();
    prepare(&mut g);
    let watcher = (kind != "self").then(|| observer(&mut g, c));
    let targets = if kind == "target" {
        vec![Target::Object(creature(&mut g, "Recipient", 2, 2))]
    } else {
        vec![]
    };
    let d = if kind == "self" {
        c.def.clone()
    } else {
        witness(kind, targets.len())
    };
    let (spell, mut q) = completed(&mut g, who, &d, targets, watcher);
    let source = watcher.unwrap_or(spell);
    assert!(!q.entries.is_empty(), "qualifying cast must trigger");
    put_triggers_on_stack(&mut g, &mut q).unwrap();
    assert_eq!(g.stack[0].object_id, spell);
    assert!(g.stack.len() > 1);
    assert!(
        g.stack[1..]
            .iter()
            .all(|e| e.is_ability && e.object_id == source)
    );
    let triggers = g.stack[1..]
        .iter()
        .map(StackEntry::target_id)
        .collect::<Vec<_>>();
    // Counter the actual underlying spell while its cast triggers are pending.
    // Their target/choice outcomes may depend on subsequent game actions.
    let mut interrupted = g.clone();
    counter(&mut interrupted, spell);
    assert_eq!(
        interrupted
            .stack
            .iter()
            .map(StackEntry::target_id)
            .collect::<Vec<_>>(),
        triggers
    );
    for (mut trial, kept) in [(interrupted, 0), (g, 1)] {
        let n = trial.stack.len();
        resolve_stack_entry(&mut trial).unwrap();
        assert_eq!(
            trial.stack.len(),
            n - 1,
            "cast trigger resolves ahead of its cause"
        );
        if kept == 1 {
            assert_eq!(trial.stack[0].object_id, spell);
        }
        if c.scenario == "shared:ordinary" {
            assert_eq!(trial.player(A).unwrap().life, 21);
        }
    }
}

fn heroic(c: &Case) {
    for (caster, hits) in [(A, 0), (B, 1), (A, 1), (A, 2)] {
        let mut g = game();
        prepare(&mut g);
        let hero = observer(&mut g, c);
        let target = if hits == 0 {
            creature(&mut g, "Bystander", 2, 2)
        } else {
            hero
        };
        let d = witness("instant", hits.max(1));
        let (spell, mut q) = completed(
            &mut g,
            caster,
            &d,
            vec![Target::Object(target); hits.max(1)],
            Some(hero),
        );
        let trigger = hits > 0 && caster == A;
        assert_eq!(
            q.entries.len(),
            usize::from(trigger),
            "caster={caster:?}, hits={hits}"
        );
        if trigger && c.scenario == "heroic_order" {
            put_triggers_on_stack(&mut g, &mut q).unwrap();
            assert_eq!(g.stack.len(), 2);
            assert!(g.stack[1].is_ability);
            assert_eq!(g.stack[1].object_id, hero);
            resolve_stack_entry(&mut g).unwrap();
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].object_id, spell);
        }
    }
}

fn noncast(g: &mut GameState, observer: ObjectId) {
    let land = g.create_object_from_definition(&witness("land", 0), A, Zone::Hand);
    perform(
        SpecialAction::PlayLand { card_id: land },
        g,
        A,
        &mut SelectFirstDecisionMaker,
    )
    .unwrap();
    let artifact = g.create_object_from_definition(&witness("artifact", 0), A, Zone::Hand);
    let stable = g.object(artifact).unwrap().stable_id;
    g.push_to_stack(StackEntry::ability(
        observer,
        A,
        vec![Effect::new(MoveToZoneEffect::new(
            ChooseSpec::SpecificObject(artifact),
            Zone::Battlefield,
            false,
        ))],
    ));
    resolve_stack_entry(g).unwrap();
    assert_eq!(
        g.object(g.find_object_by_stable_id(stable).unwrap())
            .unwrap()
            .zone,
        Zone::Battlefield
    );
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    assert!(!q.entries.iter().any(|e| e.source == observer));
}

fn historic(c: &Case) {
    let mut g = game();
    let watch = observer(&mut g, c);
    noncast(&mut g, watch);
    for kind in ["legendary", "artifact", "saga", "both", "creature"] {
        let mut trial = game();
        let id = observer(&mut trial, c);
        let (_, q) = completed(&mut trial, A, &witness(kind, 0), vec![], Some(id));
        assert_eq!(q.entries.len(), usize::from(kind != "creature"), "{kind}");
    }
    if c.comment.starts_with("Some abilities trigger") {
        timing(c, A, "historic");
    }
}

fn prowess(c: &Case) {
    if c.scenario == "prowess_types" {
        let mut g = game();
        let id = observer(&mut g, c);
        noncast(&mut g, id);
    }
    for kind in ["hybrid", "creature", "artifact", "instant"] {
        let mut g = game();
        let id = observer(&mut g, c);
        let p = g.calculated_power(id).unwrap();
        let t = g.calculated_toughness(id).unwrap();
        let (spell, mut q) = completed(&mut g, A, &witness(kind, 0), vec![], Some(id));
        let expected = i32::from(matches!(kind, "artifact" | "instant"));
        assert_eq!(!q.entries.is_empty(), expected == 1);
        put_triggers_on_stack(&mut g, &mut q).unwrap();
        let pending = g.stack.len() - 1;
        if kind == "instant" {
            counter(&mut g, spell);
        }
        for _ in 0..pending {
            resolve_stack_entry(&mut g).unwrap();
        }
        assert_eq!(g.calculated_power(id), Some(p + expected));
        assert_eq!(g.calculated_toughness(id), Some(t + expected));
        if kind != "instant" {
            assert_eq!(g.stack[0].object_id, spell);
        }
    }
}

fn archmage(c: &Case) {
    for kind in ["instant", "sorcery", "artifact"] {
        let mut g = game();
        let id = observer(&mut g, c);
        g.create_object_from_definition(&c.def, A, Zone::Library);
        let (spell, mut q) = completed(&mut g, A, &witness(kind, 0), vec![], Some(id));
        let count = usize::from(kind != "artifact");
        assert_eq!(q.entries.len(), count);
        put_triggers_on_stack(&mut g, &mut q).unwrap();
        if count == 1 {
            resolve_stack_entry(&mut g).unwrap();
        }
        assert_eq!(g.player(A).unwrap().hand.len(), count);
        assert_eq!(g.stack[0].object_id, spell);
    }
}

struct Accept(bool);
impl DecisionMaker for Accept {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        self.0
    }
}

fn magecraft(c: &Case) {
    for accept in [false, true] {
        let mut g = game();
        let id = observer(&mut g, c);
        let encoded = g.create_object_from_definition(&witness("instant", 0), A, Zone::Exile);
        let host = creature(&mut g, "Cipher host", 1, 1);
        g.push_to_stack(StackEntry::ability(
            host,
            A,
            vec![Effect::cast_encoded_card_copy(encoded)],
        ));
        let mut state = PriorityLoopState::new(g.players_in_game());
        let mut q = TriggerQueue::new();
        for _ in 0..g.players_in_game() {
            apply_priority_response_with_dm(
                &mut g,
                &mut q,
                &mut state,
                &PriorityResponse::PriorityAction(LegalAction::PassPriority),
                &mut Accept(accept),
            )
            .unwrap();
        }
        assert_eq!(g.object(encoded).unwrap().zone, Zone::Exile);
        assert_eq!(g.stack.len(), usize::from(accept));
        assert_eq!(
            q.entries.iter().filter(|t| t.source == id).count(),
            usize::from(accept)
                * if c.name == "Veyran, Voice of Duality" {
                    2
                } else {
                    1
                }
        );
        if accept {
            assert_ne!(g.stack[0].object_id, encoded);
            assert!(!g.stack[0].is_ability);
        }
    }
}

fn cast(g: &mut GameState) -> TriggerQueue {
    let spell = g.create_object_from_definition(&witness("instant", 0), A, Zone::Hand);
    let action = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==spell))
        .unwrap();
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let dm = &mut SelectFirstDecisionMaker;
    let mut progress = apply_priority_response_with_dm(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        dm,
    )
    .unwrap();
    for _ in 0..8 {
        if state.pending_cast.is_none() && state.pending_method_selection.is_none() {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("casting stalled")
        };
        progress = apply_decision_context_with_dm(g, &mut q, &mut state, &ctx, dm).unwrap();
    }
    assert!(state.pending_cast.is_none() && state.pending_method_selection.is_none());
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}

fn second(c: &Case) {
    for status in ["resolved", "countered", "pending"] {
        let mut g = game();
        prepare(&mut g);
        cast(&mut g);
        let first = g.stack.last().unwrap().object_id;
        match status {
            "resolved" => resolve_stack_entry(&mut g).unwrap(),
            "countered" => counter(&mut g, first),
            _ => assert_eq!(g.stack.len(), 1),
        }
        let id = observer(&mut g, c);
        for n in [2, 3] {
            // Completing a cast advances priority, moving waiting triggers
            // onto the stack. The second trigger may still be there at cast three.
            let pending = |g: &GameState| {
                g.stack
                    .iter()
                    .filter(|e| e.is_ability && e.object_id == id)
                    .count()
            };
            let before = pending(&g);
            let q = cast(&mut g);
            assert_eq!(g.turn_store.turn_history.spells_cast_by_player(A), n);
            // Both probes are instants. Eris also has prowess, so the third
            // spell is a one-trigger control for its two-trigger second spell.
            let prowess = usize::from(c.name == "Eris, Roar of the Storm");
            assert_eq!(
                q.entries.iter().filter(|e| e.source == id).count() + pending(&g) - before,
                prowess + usize::from(n == 2),
                "{status}, spell {n}"
            );
        }
    }
}

pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "heroic_once" | "heroic_order" => heroic(c),
        "prowess_types" | "prowess_order" => prowess(c),
        "historic" | "shared:historic" => historic(c),
        "shared:ordinary" => timing(c, A, "instant"),
        "shared:archmage" => archmage(c),
        "magecraft_exile" => magecraft(c),
        "second" => second(c),
        key => {
            let mut parts = key.split(':');
            assert_eq!(parts.next(), Some("timing"));
            let caster = if parts.next() == Some("them") { B } else { A };
            timing(c, caster, parts.next().unwrap());
        }
    }
}
