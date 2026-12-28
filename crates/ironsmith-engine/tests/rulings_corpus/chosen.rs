//! Named searches and resolutions with a choice of piles. Abilities start
//! on the stack, preserving the actual source and its printed program.
use super::*;
use ironsmith::{
    AbilityKind, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, StackEntry, Subtype,
    Target, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, PartitionContext, SelectObjectsContext, SelectOptionsContext,
        TextInputContext, ViewCardsContext,
    },
    events::EventKind,
    game_loop::resolve_stack_entry_with,
};
const C: PlayerId = PlayerId(2);
#[derive(Default)]
struct Choices {
    name: &'static str,
    named: usize,
    nonland: bool,
    skip: bool,
    limit: Option<usize>,
    split: Option<PlayerId>,
    pick: Option<PlayerId>,
    second: bool,
    reverse: bool,
    player: Option<PlayerId>,
    divided: bool,
    chosen: bool,
    appointed: bool,
    viewed: Vec<PlayerId>,
    seen: Vec<ObjectId>,
    plays: Option<usize>,
    selected: Vec<ObjectId>,
    cast_order: Vec<String>,
    polls: std::cell::Cell<usize>,
}
impl DecisionMaker for Choices {
    fn awaiting_choice(&self) -> bool {
        if self.plays.is_some() {
            let n = self.polls.get() + 1;
            assert!(
                n < 1024,
                "Brilliant Ultimatum failed to finish after {:?} choices",
                self.selected
            );
            self.polls.set(n);
        }
        false
    }
    fn decide_text(&mut self, g: &GameState, c: &TextInputContext) -> String {
        assert_eq!(c.player, A);
        self.named += 1;
        assert!(!self.name.is_empty());
        assert!(c.allows_card_name(g, self.name));
        assert!(c.require_known_value);
        assert!(ironsmith::cards::is_oracle_card_name(self.name));
        if self.nonland {
            assert!(!c.allows_card_name(g, "Forest"));
        }
        self.name.into()
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        if self.pick.is_some()
            && !self.chosen
            && (c.revealed_piles.is_some() || c.description.contains("alternative action"))
        {
            assert_eq!(self.pick, Some(c.player));
            self.chosen = true;
            return self.second;
        }
        !self.skip
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut ids: Vec<_> = c
            .candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .collect();
        self.seen.extend(ids.iter().copied());
        if Some(c.player) == self.split && !self.divided && c.min == 0 {
            self.divided = true;
            if !self.reverse {
                return vec![];
            }
        }
        if let Some(quota) = self.plays {
            if c.player == A && c.min == 0 && c.max == Some(1) {
                if self.selected.len() >= quota {
                    return vec![];
                }
                if let Some(id) = ids
                    .iter()
                    .copied()
                    .find(|id| g.exile.contains(id) && !self.selected.contains(id))
                {
                    self.selected.push(id);
                    self.cast_order.push(g.object(id).unwrap().name.to_string());
                    return vec![id];
                }
                return vec![];
            }
        }
        if self.skip {
            return ids.into_iter().take(c.min).collect();
        }
        ids.truncate(
            c.max
                .unwrap_or(ids.len())
                .min(self.limit.unwrap_or(usize::MAX)),
        );
        ids
    }
    fn decide_partition(&mut self, _: &GameState, c: &PartitionContext) -> Vec<ObjectId> {
        assert_eq!(self.split, Some(c.player));
        self.divided = true;
        if self.reverse {
            c.cards.iter().map(|x| x.0).collect()
        } else {
            vec![]
        }
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(p) = self.player {
            if let Some(i) = c.player_choices.iter().position(|&x| x == p) {
                assert_eq!(c.player, A);
                self.appointed = true;
                return vec![i];
            }
        }
        if self.pick == Some(c.player)
            && !self.chosen
            && c.options.len() == 2
            && c.max == 1
            && c.player_choices.is_empty()
        {
            self.chosen = true;
            let opt = &c.options[usize::from(self.second)];
            assert!(opt.legal, "empty pile must be selectable");
            return vec![opt.index];
        }
        First.decide_options(g, c)
    }
    fn view_cards(
        &mut self,
        _: &GameState,
        p: PlayerId,
        cards: &[ObjectId],
        ctx: &ViewCardsContext,
    ) {
        if !ctx.public && !cards.is_empty() {
            self.viewed.push(p);
        }
    }
}
fn body(name: &str) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build()
}
fn land(name: &str) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Land])
        .build()
}
fn spell(name: &str) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Instant])
        .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Blue]]))
        .with_spell_effect(vec![Effect::gain_life(1)])
        .build()
}
fn place(g: &mut GameState, d: &CardDefinition, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, p, z)
}
fn stage(g: &mut GameState, c: &Case, targets: Vec<Target>) {
    let d = if c.id == 22482 {
        c.faces.last().unwrap()
    } else {
        &c.def
    };
    let trig = matches!(c.id,4192..=4194|14610..=14612|61477|61479|61497|61499|71317|71321|37470|67287|27709);
    let activated = matches!(c.id, 38970 | 48936 | 14842 | 44674 | 67482);
    let mut entry = if activated || trig {
        let src = place(g, d, A, Zone::Battlefield);
        let (i, p) = g
            .current_abilities(src)
            .unwrap()
            .into_iter()
            .enumerate()
            .filter_map(|(i, a)| match a.kind {
                AbilityKind::Triggered(t) if trig => Some((i, t.effects)),
                AbilityKind::Activated(t) if activated => Some((i, t.effects)),
                _ => None,
            })
            .nth(if c.id == 38970 { 2 } else { 0 })
            .expect("printed ability");
        let o = g.object(src).unwrap();
        StackEntry::ability(src, A, p)
            .with_ability_index(i)
            .with_source_info(o.stable_id, o.name.to_string())
    } else {
        StackEntry::new(place(g, d, A, Zone::Stack), A)
    };
    if matches!(c.id, 21077 | 44674) {
        entry = entry.with_x(if c.id == 44674 { 2 } else { 0 })
    }
    if matches!(c.id, 61477 | 61479) {
        use ironsmith::events::{DamageEvent, DamageTarget, EventCause};
        let src = entry.object_id;
        entry = entry.with_triggering_event(ironsmith::TriggerEvent::new_with_provenance(
            DamageEvent::with_cause(
                src,
                DamageTarget::Player(B),
                5,
                true,
                EventCause::combat_damage(src),
            ),
            Default::default(),
        ));
    }
    g.push_to_stack(entry.with_targets(targets));
}
fn resolve(g: &mut GameState, dm: &mut Choices) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.turn.priority_player = Some(A);
    g.refresh_continuous_state().unwrap();
}
fn clarion(c: &Case) {
    let mut g = game();
    let mut choices = Choices::default();
    let n = if c.id == 11641 { 3 } else { 5 };
    let mut ids = vec![];
    for i in 0..n {
        let name = if i == 0 && matches!(c.id, 11636..=11638) {
            "Old"
        } else if i < 2 {
            "Angel"
        } else {
            "Plains"
        };
        let d = if i < 2 { body(name) } else { land(name) };
        let id = place(&mut g, &d, A, Zone::Battlefield);
        ids.push(id);
    }
    if c.id == 11636 {
        let s = g.new_object_id();
        g.effect_store.continuous_effects.add_effect(
            ContinuousEffect::new(
                s,
                A,
                EffectTarget::Specific(ids[0]),
                Modification::SetName("New".into()),
            )
            .until(Until::EndOfTurn),
        );
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.current_name(ids[0]).as_deref(), Some("New"));
    }
    if c.id == 11637 {
        assert!(g.set_face_down(ids[0]));
    }
    for _ in 0..4 {
        place(&mut g, &body("Angel"), A, Zone::Library);
        place(&mut g, &land("Plains"), A, Zone::Library);
    }
    if c.id == 11638 {
        place(&mut g, &spell("Old"), A, Zone::Library);
    } else {
        place(&mut g, &body("Old"), A, Zone::Library);
    }
    place(&mut g, &body("New"), A, Zone::Library);
    stage(&mut g, c, vec![]);
    assert!(choices.seen.is_empty());
    resolve(&mut g, &mut choices);
    let new: Vec<_> = g
        .battlefield
        .iter()
        .copied()
        .filter(|x| !ids.contains(x))
        .collect();
    assert!(new.iter().all(|&x| g.is_tapped(x)));
    let count = |n: &str| {
        new.iter()
            .filter(|&&x| g.object(x).unwrap().name == n)
            .count()
    };
    assert_eq!(
        count("Angel"),
        if (11636..=11638).contains(&c.id) {
            1
        } else {
            2
        }
    );
    assert_eq!(count("Plains"), n - 2);
    assert_eq!(count("New"), usize::from(c.id == 11636));
    assert_eq!(count("Old"), 0);
    assert!(
        g.player(A)
            .unwrap()
            .library
            .iter()
            .any(|&x| g.object(x).unwrap().name == "Old")
    );
    if c.id == 11642 {
        assert_eq!(
            g.turn_store
                .turn_history
                .event_kind_count(EventKind::SearchLibrary),
            1
        );
    }
}
fn three() -> GameState {
    let mut g = GameState::new(vec!["Alice".into(), "Bob".into(), "Charlie".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn piles(c: &Case) {
    let multi = matches!(c.id, 220 | 4193 | 14611 | 33548 | 56283 | 61479 | 61950);
    let other = if multi { C } else { B };
    let (split, pick) = match c.id {
        217 | 220 | 31583 => (None, other),
        14610..=14612 | 21077 | 33548 | 33549 | 38970 | 53897 | 53898 | 61949 | 61950 | 62578 => {
            (Some(A), other)
        }
        _ => (Some(other), A),
    };
    let n = match c.id {
        217 | 220 => 6,
        4192..=4194 | 38970 => 3,
        21077 => 1,
        24926 | 24928 | 53897 | 53898 | 56282..=56284 | 71317 | 71321 => 4,
        48936 => 10,
        61477 | 61479 => 2,
        _ => 5,
    };
    let mut g = if multi { three() } else { game() };
    let mut targets = if matches!(c.id, 4192..=4194 | 24926 | 24928 | 38970 | 48936) {
        vec![Target::Player(other)]
    } else {
        vec![]
    };
    if matches!(c.id, 61477 | 61479) {
        for st in [Subtype::Plains, Subtype::Forest] {
            let d = CardDefinitionBuilder::new(CardId::new(), "Site")
                .card_types(vec![CardType::Land])
                .subtypes(vec![st])
                .build();
            place(&mut g, &d, A, Zone::Battlefield);
        }
    }
    for i in 0..n {
        let d = body(&format!("Witness {i}"));
        if matches!(c.id, 7814 | 7818 | 61949 | 61950) {
            targets.push(Target::Object(place(&mut g, &d, A, Zone::Graveyard)))
        } else if c.id == 38970 {
            place(&mut g, &d, B, Zone::Battlefield);
        } else {
            place(&mut g, &d, A, Zone::Library);
        }
    }
    stage(&mut g, c, targets);
    for reverse in [false, true] {
        let mut outcomes = vec![];
        for second in [false, true] {
            let mut branch = g.clone();
            let mut dm = Choices {
                split,
                pick: Some(pick),
                player: multi.then_some(other),
                second,
                reverse,
                ..Default::default()
            };
            resolve(&mut branch, &mut dm);
            if multi && c.id != 4193 {
                assert!(dm.appointed, "controller chooses opponent");
            }
            assert!(dm.chosen, "choice of pile by {pick:?}");
            if split.is_some() {
                assert!(dm.divided, "division by {split:?}");
            }
            let p = branch.player(A).unwrap();
            let result = match c.id {
                7814 | 7818 => branch.battlefield.len(),
                38970 => branch.player(B).unwrap().graveyard.len(),
                48936 => branch.exile.len(),
                217 | 220 => p.graveyard.len() - 1,
                _ => {
                    let spell = usize::from(
                        !matches!(c.id,4192..=4194|14610..=14612|61477|61479|61497|61499|71317|71321),
                    );
                    assert_eq!(p.hand.len() + p.graveyard.len(), n + spell);
                    if matches!(c.id, 4194 | 14610 | 53897 | 56284) && p.hand.len() == n {
                        assert!(
                            p.hand
                                .iter()
                                .all(|&x| !branch.physical_card_viewable_by(x, B))
                        );
                    }
                    if matches!(c.id, 4193 | 56283) {
                        assert!(
                            !dm.viewed.contains(&B),
                            "uninvolved opponent looked at hidden cards"
                        );
                    }
                    p.hand.len()
                }
            };
            outcomes.push(result);
        }
        outcomes.sort_unstable();
        assert_eq!(
            outcomes,
            match c.id {
                217 | 220 => vec![2, 4],
                31583 => vec![2, 3],
                _ => vec![0, n],
            }
        );
    }
}
fn legal(g: &GameState, id: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g, B)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
}
fn naming(c: &Case) {
    let mut g = game();
    let basic = matches!(c.id, 2225 | 2228 | 67482);
    let mut dm = Choices {
        name: if basic { "Forest" } else { "Opt" },
        nonland: matches!(c.id, 8191 | 9206 | 67958),
        ..Default::default()
    };
    let ts = if matches!(c.id, 12827 | 16476 | 22482) {
        vec![]
    } else {
        vec![Target::Player(B)]
    };
    let mut test = None;
    match c.id {
        2225 | 2228 | 67482 => {
            for _ in 0..6 {
                place(&mut g, &land("Forest"), B, Zone::Library);
            }
            place(&mut g, &land("Island"), B, Zone::Library);
        }
        8191 | 9206 | 44674 | 67958 => {
            for _ in 0..2 {
                place(&mut g, &spell("Opt"), B, Zone::Hand);
            }
            if c.id == 67958 {
                test = Some(place(&mut g, &body("Opt"), B, Zone::Battlefield));
            }
        }
        12827 | 22482 => {
            place(&mut g, &body("Draw"), A, Zone::Library);
            test = Some(place(&mut g, &spell("Opt"), B, Zone::Hand));
            g.player_mut(B).unwrap().mana_pool.blue = 1;
        }
        16476 | 24772 => {
            place(
                &mut g,
                &spell("Opt"),
                if c.id == 16476 { A } else { B },
                Zone::Library,
            );
            for _ in 0..6 {
                place(&mut g, &body("Other"), A, Zone::Library);
            }
        }
        14842 => assert!(g.player(A).unwrap().hand.is_empty()),
        _ => unreachable!(),
    }
    stage(&mut g, c, ts);
    assert_eq!(dm.named, 0);
    if matches!(c.id, 12827 | 22482) {
        g.turn.priority_player = Some(B);
        assert!(legal(&g, test.unwrap()));
        g.turn.priority_player = Some(A);
    }
    resolve(&mut g, &mut dm);
    assert_eq!(dm.named, 1);
    let b = g.player(B).unwrap();
    match c.id {
        2225 | 2228 | 67482 => {
            assert_eq!(g.exile.len(), 4);
            assert!(
                g.exile
                    .iter()
                    .all(|&x| g.object(x).unwrap().name == "Forest")
            );
            assert_eq!(b.library.len(), 3);
        }
        8191 => {
            assert_eq!(b.hand.len(), 1);
            assert_eq!(b.graveyard.len(), 1);
        }
        9206 | 44674 => {
            assert!(b.hand.is_empty());
            assert_eq!(b.graveyard.len(), 2);
        }
        12827 | 22482 => {
            g.turn.priority_player = Some(B);
            assert!(!legal(&g, test.unwrap()));
        }
        14842 => assert_eq!(b.life, 20),
        16476 => {
            assert_eq!(g.exile.len(), 6);
            assert_eq!(g.object(g.player(A).unwrap().hand[0]).unwrap().name, "Opt");
        }
        24772 => {
            assert_eq!(b.graveyard.len(), 1);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        67958 => {
            assert!(g.battlefield.contains(&test.unwrap()));
            assert_eq!(b.life, 14);
        }
        _ => unreachable!(),
    }
}
fn search(c: &Case) {
    for skip in [true, false] {
        let mut g = game();
        let d = if c.id == 16322 {
            CardDefinitionBuilder::new(CardId::new(), "Witness")
                .card_types(vec![CardType::Enchantment, CardType::Creature])
                .subtypes(vec![Subtype::God])
                .power_toughness(PowerToughness::fixed(5, 5))
                .build()
        } else {
            body("Grizzly Bears")
        };
        let grave = place(&mut g, &d, B, Zone::Graveyard);
        let lib = place(&mut g, &d, B, Zone::Library);
        let hand = place(&mut g, &d, B, Zone::Hand);
        let t = match c.id {
            16322 => Target::Object(place(&mut g, &d, B, Zone::Battlefield)),
            30059 | 41572 => Target::Player(B),
            _ => Target::Object(grave),
        };
        stage(&mut g, c, vec![t]);
        let mut dm = Choices {
            name: "Grizzly Bears",
            skip,
            nonland: true,
            ..Default::default()
        };
        resolve(&mut g, &mut dm);
        assert_eq!(g.player(B).unwrap().library.contains(&lib), skip);
        assert_eq!(
            g.player(B).unwrap().hand.contains(&hand),
            skip || c.id == 30059
        );
        assert_eq!(
            g.player(B).unwrap().graveyard.contains(&grave),
            skip && !matches!(c.id, 22196 | 30059 | 37470)
        );
    }
}
fn matches_name(c: &Case) {
    match c.id {
        16030 | 40205 => {
            let mut g = game();
            let target = if c.id == 16030 {
                place(&mut g, &body("Match"), B, Zone::Battlefield)
            } else {
                creature(&mut g, "Match", 2, 2)
            };
            let mut d = body("Match");
            d.abilities.push(ironsmith::ability::hexproof());
            let other = place(&mut g, &d, B, Zone::Battlefield);
            let diff = place(&mut g, &body("Other"), B, Zone::Battlefield);
            let site = place(&mut g, &land("Match"), B, Zone::Battlefield);
            stage(&mut g, c, vec![Target::Object(target)]);
            resolve(&mut g, &mut Choices::default());
            assert!(!g.battlefield.contains(&other) && !g.battlefield.contains(&target));
            assert!(g.battlefield.contains(&diff));
            if c.id == 16030 {
                assert!(g.battlefield.contains(&site));
                assert_eq!(g.exile.len(), 2);
            } else {
                assert_eq!(g.player(B).unwrap().graveyard.len(), 2);
            }
        }
        41122 | 42971 | 42973 => {
            for gone in [false, true] {
                let mut g = game();
                let target = place(&mut g, &body("Match"), B, Zone::Battlefield);
                for _ in 0..7 {
                    place(&mut g, &land("Match"), A, Zone::Library);
                }
                stage(
                    &mut g,
                    c,
                    if c.id == 41122 {
                        vec![Target::Object(target)]
                    } else {
                        vec![]
                    },
                );
                if gone {
                    g.move_object_by_effect(target, Zone::Graveyard).unwrap();
                }
                resolve(&mut g, &mut Choices::default());
                assert_eq!(g.player(A).unwrap().library.len(), if gone { 7 } else { 6 });
                assert_eq!(g.battlefield.len(), if gone { 0 } else { 2 });
            }
        }
        59090 => {
            for third in ["Two", "Three"] {
                let mut g = game();
                for n in ["One", "Two", third] {
                    place(&mut g, &body(n), A, Zone::Library);
                }
                stage(&mut g, c, vec![]);
                resolve(&mut g, &mut Choices::default());
                assert_eq!(
                    g.player(A).unwrap().hand.len(),
                    usize::from(third == "Three")
                );
            }
        }
        67287 => {
            for unique in [false, true] {
                let mut g = game();
                for i in 0..7 {
                    place(
                        &mut g,
                        &land(&format!("Site {}", if unique { i } else { i % 5 })),
                        A,
                        Zone::Battlefield,
                    );
                }
                stage(&mut g, c, vec![]);
                resolve(&mut g, &mut Choices::default());
                assert!(g.battlefield.iter().any(|&x| g.current_has_subtype(
                    x,
                    if unique {
                        Subtype::Zombie
                    } else {
                        Subtype::Plant
                    }
                )));
            }
        }
        27709 => {
            let mut g = game();
            let mut ids = vec![];
            for types in [
                vec![CardType::Creature],
                vec![CardType::Kindred, CardType::Instant],
            ] {
                let d = CardDefinitionBuilder::new(CardId::new(), "Tribe")
                    .card_types(types)
                    .subtypes(vec![Subtype::Goblin])
                    .build();
                ids.push(place(&mut g, &d, A, Zone::Library));
            }
            let other = place(&mut g, &body("Other"), A, Zone::Library);
            stage(&mut g, c, vec![]);
            let mut dm = Choices::default();
            resolve(&mut g, &mut dm);
            assert!(ids.iter().all(|id| dm.seen.contains(id)));
            assert!(!dm.seen.contains(&other));
        }
        _ => unreachable!(),
    }
}
fn brilliant(c: &Case) {
    let mut base = game();
    for i in 0..5 {
        let d = if c.id == 8615 {
            CardDefinitionBuilder::new(CardId::new(), &format!("Free {i}"))
                .card_types(vec![CardType::Sorcery])
                .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Blue]]))
                .with_spell_effect(vec![Effect::gain_life(1)])
                .build()
        } else {
            land("Site")
        };
        place(&mut base, &d, A, Zone::Library);
    }
    stage(&mut base, c, vec![]);
    for used in [false, true] {
        let mut counts = vec![];
        for second in [false, true] {
            let mut g = base.clone();
            g.player_mut(A).unwrap().lands_played_this_turn = usize::from(used) as _;
            let mut dm = Choices {
                split: Some(B),
                plays: Some(if c.id == 8615 { 2 } else { usize::from(!used) }),
                pick: Some(A),
                second,
                ..Default::default()
            };
            resolve(&mut g, &mut dm);
            assert!(
                dm.divided && dm.chosen,
                "opponent separates, controller chooses"
            );
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            for &x in g.exile.iter() {
                assert!(g.physical_card_viewable_by(x, A) && g.physical_card_viewable_by(x, B));
            }
            if c.id == 8615 {
                counts.push(g.stack.len());
                assert_eq!(g.exile.len() + g.stack.len(), 5);
                assert!(g.stack.len() <= 2);
                assert_eq!(g.stack.len(), dm.cast_order.len());
                for expected in dm.cast_order.iter().rev() {
                    let e = g.stack.last().unwrap();
                    let id = e.object_id;
                    assert_eq!(g.object(id).unwrap().name.to_string(), *expected);
                    let life = g.player(A).unwrap().life;
                    resolve(&mut g, &mut Choices::default());
                    assert!(!g.stack.iter().any(|e| e.object_id == id));
                    assert_eq!(g.player(A).unwrap().life, life + 1);
                }
                assert!(g.stack.is_empty());
            } else {
                counts.push(g.battlefield.len());
                assert_eq!(g.exile.len() + g.battlefield.len(), 5);
            }
        }
        counts.sort_unstable();
        assert_eq!(
            counts,
            vec![0, if c.id == 8615 { 2 } else { usize::from(!used) }]
        );
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "clarion" => clarion(c),
        "brilliant" => brilliant(c),
        "piles" => piles(c),
        "naming" => naming(c),
        "search" => search(c),
        "match" => matches_name(c),
        _ => unreachable!(),
    }
}
