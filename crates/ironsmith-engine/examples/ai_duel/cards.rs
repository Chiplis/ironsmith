//! Name-independent features of one compiled face. No game, hand, shuffle,
//! translated text, registry key or object identity is an input.
use ironsmith::{
    AbilityKind, CardDefinition, CardType, ChooseSpec, Color, Effect, Object, ObjectId,
    PlayerFilter, PlayerId, PtValue, TotalCost, Value, Zone, effects::*, mana::ManaSymbol,
    resolution::ResolutionProgram,
};
use serde_json::json;
use std::collections::BTreeMap;
use std::io::{self, BufRead, Write};

pub const SCHEMA: &str = "ironsmith-card-features-v1";
pub type Features = BTreeMap<String, f32>;

// Tags and instruction ids are metadata. Do not peel optional or modal branches.
fn instruction(mut e: &Effect) -> &Effect {
    for _ in 0..32 {
        let Some(inner) = e.transparent_child_effect() else {
            break;
        };
        e = inner;
    }
    e
}

/// Only a single direct instruction can use the historical burn/trick adapter.
/// An optional, triggered, modal or self-replacing effect isn't guaranteed.
fn single(o: &Object) -> Option<&Effect> {
    let [segment] = o.spell_effect.as_ref()?.segments.as_slice() else {
        return None;
    };
    let [effect] = segment.default_effects.as_slice() else {
        return None;
    };
    segment
        .self_replacements
        .is_empty()
        .then(|| instruction(effect))
}
pub fn direct_damage(o: &Object) -> Option<i32> {
    let e = single(o)?.downcast_ref::<DealDamageEffect>()?;
    if !e.target.is_target() || !e.target.is_single() {
        return None;
    }
    i32::try_from(e.amount.constant_integer()?)
        .ok()
        .filter(|&n| n > 0)
}

