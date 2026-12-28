//! Searches distinguish permission to search, permission to find nothing,
//! and unconditional shuffles. Count actual triggers, never deck permutations.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    Ability, AbilityKind, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, ObjectFilter,
    PlayerFilter, SpecialAction, StackEntry, StaticAbility, Step, Subtype, Supertype, Target,
    TriggerQueue, compute_legal_actions,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, PartitionContext, SelectObjectsContext},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    triggers::Trigger,
};

#[derive(Default)]
struct Choice {
    pass: bool,
    fail: bool,
    seen: usize,
    looked: usize,
    choices: Vec<PlayerId>,
    min: Vec<usize>,
    before: Vec<ObjectId>,
    limit: Option<usize>,
}
impl DecisionMaker for Choice {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.pass && c.can_accept
    }
    fn decide_partition(&mut self, _: &GameState, c: &PartitionContext) -> Vec<ObjectId> {
        self.looked += c.cards.len();
        vec![]
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.seen += 1;
        self.choices.push(g.controlling_player_for(c.player));
        self.min.push(c.min);
        if !self.before.is_empty() {
            assert_eq!(
                g.player(A)
                    .unwrap()
                    .library
                    .iter()
                    .copied()
                    .collect::<Vec<_>>(),
                self.before,
                "search must preserve order until shuffle"
            );
        }
        if self.fail && c.min == 0 {
            return vec![];
        }
        let mut ids = First.decide_objects(g, c);
        if let Some(n) = self.limit {
            ids.truncate(n);
        }
        ids
    }
}
fn resolve(g: &mut GameState, choices: &mut impl DecisionMaker) {
    resolve_stack_entry_with(g, choices)
        .unwrap()
        .expect_complete();
}
fn place(g: &mut GameState, d: &CardDefinition, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, p, z)
}
fn witness(ty: CardType) -> CardDefinition {
    let b = CardDefinitionBuilder::new(CardId::new(), "Other name")
        .card_types(vec![ty])
        .mana_cost(ManaCost::from_generic(1));
    if ty == CardType::Creature {
        b.power_toughness(PowerToughness::fixed(3, 4)).build()
    } else {
        b.build()
    }
}
fn basic() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Forest")
        .card_types(vec![CardType::Land])
        .supertypes(vec![Supertype::Basic])
        .subtypes(vec![Subtype::Forest])
        .build()
}
fn watch(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Shuffle observer")
        .card_types(vec![CardType::Enchantment])
        .with_trigger(
            Trigger::player_shuffles_library(PlayerFilter::Specific(p), false, false),
            vec![Effect::gain_life(1)],
        )
        .build();
    place(g, &d, A, Zone::Battlefield)
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn hits(q: &TriggerQueue, x: ObjectId) -> usize {
    q.entries.iter().filter(|e| e.source == x).count()
}
fn shuffled(g: &mut GameState, x: ObjectId, n: usize) {
    assert_eq!(hits(&pending(g), x), n, "shuffle count");
}
fn spell(g: &mut GameState, d: &CardDefinition, targets: Vec<Target>) {
    let src = place(g, d, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(src, A).with_targets(targets).with_x(0));
}
fn ability(
    g: &mut GameState,
    d: &CardDefinition,
    x: ObjectId,
    activated: bool,
    targets: Vec<Target>,
) {
    let p = d
        .abilities
        .iter()
        .find_map(|a| match &a.kind {
            AbilityKind::Triggered(t) if !activated => Some(t.effects.clone()),
            AbilityKind::Activated(t) if activated && !t.is_mana_ability() => {
                Some(t.effects.clone())
            }
            _ => None,
        })
        .expect("search instruction");
    g.push_to_stack(StackEntry::ability(x, A, p).with_targets(targets).with_x(2));
}
// ObjectFilter::land() and ::creature() require battlefield objects.
// Explicit library filters keep the search scoped to cards in the library.
fn library_card(ty: CardType) -> ObjectFilter {
    ObjectFilter::default().with_type(ty).in_zone(Zone::Library)
}
fn search(who: PlayerId, owner: PlayerId, filter: ObjectFilter) -> Effect {
    Effect::search_library_as(
        filter,
        Zone::Hand,
        PlayerFilter::Specific(who),
        PlayerFilter::Specific(owner),
        true,
    )
}
fn run_search(
    g: &mut GameState,
    ctrl: PlayerId,
    who: PlayerId,
    owner: PlayerId,
    optional: bool,
    dm: &mut Choice,
) {
    let src = place(g, &witness(CardType::Artifact), ctrl, Zone::Battlefield);
    let op = search(who, owner, library_card(CardType::Land));
    let op = if optional { Effect::may(vec![op]) } else { op };
    g.push_to_stack(StackEntry::ability(
        src,
        ctrl,
        vec![op, Effect::gain_life(1)],
    ));
    resolve(g, dm);
}
fn searched(g: &GameState, p: PlayerId) -> bool {
    g.turn_store
        .turn_history
        .player_searched_library_this_turn(p)
}
fn restriction(c: &Case) {
    for &(ctrl, who, owner) in &[(B, B, B), (A, B, B), (B, A, A), (B, B, A)] {
        let mut g = game();
        if c.name == "Shadow of Doubt" {
            place(&mut g, &witness(CardType::Instant), A, Zone::Library);
            spell(&mut g, &c.def, vec![]);
            resolve(&mut g, &mut First);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        } else {
            place(&mut g, &c.def, A, Zone::Battlefield);
        }
        g.refresh_continuous_state().unwrap();
        for _ in 0..3 {
            place(&mut g, &basic(), owner, Zone::Library);
        }
        let watcher = watch(&mut g, owner);
        let allowed = c.name == "Ashiok, Dream Render" && (ctrl != B || who != B || owner != B);
        let optional = c.scenario == "optional";
        if c.scenario == "look" && owner == who {
            let x = place(&mut g, &witness(CardType::Artifact), who, Zone::Battlefield);
            g.push_to_stack(StackEntry::ability(x, who, vec![Effect::scry(2)]));
            let mut look = Choice::default();
            resolve(&mut g, &mut look);
            assert_eq!(look.looked, 2);
            assert!(!searched(&g, who));
        }
        let life = g.player(ctrl).unwrap().life;
        run_search(&mut g, ctrl, who, owner, optional, &mut Choice::default());
        assert_eq!(g.player(ctrl).unwrap().life, life + 1);
        assert_eq!(
            g.player(owner).unwrap().library.len(),
            if allowed { 2 } else { 3 }
        );
        assert_eq!(searched(&g, who), allowed);
        shuffled(&mut g, watcher, usize::from(!optional || allowed));
    }
}
fn arbiter(c: &Case) {
    for n in [1, 2] {
        let mut g = game();
        let ids = (0..n)
            .map(|_| place(&mut g, &c.def, A, Zone::Battlefield))
            .collect::<Vec<_>>();
        for p in [A, B] {
            for _ in 0..4 {
                place(&mut g, &basic(), p, Zone::Library);
            }
        }
        g.refresh_continuous_state().unwrap();
        g.turn.priority_player = Some(B);
        g.push_to_stack(StackEntry::ability(ids[0], A, vec![Effect::gain_life(1)]));
        let available = |g: &GameState, x: ObjectId| {
            compute_legal_actions(g, B)
                .unwrap()
                .into_iter()
                .find_map(|a| match a {
                    LegalAction::SpecialAction(
                        op @ SpecialAction::IgnoreSourceEffect { source_id, .. },
                    ) if source_id == x => Some(op),
                    _ => None,
                })
        };
        for (i, src) in ids.iter().enumerate() {
            assert!(!g.can_search_library(B) && available(&g, *src).is_none());
            g.player_mut(B)
                .unwrap()
                .mana_pool
                .add(ManaSymbol::Colorless, 2);
            let op = available(&g, *src).expect("priority window for this Arbiter");
            ironsmith::special_actions::perform(op, &mut g, B, &mut First).unwrap();
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.player(B).unwrap().mana_pool.total(), 0);
            assert!(!searched(&g, B) && g.player(B).unwrap().hand.is_empty());
            assert!(!g.can_search_library(A));
            assert_eq!(g.can_search_library(B), i + 1 == n);
        }
        resolve(&mut g, &mut First);
        for p in [A, B, B] {
            let count = g.player(p).unwrap().library.len();
            run_search(&mut g, B, B, p, false, &mut Choice::default());
            assert_eq!(g.player(p).unwrap().library.len(), count - 1);
        }
        g.turn.turn_number += 1;
        g.turn_store.turn_history.clear_for_new_turn();
        g.update_cant_effects();
        assert!(!g.can_search_library(B));
    }
}
fn observer(c: &Case) {
    for (who, owner) in [(B, A), (A, B), (B, B)] {
        let mut g = game();
        let x = place(&mut g, &c.def, A, Zone::Battlefield);
        let d = CardDefinitionBuilder::new(CardId::new(), "Enters")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .with_trigger(
                Trigger::this_enters_battlefield(),
                vec![Effect::gain_life(1)],
            )
            .build();
        let id = place(&mut g, &d, owner, Zone::Library);
        let src = place(&mut g, &witness(CardType::Artifact), who, Zone::Battlefield);
        let eff = Effect::search_library_as(
            library_card(CardType::Creature),
            Zone::Battlefield,
            PlayerFilter::Specific(who),
            PlayerFilter::Specific(owner),
            false,
        );
        g.push_to_stack(StackEntry::ability(
            src,
            who,
            vec![eff, Effect::gain_life(2)],
        ));
        let stable = g.object(id).unwrap().stable_id;
        resolve(&mut g, &mut First);
        assert_eq!(g.player(who).unwrap().life, 22);
        assert!(g.stack.is_empty());
        let found = g.find_object_by_stable_id(stable).unwrap();
        assert!(g.battlefield.contains(&found));
        let mut q = pending(&mut g);
        assert_eq!(hits(&q, x), usize::from(who == B && owner == B));
        if who == B && owner == B {
            assert_eq!(hits(&q, found), 1);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            assert_eq!(g.stack[0].object_id, x);
            assert_eq!(g.stack[1].object_id, found);
        }
    }
}
fn target(c: &Case) {
    let name = c.name.as_str();
    let kind = c.scenario.as_str();
    for negative in [false, true] {
        let mut g = game();
        let mut def = CardDefinitionBuilder::new(CardId::new(), "Victim");
        def = if matches!(name, "Path to Exile" | "Erode") {
            def.card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(2, 2))
        } else {
            def.card_types(vec![CardType::Land])
        };
        let durable = (negative && kind == "survives")
            || (!negative && matches!(name, "Dire-Strain Rampage" | "Field of Ruin"));
        if durable {
            def = def.with_ability(Ability::static_ability(StaticAbility::indestructible()));
        }
        let victim = place(&mut g, &def.build(), B, Zone::Battlefield);
        let mut stable = vec![];
        for p in [A, B] {
            let x = place(&mut g, &basic(), p, Zone::Library);
            stable.push(g.object(x).unwrap().stable_id);
            place(&mut g, &witness(CardType::Instant), p, Zone::Library);
        }
        let wa = watch(&mut g, A);
        let wb = watch(&mut g, B);
        let targets = vec![Target::Object(victim)];
        if matches!(
            name,
            "Ghost Quarter"
                | "Demolition Field"
                | "Field of Ruin"
                | "Magmatic Hellkite"
                | "White Orchid Phantom"
        ) {
            let src = place(&mut g, &c.def, A, Zone::Battlefield);
            let activated = matches!(name, "Ghost Quarter" | "Demolition Field" | "Field of Ruin");
            ability(
                &mut g,
                &c.def,
                src,
                activated,
                if negative && kind == "self" {
                    vec![Target::Object(src)]
                } else {
                    targets
                },
            );
            if activated {
                g.move_object_by_effect(src, Zone::Graveyard).unwrap();
            }
        } else {
            spell(&mut g, &c.def, targets);
        }
        if negative && kind == "illegal" {
            g.move_object_by_effect(victim, Zone::Exile).unwrap();
        }
        let mut dm = Choice {
            pass: negative && kind == "decline",
            ..Default::default()
        };
        resolve(&mut g, &mut dm);
        let q = pending(&mut g);
        let applies = !(negative && kind != "survives");
        for (i, (p, src)) in [(A, wa), (B, wb)].into_iter().enumerate() {
            let expected = applies
                && match name {
                    "Demolition Field" | "Field of Ruin" => true,
                    "Frenzied Tilling" => p == A,
                    _ => p == B,
                };
            assert_eq!(searched(&g, p), expected, "search by {p:?}");
            assert_eq!(hits(&q, src), usize::from(expected), "shuffles by {p:?}");
            let found = g.find_object_by_stable_id(stable[i]).unwrap();
            assert_eq!(
                g.battlefield.contains(&found),
                expected,
                "found land by {p:?}"
            );
        }
        if durable {
            assert!(g.battlefield.contains(&victim));
        }
        if name == "Price of Freedom" {
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
    }
}
fn specimen(c: &Case, kind: &str) -> CardDefinition {
    use Subtype::*;
    if kind == "basic" {
        return basic();
    }
    if kind == "hawk" {
        return c.def.clone();
    }
    let b = CardDefinitionBuilder::new(CardId::new(), "Different name");
    let ty = match kind {
        "forest" => Forest,
        "plains" => Plains,
        "mountain" => Mountain,
        "island" => Island,
        "swamp" => Swamp,
        "elf" => Elf,
        "rebel" => Rebel,
        "zombie" => Zombie,
        "dragon" => Dragon,
        "creature" => Bear,
        "wizard" => {
            return b
                .card_types(vec![CardType::Kindred, CardType::Instant])
                .subtypes(vec![Wizard])
                .mana_cost(ManaCost::from_generic(2))
                .build();
        }
        "nine" => {
            return b
                .card_types(vec![CardType::Sorcery])
                .mana_cost(ManaCost::from_generic(9))
                .build();
        }
        _ => unreachable!(),
    };
    if matches!(ty, Forest | Plains | Mountain | Island | Swamp) {
        b.card_types(vec![CardType::Land])
            .subtypes(vec![ty])
            .build()
    } else {
        b.card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .mana_cost(ManaCost::from_generic(1))
            .subtypes(vec![ty])
            .build()
    }
}
fn find(c: &Case, cycle: bool, kinds: &str) {
    let name = c.name.as_str();
    for (index, kind) in kinds.split(':').enumerate() {
        for fail in [true, false] {
            let mut g = game();
            let owner = if name == "Inevitable Betrayal" { B } else { A };
            let observer = watch(&mut g, owner);
            let match_card = specimen(c, kind);
            let id = place(&mut g, &match_card, owner, Zone::Library);
            let key = g.object(id).unwrap().stable_id;
            let decoy = place(&mut g, &witness(CardType::Instant), owner, Zone::Library);
            if name == "Land Tax" {
                place(&mut g, &basic(), B, Zone::Battlefield);
            }
            if name == "Corpse Harvester" {
                place(&mut g, &specimen(c, "swamp"), A, Zone::Library);
            }
            if name == "Omenpath Journey" {
                place(&mut g, &basic(), A, Zone::Library);
            }
            let mut host = None;
            if cycle {
                let x = place(&mut g, &c.def, A, Zone::Hand);
                fund(&mut g, "wubrg");
                let mut choices = compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .filter_map(|a| match a {
                        LegalAction::ActivateAbility {
                            source,
                            ability_index,
                        } if source == x => Some((ability_index, a)),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                choices.sort_by_key(|(i, _)| *i);
                let pos = if choices.len() == 1 { 0 } else { index };
                act(&mut g, A, choices[pos].1.clone(), &mut First).unwrap();
                assert!(g.player(A).unwrap().hand.is_empty());
                assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            } else if matches!(
                name,
                "Three Visits"
                    | "Spoils of Victory"
                    | "Primal Growth"
                    | "Inevitable Betrayal"
                    | "Uncage the Menagerie"
            ) {
                spell(
                    &mut g,
                    &c.def,
                    if owner == B {
                        vec![Target::Player(B)]
                    } else {
                        vec![]
                    },
                );
            } else {
                let src = place(&mut g, &c.def, A, Zone::Battlefield);
                host = Some(src);
                let activated = matches!(
                    name,
                    "Defiant Falcon"
                        | "Defiant Vanguard"
                        | "Skyshroud Poacher"
                        | "Lin Sivvi, Defiant Hero"
                        | "Mountain Valley"
                        | "Grasslands"
                        | "Corpse Harvester"
                );
                if name == "Pattern of Rebirth" {
                    // The creature's controller is read from the death event.
                    let bearer = creature(&mut g, "Bearer", 1, 1);
                    assert!(g.attach_object_to_target(
                        src,
                        ironsmith::object::AttachmentTarget::Object(bearer)
                    ));
                    g.move_object_by_effect(bearer, Zone::Graveyard).unwrap();
                    let mut q = pending(&mut g);
                    assert_eq!(hits(&q, src), 1);
                    ironsmith::apply_state_based_actions(&mut g).unwrap();
                    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                    assert_eq!(g.stack.len(), 1);
                } else {
                    ability(&mut g, &c.def, src, activated, vec![]);
                }
            }
            let decline = fail
                && matches!(
                    name,
                    "Pattern of Rebirth" | "Trench Gorger" | "Screaming Seahawk"
                );
            let mut dm = Choice {
                pass: decline,
                fail,
                limit: Some(1),
                ..Default::default()
            };
            resolve(&mut g, &mut dm);
            let no_hits = matches!(
                name,
                "Oreskos Explorer" | "Pattern Matcher" | "Uncage the Menagerie"
            );
            assert_eq!(searched(&g, A), !decline);
            shuffled(&mut g, observer, usize::from(!decline));
            let x = g.find_object_by_stable_id(key).unwrap();
            let expected = if no_hits || fail {
                Zone::Library
            } else if cycle
                || matches!(
                    name,
                    "Elfhame Sanctuary"
                        | "Land Tax"
                        | "Imperial Hellkite"
                        | "Screaming Seahawk"
                        | "Welkin Hawk"
                        | "Hunting Cheetah"
                        | "Grozoth"
                        | "Corpse Harvester"
                )
            {
                Zone::Hand
            } else if matches!(
                name,
                "Omenpath Journey" | "Skyship Weatherlight" | "Trench Gorger"
            ) {
                Zone::Exile
            } else {
                Zone::Battlefield
            };
            if name == "Omenpath Journey" {
                assert_eq!(g.exile.len(), usize::from(!fail));
            } else {
                assert_eq!(
                    g.object(x).unwrap().zone,
                    expected,
                    "search for {kind}, fail={fail}"
                );
            }
            assert!(g.player(owner).unwrap().library.contains(&decoy));
            if name == "Elfhame Sanctuary" {
                assert_eq!(g.pending_step_skips(A, Step::Draw), 1);
            }
            if name == "Trench Gorger" && decline {
                assert_eq!(g.current_power(host.unwrap()), Some(6));
                assert_eq!(g.current_toughness(host.unwrap()), Some(6));
            }
            if cycle {
                assert_eq!(g.turn_store.turn_history.cards_drawn_by_player(A), 0);
            }
        }
    }
}
fn public(c: &Case) {
    let n = c.name.as_str();
    for fail in [true, false] {
        let mut g = game();
        let ty = match n {
            "Scour" => CardType::Enchantment,
            "Sowing Salt" => CardType::Land,
            "Eradicate" => CardType::Creature,
            "Splinter" | "Lobotomy" => CardType::Artifact,
            "Quash" | "Counterbore" => CardType::Instant,
            _ => unreachable!(),
        };
        let d = witness(ty);
        let mut tracked = vec![];
        for z in [Zone::Hand, Zone::Library, Zone::Graveyard] {
            let x = place(&mut g, &d, B, z);
            tracked.push((z, g.object(x).unwrap().stable_id));
        }
        let keep = if n == "Counterbore" {
            let x = place(&mut g, &witness(CardType::Artifact), B, Zone::Battlefield);
            Some(x)
        } else {
            None
        };
        let targets = if n == "Lobotomy" {
            vec![Target::Player(B)]
        } else {
            let z = if ty == CardType::Instant {
                Zone::Stack
            } else {
                Zone::Battlefield
            };
            let target = place(&mut g, &d, B, z);
            if z == Zone::Stack {
                g.push_to_stack(StackEntry::new(target, B));
            }
            tracked.push((z, g.object(target).unwrap().stable_id));
            vec![Target::Object(target)]
        };
        spell(&mut g, &c.def, targets);
        resolve(
            &mut g,
            &mut Choice {
                fail,
                ..Default::default()
            },
        );
        if let Some(x) = keep {
            assert!(g.battlefield.contains(&x));
        }
        for (z, key) in tracked {
            let id = g.find_object_by_stable_id(key).unwrap();
            let retained = fail && matches!(z, Zone::Hand | Zone::Library);
            assert_eq!(
                g.object(id).unwrap().zone,
                if retained { z } else { Zone::Exile },
                "origin {z:?}, fail={fail}"
            );
        }
    }
}
fn trap(c: &Case) {
    const C: PlayerId = PlayerId(2);
    struct Aim;
    impl DecisionMaker for Aim {
        fn decide_targets(
            &mut self,
            _: &GameState,
            _: &ironsmith::decisions::context::TargetsContext,
        ) -> Vec<Target> {
            vec![Target::Player(C)]
        }
    }
    for fail in [false, true] {
        let mut g = GameState::new(vec!["One".into(), "Two".into(), "Three".into()], 20);
        g.turn.turn_number = 2;
        g.turn.active_player = A;
        g.turn.priority_player = Some(A);
        g.turn.phase = Phase::FirstMain;
        g.turn.step = None;
        let id = place(&mut g, &c.def, A, Zone::Hand);
        let cast = |g: &GameState| {
            compute_legal_actions(g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        };
        let x = place(&mut g, &witness(CardType::Artifact), B, Zone::Battlefield);
        if c.id == 3187 {
            let d = super::subject(&json!({"route":"aven-mindcensor","faces":["Aven Mindcensor"]}))
                .remove(0);
            place(&mut g, &d, A, Zone::Battlefield);
        }
        for _ in 0..6 {
            place(&mut g, &basic(), B, Zone::Library);
            place(&mut g, &basic(), C, Zone::Library);
        }
        g.push_to_stack(StackEntry::ability(x, B, vec![Effect::scry(4)]));
        let mut dm = Choice {
            fail,
            ..Default::default()
        };
        resolve(&mut g, &mut dm);
        assert_eq!(dm.looked, 4);
        assert!(cast(&g).is_none(), "looking is not searching");
        run_search(&mut g, B, B, B, false, &mut dm);
        assert_eq!(g.player(B).unwrap().library.len(), if fail { 6 } else { 5 });
        let a = cast(&g).expect("trap after search");
        act(&mut g, A, a, &mut Aim).unwrap();
        assert_eq!(g.stack.last().unwrap().targets, vec![Target::Player(C)]);
        resolve(&mut g, &mut First);
        assert!(g.player(C).unwrap().library.is_empty());
        assert_eq!(g.player(C).unwrap().graveyard.len(), 6);
    }
}
fn wurm(c: &Case) {
    let n = if c.id == 47872 { 2 } else { 1 };
    // Isolate mana production from an imposed additional nonmana cost.
    let cases: &[(bool, bool)] = if c.id == 47871 {
        &[(false, false), (true, false), (true, true)]
    } else {
        &[(false, false), (true, false)]
    };
    for &(funded, additional) in cases {
        let mut g = game();
        let mut d = c.def.clone();
        if additional {
            d.additional_cost = ironsmith::TotalCost::from_cost(ironsmith::costs::Cost::life(2));
        }
        let other = witness(CardType::Creature);
        let first = place(&mut g, &other, A, Zone::Library);
        let mut worms = vec![];
        for _ in 0..n {
            let card = place(&mut g, &d, A, Zone::Library);
            worms.push(g.object(card).unwrap().stable_id);
            if funded {
                if c.id == 47871 {
                    fund(&mut g, "5g");
                    let producer = CardDefinitionBuilder::new(CardId::new(), "Mana")
                        .card_types(vec![CardType::Land])
                        .taps_for(ManaSymbol::Green)
                        .build();
                    place(&mut g, &producer, A, Zone::Battlefield);
                } else {
                    fund(&mut g, "5gg");
                }
            }
        }
        let second = place(&mut g, &other, A, Zone::Library);
        let src = place(
            &mut g,
            &CardDefinitionBuilder::new(CardId::new(), "Cast observer")
                .card_types(vec![CardType::Artifact])
                .with_trigger(
                    Trigger::spell_cast(None, PlayerFilter::You),
                    vec![Effect::gain_life(1)],
                )
                .build(),
            A,
            Zone::Battlefield,
        );
        assert!(
            !compute_legal_actions(&g, A)
                .unwrap()
                .iter()
                .any(|a| matches!(a, LegalAction::CastSpell { .. }))
        );
        if c.id == 47874 && funded {
            let mut foreign = g.clone();
            foreign.push_to_stack(StackEntry::ability(
                src,
                B,
                vec![search(B, A, library_card(CardType::Creature))],
            ));
            resolve(&mut foreign, &mut First);
            assert!(foreign.stack.is_empty(), "not searching your own library");
            let mut look = g.clone();
            look.push_to_stack(StackEntry::ability(src, A, vec![Effect::scry(3)]));
            resolve(&mut look, &mut First);
            assert!(look.stack.is_empty());
        }
        let mut dm = Choice::default();
        if funded && c.id != 47871 {
            dm.before = vec![first, second];
        }
        g.push_to_stack(StackEntry::ability(
            src,
            A,
            vec![
                search(A, A, library_card(CardType::Creature)),
                Effect::gain_life(3),
            ],
        ));
        resolve(&mut g, &mut dm);
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
        if c.id == 47871 && funded {
            assert_eq!(
                g.stack.len(),
                1,
                "Wurm cast during search, additional life cost = {additional}"
            );
            let mana = *g
                .battlefield
                .iter()
                .find(|&&id| g.object(id).unwrap().name == "Mana")
                .unwrap();
            assert!(
                g.is_tapped(mana),
                "the final green mana should come from the land"
            );
        }
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        assert_eq!(g.player(A).unwrap().life, if additional { 21 } else { 23 });
        let count = if funded { n } else { 0 };
        assert_eq!(g.stack.len(), count);
        for e in &g.stack {
            assert!(worms.contains(&g.object(e.object_id).unwrap().stable_id));
        }
        if funded {
            assert!(dm.seen > 0);
        }
        let mut q = pending(&mut g);
        assert_eq!(hits(&q, src), count);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        assert_eq!(g.stack.len(), 2 * count);
        if funded {
            assert!(g.stack.last().unwrap().is_ability);
        }
    }
}
fn agent(c: &Case) {
    for (qualified, fail) in [(true, true), (true, false), (false, true)] {
        let mut g = game();
        place(&mut g, &c.def, A, Zone::Battlefield);
        let x = place(&mut g, &basic(), B, Zone::Library);
        let key = g.object(x).unwrap().stable_id;
        let y = place(&mut g, &witness(CardType::Creature), B, Zone::Library);
        let mut dm = Choice {
            fail,
            ..Default::default()
        };
        let src = place(&mut g, &witness(CardType::Artifact), B, Zone::Battlefield);
        g.push_to_stack(StackEntry::ability(
            src,
            B,
            vec![search(
                B,
                B,
                if qualified {
                    library_card(CardType::Land)
                } else {
                    ObjectFilter::default()
                },
            )],
        ));
        resolve(&mut g, &mut dm);
        assert_eq!(dm.choices, vec![A]);
        assert_eq!(dm.min, vec![usize::from(!qualified)]);
        assert_eq!(g.exile.len(), usize::from(!qualified || !fail));
        if qualified {
            assert!(g.player(B).unwrap().library.contains(&y));
            assert_eq!(
                g.exile.contains(&g.find_object_by_stable_id(key).unwrap()),
                !fail
            );
        }
        assert!(g.player(B).unwrap().hand.is_empty());
    }
}
fn required(c: &Case) {
    let mut g = game();
    if c.name == "Demonic Bargain" {
        for _ in 0..15 {
            place(&mut g, &witness(CardType::Artifact), A, Zone::Library);
        }
        spell(&mut g, &c.def, vec![]);
        let mut dm = Choice {
            fail: true,
            ..Default::default()
        };
        resolve(&mut g, &mut dm);
        assert_eq!(dm.min, vec![1]);
        assert_eq!(g.exile.len(), 13);
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
        assert_eq!(g.player(A).unwrap().library.len(), 1);
    } else {
        let card = place(&mut g, &basic(), A, Zone::Library);
        let key = g.object(card).unwrap().stable_id;
        spell(&mut g, &c.def, vec![]);
        resolve(&mut g, &mut First);
        assert!(g.player(A).unwrap().hand.is_empty());
        assert!(
            g.player(A)
                .unwrap()
                .graveyard
                .contains(&g.find_object_by_stable_id(key).unwrap())
        );
    }
}
pub(super) fn run(c: &Case) {
    let (rule, kinds) = c.scenario.split_once(':').unwrap_or((&c.scenario, ""));
    match rule {
        "optional" | "mandatory" | "look" | "scope" => restriction(c),
        "arbiter" => arbiter(c),
        "observer" | "after" => observer(c),
        "illegal" | "self" | "survives" | "decline" => target(c),
        "cycle" | "find" => find(c, rule == "cycle", kinds),
        "public" => public(c),
        "trap" => trap(c),
        "wurm" => wurm(c),
        "agent" => agent(c),
        "required" => required(c),
        _ => unreachable!(),
    }
}
