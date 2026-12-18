// SPDX-License-Identifier: GPL-3.0-or-later
//! AttachAi.attachGeneralAI and attachToPlayerAIPreferences for Aura
//! spells. The Forge AILogic is inferred from the compiled Aura.
use super::*;
use ironsmith::object::AttachmentTarget;
use std::cmp::Reverse;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Logic {
    GainControl,
    Reanimate,
    Curiosity,
    Curse,
    Pump,
}

// AttachAILogic in the card scripts names the strategy. IronSmith reads
// it from the compiled Aura: control of the enchanted permanent, an
// enchant restriction on graveyard cards, a draw trigger on damage by
// the enchanted creature, then the curse or boon role.
pub(super) fn logic(o: &Object, role: Role) -> Logic {
    let features = cards::features(o);
    if role == Role::Steal {
        Logic::GainControl
    } else if features.contains_key("spell.AttachToEffect.zone.graveyard") {
        Logic::Reanimate
    } else if o.abilities.iter().any(|a| {
        let f = cards::ability_features(a);
        f.contains_key("triggered.event.DealsDamage")
            && f.keys().any(|k| k.contains("DrawCardsEffect"))
    }) {
        Logic::Curiosity
    } else if role == Role::Shrink {
        Logic::Curse
    } else {
        Logic::Pump
    }
}

fn restricts_untap(o: &Object) -> bool {
    use ironsmith::effect::Restriction as R;
    o.abilities.iter().any(|ability| {
        let AbilityKind::Static(s) = &ability.kind else {
            return false;
        };
        if s.id() == Key::DoesntUntap {
            return true;
        }
        let Some(ironsmith_core::StaticAbilityPayload::RuleRestriction {
            restriction,
            additional_restrictions,
            ..
        }) = s.compiled_model().map(|m| &m.payload)
        else {
            return false;
        };
        std::iter::once(restriction)
            .chain(additional_restrictions)
            .any(|r| matches!(r, R::Untap(_)))
    })
}

fn taps_on_entry(o: &Object) -> bool {
    o.abilities.iter().any(|a| {
        let f = cards::ability_features(a);
        f.contains_key("triggered.event.Enters") && f.contains_key("triggered.TapEffect")
    })
}

// Static ability identifiers the Aura grants to the attached object.
pub(super) fn granted(o: &Object) -> Vec<Key> {
    use ironsmith_core::StaticAbilityPayload as P;
    let mut keys = vec![];
    for ability in o.abilities.iter() {
        let AbilityKind::Static(s) = &ability.kind else {
            continue;
        };
        if let Some(grant) = s.granted_inline_ability()
            && let AbilityKind::Static(k) = &grant.kind
        {
            keys.push(k.id());
        }
        let models = match s.compiled_model().map(|m| &m.payload) {
            Some(P::GrantObjectAbilityForFilter(g)) => std::iter::once(&g.ability)
                .chain(&g.additional_abilities)
                .collect(),
            Some(P::AttachedAbilityGrant(g)) => std::iter::once(&g.ability)
                .chain(&g.additional_abilities)
                .collect(),
            _ => vec![],
        };
        for model in models {
            if let ironsmith_core::AbilityKind::Static(k) = &model.kind
                && !keys.contains(&k.id())
            {
                keys.push(k.id());
            }
        }
    }
    keys
}

fn has(g: &GameState, id: ObjectId, key: Key) -> bool {
    g.object_has_static_ability_id(id, key)
}

// ComputerUtilCombat.canAttackNextTurn
pub(super) fn attacks_next_turn(g: &GameState, id: ObjectId) -> bool {
    g.calculated_card_types(id).contains(&CardType::Creature)
        && !has(g, id, Key::Defender)
        && !has(g, id, Key::CantAttack)
        && !(g.is_tapped(id)
            && (!g.can_untap(id)
                || has(g, id, Key::DoesntUntap)
                || g.counter_count(id, CounterType::Stun) > 0))
}

fn blocks(g: &GameState, id: ObjectId) -> bool {
    g.calculated_card_types(id).contains(&CardType::Creature) && !has(g, id, Key::CantBlock)
}