// The compiler can express a temporary boost as a layer modification.
// Only the isolated, unconditional form enters the one-trick planner.
fn boost(e: &Effect) -> Option<(&ChooseSpec, Option<i64>, Option<i64>, bool)> {
    use ironsmith::Modification as M;
    use ironsmith::effects::continuous::{ApplyContinuousEffect, RuntimeModification as R};
    if let Some(x) = e.downcast_ref::<ModifyPowerToughnessEffect>() {
        return Some((
            &x.target,
            x.power.constant_integer(),
            x.toughness.constant_integer(),
            x.duration == ironsmith::Until::EndOfTurn,
        ));
    }
    let x = e.downcast_ref::<ApplyContinuousEffect>()?;
    if x.condition.is_some() || !x.additional_modifications.is_empty() {
        return None;
    }
    let (p, t) = match (&x.modification, x.runtime_modifications.as_slice()) {
        (Some(M::ModifyPowerToughness { power, toughness }), []) => {
            (Some(*power as i64), Some(*toughness as i64))
        }
        (Some(M::ModifyPowerToughnessValue { power, toughness }), [])
        | (None, [R::ModifyPowerToughness { power, toughness }]) => {
            (power.constant_integer(), toughness.constant_integer())
        }
        _ => return None,
    };
    Some((
        x.target_spec.as_ref()?,
        p,
        t,
        x.until == ironsmith::Until::EndOfTurn,
    ))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trick {
    Pump,
    Burn,
}
pub fn trick(o: &Object) -> Option<Trick> {
    if !o.card_types.contains(&CardType::Instant) {
        return None;
    }
    let cost = o.mana_cost.as_ref()?.mana_value();
    let e = single(o)?;
    if cost == 1
        && let Some((target, Some(3), Some(3), true)) = boost(e)
        && target == &ChooseSpec::target_creature()
    {
        return Some(Trick::Pump);
    }
    if cost == 2
        && direct_damage(o) == Some(3)
        && e.downcast_ref::<DealDamageEffect>()?.target == ChooseSpec::target_creature()
    {
        return Some(Trick::Burn);
    }
    None
}

#[derive(Default)]
struct Encoder(Features);
impl Encoder {
    fn add(&mut self, key: impl Into<String>, n: f32) {
        if n != 0. {
            *self.0.entry(key.into()).or_default() += n;
        }
    }
    fn flag(&mut self, key: impl Into<String>) {
        self.add(key, 1.)
    }
    fn amount(&mut self, key: &str, v: &Value) {
        match v.constant_integer() {
            Some(n) => self.add(key, n as f32),
            None => self.flag(format!("{key}.dynamic")),
        }
    }
    fn player(&mut self, key: &str, p: &PlayerFilter) {
        let side = match p {
            PlayerFilter::You => "self",
            PlayerFilter::Opponent => "opponent",
            PlayerFilter::Any => "any",
            PlayerFilter::NotYou => "other",
            _ => "context",
        };
        self.flag(format!("{key}.player.{side}"));
    }
    fn choice(&mut self, key: &str, spec: &ChooseSpec) {
        if spec.is_target() {
            self.flag(format!("{key}.target"))
        }
        if spec.is_all() {
            self.flag(format!("{key}.all"))
        }
        match spec.base() {
            ChooseSpec::AnyTarget | ChooseSpec::AnyOtherTarget => {
                self.flag(format!("{key}.any_target"))
            }
            ChooseSpec::Player(p)
            | ChooseSpec::EachPlayer(p)
            | ChooseSpec::PlayerOrPlaneswalker(p) => self.player(key, p),
            ChooseSpec::Object(f) | ChooseSpec::All(f) | ChooseSpec::ObjectOrPlayer(f, _) => {
                self.flag(format!("{key}.object"));
                if let Some(zone) = f.zone {
                    self.flag(format!("{key}.zone.{}", zone.name()))
                }
                if let Some(p) = &f.controller {
                    self.player(&format!("{key}.controller"), p)
                }
                for t in &f.card_types {
                    self.flag(format!("{key}.type.{}", t.name()))
                }
                for t in &f.excluded_card_types {
                    self.flag(format!("{key}.exclude.{}", t.name()))
                }
                for t in &f.subtypes {
                    self.flag(format!("{key}.subtype.{t}"))
                }
                if let ChooseSpec::ObjectOrPlayer(_, p) = spec.base() {
                    self.player(key, p)
                }
            }
            ChooseSpec::Source => self.flag(format!("{key}.source")),
            _ => self.flag(format!("{key}.context")),
        }
    }
    fn effect(&mut self, source: &str, e: &Effect, depth: usize) {
        // Keys come from the executor registry, including effects with no
        // specialized numeric decoder. Preserve provenance for child actions.
        let e = instruction(e);
        let kind = e.0.effect_kind().wire_name();
        let key = format!("{source}.{kind}");
        self.flag(format!("effect.{kind}"));
        self.flag(&key);
        if let Some(p) = e.target_selection_profile() {
            self.choice(&key, p.spec);
            self.add(format!("{key}.min_targets"), p.min_targets as f32);
            match p.max_targets {
                Some(n) => self.add(format!("{key}.max_targets"), n as f32),
                None => self.flag(format!("{key}.unbounded")),
            }
            if p.distribution_value.is_some() {
                self.flag(format!("{key}.divided"))
            }
        }
        if e.modal_effect_spec().is_some() {
            self.flag(format!("{key}.modal"))
        }
        if e.mana_production().is_some() {
            self.flag(format!("{source}.produces_mana"))
        }
        let amount = format!("{key}.amount");
        if let Some(x) = e.downcast_ref::<DealDamageEffect>() {
            self.amount(&amount, &x.amount);
            if x.unpreventable {
                self.flag(format!("{key}.unpreventable"))
            }
        } else if let Some((_, p, t, temporary)) = boost(e) {
            for (axis, v) in [("power", p), ("toughness", t)] {
                if let Some(n) = v {
                    self.add(format!("{key}.{axis}"), n as f32);
                    self.add(format!("{source}.stat_change.{axis}"), n as f32);
                } else {
                    self.flag(format!("{key}.{axis}.dynamic"))
                }
            }
            if temporary {
                self.flag(format!("{key}.until_end_of_turn"))
            }
        } else if let Some(x) = e.downcast_ref::<DrawCardsEffect>() {
            self.amount(&amount, &x.count);
            self.player(&key, &x.player);
        } else if let Some(x) = e.downcast_ref::<DiscardEffect>() {
            self.amount(&amount, &x.count);
            self.player(&key, &x.player);
        } else if let Some(x) = e.downcast_ref::<ScryEffect>() {
            self.amount(&amount, &x.count);
            self.player(&key, &x.player);
        } else if let Some(x) = e.downcast_ref::<MillEffect>() {
            self.amount(&amount, &x.count);
            self.player(&key, &x.player);
        } else if let Some(x) = e.downcast_ref::<GainLifeEffect>() {
            self.amount(&amount, &x.amount);
            self.choice(&format!("{key}.recipient"), &x.player);
        } else if let Some(x) = e.downcast_ref::<LoseLifeEffect>() {
            self.amount(&amount, &x.amount);
            self.choice(&format!("{key}.recipient"), &x.player);
        } else if let Some(x) = e.downcast_ref::<PutCountersEffect>() {
            self.amount(&amount, &x.amount);
            self.flag(format!("{key}.counter.{}", x.counter_type.description()));
        } else if let Some(x) = e.downcast_ref::<RemoveCountersEffect>() {
            self.amount(&amount, &x.count);
            self.flag(format!("{key}.counter.{}", x.counter_type.description()));
        } else if let Some(x) = e.downcast_ref::<CreateTokenEffect>() {
            self.amount(&amount, &x.count);
            for ty in &x.token.card.card_types {
                self.flag(format!("{key}.type.{}", ty.name()))
            }
            if let Some(pt) = &x.token.card.power_toughness {
                self.add(format!("{key}.power"), pt.power.base_value() as f32);
                self.add(format!("{key}.toughness"), pt.toughness.base_value() as f32);
            }
        }
        e.visit_child_effects(&mut |child| {
            if depth >= 32 {
                self.flag("effect.truncated");
                return;
            }
            let scope = if depth == 0 {
                format!("{source}.child")
            } else {
                source.to_owned()
            };
            self.effect(&scope, child, depth + 1)
        });
    }
    fn program(&mut self, source: &str, p: &ResolutionProgram) {
        for segment in &p.segments {
            for e in &segment.default_effects {
                self.effect(source, e, 0)
            }
            for branch in &segment.self_replacements {
                for e in &branch.replacement_effects {
                    self.effect(&format!("{source}.replacement"), e, 0)
                }
            }
        }
    }
    fn costs(&mut self, source: &str, total: &TotalCost) {
        if let Some(choices) = total.as_one_of() {
            self.flag(format!("{source}.choice"));
            for c in choices {
                self.costs(source, c)
            }
            return;
        }
        for c in total.costs() {
            self.flag(format!("{source}.component"));
            // Keep payment instructions separate from the rewards of resolution.
            if let Some(e) = c.effect_ref() {
                self.effect(source, e, 0)
            }
            if let Some(m) = c.mana_cost_ref() {
                self.add(format!("{source}.mana"), m.mana_value() as f32)
            }
            if let Some(n) = c.life_amount() {
                self.add(format!("{source}.life"), n as f32)
            }
            for (id, yes) in [
                ("tap", c.requires_tap()),
                ("discard", c.is_discard()),
                ("sacrifice", c.is_sacrifice() || c.is_sacrifice_self()),
                ("remove_counters", c.is_remove_counters()),
                ("dynamic", c.dynamic_mana_cost_ref().is_some()),
            ] {
                if yes {
                    self.flag(format!("{source}.{id}"))
                }
            }
        }
    }
    fn ability(&mut self, a: &ironsmith::Ability) {
        let kind = match &a.kind {
            AbilityKind::Static(s) => {
                let id = s.id();
                self.flag(format!("static.{id:?}"));
                if let Some(anthem) = s.anthem_payload() {
                    for (axis, v) in [("power", &anthem.power), ("toughness", &anthem.toughness)] {
                        match v {
                            ironsmith_core::AnthemValue::Fixed(n) => {
                                self.add(format!("static.Anthem.{axis}"), *n as f32)
                            }
                            _ => self.flag(format!("static.Anthem.{axis}.dynamic")),
                        }
                    }
                    if let Some(filter) = &anthem.filter {
                        self.choice("static.Anthem", &ChooseSpec::All(filter.clone()));
                    }
                    if anthem.condition.is_some() {
                        self.flag("static.Anthem.conditional")
                    }
                }
                if let Some(grant) = s.granted_inline_ability() {
                    match &grant.kind {
                        AbilityKind::Static(k) => self.flag(format!("static.grants.{:?}", k.id())),
                        AbilityKind::Activated(x) => {
                            self.program("static.grants.activated", &x.effects)
                        }
                        AbilityKind::Triggered(x) => {
                            self.program("static.grants.triggered", &x.effects)
                        }
                    }
                }
                if s.modifies_costs() {
                    self.flag("static.modifies_costs")
                }
                if id.is_keyword() {
                    self.flag("static.keyword")
                }
                if id.affects_combat() {
                    self.flag("static.combat")
                }
                if id.generates_continuous_effects() {
                    self.flag("static.continuous")
                }
                "static"
            }
            AbilityKind::Triggered(t) => {
                if let Some(k) = t.trigger.event_kind() {
                    self.flag(format!("triggered.event.{k:?}"))
                }
                if t.intervening_if.is_some() {
                    self.flag("triggered.conditional")
                }
                for choice in &t.choices {
                    self.choice("triggered.choice", choice)
                }
                self.program("triggered", &t.effects);
                "triggered"
            }
            AbilityKind::Activated(act) => {
                if a.is_mana_ability() {
                    self.flag("activated.mana")
                }
                if act.is_loyalty_ability {
                    self.flag("activated.loyalty")
                }
                if let Some(k) = act.keyword.and_then(|k| k.official_keyword()) {
                    self.flag(format!("activated.keyword.{k}"))
                }
                if act.timing == ironsmith::ability::ActivationTiming::SorcerySpeed {
                    self.flag("activated.sorcery_speed")
                }
                if let Some(outputs) = &act.mana_output {
                    for sym in outputs {
                        self.flag(format!("activated.output.{sym:?}"))
                    }
                }
                self.costs("activated.cost", &act.mana_cost);
                for choice in &act.choices {
                    self.choice("activated.choice", choice)
                }
                self.program("activated", &act.effects);
                "activated"
            }
        };
        self.flag(format!("ability.{kind}"));
        for zone in &a.functional_zones {
            self.flag(format!("{kind}.zone.{}", zone.name()))
        }
    }
}

pub fn features(o: &Object) -> Features {
    let mut f = Encoder::default();
    for t in o.card_types.iter() {
        f.flag(format!("type.{}", t.name()))
    }
    for t in o.subtypes.iter() {
        f.flag(format!("subtype.{t}"));
        if o.is_land()
            && let Some(a) = ironsmith::Ability::basic_land_mana(*t)
            && let AbilityKind::Activated(act) = a.kind
            && let Some(outputs) = act.mana_output
        {
            for sym in outputs {
                f.flag(format!("intrinsic.output.{sym:?}"))
            }
        }
    }
    for t in o.supertypes.iter() {
        f.flag(format!("supertype.{}", t.name()))
    }
    let colors = o.colors();
    for c in Color::ALL {
        if colors.contains(c) {
            f.flag(format!("color.{}", c.name()))
        }
    }
    if let Some(cost) = &o.mana_cost {
        f.flag("has_mana_cost");
        f.add("mana_value", cost.mana_value() as f32);
        for pip in cost.pips() {
            if pip.len() > 1 {
                f.flag("mana.hybrid")
            }
            for symbol in pip {
                match symbol {
                    ManaSymbol::Generic(n) => f.add("mana.generic", *n as f32),
                    ManaSymbol::Life(n) => f.add("mana.life", *n as f32),
                    s => f.flag(format!("mana.{s:?}")),
                }
            }
        }
    }
    for (key, value) in [("power", o.base_power), ("toughness", o.base_toughness)] {
        if let Some(v) = value {
            f.add(key, v.base_value() as f32);
            if !matches!(v, PtValue::Fixed(_)) {
                f.flag(format!("{key}.dynamic"))
            }
        }
    }
    f.add("loyalty", o.base_loyalty.unwrap_or_default() as f32);
    f.add("defense", o.base_defense.unwrap_or_default() as f32);
    f.add("hand_modifier", o.hand_modifier as f32);
    f.add("life_modifier", o.life_modifier as f32);
    if o.other_face.is_some() {
        f.flag("linked_face")
    }
    if o.aura_attach_filter.is_some() {
        f.flag("aura")
    }
    if o.has_fuse {
        f.flag("fuse")
    }
    f.add("optional_costs", o.optional_costs.len() as f32);
    for cost in o.optional_costs.iter() {
        use ironsmith_core::OptionalCostKind;
        match &cost.kind {
            OptionalCostKind::AlternativeCast(_) => f.flag("optional.alternative"),
            OptionalCostKind::CustomUnsupported(_) => f.flag("optional.unknown"),
            k => f.flag(format!("optional.{k:?}")),
        }
        if cost.repeatable {
            f.flag("optional.repeatable")
        }
        f.costs("optional.cost", &cost.cost);
    }
    f.costs("additional_cost", &o.additional_cost);
    for alt in o.alternative_casts.iter() {
        f.flag("alternative");
        f.flag(format!("alternative.zone.{}", alt.cast_from_zone().name()));
        use ironsmith::AlternativeCastingMethod as Method;
        let method = match alt {
            Method::Dash { .. } => "Dash",
            Method::Blitz { .. } => "Blitz",
            Method::Warp { .. } => "Warp",
            Method::Plot { .. } => "Plot",
            Method::Suspend { .. } => "Suspend",
            Method::Disturb { .. } => "Disturb",
            Method::Overload { .. } => "Overload",
            Method::Cleave { .. } => "Cleave",
            Method::Awaken { .. } => "Awaken",
            Method::Flashback { .. } => "Flashback",
            Method::Harmonize { .. } => "Harmonize",
            Method::Retrace { .. } => "Retrace",
            Method::JumpStart { .. } => "JumpStart",
            Method::Escape { .. } => "Escape",
            Method::Madness { .. } => "Madness",
            Method::Miracle { .. } => "Miracle",
            Method::FlashWithAdditionalCost { .. } => "FlashWithAdditionalCost",
            Method::Foretell { .. } => "Foretell",
            Method::Composed { .. } => "Composed",
            Method::FromZone { .. } => "FromZone",
            Method::Trap { .. } => "Trap",
            Method::Bestow { .. } => "Bestow",
            Method::Mutate { .. } => "Mutate",
            Method::BeamMeUp { .. } => "BeamMeUp",
        };
        f.flag(format!("alternative.{method}"));
        if let Some(cost) = alt.total_cost() {
            f.costs("alternative.cost", cost)
        } else if let Some(m) = alt.mana_cost() {
            f.add("alternative.cost.mana", m.mana_value() as f32)
        }
        if let Some(cost) = alt.additional_cost() {
            f.costs("alternative.additional", cost)
        }
        if alt.cast_condition().is_some() {
            f.flag("alternative.conditional")
        }
        for effects in [
            alt.overload_effects(),
            alt.cleave_effects(),
            alt.awaken_effects(),
        ]
        .into_iter()
        .flatten()
        {
            for e in effects {
                f.effect("alternative", e, 0)
            }
        }
    }
    if let Some(p) = &o.spell_effect {
        f.program("spell", p)
    }
    if let Some(n) = direct_damage(o) {
        f.flag("direct_damage");
        f.add("direct_damage.amount", n as f32)
    }
    for a in o.abilities.iter() {
        f.ability(a)
    }
    f.0
}

pub fn face(d: &CardDefinition) -> Object {
    Object::from_card_definition(
        ObjectId::from_raw(0),
        d,
        PlayerId::from_index(0),
        Zone::Hand,
    )
}
pub fn encode() -> Result<(), String> {
    let mut out = io::BufWriter::new(io::stdout().lock());
    for (i, line) in io::stdin().lock().lines().enumerate() {
        let input: serde_json::Value = serde_json::from_str(&line.map_err(|e| e.to_string())?)
            .map_err(|e| format!("line {}: {e}", i + 1))?;
        let field = |k: &str| {
            input[k]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| format!("line {}: missing {k}", i + 1))
        };
        let name = field("name")?;
        let d =
            ironsmith_compiler_runtime::compile_to_runtime_definition(name, field("text")?, false)
                .map_err(|e| format!("line {}: {e}", i + 1))?;
        if ironsmith::cards::generated_definition_has_unimplemented_content(&d) {
            return Err(format!("line {}: incomplete definition", i + 1));
        }
        writeln!(
            out,
            "{}",
            json!({"schema":SCHEMA,"name":name,"features":features(&face(&d))})
        )
        .map_err(|e| e.to_string())?;
    }
    out.flush().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Agent, CardDefinitionBuilder, CardId, Seat,
        interaction::{Belief, Lists},
        policy::{CARD_SCHEMA, Model, SPELL_SCHEMA},
    };
    use ironsmith::{
        CastingMethod, GameState,
        decision::{DecisionMaker, LegalAction},
        decisions::context::PriorityContext,
    };
    fn compiled(name: &str, text: &str) -> CardDefinition {
        ironsmith_compiler_runtime::compile_to_runtime_definition(name, text, false).unwrap()
    }
    #[test]
    fn type_flags_are_exhaustive_and_independent() {
        assert!(CardType::ALL.len() >= 15);
        for &ty in CardType::ALL {
            let d = CardDefinitionBuilder::new(CardId::new(), "Test")
                .card_types(vec![ty])
                .build();
            let f = features(&face(&d));
            assert_eq!(f[&format!("type.{}", ty.name())], 1.);
            assert_eq!(f.keys().filter(|s| s.starts_with("type.")).count(), 1);
        }
    }
    #[test]
    fn spell_payload_beats_cost_label_and_rules_text() {
        let mut d = compiled("Study", "Mana cost: {2}{U}\nType: Sorcery\nDraw two cards.");
        let first = features(&face(&d));
        assert_eq!(first["spell.DrawCardsEffect.amount"], 2.);
        assert_eq!(direct_damage(&face(&d)), None);
        d.card.name = "A different card".into();
        d.canonical_text = "Deal 9 damage.".into();
        assert_eq!(features(&face(&d)), first);
        d.spell_effect = Some(vec![Effect::deal_damage(5, ChooseSpec::AnyTarget)].into());
        assert_eq!(direct_damage(&face(&d)), Some(5));
        d.spell_effect = Some(vec![Effect::deal_damage(Value::X, ChooseSpec::AnyTarget)].into());
        assert_eq!(direct_damage(&face(&d)), None);
        assert_eq!(
            features(&face(&d))["spell.DealDamageEffect.amount.dynamic"],
            1.
        );
    }
    #[test]
    fn compiler_tags_do_not_change_damage_or_targets() {
        let d = compiled(
            "Spark",
            "Mana cost: {2}{R}\nType: Sorcery\nSpark deals 1 damage to any target.",
        );
        let o = face(&d);
        assert_eq!(direct_damage(&o), Some(1));
        let f = features(&o);
        assert_eq!(f["spell.DealDamageEffect.amount"], 1.);
        assert_eq!(f["spell.DealDamageEffect.any_target"], 1.);
        let f = features(&face(&compiled(
            "Study",
            "Type: Artifact Creature — Construct\nPower/Toughness: 2/3\nFlying\nWhen this creature enters, draw a card.",
        )));
        for k in [
            "type.creature",
            "type.artifact",
            "static.Flying",
            "triggered.event.Enters",
            "triggered.DrawCardsEffect.amount",
        ] {
            assert_eq!(f[k], 1.);
        }
        assert!(!f.contains_key("spell.DrawCardsEffect"));
    }
    #[test]
    fn nested_and_replacement_instructions_are_not_unconditional() {
        let mut d = compiled("Option", "Type: Sorcery\nDraw a card.");
        let burn = Effect::deal_damage(4, ChooseSpec::AnyTarget);
        d.spell_effect = Some(vec![Effect::may(vec![burn.clone()])].into());
        assert_eq!(direct_damage(&face(&d)), None);
        let f = features(&face(&d));
        assert_eq!(f["spell.child.DealDamageEffect.amount"], 4.);
        assert!(!f.contains_key("spell.DealDamageEffect.amount"));
        let mut program = ResolutionProgram::from_effects(vec![burn]);
        program.segments[0].self_replacements.push(
            ironsmith::resolution::SelfReplacementBranch::new(
                ironsmith::ConditionExpr::YourTurn,
                vec![Effect::draw(1)],
            ),
        );
        d.spell_effect = Some(program);
        assert_eq!(direct_damage(&face(&d)), None);
        assert_eq!(
            features(&face(&d))["spell.replacement.DrawCardsEffect.amount"],
            1.
        );
    }
    #[test]
    fn lands_abilities_and_alternative_costs_distinguish_costs_from_effects() {
        let plain = compiled("Field", "Type: Basic Land — Plains");
        assert_eq!(features(&face(&plain))["intrinsic.output.White"], 1.);
        let mana = compiled("Stone", "Type: Artifact\n{T}: Add {G}.");
        let f = features(&face(&mana));
        for key in [
            "activated.mana",
            "activated.cost.tap",
            "activated.output.Green",
        ] {
            assert_eq!(f[key], 1.)
        }
        let walker = compiled(
            "Adept",
            "Type: Planeswalker — Jace\nLoyalty: 4\n+1: Draw a card.",
        );
        let f = features(&face(&walker));
        assert_eq!(f["loyalty"], 4.);
        assert_eq!(f["activated.loyalty"], 1.);
        assert_eq!(f["activated.DrawCardsEffect.amount"], 1.);
        let cards = crate::interaction::deck(true);
        assert_eq!(features(&face(&cards[35]))["alternative.Warp"], 1.);
        assert_eq!(features(&face(&cards[29]))["alternative.BeamMeUp"], 1.);
    }
    #[test]
    fn compiled_boost_and_native_boost_share_features() {
        let c = compiled(
            "Growth",
            "Mana cost: {G}\nType: Instant\nTarget creature gets +3/+3 until end of turn.",
        );
        let d = compiled(
            "Rift",
            "Mana cost: {1}{R}\nType: Instant\nRift deals 3 damage to target creature.",
        );
        let cards = crate::interaction::deck(true);
        for o in [face(&c), face(&cards[22])] {
            let f = features(&o);
            assert_eq!(f.get("spell.stat_change.power"), Some(&3.), "{f:?}");
            assert_eq!(f.get("spell.stat_change.toughness"), Some(&3.));
            assert_eq!(trick(&o), Some(Trick::Pump));
        }
        assert_eq!(trick(&face(&d)), Some(Trick::Burn));
        let global = compiled(
            "Rally",
            "Type: Enchantment\nCreatures you control get +1/+1.",
        );
        assert_eq!(features(&face(&global))["static.Anthem.power"], 1.);
    }

    #[test]
    fn only_compiled_tricks_contribute_to_odds() {
        let cards = crate::interaction::deck(true);
        let mut pump = cards[22].clone();
        let mut removal = cards[39].clone();
        pump.card.name = "Unknown boost".into();
        removal.card.name = "Unknown removal".into();
        let decoy = compiled("Flare", "Mana cost: {1}{U}\nType: Instant\nDraw a card.");
        assert_eq!(trick(&face(&pump)), Some(Trick::Pump));
        assert_eq!(trick(&face(&removal)), Some(Trick::Burn));
        assert_eq!(trick(&face(&decoy)), None);
        let deck = [pump, removal, decoy];
        let lists = Lists::new([&cards, &deck]);
        let mut g = GameState::new(vec!["a".into(), "b".into()], 20);
        let b = PlayerId::from_index(1);
        g.create_object_from_definition(&deck[2], b, Zone::Hand);
        for d in &deck[..2] {
            g.create_object_from_definition(d, b, Zone::Library);
        }
        let odds = Belief::odds(&g, &lists, 1, 2);
        for p in &odds[..3] {
            assert!((p - 1. / 3.).abs() < 1e-6)
        }
        assert!(odds[3] < 1e-6);
    }
    #[test]
    fn priority_can_distinguish_equal_cost_programs_without_hidden_information() {
        let net = |schema: &str, n| json!({"schema":schema,"input":vec![vec![0.;n];32],"bias":([0.;32]),"output":([0.;32]),"checks":[[vec![0.;n],0.]]});
        let mut data = net(SPELL_SCHEMA, 28);
        let mut head = net(CARD_SCHEMA, 29);
        head["columns"] = json!(["spell.DrawCardsEffect.amount"]);
        head["features"] = json!(SCHEMA);
        head["input"][0][28] = json!(1.);
        head["output"][0] = json!(1.);
        data["card_priority"] = head;
        let model = Model::parse(&data).unwrap();
        let cards = ["Gain 2 life.", "Draw two cards."].map(|instruction| {
            compiled(
                "Study",
                &format!("Mana cost: {{2}}{{U}}\nType: Sorcery\n{instruction}"),
            )
        });
        for hidden in 0..2 {
            let mut g = GameState::new(vec!["a".into(), "b".into()], 20);
            let [a, b] = [0, 1].map(PlayerId::from_index);
            let ids = cards
                .each_ref()
                .map(|d| g.create_object_from_definition(d, a, Zone::Hand));
            g.create_object_from_definition(&cards[hidden], b, Zone::Hand);
            g.create_object_from_definition(&cards[1 - hidden], b, Zone::Library);
            let actions = ids.map(|spell_id| LegalAction::CastSpell {
                spell_id,
                from_zone: Zone::Hand,
                casting_method: CastingMethod::Normal,
            });
            let ctx = PriorityContext::new(&g, a, actions.to_vec()).unwrap();
            let mut agent = Agent::new([Seat::Network(&model); 2], 0, false);
            assert_eq!(agent.decide_priority(&g, &ctx), actions[1]);
        }
        data["card_priority"]["columns"] = json!(["x", "x"]);
        assert!(Model::parse(&data).is_err());
    }
}
