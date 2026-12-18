// SPDX-License-Identifier: GPL-3.0-or-later
// Adapted from Forge's CreatureEvaluator and ComputerUtilCard. See NOTICE.md.
use super::*;
use ironsmith::object::{CounterType as Counter, ObjectKind};

#[derive(Clone, Default)]
pub(super) struct Body {
    pub power: i32,
    pub life: i32,
    pub value: i32,
    pub first: bool,
    pub double: bool,
    pub touch: bool,
    pub trample: bool,
    pub lifelink: bool,
    pub vigilance: bool,
    pub infect: bool,
    pub wither: bool,
    pub protected: bool,
    pub shield: bool,
    pub menace: bool,
    pub cant_block: bool,
    pub can_embalm: bool,
    // Block-trigger traits that fighting_body reads for exchange.
    pub traits: super::combat_predict::Traits,
}

impl Body {
    pub fn damage(&self) -> i32 {
        self.power * (1 + i32::from(self.double))
    }
}

// Card.getNetCombatDamage is also the key for CardLists.sortByPower.
// It differs from printed power on creatures that deal damage using
// toughness or assign no damage at all.
pub(super) fn combat_power(g: &GameState, id: ObjectId) -> i32 {
    projected_power(g, id, 0, 0)
}

fn projected_power(g: &GameState, id: ObjectId, power: i32, toughness: i32) -> i32 {
    if g.combat_damage_assignment_is_suppressed(id) {
        return 0;
    }
    if g.object(id).is_some_and(|o| {
        o.zone == Zone::Battlefield
            && ironsmith::game_loop::creature_assigns_combat_damage_using_toughness(g, o)
    }) {
        g.calculated_toughness(id)
            .unwrap_or_default()
            .saturating_add(toughness)
    } else {
        g.calculated_power(id)
            .unwrap_or_default()
            .saturating_add(power)
    }
}

pub(super) fn body(g: &GameState, id: ObjectId) -> Body {
    projected_body(g, id, 0, 0, None)
}

// A virtual attacker is evaluated with its modified stats throughout
// CreatureEvaluator. A double striker, for example, gains the extra
// strike bonus for every additional point of power.
pub(super) fn projected_body(
    g: &GameState,
    id: ObjectId,
    power: i32,
    toughness: i32,
    grant: Option<Key>,
) -> Body {
    let Some(o) = g.object(id) else {
        return Body::default();
    };
    let current = g.current_abilities(id);
    let abilities = current.as_deref().unwrap_or(&o.abilities);
    let has = |key| {
        grant == Some(key)
            || abilities
                .iter()
                .any(|a| matches!(&a.kind, AbilityKind::Static(s) if s.id() == key))
    };
    let p = projected_power(g, id, power, toughness).clamp(-10000, 10000);
    let t = g
        .calculated_toughness(id)
        .unwrap_or_default()
        .saturating_add(toughness)
        .clamp(-10000, 10000);
    let cmc = mana_value(o);
    let count = |c| g.counter_count(id, c).min(10000) as i32;
    let mut value = 80 + 20 * i32::from(o.kind != ObjectKind::Token) + 15 * p + 10 * t + 5 * cmc;
    for (k, delta) in [
        (Key::Flying, 10 * p),
        (Key::Horsemanship, 10 * p),
        (Key::Prowess, 5),
        (Key::Flanking, 15),
        (Key::Protection, 20),
    ] {
        if has(k) {
            value += delta
        }
    }
    if has(Key::Daybound) && o.other_face.is_some() {
        value += 10 * p
    }
    // StaticAbilityCantAttackBlock.applyCantBlockByAbility returns
    // false for a null blocker in this revision. CreatureEvaluator's
    // null-blocker query therefore falls through to these other abilities.
    if has(Key::AssignsDamageAsUnblocked) || has(Key::MayAssignDamageAsUnblocked) {
        value += 6 * p;
    }
    for (k, weight) in [
        (Key::Fear, 6),
        (Key::Intimidate, 6),
        (Key::Menace, 4),
        (Key::Skulk, 3),
    ] {
        if has(k) {
            value += weight * p;
        }
    }
    if p > 0 {
        if has(Key::DoubleStrike) {
            value += 10 + 15 * p
        } else if has(Key::FirstStrike) {
            value += 10 + 5 * p
        }
        if has(Key::Deathtouch) {
            value += 25
        }
        if has(Key::Lifelink) {
            value += 10 * p
        }
        if has(Key::Trample) {
            value += 5 * (p - 1)
        }
        if has(Key::Vigilance) {
            value += 5 * (p + t)
        }
        if has(Key::Infect) {
            value += 15 * p
        } else if has(Key::Wither) {
            value += 10 * p
        }
    }
    if has(Key::Reach) && !has(Key::Flying) {
        value += 5
    }
    if has(Key::CanBlockAsThoughNoShadow) {
        value += 3
    }
    if has(Key::Indestructible) {
        value += 70
    } else {
        value += 20 * count(Counter::Shield)
    }
    if has(Key::Hexproof) {
        value += 35
    } else if has(Key::Shroud) {
        value += 30
    } else if has(Key::Ward) {
        value += 10
    }
    if has(Key::Defender) || has(Key::CantAttack) {
        value -= 9 * p + 40
    } else if super::combat_hints::sac_end_combat(abilities) {
        // SacrificeEndCombat.
        value -= 40
    }
    if has(Key::CantAttack) && has(Key::CantBlock) {
        value = 50 + 5 * cmc
    } else if has(Key::CantBlock) || has(Key::MustAttack) {
        value -= 10
    }
    if !g.is_tapped(id) {
        value += 1
    }
    if has(Key::DoesntUntap) {
        if g.is_tapped(id) {
            value = 50 + 5 * cmc
        } else {
            value -= 50
        }
    } else {
        value -= 10 * count(Counter::Stun)
    }
    for a in abilities {
        if let AbilityKind::Activated(_) = &a.kind {
            value += if cards::ability_features(a).contains_key("activated.cost.sacrifice") {
                -10
            } else {
                10
            };
        }
    }
    if abilities.iter().any(|a| a.is_mana_ability()) {
        value += 10
    }
    if has(Key::Phasing) {
        value -= (value / 2).max(20)
    }
    Body {
        power: p.max(0),
        life: t - g.damage_on(id).min(10000) as i32,
        value,
        first: has(Key::FirstStrike),
        double: has(Key::DoubleStrike),
        touch: has(Key::Deathtouch),
        trample: has(Key::Trample),
        lifelink: has(Key::Lifelink),
        vigilance: has(Key::Vigilance),
        infect: has(Key::Infect),
        wither: has(Key::Wither),
        protected: has(Key::Indestructible),
        shield: count(Counter::Shield) > 0,
        menace: has(Key::Menace),
        cant_block: has(Key::CantBlock),
        traits: Default::default(),
        can_embalm: o.kind != ObjectKind::Token
            && abilities.iter().any(|a| {
                let AbilityKind::Activated(act) = &a.kind else {
                    return false;
                };
                act.effects
                    .segments
                    .iter()
                    .flat_map(|s| &s.default_effects)
                    .any(|e| {
                        cards::instruction(e)
                            .downcast_ref::<ironsmith::effects::CreateTokenCopyEffect>()
                            .is_some_and(|copy| {
                                matches!(
                                copy.creation_method,
                                Some(
                                    ironsmith_core::effect::TokenCreationMethod::Embalm
                                        | ironsmith_core::effect::TokenCreationMethod::Eternalize
                                )
                            )
                            })
                    })
            }),
    }
}