// Keywords outside NonStackingKWList.txt, other than protection, stack.
fn non_stacking_keyword(key: Key) -> bool {
    use Key::*;
    matches!(
        key,
        Banding
            | Changeling
            | Convoke
            | Deathtouch
            | Defender
            | Delve
            | DoubleStrike
            | Fear
            | FirstStrike
            | Flash
            | Flying
            | Landwalk
            | Haste
            | Hexproof
            | Horsemanship
            | Indestructible
            | Infect
            | Intimidate
            | Lifelink
            | Menace
            | Phasing
            | Reach
            | Shadow
            | Shroud
            | SplitSecond
            | Trample
            | Vigilance
            | Wither
            | Protection
    )
}

// AttachAi.isUsefulAttachKeyword. StaticAbilityCantAttackBlock in this
// revision never reports a creature as unblockable to a null blocker.
fn useful(g: &GameState, p: PlayerId, key: Key, id: ObjectId, power: i32) -> bool {
    use Key::*;
    if non_stacking_keyword(key) && has(g, id, key) {
        return false;
    }
    let damage = evaluate::combat_power(g, id).saturating_add(power);
    let attacks = attacks_next_turn(g, id);
    match key {
        Fear | Intimidate | Shadow | Flying | Horsemanship | Landwalk | Flanking => {
            damage > 0 && attacks
        }
        Haste => {
            g.is_summoning_sick(id)
                && !has(g, id, Haste)
                && g.turn.active_player == p
                && !g.is_tapped(id)
                && damage > 0
                && !after_attackers(g)
                && attacks
        }
        Indestructible => true,
        Deathtouch | Wither => damage > 0 && (attacks || blocks(g, id)),
        DoubleStrike | Lifelink => damage > 0 && (attacks || blocks(g, id)),
        FirstStrike => damage > 0 && !has(g, id, DoubleStrike) && (attacks || blocks(g, id)),
        Trample => damage > 1 && attacks,
        Infect => damage > 0 && attacks,
        Vigilance => damage > 0 && attacks && blocks(g, id),
        Reach => !has(g, id, Flying) && blocks(g, id),
        Shroud | Hexproof => !has(g, id, Shroud) && !has(g, id, Hexproof),
        _ => key != Defender,
    }
}

fn after_attackers(g: &GameState) -> bool {
    match g.turn.phase {
        Phase::Beginning | Phase::FirstMain => false,
        Phase::Combat => !matches!(
            g.turn.step,
            None | Some(Step::BeginCombat | Step::DeclareAttackers)
        ),
        _ => true,
    }
}

fn enchanted(g: &GameState, id: ObjectId) -> bool {
    g.battlefield.iter().any(|&a| {
        g.object(a).is_some_and(|o| {
            o.aura_attach_filter.is_some() && o.attached_to == Some(AttachmentTarget::Object(id))
        })
    })
}

// The NonStackingAttachEffect hint. Forge authors it on Auras and
// Equipment whose effect on the attached object does not add up. IronSmith
// recognizes an attachment whose continuous effects on that object are
// only restrictions (attacking, blocking, untapping, activating), keywords
// of NonStackingKWList, granted abilities with a tap cost, or a set base
// power and toughness, name, color, type or loss of abilities. Its own
// activated abilities also count, since mana rather than the number of
// copies limits them, and a tap trigger on entry is allowed. A power or
// toughness bonus, any other trigger or any other static ability stacks.
pub(crate) fn non_stacking(o: &Object) -> bool {
    use ironsmith_core::StaticAbilityPayload as P;
    if !o.has_subtype(ironsmith::Subtype::Aura) && !o.has_subtype(ironsmith::Subtype::Equipment) {
        return false;
    }
    let restriction = |key: Key| {
        matches!(
            key,
            Key::CantAttack | Key::CantBlock | Key::DoesntUntap | Key::RuleRestriction
        ) || non_stacking_keyword(key)
    };
    let mut found = false;
    for ability in o.abilities.iter() {
        let s = match &ability.kind {
            // Copies of a mana-limited ability add nothing.
            AbilityKind::Activated(act) => {
                found |= act.keyword.is_none();
                continue;
            }
            AbilityKind::Triggered(_) => {
                let f = cards::ability_features(ability);
                if f.contains_key("triggered.event.Enters") && f.contains_key("triggered.TapEffect")
                {
                    continue;
                }
                return false;
            }
            AbilityKind::Static(s) => s,
        };
        let models = match s.compiled_model().map(|m| &m.payload) {
            Some(P::Enchant(_) | P::SourceLineStaticGroup { .. }) => continue,
            Some(
                P::RuleRestriction { .. }
                | P::SetBasePowerToughness { .. }
                | P::SetBasePowerToughnessValue { .. }
                | P::SetBasePower { .. }
                | P::SetBaseToughness { .. }
                | P::RemoveAllAbilities(_)
                | P::RemoveAllAbilitiesExceptMana(_)
                | P::MakeColorless(_)
                | P::SetColors { .. }
                | P::AddColors { .. }
                | P::SetName { .. }
                | P::SetCardTypes { .. }
                | P::SetLandSubtypes { .. }
                | P::SetCreatureSubtypes { .. }
                | P::AddCardTypes { .. }
                | P::AddSubtypes { .. },
            ) => {
                found = true;
                continue;
            }
            Some(P::GrantObjectAbilityForFilter(g)) => std::iter::once(&g.ability)
                .chain(&g.additional_abilities)
                .collect::<Vec<_>>(),
            Some(P::AttachedAbilityGrant(g)) => std::iter::once(&g.ability)
                .chain(&g.additional_abilities)
                .collect(),
            _ if matches!(
                s.id(),
                Key::CantAttack | Key::CantBlock | Key::DoesntUntap | Key::RuleRestriction
            ) =>
            {
                found = true;
                continue;
            }
            // A keyword of the attachment itself, such as flash.
            _ if s.id() == Key::Flash || non_stacking_keyword(s.id()) => continue,
            _ => return false,
        };
        for model in models {
            match &model.kind {
                ironsmith_core::AbilityKind::Static(k) if restriction(k.id()) => {}
                ironsmith_core::AbilityKind::Activated(act)
                    if act.mana_cost.costs().iter().any(|c| c.requires_tap()) => {}
                _ => return false,
            }
            found = true;
        }
    }
    found
}

