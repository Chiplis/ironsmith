//! Optional expert lines for high-value sequences missed by the generic scorer.
//! Only known sources and the actual legal card menu are eligible.
use crate::{Agent, GameState, PlayerId, Seat, Zone, cards};
use ironsmith::{
    ObjectId,
    decision::LegalAction,
    decisions::context::{SelectObjectsContext, TargetsContext},
    game_state::{Phase, Target},
    targeting::validate_flat_target_assignment,
};

pub fn enabled(a: &Agent<'_>, p: PlayerId) -> bool {
    matches!(a.seats[p.index()],Seat::Network(m) if m.sequences)
}
fn name(g: &GameState, id: ObjectId) -> Option<&str> {
    if g.is_face_down(id) {
        return None;
    }
    Some(g.object(id)?.name.as_str())
}

const CUTTER: &str = "Cori-Steel Cutter";
const BAUBLE: &str = "Mishra's Bauble";
pub fn flurry(a: &Agent<'_>, p: PlayerId) -> bool {
    matches!(a.seats[p.index()],Seat::Network(m) if m.flurry)
        && a.lists.starting()[p.index()].contains_key(CUTTER)
        && a.lists.starting()[p.index()].contains_key("Monastery Swiftspear")
}
pub fn attach(g: &GameState, p: PlayerId, id: ObjectId) -> bool {
    g.battlefield.contains(&id)
        && name(g, id) == Some(CUTTER)
        && g.object(id).is_some_and(|o| g.controller_of(o) == p)
}
// Preserve a single free follow-up until the first Cutter can resolve.
// Do not save it across the next turn if the mana has failed to develop.
pub fn save_bauble(g: &GameState, p: PlayerId, act: &LegalAction) -> bool {
    let LegalAction::CastSpell { spell_id, .. } = *act else {
        return false;
    };
    name(g, spell_id) == Some(BAUBLE)
        && g.turn.turn_number <= 2
        && in_hand(g, p, CUTTER)
        && !g.battlefield.iter().any(|&id| attach(g, p, id))
        && g.players[p.index()]
            .hand
            .iter()
            .filter(|&&id| name(g, id) == Some(BAUBLE))
            .count()
            == 1
}
pub fn flurry_line<'a>(
    g: &GameState,
    p: PlayerId,
    actions: impl Iterator<Item = &'a LegalAction>,
) -> Option<(&'a LegalAction, &'static str)> {
    if g.turn.active_player != p || !g.stack.is_empty() || g.turn.phase != Phase::FirstMain {
        return None;
    }
    let cast = g.turn_store.turn_history.spells_cast_by_player(p);
    let equipment = g.battlefield.iter().any(|&id| attach(g, p, id));
    let free = in_hand(g, p, BAUBLE);
    let mana = crate::interaction::mana_up(g, p.index());
    let mut best = None;
    for act in actions {
        let (rank, key) = match *act {
            LegalAction::PlayLand { .. } if mana < 2 && in_hand(g, p, CUTTER) => {
                (120, "flurry_land")
            }
            LegalAction::CastSpell {
                spell_id,
                from_zone: Zone::Hand,
                casting_method: ironsmith::CastingMethod::Normal,
            } if g.players[p.index()].hand.contains(&spell_id) => match name(g, spell_id) {
                Some(CUTTER) if cast == 0 && mana >= 2 && (free || mana >= 3) => {
                    (110, "flurry_cutter")
                }
                Some("Slickshot Show-Off") if mana >= 2 => (100, "flurry_haste"),
                Some("Monastery Swiftspear") if mana >= 1 => (95, "flurry_haste"),
                Some("Dragon's Rage Channeler") if mana >= 1 => (85, "flurry_setup"),
                Some(CUTTER) if cast == 0 && mana >= 2 => (80, "flurry_cutter"),
                Some(BAUBLE) if equipment && cast == 1 => (75, "flurry_second"),
                Some("Preordain") if equipment && cast == 1 && mana >= 1 => (70, "flurry_second"),
                _ => continue,
            },
            _ => continue,
        };
        if best.is_none_or(|(old, _, _)| rank > old) {
            best = Some((rank, act, key));
        }
    }
    best.map(|(_, act, k)| (act, k))
}

