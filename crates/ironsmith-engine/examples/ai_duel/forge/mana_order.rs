// SPDX-License-Identifier: GPL-3.0-or-later
//! ComputerUtilMana.payManaCost: the source order of getAvailableManaSources,
//! scoreManaProducingCard and sortManaAbilities, the chooseManaAbility
//! preferences, adjustManaCostToAvoidNegEffects, Phyrexian life payments, and
//! the AI_SpellsNeedExtraMana check of ComputerUtilCost.canPayCost.
//!
//! The card hints are read from compiled instructions: ManaFrom Snow from an
//! amount of {S} spent, ManaFrom Treasure from mana spent from a Treasure,
//! AIManaPref from an adamant condition, ManaNeededToAvoidNegativeEffect from
//! a condition on a single colored mana spent, AvoidPayingWithAttachTarget
//! from an Aura whose activated ability animates the enchanted permanent and
//! AI_SpellsNeedExtraMana from a cast trigger asking the caster to pay
//! generic mana.
use super::*;
use ironsmith::{
    ManaSymbol as M,
    costs::PaymentReason,
    decisions::context::SelectOptionsContext,
    mana_payment::{
        ManaPaymentRequest, ManaPaymentResponse, ManaPipId, RequiredManaActivation,
        mana_payment_activation_inventory, plan_first_mana_payment,
    },
};

// ManaAtom bits.
const WUBRG: [u8; 5] = [1, 2, 4, 8, 16];
const COLORLESS: u8 = 32;

fn color_of(bit: u8) -> Option<ironsmith::Color> {
    use ironsmith::Color::*;
    Some(match bit {
        1 => White,
        2 => Blue,
        4 => Black,
        8 => Red,
        16 => Green,
        _ => return None,
    })
}