// Card.isEnchantedBy(name) and isEquippedBy(name) for the name of `o`.
pub(crate) fn attached_same_name(g: &GameState, id: ObjectId, o: &Object) -> bool {
    let equipment = o.has_subtype(ironsmith::Subtype::Equipment);
    g.battlefield.iter().any(|&a| {
        g.object(a).is_some_and(|x| {
            x.name == o.name
                && x.attached_to == Some(AttachmentTarget::Object(id))
                && if equipment {
                    x.has_subtype(ironsmith::Subtype::Equipment)
                } else {
                    x.aura_attach_filter.is_some()
                }
        })
    })
}

// AttachAi.attachAICursePreference for a NonStackingAttachEffect curse.
// The recognized shapes have no power or toughness change, so only the
// keyword, can't attack and can't block filters apply before the same-name
// filter. A creature that already carries a copy is not chosen.
fn curse(
    g: &GameState,
    p: PlayerId,
    o: &Object,
    list: &[ObjectId],
    memory: &mut Memory,
) -> Option<ObjectId> {
    use ironsmith::effect::Restriction as R;
    let (mut cant_attack, mut cant_block) = (false, false);
    let mut keywords = vec![];
    for key in granted(o) {
        match key {
            Key::CantAttack => cant_attack = true,
            Key::CantBlock => cant_block = true,
            Key::RuleRestriction | Key::DoesntUntap => {}
            _ => keywords.push(key),
        }
    }
    let mut restrict = |r: &R| match r {
        R::Attack(_) => cant_attack = true,
        R::Block(_) => cant_block = true,
        R::AttackOrBlock(_) | R::AttackBlockOrCrew(_) => (cant_attack, cant_block) = (true, true),
        _ => {}
    };
    for ability in o.abilities.iter() {
        let AbilityKind::Static(s) = &ability.kind else {
            continue;
        };
        let inline = s.granted_inline_ability().and_then(|a| match &a.kind {
            AbilityKind::Static(k) => k.compiled_model(),
            _ => None,
        });
        for payload in s
            .compiled_model()
            .into_iter()
            .chain(inline)
            .map(|m| &m.payload)
        {
            if let ironsmith_core::StaticAbilityPayload::RuleRestriction {
                restriction,
                additional_restrictions,
                ..
            } = payload
            {
                std::iter::once(restriction)
                    .chain(additional_restrictions)
                    .for_each(&mut restrict);
            }
        }
    }
    let mut pref = list.to_vec();
    if !keywords.is_empty() {
        // containsUsefulCurseKeyword
        pref.retain(|&c| {
            keywords.iter().any(|&k| {
                if non_stacking_keyword(k) && has(g, c, k) {
                    false
                } else if k == Key::Defender {
                    evaluate::combat_power(g, c) >= 1 && attacks_next_turn(g, c)
                } else {
                    true
                }
            })
        });
    }
    let creature = |c: ObjectId| g.calculated_card_types(c).contains(&CardType::Creature);
    if cant_attack {
        pref.retain(|&c| creature(c) && attacks_next_turn(g, c));
    } else if cant_block {
        // ComputerUtilCard.isUselessCreature also counts our own card
        // under an opponent's control.
        let stolen = |c: ObjectId| {
            g.object(c).is_some_and(|x| x.owner == p)
                && g.current_controller(c)
                    .is_some_and(|q| g.are_opponents(p, q))
        };
        pref.retain(|&c| creature(c) && !equipment::useless(g, c) && !stolen(c));
    }
    pref.retain(|&c| !attached_same_name(g, c, o));
    acceptable(g, evaluate::best(g, &pref, memory)?)
}

