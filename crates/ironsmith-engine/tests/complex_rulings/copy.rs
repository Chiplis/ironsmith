//! Test copied characteristics via the real as-enters replacement or by
//! resolving the actual token spell. The donor has both copiable information
//! and independently observable state that must not travel with the copy.
use super::*;
use ironsmith::decision::SelectFirstDecisionMaker;
use ironsmith::decisions::context::{BooleanContext, SelectObjectsContext, SelectOptionsContext};
use ironsmith::object::{AttachmentTarget, ObjectKind};
use ironsmith::static_abilities::StaticAbilityId;
use ironsmith::{AbilityKind, DecisionMaker, StackEntry, Target};

struct Pick(ObjectId);
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        true
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(item) = c
            .options
            .iter()
            .find(|o| o.legal && o.object_id == Some(self.0))
        {
            return vec![item.index];
        }
        c.options
            .iter()
            .filter(|o| o.legal)
            .take(c.min)
            .map(|o| o.index)
            .collect()
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        assert!(c.candidates.iter().any(|o| o.legal && o.id == self.0));
        vec![self.0]
    }
}

fn compile(name: &str, block: &str) -> CardDefinition {
    ironsmith_compiler_runtime::compile_to_runtime_definition(name, block, false).unwrap()
}

fn enter(g: &mut GameState, def: &CardDefinition, donor: ObjectId) -> ObjectId {
    let hand = g.create_object_from_definition(def, A, Zone::Hand);
    if g.current_has_static_ability_id(donor, StaticAbilityId::Shroud) {
        assert!(!ironsmith::can_target_object(g, donor, hand, A).is_legal());
    }
    let stable = g.object(hand).unwrap().stable_id;
    let entry = g
        .move_object_with_etb_processing_with_dm(hand, Zone::Battlefield, &mut Pick(donor))
        .unwrap();
    assert!(!entry.pending && entry.programs.is_empty());
    let id = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(id).unwrap().zone, Zone::Battlefield);
    assert_eq!(g.object(id).unwrap().kind, ObjectKind::Card);
    assert_eq!(g.current_name(id), g.current_name(donor));
    id
}

