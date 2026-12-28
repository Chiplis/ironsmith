//! Spell identity through delay counters, optional casts during resolution and ongoing exile permissions.
use super::*;
use ironsmith::{
    AttackEventTarget, CastingMethod, ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost,
    ManaSymbol, PriorityLoopState, PriorityResponse, StackEntry, Step, Subtype, Target,
    TriggerEvent, TriggerQueue, check_triggers,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    decisions::context::{
        BooleanContext, DecisionContext, NumberContext, SelectObjectsContext, SelectOptionsContext,
        TargetsContext, TextInputContext,
    },
    events::{
        BeginningOfUpkeepEvent, CreatureAttackedEvent, DamageEvent, DamageTarget, EventCause,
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
    choosers: Vec<PlayerId>,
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
            choosers: vec![],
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
        if self.name == "Answer" && c.description.to_lowercase().contains("search") {
            return true;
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
        self.choosers.push(c.player);
        let mut v = c.options.iter().filter(|o| o.legal).collect::<Vec<_>>();
        if c.description.to_lowercase().contains("card name") {
            self.menus
                .extend(v.iter().map(|o| o.description.to_string()));
        }
        if let Some(o) = v.iter().find(|o| o.description == "Confirm payment") {
            return if self.yes { vec![o.index] } else { vec![0] };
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
        self.choosers.push(c.player);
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
        let n = if self.yes
            || (self.name == "Answer"
                && v.iter()
                    .any(|id| g.object(*id).is_some_and(|o| o.zone == Zone::Library)))
        {
            c.max.unwrap_or(v.len()).min(self.left.max(c.min))
        } else {
            c.min
        };
        v.truncate(n);
        v
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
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
        let response = if matches!(&ctx,DecisionContext::SelectObjects(o) if o.description.starts_with("Reveal cards to splice"))
        {
            out = auto(g, &mut q, &mut s, &ctx, &mut Plan::new(true)).unwrap();
            continue;
        } else if matches!(&ctx,DecisionContext::Number(n) if n.is_x_value) {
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
use Target::{Object as O, Player as P};
const LIB: Zone = Zone::Library;
const C: PlayerId = PlayerId(2);
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.turn_number = 2;
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn later(g: &mut GameState) {
    ironsmith::turn::execute_cleanup_step(g);
    g.next_turn();
    g.next_turn();
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.priority_player = Some(A);
}
fn land() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Island probe")
        .card_types(vec![CardType::Land])
        .build()
}
fn find(g: &GameState, z: Zone, n: &str) -> ObjectId {
    g.objects_in_zone(z)
        .into_iter()
        .find(|id| g.current_name(*id).as_deref() == Some(n))
        .unwrap_or_else(|| panic!("{n} missing in {z:?}"))
}
fn attempt(g: &mut GameState, id: ObjectId, x: u32) {
    g.turn.priority_player = Some(A);
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        .expect("casting permission");
    perform(g, a, x, false);
}
fn action(g: &mut GameState, id: ObjectId, x: u32, mana: bool) {
    g.turn.priority_player = Some(A);
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| match a {
            LegalAction::ActivateManaAbility { source, .. } => mana && *source == id,
            LegalAction::ActivateAbility { source, .. } => !mana && *source == id,
            _ => false,
        })
        .last()
        .expect("activation available");
    perform(g, a, x, false);
}
fn attack(g: &mut GameState, id: ObjectId) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    event(
        g,
        id,
        TriggerEvent::new_with_provenance(
            CreatureAttackedEvent::new(id, AttackEventTarget::Player(B)),
            Default::default(),
        ),
    );
}
fn cancel(g: &mut GameState, id: ObjectId) {
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        src,
        B,
        vec![Effect::counter(ChooseSpec::SpecificObject(id))],
    ));
    resolve(g, false);
    assert!(!g.stack.iter().any(|e| e.object_id == id && !e.is_ability));
}
fn meddling(c: &Case) {
    let mut g = game();
    let target = creature(&mut g, "Host", 2, 5);
    let id = match c.id {
        21259 => spell(
            &mut g,
            &named("lightning-bolt", "Lightning Bolt"),
            A,
            vec![O(target)],
        ),
        21263 => {
            let spell_id = spell(&mut g, &boon("Older", 1), B, vec![]);
            spell(
                &mut g,
                &named("counterspell", "Counterspell"),
                A,
                vec![O(spell_id)],
            )
        }
        21261 => {
            let face = put(&mut g, &named("willbender", "Willbender"), Zone::Hand);
            mana(&mut g, "3");
            let a=ironsmith::compute_legal_actions(&g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method,..}if *spell_id==face && matches!(casting_method.origin_method(),CastingMethod::FaceDown))).unwrap();
            perform(&mut g, a, 0, false);
            let id = g.stack[0].object_id;
            assert!(g.is_face_down(id));
            id
        }
        21266 => {
            let id = put(&mut g, &named("think-twice", "Think Twice"), GY);
            mana(&mut g, "2u");
            attempt(&mut g, id, 0);
            g.stack[0].object_id
        }
        _ => {
            put(
                &mut g,
                &named("desperate-ritual", "Desperate Ritual"),
                Zone::Hand,
            );
            mana(&mut g, "1ru");
            let id = cast(
                &mut g,
                A,
                &named("reach-through-mists", "Reach Through Mists"),
                0,
                false,
            );
            assert_eq!(g.stack[0].spliced_cards.len(), 1);
            id
        }
    };
    let k = g.object(id).unwrap().stable_id;
    let targets = g.stack.last().unwrap().targets.clone();
    let med = put(&mut g, &c.def, Zone::Stack);
    g.push_to_stack(StackEntry::new(med, A).with_targets(vec![O(id)]).with_x(1));
    resolve(&mut g, true);
    assert_eq!(
        g.object(g.find_object_by_stable_id(k).unwrap())
            .unwrap()
            .zone,
        EX
    );
    if c.id == 21263 {
        resolve(&mut g, false);
        assert_eq!(g.player(B).unwrap().life, 21);
    }
    if c.id == 21259 {
        g.phase_out(target);
        assert!(g.is_phased_out(target));
        g.phase_in(target);
    }
    put(&mut g, &land(), LIB);
    later(&mut g);
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    assert_eq!(g.stack.len(), 1);
    resolve(&mut g, true);
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.stack[0].targets, targets);
    assert_eq!(g.object(g.stack[0].object_id).unwrap().stable_id, k);
    resolve(&mut g, true);
    match c.id {
        21259 => assert_eq!(g.damage_on(target), 3),
        21263 => {
            assert_eq!(g.player(B).unwrap().life, 21);
            find(&g, GY, "Counterspell");
        }
        21261 => {
            let x = g.find_object_by_stable_id(k).unwrap();
            assert!(g.battlefield.contains(&x) && !g.is_face_down(x));
            assert_eq!(
                (g.current_power(x), g.current_toughness(x)),
                (Some(2), Some(2))
            );
            assert!(
                g.current_colors(x).unwrap().is_empty()
                    && g.current_abilities(x).unwrap().is_empty()
            );
            assert!(g.current_name(x).unwrap_or_default().is_empty());
        }
        21266 => {
            find(&g, EX, "Think Twice");
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        _ => {
            assert_eq!(g.player(A).unwrap().hand.len(), 2);
            assert_eq!(g.player(A).unwrap().mana_pool.red, 3);
        }
    }
}
fn jeleva(c: &Case) {
    let mut g = game();
    for _ in 0..4 {
        put(&mut g, &land(), LIB);
        g.create_object_from_definition(&land(), B, LIB);
    }
    put(&mut g, &sorcery("Earlier", 1), LIB);
    mana(&mut g, "1ubr2");
    let id = cast(&mut g, A, &c.def, 0, false);
    let key = g.object(id).unwrap().stable_id;
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 2);
    resolve(&mut g, true);
    drain(&mut g);
    resolve(&mut g, true);
    let mut x = g.find_object_by_stable_id(key).unwrap();
    assert_eq!(g.objects_in_zone(EX).len(), 8);
    let old = find(&g, EX, "Earlier");
    if c.id == 35104 {
        let hand = g.move_object_by_effect(x, Zone::Hand).unwrap();
        put(&mut g, &sorcery("Later", 1), LIB);
        mana(&mut g, "ubr");
        attempt(&mut g, hand, 0);
        resolve(&mut g, true);
        drain(&mut g);
        resolve(&mut g, true);
        x = g.find_object_by_stable_id(key).unwrap();
    }
    g.remove_summoning_sickness(x);
    attack(&mut g, x);
    let mut h = g.clone();
    resolve(&mut h, false);
    assert!(h.stack.is_empty());
    assert!(!can(&mut h, old, A));
    let mut dm = Plan::new(true);
    dm.name = "Earlier".into();
    execute(&mut g, &mut dm);
    origin(&g, EX);
    assert_eq!(g.turn.step, Some(Step::DeclareAttackers));
    assert_eq!(
        g.current_name(g.stack[0].object_id).as_deref(),
        Some(if c.id == 35104 { "Later" } else { "Earlier" })
    );
    resolve(&mut g, true);
    assert_eq!(g.player(A).unwrap().life, 22);
}
fn foundry(c: &Case) {
    for x in if c.id == 24789 { vec![2, 3] } else { vec![0] } {
        let mut g = game();
        let src = place(&mut g, &c.def);
        let n = if c.id >= 24790 { 2 } else { 1 };
        for i in 0..n {
            g.untap(src);
            action(&mut g, src, 0, true);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
            let d = match c.id {
                24788 => body("Relic"),
                24789 => CardDefinitionBuilder::new(CardId::new(), "Variable")
                    .card_types(vec![CardType::Instant])
                    .mana_cost(ManaCost::from_symbols(vec![
                        ManaSymbol::X,
                        ManaSymbol::Blue,
                    ]))
                    .with_spell_effect(vec![Effect::gain_life(1)])
                    .build(),
                _ if i == 0 => sorcery("Alpha", 1),
                _ => boon("Beta", 1),
            };
            if x > 0 {
                g.player_mut(A).unwrap().mana_pool.colorless = x;
            }
            let id = cast(&mut g, A, &d, x as u32, false);
            empty(&g);
            if c.id == 24787 {
                g.move_object_by_effect(src, GY).unwrap();
            }
            if c.id == 24788 || x == 3 {
                assert_eq!(g.stack.len(), 1);
                resolve(&mut g, true);
                find(&g, if c.id == 24788 { BF } else { GY }, &d.card.name);
                continue;
            }
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g, true);
            assert_eq!(g.stack[0].object_id, id);
            resolve(&mut g, true);
            find(&g, EX, &d.card.name);
        }
        if c.id >= 24790 {
            mana(&mut g, "3uu");
            g.untap(src);
            action(&mut g, src, 0, false);
            let mut h = g.clone();
            resolve(&mut h, false);
            assert!(h.stack.is_empty());
            mana(&mut h, "2");
            let a = find(&h, EX, "Alpha");
            assert!(!can(&mut h, a, A));
            pair(&mut g);
        }
    }
}
fn pair(g: &mut GameState) {
    for first in ["Alpha", "Beta"] {
        let mut h = g.clone();
        let mut dm = Plan::new(true);
        dm.name = first.into();
        dm.reverse = first == "Beta";
        execute(&mut h, &mut dm);
        assert_eq!(h.stack.len(), 2);
        origin(&h, EX);
        assert_eq!(h.current_name(h.stack[0].object_id).as_deref(), Some(first));
        let life = h.player(A).unwrap().life;
        resolve(&mut h, true);
        assert_eq!(
            h.player(A).unwrap().life,
            life + if first == "Alpha" { 1 } else { 2 }
        );
        resolve(&mut h, true);
        assert_eq!(h.player(A).unwrap().life, life + 3);
    }
}
fn linked(c: &Case) {
    let mut g = game();
    let mut src = place(&mut g, &c.def);
    let rod = c.id > 54000;
    let reset = matches!(c.id, 34686 | 54595);
    for (i, d) in [sorcery("Alpha", 1), boon("Beta", 1)]
        .into_iter()
        .enumerate()
    {
        if rod {
            mana(&mut g, "1");
            let orig = cast(&mut g, A, &d, 0, false);
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g, true);
            if c.id == 54596 && i == 1 {
                cancel(&mut g, orig);
                find(&g, GY, "Beta");
                return;
            }
            resolve(&mut g, true);
        } else {
            put(&mut g, &d, GY);
            mana(&mut g, "r");
            g.untap(src);
            activate(&mut g, src);
            resolve(&mut g, true);
        }
        find(&g, EX, &d.card.name);
        if i == 0 && reset {
            let hand = g.move_object_by_effect(src, Zone::Hand).unwrap();
            src = g.move_object_by_effect(hand, BF).unwrap();
        }
    }
    g.untap(src);
    mana(&mut g, if rod { "1" } else { "1r" });
    action(&mut g, src, u32::from(rod), false);
    assert!(!g.battlefield.contains(&src));
    let mut h = g.clone();
    resolve(&mut h, false);
    assert!(h.stack.is_empty());
    assert_eq!(h.objects_in_zone(EX).len(), 2);
    if rod || reset {
        let mut dm = Plan::new(true);
        dm.name = "Alpha".into();
        execute(&mut g, &mut dm);
        assert_eq!(g.stack.len(), 1);
        origin(&g, EX);
        if reset {
            find(&g, EX, "Alpha");
            assert_eq!(
                g.current_name(g.stack[0].object_id).as_deref(),
                Some("Beta")
            );
        }
        assert_eq!(g.objects_in_zone(EX).len(), 1);
    } else if c.id == 34687 {
        // Repeat with a counterspell as the second card, so order is observable.
        pair(&mut g);
        let mut h = game();
        let s = place(&mut h, &c.def);
        for d in [boon("Alpha", 1), named("counterspell", "Counterspell")] {
            put(&mut h, &d, GY);
            mana(&mut h, "r");
            h.untap(s);
            activate(&mut h, s);
            resolve(&mut h, true);
        }
        mana(&mut h, "1r");
        h.untap(s);
        action(&mut h, s, 0, false);
        chain(&mut h);
    } else {
        pair(&mut g);
    }
}
fn chain(g: &mut GameState) {
    let mut dm = Plan::new(true);
    dm.name = "Alpha".into();
    execute(g, &mut dm);
    assert_eq!(g.stack.len(), 2);
    assert_eq!(g.stack[1].targets, vec![O(g.stack[0].object_id)]);
    resolve(g, true);
    assert!(g.stack.is_empty());
    assert_eq!(g.player(A).unwrap().life, 20);
}
fn plargg(c: &Case) {
    let mut g = if matches!(c.id, 49391 | 49395 | 49399) {
        game()
    } else {
        three()
    };
    if c.id == 49399 {
        put(&mut g, &sorcery("Alpha", 1), LIB);
        let src = place(&mut g, &c.def);
        g.remove_summoning_sickness(src);
        g.turn.active_player = B;
        mana(&mut g, "4r");
        action(&mut g, src, 0, false);
        resolve(&mut g, true);
        assert_eq!(g.stack.len(), 1);
        resolve(&mut g, true);
        assert_eq!(g.player(A).unwrap().life, 22);
        return;
    }
    let src = place(&mut g, &c.def);
    for p in [A, B] {
        let d = if p == A {
            sorcery("Alpha", 1)
        } else if c.id == 49389 {
            named("counterspell", "Counterspell")
        } else {
            boon("Beta", 1)
        };
        g.create_object_from_definition(&d, p, LIB);
        g.create_object_from_definition(&land(), p, LIB);
    }
    if g.players_in_game() == 3 {
        g.create_object_from_definition(&boon("Reserved", 1), C, LIB);
    }
    upkeep(&mut g, src);
    let mut h = g.clone();
    resolve(&mut h, false);
    assert!(h.stack.is_empty());
    assert_eq!(h.objects_in_zone(EX).len(), 2 + h.players_in_game());
    let mut dm = Plan::new(true);
    dm.name = "Reserved".into();
    execute(&mut g, &mut dm);
    assert!(dm.choosers.iter().any(|&p| p != A));
    assert_eq!(g.stack.len(), g.players_in_game() - 1);
    assert_eq!(g.objects_in_zone(EX).len(), 3);
    for e in &g.stack {
        assert_eq!(e.controller, A);
        assert!(!e.is_ability);
    }
    if c.id == 49389 {
        assert_eq!(g.stack[1].targets, vec![O(g.stack[0].object_id)]);
    }
}
fn order(c: &Case) {
    let mut g = if matches!(c.id, 23462 | 23466) {
        three()
    } else {
        game()
    };
    let wealth = c.id >= 73057;
    let suspicion = matches!(c.id, 23462 | 23466);
    let chain_mode = matches!(c.id, 21484 | 21492);
    let b = if chain_mode {
        named("counterspell", "Counterspell")
    } else {
        boon("Beta", 1)
    };
    g.create_object_from_definition(
        &sorcery("Alpha", 1),
        if wealth || suspicion { B } else { A },
        LIB,
    );
    g.create_object_from_definition(&b, if suspicion { C } else { B }, LIB);
    if wealth || suspicion {
        g.create_object_from_definition(&land(), B, LIB);
    }
    match c.id {
        21484 => {
            enter(&mut g, &c.def);
        }
        21492 => {
            let x = place(&mut g, &c.def);
            attack(&mut g, x);
        }
        _ if wealth => {
            let id = put(&mut g, &c.def, Zone::Stack);
            g.push_to_stack(StackEntry::new(id, A).with_x(3).with_targets(vec![P(B)]));
        }
        _ => {
            spell(&mut g, &c.def, A, vec![]);
        }
    }
    if chain_mode {
        chain(&mut g);
    } else {
        let mut h = g.clone();
        resolve(&mut h, false);
        assert!(h.stack.is_empty());
        // Count only the opponents' revealed cards, independently of rebound.
        assert_eq!(
            h.exile
                .iter()
                .filter(|&&x| h.object(x).unwrap().owner != A)
                .count(),
            3
        );
        find(&h, EX, "Beta");
        let a = find(&h, EX, "Alpha");
        mana(&mut h, "1");
        assert!(!can(&mut h, a, A));
        pair(&mut g);
    }
}
fn decline(c: &Case) {
    let mut g = game();
    let d = if c.id == 6458 {
        xspell()
    } else {
        sorcery("Answer", 1)
    };
    let mut p = B;
    match c.id {
        2010 | 8667..=8669 => {
            p = A;
            put(&mut g, &d, LIB);
            if c.id == 2010 {
                put(&mut g, &land(), LIB);
            }
            fund(&mut g, A, &c.def);
            cast(&mut g, A, &c.def, 0, false);
            if c.id == 2010 {
                resolve(&mut g, true);
                drain(&mut g);
            }
        }
        6458 | 6460 | 30491 => {
            let src = place(&mut g, &c.def);
            if c.id == 30491 {
                p = A;
                for _ in 0..5 {
                    put(&mut g, &land(), LIB);
                }
            } else {
                g.create_object_from_definition(&land(), p, LIB);
            }
            g.create_object_from_definition(&d, p, LIB);
            hit(&mut g, src, src, DamageTarget::Player(B));
        }
        10967 | 10969 => {
            let src = place(&mut g, &c.def);
            for card in [boon("Deeper", 1), d.clone(), land()] {
                g.create_object_from_definition(&card, B, LIB);
            }
            mana(&mut g, "4");
            activate(&mut g, src);
        }
        13776 => {
            g.create_object_from_definition(&d, B, LIB);
            for z in [Zone::Hand, GY] {
                g.create_object_from_definition(&land(), B, z);
            }
            enter(&mut g, &c.def);
        }
        _ => {
            place(&mut g, &c.def);
            g.create_object_from_definition(&d, B, LIB);
            cast(&mut g, B, &boon("Cause", 0), 0, false);
            assert_eq!(g.stack.len(), 2);
        }
    }
    let mut h = g.clone();
    let mut decline = Plan::new(false);
    // Search is optional for a library with a quality restriction. Select a
    // matching card first, then decline the embedded casting decision.
    if matches!(c.id, 8667..=8669) {
        decline.name = "Answer".into();
    }
    execute(&mut h, &mut decline);
    assert_eq!(h.stack.len(), usize::from(c.id >= 42000));
    if matches!(c.id, 10967 | 10969) {
        assert_eq!(h.player(B).unwrap().library.len(), 3);
        assert_eq!(
            h.current_name(*h.player(B).unwrap().library.last().unwrap())
                .as_deref(),
            Some("Deeper")
        );
    } else {
        let id = find(&h, EX, &d.card.name);
        mana(&mut h, "2uu");
        assert!(!can(&mut h, id, A));
        match c.id {
            2010 => assert_eq!(h.objects_in_zone(EX).len(), 2),
            13776 => assert_eq!(h.objects_in_zone(EX).len(), 3),
            30491 => assert_eq!(h.objects_in_zone(EX).len(), 6),
            _ => {}
        }
    }
    resolve(&mut g, true);
    let e = g.stack.last().expect("embedded cast");
    assert_eq!(e.controller, A);
    assert_eq!(
        g.current_name(e.object_id).as_deref(),
        Some(d.card.name.as_str())
    );
    if c.id == 6458 {
        assert_eq!(e.x_value.unwrap_or_default(), 0);
        assert_eq!(g.player(A).unwrap().life, 18);
    }
    if c.id >= 42000 {
        assert_eq!(
            g.current_name(g.stack[0].object_id).as_deref(),
            Some("Cause")
        );
    }
    resolve(&mut g, false);
    let id = find(&g, GY, &d.card.name);
    assert_eq!(g.object(id).unwrap().owner, p);
    if c.id >= 42000 {
        assert_eq!(g.player(A).unwrap().life, 22);
        assert_eq!(g.stack.len(), 1);
    }
}
fn permission(c: &Case) {
    let mut g = game();
    let d = boon("Prize", 1);
    match c.id {
        3549 | 3550 => {
            let e = named("bonesplitter", "Bonesplitter");
            let src = place(&mut g, &c.def);
            put(&mut g, &d, LIB);
            put(&mut g, &e, LIB);
            mana(&mut g, "2");
            cast(&mut g, A, &e, 0, false);
            resolve(&mut g, true);
            resolve(&mut g, true);
            let id = find(&g, EX, "Bonesplitter");
            assert!(can(&mut g, id, A));
            if c.id == 3549 {
                attempt(&mut g, id, 0);
                assert_eq!(g.stack.len(), 2);
                assert_eq!(g.stack[1].object_id, src);
                resolve(&mut g, true);
                find(&g, EX, "Prize");
            } else {
                g.move_object_by_effect(src, GY).unwrap();
                assert!(can(&mut g, id, A));
                later(&mut g);
                mana(&mut g, "1");
                assert!(can(&mut g, id, A));
                later(&mut g);
                mana(&mut g, "1");
                assert!(!can(&mut g, id, A));
            }
        }
        18365 => {
            let src = place(&mut g, &c.def);
            let id = g.create_object_from_definition(&body("Former"), B, BF);
            let k = g.object(id).unwrap().stable_id;
            g.refresh_continuous_state().unwrap();
            g.push_to_stack(StackEntry::ability(
                src,
                A,
                vec![Effect::destroy(ChooseSpec::SpecificObject(id))],
            ));
            resolve(&mut g, true);
            let id = g.find_object_by_stable_id(k).unwrap();
            assert!(g.exile.contains(&id));
            assert_eq!(g.counter_count(id, CounterType::Ice), 1);
            g.move_object_by_effect(src, GY).unwrap();
            mana(&mut g, "1");
            assert!(!can(&mut g, id, A));
            place(&mut g, &c.def);
            assert!(can(&mut g, id, A));
            let bad = g.create_object_from_definition(&body("No ice"), B, EX);
            assert!(!can(&mut g, bad, A));
        }
        18483 | 18486 | 18487 | 22639 => {
            let src = place(&mut g, &c.def);
            let p = if c.id == 22639 { B } else { A };
            g.create_object_from_definition(&d, p, LIB);
            g.create_object_from_definition(&boon("Other", 1), p, LIB);
            hit(&mut g, src, src, DamageTarget::Player(B));
            resolve(&mut g, true);
            let id = find(&g, EX, "Prize");
            assert!(!g.is_face_down(id));
            mana(&mut g, "1");
            assert!(can(&mut g, id, A));
            if c.id == 18486 {
                for counter in [false, true] {
                    let mut h = g.clone();
                    attempt(&mut h, id, 0);
                    let x = h.stack[0].object_id;
                    if counter {
                        cancel(&mut h, x);
                    } else {
                        resolve(&mut h, false);
                    }
                    find(&h, GY, "Prize");
                }
            }
            later(&mut g);
            mana(&mut g, "1");
            assert!(!can(&mut g, id, A));
            assert_eq!(g.objects_in_zone(EX).len(), 2);
        }
        20604 => {
            let land = place(&mut g, &land());
            let x = put(&mut g, &c.def, Zone::Hand);
            mana(&mut g, "3");
            activate(&mut g, x);
            resolve(&mut g, true);
            empty(&g);
            let ex = find(&g, EX, &c.name);
            for cast_it in [false, true] {
                let mut h = g.clone();
                if cast_it {
                    mana(&mut h, "91");
                    attempt(&mut h, ex, 0);
                } else {
                    h.move_object_by_effect(ex, GY).unwrap();
                }
                h.turn.priority_player = Some(A);
                let legal = ironsmith::compute_legal_actions(&h, A).unwrap().iter().any(
                    |a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==land),
                );
                assert_eq!(legal, !cast_it);
                if !cast_it {
                    action(&mut h, land, 0, true);
                    assert_eq!(h.player(A).unwrap().mana_pool.total(), 2);
                }
            }
        }
        25763 => {
            put(&mut g, &d, LIB);
            spell(&mut g, &c.def, A, vec![]);
            resolve(&mut g, true);
            let id = find(&g, EX, "Prize");
            for n in 0..3 {
                if n > 0 {
                    later(&mut g);
                }
                mana(&mut g, "1");
                assert_eq!(can(&mut g, id, A), n == 1);
            }
        }
        30359 | 30362 => {
            for card in [d.clone(), boon("Other", 1), land()] {
                g.create_object_from_definition(&card, B, GY);
            }
            let src = enter(&mut g, &c.def);
            resolve(&mut g, true);
            mana(&mut g, "2");
            let id = find(&g, EX, "Prize");
            assert!(can(&mut g, id, A));
            if c.id == 30359 {
                let h = g.move_object_by_effect(src, Zone::Hand).unwrap();
                assert!(!can(&mut g, id, A));
                g.move_object_by_effect(h, BF).unwrap();
                drain(&mut g);
                resolve(&mut g, true);
                assert!(!can(&mut g, id, A));
                find(&g, EX, "Prize");
            } else {
                attempt(&mut g, id, 0);
                resolve(&mut g, true);
                let other = find(&g, EX, "Other");
                assert!(!can(&mut g, other, A));
                let land_id = find(&g, EX, "Island probe");
                g.turn.priority_player = Some(A);
                assert!(
                    ironsmith::compute_legal_actions(&g, A)
                        .unwrap()
                        .contains(&LegalAction::PlayLand { land_id })
                );
            }
        }
        49742 => {
            put(&mut g, &d, LIB);
            let src = enter(&mut g, &c.def);
            resolve(&mut g, true);
            let id = find(&g, EX, "Prize");
            g.move_object_by_effect(src, GY).unwrap();
            later(&mut g);
            mana(&mut g, "1");
            assert!(!can(&mut g, id, A));
            let k = CardDefinitionBuilder::new(CardId::new(), "Other Kavu")
                .card_types(vec![CardType::Creature])
                .subtypes(vec![Subtype::Kavu])
                .power_toughness(PowerToughness::fixed(2, 2))
                .build();
            place(&mut g, &k);
            assert!(can(&mut g, id, A));
        }
        58672 => {
            let src = enter(&mut g, &c.def);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].targets, vec![O(src)]);
            resolve(&mut g, false);
            assert_eq!(g.counter_count(src, CounterType::Time), 0);
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "meddling" => meddling(c),
        "foundry" => foundry(c),
        "jeleva" => jeleva(c),
        "plargg" => plargg(c),
        "order" => order(c),
        "linked" => linked(c),
        "decline" => decline(c),
        "permission" => permission(c),
        _ => unreachable!(),
    }
}
