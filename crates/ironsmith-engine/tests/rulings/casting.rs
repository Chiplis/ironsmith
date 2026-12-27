//! Cast triggers resolve before their cause and survive countering that spell.
//! Exercise priority, trigger collection, and resolution for each compiled card.
use super::*;
use CardType::{Artifact, Creature, Enchantment, Instant};
use ironsmith::decision::{GameProgress, SelectFirstDecisionMaker};
use ironsmith::game_loop::{
    apply_decision_context_with_dm, apply_priority_response_with_dm, put_triggers_on_stack,
    resolve_stack_entry, try_drain_pending_trigger_events,
};
use ironsmith::{
    ChooseSpec, Effect, LegalAction, ManaCost, PriorityLoopState, PriorityResponse, StackEntry,
    TriggerQueue,
};

enum Outcome {
    Token,
    Draw,
    LifeLost(i32),
    Power(i32),
    PlusCounter,
    MinusCounter,
}
use Outcome::*;

impl Outcome {
    fn measure(&self, g: &GameState, source: ObjectId) -> i32 {
        match self {
            Token => g
                .battlefield
                .iter()
                .filter(|&&id| {
                    let obj = g.object(id).unwrap();
                    g.current_controller(id) == Some(A) && obj.kind == ironsmith::ObjectKind::Token
                })
                .count() as i32,
            Draw => g.player(A).unwrap().hand.len() as i32,
            LifeLost(_) => -g.player(B).unwrap().life,
            Power(_) => g.calculated_power(source).unwrap(),
            PlusCounter => g.counter_count(source, CounterType::PlusOnePlusOne) as i32,
            MinusCounter => g.counter_count(source, CounterType::MinusOneMinusOne) as i32,
        }
    }
}

// A free, untargeted spell keeps payment and targeting unrelated to the ruling.
fn cast(g: &mut GameState, caster: PlayerId, ty: CardType) -> ObjectId {
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Triggering spell")
        .card_types(vec![ty])
        .mana_cost(ManaCost::new());
    if ty == Creature {
        b = b.power_toughness(PowerToughness::fixed(2, 2));
    }
    if ty == Instant {
        b = b.with_spell_effect(vec![Effect::gain_life(5)]);
    }
    let id = g.create_object_from_definition(&b.build(), caster, Zone::Hand);
    let stable = g.object(id).unwrap().stable_id;
    let action = ironsmith::compute_legal_actions(g, caster)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a, LegalAction::CastSpell { spell_id, .. } if *spell_id == id))
        .expect("test spell can be cast");
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut queue = TriggerQueue::new();
    let dm = &mut SelectFirstDecisionMaker;
    let mut progress = apply_priority_response_with_dm(
        g,
        &mut queue,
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
            panic!("cast did not complete")
        };
        progress = apply_decision_context_with_dm(g, &mut queue, &mut state, &ctx, dm).unwrap();
    }
    assert!(state.pending_cast.is_none() && state.pending_method_selection.is_none());
    try_drain_pending_trigger_events(g, &mut queue).unwrap();
    put_triggers_on_stack(g, &mut queue).unwrap();
    g.find_object_by_stable_id(stable).unwrap()
}

fn verify(id: usize, caster: PlayerId, ty: CardType, outcome: Outcome) {
    let def = card(id);
    for counter in [false, true] {
        let mut g = game();
        g.turn.active_player = caster;
        g.turn.priority_player = Some(caster);
        let source = g.create_object_from_definition(&def, A, Zone::Battlefield);
        let support = CardDefinitionBuilder::new(CardId::new(), "Countering artifact")
            .card_types(vec![Artifact])
            .build();
        let responder = g.create_object_from_definition(&support, B, Zone::Battlefield);
        g.create_object_from_definition(&support, A, Zone::Library);
        let before = outcome.measure(&g, source);
        let spell = cast(&mut g, caster, ty);
        assert_eq!(g.stack.len(), 2, "exactly one cast trigger expected");
        assert_eq!(g.stack[0].object_id, spell);
        assert!(!g.stack[0].is_ability);
        assert!(g.stack[1].is_ability);
        assert_eq!(g.stack[1].object_id, source);
        assert_eq!(
            outcome.measure(&g, source),
            before,
            "trigger resolved during casting"
        );
        if counter {
            // Use an ability, so the response cannot itself cause a cast trigger.
            g.push_to_stack(StackEntry::ability(
                responder,
                B,
                vec![Effect::counter(ChooseSpec::SpecificObject(spell))],
            ));
            resolve_stack_entry(&mut g).unwrap();
            assert_eq!(g.player(caster).unwrap().graveyard.len(), 1);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].object_id, source);
            assert_eq!(outcome.measure(&g, source), before);
        }
        resolve_stack_entry(&mut g).unwrap();
        let expected = match outcome {
            LifeLost(n) | Power(n) => n,
            _ => 1,
        };
        assert_eq!(
            outcome.measure(&g, source) - before,
            expected,
            "countered={counter}"
        );
        match id {
            7837 | 47909 => assert_eq!(g.player(A).unwrap().life, 21),
            35861 => assert_eq!(g.player(A).unwrap().life, 22),
            _ => assert_eq!(g.player(A).unwrap().life, 20),
        }
        if counter {
            assert!(g.stack.is_empty());
        } else {
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].object_id, spell);
            assert_eq!(g.object(spell).unwrap().zone, Zone::Stack);
        }
    }
}

// Abbot of Keral Keep
#[test]
fn r79() {
    verify(79, A, Instant, Power(1));
}

// Academy Instructor
#[test]
fn r336() {
    verify(336, A, Instant, Token);
}

