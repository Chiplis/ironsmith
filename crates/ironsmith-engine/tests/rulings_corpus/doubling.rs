//! Keep the original trigger on the stack when copying. Linked triggers use
//! the printed exile and activated abilities, including their source identity.
use super::*;
use Zone::{Battlefield as BF, Graveyard as GY, Hand};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, ChooseSpec, CombatState, DecisionMaker, Effect,
    LegalAction, ManaCost, ObjectFilter, ObjectKind, StackEntry, Step, Subtype, Supertype, Target,
    TriggerQueue, apply_attacker_declarations,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectOptionsContext, TargetsContext},
    effects::{CreateTokenCopyEffect, TurnFaceUpEffect},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    triggers::Trigger,
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn named(name: &str) -> CardDefinition {
    super::subject(&json!({"route":name.to_lowercase().replace(' ',"-"),"faces":[name]})).remove(0)
}
struct Pick(Vec<ObjectId>);
impl DecisionMaker for Pick {
    fn decide_objects(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        if let Some(o) = c
            .candidates
            .iter()
            .find(|o| o.legal && g.current_name(o.id).as_deref() == Some("Original"))
        {
            return vec![o.id];
        }
        First.decide_objects(g, c)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.0.is_empty() {
            return First.decide_targets(g, c);
        }
        let x = Target::Object(self.0.remove(0));
        assert!(c.requirements[0].legal_targets.contains(&x));
        vec![x]
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(o) = c.options.iter().find(|o| {
            o.legal
                && o.object_id
                    .is_some_and(|id| g.current_name(id).as_deref() == Some("Original"))
        }) {
            return vec![o.index];
        }
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.description == "Lost Mine of Phandelver")
        {
            vec![o.index]
        } else {
            First.decide_options(g, c)
        }
    }
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Pick(vec![]))
        .unwrap()
        .expect_complete();
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue, s: ObjectId, count: usize) {
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), count);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn triggers(g: &mut GameState, s: ObjectId, count: usize) {
    let q = pending(g);
    stack(g, q, s, count);
}
fn program(g: &GameState, s: ObjectId, triggered: bool) -> StackEntry {
    let (i, p) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .find_map(|(i, a)| match a.kind {
            AbilityKind::Triggered(t) if triggered => Some((i, t.effects)),
            AbilityKind::Activated(a) if !triggered => Some((i, a.effects)),
            _ => None,
        })
        .unwrap();
    let o = g.object(s).unwrap();
    StackEntry::ability(s, A, p)
        .with_ability_index(i)
        .with_source_info(o.stable_id, o.name.to_string())
}
fn up(g: &mut GameState, x: ObjectId) {
    assert!(g.is_face_down(x));
    g.push_to_stack(StackEntry::ability(
        x,
        A,
        vec![Effect::new(TurnFaceUpEffect {
            target: ChooseSpec::SpecificObject(x),
        })],
    ));
    resolve(g);
    assert!(!g.is_face_down(x));
}
fn attack(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    let v = ids
        .iter()
        .map(|&x| {
            g.remove_summoning_sickness(x);
            AttackerDeclaration {
                creature: x,
                target: AttackTarget::Player(B),
            }
        })
        .collect::<Vec<_>>();
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut q = TriggerQueue::new();
    let mut state = CombatState::default();
    apply_attacker_declarations(g, &mut state, &mut q, &v).unwrap();
    g.combat = Some(state);
    q
}
fn start(c: &Case, g: &mut GameState) -> ObjectId {
    for f in &c.faces {
        g.register_linked_face_definition(f);
    }
    // Place the actual Fractured Realm half, not the front with a
    // bookkeeping flag that does not itself acquire the other ability.
    let active = if c.name.starts_with("Mirror Room") {
        &c.faces[1]
    } else {
        &c.def
    };
    let s = g.create_object_from_definition(active, A, BF);
    if c.name.starts_with("Bifur") {
        g.grant_enduring_story(A);
    }
    g.refresh_continuous_state().unwrap();
    s
}
fn enter(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Hand);
    let k = g.object(x).unwrap().stable_id;
    g.push_to_stack(StackEntry::ability(
        x,
        p,
        vec![Effect::move_to_zone(
            ChooseSpec::SpecificObject(x),
            BF,
            false,
        )],
    ));
    resolve(g);
    g.find_object_by_stable_id(k).unwrap()
}
fn host(t: Trigger, e: Effect) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Test creature")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 4))
        .with_trigger(t, vec![e])
        .build()
}
fn face(c: &Case) {
    for n in 0..=if c.id == 47894 { 4 } else { 1 } {
        let mut g = game();
        for _ in 0..n {
            start(c, &mut g);
        }
        match c.id {
            42589 => {
                let x = enter(&mut g, &named("Arcbound Worker"), A);
                assert_eq!(g.counter_count(x, PLUS), 1);
            }
            42570 => {
                let x = g.create_object_from_definition(&named("Hooded Hydra"), A, BF);
                assert!(g.set_face_down(x));
                up(&mut g, x);
                assert_eq!(g.counter_count(x, PLUS), 5);
            }
            _ => {
                let x = g.create_object_from_definition(
                    &host(Trigger::this_is_turned_face_up(), Effect::gain_life(1)),
                    A,
                    BF,
                );
                assert!(g.set_face_down(x));
                up(&mut g, x);
                triggers(&mut g, x, n + 1);
                for _ in 0..=n {
                    resolve(&mut g);
                }
                assert_eq!(g.player(A).unwrap().life, 21 + n as i32);
            }
        }
    }
}
fn targets(c: &Case) {
    let mut g = game();
    let left = creature(&mut g, "Left", 1, 3);
    let right = creature(&mut g, "Right", 1, 3);
    let mut d = host(
        if c.id == 47896 {
            Trigger::this_is_turned_face_up()
        } else {
            Trigger::this_attacks()
        },
        Effect::plus_one_counters(
            1,
            ChooseSpec::target(ChooseSpec::Object(ObjectFilter::creature())),
        ),
    );
    let x = if c.id == 11961 {
        let mut cloud = c.def.clone();
        cloud.abilities.extend(d.abilities);
        let x = g.create_object_from_definition(&cloud, A, BF);
        let gear = g.create_object_from_definition(&named("Bonesplitter"), A, BF);
        assert!(g.attach_object_to_target(gear, AttachmentTarget::Object(x)));
        x
    } else {
        let s = start(c, &mut g);
        if c.id == 6228 {
            d.card.subtypes.push(Subtype::Dwarf);
        }
        let x = g.create_object_from_definition(&d, A, BF);
        if matches!(c.id, 40051 | 40052) {
            g.tap(s);
            g.push_to_stack(program(&g, s, false).with_targets(vec![Target::Object(x)]));
            if c.id == 40051 {
                g.untap(s);
            }
            resolve(&mut g);
        }
        x
    };
    g.refresh_continuous_state().unwrap();
    let mut q = if c.id == 47896 {
        assert!(g.set_face_down(x));
        up(&mut g, x);
        pending(&mut g)
    } else {
        attack(&mut g, &[x])
    };
    q.entries.retain(|e| e.source == x);
    let second = c.id != 40051;
    assert_eq!(q.entries.len(), 1 + usize::from(second));
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Pick(vec![left, right])).unwrap();
    for _ in 0..=usize::from(second) {
        resolve(&mut g);
    }
    assert_eq!(g.counter_count(left, PLUS), 1);
    assert_eq!(g.counter_count(right, PLUS), u32::from(second));
}
fn order(c: &Case) {
    let mut g = game();
    let s = start(c, &mut g);
    if c.id == 163 {
        let y = enter(&mut g, &named("Arcbound Worker"), B);
        assert_eq!(g.counter_count(y, PLUS), 1);
        assert!(pending(&mut g).entries.is_empty());
        return;
    }
    let (x, mut q) = if c.id == 23898 {
        g.add_counters(s, CounterType::Quest, 3);
        let x = g.create_object_from_definition(
            &host(Trigger::this_attacks(), Effect::gain_life(2)),
            A,
            BF,
        );
        (x, attack(&mut g, &[x]))
    } else if c.id == 76153 {
        let base = g.calculated_power(s).unwrap();
        let q = attack(&mut g, &[s]);
        stack(&mut g, q, s, 2);
        resolve(&mut g);
        resolve(&mut g);
        assert_eq!(g.calculated_power(s), Some(base + 2));
        return;
    } else {
        if c.id == 161 {
            g.create_object_from_definition(
                &host(
                    Trigger::enters_battlefield(ObjectFilter::creature(), None),
                    Effect::gain_life(5),
                ),
                B,
                BF,
            );
        }
        let y = enter(
            &mut g,
            &host(Trigger::this_enters_battlefield(), Effect::gain_life(2)),
            B,
        );
        (y, pending(&mut g))
    };
    let extra = usize::from(c.id == 161);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    let mut after = pending(&mut g);
    put_triggers_on_stack_with_dm(&mut g, &mut after, &mut First).unwrap();
    assert_eq!(g.stack.len(), 2 + extra);
    assert_eq!(g.stack.last().unwrap().object_id, s);
    assert!(g.stack.iter().any(|e| e.object_id == x));
    resolve(&mut g);
    assert_eq!(g.stack.len(), 2 + extra);
    assert_eq!(g.stack.last().unwrap().controller, A);
    resolve(&mut g);
    assert_eq!(g.player(A).unwrap().life, 22);
    assert_eq!(g.player(B).unwrap().life, 20);
    for _ in 0..=extra {
        resolve(&mut g);
    }
    if c.id == 23898 {
        assert_eq!(g.player(A).unwrap().life, 24);
    } else {
        assert_eq!(g.player(B).unwrap().life, 22 + 5 * extra as i32);
    }
}
fn linked(c: &Case) {
    let sum = c.scenario != "linked";
    let copying = c.scenario == "copycost";
    let mut d = named(if sum {
        "Elite Arcanist"
    } else {
        "Tidehollow Sculler"
    });
    match c.id {
        6230 | 6233 => d.card.subtypes.push(Subtype::Dwarf),
        11181 => d.card.subtypes.push(Subtype::Wolf),
        36151 => d.card.subtypes.push(Subtype::Ally),
        61924 => d.card.subtypes.push(Subtype::Ninja),
        69579 => d.card.subtypes.push(Subtype::Bird),
        19436 | 238 => d.card.mana_cost = None,
        65510 => d.card.card_types.push(CardType::Artifact),
        67346 => d.card.supertypes.push(Supertype::Legendary),
        _ => {}
    }
    let mut g = game();
    let owner = if sum { A } else { B };
    for _ in 0..2 {
        let instant = CardDefinitionBuilder::new(CardId::new(), "Fuel")
            .card_types(vec![CardType::Instant])
            .mana_cost(ManaCost::from_generic(2))
            .with_spell_effect(vec![Effect::gain_life(1)])
            .build();
        g.create_object_from_definition(&instant, owner, Hand);
    }
    // Equipped creatures can already be equipped when attacking. Give the
    // creature the same linked abilities with an attack event as the first trigger.
    let x = if matches!(c.id, 11962 | 11963 | 75737 | 75738) {
        for a in &mut d.abilities {
            if let AbilityKind::Triggered(t) = &mut a.kind {
                t.trigger = Trigger::this_attacks();
                break;
            }
        }
        let gear = if matches!(c.id, 11962 | 11963) {
            let mut cloud = c.def.clone();
            cloud
                .abilities
                .retain(|a| matches!(&a.kind, AbilityKind::Static(_)));
            cloud.abilities.extend(d.abilities);
            d = cloud;
            g.create_object_from_definition(&named("Bonesplitter"), A, BF)
        } else {
            start(c, &mut g)
        };
        let x = g.create_object_from_definition(&d, A, BF);
        assert!(g.attach_object_to_target(gear, AttachmentTarget::Object(x)));
        g.refresh_continuous_state().unwrap();
        let q = attack(&mut g, &[x]);
        assert!(g.is_tapped(x));
        stack(&mut g, q, x, 2);
        x
    } else {
        let s = if c.id == 48613 {
            // Camera's activation also needs a film counter from its entry.
            let camera = enter(&mut g, &c.def, A);
            assert_eq!(g.counter_count(camera, CounterType::Named("film".into())), 3);
            camera
        } else {
            start(c, &mut g)
        };
        let x = enter(&mut g, &d, A);
        triggers(&mut g, x, if copying { 1 } else { 2 });
        if copying {
            let original = g.stack[0].target_id();
            g.turn.priority_player = Some(A);
            g.remove_summoning_sickness(s);
            super::myriad::fund(&mut g, match c.id {
                48613 => "2",
                65510 => "ur",
                _ => "1",
            });
            let action=ironsmith::compute_legal_actions(&g,A).unwrap().into_iter()
                .find(|a|matches!(a,LegalAction::ActivateAbility{source,..} if *source==s))
                .expect("the copier must be able to target the prepared triggered ability");
            super::myriad::act(&mut g, A, action, &mut Pick(vec![original])).unwrap();
            assert_eq!(
                g.stack.last().unwrap().targets,
                vec![Target::Object(original)]
            );
            resolve(&mut g);
            assert_eq!(g.stack[0].target_id(), original);
        }
        x
    };
    assert_eq!(g.stack.len(), 2);
    resolve(&mut g);
    resolve(&mut g);
    assert_eq!(g.exile.len(), 2);
    assert!(g.player(owner).unwrap().hand.is_empty());
    if sum {
        g.remove_summoning_sickness(x);
        // Arcanist's X ability includes a tap cost. Attackers were tapped.
        g.untap(x);
        g.turn.priority_player = Some(A);
        let can = |g: &GameState| {
            ironsmith::compute_legal_actions(g, A)
                .unwrap()
                .iter()
                .any(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
        };
        g.player_mut(A)
            .unwrap()
            .mana_pool
            .add(ironsmith::ManaSymbol::Colorless, 3);
        assert!(!can(&g), "must pay both mana values");
        g.player_mut(A)
            .unwrap()
            .mana_pool
            .add(ironsmith::ManaSymbol::Colorless, 1);
        assert!(can(&g));
    } else {
        g.move_object_by_effect(x, GY).unwrap();
        let mut q = pending(&mut g);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        resolve(&mut g);
        assert!(g.exile.is_empty());
        assert_eq!(g.player(B).unwrap().hand.len(), 2);
    }
}
fn room(c: &Case) {
    let mine = "Lost Mine of Phandelver";
    for name in [mine, "Tomb of Annihilation", "Dungeon of the Mad Mage"] {
        ironsmith::dungeon::register_dungeon_definition(&named(name)).unwrap();
    }
    let mut g = game();
    let s = start(c, &mut g);
    let x = creature(&mut g, "Commander", 3, 4);
    g.set_as_commander(x, A);
    if c.id == 18919 {
        let h = super::subject(
            &json!({"route":"hama-pashar-ruin-seeker","faces":["Hama Pashar, Ruin Seeker"]}),
        );
        g.create_object_from_definition(&h[0], A, BF);
    }
    g.refresh_continuous_state().unwrap();
    g.push_to_stack(StackEntry::ability(
        s,
        A,
        vec![Effect::venture_into_dungeon_player(
            ironsmith::PlayerFilter::You,
        )],
    ));
    resolve(&mut g);
    let mut q = pending(&mut g);
    assert_eq!(q.entries.len(), if c.id == 18919 { 3 } else { 2 });
    assert!(q.entries.iter().all(|e| e.source_name == "Cave Entrance"));
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    while !g.stack.is_empty() {
        resolve(&mut g);
    }
    assert_eq!(g.active_dungeon(A).unwrap().room_name, "Cave Entrance");
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ObjectKind::Token)
        .collect()
}
fn spirit(c: &Case) {
    let mut g = game();
    let d = CardDefinitionBuilder::new(CardId::new(), "Original")
        .card_types(vec![CardType::Enchantment]);
    let d = if c.id == 46822 {
        d.with_trigger(
            Trigger::this_enters_battlefield(),
            vec![Effect::gain_life(3)],
        )
    } else {
        d
    }
    .build();
    let model = g.create_object_from_definition(&d, A, BF);
    let s = start(c, &mut g);
    match c.id {
        46825 => {
            for _ in 0..2 {
                g.create_object_from_definition(&d, A, Hand);
            }
            g.push_to_stack(StackEntry::ability(
                s,
                A,
                vec![Effect::move_to_zone(
                    ChooseSpec::All(ObjectFilter::default().in_zone(Hand)),
                    BF,
                    false,
                )],
            ));
            resolve(&mut g);
        }
        46827 => {
            g.push_to_stack(StackEntry::ability(
                s,
                A,
                vec![Effect::new(CreateTokenCopyEffect::one(
                    ChooseSpec::SpecificObject(model),
                ))],
            ));
            resolve(&mut g);
            assert_eq!(tokens(&g).len(), 1);
        }
        46828 => {
            let x = enter(&mut g, &named("Copy Enchantment"), A);
            assert_eq!(g.current_name(x).as_deref(), Some("Original"));
        }
        _ => {
            enter(&mut g, &d, A);
        }
    }
    let n = if c.id == 46825 { 2 } else { 1 };
    triggers(&mut g, s, n);
    for _ in 0..n {
        resolve(&mut g);
    }
    let t = tokens(&g);
    assert_eq!(t.len(), if c.id == 46827 { 2 } else { 1 });
    for &x in &t {
        assert_eq!(g.current_name(x).as_deref(), Some("Original"));
    }
    if c.id == 46822 {
        triggers(&mut g, t[0], 1);
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().life, 23);
    }
    if c.id == 46829 {
        enter(&mut g, &d, A);
        triggers(&mut g, s, 0);
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "room" => room(c),
        "face" => face(c),
        "targets" => targets(c),
        "linked" | "sum" | "copycost" => linked(c),
        "spirit" => spirit(c),
        "attack" | "aboleth" => order(c),
        "once" => {
            let mut g = game();
            let s = start(c, &mut g);
            let x = creature(&mut g, "Friend", 2, 3);
            g.push_to_stack(StackEntry::ability(
                x,
                A,
                vec![Effect::gain_life(2), Effect::gain_life(2)],
            ));
            resolve(&mut g);
            triggers(&mut g, s, 2);
            for _ in 0..2 {
                resolve(&mut g);
                assert_eq!(g.counter_count(x, PLUS), 2);
            }
        }
        "pact" => {
            let mut g = game();
            start(c, &mut g);
            start(c, &mut g);
            let x = creature(&mut g, "Victim", 1, 1);
            for _ in 0..2 {
                g.create_object_from_definition(&named("Grizzly Bears"), B, BF);
            }
            g.move_object_by_effect(x, GY).unwrap();
            let mut q = pending(&mut g);
            assert_eq!(q.entries.len(), 2);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            for n in 1..=2 {
                resolve(&mut g);
                assert_eq!(g.player(B).unwrap().graveyard.len(), n);
            }
        }
        _ => unreachable!(),
    }
}