fn resolve(g: &mut GameState, def: &CardDefinition, target: Target) {
    let spell = g.create_object_from_definition(def, A, Zone::Stack);
    let mut entry = StackEntry::new(spell, A);
    entry.targets = vec![target];
    g.push_to_stack(entry);
    ironsmith::game_loop::resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Donor {
    Modified,
    Token,
    Nested,
    EntersWith,
    Shroud,
}
use Donor::*;

fn scenario(ruling: usize, case: Donor, token_spell: bool) {
    let mut g = game();
    let def = card(ruling);
    let extra = match case {
        EntersWith => "\nThis creature enters with two +1/+1 counters on it.",
        Shroud => "\nShroud",
        _ => "",
    };
    let donor_def = compile(
        "Marsh Drake",
        &format!(
            "Mana cost: {{2}}{{U}}\nType: Creature — Drake\nPower/Toughness: 2/4\nFlying{extra}"
        ),
    );
    let mut donor = if case == Token {
        g.create_token_object_from_definition(&donor_def, A, Zone::Battlefield)
    } else {
        g.create_object_from_definition(&donor_def, A, Zone::Battlefield)
    };
    if case == Nested {
        // Remove the original. Only the intermediate copy can now be chosen.
        let intermediate = enter(
            &mut g,
            &compile(
                "Clone",
                "Mana cost: {3}{U}\nType: Creature — Shapeshifter\nPower/Toughness: 0/0\nYou may have this creature enter as a copy of any creature on the battlefield.",
            ),
            donor,
        );
        g.move_object_by_effect(donor, Zone::Exile).unwrap();
        donor = intermediate;
        assert_eq!(g.current_power(donor), Some(2));
    }
    if case == Shroud {
        assert!(g.current_has_static_ability_id(donor, StaticAbilityId::Shroud));
    }
    if case == Modified {
        resolve(
            &mut g,
            &compile(
                "Giant Growth",
                "Mana cost: {G}\nType: Instant\nTarget creature gets +3/+3 until end of turn.",
            ),
            Target::Object(donor),
        );
        assert_eq!(g.current_power(donor), Some(5));
        let aura = compile(
            "Giant Strength",
            "Mana cost: {R}{R}\nType: Enchantment — Aura\nEnchant creature\nEnchanted creature gets +2/+2.",
        );
        let id = g.create_object_from_definition(&aura, A, Zone::Battlefield);
        assert!(g.attach_object_to_target(id, AttachmentTarget::Object(donor)));
        assert_eq!(g.current_power(donor), Some(7));
    }
    g.tap(donor);
    g.add_counters(donor, CounterType::PlusOnePlusOne, 5);
    let modified_power = if case == Modified { 12 } else { 7 };
    assert_eq!(g.current_power(donor), Some(modified_power));
    assert!(g.is_tapped(donor));
    let copied = if token_spell {
        let target = if matches!(ruling, 11937 | 11939) {
            Target::Player(A)
        } else {
            Target::Object(donor)
        };
        let before = g.battlefield.iter().copied().collect::<Vec<_>>();
        resolve(&mut g, &def, target);
        let new = g
            .battlefield
            .iter()
            .copied()
            .filter(|id| !before.contains(id))
            .collect::<Vec<_>>();
        assert_eq!(new.len(), 1);
        assert_eq!(g.object(new[0]).unwrap().kind, ObjectKind::Token);
        new[0]
    } else {
        enter(&mut g, &def, donor)
    };
    assert_eq!(g.current_name(copied).as_deref(), Some("Marsh Drake"));
    assert!(g.current_has_static_ability_id(copied, StaticAbilityId::Flying));
    assert!(!g.is_tapped(copied));
    if case == Modified {
        assert_eq!(g.object(donor).unwrap().attachments.len(), 1);
        assert!(g.object(copied).unwrap().attachments.is_empty());
    }
    let counters = if case == EntersWith { 2 } else { 0 } + u32::from(ruling == 61178);
    assert_eq!(
        g.counter_count(copied, CounterType::PlusOnePlusOne),
        counters
    );
    assert_eq!(g.current_power(copied), Some(2 + counters as i32));
    assert_eq!(g.current_toughness(copied), Some(4 + counters as i32));
    assert_eq!(g.current_power(donor), Some(modified_power));
    if case == Shroud {
        assert!(g.current_has_static_ability_id(copied, StaticAbilityId::Shroud));
    }
    match ruling {
        48920 | 48921 | 48924 | 48926 => {
            assert!(!g.current_has_card_type(donor, CardType::Artifact));
            assert!(g.current_has_card_type(copied, CardType::Artifact));
        }
        15072 | 15075 | 15076 | 15081 => {
            assert!(!g.current_has_static_ability_id(donor, StaticAbilityId::Haste));
            assert!(g.current_has_static_ability_id(copied, StaticAbilityId::Haste));
            assert!(
                g.current_abilities(copied)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a.kind, AbilityKind::Triggered(_)))
            );
        }
        13258 | 13259 | 13265 | 48680 => {
            assert!(
                g.current_abilities(copied)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a.kind, AbilityKind::Triggered(_)))
            );
        }
        21764 | 21765 | 21768 | 21769 | 26813 | 41728 | 41730 | 41731 => {
            assert!(
                g.current_abilities(copied)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a.kind, AbilityKind::Activated(_)))
            );
        }
        _ => {}
    }
}

fn loyalty(ruling: usize, bonus: u32) {
    let mut g = game();
    let walker = CardDefinitionBuilder::new(CardId::new(), "Test walker")
        .card_types(vec![CardType::Planeswalker])
        .loyalty(4)
        .build();
    let original = g.create_object_from_definition(&walker, A, Zone::Battlefield);
    g.add_counters(original, CounterType::Loyalty, 3);
    assert_eq!(g.counter_count(original, CounterType::Loyalty), 7);
    let copy = enter(&mut g, &card(ruling), original);
    assert!(g.current_has_card_type(copy, CardType::Planeswalker));
    assert_eq!(g.counter_count(copy, CounterType::Loyalty), 4 + bonus);
    assert_eq!(g.counter_count(original, CounterType::Loyalty), 7);
}

#[test]
fn r11786() {
    loyalty(11786, 0)
}
#[test]
fn r61178() {
    loyalty(61178, 1);
    scenario(61178, EntersWith, false);
}

// Altered Ego
#[test]
fn r1874() {
    scenario(1874, Modified, false);
}

// Clone
#[test]
fn r11928() {
    scenario(11928, Modified, false);
}

// Clever Impersonator
#[test]
fn r11785() {
    scenario(11785, Modified, false);
}