fn bit(symbol: M) -> Option<u8> {
    Some(match symbol {
        M::White => 1,
        M::Blue => 2,
        M::Black => 4,
        M::Red => 8,
        M::Green => 16,
        M::Colorless => COLORLESS,
        _ => return None,
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Shard {
    Generic,
    Mono(u8),
    Colorless,
    Hybrid(u8),
    TwoGeneric(u8),
    Phyrexian(u8),
}

impl Shard {
    fn of(pip: &[M]) -> Option<(Self, u32)> {
        let colors: Vec<u8> = pip.iter().filter_map(|&s| bit(s)).collect();
        let life = pip.iter().any(|s| matches!(s, M::Life(_)));
        let generic = pip.iter().find_map(|s| match s {
            M::Generic(n) => Some(*n as u32),
            _ => None,
        });
        Some(match (colors.as_slice(), life, generic) {
            ([], false, Some(n)) => (Self::Generic, n),
            ([COLORLESS], false, None) => (Self::Colorless, 1),
            ([c], false, None) => (Self::Mono(*c), 1),
            ([c], true, None) if *c != COLORLESS => (Self::Phyrexian(*c), 1),
            ([c], false, Some(2)) if *c != COLORLESS => (Self::TwoGeneric(*c), 1),
            ([a, b], false, None) if (a | b) & COLORLESS == 0 => (Self::Hybrid(a | b), 1),
            _ => return None,
        })
    }
    // ManaPool.canPayForShardWithColor without color conversion.
    fn pays(self, color: u8) -> bool {
        match self {
            Self::Generic => true,
            Self::Colorless => color == COLORLESS,
            Self::Mono(c) | Self::Phyrexian(c) | Self::TwoGeneric(c) => color == c,
            Self::Hybrid(mask) => color & mask != 0,
        }
    }
    fn mask(self) -> u8 {
        match self {
            Self::Generic => 0,
            Self::Colorless => COLORLESS,
            Self::Mono(c) | Self::Phyrexian(c) | Self::TwoGeneric(c) | Self::Hybrid(c) => c,
        }
    }
    // ManaCostBeingPaid.getPayPriority with every color usable.
    fn priority(self) -> i32 {
        match self {
            Self::Generic => 2,
            Self::Mono(_) => 10,
            Self::TwoGeneric(_) => 9,
            Self::Phyrexian(_) => 8,
            _ => 5,
        }
    }
    // ManaCostShard.toShortString, as compared with an ability's mana string.
    fn short(self) -> String {
        match self {
            Self::Generic => "1".into(),
            Self::Colorless => "C".into(),
            Self::Mono(c) => letter(c).into(),
            Self::Phyrexian(c) => format!("{}/P", letter(c)),
            Self::TwoGeneric(c) => format!("2/{}", letter(c)),
            Self::Hybrid(m) => WUBRG
                .iter()
                .filter(|&&c| m & c != 0)
                .map(|&c| letter(c))
                .collect::<Vec<_>>()
                .join("/"),
        }
    }
}

fn letter(c: u8) -> &'static str {
    match c {
        1 => "W",
        2 => "U",
        4 => "B",
        8 => "R",
        16 => "G",
        _ => "C",
    }
}

#[derive(Clone, Default)]
struct Cost {
    shards: Vec<(Shard, u32)>,
}

impl Cost {
    fn add(&mut self, shard: Shard, n: u32) {
        if let Some(e) = self.shards.iter_mut().find(|e| e.0 == shard) {
            e.1 += n;
        } else {
            self.shards.push((shard, n));
        }
    }
    fn count(&self, shard: Shard) -> u32 {
        self.shards.iter().find(|e| e.0 == shard).map_or(0, |e| e.1)
    }
    fn decrease(&mut self, shard: Shard) {
        if let Some(e) = self.shards.iter_mut().find(|e| e.0 == shard) {
            e.1 = e.1.saturating_sub(1);
        }
        self.shards.retain(|e| e.1 > 0);
    }
    fn paid(&self) -> bool {
        self.shards.is_empty()
    }
    fn distinct(&self) -> Vec<Shard> {
        self.shards.iter().map(|e| e.0).collect()
    }
    fn needs_color(&self, color: u8) -> bool {
        self.shards
            .iter()
            .any(|e| e.0 != Shard::Generic && e.0.pays(color))
    }
    // ManaCostBeingPaid.ai_payMana and payMana: the highest priority shard
    // this color can pay. A 2/C shard paid with another color leaves one
    // generic.
    fn pay(&mut self, color: u8) -> bool {
        let Some(shard) = self
            .shards
            .iter()
            .map(|e| e.0)
            .filter(|s| s.pays(color) || matches!(s, Shard::TwoGeneric(_)))
            .fold(None::<Shard>, |best, s| match best {
                Some(b) if b.priority() >= s.priority() => Some(b),
                _ => Some(s),
            })
        else {
            return false;
        };
        self.decrease(shard);
        if matches!(shard, Shard::TwoGeneric(c) if c != color) {
            self.add(Shard::Generic, 1);
        }
        true
    }
}

#[derive(Clone, Debug)]
struct Ab {
    source: ObjectId,
    index: usize,
    // Bits of producible mana, including colorless.
    colors: u8,
    any: bool,
    combo: bool,
    tap: bool,
    sac_self: bool,
    self_damage: i32,
    sub: bool,
    // A non-mana sub-ability of any kind, and whether the ability is still
    // undoable (GameActionUtil.generatedMana clears that for the former).
    rider: bool,
    undoable: bool,
    score: i32,
}

impl Ab {
    fn can_produce(&self, c: u8) -> bool {
        self.colors & c != 0
    }
    // AbilityManaPart.mana(...).contains(shard)
    fn mana_contains(&self, short: &str) -> bool {
        if self.any {
            return short == "Any";
        }
        let letters: Vec<&str> = std::iter::once(COLORLESS)
            .chain(WUBRG)
            .filter(|&c| self.colors & c != 0)
            .map(letter)
            .collect();
        letters.join(" ").contains(short)
    }
}

#[derive(Clone, Debug)]
struct Src {
    id: ObjectId,
    score: i32,
    snow: bool,
    treasure: bool,
    name: String,
}

/// The spent-mana preferences and exclusions read from the paying object.
#[derive(Clone, Default, Debug)]
pub(super) struct Hints {
    snow: bool,
    treasure: bool,
    // AIManaPref: color bit and the number of preferred sources.
    preferred: Option<(u8, usize)>,
    // ManaNeededToAvoidNegativeEffect.
    needed: Vec<u8>,
    // Animate of the enchanted permanent by an Aura (Genju).
    skip_enchanted: Option<ObjectId>,
    // AvoidPayingWithAttachTarget for casting such an Aura.
    attach_target: Option<ObjectId>,
}

fn compiled(o: &Object) -> String {
    format!("{:?} {:?}", o.spell_effect, o.abilities)
}

// An Aura whose activated ability makes the enchanted permanent a creature.
fn animates_enchanted(o: &Object) -> bool {
    o.subtypes.contains(&ironsmith::Subtype::Aura)
        && o.abilities.iter().any(|a| match &a.kind {
            AbilityKind::Activated(act) if !a.is_mana_ability() => {
                let text = format!("{:?}", act.effects);
                text.contains("TagAttachedToSourceEffect")
                    && text.contains("ApplyContinuousEffect")
                    && text.contains("Creature")
            }
            _ => false,
        })
}

fn color_word(text: &str) -> Option<u8> {
    [
        ("White", 1),
        ("Blue", 2),
        ("Black", 4),
        ("Red", 8),
        ("Green", 16),
    ]
    .iter()
    .find(|(w, _)| text.starts_with(w))
    .map(|&(_, b)| b)
}

pub(super) fn hints(g: &GameState, request: &ManaPaymentRequest, targets: &[ObjectId]) -> Hints {
    let mut h = Hints::default();
    let Some(o) = g.object(request.source) else {
        return h;
    };
    if request.reason == PaymentReason::ActivateAbility {
        if animates_enchanted(o)
            && let Some(ironsmith::object::AttachmentTarget::Object(host)) = o.attached_to
        {
            h.skip_enchanted = Some(host);
        }
        return h;
    }
    if request.reason != PaymentReason::CastSpell {
        return h;
    }
    let text = compiled(o);
    h.snow = text.contains("ManaSymbolSpentToCastThisSpell { symbol: Snow");
    h.treasure = text
        .match_indices("ManaFromSourceSpentToCastThisSpell { source_filter:")
        .any(|(i, _)| {
            let rest = &text[i..];
            let end = rest.find("include_source_noun").unwrap_or(rest.len());
            rest[..end].contains("subtypes: [Treasure]")
        });
    const AT_LEAST: &str = "ManaSpentToCastThisSpellAtLeast { amount: ";
    for (i, _) in text.match_indices(AT_LEAST) {
        let rest = &text[i + AT_LEAST.len()..];
        let Some((amount, rest)) = rest.split_once(", symbol: Some(") else {
            continue;
        };
        let (Ok(amount), Some(color)) = (amount.parse::<usize>(), color_word(rest)) else {
            continue;
        };
        if amount == 1 {
            if !h.needed.contains(&color) {
                h.needed.push(color);
            }
        } else if h.preferred.is_none() {
            h.preferred = Some((color, amount));
        }
    }
    if animates_enchanted(o) {
        h.attach_target = targets.first().copied();
    }
    h
}

/// The payment ComputerUtilMana.payManaCost proposes.
#[derive(Clone, Debug, Default)]
pub(super) struct Selection {
    pub paid: bool,
    // (source, ability index, produced color bit)
    pub steps: Vec<(ObjectId, usize, u8, bool)>,
    // Phyrexian shards paid with life, by color bit, in payment order.
    pub life: Vec<u8>,
    // Colors spent on hybrid shards, in payment order.
    pub hybrid: Vec<(u8, u8)>,
}

// Java's List.sort (TimSort) for fewer than 32 elements: the leading run is
// detected, then binary insertion. Inconsistent comparators keep Java's order.
// Longer lists take TimSort's merge path, which is not emulated: selection
// hands such boards back to the engine's own payment.
fn java_sort<T: Clone>(a: &mut [T], cmp: &mut impl FnMut(&T, &T) -> i32) {
    let n = a.len();
    if n < 2 {
        return;
    }
    let mut run = 2;
    if cmp(&a[1], &a[0]) < 0 {
        while run < n && cmp(&a[run], &a[run - 1]) < 0 {
            run += 1;
        }
        a[..run].reverse();
    } else {
        while run < n && cmp(&a[run], &a[run - 1]) >= 0 {
            run += 1;
        }
    }
    for start in run..n {
        let pivot = a[start].clone();
        let (mut left, mut right) = (0, start);
        while left < right {
            let mid = (left + right) / 2;
            if cmp(&pivot, &a[mid]) < 0 {
                right = mid;
            } else {
                left = mid + 1;
            }
        }
        a[left..=start].rotate_right(1);
    }
}

struct Board {
    abs: Vec<Ab>,
    srcs: Vec<Src>,
}

impl Board {
    fn src(&self, ab: usize) -> &Src {
        self.srcs
            .iter()
            .find(|s| s.id == self.abs[ab].source)
            .unwrap()
    }
}

fn effects_of(act: &ironsmith::ability::ActivatedAbility) -> Vec<&ironsmith::Effect> {
    act.effects
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .map(cards::instruction)
        .collect()
}

fn adds_mana(e: &ironsmith::Effect) -> bool {
    use ironsmith::effects::{AddManaEffect, AddManaOfAnyColorEffect, AddManaOfAnyOneColorEffect};
    e.downcast_ref::<AddManaEffect>().is_some()
        || e.downcast_ref::<AddManaOfAnyColorEffect>().is_some()
        || e.downcast_ref::<AddManaOfAnyOneColorEffect>().is_some()
}

// SpellAbility.calculateScoreForManaAbility, from the compiled ability.
fn ability_score(
    act: &ironsmith::ability::ActivatedAbility,
    colors: u8,
    any: bool,
    combo: bool,
    produced: u32,
) -> i32 {
    let mut score = if any {
        7
    } else if combo {
        2 * (colors.count_ones() as i32) - 1
    } else {
        (2 * produced.max(1) as i32 - 1).max(1)
    };
    if !any && colors & COLORLESS == 0 {
        score += 1;
    }
    let mut undoable = true;
    for c in act.mana_cost.costs() {
        if !(c.requires_tap() || c.is_mana_cost()) {
            score += 6;
            undoable = false;
            if c.sacrifice_filter().is_some() && !c.is_sacrifice_self() {
                score += 40;
            }
        }
        score += 1;
    }
    if !undoable {
        score += 50;
    }
    if effects_of(act).iter().any(|e| !adds_mana(e)) {
        score += 2;
    }
    score
}

// CombatUtil.canAttack(Card): untapped, not sick, and not past the
// declare attackers step.
fn can_attack(g: &GameState, id: ObjectId) -> bool {
    use ironsmith::static_abilities::StaticAbilityId as Key;
    let late = match g.turn.phase {
        Phase::Combat => !matches!(
            g.turn.step,
            None | Some(Step::BeginCombat | Step::DeclareAttackers)
        ),
        Phase::NextMain | Phase::Ending => true,
        _ => false,
    };
    let Some(o) = g.object(id) else { return false };
    !late
        && !g.is_tapped(id)
        && !g.is_phased_out(id)
        && g.can_attack(id)
        && !o.has_static_ability_id(Key::Defender)
        && !o.has_static_ability_id(Key::CantAttack)
        && (!g.is_summoning_sick(id) || o.has_static_ability_id(Key::Haste))
}

// CombatUtil.canBlock(Card): untapped and free of can't-block effects.
fn can_block(g: &GameState, id: ObjectId) -> bool {
    use ironsmith::static_abilities::StaticAbilityId as Key;
    !g.is_tapped(id) && !g.is_phased_out(id) && !g.object_has_static_ability_id(id, Key::CantBlock)
}

// The board as getAvailableManaSources and groupSourcesByManaColor see it.
fn board(g: &GameState, request: &ManaPaymentRequest) -> Option<Board> {
    let p = request.payer;
    let inventory = mana_payment_activation_inventory(g, request);
    let mut abs = vec![];
    let mut srcs = vec![];
    let mut categories: [Vec<(ObjectId, i32)>; 10] = Default::default();
    for &id in &g.battlefield {
        if g.current_controller(id) != Some(p) {
            continue;
        }
        let Some(o) = g.object(id) else { continue };
        let creature = g.current_has_card_type(id, CardType::Creature);
        let mut score = 0;
        let mut any_color = false;
        // needsLimitedResources and unpreferredCost.
        let mut limited = false;
        let mut sacrifices_other = false;
        let mut local = vec![];
        // Intrinsic abilities of basic lands follow the printed ones.
        let count = inventory
            .iter()
            .filter(|o| o.source == id)
            .map(|o| o.ability_index + 1)
            .max()
            .unwrap_or(0)
            .max(o.abilities.len());
        for index in 0..count {
            let Some(current) = g.current_ability(id, index) else {
                continue;
            };
            let AbilityKind::Activated(act) = &current.kind else {
                continue;
            };
            if !current.is_mana_ability() {
                // AbilityActivated.isPossible: the zone restriction holds.
                if current.functions_in(&Zone::Battlefield) {
                    score += 13;
                }
                continue;
            }
            let options: Vec<_> = inventory
                .iter()
                .filter(|o| o.source == id && o.ability_index == index)
                .filter(|_| !production::chosen_type_mismatch(g, id, act, request.source))
                .collect();
            let mut colors = 0u8;
            let mut produced = 0;
            for option in &options {
                let pool = &option.expected_mana;
                for (amount, b) in [
                    (pool.white, 1),
                    (pool.blue, 2),
                    (pool.black, 4),
                    (pool.red, 8),
                    (pool.green, 16),
                    (pool.colorless, COLORLESS),
                ] {
                    if amount > 0 {
                        colors |= b;
                    }
                }
                produced = produced.max(pool.total());
            }
            if options.is_empty() {
                // An unavailable ability still contributes to the score.
                if let Some(mana) = &act.mana_output {
                    for &s in mana.iter() {
                        colors |= bit(s).unwrap_or(0);
                    }
                    produced = mana.len() as u32;
                }
            }
            let any = colors & 31 == 31;
            // getAvailableManaSources reads isAnyMana before any restriction.
            any_color |= any
                || effects_of(act).iter().any(|e| {
                    e.downcast_ref::<ironsmith::effects::AddManaOfAnyColorEffect>()
                        .is_some()
                });
            let combo = !any && (colors & 31).count_ones() > 1;
            let s = ability_score(act, colors, any, combo, produced);
            score += s;
            let has_mana_cost = act.mana_cost.costs().iter().any(|c| c.is_mana_cost());
            if options.is_empty() || has_mana_cost {
                continue;
            }
            if produced != 1 {
                return None;
            }
            let costs = act.mana_cost.costs();
            if !costs.iter().all(|c| c.requires_tap() || c.is_mana_cost()) {
                limited = true;
                sacrifices_other |= costs
                    .iter()
                    .any(|c| c.sacrifice_filter().is_some() && !c.is_sacrifice_self());
            }
            let effects = effects_of(act);
            let self_damage = effects
                .iter()
                .filter_map(|e| e.downcast_ref::<ironsmith::effects::DealDamageEffect>())
                .filter_map(|d| d.amount.constant_integer())
                .sum::<i64>() as i32;
            local.push(Ab {
                source: id,
                index,
                colors,
                any,
                combo,
                tap: act.mana_cost.costs().iter().any(|c| c.requires_tap()),
                sac_self: act.mana_cost.costs().iter().any(|c| c.is_sacrifice_self()),
                self_damage,
                sub: effects
                    .iter()
                    .any(|e| !adds_mana(e) && !production::benign_rider(e)),
                rider: effects.iter().any(|e| !adds_mana(e)),
                undoable: costs.iter().all(|c| c.requires_tap() || c.is_mana_cost()),
                score: s,
            });
        }
        // Attacking and blocking count as non-mana abilities.
        if creature {
            if can_attack(g, id) {
                score += 13;
            }
            if can_block(g, id) {
                score += 13;
            }
        }
        if local.is_empty() {
            continue;
        }
        // getAIPlayableMana puts reusable abilities in front.
        let mut ordered = vec![];
        for ab in local {
            if ab.sac_self {
                ordered.push(ab);
            } else {
                ordered.insert(0, ab);
            }
        }
        let enchanted = g.battlefield.iter().any(|&a| {
            g.object(a).is_some_and(|x| {
                x.aura_attach_filter.is_some()
                    && x.attached_to == Some(ironsmith::object::AttachmentTarget::Object(id))
            })
        });
        let any = any_color || ordered.iter().any(|a| a.any);
        let limited = limited || ordered.iter().any(|a| a.sub);
        let category = if creature || enchanted {
            8
        } else if sacrifices_other {
            9
        } else if limited {
            8
        } else if any {
            7
        } else {
            match ordered.len() {
                1 if ordered[0].colors == COLORLESS => 0,
                1 => 1,
                n => (n as usize).min(5),
            }
        };
        // CreatureEvaluator.evaluateCreature orders the other sources,
        // creatures and noncreatures alike; a land's play ability counts as
        // one more ability.
        let eval = evaluate::body(g, id).value + if o.is_land() { 10 } else { 0 };
        categories[category].push((id, eval));
        srcs.push(Src {
            id,
            score,
            snow: o.supertypes.contains(&ironsmith::Supertype::Snow),
            treasure: o.subtypes.contains(&ironsmith::Subtype::Treasure),
            name: o.name.to_string(),
        });
        abs.extend(ordered);
    }
    // sortByEvaluateCreature then reverse: ascending, ties reversed.
    for c in &mut categories[8..] {
        c.sort_by_key(|&(_, v)| std::cmp::Reverse(v));
        c.reverse();
    }
    let order: Vec<ObjectId> = categories.iter().flatten().map(|&(id, _)| id).collect();
    abs.sort_by_key(|a| order.iter().position(|&id| id == a.source));
    srcs.sort_by_key(|s| order.iter().position(|&id| id == s.id));
    Some(Board { abs, srcs })
}

fn hand_order(g: &GameState, p: PlayerId, host: ObjectId) -> Vec<u8> {
    let mut max = [0u32; 5];
    for &id in &g.players[p.index()].hand {
        if id == host {
            continue;
        }
        let Some(o) = g.object(id) else { continue };
        if o.is_land() {
            continue;
        }
        let Some(cost) = o.mana_cost.as_deref() else {
            continue;
        };
        for (i, &c) in WUBRG.iter().enumerate() {
            let n = cost
                .pips()
                .iter()
                .filter(|pip| pip.iter().any(|&s| bit(s) == Some(c)))
                .count() as u32;
            max[i] = max[i].max(n);
        }
    }
    let mut idx = vec![0usize, 1, 2, 3, 4];
    idx.sort_by_key(|&i| std::cmp::Reverse(max[i]));
    idx.into_iter()
        .filter(|&i| max[i] > 0)
        .map(|i| WUBRG[i])
        .collect()
}

// sortManaAbilities.
fn sort(
    b: &Board,
    lists: &mut [(Shard, Vec<usize>)],
    common: &[u8],
    preferred: Option<(u8, usize)>,
) {
    let mut ordered: Vec<ObjectId> = vec![];
    for (_, list) in lists.iter() {
        for &a in list {
            let id = b.abs[a].source;
            if !ordered.contains(&id) {
                ordered.push(id);
            }
        }
    }
    let score = |id: ObjectId| b.srcs.iter().find(|s| s.id == id).map_or(0, |s| s.score);
    ordered.sort_by_key(|&id| score(id));
    let pos = |id: ObjectId| ordered.iter().position(|&x| x == id).unwrap() as i32;
    for (shard, list) in lists.iter_mut() {
        let original = list.clone();
        let index = |a: usize| original.iter().position(|&x| x == a).unwrap() as i32;
        let short = shard.short();
        let generic = *shard == Shard::Generic;
        java_sort(list, &mut |&x, &y| {
            let (h1, h2) = (b.abs[x].source, b.abs[y].source);
            let mut pre = pos(h1) - pos(h2);
            if pre != 0 {
                if generic && score(h1) == score(h2) {
                    for &c in common {
                        let (p1, p2) = (b.abs[x].can_produce(c), b.abs[y].can_produce(c));
                        if p1 && !p2 {
                            return 1;
                        }
                        if !p1 && p2 {
                            return -1;
                        }
                    }
                }
                pre += index(x) - index(y);
                return pre;
            }
            let (w1, w2) = (
                b.abs[x].mana_contains(&short),
                b.abs[y].mana_contains(&short),
            );
            if w1 && !w2 {
                return -1;
            }
            if w2 && !w1 {
                return 1;
            }
            b.abs[x].score - b.abs[y].score
        });
        if let Some((color, amount)) = preferred {
            let pref = letter(color);
            let contains = |a: usize| b.abs[a].mana_contains(pref);
            let mut first = list.clone();
            java_sort(&mut first, &mut |&x, &y| {
                if contains(x) {
                    -1
                } else if contains(y) {
                    1
                } else {
                    0
                }
            });
            let mut other = list.clone();
            java_sort(&mut other, &mut |&x, &y| {
                if contains(x) {
                    1
                } else if contains(y) {
                    -1
                } else {
                    0
                }
            });
            let mut result: Vec<usize> = first.into_iter().take(amount).collect();
            for a in other {
                if !result.contains(&a) {
                    result.push(a);
                }
            }
            *list = result;
        }
    }
}

struct Run<'a> {
    g: &'a GameState,
    b: Board,
    hints: Hints,
    host: ObjectId,
    targets: Vec<ObjectId>,
    test: bool,
    used: Vec<ObjectId>,
}

impl Run<'_> {
    fn list<'b>(lists: &'b mut [(Shard, Vec<usize>)], shard: Shard) -> Option<&'b mut Vec<usize>> {
        lists.iter_mut().find(|e| e.0 == shard).map(|e| &mut e.1)
    }

    // chooseManaAbility.
    fn choose(
        &self,
        lists: &mut [(Shard, Vec<usize>)],
        to_pay: Shard,
        exclude: &[usize],
    ) -> Option<usize> {
        let live = Self::list(lists, to_pay)?;
        live.retain(|a| !exclude.contains(a));
        if live.is_empty() {
            return None;
        }
        let b = &self.b;
        let all = live.clone();
        let mut candidates = live.clone();
        if self.hints.snow || self.hints.treasure {
            let mark = |a: usize| {
                let s = b.src(a);
                if self.hints.snow { s.snow } else { s.treasure }
            };
            let mut filtered = candidates.clone();
            java_sort(&mut filtered, &mut |&x, &y| {
                if mark(x) && !mark(y) { -1 } else { 1 }
            });
            if self.hints.snow {
                candidates = filtered;
            } else if mark(filtered[0]) {
                let first = filtered[0];
                live.retain(|&a| a != first);
                candidates = std::iter::once(first).chain(live.iter().copied()).collect();
            }
        }
        for a in candidates {
            let ab = &b.abs[a];
            if ab.source == self.host || (ab.tap && self.used.contains(&ab.source)) {
                continue;
            }
            if self.used.contains(&ab.source) {
                continue;
            }
            if self.hints.skip_enchanted == Some(ab.source) && ab.tap {
                continue;
            }
            if self.hints.attach_target == Some(ab.source) {
                let name = &b.src(a).name;
                let untapped = self
                    .g
                    .battlefield
                    .iter()
                    .filter(|&&id| {
                        g_controls(self.g, id, self.g.current_controller(ab.source))
                            && self
                                .g
                                .object(id)
                                .is_some_and(|o| &o.name.to_string() == name)
                            && !self.g.is_tapped(id)
                    })
                    .count();
                if untapped > 1 {
                    continue;
                }
            }
            if ab.combo
                && !WUBRG.iter().any(|&c| ab.can_produce(c) && to_pay.pays(c))
                && !(ab.can_produce(COLORLESS) && to_pay.pays(COLORLESS))
            {
                continue;
            }
            // Cavern of Souls: generic mana from an uncounterable ability.
            if to_pay == Shard::Generic
                && let Some(pick) = production::chosen_type_payment(
                    self.g,
                    ab.source,
                    self.host,
                    all.iter()
                        .filter(|&&x| !self.used.contains(&b.abs[x].source))
                        .map(|&x| (b.abs[x].source, b.abs[x].index)),
                )
                && let Some(x) = all
                    .iter()
                    .copied()
                    .find(|&x| (b.abs[x].source, b.abs[x].index) == pick)
            {
                return Some(x);
            }
            return Some(a);
        }
        None
    }

    fn color(&self, ab: &Ab, to_pay: Shard, cost: &Cost) -> u8 {
        if ab.any {
            if let Shard::TwoGeneric(c) = to_pay {
                return c;
            }
            return WUBRG.iter().copied().find(|&c| to_pay.pays(c)).unwrap_or(1);
        }
        if ab.combo {
            if let Some(c) = WUBRG
                .iter()
                .copied()
                .find(|&c| to_pay.mask() & c != 0 && ab.can_produce(c))
            {
                return c;
            }
            if let Some(c) = WUBRG
                .iter()
                .copied()
                .find(|&c| ab.can_produce(c) && cost.needs_color(c))
            {
                return c;
            }
            return WUBRG
                .iter()
                .copied()
                .find(|&c| ab.can_produce(c))
                .unwrap_or(1);
        }
        std::iter::once(COLORLESS)
            .chain(WUBRG)
            .find(|&c| ab.can_produce(c) && to_pay.pays(c))
            .or_else(|| {
                std::iter::once(COLORLESS)
                    .chain(WUBRG)
                    .find(|&c| ab.can_produce(c))
            })
            .unwrap_or(COLORLESS)
    }

    fn pay(&mut self, mut cost: Cost, mut life: i32, common: &[u8]) -> Option<Selection> {
        let b = &self.b;
        // adjustManaCostToAvoidNegEffects
        for &c in &self.hints.needed.clone() {
            if !cost.needs_color(c) && cost.count(Shard::Generic) > 0 {
                cost.add(Shard::Mono(c), 1);
                cost.decrease(Shard::Generic);
            }
        }
        // groupAndOrderToPayShards
        let mut lists: Vec<(Shard, Vec<usize>)> = vec![];
        let all: Vec<usize> = (0..b.abs.len()).collect();
        let distinct = cost.distinct();
        if cost.count(Shard::Generic) > 0
            || distinct.iter().any(|s| matches!(s, Shard::TwoGeneric(_)))
        {
            lists.push((Shard::Generic, all.clone()));
        }
        for &shard in &distinct {
            if shard == Shard::Generic {
                continue;
            }
            let mut list = vec![];
            if let Shard::TwoGeneric(c) = shard {
                list.extend(all.iter().copied().filter(|&a| b.abs[a].can_produce(c)));
                list.extend(all.iter().copied());
            } else {
                // HashMap<Integer> iteration: green and colorless share the
                // first bucket, then white, blue, black and red.
                for c in [16, COLORLESS, 1, 2, 4, 8] {
                    if shard.pays(c) {
                        for &a in &all {
                            if b.abs[a].can_produce(c) && !list.contains(&a) {
                                list.push(a);
                            }
                        }
                    }
                }
            }
            lists.push((shard, list));
        }
        // java_sort is exact only below TimSort's 32-element merge threshold.
        if lists.iter().any(|(_, list)| list.len() >= 32) {
            return None;
        }
        sort(b, &mut lists, common, self.hints.preferred);
        let mut selection = Selection::default();
        let mut exclude = vec![];
        let mut phyrexian_life = 2;
        let mut guard = 0;
        while !cost.paid() {
            guard += 1;
            if guard > 64 {
                break;
            }
            // getNextShardToPay
            let mut shards = cost.distinct();
            let size = |s: Shard| lists.iter().find(|e| e.0 == s).map_or(0, |e| e.1.len());
            shards.sort_by_key(|&s| size(s));
            let to_pay = shards
                .iter()
                .copied()
                .fold(None::<Shard>, |best, s| match best {
                    Some(x) if x.priority() >= s.priority() => Some(x),
                    _ => Some(s),
                })
                .unwrap();
            let choice = self.choose(&mut lists, to_pay, &exclude);
            if let Some(a) = choice
                && self.b.abs[a].sac_self
                && self.targets.contains(&self.b.abs[a].source)
            {
                exclude.push(a);
                continue;
            }
            let Some(a) = choice else {
                let Shard::Phyrexian(c) = to_pay else { break };
                if life < phyrexian_life || life <= phyrexian_life {
                    break;
                }
                if self.test {
                    phyrexian_life += 2;
                } else {
                    life -= 2;
                }
                cost.decrease(to_pay);
                selection.life.push(c);
                continue;
            };
            let ab = self.b.abs[a].clone();
            let color = self.color(&ab, to_pay, &cost);
            if let Shard::Hybrid(_) = to_pay {
                selection.hybrid.push((to_pay.mask(), color));
            }
            selection
                .steps
                .push((ab.source, ab.index, color, ab.combo || ab.any));
            self.used.push(ab.source);
            if !self.test {
                life -= ab.self_damage;
            }
            if !cost.pay(color) {
                cost.decrease(to_pay);
            }
            if self.test {
                for (_, list) in lists.iter_mut() {
                    list.retain(|&x| self.b.abs[x].source != ab.source);
                }
            }
        }
        selection.paid = cost.paid();
        Some(selection)
    }
}

