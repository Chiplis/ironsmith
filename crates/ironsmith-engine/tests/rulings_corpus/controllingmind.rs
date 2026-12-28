//! Record decisions by seat to distinguish who chooses from who controls the spell.
use super::myriad::{act, fund};
use super::*;
use Target::{Object as O, Player as P};
use Zone::{Battlefield as BF, Hand, Library as Lib};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, Color, CombatState, DecisionMaker, LegalAction,
    ManaCost, ManaSymbol, StackEntry, Step, Target, TriggerEvent, TriggerQueue, Until,
    check_triggers,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, ColorsContext, NumberContext, SelectObjectsContext, SelectOptionsContext,
        TargetsContext, ViewCardsContext,
    },
    events::{DamageEvent, DamageTarget, EventCause},
    game_loop::{put_triggers_on_stack_with_dm, resolve_stack_entry_with},
    object::AttachmentTarget,
};
const C: PlayerId = PlayerId(2);
fn table() -> GameState {
    let mut g = GameState::new(vec!["Alice".into(), "Bob".into(), "Carol".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g.turn.turn_number = 3;
    g.turn.step = None;
    g
}
fn named(n: &str) -> CardDefinition {
    let r = n.to_ascii_lowercase().replace(' ', "-");
    subject(&json!({"route":r,"faces":[n]})).remove(0)
}
fn body() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .mana_cost(ManaCost::from_generic(2))
        .power_toughness(PowerToughness::fixed(2, 2))
        .build()
}
fn put(g: &mut GameState, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(&body(), p, z)
}
fn fill(g: &mut GameState, p: PlayerId, n: usize) {
    for _ in 0..n {
        put(g, p, Lib);
    }
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn refresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap()
}
fn pop(g: &mut GameState, d: &mut impl DecisionMaker) {
    resolve_stack_entry_with(g, d).unwrap().expect_complete();
    refresh(g);
}
fn spell(g: &mut GameState, c: &Case, ts: Vec<Target>) {
    let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(x, A).with_targets(ts))
}
fn legal(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| match a {
            LegalAction::CastSpell { spell_id, .. } => *spell_id == x,
            LegalAction::ActivateAbility { source, .. } => *source == x,
            _ => false,
        })
}
fn announce(g: &mut GameState, x: ObjectId, d: &mut impl DecisionMaker) {
    g.turn.priority_player = Some(A);
    refresh(g);
    let a = legal(g, x).expect("legal announcement");
    act(g, A, a, d).unwrap();
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.stack[0].controller, A);
}
fn start(g: &mut GameState, c: &Case, z: Zone) -> ObjectId {
    let x = g.create_object_from_definition(&c.def, A, z);
    if z == BF {
        g.remove_summoning_sickness(x);
    }
    x
}
#[derive(Default)]
struct Bid {
    players: Vec<PlayerId>,
    offers: Vec<Option<u32>>,
    amounts: Vec<u32>,
}
impl DecisionMaker for Bid {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.players.push(c.player);
        if let Some(n) = self.offers.remove(0) {
            self.amounts.push(n);
            assert!(c.can_accept);
            true
        } else {
            false
        }
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        let n = self.amounts.remove(0);
        assert!((c.min..=c.max).contains(&n));
        n
    }
}
fn auction(c: &Case) {
    for stop in [true, false] {
        let mut g = table();
        let x = put(&mut g, B, BF);
        for p in [A, B, C] {
            fill(&mut g, p, 4);
        }
        let creature = c.id == 32320;
        let mut d = Bid {
            players: vec![],
            amounts: if creature { vec![] } else { vec![1] },
            offers: if stop {
                vec![None, None]
            } else {
                vec![Some(2), None, Some(4), None, Some(21), None, None]
            },
        };
        spell(&mut g, c, if creature { vec![O(x)] } else { vec![] });
        pop(&mut g, &mut d);
        assert_eq!(
            d.players,
            if stop {
                vec![B, C]
            } else {
                vec![B, C, A, B, C, A, B]
            }
        );
        assert!(d.offers.is_empty() && d.amounts.is_empty());
        let winner = if stop { A } else { C };
        for p in [A, B, C] {
            let loss = if p != winner {
                0
            } else if stop {
                i32::from(!creature)
            } else {
                21
            };
            assert_eq!(life(&g, p), 20 - loss);
            assert_eq!(hand(&g, p), if !creature && p == winner { 4 } else { 0 });
        }
        assert_eq!(
            g.current_controller(x),
            Some(if creature { winner } else { B })
        );
    }
}
#[derive(Default)]
struct Choose {
    sacrifice_land: Option<ObjectId>,
    seat: Option<PlayerId>,
    asks: Vec<PlayerId>,
    targets: Vec<Target>,
    objects: Vec<ObjectId>,
    owners: Vec<PlayerId>,
    flags: Vec<PlayerId>,
    mode: Option<usize>,
    colors: usize,
    numbers: usize,
    secret: bool,
    selected: Vec<PlayerId>,
    key: Option<&'static str>,
    accept: bool,
}
impl DecisionMaker for Choose {
    fn decide_mana_payment(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::ManaPaymentContext,
    ) -> ironsmith::mana_payment::ManaPaymentResponse {
        if let Some(source) = self.sacrifice_land.take() {
            assert_eq!(g.controlling_player_for(c.player), A);
            return ironsmith::mana_payment::ManaPaymentResponse::Activate {
                source,
                ability_index: 1,
            };
        }
        First.decide_mana_payment(g, c)
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if c.description.eq_ignore_ascii_case("Choose a color") {
            assert_eq!(c.player, A);
            let labels = c
                .options
                .iter()
                .filter(|o| o.legal)
                .map(|o| o.description.to_ascii_lowercase())
                .collect::<Vec<_>>();
            assert_eq!(labels.len(), 5);
            for color in ["white", "blue", "black", "red", "green"] {
                assert!(labels.iter().any(|x| x == color));
            }
            self.colors += 1;
            return vec![
                c.options
                    .iter()
                    .find(|o| o.description.eq_ignore_ascii_case("Blue"))
                    .unwrap()
                    .index,
            ];
        }
        if self.key == Some("pitch") {
            if let Some(o) = c.options.iter().find(|o| {
                o.legal
                    && ["alternative", "return", "instead"]
                        .iter()
                        .any(|k| o.description.to_ascii_lowercase().contains(*k))
            }) {
                return vec![o.index];
            }
        }
        if self.key == Some("mara") && self.mode.is_none() {
            self.flags.push(c.player);
            if let Some(o) = c.options.iter().find(|o| {
                o.legal
                    && ["decline", "don't", "skip", "pass"]
                        .iter()
                        .any(|k| o.description.to_ascii_lowercase().contains(*k))
                        == !self.accept
            }) {
                return vec![o.index];
            }
            if !self.accept && c.min == 0 {
                return vec![];
            }
        }
        if let Some(p) = self.seat {
            if !c.player_choices.is_empty() {
                assert_eq!(c.player, A);
                self.selected.push(p);
                return vec![c.player_choices.iter().position(|&x| x == p).unwrap()];
            }
            if let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.description == g.player(p).unwrap().name.to_string())
            {
                assert_eq!(c.player, A);
                self.selected.push(p);
                return vec![o.index];
            }
        }
        if let Some(mode) = self.mode {
            if c.description == "Choose a mode"
                || c.options
                    .iter()
                    .any(|o| o.description.to_lowercase().contains("destroy"))
            {
                assert_eq!(c.player, B);
                self.mode = None;
                assert!(c.options.iter().any(|o| o.index == mode && o.legal));
                return vec![mode];
            }
        }
        if self.key == Some("draw") && c.player == B {
            assert!(
                !c.options
                    .iter()
                    .any(|o| o.legal && o.description.to_lowercase().starts_with("sacrifice")),
                "offered sacrifice without a creature"
            );
        }
        if let Some(key) = self.key {
            if let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.description.to_lowercase().contains(key))
            {
                self.flags.push(c.player);
                return vec![o.index];
            }
        }
        First.decide_options(g, c)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.flags.push(c.player);
        self.accept && c.can_accept
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        self.asks.push(c.player);
        let t = self.targets.remove(0);
        assert!(
            c.requirements[0].legal_targets.contains(&t),
            "target missing for {:?}",
            c.player
        );
        vec![t]
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.owners.push(g.controlling_player_for(c.player));
        if self.key == Some("mara") && c.min == 0 {
            self.flags.push(c.player);
            if !self.accept {
                return vec![];
            }
        }
        assert!(self.owners.len() < 12);
        if self.secret {
            assert_eq!(g.battlefield.len(), 4)
        }
        if let Some(i) = self
            .objects
            .iter()
            .position(|id| c.candidates.iter().any(|o| o.legal && o.id == *id))
        {
            return vec![self.objects.remove(i)];
        }
        First.decide_objects(g, c)
    }
    fn view_cards(&mut self, _: &GameState, _: PlayerId, cards: &[ObjectId], c: &ViewCardsContext) {
        if self.secret && c.public && !cards.is_empty() {
            assert_eq!(self.owners.len(), 4, "premature disclosure")
        }
    }
    fn decide_colors(&mut self, _: &GameState, c: &ColorsContext) -> Vec<Color> {
        assert_eq!(c.player, A);
        assert_eq!(c.count, 1);
        if let Some(cs) = &c.available_colors {
            assert_eq!(cs.len(), 5);
            for x in [
                Color::White,
                Color::Blue,
                Color::Black,
                Color::Red,
                Color::Green,
            ] {
                assert!(cs.contains(&x));
            }
        }
        self.colors += 1;
        vec![Color::Blue]
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        if self.key == Some("lore") {
            assert_eq!(c.player, B);
            assert_eq!((c.min, c.max), (0, 3));
            return 1;
        }
        assert_eq!(c.player, A);
        assert_eq!(c.min, 1);
        self.numbers += 1;
        1
    }
}
fn void(c: &Case) {
    for same in [false, true] {
        let mut g = game();
        let a = put(&mut g, A, BF);
        let b = put(&mut g, B, BF);
        let aa = put(&mut g, A, BF);
        let bb = put(&mut g, B, BF);
        g.add_counters(a, CounterType::Shield, 1).unwrap();
        let mut d = Choose {
            secret: true,
            objects: if same {
                vec![a, b, b, a]
            } else {
                vec![a, b, bb, aa]
            },
            ..Default::default()
        };
        spell(&mut g, c, vec![]);
        pop(&mut g, &mut d);
        // Choice order is immaterial while all choices remain secret.
        assert_eq!(d.owners.len(), 4);
        for p in [A, B] {
            assert_eq!(d.owners.iter().filter(|&&x| x == p).count(), 2);
        }
        assert!(d.objects.is_empty());
        assert!(g.battlefield.contains(&a));
        assert_eq!(g.counter_count(a, CounterType::Shield), 0);
        assert!(!g.battlefield.contains(&b));
        assert_eq!(g.battlefield.contains(&aa), same);
        assert_eq!(g.battlefield.contains(&bb), same);
    }
}
fn delegated(c: &Case) {
    if c.id == 22886 {
        for mode in [0, 1] {
            let mut g = game();
            fill(&mut g, A, 3);
            fill(&mut g, B, 3);
            let x = put(&mut g, B, BF);
            put(&mut g, B, BF);
            let s = start(&mut g, c, Hand);
            fund(&mut g, "2bb");
            let mut d = Choose {
                mode: Some(mode),
                targets: vec![O(x)],
                key: Some("lore"),
                ..Default::default()
            };
            announce(&mut g, s, &mut d);
            assert_eq!(d.mode, None);
            assert_eq!(d.asks, if mode == 0 { vec![] } else { vec![A] });
            pop(&mut g, &mut d);
            assert_eq!(g.battlefield.contains(&x), mode == 0);
            assert_eq!(hand(&g, A), if mode == 0 { 3 } else { 0 });
        }
        return;
    }
    let mut g = table();
    let nova = matches!(c.id, 45825 | 45827);
    let evangelize = matches!(c.id, 21665 | 21666);
    let witches = c.id == 14588;
    let s = start(&mut g, c, if evangelize { Hand } else { BF });
    if nova {
        fund(&mut g, "3");
        assert!(legal(&g, s).is_none(), "no creature");
    }
    if evangelize {
        fund(&mut g, "4w")
    }
    let a = put(&mut g, A, BF);
    if evangelize || c.name == "Preacher" {
        assert!(legal(&g, s).is_none(), "only own creatures are present");
    }
    let b = put(&mut g, B, BF);
    let x = put(&mut g, C, BF);
    put(&mut g, C, BF);
    for seat in if nova { vec![C, B] } else { vec![C] } {
        if seat == B {
            g.untap(s);
            fund(&mut g, "3");
        }
        let y = if nova { a } else { x };
        let targets = if witches {
            vec![P(B), O(y)]
        } else {
            vec![O(y)]
        };
        let mut d = Choose {
            seat: Some(seat),
            targets: targets.clone(),
            ..Default::default()
        };
        announce(&mut g, s, &mut d);
        assert_eq!(d.selected, [seat]);
        assert_eq!(d.asks, if witches { vec![A, seat] } else { vec![seat] });
        assert_eq!(g.stack[0].targets, targets);
        if nova {
            g.stack.pop();
            continue;
        }
        if matches!(c.id, 21665 | 49858) {
            let mut h = g.clone();
            let source = h.new_object_id();
            h.effect_store.continuous_effects.add_effect(
                ContinuousEffect::new(
                    source,
                    A,
                    EffectTarget::Specific(x),
                    Modification::ChangeController(B),
                )
                .until(Until::Forever),
            );
            refresh(&mut h);
            assert_eq!(h.current_controller(x), Some(B));
            pop(&mut h, &mut First);
            assert_eq!(
                h.current_controller(x),
                Some(B),
                "must still be controlled by chosen opponent"
            );
        }
        if c.id == 49860 {
            let mut h = g.clone();
            assert!(h.is_tapped(s));
            // Resolve an actual untap instruction so the interruption is
            // observable to durations while the original ability is pending.
            let helper = h.new_object_id();
            h.push_to_stack(StackEntry::ability(helper, A, vec![
                ironsmith::Effect::untap(ironsmith::target::ChooseSpec::SpecificObject(s)),
            ]));
            pop(&mut h, &mut First);
            assert!(!h.is_tapped(s));
            h.tap(s);
            assert!(h.is_tapped(s));
            pop(&mut h, &mut First);
            assert_eq!(h.current_controller(x), Some(C));
        }
        pop(&mut g, &mut d);
        assert_eq!(g.current_controller(b), Some(B));
        if witches {
            assert_eq!(life(&g, B), 19);
            assert_eq!(g.damage_on(x), 1)
        } else {
            assert_eq!(g.current_controller(x), Some(A));
        }
    }
}
fn attack(c: &Case) {
    let mut g = table();
    let s = start(&mut g, c, BF);
    let mut q = TriggerQueue::new();
    let curse = c.id == 14727;
    let mut body = body();
    if curse {
        body.abilities.push(ironsmith::ability::hexproof());
    }
    let x = g.create_object_from_definition(&body, if curse { A } else { C }, BF);
    put(&mut g, C, BF);
    if matches!(c.id, 6642 | 6643) {
        let e = TriggerEvent::new_with_provenance(
            DamageEvent::with_cause(
                s,
                DamageTarget::Player(B),
                3,
                true,
                EventCause::combat_damage(s),
            ),
            Default::default(),
        );
        q.entries.extend(check_triggers(&g, &e));
        if c.id == 6643 {
            assert!(g.concede_game(B).unwrap());
        }
    } else {
        let y = if curse {
            assert!(g.attach_object_to_target(s, AttachmentTarget::Player(C)));
            g.turn.active_player = B;
            g.turn.priority_player = Some(B);
            put(&mut g, B, BF)
        } else {
            s
        };
        g.remove_summoning_sickness(y);
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        refresh(&mut g);
        let mut combat = CombatState::default();
        ironsmith::apply_attacker_declarations(
            &mut g,
            &mut combat,
            &mut q,
            &[AttackerDeclaration {
                creature: y,
                target: AttackTarget::Player(if curse { C } else { B }),
            }],
        )
        .unwrap();
        g.combat = Some(combat);
    }
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), 1);
    let mut d = Choose {
        targets: vec![O(x)],
        accept: true,
        ..Default::default()
    };
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut d).unwrap();
    assert_eq!(d.asks, [if c.id == 6643 { C } else { B }]);
    assert_eq!(g.stack[0].controller, A);
    assert_eq!(g.stack[0].targets, [O(x)]);
    pop(&mut g, &mut d);
    match c.id {
        21219 => assert_eq!(g.counter_count(x, CounterType::PlusOnePlusOne), 1),
        14727 => assert!(g.is_tapped(x)),
        _ => assert!(!g.battlefield.contains(&x)),
    }
}
fn mask(g: &mut GameState) {
    g.create_object_from_definition(&named("Leyline of Sanctity"), B, BF);
    refresh(g)
}
fn reveal(c: &Case) {
    let tome = c.id > 60000;
    for n in 1..=3 {
        let mut g = game();
        let s = start(&mut g, c, BF);
        fund(&mut g, if tome { "5" } else { "3" });
        if tome {
            let mut h = g.clone();
            mask(&mut h);
            assert!(legal(&h, s).is_none());
        }
        fill(&mut g, A, n - 1);
        let top = put(&mut g, A, Lib);
        let stable = g.object(top).unwrap().stable_id;
        if !tome {
            for _ in 0..n {
                g.create_object_from_definition(&named("Counterspell"), B, Hand);
            }
        }
        let mut d = Choose {
            targets: vec![P(B)],
            objects: vec![top],
            ..Default::default()
        };
        announce(&mut g, s, &mut d);
        assert_eq!(g.stack[0].targets, [P(B)]);
        assert_eq!((d.colors, d.numbers, d.owners.len()), (0, 0, 0));
        pop(&mut g, &mut d);
        if tome {
            if n > 1 {
                assert_eq!(d.owners, [B]);
            }
            assert!(
                g.player(A)
                    .unwrap()
                    .graveyard
                    .contains(&g.find_object_by_stable_id(stable).unwrap())
            );
            assert_eq!(hand(&g, A), n - 1);
            assert_eq!(
                g.player(A).unwrap().attempted_draw_from_empty_library,
                n < 3
            );
        } else {
            assert_eq!((d.colors, d.numbers), (1, 1));
            assert_eq!(hand(&g, A), usize::from(n == 1));
        }
    }
}
fn offers(c: &Case) {
    if c.id == 20906 {
        for mode in [0, 1] {
            for accept in [false, true] {
                let mut g = game();
                fill(&mut g, B, 5);
                spell(&mut g, c, vec![]);
                let mut d = Choose {
                    mode: Some(mode),
                    key: Some("mara"),
                    accept,
                    ..Default::default()
                };
                pop(&mut g, &mut d);
                assert_eq!(d.mode, None);
                assert_eq!(
                    g.player(B).unwrap().library.len(),
                    if mode == 0 { 4 } else { 1 }
                );
                assert_eq!(life(&g, B), if mode == 0 { 20 } else { 12 });
                assert_eq!(
                    g.stack.len(),
                    usize::from(mode == 0 && accept),
                    "mode {mode} accept {accept} decisions {:?}",
                    d.flags
                );
                if mode == 0 && accept {
                    assert_eq!(g.stack[0].controller, A);
                }
                assert!(d.flags.iter().all(|&p| p == A));
            }
        }
        return;
    }
    let torment = matches!(c.id, 32890 | 32891);
    for branch in 0..3 {
        let mut g = game();
        let s = start(&mut g, c, BF);
        fill(&mut g, A, 2);
        let permanent = if torment && branch == 0 {
            None
        } else {
            Some(put(&mut g, B, BF))
        };
        let card = put(&mut g, B, Hand);
        let mut d = Choose {
            targets: vec![P(B)],
            accept: branch != 0,
            key: Some(match branch {
                0 if torment => "draw",
                0 => "lose",
                1 => "sacrifice",
                _ if torment => "pay",
                _ => "discard",
            }),
            ..Default::default()
        };
        if branch == 1 {
            d.objects.push(permanent.unwrap());
        } else if branch == 2 && !torment {
            d.objects.push(card);
        }
        if torment {
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
            if c.id == 32890 && branch == 0 {
                mask(&mut g)
            }
            let mut q = TriggerQueue::new();
            ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
            q.entries.retain(|e| e.source == s);
            assert_eq!(q.entries.len(), 1);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut d).unwrap();
            if c.id == 32890 && branch == 0 {
                assert!(g.stack.is_empty());
                assert_eq!(hand(&g, A), 0);
                continue;
            }
            assert_eq!(g.stack[0].targets, [P(B)]);
            if c.id == 32890 && branch == 1 {
                mask(&mut g);
                pop(&mut g, &mut d);
                assert_eq!(hand(&g, A), 0);
                assert!(g.battlefield.contains(&permanent.unwrap()));
                continue;
            }
        } else {
            if c.id == 62432 {
                g.gain_life(A, 1);
            }
            let (i, p) = g
                .current_abilities(s)
                .unwrap()
                .into_iter()
                .enumerate()
                .filter_map(|(i, a)| match a.kind {
                    AbilityKind::Triggered(t) => Some((i, t.effects)),
                    _ => None,
                })
                .last()
                .unwrap();
            let o = g.object(s).unwrap();
            let e = StackEntry::ability(s, A, p)
                .with_ability_index(i)
                .with_source_info(o.stable_id, o.name.to_string())
                .with_targets(vec![P(B)]);
            g.push_to_stack(e);
        }
        pop(&mut g, &mut d);
        assert!(d.flags.iter().chain(&d.owners).all(|&p| p == B));
        assert_eq!(hand(&g, A), usize::from(torment && branch == 0));
        assert_eq!(hand(&g, B), usize::from(torment || branch != 2));
        if let Some(id) = permanent {
            assert_eq!(g.battlefield.contains(&id), branch != 1);
        }
        assert_eq!(
            life(&g, B),
            if (torment && branch == 2) || (!torment && branch == 0) {
                17
            } else {
                20
            }
        );
    }
}
fn command(c: &Case) {
    let mut g = game();
    g.next_turn();
    g.turn.active_player = B;
    g.turn.priority_player = Some(B);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    let mut d = Choose {
        accept: true,
        ..Default::default()
    };
    let def = match c.id {
        75913 => {
            d.sacrifice_land = Some(g.create_object_from_definition(&named("Crystal Vein"), B, BF));
            body()
        }
        75915 => {
            d.key = Some("pitch");
            for _ in 0..2 {
                g.create_object_from_definition(&named("Island"), B, BF);
            }
            fill(&mut g, B, 2);
            named("Gush")
        }
        _ => {
            let mana = &mut g.player_mut(B).unwrap().mana_pool;
            mana.add(ManaSymbol::Blue, 1);
            mana.add(ManaSymbol::Colorless, 2);
            let x = g.create_object_from_definition(&named("Sol Ring"), B, Lib);
            g.create_object_from_definition(&named("Ornithopter"), B, Lib);
            d.objects.push(x);
            named("Fabricate")
        }
    };
    let id = g.create_object_from_definition(&def, B, Hand);
    let stable = g.object(id).unwrap().stable_id;
    d.objects.insert(0, id);
    refresh(&mut g);
    spell(&mut g, c, vec![P(B)]);
    pop(&mut g, &mut d);
    assert_eq!(g.controlling_player_for(B), B);
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.stack[0].controller, B);
    assert_eq!(
        g.stack[0].object_id,
        g.find_object_by_stable_id(stable).unwrap()
    );
    if c.id == 75913 {
        assert!(g.battlefield.is_empty());
        assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
    }
    if c.id == 75915 {
        assert!(g.battlefield.is_empty());
        assert_eq!(hand(&g, B), 2);
    }
    d.owners.clear();
    pop(&mut g, &mut d);
    assert_eq!(g.controlling_player_for(B), B);
    match c.id {
        75913 => assert_eq!(g.battlefield.len(), 1),
        75915 => assert_eq!(hand(&g, B), 4),
        _ => {
            assert_eq!(d.owners, [A]);
            assert_eq!(hand(&g, B), 1);
            assert_eq!(
                g.object(g.player(B).unwrap().hand[0]).unwrap().name,
                "Sol Ring"
            );
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "auction" => auction(c),
        "void" => void(c),
        "delegated" => delegated(c),
        "attack" => attack(c),
        "reveal" => reveal(c),
        "offers" => offers(c),
        "command" => command(c),
        _ => unreachable!(),
    }
}