fn value(g: &GameState, id: ObjectId) -> i32 {
    let Some(o) = g.object(id) else { return 0 };
    let mv = o
        .mana_cost
        .as_ref()
        .map(|c| c.mana_value() as i32)
        .unwrap_or(0);
    2 * mv + o.power().unwrap_or(0).max(0) + o.toughness().unwrap_or(0).max(0) / 2
}
fn in_hand(g: &GameState, p: PlayerId, kind: &str) -> bool {
    g.players[p.index()]
        .hand
        .iter()
        .any(|&id| name(g, id) == Some(kind))
}
fn payload(g: &GameState, p: PlayerId, source: &str, id: ObjectId) -> Option<i32> {
    let o = g.object(id)?;
    if o.owner != p || o.zone != Zone::Hand || g.is_face_down(id) {
        return None;
    }
    if source == "Show and Tell" && o.name.as_str() == "Omniscience" {
        return Some(
            if g.players[p.index()]
                .hand
                .iter()
                .any(|&k| k != id && value(g, k) >= 15)
            {
                100
            } else {
                16
            },
        );
    }
    if !o.is_creature() {
        return None;
    }
    let v = value(g, id);
    (v >= 11).then_some(v)
}
fn best_hand(g: &GameState, p: PlayerId, source: &str) -> Option<i32> {
    g.players[p.index()]
        .hand
        .iter()
        .filter_map(|&id| payload(g, p, source, id))
        .max()
}
pub fn accept(g: &GameState, p: PlayerId, source: ObjectId) -> Option<bool> {
    let s = name(g, source)?;
    if !matches!(s, "Sneak Attack" | "Show and Tell") {
        return None;
    }
    best_hand(g, p, s).map(|_| true)
}
fn revive(g: &GameState, p: PlayerId, id: ObjectId, life_cost: bool) -> Option<i32> {
    let o = g.object(id)?;
    if o.zone != Zone::Graveyard || !o.is_creature() || g.is_face_down(id) {
        return None;
    }
    let loss = if life_cost {
        o.mana_cost.as_ref().map_or(0, |m| m.mana_value() as i32)
    } else {
        0
    };
    if loss >= g.players[p.index()].life {
        return None;
    }
    Some(value(g, id) - loss)
}
fn target_value(g: &GameState, p: PlayerId, id: ObjectId, source: &str) -> Option<i32> {
    match source {
        "Reanimate" | "Animate Dead" | "Necromancy" => revive(g, p, id, source == "Reanimate"),
        _ => None,
    }
}
pub fn target(g: &GameState, c: &TargetsContext) -> Option<Target> {
    let [req] = c.requirements.as_slice() else {
        return None;
    };
    let source = name(g, c.source)?;
    if req.min_targets != 1
        || req.max_targets != Some(1)
        || !matches!(source, "Reanimate" | "Animate Dead" | "Necromancy")
    {
        return None;
    }
    req.legal_targets
        .iter()
        .copied()
        .filter_map(|t| {
            let Target::Object(id) = t else { return None };
            if !validate_flat_target_assignment(&c.requirements, &[t]) {
                return None;
            }
            Some((target_value(g, c.player, id, source)?, t))
        })
        .max_by_key(|x| x.0)
        .map(|x| x.1)
}
fn find_piece(g: &GameState, p: PlayerId, source: &str, id: ObjectId) -> Option<i32> {
    let o = g.object(id)?;
    if o.zone != Zone::Library || o.owner != p {
        return None;
    }
    let card = name(g, id)?;
    let need_body = in_hand(g, p, "Show and Tell") || in_hand(g, p, "Sneak Attack");
    let raise = ["Reanimate", "Exhume", "Animate Dead"]
        .iter()
        .any(|s| in_hand(g, p, s));
    if source == "Entomb" {
        if !raise || !o.is_creature() || card == "Emrakul, the Aeons Torn" {
            return None;
        }
        if in_hand(g, p, "Reanimate")
            && !in_hand(g, p, "Exhume")
            && !in_hand(g, p, "Animate Dead")
            && o.mana_cost
                .as_ref()
                .is_some_and(|c| c.mana_value() as i32 >= g.players[p.index()].life)
        {
            return None;
        }
        return Some(value(g, id));
    }
    if in_hand(g, p, card) {
        return None;
    }
    if card == "Show and Tell" && best_hand(g, p, card).is_some() {
        return Some(90);
    }
    if card == "Sneak Attack" && best_hand(g, p, card).is_some() {
        return Some(80);
    }
    if card == "Entomb" && raise {
        return Some(85);
    }
    if matches!(card, "Reanimate" | "Exhume" | "Animate Dead")
        && (in_hand(g, p, "Entomb")
            || g.players[p.index()]
                .graveyard
                .iter()
                .any(|&id| revive(g, p, id, card == "Reanimate").is_some_and(|v| v > 8)))
    {
        return Some(82);
    }
    if o.is_creature() && need_body && value(g, id) >= 14 {
        return Some(value(g, id));
    }
    None
}
pub fn select(g: &GameState, c: &SelectObjectsContext) -> Option<ObjectId> {
    let source = name(g, c.source?)?;
    if c.max != Some(1) || c.min > 1 || c.aggregate_constraint.is_some() || c.cost_payment.is_some()
    {
        return None;
    }
    let p = c.player;
    c.candidates
        .iter()
        .filter(|v| v.legal)
        .filter_map(|v| {
            let id = v.id;
            let score = match source {
                "Show and Tell" | "Sneak Attack" => payload(g, p, source, id)?,
                "Exhume" if g.object(id)?.owner == p => revive(g, p, id, false)?,
                "Entomb" | "Demonic Tutor" | "Vampiric Tutor" | "Mystical Tutor"
                | "Worldly Tutor" | "Imperial Seal"
                    if c.private_search || c.allow_partial_completion =>
                {
                    find_piece(g, p, source, id)?
                }
                _ => return None,
            };
            if !c.selection_satisfies_alternatives(&[id])
                || !c.selection_satisfies_relation_filter(g, &[id])
            {
                return None;
            }
            Some((score, name(g, id)?, id))
        })
        .max_by_key(|v| (v.0, v.1))
        .map(|v| v.2)
}