fn g_controls(g: &GameState, id: ObjectId, p: Option<PlayerId>) -> bool {
    p.is_some() && g.current_controller(id) == p
}

fn cost_of(request: &ManaPaymentRequest, extra: u32) -> Option<(Cost, i32)> {
    let mut cost = Cost::default();
    let mut life = 0;
    for pip in request.cost.pips() {
        if let [M::Life(n)] = pip.as_slice() {
            life += i32::from(*n);
            continue;
        }
        if let [M::X] = pip.as_slice() {
            if request.x_value > 0 {
                cost.add(Shard::Generic, request.x_value);
            }
            continue;
        }
        let (shard, n) = Shard::of(pip)?;
        if n > 0 {
            cost.add(shard, n);
        }
    }
    if extra > 0 {
        cost.add(Shard::Generic, extra);
    }
    Some((cost, life))
}

/// ComputerUtilMana.payManaCost for this request. `test` selects the
/// canPayManaCost estimate, otherwise the payment itself.
pub(super) fn selection(
    g: &GameState,
    request: &ManaPaymentRequest,
    targets: &[ObjectId],
    extra: u32,
    test: bool,
) -> Option<Selection> {
    if g.players[request.payer.index()].mana_pool.total() > 0 {
        return None;
    }
    let (cost, fixed_life) = cost_of(request, extra)?;
    let mut b = board(g, request)?;
    b.abs
        .retain(|a| !request.preferences.excluded_sources.contains(&a.source));
    let common = if cost.count(Shard::Generic) > 0 {
        hand_order(g, request.payer, request.source)
    } else {
        vec![]
    };
    let life = g.players[request.payer.index()].life - fixed_life;
    let hints = hints(g, request, targets);
    if !test {
        // payManaCost follows canPayManaCost, whose predictManaReplacement
        // marks every chosen ability with a sub-ability as not undoable
        // (GameActionUtil.generatedMana). The real payment scores them so.
        let mut probe = Run {
            g,
            b: Board {
                abs: b.abs.clone(),
                srcs: b.srcs.clone(),
            },
            hints: hints.clone(),
            host: request.source,
            targets: targets.to_vec(),
            test: true,
            used: vec![],
        };
        let chosen = probe.pay(cost.clone(), life, &common)?;
        for (source, index, _, _) in chosen.steps {
            let Some(ab) = b
                .abs
                .iter_mut()
                .find(|a| a.source == source && a.index == index)
            else {
                continue;
            };
            if ab.rider && ab.undoable {
                ab.undoable = false;
                ab.score += 50;
                if let Some(src) = b.srcs.iter_mut().find(|s| s.id == source) {
                    src.score += 50;
                }
            }
        }
    }
    let mut run = Run {
        g,
        b,
        hints,
        host: request.source,
        targets: targets.to_vec(),
        test,
        used: vec![],
    };
    run.pay(cost, life, &common)
}

