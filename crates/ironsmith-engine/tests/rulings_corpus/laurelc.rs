//! Moonveil Regent to Mutational Advantage.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    CombatState, DecisionMaker, Effect, LegalAction, ManaCost, StackEntry, StaticAbility, Step,
    Subtype, Supertype, Target, TriggerQueue, Until, apply_attacker_declarations,
    compute_legal_actions,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
        validate_stack_entry_targets,
    },
    ids::StableId,
    object::AttachmentTarget::Object,
    resolution::ResolutionProgram as Program,
};
fn fixture(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace(',',"").replace('\'',"-").replace(' ',"-"),"faces":[n]}))
        .remove(0)
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn trigger(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn ability(d: &CardDefinition, index: usize) -> Program {
    d.abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Triggered(t) => Some(t.effects.clone()),
            AbilityKind::Activated(t) => Some(t.effects.clone()),
            _ => None,
        })
        .nth(index)
        .unwrap()
}
fn aim(g: &mut GameState, mut entry: StackEntry, p: &Program, targets: Vec<Target>) {
    let req = requirements(
        g,
        p,
        entry.controller,
        Some(entry.object_id),
        entry.chosen_modes.as_deref(),
    );
    entry.target_assignments = build_target_assignments(&req, &targets, 0).unwrap();
    entry.targets = targets;
    g.push_to_stack(entry);
    assert!(
        !validate_stack_entry_targets(g, g.stack.last().unwrap())
            .unwrap()
            .2
    );
}
fn attack(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    let list: Vec<_> = ids
        .iter()
        .map(|&creature| {
            g.remove_summoning_sickness(creature);
            AttackerDeclaration {
                creature,
                target: AttackTarget::Player(B),
            }
        })
        .collect();
    apply_attacker_declarations(g, &mut combat, &mut q, &list).unwrap();
    g.combat = Some(combat);
    q
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn key(g: &GameState, id: ObjectId) -> StableId {
    g.object(id).unwrap().stable_id
}
fn now(g: &GameState, s: StableId) -> ObjectId {
    g.find_object_by_stable_id(s).unwrap()
}
fn put(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, A, Zone::Battlefield)
}
fn spell(g: &mut GameState, d: &CardDefinition, ts: Vec<Target>) {
    let x = g.create_object_from_definition(d, A, Zone::Stack);
    let e = StackEntry::new(x, A);
    if ts.is_empty() {
        g.push_to_stack(e)
    } else {
        aim(g, e, d.spell_effect.as_ref().unwrap(), ts)
    }
    resolve(g)
}
fn use_ability(g: &mut GameState, c: &Case, x: ObjectId, i: usize, ts: Vec<Target>) {
    let p = ability(&c.def, i);
    let e = StackEntry::ability(x, A, p.clone());
    if ts.is_empty() {
        g.push_to_stack(e)
    } else {
        aim(g, e, &p, ts)
    }
}
fn card(types: &[Subtype]) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Artifact, Creature])
        .subtypes(types.to_vec())
        .power_toughness(PowerToughness::fixed(2, 6))
        .build()
}
fn unit(g: &mut GameState, types: &[Subtype]) -> ObjectId {
    put(g, &card(types))
}
fn has(g: &GameState, x: ObjectId, t: Subtype) -> bool {
    g.current_has_subtype(x, t)
}
fn enter(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let x = g.create_object_from_definition(d, A, Zone::Stack);
    let k = key(g, x);
    g.push_to_stack(StackEntry::new(x, A));
    resolve(g);
    g.refresh_continuous_state().unwrap();
    let x = now(g, k);
    assert!(g.battlefield.contains(&x));
    x
}
fn sba(g: &mut GameState) {
    ironsmith::game_loop::check_and_apply_sbas_with(g, &mut TriggerQueue::new(), &mut First)
        .unwrap();
    g.refresh_continuous_state().unwrap();
}
fn make(n: &str, types: &[CardType], ts: &[Subtype], legend: bool) -> CardDefinition {
    let mut b = CardDefinitionBuilder::new(CardId::new(), n)
        .card_types(types.to_vec())
        .subtypes(ts.to_vec());
    if legend {
        b = b.supertypes(vec![Supertype::Legendary]);
    }
    if types.contains(&Creature) {
        b = b.power_toughness(PowerToughness::fixed(2, 3));
    }
    if types.contains(&Planeswalker) {
        b = b.loyalty(4);
    }
    b.build()
}
fn upkeep(g: &mut GameState, p: PlayerId) -> TriggerQueue {
    g.turn.active_player = p;
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn from(g: &mut GameState, mut q: TriggerQueue, x: ObjectId, n: usize) {
    q.entries.retain(|e| e.source == x);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn cast_action(g: &GameState, s: ObjectId) -> Option<LegalAction> {
    let menu = if g.object(s).unwrap().zone == Zone::Command {
        ironsmith::decision::compute_commander_actions(g, A)
    } else {
        compute_legal_actions(g, A)
    };
    menu.unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==s))
}
const BF: Zone = Zone::Battlefield;
const GY: Zone = Zone::Graveyard;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn use_on(g: &mut GameState, c: &Case, x: ObjectId, i: usize, y: ObjectId) {
    use_ability(g, c, x, i, vec![Target::Object(y)]);
    resolve(g);
    g.refresh_continuous_state().unwrap();
}
fn inert(ts: &[CardType]) -> CardDefinition {
    make("Typed", ts, &[], false)
}
fn stock(g: &mut GameState, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&inert(&[Land]), A, Zone::Library);
    }
}
fn activate(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
}
fn zone(g: &GameState, k: StableId) -> Zone {
    g.object(now(g, k)).unwrap().zone
}
fn step(g: &mut GameState, x: ObjectId) {
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    from(g, q, x, 1);
}
struct Decline;
impl DecisionMaker for Decline {
    fn decide_boolean(
        &mut self,
        _: &GameState,
        _: &ironsmith::decisions::context::BooleanContext,
    ) -> bool {
        false
    }
}
fn decline(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Decline)
        .unwrap()
        .expect_complete();
}
const EX: Zone = Zone::Exile;
const L: Zone = Zone::Library;
const H: Zone = Zone::Hand;
const C: PlayerId = PlayerId(2);
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.turn_number = 2;
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g
}
fn play(g: &mut GameState, id: ObjectId) {
    let a = cast_action(&*g, id).unwrap();
    act(g, A, a, &mut First).unwrap();
}
fn use_now(g: &mut GameState, x: ObjectId) {
    let a = activate(g, x).unwrap();
    act(g, A, a, &mut First).unwrap();
}
fn end(g: &mut GameState) -> TriggerQueue {
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::End);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ironsmith::ObjectKind::Token)
        .collect()
}
fn effect(g: &mut GameState, e: Effect) {
    let s = g.new_object_id();
    g.push_to_stack(StackEntry::ability(s, A, vec![e]));
    resolve(g);
}
fn simple_spell() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Metal")
        .card_types(vec![Artifact])
        .mana_cost(ManaCost::from_generic(1))
        .build()
}
fn combat_damage(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    let mut co = CombatState::default();
    for &x in ids {
        co.attackers.push(AttackerInfo {
            creature: x,
            target: AttackTarget::Player(B),
        });
    }
    g.combat = Some(co.clone());
    let ev = execute_combat_damage_step(g, &co, false);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(g, &ev, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
use ironsmith::{
    AttackerInfo,
    decisions::context::{BooleanContext, OrderContext, SelectOptionsContext, TargetsContext},
    game_loop::{execute_combat_damage_step, queue_combat_damage_triggers},
};
struct Choose {
    targets: Vec<Target>,
    yes: bool,
}
impl DecisionMaker for Choose {
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        for t in &self.targets {
            assert!(c.requirements.iter().any(|r| r.legal_targets.contains(t)));
        }
        self.targets.clone()
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.yes && c.can_accept
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        First.decide_options(g, c)
    }
    fn decide_objects(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        if !self.yes && c.min == 0 {
            vec![]
        } else {
            First.decide_objects(g, c)
        }
    }
}
fn target(g: &mut GameState, mut q: TriggerQueue, x: ObjectId, y: ObjectId) {
    q.entries.retain(|e| e.source == x);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut Choose {
            targets: vec![Target::Object(y)],
            yes: true,
        },
    )
    .unwrap();
    assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(y)]);
}
fn attach(g: &mut GameState, c: &Case, y: ObjectId) -> ObjectId {
    let x = put(g, &c.def);
    assert!(g.attach_object_to_target(x, Object(y)));
    g.refresh_continuous_state().unwrap();
    x
}
fn regent(c: &Case) {
    let mut g = game();
    put(&mut g, &c.def);
    stock(&mut g, 5);
    g.create_object_from_definition(&simple_spell(), A, H);
    let mut faces = subject(
        &json!({"route":"chaplain-of-alms-chapel-shieldgeist","faces":["Chaplain of Alms","Chapel Shieldgeist"]}),
    );
    // Give the front a second color to make reading the wrong face observable.
    faces[0].card.mana_cost = Some(ManaCost::from_symbols(vec![
        ironsmith::ManaSymbol::White,
        ironsmith::ManaSymbol::Red,
    ]));
    for d in &faces {
        g.register_linked_face_definition(d);
    }
    let x = g.create_object_from_definition(&faces[0], A, GY);
    fund(&mut g, "3w");
    play(&mut g, x);
    assert_eq!(g.stack.len(), 2);
    assert_eq!(
        g.current_name(g.stack[0].object_id).as_deref(),
        Some("Chapel Shieldgeist")
    );
    resolve(&mut g);
    assert_eq!(g.player(A).unwrap().hand.len(), 1);
    assert_eq!(g.player(A).unwrap().library.len(), 4);
}
fn shift(c: &Case) {
    struct Order(bool, bool);
    impl DecisionMaker for Order {
        fn decide_order(&mut self, _: &GameState, c: &OrderContext) -> Vec<ObjectId> {
            assert_eq!(c.player, A);
            let mut r: Vec<_> = c.items.iter().map(|x| x.0).collect();
            if r.len() == 3 {
                self.1 = true;
                if self.0 {
                    r.reverse();
                }
            }
            r
        }
    }
    let mut lists = vec![];
    for rev in [false, true] {
        let mut g = game();
        for n in ["One", "Two", "Three"] {
            g.create_object_from_definition(&make(n, &[Land], &[], false), A, L);
        }
        g.create_object_from_definition(&simple_spell(), A, GY);
        let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(x, A));
        let mut dm = Order(rev, false);
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        assert!(dm.1);
        assert_eq!(g.player(A).unwrap().library.len(), 1);
        lists.push(
            g.player(A)
                .unwrap()
                .graveyard
                .iter()
                .take(3)
                .map(|&x| g.current_name(x).unwrap())
                .collect::<Vec<_>>(),
        );
    }
    lists[0].reverse();
    assert_eq!(lists[0], lists[1]);
}
fn polymorph(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &fixture("Vampire Nighthawk"));
    spell(&mut g, &c.def, vec![Target::Object(x)]);
    assert!(has(&g, x, Subtype::Dragon));
    assert_eq!(g.current_power(x), Some(4));
    assert!(g.object_has_ability(x, &StaticAbility::lifelink()));
    assert!(g.object_has_ability(x, &StaticAbility::deathtouch()));
}
fn trebuchet(c: &Case) {
    struct Last;
    impl DecisionMaker for Last {
        fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
            assert_eq!(c.player, A);
            vec![c.options.iter().filter(|o| o.legal).last().unwrap().index]
        }
    }
    let mut g = three();
    let x = put(&mut g, &c.def);
    let y = unit(&mut g, &[Subtype::Goblin]);
    let q = attack(&mut g, &[y]);
    from(&mut g, q, x, 1);
    resolve_stack_entry_with(&mut g, &mut Last)
        .unwrap()
        .expect_complete();
    let z = tokens(&g)[0];
    assert!(
        g.combat
            .as_ref()
            .unwrap()
            .attackers
            .iter()
            .any(|a| a.creature == z && a.target == AttackTarget::Player(C))
    );
}
fn wound(c: &Case) {
    struct Pay(bool, bool);
    impl DecisionMaker for Pay {
        fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
            assert_eq!(c.player, B);
            self.1 = true;
            self.0 && c.can_accept
        }
    }
    for yes in [true, false] {
        let mut g = game();
        let y = g.create_object_from_definition(&card(&[]), B, BF);
        let k = key(&g, y);
        attach(&mut g, c, y);
        let q = upkeep(&mut g, B);
        from(&mut g, q, y, 1);
        assert_eq!(g.player(B).unwrap().life, 20);
        let mut dm = Pay(yes, false);
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        assert!(dm.1);
        assert_eq!(zone(&g, k), if yes { BF } else { EX });
        assert_eq!(g.player(B).unwrap().life, if yes { 18 } else { 20 });
    }
}
fn necropod(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let mut v = vec![x];
    if c.id == 43660 {
        v.push(unit(&mut g, &[]));
    }
    let q = attack(&mut g, &v);
    from(&mut g, q, x, 1);
    assert_eq!(g.combat.as_ref().unwrap().attackers.len(), v.len());
    assert!(v.iter().all(|i| g.battlefield.contains(i)));
    resolve(&mut g);
    assert_eq!(g.battlefield.len(), 1);
    assert!(g.battlefield.contains(&x));
}
fn mortal(c: &Case) {
    for remove in [true, false] {
        let mut g = game();
        let x = put(&mut g, &c.def);
        let d = inert(&[Creature]);
        for _ in 0..20 {
            g.create_object_from_definition(&d, A, GY);
        }
        let q = upkeep(&mut g, A);
        from(&mut g, q, x, 1);
        if remove {
            let y = g.player(A).unwrap().graveyard[0];
            g.move_object_by_effect(y, EX).unwrap();
        }
        resolve(&mut g);
        // WinTheGameEffect eliminates opponents rather than setting has_won.
        assert!(g.player(A).unwrap().is_in_game());
        assert_eq!(g.player(B).unwrap().has_lost, !remove);
    }
}
fn obstinate(c: &Case) {
    for gone in [true, false] {
        let mut g = game();
        let y = unit(&mut g, &[]);
        let x = attach(&mut g, c, y);
        let z = put(&mut g, &inert(&[Enchantment]));
        let q = combat_damage(&mut g, &[y]);
        target(&mut g, q, x, z);
        if gone {
            g.move_object_by_effect(x, GY).unwrap();
        }
        resolve(&mut g);
        assert_eq!(g.battlefield.contains(&z), gone);
    }
}
fn mortarion(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let n = if c.id == 43684 {
        effect(&mut g, Effect::set_life_total(15));
        5
    } else {
        effect(&mut g, Effect::lose_life(3));
        effect(&mut g, Effect::gain_life(2));
        3
    };
    let q = end(&mut g);
    from(&mut g, q, x, 1);
    fund(&mut g, "6");
    resolve(&mut g);
    assert_eq!(tokens(&g).len(), n);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 6 - n as u32);
}
fn mortify(c: &Case) {
    for (a, b) in [(Creature, Enchantment), (Enchantment, Creature)] {
        let mut g = game();
        let x = put(&mut g, &inert(&[a]));
        let k = key(&g, x);
        let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
        aim(
            &mut g,
            StackEntry::new(s, A),
            c.def.spell_effect.as_ref().unwrap(),
            vec![Target::Object(x)],
        );
        change(&mut g, x, Modification::SetCardTypes(vec![b]));
        assert!(g.object_has_card_type(x, b));
        resolve(&mut g);
        assert_eq!(zone(&g, k), GY);
    }
}
fn mortuary(c: &Case) {
    let mut g = game();
    stock(&mut g, 2);
    let x = put(&mut g, &c.def);
    let y = unit(&mut g, &[]);
    let k = key(&g, y);
    g.move_object_by_effect(y, GY).unwrap();
    let q = pending(&mut g);
    from(&mut g, q, x, 1);
    decline(&mut g);
    assert_eq!(g.player(A).unwrap().library.last(), Some(&now(&g, k)));
}
fn troll(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let y = put(&mut g, &c.def);
    let z = creature(&mut g, "Five", 5, 5);
    use_now(&mut g, x);
    assert!(g.is_tapped(y) && g.is_tapped(z));
    g.move_object_by_effect(y, EX).unwrap();
    g.move_object_by_effect(z, EX).unwrap();
    resolve(&mut g);
    assert_eq!(g.current_power(x), Some(25));
}
fn whispers(c: &Case) {
    let mut g = game();
    for d in &c.faces {
        g.register_linked_face_definition(d);
    }
    let x = put(&mut g, &c.def);
    let z = g.move_object_by_effect(x, GY).unwrap();
    let q = pending(&mut g);
    from(&mut g, q, x, 1);
    resolve(&mut g);
    assert!(cast_action(&g, z).is_none());
    fund(&mut g, "1b");
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::BeginCombat);
    assert!(cast_action(&g, z).is_none());
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    play(&mut g, z);
    assert_eq!(
        g.current_name(g.stack[0].object_id).as_deref(),
        Some("Dread Whispers")
    );
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
}
fn motion(c: &Case) {
    let mut g = game();
    let a = unit(&mut g, &[]);
    let b = unit(&mut g, &[]);
    let x = attach(&mut g, c, a);
    g.tap(b);
    use_ability(&mut g, c, x, 1, vec![Target::Object(b)]);
    g.untap(b);
    resolve(&mut g);
    assert_eq!(g.object(x).unwrap().attached_to, Some(Object(a)));
}
fn doom(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let a = unit(&mut g, &[]);
    let b = unit(&mut g, &[]);
    let y = unit(&mut g, &[]);
    for t in [a, b] {
        change(&mut g, t, Modification::AddAbility(StaticAbility::shroud()));
    }
    use_ability(
        &mut g,
        c,
        x,
        usize::from(
            c.def
                .abilities
                .iter()
                .filter(|a| matches!(a.kind, AbilityKind::Activated(_)))
                .count(),
        ) - 1,
        vec![],
    );
    assert!(g.stack.last().unwrap().targets.is_empty());
    resolve(&mut g);
    assert!(g.battlefield.contains(&a) && g.battlefield.contains(&b));
    assert!(!g.battlefield.contains(&y));
}
fn manticore(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let y = unit(&mut g, &[]);
    let d = make("Many", &[Artifact, Creature], &[Subtype::Manticore], true);
    g.create_object_from_definition(&d, A, H);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::BeginCombat);
    step(&mut g, x);
    resolve(&mut g);
    let q = pending(&mut g);
    target(&mut g, q, x, y);
    resolve(&mut g);
    assert_eq!(g.damage_on(y), 2);
}
fn mouser(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let y = put(&mut g, &simple_spell());
    attack(&mut g, &[x]);
    g.move_object_by_effect(y, GY).unwrap();
    assert!(
        g.combat
            .as_ref()
            .unwrap()
            .attackers
            .iter()
            .any(|a| a.creature == x)
    );
    let co = g.combat.clone().unwrap();
    let p = g.current_power(x).unwrap();
    execute_combat_damage_step(&mut g, &co, false);
    assert_eq!(g.player(B).unwrap().life, 20 - p);
}
fn mana(g: &GameState, x: ObjectId) -> bool {
    compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::ActivateManaAbility{source,..} if *source==x))
}
fn opal(c: &Case) {
    let mut g = game();
    put(&mut g, &simple_spell());
    let x = put(&mut g, &c.def);
    assert!(!mana(&g, x));
    let y = enter(&mut g, &c.def);
    sba(&mut g);
    assert_eq!(g.battlefield.len(), 2);
    let kept = if g.battlefield.contains(&x) { x } else { y };
    assert!(!mana(&g, kept));
    put(&mut g, &simple_spell());
    assert!(mana(&g, kept));
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
}
fn fox(c: &Case) {
    for n in 0..=2 {
        let mut g = game();
        let x = put(&mut g, &c.def);
        stock(&mut g, 3);
        g.create_object_from_definition(&simple_spell(), A, H);
        for _ in 0..n {
            g.create_object_from_definition(&simple_spell(), B, H);
        }
        let q = attack(&mut g, &[x]);
        from(&mut g, q, x, 1);
        resolve(&mut g);
        assert_eq!(
            g.player(A).unwrap().library.len(),
            if n == 2 { 2 } else { 3 }
        );
    }
}
fn house(c: &Case) {
    for n in [3, 4, 6] {
        let mut g = game();
        let x = put(&mut g, &c.def);
        g.force_next_die_roll(n);
        if c.id == 43809 {
            g.remove_summoning_sickness(x);
            fund(&mut g, "4");
            use_now(&mut g, x);
            resolve(&mut g);
        } else {
            effect(&mut g, Effect::roll_die(20, ironsmith::PlayerFilter::You));
        }
        assert!(tokens(&g).is_empty());
        let q = pending(&mut g);
        from(&mut g, q, x, usize::from(n >= 4));
        if n >= 4 {
            resolve(&mut g);
        }
        assert_eq!(tokens(&g).len(), usize::from(n >= 4) + usize::from(n >= 6));
    }
}
fn yanling(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let a = put(&mut g, &fixture("Island"));
    let b = put(&mut g, &fixture("Yavimaya Coast"));
    stock(&mut g, 2);
    use_ability(&mut g, c, x, 2, vec![]);
    resolve(&mut g);
    g.refresh_continuous_state().unwrap();
    assert!(mana(&g, a) && mana(&g, b));
    assert!(activate(&g, b).is_none());
    use_now(&mut g, a);
    resolve(&mut g);
    assert_eq!(g.player(A).unwrap().hand.len(), 1);
}
fn muddle(c: &Case) {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
    g.turn = game().turn;
    let x = put(&mut g, &c.def);
    let y = put(&mut g, &fixture("Champion of the Parish"));
    let s = g.create_object_from_definition(&fixture("Opt"), A, H);
    stock(&mut g, 4);
    fund(&mut g, "u");
    let a = cast_action(&g, s).unwrap();
    act(
        &mut g,
        A,
        a,
        &mut Choose {
            targets: vec![Target::Object(y)],
            yes: true,
        },
    )
    .unwrap();
    assert_eq!(g.stack.len(), 2);
    resolve(&mut g);
    resolve(&mut g);
    assert_eq!(g.current_name(x), g.current_name(y));
    let q = attack(&mut g, &[x]);
    from(&mut g, q, x, 1);
    resolve(&mut g);
    let ts = tokens(&g);
    assert_eq!(ts.len(), 2);
    let q = pending(&mut g);
    for id in ts {
        assert_eq!(q.entries.iter().filter(|e| e.source == id).count(), 1);
    }
}
fn mudslide(c: &Case) {
    for can in [false, true] {
        let mut g = game();
        let x = put(&mut g, &c.def);
        let a = unit(&mut g, &[]);
        let b = unit(&mut g, &[]);
        g.tap(a);
        g.tap(b);
        let q = upkeep(&mut g, A);
        from(&mut g, q, x, 1);
        fund(&mut g, if can { "4" } else { "3" });
        struct Both(bool);
        impl DecisionMaker for Both {
            fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                c.can_accept
            }
            fn decide_objects(
                &mut self,
                _: &GameState,
                c: &ironsmith::decisions::context::SelectObjectsContext,
            ) -> Vec<ObjectId> {
                let chosen: Vec<_> = c
                    .candidates
                    .iter()
                    .filter(|o| o.legal)
                    .map(|o| o.id)
                    .collect();
                assert_eq!(chosen.len(), 2);
                self.0 = true;
                chosen
            }
            fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
                First.decide_options(g, c)
            }
        }
        let mut dm = Both(false);
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        assert!(dm.0, "must choose two tapped creatures");
        assert_eq!((g.is_tapped(a), g.is_tapped(b)), (!can, !can));
        assert_eq!(
            g.player(A).unwrap().mana_pool.total(),
            if can { 0 } else { 3 }
        );
    }
}
fn raccoon(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    if c.id == 43864 {
        struct Mix(usize);
        impl DecisionMaker for Mix {
            fn decide_colors(
                &mut self,
                _: &GameState,
                c: &ironsmith::decisions::context::ColorsContext,
            ) -> Vec<ironsmith::Color> {
                (0..c.count)
                    .map(|_| {
                        self.0 += 1;
                        if self.0 == 1 {
                            ironsmith::Color::Red
                        } else {
                            ironsmith::Color::Green
                        }
                    })
                    .collect()
            }
            fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
                if c.options.len() == 2 {
                    let i = self.0 % 2;
                    self.0 += 1;
                    vec![c.options[i].index]
                } else {
                    First.decide_options(g, c)
                }
            }
        }
        unit(&mut g, &[Subtype::Raccoon]);
        step(&mut g, x);
        resolve_stack_entry_with(&mut g, &mut Mix(0))
            .unwrap()
            .expect_complete();
        let m = &g.player(A).unwrap().mana_pool;
        assert_eq!((m.red, m.green), (1, 1));
    } else {
        for _ in 0..2 {
            g.create_object_from_definition(&simple_spell(), A, L);
        }
        use_ability(&mut g, c, x, 2, vec![]);
        resolve(&mut g);
        assert_eq!(g.exile.len(), 2);
        g.move_object_by_effect(x, GY).unwrap();
        fund(&mut g, "2");
        for i in g.exile.clone() {
            play(&mut g, i);
            resolve(&mut g);
        }
        assert_eq!(g.battlefield.len(), 2);
    }
}
fn channelers(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    g.remove_summoning_sickness(x);
    g.create_object_from_definition(&fixture("Dryad Arbor"), A, L);
    g.refresh_continuous_state().unwrap();
    assert_eq!(g.current_power(x), Some(5));
    assert!(mana(&g, x));
}
fn muldrotha(c: &Case) {
    let mut g = game();
    put(&mut g, &c.def);
    if c.id == 43878 {
        let d = fixture("Ornithopter");
        for i in 0..3 {
            let x = g.create_object_from_definition(&d, A, GY);
            if i < 2 {
                play(&mut g, x);
                resolve(&mut g);
            } else {
                assert!(cast_action(&g, x).is_none());
            }
        }
        assert_eq!(g.battlefield.len(), 3);
    } else {
        let x = g.create_object_from_definition(&fixture("Llanowar Elves"), A, GY);
        fund(&mut g, "g3w");
        play(&mut g, x);
        resolve(&mut g);
        let y = g.create_object_from_definition(&fixture("Hopeful Eidolon"), A, GY);
        let mut found = false;
        for a in compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .filter(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==y))
        {
            let mut h = g.clone();
            act(&mut h, A, a, &mut First).unwrap();
            if h.stack.last().unwrap().targets.len() == 1 {
                resolve(&mut h);
                assert!(h.battlefield.iter().any(|&x| has(&h, x, Subtype::Aura)));
                found = true;
            }
        }
        assert!(
            found,
            "bestow should be available after using the creature permission"
        );
    }
}
fn wonder(c: &Case) {
    struct Life(bool);
    impl DecisionMaker for Life {
        fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
            if c.options.len() == 3 {
                self.0 = true;
                vec![c.options[2].index]
            } else {
                First.decide_options(g, c)
            }
        }
    }
    let mut g = game();
    let x = enter(&mut g, &c.def);
    trigger(&mut g);
    resolve(&mut g);
    g.remove_summoning_sickness(x);
    for _ in 0..if c.id == 43891 { 1 } else { 2 } {
        let a = activate(&g, x).unwrap();
        let mut dm = Life(false);
        act(&mut g, A, a, &mut dm).unwrap();
        assert!(!dm.0);
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        assert!(dm.0);
        assert!(g.object_has_ability(x, &StaticAbility::lifelink()));
    }
    let p = g.current_power(x).unwrap();
    combat_damage(&mut g, &[x]);
    assert_eq!(g.player(A).unwrap().life, 20 + p);
}
use ironsmith::{
    Ability, ObjectFilter, UnifiedObjectSnapshot, Value,
    static_abilities::{CostIncrease, CostReduction},
};
fn modifier(g: &mut GameState, delta: i32) {
    let v = Value::Fixed(delta.abs());
    let a = if delta > 0 {
        StaticAbility::new(CostIncrease::new(ObjectFilter::default(), v))
    } else {
        StaticAbility::new(CostReduction::new(ObjectFilter::default(), v))
    };
    let d = CardDefinitionBuilder::new(CardId::new(), "Price adjustment")
        .card_types(vec![CardType::Enchantment])
        .with_ability(Ability::static_ability(a))
        .build();
    g.create_object_from_definition(&d, B, BF);
}
fn mv(g: &GameState, x: ObjectId) -> u32 {
    UnifiedObjectSnapshot::from_object_id(g, x)
        .unwrap()
        .mana_value()
}
fn multiple(c: &Case) {
    struct Three;
    impl DecisionMaker for Three {
        fn decide_number(
            &mut self,
            _: &GameState,
            c: &ironsmith::decisions::context::NumberContext,
        ) -> u32 {
            assert!(c.min <= 3 && c.max >= 3);
            3
        }
    }
    for delta in [-1, 1] {
        let mut g = game();
        modifier(&mut g, delta);
        let x = g.create_object_from_definition(&c.def, A, H);
        fund(&mut g, "5u");
        let a = cast_action(&g, x).unwrap();
        act(&mut g, A, a, &mut Three).unwrap();
        assert!(g.stack.last().unwrap().targets.is_empty());
        assert_eq!(g.stack.last().unwrap().x_value, Some(3));
        assert_eq!(g.player(A).unwrap().mana_pool.total(), (2 - delta) as u32);
        resolve(&mut g);
        assert_eq!(tokens(&g).len(), 1);
        assert_eq!(g.current_power(tokens(&g)[0]), Some(4));
    }
}
fn petroglyphs(c: &Case) {
    let mut g = game();
    let x = if c.id == 43911 {
        put(&mut g, &fixture("Desert Cerodon"))
    } else {
        unit(&mut g, &[])
    };
    let p = g.current_power(x).unwrap();
    put(&mut g, &c.def);
    g.refresh_continuous_state().unwrap();
    if c.id == 43911 {
        assert_eq!(g.current_power(x), Some(p));
    } else {
        assert_eq!(g.current_power(x), Some(p + 2));
        change(
            &mut g,
            x,
            Modification::AddAbility(StaticAbility::lifelink()),
        );
        assert_eq!(g.current_power(x), Some(p));
    }
}
fn pyromancer(c: &Case) {
    for yes in [true, false] {
        let mut g = game();
        let y = unit(&mut g, &[]);
        let x = enter(&mut g, &c.def);
        let q = pending(&mut g);
        target(&mut g, q, x, y);
        if yes {
            resolve(&mut g);
        } else {
            decline(&mut g);
        }
        assert_eq!(g.damage_on(y), if yes { 1 } else { 0 });
    }
}
fn strider(c: &Case) {
    let mut g = game();
    let y = unit(&mut g, &[]);
    let z = g.create_object_from_definition(&simple_spell(), B, EX);
    let k = key(&g, z);
    let x = enter(&mut g, &c.def);
    let q = pending(&mut g);
    target(&mut g, q, x, y);
    assert_eq!(zone(&g, k), EX);
    let ky = key(&g, y);
    if c.id == 43978 {
        g.move_object_by_effect(y, GY).unwrap();
    }
    resolve(&mut g);
    assert_eq!(zone(&g, k), if c.id == 43978 { EX } else { GY });
    assert_eq!(zone(&g, ky), if c.id == 43978 { GY } else { H });
    assert!(g.stack.is_empty());
}
fn vessel(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let y = g.create_object_from_definition(&simple_spell(), B, H);
    let k = key(&g, y);
    let z = g.create_object_from_definition(&simple_spell(), B, EX);
    use_ability(&mut g, c, x, 0, vec![Target::Player(B)]);
    resolve(&mut g);
    assert_eq!(zone(&g, k), EX);
    use_ability(&mut g, c, x, 1, vec![]);
    resolve(&mut g);
    fund(&mut g, "1");
    assert!(cast_action(&g, z).is_none());
    let t = now(&g, k);
    play(&mut g, t);
    resolve(&mut g);
    assert_eq!(zone(&g, k), BF);
}
fn vortex(c: &Case) {
    let mut g = game();
    for d in [fixture("Opt"), fixture("Ponder"), simple_spell()] {
        g.create_object_from_definition(&d, A, L);
    }
    let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.object_mut(s).unwrap().x_value = Some(3);
    g.push_to_stack(StackEntry::new(s, A).with_x(3));
    resolve_stack_entry_with(
        &mut g,
        &mut Choose {
            targets: vec![],
            yes: false,
        },
    )
    .unwrap()
    .expect_complete();
    assert!(g.stack.is_empty());
    assert_eq!(g.player(A).unwrap().hand.len(), 2);
    assert_eq!(g.player(A).unwrap().library.len(), 1);
    assert!(g.exile.is_empty());
}
fn musician(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let y = unit(&mut g, &[]);
    if c.id == 44019 {
        g.add_counters(y, CounterType::Music, 1).unwrap();
        let q = upkeep(&mut g, A);
        from(&mut g, q, y, 0);
        assert_eq!(g.counter_count(y, CounterType::Music), 1);
        assert!(g.battlefield.contains(&y));
    } else {
        use_on(&mut g, c, x, 1, y);
        if c.id == 44018 {
            let z = put(&mut g, &c.def);
            use_on(&mut g, c, z, 1, y);
        } else {
            g.move_object_by_effect(x, GY).unwrap();
            ironsmith::turn::execute_cleanup_step(&mut g);
        }
        assert_eq!(
            g.counter_count(y, CounterType::Music),
            if c.id == 44018 { 2 } else { 1 }
        );
        let q = upkeep(&mut g, A);
        from(&mut g, q, y, 1);
        decline(&mut g);
        assert!(!g.battlefield.contains(&y));
    }
}
fn muster(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    effect(
        &mut g,
        Effect::new(ironsmith::effects::CreateTokenEffect::you(
            fixture("Triskelion"),
            1,
        )),
    );
    let y = tokens(&g)[0];
    assert_eq!(g.counter_count(y, PLUS), 3);
    g.remove_counters(y, PLUS, 2, None, None).unwrap();
    let z = unit(&mut g, &[]);
    g.move_object_by_effect(z, GY).unwrap();
    trigger(&mut g);
    let q = end(&mut g);
    from(&mut g, q, x, 1);
    resolve(&mut g);
    assert_eq!(tokens(&g).len(), 2);
    let t = tokens(&g).into_iter().find(|&a| a != y).unwrap();
    assert_eq!(g.counter_count(t, PLUS), 3);
}
fn mutable(c: &Case) {
    let mut g = game();
    let x = enter(&mut g, &c.def);
    let q = pending(&mut g);
    from(&mut g, q, x, 1);
    resolve(&mut g);
    let y = tokens(&g)[0];
    assert_eq!(g.current_name(y).as_deref(), Some("Mutavault"));
    assert!(g.object_has_card_type(y, Land));
    assert!(g.is_tapped(y));
    g.untap(y);
    assert!(mana(&g, y));
    fund(&mut g, "1");
    use_now(&mut g, y);
    resolve(&mut g);
    assert_eq!(g.current_power(y), Some(2));
    assert!(has(&g, y, Subtype::Elf) && has(&g, y, Subtype::Goblin));
    assert!(g.object_has_card_type(y, Land));
}
fn mutalith(c: &Case) {
    let mut losses = [false; 3];
    for seed in 1..=32 {
        let mut g = three();
        g.set_random_seed(seed);
        stock(&mut g, 3);
        let x = enter(&mut g, &c.def);
        let q = pending(&mut g);
        from(&mut g, q, x, 1);
        resolve(&mut g);
        let mut n = 0;
        for p in [B, C] {
            let hp = g.player(p).unwrap().life;
            assert!(matches!(hp, 20 | 17));
            n += usize::from(hp == 17);
        }
        assert_eq!(g.player(A).unwrap().hand.len(), 2 - n);
        losses[n] = true;
    }
    assert!(losses[2]);
    assert!(losses[1]);
}
fn prey(c: &Case) {
    let mut g = game();
    let x = unit(&mut g, &[]);
    let y = g.create_object_from_definition(&card(&[]), B, BF);
    let s = g.create_object_from_definition(&c.def, A, H);
    fund(&mut g, "g");
    g.add_counters(x, CounterType::Charge, 1).unwrap();
    assert!(cast_action(&g, s).is_none());
    g.add_counters(x, PLUS, 1).unwrap();
    play(&mut g, s);
    assert_eq!(
        g.stack.last().unwrap().targets,
        vec![Target::Object(x), Target::Object(y)]
    );
    resolve(&mut g);
    assert_eq!(g.damage_on(y), 3);
    assert_eq!(g.damage_on(x), 2);
}
fn cultist(c: &Case) {
    let mut g = game();
    let x = unit(&mut g, &[]);
    g.add_counters(x, PLUS, 2).unwrap();
    let s = g.create_object_from_definition(&c.def, A, H);
    fund(&mut g, "2b");
    let a = cast_action(&g, s).unwrap();
    act(
        &mut g,
        A,
        a,
        &mut Choose {
            targets: vec![Target::Object(x)],
            yes: true,
        },
    )
    .unwrap();
    assert_eq!(g.stack.len(), 2);
    resolve(&mut g);
    assert_eq!(g.counter_count(x, PLUS), 0);
    resolve(&mut g);
    modifier(&mut g, 1);
    let d = CardDefinitionBuilder::new(CardId::new(), "Follow-up")
        .card_types(vec![Artifact])
        .mana_cost(ManaCost::from_generic(3))
        .build();
    let y = g.create_object_from_definition(&d, A, H);
    fund(&mut g, "2");
    play(&mut g, y);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    assert_eq!(mv(&g, g.stack[0].object_id), 3);
}
fn advantage(c: &Case) {
    let mut g = game();
    let x = unit(&mut g, &[]);
    let y = unit(&mut g, &[]);
    g.add_counters(x, PLUS, 1).unwrap();
    spell(&mut g, &c.def, vec![]);
    let n = g.counter_count(x, PLUS);
    g.remove_counters(x, PLUS, n, None, None).unwrap();
    g.add_counters(y, PLUS, 1).unwrap();
    g.refresh_continuous_state().unwrap();
    for a in [StaticAbility::hexproof(), StaticAbility::indestructible()] {
        assert!(g.object_has_ability(x, &a));
        assert!(!g.object_has_ability(y, &a));
    }
    for i in [x, y] {
        effect(
            &mut g,
            Effect::deal_damage(2, ironsmith::ChooseSpec::SpecificObject(i)),
        );
    }
    assert_eq!(g.damage_on(x), 0);
    assert_eq!(g.damage_on(y), 2);
}

pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "regent" => regent(c),
        "shift" => shift(c),
        "polymorph" => polymorph(c),
        "trebuchet" => trebuchet(c),
        "wound" => wound(c),
        "necropod" => necropod(c),
        "mortal" => mortal(c),
        "obstinate" => obstinate(c),
        "mortarion" => mortarion(c),
        "mortify" => mortify(c),
        "mortuary" => mortuary(c),
        "troll" => troll(c),
        "whispers" => whispers(c),
        "motion" => motion(c),
        "doom" => doom(c),
        "manticore" => manticore(c),
        "mouser" => mouser(c),
        "opal" => opal(c),
        "fox" => fox(c),
        "house" => house(c),
        "yanling" => yanling(c),
        "muddle" => muddle(c),
        "mudslide" => mudslide(c),
        "raccoon" => raccoon(c),
        "channelers" => channelers(c),
        "muldrotha" => muldrotha(c),
        "wonder" => wonder(c),
        "multiple" => multiple(c),
        "petroglyphs" => petroglyphs(c),
        "pyromancer" => pyromancer(c),
        "strider" => strider(c),
        "vessel" => vessel(c),
        "vortex" => vortex(c),
        "musician" => musician(c),
        "muster" => muster(c),
        "mutable" => mutable(c),
        "mutalith" => mutalith(c),
        "prey" => prey(c),
        "cultist" => cultist(c),
        "advantage" => advantage(c),
        _ => unreachable!(),
    }
}