// Copycrook
#[test]
fn r13259() {
    scenario(13259, Modified, false);
}

// Dack's Duplicate
#[test]
fn r15072() {
    scenario(15072, Modified, false);
}

// Evil Twin
#[test]
fn r21765() {
    scenario(21765, Modified, false);
}

// Gigantoplasm
#[test]
fn r26813() {
    scenario(26813, Modified, false);
}

// Mercurial Pretender
#[test]
fn r41730() {
    scenario(41730, Modified, false);
}

// Mirror Image
#[test]
fn r42542() {
    scenario(42542, Modified, false);
}

// Phyrexian Metamorph
#[test]
fn r48921() {
    scenario(48921, Modified, false);
}

// Vizier of Many Faces
#[test]
fn r73476() {
    scenario(73476, Modified, false);
}

// Cackling Counterpart
#[test]
fn r9230() {
    scenario(9230, Modified, true);
}

// Clone Legion
#[test]
fn r11937() {
    scenario(11937, Modified, true);
}

// Rite of Replication
#[test]
fn r54286() {
    scenario(54286, Modified, true);
}

// Stolen Identity
#[test]
fn r62846() {
    scenario(62846, Modified, true);
}

// Altered Ego
#[test]
fn r1878() {
    scenario(1878, Token, false);
}

// Clever Impersonator
#[test]
fn r11790() {
    scenario(11790, Token, false);
}

// Clone
#[test]
fn r11932() {
    scenario(11932, Token, false);
}

// Copycrook
#[test]
fn r13265() {
    scenario(13265, Token, false);
}

// Dack's Duplicate
#[test]
fn r15075() {
    scenario(15075, Token, false);
}

// Evil Twin
#[test]
fn r21768() {
    scenario(21768, Token, false);
}

// Mercurial Pretender
#[test]
fn r41728() {
    scenario(41728, Token, false);
}

// Mirror Image
#[test]
fn r42539() {
    scenario(42539, Token, false);
}

// Phyrexian Metamorph
#[test]
fn r48926() {
    scenario(48926, Token, false);
}

// Clone Legion
#[test]
fn r11939() {
    scenario(11939, Token, true);
}

// Rite of Replication
#[test]
fn r54284() {
    scenario(54284, Token, true);
}

// Altered Ego
#[test]
fn r1879() {
    scenario(1879, Nested, false);
}

// Clever Impersonator
#[test]
fn r11789() {
    scenario(11789, Nested, false);
}

// Clone
#[test]
fn r11933() {
    scenario(11933, Nested, false);
}

// Dack's Duplicate
#[test]
fn r15076() {
    scenario(15076, Nested, false);
}

// Evil Twin
#[test]
fn r21769() {
    scenario(21769, Nested, false);
}

// Mirror Image
#[test]
fn r42540() {
    scenario(42540, Nested, false);
}

// Phantasmal Image
#[test]
fn r48680() {
    scenario(48680, Nested, false);
}

// Phyrexian Metamorph
#[test]
fn r48924() {
    scenario(48924, Nested, false);
}

// Rite of Replication
#[test]
fn r54285() {
    scenario(54285, Nested, true);
}

// Spitting Image
#[test]
fn r61858() {
    scenario(61858, Nested, true);
}

// Stolen Identity
#[test]
fn r62844() {
    scenario(62844, Nested, true);
}

// Altered Ego
#[test]
fn r1875() {
    scenario(1875, EntersWith, false);
}

// Clone
#[test]
fn r11927() {
    scenario(11927, EntersWith, false);
}

// Clever Impersonator
#[test]
fn r11784() {
    scenario(11784, EntersWith, false);
}

// Copycrook
#[test]
fn r13258() {
    scenario(13258, EntersWith, false);
}

// Evil Twin
#[test]
fn r21764() {
    scenario(21764, EntersWith, false);
}

// Mirror Image
#[test]
fn r42537() {
    scenario(42537, EntersWith, false);
}

// Phyrexian Metamorph
#[test]
fn r48920() {
    scenario(48920, EntersWith, false);
}

// Clever Impersonator
#[test]
fn r11793() {
    scenario(11793, Shroud, false);
}

// Clone
#[test]
fn r11929() {
    scenario(11929, Shroud, false);
}

// Dack's Duplicate
#[test]
fn r15081() {
    scenario(15081, Shroud, false);
}

// Mercurial Pretender
#[test]
fn r41731() {
    scenario(41731, Shroud, false);
}