// Adeliz, the Cinder Wind
#[test]
fn r543() {
    verify(543, A, Instant, Power(1));
}

// Alela, Artful Provocateur
#[test]
fn r1534() {
    verify(1534, A, Artifact, Token);
}

// Ammit Eternal
#[test]
fn r1999() {
    verify(1999, B, Instant, MinusCounter);
}

// Animar, Soul of Elements
#[test]
fn r2454() {
    verify(2454, A, Creature, PlusCounter);
}

// April O'Neil, Human Element
#[test]
fn r2732() {
    verify(2732, A, Instant, Token);
}

// Arasta of the Endless Web
#[test]
fn r2840() {
    verify(2840, B, Instant, Token);
}

// Archmage of Runes
#[test]
fn r3210() {
    verify(3210, A, Instant, Draw);
}

// Argothian Enchantress
#[test]
fn r3414() {
    verify(3414, A, Enchantment, Draw);
}

// Aven Wind Mage
#[test]
fn r4575() {
    verify(4575, A, Instant, Power(1));
}

// Balmor, Battlemage Captain
#[test]
fn r5033() {
    verify(5033, A, Instant, Power(1));
}

// Black Waltz No. 3
#[test]
fn r6543() {
    verify(6543, A, Instant, LifeLost(2));
}

// Bontu's Monument
#[test]
fn r7837() {
    verify(7837, A, Creature, LifeLost(1));
}

// Captain Jean-Luc Picard
#[test]
fn r9725() {
    verify(9725, A, Creature, Token);
}

// Cetacean Ops
#[test]
fn r10551() {
    verify(10551, A, Instant, PlusCounter);
}

// Cindervines
#[test]
fn r11455() {
    verify(11455, B, Instant, LifeLost(1));
}

// Coruscation Mage
#[test]
fn r13442() {
    verify(13442, A, Instant, LifeLost(1));
}

// Deeproot Champion
#[test]
fn r16165() {
    verify(16165, A, Instant, PlusCounter);
}

// Dragonlair Spider
#[test]
fn r18215() {
    verify(18215, B, Instant, Token);
}

// Efficient Construction
#[test]
fn r19544() {
    verify(19544, A, Artifact, Token);
}

// Electrostatic Field
#[test]
fn r19809() {
    verify(19809, A, Instant, LifeLost(1));
}

// Electrostatic Infantry
#[test]
fn r19811() {
    verify(19811, A, Instant, PlusCounter);
}

// Elena, Turk Recruit
#[test]
fn r19875() {
    verify(19875, A, Artifact, PlusCounter);
}

// Enchantress's Presence
#[test]
fn r20649() {
    verify(20649, A, Enchantment, Draw);
}

// Erebor Flamesmith
#[test]
fn r21144() {
    verify(21144, A, Instant, LifeLost(1));
}

// Estinien Varlineau
#[test]
fn r21442() {
    verify(21442, A, Instant, PlusCounter);
}

// Fiery Inscription
#[test]
fn r23593() {
    verify(23593, A, Instant, LifeLost(2));
}

// Fire Urchin
#[test]
fn r23882() {
    verify(23882, A, Instant, Power(1));
}

// Firebrand Archer
#[test]
fn r23922() {
    verify(23922, A, Instant, LifeLost(1));
}

// Firespitter Whelp
#[test]
fn r24000() {
    verify(24000, A, Instant, LifeLost(1));
}

// Ghitu Amplifier
#[test]
fn r26449() {
    verify(26449, A, Instant, Power(2));
}

// God-Eternal Oketra
#[test]
fn r27797() {
    verify(27797, A, Creature, Token);
}

// Guttersnipe
#[test]
fn r29411() {
    verify(29411, A, Instant, LifeLost(2));
}

// Hermes, Overseer of Elpis
#[test]
fn r30718() {
    verify(30718, A, Instant, Token);
}

// Kambal, Consul of Allocation
#[test]
fn r35861() {
    verify(35861, B, Instant, LifeLost(2));
}

// Kiln Fiend
#[test]
fn r36765() {
    verify(36765, A, Instant, Power(3));
}

// Lieutenant Commander Data
#[test]
fn r38696() {
    verify(38696, A, Instant, PlusCounter);
}

// Managorger Hydra
#[test]
fn r40644() {
    verify(40644, A, Instant, PlusCounter);
}

// Murmuring Mystic
#[test]
fn r43993() {
    verify(43993, A, Instant, Token);
}

// Papalymo Totolymo
#[test]
fn r47909() {
    verify(47909, A, Instant, LifeLost(1));
}

// Pyre Hound
#[test]
fn r50926() {
    verify(50926, A, Instant, PlusCounter);
}

// Rite of the Dragoncaller
#[test]
fn r54293() {
    verify(54293, A, Instant, Token);
}

// Rona, Sheoldred's Faithful
#[test]
fn r54785() {
    verify(54785, A, Instant, LifeLost(1));
}

// Sai, Master Thopterist
#[test]
fn r55693() {
    verify(55693, A, Artifact, Token);
}

// Sam Kirk, Xenoanthropologist
#[test]
fn r55812() {
    verify(55812, B, Creature, Token);
}

// Satyr Enchanter
#[test]
fn r56252() {
    verify(56252, A, Enchantment, Draw);
}

// Sky Theater Strix
#[test]
fn r59752() {
    verify(59752, A, Instant, Power(1));
}

// Soulblade Djinn
#[test]
fn r61024() {
    verify(61024, A, Instant, Power(1));
}

// Steelburr Champion
#[test]
fn r62631() {
    verify(62631, B, Instant, PlusCounter);
}