pub(super) fn permanent(g: &GameState, id: ObjectId) -> i32 {
    if g.is_face_down(id) {
        return 150;
    }
    let Some(o) = g.object(id) else { return 0 };
    if g.calculated_card_types(id).contains(&CardType::Creature) {
        return body(g, id).value;
    }
    if o.is_land() {
        return land_value(o, &cards::features(o));
    }
    if o.aura_attach_filter.is_some() && o.attached_to.is_some() {
        return 0;
    }
    50 + 30 * mana_value(o) + 2 * g.counter_count(id, Counter::Loyalty).min(1000) as i32
}

pub(super) fn value(g: &GameState, p: PlayerId, id: ObjectId) -> i32 {
    let Some(o) = g.object(id) else { return 0 };
    if g.battlefield.contains(&id) {
        return permanent(g, id);
    }
    if g.is_face_down(id) || (o.zone == Zone::Hand && o.owner != p) {
        return 0;
    }
    let lands = g
        .battlefield
        .iter()
        .filter(|&&b| {
            !g.is_face_down(b)
                && g.object(b)
                    .is_some_and(|b| g.controller_of(b) == p && b.is_land())
        })
        .count() as i32;
    if o.is_land() {
        return match lands {
            0..=2 => 310,
            3 => 190,
            4 => 110,
            _ => 55,
        };
    }
    let cost = mana_value(o);
    let stats = if o.is_creature() {
        8 * o.power().unwrap_or(0).clamp(0, 1000) + 5 * o.toughness().unwrap_or(0).clamp(0, 1000)
    } else {
        30
    };
    100 + stats + 12 * cost.min(lands + 1) - 30 * (cost - lands - 1).max(0)
}

// ComputerUtilCard.getBestAI changes its comparison for homogeneous
// lists. On mixed lists an attached friendly Aura raises the apparent
// cost of its host, and getMostExpensivePermanentAI keeps the last tie.
pub(super) fn best(g: &GameState, ids: &[ObjectId], memory: &mut Memory) -> Option<ObjectId> {
    let all = |kind| {
        ids.iter()
            .all(|&id| g.calculated_card_types(id).contains(&kind))
    };
    if all(CardType::Creature) {
        return ids
            .iter()
            .copied()
            .min_by_key(|&id| std::cmp::Reverse(body(g, id).value));
    }
    if all(CardType::Land) {
        return land_removal::choose(g, ids, memory);
    }
    ids.iter().copied().max_by_key(|&id| {
        let bonus: i32 = g
            .battlefield
            .iter()
            .filter_map(|&a| {
                let o = g.object(a)?;
                (o.aura_attach_filter.is_some()
                    && o.attached_to == Some(ironsmith::object::AttachmentTarget::Object(id))
                    && g.current_controller(a) == g.current_controller(id))
                .then(|| mana_value(o) + 1)
            })
            .sum();
        g.object(id).map_or(0, mana_value) + bonus
    })
}