/// ComputerUtilCost.canPayCost: generic mana the spell needs for cast
/// triggers that ask its caster to pay (AI_SpellsNeedExtraMana). A trigger
/// that counters the spell is skipped when the spell can't be countered.
/// Only a payment the caster makes to keep the spell or a permanent counts:
/// Rhystic Study, whose unpaid branch only helps its controller, carries no
/// such hint in Forge.
pub(super) fn extra_mana(g: &GameState, p: PlayerId, spell: ObjectId) -> u32 {
    use ironsmith::{
        PlayerFilter,
        effects::{CounterEffect, SacrificeEffect, UnlessPaysEffect},
    };
    use ironsmith_core::trigger_model::TriggerKind;
    use ironsmith_core::{ObjectRef, SacrificePlayerEffect};
    let uncounterable = g.object(spell).is_some_and(|o| {
        o.has_static_ability_id(ironsmith::static_abilities::StaticAbilityId::CantBeCountered)
    });
    let mut total = 0;
    for &id in &g.battlefield {
        let Some(o) = g.object(id) else { continue };
        let Some(controller) = g.current_controller(id) else {
            continue;
        };
        for a in o.abilities.iter() {
            let AbilityKind::Triggered(t) = &a.kind else {
                continue;
            };
            let Some(model) = t.trigger.compiled_model() else {
                continue;
            };
            let caster = match &model.kind {
                TriggerKind::SpellCast {
                    filter: None,
                    caster,
                }
                | TriggerKind::SpellCastQualified {
                    filter: None,
                    caster,
                    mana_source_filter: None,
                    timing: None,
                    during_turn: None,
                    min_spells_this_turn: None,
                    exact_spells_this_turn: None,
                    from_not_hand: false,
                } => caster,
                _ => continue,
            };
            let applies = match caster {
                PlayerFilter::Any => true,
                PlayerFilter::Opponent => g.are_opponents(controller, p),
                PlayerFilter::NotYou => controller != p,
                PlayerFilter::You => controller == p,
                _ => false,
            };
            if !applies {
                continue;
            }
            for e in t.effects.segments.iter().flat_map(|s| &s.default_effects) {
                let Some(u) = cards::instruction(e).downcast_ref::<UnlessPaysEffect>() else {
                    continue;
                };
                let caster_pays = matches!(&u.player,
                    PlayerFilter::ControllerOf(ObjectRef::Tagged(t))
                    | PlayerFilter::AliasedControllerOf(ObjectRef::Tagged(t))
                        if t.as_str() == "triggering");
                let punishes = u.effects.iter().any(|e| {
                    let e = cards::instruction(e);
                    e.downcast_ref::<CounterEffect>().is_some()
                        || e.downcast_ref::<SacrificePlayerEffect>().is_some()
                        || e.downcast_ref::<SacrificeEffect>().is_some()
                });
                if !caster_pays || !punishes {
                    continue;
                }
                let counters = u.effects.iter().any(|e| {
                    cards::instruction(e)
                        .downcast_ref::<CounterEffect>()
                        .is_some()
                });
                if counters && uncounterable {
                    continue;
                }
                let costs = u.cost.costs();
                if costs.iter().all(|c| c.is_mana_cost()) {
                    total += costs
                        .iter()
                        .filter_map(|c| c.mana_cost_ref())
                        .map(|m| m.mana_value())
                        .sum::<u32>();
                }
            }
        }
    }
    total
}