pub fn consider(g: &GameState, p: PlayerId, a: &LegalAction) -> bool {
    let LegalAction::CastSpell { spell_id: id, .. } = *a else {
        return true;
    };
    match name(g, id) {
        Some("Show and Tell") => best_hand(g, p, "Show and Tell").is_some(),
        Some("Reanimate") => g
            .players
            .iter()
            .flat_map(|o| o.graveyard.iter())
            .any(|&k| revive(g, p, k, true).is_some()),
        _ => true,
    }
}

pub fn priority<'a>(
    g: &GameState,
    p: PlayerId,
    used: &mut Vec<ObjectId>,
    actions: impl Iterator<Item = &'a LegalAction>,
) -> Option<LegalAction> {
    if !g.stack.is_empty()
        || g.turn.active_player != p
        || !matches!(g.turn.phase, Phase::FirstMain | Phase::NextMain)
    {
        return None;
    }
    for a in actions {
        match *a {
            LegalAction::ActivateAbility {
                source,
                ability_index,
            } if g.turn.phase == Phase::FirstMain
                && g.battlefield.contains(&source)
                && name(g, source) == Some("Sneak Attack") =>
            {
                let obj = g.object(source)?;
                let key = obj.stable_id.object_id();
                if g.controller_of(obj) != p
                    || used.contains(&key)
                    || best_hand(g, p, "Sneak Attack").is_none()
                {
                    continue;
                }
                let ability = g.current_ability(source, ability_index)?;
                if ability.is_mana_ability()
                    || !cards::ability_features(&ability)
                        .keys()
                        .any(|k| k.ends_with(".MoveToZoneEffect"))
                {
                    continue;
                }
                used.push(key);
                return Some(a.clone());
            }
            LegalAction::CastSpell { spell_id: id, .. } => match name(g, id) {
                Some("Show and Tell") if best_hand(g, p, "Show and Tell").is_some() => {
                    return Some(a.clone());
                }
                Some("Thassa's Oracle") if g.players[p.index()].library.len() <= 2 => {
                    return Some(a.clone());
                }
                Some("Reanimate")
                    if g.players
                        .iter()
                        .flat_map(|pl| pl.graveyard.iter())
                        .any(|&k| revive(g, p, k, true).is_some_and(|v| v >= 10)) =>
                {
                    return Some(a.clone());
                }
                _ => {}
            },
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CardDefinitionBuilder, CardId, CardType};
    use ironsmith::decisions::context::SelectableObject;
    fn spell(g: &mut GameState, p: PlayerId, title: &str, zone: Zone) -> ObjectId {
        let d = CardDefinitionBuilder::new(CardId::new(), title)
            .card_types(vec![CardType::Sorcery])
            .build();
        g.create_object_from_definition(&d, p, zone)
    }
    fn creature(g: &mut GameState, p: PlayerId, title: &str, n: u32, zone: Zone) -> ObjectId {
        let d = crate::curriculum::creature(title, (6, 6))
            .mana_cost(crate::curriculum::mana(n))
            .build();
        g.create_object_from_definition(&d, p, zone)
    }
    fn choices(p: PlayerId, src: ObjectId, ids: &[ObjectId]) -> SelectObjectsContext {
        SelectObjectsContext::new(
            p,
            Some(src),
            "choose",
            ids.iter()
                .map(|&id| SelectableObject::new(id, "candidate"))
                .collect(),
            0,
            Some(1),
        )
    }
    #[test]
    fn only_legal_payoffs_and_no_opposing_hand() {
        let p = PlayerId::from_index(0);
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let src = spell(&mut g, p, "Show and Tell", Zone::Stack);
        let other = creature(&mut g, PlayerId::from_index(1), "Secret", 9, Zone::Hand);
        assert_eq!(accept(&g, p, src), None);
        let small = creature(&mut g, p, "Medium", 3, Zone::Hand);
        let big = creature(&mut g, p, "Finisher", 8, Zone::Hand);
        let mut c = choices(p, src, &[small, other, big]);
        assert_eq!(select(&g, &c), Some(big));
        c.candidates.reverse();
        assert_eq!(select(&g, &c), Some(big));
        c.candidates[0].legal = false;
        assert_eq!(select(&g, &c), Some(small));
        c.max = Some(2);
        assert_eq!(select(&g, &c), None);
    }
    #[test]
    fn tutor_search_requires_a_real_offer_and_the_other_piece() {
        let p = PlayerId::from_index(0);
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let src = spell(&mut g, p, "Demonic Tutor", Zone::Stack);
        let combo = spell(&mut g, p, "Show and Tell", Zone::Library);
        let mut c = choices(p, src, &[combo]);
        c.private_search = true;
        assert_eq!(select(&g, &c), None);
        creature(&mut g, p, "Finisher", 8, Zone::Hand);
        assert_eq!(select(&g, &c), Some(combo));
        c.candidates.clear();
        assert_eq!(select(&g, &c), None);
    }
    #[test]
    fn reanimation_accounts_for_life_cost() {
        let p = PlayerId::from_index(0);
        let mut g = GameState::new(vec!["A".into(), "B".into()], 6);
        let id = creature(&mut g, p, "Finisher", 8, Zone::Graveyard);
        assert_eq!(revive(&g, p, id, true), None);
        assert!(revive(&g, p, id, false).is_some());
    }
    #[test]
    fn activate_before_combat_once_with_a_payoff() {
        let p = PlayerId::from_index(0);
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        g.turn.phase = Phase::FirstMain;
        let d=ironsmith_compiler_runtime::compile_to_runtime_definition("Sneak Attack",
        "Mana cost: {3}{R}\nType: Enchantment\n{R}: You may put a creature card from your hand onto the battlefield. That creature gains haste. Sacrifice the creature at the beginning of the next end step.",false).unwrap();
        let source = g.create_object_from_definition(&d, p, Zone::Battlefield);
        let actions = [LegalAction::ActivateAbility {
            source,
            ability_index: 0,
        }];
        let mut used = vec![];
        assert_eq!(priority(&g, p, &mut used, actions.iter()), None);
        creature(&mut g, p, "Finisher", 8, Zone::Hand);
        assert_eq!(
            priority(&g, p, &mut used, actions.iter()),
            Some(actions[0].clone())
        );
        assert_eq!(priority(&g, p, &mut used, actions.iter()), None);
    }
    #[test]
    fn cutter_cast_before_bauble_makes_a_hasty_lethal_attacker() {
        use crate::{
            Subtype,
            finishers::tests::{compile, land, puzzle, test_model},
            interaction::Lists,
        };
        let cutter = compile(
            CUTTER,
            "Mana cost: {1}{R}\nType: Artifact — Equipment\nEquipped creature gets +1/+1 and has trample and haste.\nFlurry — Whenever you cast your second spell each turn, create a 1/1 white Monk creature token with prowess. You may attach this Equipment to it. (Whenever you cast a noncreature spell, the token gets +1/+1 until end of turn.)\nEquip {1}{R}",
        );
        let bauble = compile(
            BAUBLE,
            "Mana cost: {0}\nType: Artifact\n{T}, Sacrifice this artifact: Look at the top card of target player's library. Draw a card at the beginning of the next turn's upkeep.",
        );
        let swift = compile(
            "Monastery Swiftspear",
            "Mana cost: {R}\nType: Creature — Human Monk\nPower/Toughness: 1/2\nHaste\nProwess (Whenever you cast a noncreature spell, this creature gets +1/+1 until end of turn.)",
        );
        let lands = vec![land("Mountain", Subtype::Mountain); 2];
        let (mut g, mut decks) = puzzle(&[bauble, cutter], &lands, &[]);
        g.players[1].life = 2;
        g.create_object_from_definition(&swift, PlayerId::from_index(0), Zone::Library);
        decks[0].push(swift);
        let m = test_model("flurry", "cutter-v1");
        let mut a = Agent::new([Seat::Network(&m); 2], 42, false);
        a.spells = true;
        a.prompts.trace = true;
        a.planner.load([&decks[0], &decks[1]]);
        let result = crate::duel::play((g, Lists::new([&decks[0], &decks[1]])), &mut a);
        assert!(
            matches!(result, Ok(Some(0))) && a.prompts.turn == 1,
            "{result:?} turn {} {:?}",
            a.prompts.turn,
            a.events[0]
        );
        for ev in ["flurry_cutter", "flurry_second"] {
            assert_eq!(a.events[0].get(ev), Some(&1), "{ev}");
        }
    }
    #[test]
    fn saving_the_free_spell_expires_and_ignores_the_opponents_hand() {
        let [p, q] = [0, 1].map(PlayerId::from_index);
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let id = spell(&mut g, p, BAUBLE, Zone::Hand);
        let act = LegalAction::CastSpell {
            spell_id: id,
            from_zone: Zone::Hand,
            casting_method: ironsmith::CastingMethod::Normal,
        };
        spell(&mut g, q, CUTTER, Zone::Hand);
        assert!(!save_bauble(&g, p, &act));
        spell(&mut g, p, CUTTER, Zone::Hand);
        assert!(save_bauble(&g, p, &act));
        g.turn.turn_number = 3;
        assert!(!save_bauble(&g, p, &act));
    }
}