fn anthem(o: &Object) -> (i32, i32) {
    let f = cards::features(o);
    let get = |k: &str| f.get(k).copied().unwrap_or_default() as i32;
    (get("static.Anthem.power"), get("static.Anthem.toughness"))
}

// AttachAi.attachAIPumpPreference without the EnchantMe magnet hints.
fn pump(
    g: &GameState,
    p: PlayerId,
    o: &Object,
    list: &[ObjectId],
    memory: &mut Memory,
) -> Option<ObjectId> {
    let (power, toughness) = anthem(o);
    let keywords = granted(o);
    let f = cards::features(o);
    // grantingAbilities is set only by AddAbility$ (activated abilities);
    // AddTrigger$ grants do not set it.
    let abilities = f.keys().any(|k| k.starts_with("static.grants.activated"));
    let mut pref: Vec<ObjectId> = list.to_vec();
    if toughness < 0 {
        pref.retain(|&c| body(g, c).life > -toughness);
    }
    if power + toughness < 4 && !keywords.is_empty() {
        pref.retain(|&c| {
            keywords.iter().any(|&k| useful(g, p, k, c, power))
                || (has(g, c, Key::Infect) && power >= 2)
        });
    }
    // NonStackingAttachEffect drops creatures that already carry a copy.
    if non_stacking(o) {
        pref.retain(|&c| !attached_same_name(g, c, o));
    }
    pref.retain(|&c| !enchanted(g, c) || has(g, c, Key::Hexproof));
    if !abilities {
        if keywords.is_empty() {
            pref.retain(|&c| {
                !g.calculated_card_types(c).contains(&CardType::Creature)
                    || (evaluate::combat_power(g, c).saturating_add(power) > 0
                        && attacks_next_turn(g, c))
            });
        }
        return evaluate::best(g, &pref, memory);
    }
    if let Some(&land) = pref
        .iter()
        .find(|&&c| g.object(c).is_some_and(|x| x.is_land()) && !g.is_tapped(c))
    {
        return Some(land);
    }
    // ComputerUtilCard.getWorstPermanentAI(prefList, false, false, false, false)
    super::tribute::worst(g, &pref)
}

// AttachAi.attachAICuriosityPreference
fn curiosity(g: &GameState, list: &[ObjectId]) -> Option<ObjectId> {
    let mut chosen = None;
    let mut priority = 0;
    for &c in list {
        let mut score = 0;
        for (key, weight) in [
            (Key::Trample, 10),
            (Key::Menace, 10),
            (Key::Fear, 15),
            (Key::Flying, 20),
            (Key::Shadow, 30),
            (Key::Horsemanship, 40),
        ] {
            if has(g, c, key) {
                score += weight;
            }
        }
        if let Some(o) = g.object(c) {
            for a in o.abilities.iter() {
                let f = cards::ability_features(a);
                if f.keys()
                    .any(|k| k.starts_with("activated.DealDamageEffect"))
                    && f.keys()
                        .any(|k| k.starts_with("activated.DealDamageEffect.player"))
                {
                    score += 300;
                }
            }
        }
        let power = g.calculated_power(c).unwrap_or_default();
        score += 2 * g.calculated_toughness(c).unwrap_or_default() + power;
        if power <= 0 || has(g, c, Key::Defender) {
            score = -100;
        }
        if has(g, c, Key::Indestructible) {
            score += 15;
        }
        if score > priority {
            priority = score;
            chosen = Some(c);
        }
    }
    chosen
}