/// The refusal of canPayCost when Forge's payment would fail, for the
/// cases the engine pays differently: a tax, Phyrexian mana, an animated
/// Aura host and a targeted source that would be sacrificed.
pub(super) fn declines(g: &GameState, request: &ManaPaymentRequest, targets: &[ObjectId]) -> bool {
    let extra = if request.reason == PaymentReason::CastSpell {
        extra_mana(g, request.payer, request.source)
    } else {
        0
    };
    let special = extra > 0
        || request
            .cost
            .pips()
            .iter()
            .any(|pip| pip.len() > 1 && pip.iter().any(|s| matches!(s, M::Life(_))))
        || {
            let h = hints(g, request, targets);
            h.skip_enchanted.is_some() || h.attach_target.is_some()
        };
    special && selection(g, request, targets, extra, true).is_some_and(|s| !s.paid)
}

/// The payment request that reproduces Forge's choice of sources.
pub(super) fn request(
    g: &GameState,
    request: &ManaPaymentRequest,
    targets: &[ObjectId],
) -> Option<ManaPaymentRequest> {
    let s = selection(g, request, targets, 0, false)?;
    if !s.paid || s.steps.is_empty() {
        return None;
    }
    let mut revised = request.clone();
    revised.preferences.required_activations = s
        .steps
        .iter()
        .map(
            |&(source, ability_index, color, choice)| RequiredManaActivation {
                source,
                ability_index,
                color_restriction: choice.then(|| color_of(color).into_iter().collect()),
            },
        )
        .collect();
    let chosen: Vec<ObjectId> = s.steps.iter().map(|s| s.0).collect();
    for (id, _) in ironsmith::mana_payment::manual_mana_abilities(g, request) {
        if !chosen.contains(&id) && !revised.preferences.excluded_sources.contains(&id) {
            revised.preferences.excluded_sources.push(id);
        }
    }
    // Phyrexian pips that were not announced: the last pips of each color.
    let pips = ironsmith::mana_payment::mana_payment_expanded_pips(g, request);
    for &c in &s.life {
        if let Some((i, _)) = pips.iter().enumerate().rev().find(|(i, pip)| {
            pip.len() > 1
                && pip.iter().any(|s| matches!(s, M::Life(_)))
                && pip.iter().any(|&s| bit(s) == Some(c))
                && !revised
                    .preferences
                    .required_life_pips
                    .contains(&ManaPipId(*i as u32))
        }) {
            revised
                .preferences
                .required_life_pips
                .push(ManaPipId(i as u32));
        }
    }
    revised.preferences.normalize();
    Some(revised)
}

