//! Test linked cards, cards copied off the stack and the separate decision to cast a copy.
use super::*;
use ironsmith::{
    AbilityKind, AttackEventTarget, CastingMethod, ChooseSpec, DecisionMaker, Effect, LegalAction,
    ManaCost, ManaSymbol, ObjectKind, PriorityLoopState, PriorityResponse, StackEntry, Step,
    Subtype, Target, TotalCost, TriggerEvent, TriggerQueue, check_triggers,
    costs::Cost,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    decisions::context::{
        BooleanContext, DecisionContext, NumberContext, SelectObjectsContext, SelectOptionsContext,
        TargetsContext, TextInputContext,
    },
    events::{
        BeginningOfEndStepEvent, BeginningOfUpkeepEvent, CreatureAttackedEvent, DamageEvent,
        DamageTarget, EventCause,
    },
    game_loop::{
        CastStage, apply_decision_context_with_dm as auto,
        apply_priority_response_with_dm as answer, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
};
struct Plan {
    yes: bool,
    name: String,
    left: usize,
    reverse: bool,
    menus: Vec<String>,
    x: u32,
}
impl Plan {
    fn new(yes: bool) -> Self {
        Self {
            yes,
            name: String::new(),
            left: 99,
            reverse: false,
            menus: vec![],
            x: 0,
        }
    }
}
impl DecisionMaker for Plan {
    fn decide_order(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::OrderContext,
    ) -> Vec<ObjectId> {
        let mut v = c.items.clone();
        if self.reverse {
            v.reverse();
        }
        if !self.name.is_empty() {
            v.sort_by_key(|(_, name)| !name.to_lowercase().contains(&self.name.to_lowercase()));
        }
        v.into_iter().map(|(id, _)| id).collect()
    }

    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        if !c.can_accept {
            return false;
        }
        if self.left < 99 {
            self.menus.push(format!("optional: {}", c.description));
        }
        if self.left < 99 && !c.description.to_lowercase().contains("kicker") {
            if self.left == 0 {
                return false;
            }
            self.left -= 1;
        }
        self.yes
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        let mut v = c.options.iter().filter(|o| o.legal).collect::<Vec<_>>();
        if c.description.to_lowercase().contains("card name") {
            self.menus
                .extend(v.iter().map(|o| o.description.to_string()));
        }
        if let Some(o) = v.iter().find(|o| o.description == "Confirm payment") {
            return if self.yes { vec![o.index] } else { vec![0] };
        }
        // The copy budget limits cast offers, not additional costs on a
        // copy already chosen for casting.
        if self.yes && self.left < 99
            && let Some(kicker) = v.iter().find(|o| o.description.to_lowercase().contains("kicker"))
        {
            return vec![kicker.index];
        }
        if !self.name.is_empty() {
            if let Some(o) = v.iter().find(|o| {
                o.description
                    .to_lowercase()
                    .contains(&self.name.to_lowercase())
            }) {
                return vec![o.index];
            }
        }
        if self.reverse && v.len() > 1 && c.description.to_lowercase().contains("order") {
            v.reverse();
        }
        let n = if self.yes {
            c.max.min(v.len()).min(self.left.max(c.min)).min(8)
        } else {
            c.min
        };
        v.into_iter().take(n).map(|o| o.index).collect()
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        if c.is_x_value {
            self.x.clamp(c.min, c.max)
        } else {
            c.min.max(1).min(c.max)
        }
    }
    fn decide_text(&mut self, _: &GameState, _: &TextInputContext) -> String {
        self.name.clone()
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut v = c
            .candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .collect::<Vec<_>>();
        if self.reverse {
            v.reverse();
        }
        if !self.name.is_empty() {
            v.sort_by_key(|&id| {
                !g.object(id)
                    .is_some_and(|o| o.name.eq_ignore_ascii_case(&self.name))
            });
        }
        let n = if self.yes {
            c.max.unwrap_or(v.len()).min(self.left.max(c.min))
        } else {
            c.min
        };
        v.truncate(n);
        v
    }
    fn decide_distribute(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::DistributeContext,
    ) -> Vec<(Target, u32)> {
        // Fire requires a division even when we select only one recipient.
        if c.targets.len() == 1 {
            return vec![(c.targets[0].target, c.total)];
        }
        ironsmith::decision::SelectFirstDecisionMaker.decide_distribute(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if g.object(c.source)
            .is_some_and(|o| o.name == "Diluvian Primordial")
        {
            let mut owners = std::collections::HashSet::new();
            return c.requirements.iter().flat_map(|r|r.legal_targets.iter().copied()).filter(|t|matches!(t,Target::Object(x) if g.object(*x).is_some_and(|o|owners.insert(o.owner)))).collect();
        }
        c.requirements
            .iter()
            .flat_map(|r| {
                r.legal_targets
                    .iter()
                    .copied()
                    .take(r.max_targets.unwrap_or(1).min(r.min_targets.max(1)))
            })
            .collect()
    }
}
fn execute(g: &mut GameState, dm: &mut Plan) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn resolve(g: &mut GameState, yes: bool) {
    execute(g, &mut Plan::new(yes));
}
fn drain(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut Plan::new(true)).unwrap();
}
fn fund(g: &mut GameState, p: PlayerId, d: &CardDefinition) {
    for pip in d.card.mana_cost.as_ref().unwrap().pips() {
        let (mana, n) = match pip[0] {
            ManaSymbol::Generic(x) => (ManaSymbol::Colorless, u32::from(x)),
            other => (other, 1),
        };
        g.player_mut(p).unwrap().mana_pool.add(mana, n);
    }
}
fn perform(g: &mut GameState, a: LegalAction, x: u32, kick: bool) {
    let mut q = TriggerQueue::new();
    let mut s = PriorityLoopState::new(g.players_in_game());
    let mut out = answer(
        g,
        &mut q,
        &mut s,
        &PriorityResponse::PriorityAction(a),
        &mut First,
    )
    .unwrap();
    for _ in 0..30 {
        if s.pending_activation.is_none()
            && s.pending_cast.is_none()
            && s.pending_method_selection.is_none()
        {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = out else {
            panic!("payment interrupted")
        };
        let response = if matches!(&ctx,DecisionContext::Number(n) if n.is_x_value) {
            Some(PriorityResponse::XValue(x))
        } else if s
            .pending_cast
            .as_ref()
            .is_some_and(|p| p.stage == CastStage::ChoosingOptionalCosts)
        {
            Some(PriorityResponse::OptionalCosts(if kick {
                vec![(0, 1)]
            } else {
                vec![]
            }))
        } else {
            None
        };
        out = if let Some(r) = response {
            answer(g, &mut q, &mut s, &r, &mut First)
        } else {
            auto(g, &mut q, &mut s, &ctx, &mut First)
        }
        .unwrap();
    }
    assert!(
        s.pending_activation.is_none()
            && s.pending_cast.is_none()
            && s.pending_method_selection.is_none()
    );
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn cast(g: &mut GameState, p: PlayerId, d: &CardDefinition, x: u32, kick: bool) -> ObjectId {
    let id = g.create_object_from_definition(d, p, Zone::Hand);
    let stable = g.object(id).unwrap().stable_id;
    g.turn.priority_player = Some(p);
    let action = ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        .expect("payable spell");
    perform(g, action, x, kick);
    let id = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(id).unwrap().zone, Zone::Stack);
    id
}
fn boon(name: &str, n: u32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Instant])
        .mana_cost(ManaCost::from_generic(n))
        .with_spell_effect(vec![Effect::gain_life(1)])
        .build()
}
fn body(name: &str) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Artifact, CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 3))
        .mana_cost(ManaCost::from_generic(1))
        .build()
}
use super::myriad::fund as mana;
const BF: Zone = Zone::Battlefield;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn named(route: &str, name: &str) -> CardDefinition {
    thread_local! {static CACHE:std::cell::RefCell<std::collections::HashMap<String,CardDefinition>>=Default::default();}
    CACHE.with(|v| {
        v.borrow_mut()
            .entry(route.to_owned())
            .or_insert_with(|| subject(&json!({"route":route,"faces":[name]})).remove(0))
            .clone()
    })
}
fn place(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, A, BF)
}
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) -> ObjectId {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, p).with_targets(ts));
    id
}
fn enter(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let id = spell(g, d, A, vec![]);
    let k = g.object(id).unwrap().stable_id;
    resolve(g, true);
    drain(g);
    g.find_object_by_stable_id(k).unwrap()
}
fn ready(g: &mut GameState, x: ObjectId) -> Option<LegalAction> {
    g.turn.priority_player = Some(A);
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
}
fn activate(g: &mut GameState, x: ObjectId) {
    let a = ready(g, x).expect("legal activation");
    perform(g, a, 0, false);
}
fn can(g: &mut GameState, id: ObjectId, p: PlayerId) -> bool {
    g.turn.priority_player = Some(p);
    ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
}
fn reply(g: &GameState, p: PlayerId) {
    let mut h = g.clone();
    let i = h.create_object_from_definition(&boon("Reply", 0), p, Zone::Hand);
    assert!(can(&mut h, i, p));
}
const GY: Zone = Zone::Graveyard;
const EX: Zone = Zone::Exile;
fn put(g: &mut GameState, d: &CardDefinition, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, A, z)
}
fn sorcery(name: &str, n: u32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Sorcery])
        .mana_cost(ManaCost::from_generic(n))
        .with_spell_effect(vec![Effect::gain_life(2)])
        .build()
}
fn xspell() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Variable")
        .card_types(vec![CardType::Instant])
        .mana_cost(ManaCost::from_symbols(vec![
            ManaSymbol::X,
            ManaSymbol::Blue,
            ManaSymbol::Blue,
        ]))
        .with_spell_effect(vec![Effect::gain_life(1)])
        .build()
}
fn empty(g: &GameState) {
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
}
fn origin(g: &GameState, z: Zone) {
    let e = g.stack.last().expect("new spell");
    assert!(!e.is_ability);
    assert_eq!(e.controller, A);
    assert_eq!(
        g.cast_origin_snapshot(e.object_id)
            .expect("completed cast")
            .zone,
        z
    );
}
fn event(g: &mut GameState, src: ObjectId, event: TriggerEvent) {
    let mut q = TriggerQueue::new();
    for t in check_triggers(g, &event) {
        if t.source == src {
            q.add(t);
        }
    }
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(g, &mut q, &mut Plan::new(true)).unwrap();
}
fn hit(g: &mut GameState, src: ObjectId, by: ObjectId, t: DamageTarget) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    event(
        g,
        src,
        TriggerEvent::new_with_provenance(
            DamageEvent::with_cause(by, t, 2, true, EventCause::combat_damage(by)),
            Default::default(),
        ),
    );
}
fn upkeep(g: &mut GameState, src: ObjectId) {
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    event(
        g,
        src,
        TriggerEvent::new_with_provenance(BeginningOfUpkeepEvent::new(A), Default::default()),
    );
}
fn sba(g: &mut GameState) {
    ironsmith::apply_state_based_actions(&mut *g).unwrap();
}
fn clean(g: &mut GameState) {
    sba(g);
    assert!(g.stack.is_empty());
    for z in [EX, GY, Zone::Hand, Zone::Library] {
        for id in g.objects_in_zone(z) {
            assert_ne!(g.object(id).unwrap().kind, ObjectKind::SpellCopy);
        }
    }
}
fn split(g: &mut GameState) -> CardDefinition {
    static PAIR: std::sync::OnceLock<Vec<CardDefinition>> = std::sync::OnceLock::new();
    let pair = PAIR.get_or_init(|| subject(&json!({"route":"fire-ice","faces":["Fire","Ice"]})));
    for d in pair {
        g.register_linked_face_definition(d);
    }
    pair[0].clone()
}
fn elite(c: &Case) {
    let mut g = game();
    let doubled = c.id == 63366;
    let d = match c.id {
        19947 => xspell(),
        19948 => split(&mut g),
        19949 => named("mandate-of-peace", "Mandate of Peace"),
        _ => boon("First instant", 3),
    };
    put(&mut g, &d, Zone::Hand);
    let actual = if doubled {
        named("elite-arcanist", "Elite Arcanist")
    } else {
        c.def.clone()
    };
    let copier = if doubled {
        put(&mut g, &boon("Second instant", 1), Zone::Hand);
        Some(place(&mut g, &c.def))
    } else {
        None
    };
    let mut src = enter(&mut g, &actual);
    assert_eq!(g.stack.len(), 1);
    if let Some(x) = copier {
        mana(&mut g, "2");
        activate(&mut g, x);
        resolve(&mut g, true);
        assert_eq!(g.stack.len(), 2);
        resolve(&mut g, true);
    }
    resolve(&mut g, true);
    assert_eq!(g.exile.len(), 1 + usize::from(doubled));
    if c.id == 19946 {
        let old = g.move_object_by_effect(src, GY).unwrap();
        assert!(ready(&mut g, src).is_none());
        put(&mut g, &boon("Replacement", 1), Zone::Hand);
        src = g.move_object_by_effect(old, BF).unwrap();
        drain(&mut g);
        resolve(&mut g, true);
        assert_eq!(g.exile.len(), 2);
    }
    g.remove_summoning_sickness(src);
    let cost = match c.id {
        19946 => 1,
        19947 | 19949 => 2,
        19948 | 63366 => 4,
        _ => 3,
    };
    g.player_mut(A).unwrap().mana_pool.colorless = cost - 1;
    assert!(
        ready(&mut g, src).is_none(),
        "activation requires the full exiled mana value"
    );
    g.player_mut(A).unwrap().mana_pool.colorless += 1;
    let a = ready(&mut g, src).unwrap();
    perform(&mut g, a, cost as u32, false);
    empty(&g);
    assert!(g.is_tapped(src));
    if c.id == 19949 {
        let mut h = g.clone();
        resolve(&mut h, true);
        assert!(h.stack.is_empty());
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::BeginCombat);
    }
    if c.id == 19948 {
        for side in ["Ice", "Fire"] {
            let mut h = g.clone();
            let mut p = Plan::new(true);
            p.name = side.into();
            execute(&mut h, &mut p);
            assert_eq!(h.stack.len(), 1);
            origin(&h, EX);
            assert_eq!(h.current_name(h.stack[0].object_id).as_deref(), Some(side));
        }
        return;
    }
    if doubled {
        let mut h = g.clone();
        resolve(&mut h, false);
        clean(&mut h);
    }
    resolve(&mut g, true);
    assert_eq!(g.stack.len(), 1 + usize::from(doubled));
    origin(&g, EX);
    if c.id == 19946 {
        assert_eq!(
            g.current_name(g.stack[0].object_id).as_deref(),
            Some("Replacement")
        );
    }
    if c.id == 19947 {
        assert_eq!(g.stack[0].x_value.unwrap_or(0), 0);
    }
    if doubled {
        assert_ne!(
            g.current_name(g.stack[0].object_id),
            g.current_name(g.stack[1].object_id)
        );
        resolve(&mut g, true);
        resolve(&mut g, true);
        assert_eq!(g.player(A).unwrap().life, 22);
    }
}
fn mirror(c: &Case) {
    let mut g = game();
    let src = place(&mut g, &c.def);
    let d = if c.id == 47893 {
        split(&mut g)
    } else {
        boon("Imprint", 4)
    };
    let x = put(&mut g, &d, Zone::Hand);
    let decoy = put(&mut g, &boon("Other", 3), Zone::Hand);
    if c.id == 47891 {
        upkeep(&mut g, src);
    }
    mana(&mut g, "4");
    let a = ready(&mut g, src).unwrap();
    perform(&mut g, a, 4, false);
    empty(&g);
    let mut h = g.clone();
    resolve(&mut h, false);
    assert!(h.player(A).unwrap().hand.contains(&x));
    assert!(h.exile.is_empty());
    resolve(&mut g, true);
    assert_eq!(g.exile.len(), 1);
    assert!(g.player(A).unwrap().hand.contains(&decoy));
    if c.id != 47891 {
        upkeep(&mut g, src);
    }
    for choice in ["", "Ice", "Fire"] {
        if (c.id == 47893) == choice.is_empty() {
            continue;
        }
        let mut h = g.clone();
        let mut dm = Plan::new(true);
        dm.name = choice.into();
        execute(&mut h, &mut dm);
        assert_eq!(h.stack.len(), 1);
        origin(&h, EX);
        assert_eq!(h.exile.len(), 1);
        if !choice.is_empty() {
            assert_eq!(
                h.current_name(h.stack[0].object_id).as_deref(),
                Some(choice)
            );
        }
    }
    if c.id == 47892 {
        for yes in [false, true] {
            let mut h = g.clone();
            let mut dm = Plan::new(yes);
            dm.left = usize::from(yes);
            execute(&mut h, &mut dm);
            clean(&mut h);
            assert_eq!(h.exile.len(), 1);
        }
    }
}
fn garth(c: &Case) {
    let mut g = game();
    let names = [
        "Black Lotus",
        "Disenchant",
        "Braingeyser",
        "Terror",
        "Shivan Dragon",
        "Regrowth",
    ];
    for n in names {
        let mut d = named(&n.to_lowercase().replace(' ', "-"), n);
        g.register_linked_face_definition(&d);
        d.card.name = n.to_lowercase().into();
        g.register_linked_face_definition(&d);
    }
    let src = place(&mut g, &c.def);
    g.remove_summoning_sickness(src);
    let choose = |g: &mut GameState, x: ObjectId, n: &str, yes: bool| {
        let p = g.current_controller(x).unwrap();
        g.untap(x);
        g.remove_summoning_sickness(x);
        g.turn.priority_player = Some(p);
        let a = ironsmith::compute_legal_actions(g, p)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
            .unwrap();
        super::myriad::act(g, p, a, &mut First).unwrap();
        let mut dm = Plan::new(yes);
        dm.name = n.into();
        execute(g, &mut dm);
        dm.menus
    };
    let history = |g: &GameState, x: ObjectId, n: &str| {
        g.chosen_named_option(x)
            .unwrap_or_default()
            .to_lowercase()
            .contains(&n.to_lowercase())
    };
    match c.id {
        25988 | 25989 => {
            choose(&mut g, src, names[0], false);
            clean(&mut g);
            assert!(history(&g, src, names[0]));
            if c.id == 25989 {
                g.set_current_controller(src, B).unwrap();
            }
            let choices = choose(&mut g, src, names[1], false);
            assert!(!choices.is_empty());
            assert!(
                !choices
                    .iter()
                    .any(|s| s.to_lowercase().contains("black lotus"))
            );
            assert!(history(&g, src, names[1]));
            if c.id == 25989 {
                let other = place(&mut g, &c.def);
                choose(&mut g, other, names[0], true);
                assert_eq!(g.stack.len(), 1);
                resolve(&mut g, true);
                let gone = g.move_object_by_effect(src, EX).unwrap();
                g.move_object_by_effect(other, GY).unwrap();
                let back = g.move_object_by_effect(gone, BF).unwrap();
                assert!(!history(&g, back, names[0]));
                choose(&mut g, back, names[0], true);
                assert_eq!(g.stack.len(), 1);
            }
        }
        25990 => {
            for n in names {
                choose(&mut g, src, n, false);
                assert!(history(&g, src, n));
            }
            assert!(choose(&mut g, src, "Black Lotus", true).is_empty());
            clean(&mut g);
        }
        25992 => {
            place(&mut g, &named("anointed-procession", "Anointed Procession"));
            choose(&mut g, src, names[0], true);
            let id = g.stack[0].object_id;
            assert_eq!(g.object(id).unwrap().kind, ObjectKind::SpellCopy);
            resolve(&mut g, true);
            let ts = g
                .battlefield
                .iter()
                .filter_map(|&id| g.object(id).filter(|o| o.kind == ObjectKind::Token))
                .collect::<Vec<_>>();
            assert_eq!(ts.len(), 1);
            assert!(ts[0].name.eq_ignore_ascii_case("Black Lotus"));
        }
        25993 => {
            g.turn.active_player = B;
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
            let mut h = g.clone();
            choose(&mut h, src, names[4], true);
            clean(&mut h);
            mana(&mut g, "4rr");
            choose(&mut g, src, names[4], true);
            assert_eq!(g.stack.len(), 1);
            empty(&g);
            assert!(
                g.object(g.stack[0].object_id)
                    .unwrap()
                    .name
                    .eq_ignore_ascii_case(names[4])
            );
        }
        _ => unreachable!(),
    }
}
fn lore(c: &Case) {
    let mut g = game();
    let zero = |g: &GameState, id: ObjectId| {
        assert_eq!(g.calculated_power(id), Some(0));
        assert_eq!(g.calculated_toughness(id), Some(0));
    };
    if c.id == 39261 {
        let x = put(&mut g, &c.def, GY);
        let k = g.object(x).unwrap().stable_id;
        let d = CardDefinitionBuilder::new(CardId::new(), "Revive")
            .card_types(vec![CardType::Sorcery])
            .mana_cost(ManaCost::from_generic(3))
            .with_spell_effect(vec![Effect::return_from_graveyard_to_battlefield(
                ChooseSpec::SpecificObject(x),
                false,
            )])
            .build();
        spell(&mut g, &d, A, vec![]);
        resolve(&mut g, true);
        let id = g.find_object_by_stable_id(k).unwrap();
        assert!(g.battlefield.contains(&id));
        zero(&g, id);
        assert!(g.exile.is_empty());
        assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
        return;
    }
    let card = sorcery("Linked", 4);
    let x = if c.id != 39262 {
        Some(put(&mut g, &card, GY))
    } else {
        None
    };
    let key = x.map(|i| g.object(i).unwrap().stable_id);
    let src = enter(&mut g, &c.def);
    let sk = g.object(src).unwrap().stable_id;
    if c.id == 39262 {
        assert!(g.battlefield.contains(&src));
        zero(&g, src);
        sba(&mut g);
        assert!(
            g.player(A)
                .unwrap()
                .graveyard
                .contains(&g.find_object_by_stable_id(sk).unwrap())
        );
        return;
    }
    let key = key.unwrap();
    let ex = g.find_object_by_stable_id(key).unwrap();
    assert!(g.exile.contains(&ex));
    assert_eq!(g.calculated_power(src), Some(4));
    assert_eq!(g.calculated_toughness(src), Some(4));
    if c.id == 39259 {
        for z in [GY, Zone::Hand, EX, Zone::Library] {
            let mut h = g.clone();
            let id = h.move_object_by_effect(src, z).unwrap();
            zero(&h, id);
        }
        return;
    }
    if c.id == 39265 {
        g.move_object_by_effect(ex, GY).unwrap();
        zero(&g, src);
        sba(&mut g);
        assert!(!g.battlefield.contains(&src));
        return;
    }
    let foe = g.create_object_from_definition(&body("Attacker"), B, BF);
    let walker = CardDefinitionBuilder::new(CardId::new(), "Walker")
        .card_types(vec![CardType::Planeswalker])
        .loyalty(6)
        .build();
    let w = g.create_object_from_definition(&walker, B, BF);
    for target in [
        DamageTarget::Player(B),
        DamageTarget::Object(w),
        DamageTarget::Object(foe),
    ] {
        let mut h = g.clone();
        if matches!(target,DamageTarget::Object(id) if id==foe) {
            h.turn.active_player = B;
        }
        hit(&mut h, src, src, target);
        assert!(h.battlefield.contains(&src));
        let mut decline = h.clone();
        resolve(&mut decline, false);
        assert!(decline.battlefield.contains(&src));
        assert!(decline.stack.is_empty());
        let mut gone = h.clone();
        gone.move_object_by_effect(src, GY).unwrap();
        resolve(&mut gone, true);
        assert!(gone.stack.is_empty());
        assert!(gone.exile.contains(&ex));
        resolve(&mut h, true);
        assert!(!h.battlefield.contains(&src));
        origin(&h, EX);
        assert_eq!(
            h.stack[0].object_id,
            h.find_object_by_stable_id(key).unwrap()
        );
        resolve(&mut h, true);
        assert_eq!(h.player(A).unwrap().life, 22);
    }
}
fn volute(c: &Case) {
    let mut g = game();
    let d = boon("Enchanted", 3);
    let x = g.create_object_from_definition(&d, B, GY);
    let key = g.object(x).unwrap().stable_id;
    let cause = sorcery("Trigger", 0);
    let wrong = put(&mut g, &cause, GY);
    let id = put(&mut g, &c.def, Zone::Hand);
    fund(&mut g, A, &c.def);
    let sk = g.object(id).unwrap().stable_id;
    let mut no = g.clone();
    no.move_object_by_effect(x, EX).unwrap();
    assert!(!can(&mut no, id, A));
    let a = ironsmith::compute_legal_actions(&g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
        .unwrap();
    perform(&mut g, a, 0, false);
    assert_eq!(g.stack[0].targets, vec![Target::Object(x)]);
    resolve(&mut g, true);
    sba(&mut g);
    let src = g.find_object_by_stable_id(sk).unwrap();
    assert!(g.battlefield.contains(&src));
    assert!(g.player(B).unwrap().graveyard.contains(&x));
    assert!(g.object(x).unwrap().attachments.contains(&src));
    assert!(!g.object(wrong).unwrap().attachments.contains(&src));
    if c.id == 61455 {
        g.move_object_by_effect(x, EX).unwrap();
        sba(&mut g);
        assert!(
            g.player(A)
                .unwrap()
                .graveyard
                .contains(&g.find_object_by_stable_id(sk).unwrap())
        );
        return;
    }
    let original = cast(&mut g, A, &cause, 0, false);
    assert_eq!(g.stack.len(), 2);
    assert_eq!(g.stack[1].object_id, src);
    if c.id == 61456 {
        g.move_object_by_effect(src, GY).unwrap();
    }
    if matches!(c.id, 61456 | 61457) {
        g.move_object_by_effect(x, EX).unwrap();
        sba(&mut g);
        assert!(!g.battlefield.contains(&src));
    }
    if c.id == 61460 {
        let mut decline = g.clone();
        resolve(&mut decline, false);
        sba(&mut decline);
        assert_eq!(decline.stack.len(), 1);
        assert!(decline.object(x).unwrap().attachments.contains(&src));
        assert_eq!(decline.player(B).unwrap().graveyard.len(), 1);
    }
    for next in [false, true] {
        let mut h = g.clone();
        let y = next.then(|| put(&mut h, &boon("Next", 1), GY));
        resolve(&mut h, true);
        assert_eq!(h.stack[0].object_id, original);
        if c.id == 61457 {
            assert_eq!(h.stack.len(), 1);
            continue;
        }
        assert_eq!(h.stack.len(), 2);
        // For LKI the original instant is already in exile. Only the
        // identity of the copied card matters here, not its cast origin.
        if c.id == 61456 {
            assert_eq!(
                h.object(h.stack[1].object_id).unwrap().name,
                g.object(g.find_object_by_stable_id(key).unwrap())
                    .unwrap()
                    .name
            );
        } else {
            origin(&h, GY);
        }
        assert!(h.exile.contains(&h.find_object_by_stable_id(key).unwrap()));
        sba(&mut h);
        if c.id != 61456 {
            if let Some(y) = y {
                assert!(h.object(y).unwrap().attachments.contains(&src));
            } else {
                assert!(!h.battlefield.contains(&src));
            }
        }
        resolve(&mut h, true);
        assert_eq!(h.player(A).unwrap().life, 21);
    }
}
fn book(c: &Case) {
    for roll in match c.id {
        75727 => vec![10, 19],
        75728 => vec![1, 9],
        75730 => vec![1, 10, 20],
        _ => vec![20],
    } {
        let mut g = game();
        let src = place(&mut g, &c.def);
        if c.id == 75726 {
            let other = place(&mut g, &c.def);
            put(&mut g, &boon("Unrelated", 2), GY);
            g.force_next_die_roll(1);
            activate(&mut g, other);
            resolve(&mut g, false);
            clean(&mut g);
            assert_eq!(g.exile.len(), 1);
        }
        if c.id == 75729 {
            put(&mut g, &boon("Prior", 1), GY);
            g.force_next_die_roll(1);
            activate(&mut g, src);
            resolve(&mut g, false);
            clean(&mut g);
            g.untap(src);
        }
        let d = CardDefinitionBuilder::new(CardId::new(), "Named")
            .card_types(vec![CardType::Sorcery])
            .mana_cost(ManaCost::from_generic(3))
            .additional_cost(TotalCost::from_cost(Cost::life(1)))
            .kicker(TotalCost::from_cost(Cost::life(2)))
            .with_spell_effect(vec![Effect::gain_life(5)])
            .build();
        let x = put(&mut g, &d, GY);
        let k = g.object(x).unwrap().stable_id;
        activate(&mut g, src);
        let n = if roll < 10 {
            3
        } else if roll < 20 {
            1
        } else {
            0
        };
        g.player_mut(A).unwrap().mana_pool.colorless = n;
        g.force_next_die_roll(roll);
        resolve(&mut g, c.id != 75730);
        assert!(g.exile.contains(&g.find_object_by_stable_id(k).unwrap()));
        if c.id == 75730 {
            clean(&mut g);
            continue;
        }
        assert_eq!(g.stack.len(), 1 + usize::from(c.id == 75729));
        assert!(
            g.stack
                .iter()
                .any(|e| g.object(e.object_id).unwrap().name == "Named"
                    && e.optional_costs_paid.was_kicked())
        );
        assert_eq!(g.player(A).unwrap().life, 17);
        empty(&g);
        origin(&g, EX);
    }
}
fn twine(c: &Case) {
    let mastery = c.id < 50000;
    for reverse in [false, true] {
        let mut g = game();
        let a = sorcery("First", 2);
        let b = if c.id == 61433 {
            named("counterspell", "Counterspell")
        } else {
            boon("Second", 3)
        };
        let x = put(&mut g, &a, GY);
        let y = g.create_object_from_definition(&b, if mastery { A } else { B }, GY);
        let keys = [
            g.object(x).unwrap().stable_id,
            g.object(y).unwrap().stable_id,
        ];
        if mastery {
            let id = put(&mut g, &c.def, Zone::Hand);
            mana(&mut g, "5rrr");
            let action=ironsmith::compute_legal_actions(&g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method:CastingMethod::Alternative(_),..} if *spell_id==id)).unwrap();
            perform(&mut g, action, 0, false);
            empty(&g);
        } else {
            spell(
                &mut g,
                &c.def,
                A,
                vec![Target::Object(x), Target::Object(y)],
            );
        }
        if c.id == 61428 && reverse {
            g.move_object_by_effect(y, Zone::Hand).unwrap();
        }
        let mut dm = Plan::new(true);
        dm.name = if reverse && c.id != 61433 {
            "Second"
        } else {
            "First"
        }
        .into();
        dm.reverse = reverse && c.id != 61433;
        execute(&mut g, &mut dm);
        let n = if c.id == 61428 && reverse { 1 } else { 2 };
        assert_eq!(g.stack.len(), n);
        for k in &keys[..n] {
            assert!(g.exile.contains(&g.find_object_by_stable_id(*k).unwrap()));
        }
        for e in &g.stack {
            assert_eq!(g.cast_origin_snapshot(e.object_id).unwrap().zone, EX);
            assert_eq!(e.controller, A);
        }
        if c.id == 61433 {
            assert_eq!(
                g.stack[1].targets,
                vec![Target::Object(g.stack[0].object_id)]
            );
            resolve(&mut g, true);
            assert!(g.stack.is_empty());
            continue;
        }
        if matches!(c.id, 43006 | 61434) {
            assert_eq!(
                g.current_name(g.stack[0].object_id).unwrap().to_string(),
                dm.name
            );
        }
        let amount = if g.object(g.stack.last().unwrap().object_id).unwrap().name == "First" {
            2
        } else {
            1
        };
        resolve(&mut g, true);
        assert_eq!(g.player(A).unwrap().life, 20 + amount);
        if n == 2 {
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().life, 23);
        }
    }
}
fn pass(g: &mut GameState, dm: &mut Plan) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    let mut s = PriorityLoopState::new(g.players_in_game());
    for _ in 0..g.players_in_game() {
        answer(
            g,
            &mut q,
            &mut s,
            &PriorityResponse::PriorityAction(LegalAction::PassPriority),
            dm,
        )
        .unwrap();
    }
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn combat(c: &Case) {
    let mut g = game();
    let d = sorcery("Offer", 2);
    if c.id == 16412 {
        let x = put(&mut g, &c.def, GY);
        for _ in 0..4 {
            put(&mut g, &d, GY);
        }
        mana(&mut g, "uuuu");
        assert!(can(&mut g, x, A));
        g.turn.active_player = B;
        assert!(!can(&mut g, x, A));
        g.turn.active_player = A;
        spell(&mut g, &boon("Holding", 0), B, vec![]);
        assert!(!can(&mut g, x, A));
        return;
    }
    if matches!(c.id, 64281 | 64284) {
        let who = creature(&mut g, "Attacker", 2, 2);
        let x = put(&mut g, &d, GY);
        spell(&mut g, &c.def, A, vec![Target::Object(x)]);
        resolve(&mut g, true);
        assert_eq!(g.exile.len(), 1);
        let mage = place(&mut g, &named("archmage-emeritus", "Archmage Emeritus"));
        let ev = TriggerEvent::new_with_provenance(
            DamageEvent::with_cause(
                who,
                DamageTarget::Player(B),
                2,
                true,
                EventCause::combat_damage(who),
            ),
            Default::default(),
        );
        let mut q = TriggerQueue::new();
        for t in check_triggers(&g, &ev) {
            q.add(t);
        }
        q.entries
            .extend(ironsmith::triggers::check_delayed_triggers(&mut g, &ev));
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        assert_eq!(g.stack.len(), 1);
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::CombatDamage);
        for yes in [false, true] {
            let mut h = g.clone();
            let q = pass(&mut h, &mut Plan::new(yes));
            assert_eq!(h.stack.len(), usize::from(yes));
            assert_eq!(
                q.entries.iter().filter(|t| t.source == mage).count(),
                usize::from(yes)
            );
            if yes {
                origin(&h, EX);
            }
        }
        return;
    }
    let x = g.create_object_from_definition(
        &d,
        if matches!(c.id, 15670 | 15672 | 61097) {
            B
        } else {
            A
        },
        if matches!(c.id, 15670 | 15672) {
            Zone::Library
        } else {
            GY
        },
    );
    let key = g.object(x).unwrap().stable_id;
    let src = if c.id == 2998 {
        fund(&mut g, A, &c.def);
        let id = cast(&mut g, A, &c.def, 0, false);
        let sk = g.object(id).unwrap().stable_id;
        resolve(&mut g, true);
        drain(&mut g);
        g.find_object_by_stable_id(sk).unwrap()
    } else {
        place(&mut g, &c.def)
    };
    match c.id {
        2998 => {}
        61097 => {
            let token = g.create_token_object_from_definition(&body("Token"), A, BF);
            hit(&mut g, src, token, DamageTarget::Player(B));
        }
        15670 | 15672 => hit(&mut g, src, src, DamageTarget::Player(B)),
        _ => {
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            event(
                &mut g,
                src,
                TriggerEvent::new_with_provenance(
                    CreatureAttackedEvent::new(src, AttackEventTarget::Player(B)),
                    Default::default(),
                ),
            );
        }
    }
    assert_eq!(g.stack.len(), 1);
    if matches!(c.id, 2998 | 44542) {
        assert_eq!(g.stack[0].targets, vec![Target::Object(x)]);
        let mut h = g.clone();
        let power = h.calculated_power(src).unwrap();
        h.add_counters(
            src,
            CounterType::MinusOneMinusOne,
            (power - if c.id == 2998 { 1 } else { 2 }) as u32,
        )
        .unwrap();
        resolve(&mut h, true);
        assert!(h.stack.is_empty());
        assert!(h.player(A).unwrap().graveyard.contains(&x));
        resolve(&mut g, true);
        origin(&g, EX);
        assert!(g.exile.contains(&g.find_object_by_stable_id(key).unwrap()));
        return;
    }
    let costly = matches!(c.id, 16411..=16415);
    if costly {
        let mut h = g.clone();
        resolve(&mut h, true);
        clean(&mut h);
        assert!(h.exile.contains(&h.find_object_by_stable_id(key).unwrap()));
        mana(&mut g, "2");
    }
    for yes in [true, false] {
        let mut h = g.clone();
        resolve(&mut h, yes);
        let now = h.find_object_by_stable_id(key).unwrap();
        if matches!(c.id, 15670 | 15672) {
            if yes {
                assert_eq!(h.stack[0].object_id, now);
            } else {
                assert!(h.player(B).unwrap().library.contains(&now));
            }
        } else {
            assert!(
                h.exile.contains(&now),
                "cast={yes}, original now {:?}",
                h.object(now).unwrap().zone
            );
        }
        if yes {
            origin(&h, EX);
            empty(&h);
        } else {
            clean(&mut h);
            assert!(!can(&mut h, now, A));
        }
    }
}
fn entry(c: &Case) {
    let mut g = game();
    if matches!(c.id, 17049 | 17050) {
        let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
        g.turn.active_player = A;
        g.turn.priority_player = Some(A);
        g.turn.turn_number = 2;
        g.turn.phase = Phase::FirstMain;
        for p in [B, PlayerId(2)] {
            g.create_object_from_definition(&boon("Offer", 2), p, GY);
        }
        enter(&mut g, &c.def);
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].targets.len(), 2);
        assert_ne!(g.stack[0].targets[0], g.stack[0].targets[1]);
        resolve(&mut g, true);
        assert_eq!(g.stack.len(), 2);
        let before = g.stack[0].object_id;
        resolve(&mut g, true);
        assert_eq!(g.stack[0].object_id, before);
        assert_eq!(g.player(A).unwrap().life, 21);
        resolve(&mut g, true);
        assert_eq!(g.exile.len(), 2);
        return;
    }
    let artifact = c.id == 56614;
    let d = if artifact {
        body("Relic")
    } else {
        boon("Buried", 3)
    };
    let x = put(&mut g, &d, GY);
    let key = g.object(x).unwrap().stable_id;
    let src = enter(&mut g, &c.def);
    assert_eq!(g.stack.len(), 1);
    if matches!(c.id, 7336 | 7338) {
        assert!(g.stack[0].targets.is_empty());
        mana(&mut g, "2r");
        let mut q = pass(&mut g, &mut Plan::new(true));
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Plan::new(true)).unwrap();
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].targets, vec![Target::Object(x)]);
        assert_eq!(g.counter_count(src, PLUS), 0);
        reply(&g, B);
        for yes in [false, true] {
            let mut h = g.clone();
            resolve(&mut h, yes);
            assert!(h.exile.contains(&h.find_object_by_stable_id(key).unwrap()));
            assert_eq!(h.counter_count(src, PLUS), 1);
            assert_eq!(h.stack.len(), usize::from(yes));
        }
        return;
    }
    let mut h = g.clone();
    resolve(&mut h, false);
    assert!(h.stack.is_empty());
    assert!(!can(&mut h, x, A));
    resolve(&mut g, true);
    assert_eq!(g.stack.len(), 1);
    origin(&g, GY);
    if artifact {
        let id = g.stack[0].object_id;
        let who = g.new_object_id();
        g.push_to_stack(StackEntry::ability(
            who,
            B,
            vec![Effect::counter(ChooseSpec::SpecificObject(id))],
        ));
        resolve(&mut g, true);
        assert!(
            g.player(A)
                .unwrap()
                .graveyard
                .contains(&g.find_object_by_stable_id(key).unwrap())
        );
    }
}
fn copies(c: &Case) {
    let chandra = c.id < 20000;
    let crucible = c.id > 70000;
    let mut g = game();
    let d = match c.id {
        10858 | 75818 => xspell(),
        10857 => CardDefinitionBuilder::new(CardId::new(), "Extra")
            .card_types(vec![CardType::Sorcery])
            .mana_cost(ManaCost::from_generic(2))
            .kicker(TotalCost::from_cost(Cost::life(1)))
            .with_spell_effect(vec![Effect::gain_life(3)])
            .build(),
        _ => sorcery("Copied", 2),
    };
    let n = if chandra {
        3
    } else if crucible {
        1
    } else {
        2
    };
    let key = if chandra {
        let src = place(&mut g, &c.def);
        let (i, p) = c
            .def
            .abilities
            .iter()
            .enumerate()
            .filter_map(|(i, a)| match &a.kind {
                AbilityKind::Activated(a) => Some((i, a.effects.clone())),
                _ => None,
            })
            .last()
            .unwrap();
        g.push_to_stack(StackEntry::ability(src, A, p).with_ability_index(i));
        put(&mut g, &boon("Unrelated", 3), EX);
        for _ in 0..9 {
            put(&mut g, &body("Creature"), Zone::Library);
        }
        if c.id == 10864 {
            let mut h = g.clone();
            put(
                &mut h,
                &named("mandate-of-peace", "Mandate of Peace"),
                Zone::Library,
            );
            resolve(&mut h, true);
            assert!(h.stack.is_empty());
        }
        put(&mut g, &d, Zone::Library)
    } else if crucible {
        let src = place(&mut g, &c.def);
        let land = CardDefinitionBuilder::new(CardId::new(), "Land")
            .card_types(vec![CardType::Land])
            .build();
        for _ in 0..2 {
            put(&mut g, &land, Zone::Library);
        }
        g.turn.phase = Phase::Ending;
        g.turn.step = Some(Step::End);
        event(
            &mut g,
            src,
            TriggerEvent::new_with_provenance(BeginningOfEndStepEvent::new(A), Default::default()),
        );
        put(&mut g, &d, GY)
    } else {
        let x = put(&mut g, &d, GY);
        let creature = CardDefinitionBuilder::new(CardId::new(), "Crew")
            .card_types(vec![CardType::Creature])
            .subtypes(vec![Subtype::Human, Subtype::Wizard])
            .power_toughness(PowerToughness::fixed(2, 3))
            .build();
        place(&mut g, &creature);
        spell(&mut g, &c.def, A, vec![Target::Object(x)]);
        x
    };
    let key = g.object(key).unwrap().stable_id;
    for take in 0..=n {
        let mut h = g.clone();
        let mut p = Plan::new(take != 0);
        p.left = take;
        execute(&mut h, &mut p);
        sba(&mut h);
        assert!(h.exile.contains(&h.find_object_by_stable_id(key).unwrap()));
        assert_eq!(h.stack.len(), take, "copy decisions: {:?}", p.menus);
        for e in &h.stack {
            assert_eq!(h.object(e.object_id).unwrap().name, d.card.name);
            assert_eq!(h.cast_origin_snapshot(e.object_id).unwrap().zone, EX);
            assert_eq!(e.x_value.unwrap_or(0), 0);
            if c.id == 10857 {
                assert!(e.optional_costs_paid.was_kicked());
            }
        }
        if take == 0 {
            clean(&mut h);
        }
    }
}
fn watch(c: &Case) {
    let mut g = game();
    let src = place(&mut g, if c.id == 29431 { &c.faces[1] } else { &c.def });
    let d = boon("Witness", 0);
    match c.id {
        29431 | 71575 => {
            let x = put(&mut g, &d, EX);
            let who = creature(&mut g, "Copy", 1, 1);
            g.push_to_stack(StackEntry::ability(
                who,
                A,
                vec![Effect::cast_encoded_card_copy(x)],
            ));
            let mut q = pass(&mut g, &mut Plan::new(true));
            origin(&g, EX);
            assert_eq!(q.entries.iter().filter(|t| t.source == src).count(), 1);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            resolve(&mut g, true);
            if c.id == 29431 {
                assert_eq!(g.counter_count(src, PLUS), 1);
            } else {
                assert_eq!(g.player(B).unwrap().life, 19);
            }
            resolve(&mut g, true);
            cast(&mut g, A, &d, 0, false);
            assert_eq!(g.stack.len(), 1);
        }
        2937 => {
            put(&mut g, &sorcery("Offer", 3), GY);
            let original = cast(&mut g, A, &d, 0, false);
            assert_eq!(g.stack.len(), 2);
            for yes in [false, true] {
                let mut h = g.clone();
                resolve(&mut h, yes);
                sba(&mut h);
                assert_eq!(h.stack.len(), 1 + usize::from(yes));
                assert_eq!(h.stack[0].object_id, original);
                assert_eq!(h.exile.len(), 1);
                if yes {
                    origin(&h, EX);
                } else {
                    let exile = h.exile[0];
                    assert!(!can(&mut h, exile, A));
                }
            }
        }
        22263 | 22264 | 22266 => {
            if c.id == 22264 {
                cast(&mut g, B, &boon("Foreign", 0), 0, false);
                resolve(&mut g, false);
                clean(&mut g);
                assert_eq!(g.exile.len(), 1);
            }
            let d = match c.id {
                22263 => CardDefinitionBuilder::new(CardId::new(), "Optional")
                    .card_types(vec![CardType::Instant])
                    .mana_cost(ManaCost::from_symbols(vec![
                        ManaSymbol::X,
                        ManaSymbol::Blue,
                    ]))
                    .kicker(TotalCost::from_cost(Cost::life(2)))
                    .with_spell_effect(vec![Effect::gain_life(1)])
                    .build(),
                22266 => named("train-of-thought", "Train of Thought"),
                _ => d,
            };
            fund(&mut g, A, &d);
            cast(&mut g, A, &d, 0, false);
            assert_eq!(g.stack.len(), 2);
            if c.id == 22266 {
                mana(&mut g, "1u");
            }
            let q = pass(&mut g, &mut Plan::new(true));
            assert_eq!(g.stack.len(), if c.id == 22264 { 2 } else { 1 });
            origin(&g, EX);
            match c.id {
                22263 => {
                    assert_eq!(g.stack[0].x_value.unwrap_or(0), 0);
                    assert!(g.stack[0].optional_costs_paid.was_kicked());
                    assert_eq!(g.player(A).unwrap().life, 18);
                }
                22264 => {
                    assert!(g.stack.iter().all(|e| e.controller == A));
                    assert!(
                        g.stack
                            .iter()
                            .any(|e| g.object(e.object_id).unwrap().name == "Foreign")
                    );
                }
                _ => {
                    empty(&g);
                    assert!(q.entries.iter().any(|t| t.source != src));
                }
            }
        }
        70351..=70353 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Repeat")
                .card_types(vec![CardType::Instant])
                .mana_cost(ManaCost::from_generic(4))
                .kicker(TotalCost::from_cost(Cost::life(2)))
                .with_spell_effect(vec![Effect::gain_life(1)])
                .build();
            let p = if c.id == 70352 { B } else { A };
            fund(&mut g, p, &d);
            cast(&mut g, p, &d, 0, false);
            resolve(&mut g, true);
            put(&mut g, &d, Zone::Hand);
            put(&mut g, &d, Zone::Hand);
            mana(&mut g, "1");
            activate(&mut g, src);
            empty(&g);
            let mut h = g.clone();
            resolve(&mut h, false);
            assert!(h.stack.is_empty());
            assert_eq!(h.player(A).unwrap().hand.len(), 2);
            resolve(&mut g, true);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            origin(&g, Zone::Hand);
            if c.id == 70353 {
                assert!(g.stack[0].optional_costs_paid.was_kicked());
                assert_eq!(g.player(A).unwrap().life, 19);
            }
            resolve(&mut g, true);
            let left = g.player(A).unwrap().hand[0];
            assert!(!can(&mut g, left, A));
        }
        _ => unreachable!(),
    }
}
fn kaho(c: &Case) {
    let mut g = game();
    put(&mut g, &boon("Eligible", 2), Zone::Library);
    let src = enter(&mut g, &c.def);
    resolve(&mut g, true);
    assert_eq!(g.exile.len(), 1);
    let ex = g.exile[0];
    let key = g.object(ex).unwrap().stable_id;
    let other = put(&mut g, &boon("Unrelated", 2), EX);
    if c.id == 35767 {
        g.move_object_by_effect(ex, Zone::Hand).unwrap();
    }
    let p = if c.id == 35768 {
        g.set_current_controller(src, B).unwrap();
        B
    } else {
        A
    };
    g.remove_summoning_sickness(src);
    g.turn.priority_player = Some(p);
    g.player_mut(p).unwrap().mana_pool.colorless = 2;
    let action = ironsmith::compute_legal_actions(&g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==src))
        .unwrap();
    perform(&mut g, action, 2, false);
    let mut dm = Plan::new(true);
    dm.name = "Unrelated".into();
    execute(&mut g, &mut dm);
    assert!(g.exile.contains(&other));
    if c.id == 35767 {
        assert!(g.stack.is_empty());
    } else {
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].controller, p);
        assert_eq!(
            g.stack[0].object_id,
            g.find_object_by_stable_id(key).unwrap()
        );
        resolve(&mut g, true);
        assert_eq!(g.player(p).unwrap().life, 21);
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "elite" => elite(c),
        "garth" => garth(c),
        "lore" => lore(c),
        "volute" => volute(c),
        "mirror" => mirror(c),
        "spellbook" => book(c),
        "twine" => twine(c),
        "combat" => combat(c),
        "entry" => entry(c),
        "copies" => copies(c),
        "watch" => watch(c),
        "kaho" => kaho(c),
        _ => unreachable!(),
    }
}