// AttachAi.attachAIKeepTappedPreference
fn keep_tapped(
    g: &GameState,
    o: &Object,
    list: &[ObjectId],
    memory: &mut Memory,
) -> Option<ObjectId> {
    let tap = taps_on_entry(o);
    let pref: Vec<_> = list
        .iter()
        .copied()
        .filter(|&c| {
            let creature = g.calculated_card_types(c).contains(&CardType::Creature);
            if !tap && creature && has(g, c, Key::Vigilance) && !g.is_tapped(c) {
                return false;
            }
            if !creature
                && !g.object(c).is_some_and(|x| x.has_subtype(ironsmith::Subtype::Vehicle))
                && !g.is_tapped(c)
            {
                // Java accepts an untapped noncreature with a tap ability
                // before the "already affected" check.
                return g.object(c).is_some_and(|x| {
                    x.abilities.iter().any(|a| {
                        matches!(&a.kind, AbilityKind::Activated(act) if act.mana_cost.costs().iter().any(|c| c.requires_tap()))
                    })
                });
            }
            // already affected: canUntap also counts Untap CantHappen
            // restrictions, which the engine records in cant_untap.
            g.can_untap(c) && !has(g, c, Key::DoesntUntap)
        })
        .collect();
    acceptable(g, evaluate::best(g, &pref, memory)?)
}

// AttachAi.acceptableChoice for an optional attachment.
fn acceptable(g: &GameState, c: ObjectId) -> Option<ObjectId> {
    (!g.calculated_card_types(c).contains(&CardType::Creature) || body(g, c).value >= 130)
        .then_some(c)
}

// AttachAi.attachPreference for an Aura spell. `None` leaves the choice to
// the general target preferences, and `Some(None)` refuses the spell.
pub(super) fn aura(
    g: &GameState,
    p: PlayerId,
    o: &Object,
    role: Role,
    legal: &[Target],
    memory: &mut Memory,
) -> Option<Option<Target>> {
    let logic = logic(o, role);
    if legal.iter().any(|t| matches!(t, Target::Player(_))) {
        return Some(player(g, p, logic, legal).map(Target::Player));
    }
    let list: Vec<_> = legal
        .iter()
        .filter_map(|t| match t {
            Target::Object(id) => Some(*id),
            _ => None,
        })
        .collect();
    let pref: Vec<_> = match logic {
        Logic::Reanimate => list.clone(),
        Logic::Pump | Logic::Curiosity => list
            .iter()
            .copied()
            .filter(|&c| g.current_controller(c) == Some(p))
            .collect(),
        Logic::GainControl | Logic::Curse => {
            let defender = multiplayer::preferred(g, p, false, memory)?;
            list.iter()
                .copied()
                .filter(|&c| g.current_controller(c) == Some(defender))
                .collect()
        }
    };
    if pref.is_empty() {
        return Some(None);
    }
    let mut chosen = match logic {
        Logic::GainControl => evaluate::best(g, &pref, memory).and_then(|c| acceptable(g, c)),
        Logic::Reanimate => pref
            .iter()
            .copied()
            .filter(|&c| g.object(c).is_some_and(|x| x.is_creature()))
            .min_by_key(|&c| Reverse(body(g, c).value)),
        Logic::Curiosity => curiosity(g, &pref),
        Logic::Pump => pump(g, p, o, &pref, memory),
        Logic::Curse if non_stacking(o) => curse(g, p, o, &pref, memory),
        // The general curse preference remains with the role ranking.
        Logic::Curse if !restricts_untap(o) => return None,
        Logic::Curse => None,
    };
    if restricts_untap(o) {
        chosen = keep_tapped(g, o, &pref, memory);
    }
    Some(chosen.map(Target::Object))
}

// AttachAi.attachToPlayerAIPreferences for an optional attachment.
fn player(g: &GameState, p: PlayerId, logic: Logic, legal: &[Target]) -> Option<PlayerId> {
    let targetable = |q: PlayerId| legal.contains(&Target::Player(q));
    if logic == Logic::Curse {
        let weakest = multiplayer::weakest(g, p).id;
        if weakest != p && targetable(weakest) {
            return Some(weakest);
        }
        return opponents(g, p).map(|q| q.id).find(|&q| targetable(q));
    }
    if targetable(p) {
        return Some(p);
    }
    legal.iter().find_map(|t| match *t {
        Target::Player(q) if !g.are_opponents(p, q) => Some(q),
        _ => None,
    })
}