/// The decision hook: replan the engine's payment with Forge's sources.
pub(super) fn reorder(
    g: &GameState,
    c: &ManaPaymentContext,
    targets: &[ObjectId],
) -> Option<ManaPaymentResponse> {
    let prefs = &c.request.preferences;
    if !c.plan.payable
        || !prefs.required_activations.is_empty()
        || !prefs.required_sources.is_empty()
        || !prefs.required_alternatives.is_empty()
        || !matches!(
            c.request.reason,
            PaymentReason::CastSpell | PaymentReason::ActivateAbility
        )
    {
        return None;
    }
    let revised = request(g, &c.request, targets)?;
    let plan = plan_first_mana_payment(g, &revised).ok()?;
    let same = |a: &[ObjectId], b: &[ObjectId]| {
        let (mut a, mut b) = (a.to_vec(), b.to_vec());
        a.sort();
        b.sort();
        a == b
    };
    let old: Vec<_> = c.plan.mana_ability_steps.iter().map(|s| s.source).collect();
    let new: Vec<_> = plan.mana_ability_steps.iter().map(|s| s.source).collect();
    let old_abilities: Vec<_> = c
        .plan
        .mana_ability_steps
        .iter()
        .map(|s| (s.source, s.ability_index))
        .collect();
    let new_abilities: Vec<_> = plan
        .mana_ability_steps
        .iter()
        .map(|s| (s.source, s.ability_index))
        .collect();
    if same(&old, &new)
        && old_abilities.len() == new_abilities.len()
        && {
            let mut a = old_abilities.clone();
            let mut b = new_abilities.clone();
            a.sort();
            b.sort();
            a == b
        }
        && plan.life_to_pay == c.plan.life_to_pay
    {
        return None;
    }
    Some(ManaPaymentResponse::Replan {
        preferences: revised.preferences,
    })
}

/// HybridChoice prompts: pay a Phyrexian pip with mana when Forge's payment
/// finds a source, and a hybrid pip with the color its source produces.
pub(super) fn hybrid(
    g: &GameState,
    c: &SelectOptionsContext,
    targets: &[ObjectId],
) -> Option<usize> {
    let rest = c.description.strip_prefix("Choose how to pay pip ")?;
    let n: usize = rest.split(' ').next()?.parse().ok()?;
    let source = c.source?;
    let o = g.object(source)?;
    let cost = o.mana_cost.as_deref()?.clone();
    let pip = cost.pips().get(n.checked_sub(1)?)?.clone();
    let request = ManaPaymentRequest::new(c.player, source, PaymentReason::CastSpell, cost.clone());
    let s = selection(g, &request, targets, 0, false)?;
    let label = |sym: M| -> String {
        match sym {
            M::White => "{W}".into(),
            M::Blue => "{U}".into(),
            M::Black => "{B}".into(),
            M::Red => "{R}".into(),
            M::Green => "{G}".into(),
            M::Colorless => "{C}".into(),
            M::Generic(k) => format!("{{{k}}}"),
            M::Life(k) => format!("{k} life"),
            _ => "?".into(),
        }
    };
    let find = |sym: M| {
        c.options
            .iter()
            .find(|o| o.legal && o.description.starts_with(&label(sym)))
            .map(|o| o.index)
    };
    if let Some(life) = pip.iter().copied().find(|s| matches!(s, M::Life(_))) {
        let color = pip.iter().copied().find_map(bit)?;
        // Mana pays the earliest pips of a color; life pays the rest.
        let rank = cost.pips()[..n - 1]
            .iter()
            .filter(|p| {
                p.len() > 1 && p.contains(&life) && p.iter().any(|&s| bit(s) == Some(color))
            })
            .count();
        let total = cost
            .pips()
            .iter()
            .filter(|p| {
                p.len() > 1 && p.contains(&life) && p.iter().any(|&s| bit(s) == Some(color))
            })
            .count();
        let by_life = s.life.iter().filter(|&&x| x == color).count();
        let symbol = pip.iter().copied().find(|&s| bit(s) == Some(color))?;
        return if rank >= total - by_life.min(total) {
            find(life)
        } else {
            find(symbol)
        };
    }
    let mask = pip.iter().filter_map(|&s| bit(s)).fold(0, |a, b| a | b);
    let index = cost.pips()[..n - 1]
        .iter()
        .filter(|p| {
            p.iter().filter_map(|&s| bit(s)).fold(0, |a, b| a | b) == mask && p.len() == pip.len()
        })
        .count();
    let (_, color) = s.hybrid.iter().filter(|h| h.0 == mask).nth(index)?;
    let symbol = pip.iter().copied().find(|&s| bit(s) == Some(*color))?;
    find(symbol)
}

/// Remember the targets announced for a spell or ability until its payment.
pub(super) fn note_targets(
    memory: &mut Memory,
    c: &ironsmith::decisions::context::TargetsContext,
    answer: &[ironsmith::Target],
) {
    let ids = answer
        .iter()
        .filter_map(|t| match t {
            ironsmith::Target::Object(id) => Some(*id),
            _ => None,
        })
        .collect();
    memory.chosen_targets = Some((c.source, ids));
}

pub(super) fn targets(memory: &Memory, source: ObjectId) -> Vec<ObjectId> {
    match &memory.chosen_targets {
        Some((id, targets)) if *id == source => targets.clone(),
        _ => vec![],
    }
}
