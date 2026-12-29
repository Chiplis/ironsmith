use super::*;

fn normalize_symbol_case(text: &str) -> String {
    let mut normalized = String::with_capacity(text.len());
    let mut in_symbol = false;
    for character in text.chars() {
        match character {
            '{' => {
                in_symbol = true;
                normalized.push(character);
            }
            '}' => {
                in_symbol = false;
                normalized.push(character);
            }
            _ if in_symbol => normalized.push(character.to_ascii_uppercase()),
            _ => normalized.push(character),
        }
    }
    normalized
}

/// Controller of source controls the permanent attached to source.
#[derive(Debug, Clone, PartialEq)]
pub struct ControlAttachedPermanent {
    pub display: String,
}

impl ControlAttachedPermanent {
    pub fn new(display: String) -> Self {
        Self { display }
    }
}

impl StaticAbilityKind for ControlAttachedPermanent {
    fn canonical_model(&self) -> Option<crate::static_abilities::CompiledStaticAbility> {
        let Self { display } = self;
        Some(
            crate::static_abilities::CompiledStaticAbility::control_attached_permanent(
                display.clone(),
            ),
        )
    }

    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::ControlAttachedPermanent
    }

    fn display(&self) -> String {
        if ironsmith_core::semantic_audit::semantic_audit_active() {
            return "You control the permanent this is attached to".to_string();
        }
        self.display.clone()
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        _game: &GameState,
    ) -> Vec<ContinuousEffect> {
        vec![
            ContinuousEffect::new(
                source,
                controller,
                EffectTarget::AttachedTo(source),
                Modification::ChangeControllerToEffectController,
            )
            .with_source_type(EffectSourceType::StaticAbility),
        ]
    }
}

/// "All instances of color words in the text of spells and permanents are
/// changed to the chosen color word." (Swirl the Mists): one layer-3 word
/// substitution from every other color word to the source's chosen color,
/// applied to each spell and each permanent (CR 612.2, 613.1c). Objects whose
/// text holds no such word are unaffected; the text-change owner decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AllColorWordsBecomeChosenColor;

impl StaticAbilityKind for AllColorWordsBecomeChosenColor {
    fn canonical_model(&self) -> Option<crate::static_abilities::CompiledStaticAbility> {
        Some(crate::static_abilities::CompiledStaticAbility::all_color_words_become_chosen_color())
    }

    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::AllColorWordsBecomeChosenColor
    }

    fn display(&self) -> String {
        "All instances of color words in the text of spells and permanents are changed to the chosen color word."
            .to_string()
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        game: &GameState,
    ) -> Vec<ContinuousEffect> {
        let Some(chosen) = game.chosen_color(source) else {
            return Vec::new();
        };
        let mut effects = Vec::new();
        for from in crate::color::Color::ALL {
            let Ok(change) = ironsmith_core::TextChange::color(from, chosen) else {
                continue;
            };
            for domain in [ObjectFilter::spell(), ObjectFilter::permanent()] {
                effects.push(
                    ContinuousEffect::new(
                        source,
                        controller,
                        EffectTarget::Filter(domain),
                        Modification::RewriteText(change),
                    )
                    .with_source_type(EffectSourceType::StaticAbility),
                );
            }
        }
        effects
    }
}

/// "The monarch controls enchanted creature." (Fealty to the Realm): the
/// current monarch controls the attached permanent (CR 613.1b). With no
/// monarch, no control-changing effect applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MonarchControlsAttachedPermanent;

impl StaticAbilityKind for MonarchControlsAttachedPermanent {
    fn canonical_model(&self) -> Option<crate::static_abilities::CompiledStaticAbility> {
        Some(crate::static_abilities::CompiledStaticAbility::monarch_controls_attached_permanent())
    }

    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::MonarchControlsAttachedPermanent
    }

    fn display(&self) -> String {
        "The monarch controls enchanted creature.".to_string()
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        game: &GameState,
    ) -> Vec<ContinuousEffect> {
        // CR 800.4a ends effects giving the departing player control
        // before it exiles objects they still control. The designation's
        // successor is published after the simultaneous departure group.
        let Some(monarch) = game.monarch().filter(|id| {
            game.player(*id).is_some_and(|player| !player.has_left_game)
        }) else {
            return Vec::new();
        };
        vec![
            ContinuousEffect::new(
                source,
                controller,
                EffectTarget::AttachedTo(source),
                Modification::ChangeController(monarch),
            )
            .with_source_type(EffectSourceType::StaticAbility),
        ]
    }
}

/// "Enchanted land is the chosen type."
#[derive(Debug, Clone, PartialEq)]
pub struct EnchantedLandIsChosenType {
    pub display: String,
}

impl EnchantedLandIsChosenType {
    pub fn new(display: String) -> Self {
        Self { display }
    }
}

impl StaticAbilityKind for EnchantedLandIsChosenType {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::EnchantedLandIsChosenType
    }

    fn display(&self) -> String {
        if ironsmith_core::semantic_audit::semantic_audit_active() {
            return "The land this is attached to is the chosen land type".to_string();
        }
        self.display.clone()
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        game: &GameState,
    ) -> Vec<ContinuousEffect> {
        let Some(chosen_type) = game.chosen_basic_land_type(source) else {
            return Vec::new();
        };

        vec![
            ContinuousEffect::new(
                source,
                controller,
                EffectTarget::AttachedTo(source),
                Modification::SetSubtypes(vec![chosen_type]),
            )
            .with_source_type(EffectSourceType::StaticAbility),
            // CR 305.7 applies equally to chosen and fixed basic land types.
            ContinuousEffect::new(
                source,
                controller,
                EffectTarget::AttachedTo(source),
                Modification::RemoveLandRulesTextAbilities,
            )
            .with_source_type(EffectSourceType::StaticAbility),
        ]
    }
}

/// "Enchanted creature is a copy of the chosen creature." (Metamorphic
/// Alteration): a layer-1 copy effect on the attached object, using the
/// copiable values of the object chosen as this source entered (CR 707.2).
#[derive(Debug, Clone, PartialEq)]
pub struct AttachedIsCopyOfChosenObject {
    pub display: String,
}

impl AttachedIsCopyOfChosenObject {
    pub fn new(display: String) -> Self {
        Self { display }
    }
}

impl StaticAbilityKind for AttachedIsCopyOfChosenObject {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::AttachedIsCopyOfChosenObject
    }

    fn display(&self) -> String {
        if ironsmith_core::semantic_audit::semantic_audit_active() {
            return "The permanent this is attached to is a copy of the chosen object".to_string();
        }
        self.display.clone()
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        game: &GameState,
    ) -> Vec<ContinuousEffect> {
        let Some(chosen) = game.chosen_object(source) else {
            return Vec::new();
        };
        vec![
            ContinuousEffect::new(
                source,
                controller,
                EffectTarget::AttachedTo(source),
                Modification::CopyOf {
retain_original_types: false,
                    retain_original_name: false,
                    target_id: chosen.object_id,
                    copiable_values: Box::new(chosen.copiable_values.clone()),
                    preserve_source_abilities: false,
                    name_override: None,
                    name_override_surface: None,
                    add_supertypes: Vec::new(),
                },
            )
            .with_source_type(EffectSourceType::StaticAbility),
        ]
    }
}

/// "This land is the chosen type." (Multiversal Passage)
#[derive(Debug, Clone, PartialEq)]
pub struct SourceLandIsChosenType {
    pub display: String,
}

impl SourceLandIsChosenType {
    pub fn new(display: String) -> Self {
        Self { display }
    }
}

impl StaticAbilityKind for SourceLandIsChosenType {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::SourceLandIsChosenType
    }

    fn display(&self) -> String {
        if ironsmith_core::semantic_audit::semantic_audit_active() {
            return "This land is the chosen land type".to_string();
        }
        self.display.clone()
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        game: &GameState,
    ) -> Vec<ContinuousEffect> {
        let Some(chosen_type) = game.chosen_basic_land_type(source) else {
            return Vec::new();
        };

        vec![
            ContinuousEffect::new(
                source,
                controller,
                EffectTarget::Specific(source),
                Modification::SetSubtypes(vec![chosen_type]),
            )
            .with_source_type(EffectSourceType::StaticAbility),
        ]
    }
}

/// "Basic lands of the first chosen type are the second chosen type."
/// (Illusionary Terrain): objects matching `filter` that have the first basic
/// land type the source chose have their land types set to the second one
/// (CR 305.7), which also removes their land rules-text abilities.
#[derive(Debug, Clone, PartialEq)]
pub struct FirstChosenLandTypeBecomesSecond {
    pub filter: ObjectFilter,
    pub display: String,
}

impl FirstChosenLandTypeBecomesSecond {
    pub fn new(filter: ObjectFilter, display: String) -> Self {
        Self { filter, display }
    }
}

impl StaticAbilityKind for FirstChosenLandTypeBecomesSecond {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::SetLandSubtypes
    }

    fn display(&self) -> String {
        ironsmith_core::semantic_audit::retained("FirstChosenLandTypeBecomesSecond", &self.display, self)
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        game: &GameState,
    ) -> Vec<ContinuousEffect> {
        let Some([first, second, ..]) = game.chosen_basic_land_type_sequence(source) else {
            return Vec::new();
        };
        let mut filter = self.filter.clone();
        filter.subtypes = vec![*first];
        vec![
            ContinuousEffect::new(
                source,
                controller,
                effect_target_for_filter(source, &filter),
                Modification::SetSubtypes(vec![*second]),
            )
            .with_source_type(EffectSourceType::StaticAbility),
            ContinuousEffect::new(
                source,
                controller,
                effect_target_for_filter(source, &filter),
                Modification::RemoveAllAbilities,
            )
            .with_source_type(EffectSourceType::StaticAbility),
        ]
    }
}

/// "This creature is the chosen type in addition to its other types."
#[derive(Debug, Clone, PartialEq)]
pub struct AddChosenCreatureTypeForFilter {
    pub filter: ObjectFilter,
    pub display: String,
    /// The chosen type replaces the objects' creature types (CR 205.1a).
    pub replace_existing: bool,
}

impl AddChosenCreatureTypeForFilter {
    pub fn new(filter: ObjectFilter, display: String) -> Self {
        Self { filter, display, replace_existing: false }
    }

    pub fn replacing_existing(mut self) -> Self {
        self.replace_existing = true;
        self
    }
}

impl StaticAbilityKind for AddChosenCreatureTypeForFilter {
    fn is_characteristic_defining_subtype_family(&self) -> bool { self.filter.is_source_only() }

    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::AddChosenCreatureType
    }

    fn display(&self) -> String {
        ironsmith_core::semantic_audit::retained("AddChosenCreatureTypeForFilter", &self.display, self)
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        game: &GameState,
    ) -> Vec<ContinuousEffect> {
        let Some(chosen_type) = game.chosen_creature_type(source) else {
            return Vec::new();
        };

        vec![
            ContinuousEffect::new(
                source,
                controller,
                effect_target_for_filter(source, &self.filter),
                if self.replace_existing {
                    Modification::SetSubtypes(vec![chosen_type])
                } else {
                    Modification::AddSubtypes(vec![chosen_type])
                },
            )
            .with_source_type(EffectSourceType::StaticAbility),
        ]
    }
}

/// "Objects are the chosen basic land type in addition to their other types."
#[derive(Debug, Clone, PartialEq)]
pub struct AddChosenBasicLandTypeForFilter {
    pub filter: ObjectFilter,
    pub display: String,
}

impl AddChosenBasicLandTypeForFilter {
    pub fn new(filter: ObjectFilter, display: String) -> Self {
        Self { filter, display }
    }
}

impl StaticAbilityKind for AddChosenBasicLandTypeForFilter {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::AddChosenBasicLandType
    }

    fn display(&self) -> String {
        ironsmith_core::semantic_audit::retained("AddChosenBasicLandTypeForFilter", &self.display, self)
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        game: &GameState,
    ) -> Vec<ContinuousEffect> {
        let Some(chosen_type) = game.chosen_basic_land_type(source) else {
            return Vec::new();
        };

        vec![
            ContinuousEffect::new(
                source,
                controller,
                effect_target_for_filter(source, &self.filter),
                Modification::AddSubtypes(vec![chosen_type]),
            )
            .with_source_type(EffectSourceType::StaticAbility),
        ]
    }
}

/// "Objects are the chosen color in addition to their other colors."
#[derive(Debug, Clone, PartialEq)]
pub struct AddChosenColorForFilter {
    pub filter: ObjectFilter,
    pub display: String,
}

impl AddChosenColorForFilter {
    pub fn new(filter: ObjectFilter, display: String) -> Self {
        Self { filter, display }
    }
}

impl StaticAbilityKind for AddChosenColorForFilter {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::AddChosenColor
    }

    fn display(&self) -> String {
        ironsmith_core::semantic_audit::retained("AddChosenColorForFilter", &self.display, self)
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        game: &GameState,
    ) -> Vec<ContinuousEffect> {
        let Some(chosen_color) = game.chosen_color(source) else {
            return Vec::new();
        };

        vec![
            ContinuousEffect::new(
                source,
                controller,
                effect_target_for_filter(source, &self.filter),
                Modification::AddColors(crate::color::ColorSet::from(chosen_color)),
            )
            .with_source_type(EffectSourceType::StaticAbility),
        ]
    }
}

/// "This permanent is the chosen color."
#[derive(Debug, Clone, PartialEq)]
pub struct SetChosenColorForFilter {
    pub filter: ObjectFilter,
    pub display: String,
}

impl SetChosenColorForFilter {
    pub fn new(filter: ObjectFilter, display: String) -> Self {
        Self { filter, display }
    }
}

impl StaticAbilityKind for SetChosenColorForFilter {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::SetChosenColor
    }

    fn display(&self) -> String {
        ironsmith_core::semantic_audit::retained("SetChosenColorForFilter", &self.display, self)
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        game: &GameState,
    ) -> Vec<ContinuousEffect> {
        let Some(chosen_color) = game.chosen_color(source) else {
            return Vec::new();
        };

        vec![
            ContinuousEffect::new(
                source,
                controller,
                effect_target_for_filter(source, &self.filter),
                Modification::SetColors(crate::color::ColorSet::from(chosen_color)),
            )
            .with_source_type(EffectSourceType::StaticAbility),
        ]
    }
}

/// The recipients of a grant to every object matching the filter, for the
/// installed audit reader ([`ironsmith_core::semantic_audit::described_value`])
/// to name as one plural set.
pub struct GrantRecipientSet(pub ObjectFilter);

/// The recipients of a grant to every object matching the filter, for the
/// installed audit reader to name member by member ("each ...").
pub struct GrantRecipientEach(pub ObjectFilter);

/// Permanents matching a filter have an activated or triggered ability.
#[derive(Clone, PartialEq)]
pub struct GrantObjectAbilityForFilter {
    pub filter: ObjectFilter,
    pub ability: Ability,
    pub additional_abilities: Vec<Ability>,
    pub display: String,
    pub condition: Option<crate::ConditionExpr>,
    pub set_quantifier_surface: Option<ironsmith_core::SetQuantifierSurface>,
    /// Grant only to the source object, regardless of what `filter` says.
    pub source_only: bool,
    /// Render the granted ability's own text instead of the authored `display`.
    ///
    /// A keyword grant authors the surface it wants; a static-ability grant
    /// derives it from the ability. Carrying that as data rather than as a
    /// second type keeps one implementation of every other behavior.
    pub derived_ability_display: bool,
}

impl std::fmt::Debug for GrantObjectAbilityForFilter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut debug = f.debug_struct("GrantObjectAbilityForFilter");
        debug
            .field("filter", &self.filter)
            .field("ability", &self.ability)
            .field("additional_abilities", &self.additional_abilities)
            .field(
                "generated_modification",
                &Modification::AddAbilityGeneric(self.ability.clone()),
            )
            .field("display", &self.display)
            .field("condition", &self.condition)
            .field("set_quantifier_surface", &self.set_quantifier_surface);
        // A source-only grant ignores `filter` (Class level statics, CR
        // 716.2c); say so, or the dump reads as a grant to every match.
        if self.source_only {
            debug.field("source_only", &self.source_only);
        }
        debug.finish()
    }
}

impl GrantObjectAbilityForFilter {
    pub fn new(filter: ObjectFilter, ability: Ability, display: String) -> Self {
        Self {
            filter,
            ability,
            additional_abilities: Vec::new(),
            display,
            condition: None,
            set_quantifier_surface: None,
            source_only: false,
            derived_ability_display: false,
        }
    }

    /// Grant a static ability, rendering the granted ability's own text.
    pub fn from_static_ability(
        filter: ObjectFilter,
        ability: crate::static_abilities::StaticAbility,
    ) -> Self {
        Self {
            filter,
            ability: Ability::static_ability(ability),
            additional_abilities: Vec::new(),
            display: String::new(),
            condition: None,
            set_quantifier_surface: None,
            source_only: false,
            derived_ability_display: true,
        }
    }

    /// Grant a static ability to the source object only.
    pub fn source_static_ability(ability: crate::static_abilities::StaticAbility) -> Self {
        Self {
            source_only: true,
            ..Self::from_static_ability(ObjectFilter::creature(), ability)
        }
    }

    /// The static ability this grant carries, when it carries one.
    pub(crate) fn granted_static_ability(&self) -> Option<&crate::static_abilities::StaticAbility> {
        match &self.ability.kind {
            AbilityKind::Static(static_ability) => Some(static_ability),
            _ => None,
        }
    }

    pub(crate) fn applies_to_source(&self) -> bool {
        self.source_only || self.filter == ObjectFilter::source()
    }

    /// The surface a static-ability grant renders: derived from the granted
    /// ability rather than from an authored string. Moved verbatim from the
    /// former `GrantAbility` so the two forms cannot drift.
    fn derived_ability_display_text(
        &self,
        granted: &crate::static_abilities::StaticAbility,
    ) -> String {
        let applies_to_source = self.applies_to_source();
        let (subject, explicitly_singular_subject) = if applies_to_source {
            ("this creature".to_string(), true)
        } else if let Some(subject) =
            exact_one_condition_antecedent_subject(&self.filter, self.condition.as_ref())
        {
            (subject, false)
        } else {
            grant_subject_with_set_quantifier(&self.filter, self.set_quantifier_surface)
        };
        // "For each creature you control with no abilities, you may have that
        // creature assign its combat damage as though it weren't blocked"
        // (Ruxa, Patient Professor): a per-creature combat-damage option,
        // printed as its own rule rather than a quoted granted ability.
        if !applies_to_source
            && self.condition.is_none()
            && granted.id() == StaticAbilityId::MayAssignDamageAsUnblocked
        {
            let description = self.filter.description();
            let noun = description
                .strip_prefix("a ")
                .or_else(|| description.strip_prefix("an "))
                .unwrap_or(&description);
            if noun.starts_with("creature") {
                return format!(
                    "For each {noun}, you may have that creature assign its combat damage as though it weren't blocked"
                );
            }
        }
        if applies_to_source
            && granted.id() == StaticAbilityId::CanAttackAsThoughHaste
            && let Some(crate::ConditionExpr::Not(inner)) = &self.condition
            && matches!(
                inner.as_ref(),
                crate::ConditionExpr::ObjectEnteredBattlefieldThisTurn(filter)
                    if *filter == ObjectFilter::source()
            )
        {
            return format!(
                "{subject} can attack as though it had haste unless it entered this turn"
            );
        }
        // "As long as this artifact is untapped, each player chooses artifact,
        // creature, or land during their untap step. ..." (Storage Matrix):
        // a conditional rule of the game, not an ability the source "has".
        if applies_to_source
            && granted.id() == StaticAbilityId::UntapStepChosenCardTypeOnly
            && let Some(condition) = &self.condition
        {
            let condition_text = describe_static_condition(condition);
            if let Some(rest) = condition_text.strip_prefix("as long as ") {
                let rule = granted
                    .display()
                    .trim()
                    .trim_end_matches('.')
                    .split(". ")
                    .map(capitalize_first)
                    .collect::<Vec<_>>()
                    .join(". ");
                return format!("As long as {rest}, {}", lowercase_first_ascii(&rule));
            }
        }
        // "Tapped creatures you control can block as though they were
        // untapped" (Masako the Humorless): a blocking permission reads as
        // the recipients' own predicate, not a quoted ability.
        if !applies_to_source
            && self.condition.is_none()
            && granted.id() == StaticAbilityId::CanBlockAsThoughUntapped
        {
            let (pronoun, verb) = if explicitly_singular_subject {
                ("it", "were")
            } else {
                ("they", "were")
            };
            return format!(
                "{} can block as though {pronoun} {verb} untapped",
                capitalize_first(&subject)
            );
        }
        let raw_ability_text = granted.display();
        let mut ability_text = raw_ability_text.clone();
        if granted.is_keyword() {
            ability_text = lowercase_first_ascii(&ability_text);
        }
        let is_quoted_cost_modifier = matches!(
            granted.id(),
            StaticAbilityId::CostReduction
                | StaticAbilityId::CostReductionManaCost
                | StaticAbilityId::CostIncrease
                | StaticAbilityId::CostIncreaseManaCost
        );
        if is_quoted_cost_modifier {
            ability_text = capitalize_first(&ability_text);
        }
        if matches!(
            ability_text.split_whitespace().next(),
            Some("If" | "When" | "Whenever" | "At")
        ) || granted.id() == StaticAbilityId::DungeonRoomTriggerDuplication
            || granted.id() == StaticAbilityId::RuleRestriction
            || granted.id() == StaticAbilityId::ConditionalDrawReplacement
            || is_quoted_cost_modifier
        {
            ability_text = format!("\"{ability_text}\"");
        }
        if self.condition.is_none()
            && self.filter.has_mana_source_spent_trailing_if_surface()
            && let Some(source_filter) = &self.filter.mana_from_source_spent_to_cast
        {
            let mut affected_filter = self.filter.clone();
            affected_filter.mana_from_source_spent_to_cast = None;
            affected_filter.set_mana_source_spent_trailing_if_surface(false);
            let (affected, singular) =
                grant_subject_with_set_quantifier(&affected_filter, self.set_quantifier_surface);
            let verb = if singular { "has" } else { "have" };
            let mana_source = with_indefinite_article_unless_present(source_filter.description());
            let mut rendered = format!(
                "{affected} {verb} {ability_text} if mana from {mana_source} was spent to cast it"
            );
            if granted.id() == StaticAbilityId::SplitSecond
                && !rendered.to_ascii_lowercase().contains("as long as")
            {
                rendered.push_str(
                    ". (As long as it's on the stack, players can't cast spells or activate abilities that aren't mana abilities.)",
                );
            }
            return rendered;
        }
        let singular_subject = explicitly_singular_subject
            || subject.starts_with("enchanted ")
            || subject.starts_with("equipped ")
            || subject.starts_with("this ")
            || subject.starts_with("that ");
        let ability_text_lower = ability_text.to_ascii_lowercase();
        let mut text = match granted.id() {
            StaticAbilityId::CanAttackAsThoughNoDefender => format!(
                "{subject} can attack as though {} didn't have defender",
                if singular_subject { "it" } else { "they" }
            ),
            StaticAbilityId::CanBlockAnyNumber
            | StaticAbilityId::CanBlockAdditionalCreatureEachCombat
            | StaticAbilityId::CanBlockAdditionalForEach => {
                format!("{subject} {ability_text_lower}")
            }
            StaticAbilityId::Unblockable => format!("{subject} can't be blocked"),
            StaticAbilityId::CantAttack => format!("{subject} can't attack"),
            StaticAbilityId::CantBlock => format!("{subject} can't block"),
            // These restrictions are complete verb phrases, not abilities
            // introduced by "has"/"have". Keeping them structural here also
            // gives token-carried anthems the right surface (for example,
            // "Creatures you control attack each combat if able").
            StaticAbilityId::MustAttack => format!(
                "{subject} {} each combat if able",
                if singular_subject {
                    "attacks"
                } else {
                    "attack"
                }
            ),
            StaticAbilityId::MustBlock => format!(
                "{subject} {} each combat if able",
                if singular_subject { "blocks" } else { "block" }
            ),
            _ if ability_text_lower.starts_with("can't ") => {
                format!("{subject} {}", lowercase_first_ascii(&ability_text))
            }
            _ => {
                let verb = if singular_subject { "has" } else { "have" };
                // Oracle quantifies unscoped grants ("All creatures with an
                // odd mana value have haste"); scoped subjects ("Creatures
                // you control ...") stay bare.
                // The "All" the plural subject text adds to an unscoped set is
                // inferred, not authored. With no authored set quantifier on
                // the grant or its filter, a subtype-qualified subject stays
                // bare ("Cleric creatures have vigilance"); a generic noun is
                // re-quantified just below ("All creatures have ...").
                let subject = match subject.strip_prefix("All ") {
                    Some(rest)
                        if self.set_quantifier_surface.is_none()
                            && self.filter.set_quantifier_surface().is_none()
                            && !singular_subject =>
                    {
                        rest.to_string()
                    }
                    _ => subject.clone(),
                };
                let lower_subject = subject.to_ascii_lowercase();
                let already_quantified = singular_subject
                    || lower_subject.starts_with("all ")
                    || lower_subject.starts_with("each ")
                    || lower_subject.starts_with("other ")
                    || lower_subject.starts_with("another ");
                let scoped = [
                    " you control",
                    " you don't control",
                    " your team controls",
                    " an opponent controls",
                    " your opponents control",
                    " that player controls",
                    " you own",
                    " they control",
                    " you cast",
                    " spells",
                    " spell",
                ]
                .iter()
                .any(|suffix| lower_subject.contains(suffix));
                // Subtype-qualified anthems stay bare in oracle ("Cleric
                // creatures have vigilance"); only generic nouns quantify.
                let generic_noun_subject = matches!(
                    lower_subject.split_whitespace().next(),
                    Some(
                        "creature"
                            | "creatures"
                            | "permanent"
                            | "permanents"
                            | "artifact"
                            | "artifacts"
                            | "enchantment"
                            | "enchantments"
                            | "land"
                            | "lands"
                            | "planeswalker"
                            | "planeswalkers"
                            | "card"
                            | "cards"
                            | "token"
                            | "tokens"
                            | "nonland"
                            | "nontoken"
                            | "nonbasic"
                    )
                );
                if !already_quantified && !scoped && generic_noun_subject {
                    format!(
                        "All {} {verb} {ability_text}",
                        lowercase_first_ascii(&subject)
                    )
                } else {
                    format!("{subject} {verb} {ability_text}")
                }
            }
        };
        if let Some(condition) = &self.condition {
            if matches!(condition, crate::ConditionExpr::SourceControllersEndStep) {
                return format!("During your end step, {text}");
            }
            if applies_to_source
                && granted.is_keyword()
                && leading_source_keyword_condition(condition)
            {
                let condition_text = normalize_source_counter_condition_text(
                    &describe_same_source_static_condition(condition),
                );
                if let Some(rest) = condition_text.strip_prefix("as long as ") {
                    return format!("as long as {rest}, {subject} has {ability_text}");
                }
            }
            let condition_text = if applies_to_source {
                describe_same_source_static_condition(condition)
            } else {
                describe_static_condition(condition)
            };
            if static_condition_is_during_your_turn(condition) {
                if self.filter.first_spell_cast_each_turn
                    && let Some((head, tail)) = text.split_once(" each turn ")
                {
                    return format!("{head} during each of your turns {tail}");
                }
                return format!("During your turn, {text}");
            }
            if let Some(rest) = condition_text.strip_prefix("as long as ") {
                // A prevention shield is an instruction, not a quality the
                // source "has" ("As long as ..., prevent all damage that
                // would be dealt to Sanwell").
                if applies_to_source
                    && let Some(shield) = ability_text
                        .strip_prefix("Prevent all damage ")
                        .or_else(|| ability_text.strip_prefix("prevent all damage "))
                {
                    return format!(
                        "as long as {rest}, prevent all damage {}",
                        shield.trim_end_matches('.')
                    );
                }
                if applies_to_source {
                    return format!("{text} as long as {rest}");
                }
                return format!("as long as {rest}, {text}");
            }
            text.push(' ');
            text.push_str(&condition_text);
        }
        text
    }

    fn condition_is_receiver_qualification(&self) -> bool {
        match &self.condition {
            Some(crate::ConditionExpr::AttachedToSourceMatches(filter)) => filter.power_toughness_relation.is_some()
                && std::iter::once(&self.ability).chain(self.additional_abilities.iter()).all(|ability| matches!(&ability.kind, AbilityKind::Static(static_ability) if static_ability.canonical_model().is_some())),
            Some(crate::ConditionExpr::CountComparison { count: crate::static_abilities::AnthemCountExpression::MatchingFilter(filter), comparison: crate::effect::Comparison::GreaterThanOrEqual(1), .. }) => {
                !self.filter.tagged_constraints.is_empty()
                    && self.filter.tagged_constraints.iter().all(|constraint| filter.tagged_constraints.contains(constraint))
                    && std::iter::once(&self.ability).chain(self.additional_abilities.iter()).all(|ability| matches!(&ability.kind, AbilityKind::Static(static_ability) if static_ability.canonical_model().is_some()))
            }
            _ => false,
        }
    }

    /// A grant to every player's permanents gated on a count of "that
    /// player's" objects ("... each player controls ... as long as that player
    /// controls three or fewer lands").
    fn has_per_controller_count(&self) -> bool {
        !self.applies_to_source()
            && self.filter.controller.is_none()
            && matches!(
                &self.condition,
                Some(crate::ConditionExpr::CountComparison {
                    count: crate::static_abilities::AnthemCountExpression::MatchingFilter(counted),
                    ..
                }) if counted.controller == Some(crate::target::PlayerFilter::IteratedPlayer)
            )
    }

    /// The grant restricted to `player`'s permanents, with "that player" in
    /// its count bound to `player`.
    fn for_controller(&self, player: PlayerId) -> Self {
        let mut split = self.clone();
        split.filter.controller = Some(crate::target::PlayerFilter::Specific(player));
        if let Some(crate::ConditionExpr::CountComparison {
            count: crate::static_abilities::AnthemCountExpression::MatchingFilter(counted),
            ..
        }) = &mut split.condition
        {
            counted.controller = Some(crate::target::PlayerFilter::Specific(player));
        }
        split
    }

    fn effect_target(&self, source: ObjectId) -> EffectTarget {
        if self.applies_to_source() {
            EffectTarget::Source
        } else {
            effect_target_for_filter(source, &self.filter)
        }
    }

    pub fn with_additional_abilities(mut self, abilities: Vec<Ability>) -> Self {
        self.additional_abilities = abilities;
        self
    }

    pub fn with_condition(mut self, condition: crate::ConditionExpr) -> Self {
        self.condition = Some(match self.condition.take() {
            Some(existing) => crate::ConditionExpr::And(Box::new(existing), Box::new(condition)),
            None => condition,
        });
        self
    }

    pub fn with_set_quantifier_surface(
        mut self,
        surface: Option<ironsmith_core::SetQuantifierSurface>,
    ) -> Self {
        self.set_quantifier_surface = surface;
        self
    }
}

impl StaticAbilityKind for GrantObjectAbilityForFilter {
    /// One kind, two reported identities.
    ///
    /// The two grant forms were separate types; code that keys on the id —
    /// oracle-text reconstruction most of all — still needs to tell an
    /// authored surface from a derived one. The display mode is what that
    /// distinction always was, so the id now reads off it.
    fn id(&self) -> StaticAbilityId {
        if self.derived_ability_display {
            StaticAbilityId::GrantAbility
        } else {
            StaticAbilityId::GrantObjectAbilityForFilter
        }
    }

    fn grants_abilities(&self) -> bool {
        true
    }

    /// Gate the grant on its own condition.
    ///
    /// Restriction collection filters candidates through `is_active`, so
    /// without this a conditional grant ("... have split second as long as
    /// you control a Wizard") would impose its restrictions even while the
    /// condition is false.
    fn activity_is_constant(&self) -> bool {
        false
    }

    fn is_active(&self, game: &GameState, source: ObjectId) -> bool {
        // A per-controller count is decided by each player's split grant.
        if self.condition_is_receiver_qualification() || self.has_per_controller_count() {
            return true;
        }
        let Some(condition) = &self.condition else {
            return true;
        };
        let Some(source_obj) = game.object(source) else {
            return false;
        };
        super::static_condition_is_active(condition, game, source, game.controller_of(source_obj))
    }

    /// Register the restrictions of a granted static ability for the stack
    /// objects this grant reaches.
    ///
    /// Battlefield objects are deliberately not scanned here. Restriction
    /// tracking already reads the fully layered characteristics for the
    /// battlefield, so a permanent's granted abilities reach the cant tracker
    /// through that path — and only that path honors a later effect removing
    /// the ability again. Outside the battlefield it reads printed abilities
    /// instead, so a grant that lands on a spell (split second, CR 702.61b, is
    /// the printed case) is invisible to it: the object carries the ability,
    /// renders it, and answers `current_has_static_ability_id`, while no player
    /// is ever actually prohibited from anything. This closes that gap without
    /// duplicating the battlefield work or second-guessing the layer system.
    fn apply_restrictions(
        &self,
        game: &mut crate::game_state::GameState,
        source: crate::ids::ObjectId,
        controller: crate::ids::PlayerId,
    ) {
        if self.has_per_controller_count() {
            let players: Vec<_> = game.players.iter().map(|player| player.id).collect();
            for player in players {
                let split = self.for_controller(player);
                if split.is_active(game, source) {
                    split.apply_restrictions(game, source, controller);
                }
            }
            return;
        }
        let granted = self
            .additional_abilities
            .iter()
            .chain(std::iter::once(&self.ability))
            .filter_map(|ability| match &ability.kind {
                AbilityKind::Static(static_ability) => Some(static_ability.clone()),
                _ => None,
            })
            // Keywords like flying or vigilance never populate the cant
            // tracker, so a grant of one must not pay for an object scan.
            .filter(crate::game_state::GameState::static_ability_requires_cant_update)
            .collect::<Vec<_>>();
        if granted.is_empty() {
            return;
        }

        let filter_ctx = game.filter_context_for(controller, None);
        let matching: Vec<crate::ids::ObjectId> = game
            .stack
            .iter()
            .map(|entry| entry.object_id)
            .filter(|&id| {
                if self.applies_to_source() {
                    return id == source;
                }
                game.object(id)
                    .map(|obj| self.filter.matches(obj, &filter_ctx, game))
                    .unwrap_or(false)
            })
            .collect();

        for object_id in matching {
            for static_ability in &granted {
                static_ability.apply_restrictions(game, object_id, controller);
            }
        }
    }

    fn display(&self) -> String {
        self.display_ending_into(&mut ironsmith_core::sentence_punctuation::SentenceEnding::Open)
    }

    fn display_with_ending(&self) -> (String, ironsmith_core::sentence_punctuation::SentenceEnding) {
        let mut ending = ironsmith_core::sentence_punctuation::SentenceEnding::Open;
        let text = self.display_ending_into(&mut ending);
        (text, ending)
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        Some(StaticAbility::new(self.clone().with_condition(condition)))
    }

    fn granted_inline_ability(&self) -> Option<&crate::ability::Ability> {
        Some(&self.ability)
    }

    fn granted_inline_condition(&self) -> Option<&crate::ConditionExpr> {
        self.condition.as_ref()
    }

    fn clause_reading(&self) -> Option<StaticClauseReading> {
        GrantObjectAbilityForFilter::clause_reading(self)
    }

    fn source_granted_inline_abilities(&self) -> Vec<&crate::ability::Ability> {
        if !self.applies_to_source() {
            return Vec::new();
        }
        std::iter::once(&self.ability)
            .chain(self.additional_abilities.iter())
            .collect()
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        game: &GameState,
    ) -> Vec<ContinuousEffect> {
        // "Basic lands each player controls have shroud as long as that
        // player controls three or fewer lands" (Sheltering Prayers): "that
        // player" is each recipient's controller, so the grant splits into one
        // effect per player, reaching only their permanents and counting only
        // theirs. A single source-level condition has no player to read.
        if self.has_per_controller_count() {
            return game
                .players
                .iter()
                .flat_map(|player| {
                    self.for_controller(player.id)
                        .generate_effects(source, controller, game)
                })
                .collect();
        }
        // A keyword family acquired from removed cards includes the exact
        // variants those cards have. A restricted hexproof variant must
        // never be promoted into unconditional hexproof.
        if let Some(crate::ConditionExpr::PlayerRemovedDraftCardMatching {
            player: crate::target::PlayerFilter::You, filter, with_cards_named,
        }) = &self.condition
            && matches!(&self.ability.kind, AbilityKind::Static(s) if s.id() == StaticAbilityId::Hexproof)
            && filter.static_abilities.as_slice() == [StaticAbilityId::Hexproof]
        {
            let mut eligible = filter.clone();
            eligible.static_abilities.clear();
            let frame = game.filter_context_for(controller, Some(source));
            let mut effects = Vec::new();
            for card in game.removed_draft_cards(controller, with_cards_named) {
                // Draft records use the removed card's printed characteristics.
                // A live query would restart discovery of this very grant.
                if !eligible.matches_non_recursive(card, &frame, game) { continue; }
                for ability in card.abilities.iter() {
                    if matches!(&ability.kind, AbilityKind::Static(s)
                        if matches!(s.id(), StaticAbilityId::Hexproof | StaticAbilityId::HexproofFrom))
                    {
                        effects.push(ContinuousEffect::new(source, controller,
                            self.effect_target(source), Modification::AddAbilityGeneric(ability.clone()))
                            .with_source_type(EffectSourceType::StaticAbility));
                    }
                }
            }
            return effects;
        }
        let mut target = self.effect_target(source);
        let mut condition = self.condition.clone();
        let mut receiver_condition = if std::iter::once(&self.ability).chain(self.additional_abilities.iter())
            .all(|ability| matches!(&ability.kind, AbilityKind::Static(static_ability) if static_ability.canonical_model().is_some()))
        {
            if let EffectTarget::Filter(filter) = &mut target {
                filter.power_toughness_relation.take().map(|relation|
                    crate::ConditionExpr::SourceMatches(ObjectFilter::default().with_power_toughness_relation(relation)))
            } else { None }
        } else { None };
        if let Some(crate::ConditionExpr::AttachedToSourceMatches(filter)) = &condition
            && filter.power_toughness_relation.is_some()
            && std::iter::once(&self.ability).chain(self.additional_abilities.iter()).all(|ability| matches!(&ability.kind, AbilityKind::Static(static_ability) if static_ability.canonical_model().is_some()))
        {
            receiver_condition = Some(crate::ConditionExpr::SourceMatches(filter.clone()));
            condition = None;
        }
        if let Some(crate::ConditionExpr::CountComparison { count: crate::static_abilities::AnthemCountExpression::MatchingFilter(filter), comparison: crate::effect::Comparison::GreaterThanOrEqual(1), .. }) = &condition
            && !self.filter.tagged_constraints.is_empty()
            && self.filter.tagged_constraints.iter().all(|constraint| filter.tagged_constraints.contains(constraint))
            && std::iter::once(&self.ability).chain(self.additional_abilities.iter()).all(|ability| matches!(&ability.kind, AbilityKind::Static(static_ability) if static_ability.canonical_model().is_some()))
        {
            let mut recipient_filter = filter.clone();
            recipient_filter.tagged_constraints.clear();
            let qualification = crate::ConditionExpr::SourceMatches(recipient_filter);
            receiver_condition = Some(match receiver_condition { Some(existing) => crate::ConditionExpr::And(Box::new(existing), Box::new(qualification)), None => qualification });
            condition = None;
        }
        // Numeric recipient qualifications read final P/T when the granted
        // rule is consulted, rather than the intermediate layer-6 axes.
        let grant_ability = |ability: &Ability| {
            let mut bound = super::materialize_named_granting_source(ability, source);
            if let Some(condition) = &receiver_condition
                && let AbilityKind::Static(static_ability) = &mut bound.kind
                && let Some(model) = static_ability.canonical_model()
            {
                *static_ability = StaticAbility::new(
                    crate::static_abilities::StaticAbilityModelInterpreter::new(
                        model.with_condition(condition.clone()),
                    ),
                );
            }
            bound
        };
        let mut effects = Vec::with_capacity(1 + self.additional_abilities.len());
        effects.push(effect_with_optional_static_condition(
            ContinuousEffect::new(
                source,
                controller,
                target.clone(),
                // "Creatures you control have protection from the chosen card
                // type": the choice is the granting permanent's (CR 702.16a).
                Modification::AddAbilityGeneric(grant_ability(&self.ability))
                    .bind_chosen_protection_qualities(game, source, true),
            )
            .with_source_type(EffectSourceType::StaticAbility),
            &condition,
        ));
        effects.extend(self.additional_abilities.iter().cloned().map(|ability| {
            effect_with_optional_static_condition(
                ContinuousEffect::new(
                    source,
                    controller,
                    target.clone(),
                    Modification::AddAbilityGeneric(grant_ability(&ability))
                        .bind_chosen_protection_qualities(game, source, true),
                )
                .with_source_type(EffectSourceType::StaticAbility),
                &condition,
            )
        }));
        effects
    }
}

fn loyalty_activated_ability_display(
    activated: &crate::ability::ActivatedAbility,
    fallback: &str,
) -> Option<String> {
    let tail = fallback
        .split_once(": ")
        .map(|(_, tail)| tail)
        .unwrap_or(fallback);
    let cost = if activated.mana_cost.is_free() {
        "0".to_string()
    } else {
        let [cost] = activated.mana_cost.as_all()? else {
            return None;
        };
        let effect = cost.effect_ref()?;
        if let Some(remove) = effect.downcast_ref::<crate::effects::RemoveCountersEffect>()
            && remove.counter_type == CounterType::Loyalty
            && let Value::Fixed(amount) = remove.count
        {
            format!("−{amount}")
        } else if let Some(put) = effect.downcast_ref::<crate::effects::PutCountersEffect>()
            && put.counter_type == CounterType::Loyalty
            && matches!(put.target, crate::target::ChooseSpec::Source)
            && let Value::Fixed(amount) = put.amount
        {
            format!("+{amount}")
        } else {
            return None;
        }
    };
    Some(format!("[{cost}]: {tail}"))
}

/// "Henry Wu and other Human creatures you control have exploit": a union
/// of exactly the source and an `other`-qualified set is one plural subject.
pub(super) fn source_and_other_grant_subject(filter: &ObjectFilter) -> Option<String> {
    let [first, second] = filter.any_of.as_slice() else {
        return None;
    };
    if !first.source
        || first.other
        || !first.card_types.is_empty()
        || !first.subtypes.is_empty()
        || first.controller.is_some()
        || second.source
        || !second.other
        || second.controller.is_none()
    {
        return None;
    }
    let mut rest = second.clone();
    rest.other = false;
    Some(format!("this creature and other {}", pluralized_subject_text(&rest)))
}

fn grant_subject_is_plural(subject: &str) -> bool {
    let lower = subject.trim().to_ascii_lowercase();
    if lower.starts_with("enchanted ")
        || lower.starts_with("equipped ")
        || lower.starts_with("this ")
        || lower.starts_with("that ")
    {
        return false;
    }

    // Filter-backed grant subjects are pluralized before they reach this
    // helper. Inferring number from a trailing `s` loses scoped subtype
    // subjects such as "Elves you control" as well as invariant plurals such
    // as "Merfolk you control".
    true
}

/// Ongoing attached copy of its source. Source copiable values are frozen for
/// this discovery pass; the recipient's type exception is applied in layer 1.
#[derive(Debug, Clone, PartialEq)]
pub struct AttachedIsCopyOfSource { pub retain_original_types: bool }
impl AttachedIsCopyOfSource {
    pub fn new(retain_original_types: bool) -> Self { Self { retain_original_types } }
}
impl StaticAbilityKind for AttachedIsCopyOfSource {
    fn id(&self) -> StaticAbilityId { StaticAbilityId::AttachedIsCopyOfSource }
    fn display(&self) -> String {
        let tail = if self.retain_original_types { " except for its card types, supertypes, and subtypes" } else { "" };
        format!("The permanent this is attached to is a copy of this permanent{tail}")
    }
    fn generate_effects(&self, source: ObjectId, controller: PlayerId, game: &GameState) -> Vec<ContinuousEffect> {
        if game.object(source).is_none_or(|object| object.attached_to.is_none()) { return Vec::new(); }
        // Materialize the donor only when layer 1 has its complete effect
        // input. Discovering descriptors must not recursively discover statics.
        let values = crate::snapshot::CopiableValues::from_object_with_linked_face(
            game.object(source).expect("copy source was checked"), game);
        let mut effect = ContinuousEffect::new(source, controller, EffectTarget::AttachedTo(source), Modification::CopyOf {
            retain_original_name: false,
            retain_original_types: self.retain_original_types,
            target_id: source,
            copiable_values: Box::new(values),
            preserve_source_abilities: false,
            name_override: None, name_override_surface: None, add_supertypes: Vec::new(),
        }).with_source_type(EffectSourceType::StaticAbility);
        effect.live_copy_source = Some(source);
        vec![effect]
    }
}

/// A request to the installed audit reader
/// ([`ironsmith_core::semantic_audit::described_value`]): the keyword a
/// granted activated or triggered ability is the whole of ("exploit",
/// "ripple 4"), if it is one.
pub struct GrantedAbilityKeyword(pub Ability);

impl GrantObjectAbilityForFilter {
    /// The display, recording in `ending` when the audit reading ends with
    /// its last granted ability's closed quote.
    fn display_ending_into(
        &self,
        ending: &mut ironsmith_core::sentence_punctuation::SentenceEnding,
    ) -> String {
        // An audit reads the subject, the granted abilities and the gate,
        // never the quoted text.
        if ironsmith_core::semantic_audit::semantic_audit_active() {
            let (granted, last_ending) = self.audit_granted_fragments();
            // "Creatures you control can attack as though they didn't have
            // defender" (Felothar the Steadfast), "Tapped creatures you
            // control can block as though they were untapped" (Masako the
            // Humorless): a granted combat permission is the set's own rule,
            // and its pronoun follows the plural subject.
            if self.additional_abilities.is_empty()
                && self.condition.is_none()
                && !self.filter.source
                && self.filter.tagged_constraints.is_empty()
                && self.set_quantifier_surface.is_none()
                && let AbilityKind::Static(granted) = &self.ability.kind
                && let Some(permission) = match granted.id() {
                    StaticAbilityId::CanAttackAsThoughNoDefender => {
                        Some("can attack as though they didn't have defender")
                    }
                    StaticAbilityId::CanBlockAsThoughUntapped => {
                        Some("can block as though they were untapped")
                    }
                    _ => None,
                }
            {
                return format!("{} {permission}", pluralized_subject_text(&self.filter));
            }
            // "Basic lands each player controls have shroud as long as that
            // player controls three or fewer lands" (Sheltering Prayers): the
            // gate counts each recipient controller's own permanents.
            if self.has_per_controller_count()
                && let Some(condition) = &self.condition
            {
                let (subject, _) =
                    grant_subject_with_set_quantifier(&self.filter, self.set_quantifier_surface);
                return format!(
                    "{subject} each player controls have {} {}",
                    granted.join(" and "),
                    describe_static_condition(condition)
                );
            }
            let (subject, verb) = self.audit_subject_and_verb();
            // A granted rule with no subject of its own ("can't block",
            // "attacks each combat if able") is the recipients' own rule, in
            // their number.
            if let AbilityKind::Static(granted_rule) = &self.ability.kind
                && let Some(reading) = granted_rule.recipient_reading(&subject, verb == "has")
                && (reading.subject_led
                    || (self.additional_abilities.is_empty() && self.condition.is_none()))
            {
                // What else the recipients have follows their rule.
                let mut text = reading.sentence.clone();
                for other in granted.iter().skip(1) {
                    text.push_str(" and ");
                    text.push_str(other);
                }
                let gate = self.condition.as_ref().map(describe_static_condition);
                return crate::static_abilities::RecipientReading { sentence: text, ..reading }.gated(gate.as_deref());
            }
            let mut text = format!("{subject} {verb} {}", granted.join(" and "));
            // "This creature escapes with "<ability>"" (Skyway Robber): a
            // self grant gated on the permanent having escaped (CR 702.138c)
            // reads as the escape entry, not as a standing condition.
            if self.filter.source
                && self.additional_abilities.is_empty()
                && !matches!(&self.ability.kind, AbilityKind::Static(_))
                && matches!(self.condition, Some(crate::ConditionExpr::ThisSpellEscaped))
                && let Some((subject, granted)) = text.split_once(" has ")
            {
                let subject = if subject == "this source" { "this creature" } else { subject };
                *ending = last_ending;
                return format!("{subject} escapes with {granted}");
            }
            if let Some(condition) = &self.condition {
                text.push(' ');
                text.push_str(&describe_static_condition(condition));
            } else {
                *ending = last_ending;
            }
            return text;
        }
        if self.derived_ability_display
            && let Some(granted) = self.granted_static_ability()
        {
            return self.derived_ability_display_text(granted);
        }
        let (rendered_ability, _) = self.display_granted_fragment();
        if self.condition.is_none()
            && self.filter.has_mana_source_spent_trailing_if_surface()
            && let Some(source_filter) = &self.filter.mana_from_source_spent_to_cast
        {
            let mut affected_filter = self.filter.clone();
            affected_filter.mana_from_source_spent_to_cast = None;
            affected_filter.set_mana_source_spent_trailing_if_surface(false);
            let (affected, singular) =
                grant_subject_with_set_quantifier(&affected_filter, self.set_quantifier_surface);
            let verb = if singular { "has" } else { "have" };
            let mana_source = with_indefinite_article_unless_present(source_filter.description());
            let mut rendered = format!(
                "{affected} {verb} {rendered_ability} if mana from {mana_source} was spent to cast it"
            );
            if matches!(
                &self.ability.kind,
                AbilityKind::Static(ability)
                    if ability.id() == StaticAbilityId::SplitSecond
            ) && !rendered.to_ascii_lowercase().contains("as long as")
            {
                rendered.push_str(
                    ". (As long as it's on the stack, players can't cast spells or activate abilities that aren't mana abilities.)",
                );
            }
            return rendered;
        }
        let (subject, verb, renders_unblockable_restriction) = self.display_subject_and_verb();
        let mut text = if renders_unblockable_restriction {
            format!("{subject} can't be blocked")
        } else {
            format!("{subject} {verb} {rendered_ability}")
        };
        if let Some(condition) = &self.condition {
            match self.display_condition(condition, &subject, renders_unblockable_restriction, &text) {
                // "This creature escapes with "<ability>"" (Skyway Robber): a
                // self grant gated on the permanent having escaped.
                GrantConditionReading::EscapesWith => {
                    let escaped_subject = if subject == "this source" {
                        "this creature".to_string()
                    } else {
                        subject.clone()
                    };
                    return format!("{escaped_subject} escapes with {rendered_ability}");
                }
                GrantConditionReading::EachPlayerControls(display) => {
                    let predicate = text.strip_prefix(&subject).unwrap_or_default();
                    return format!("{subject} each player controls{predicate} as long as {display}");
                }
                GrantConditionReading::AttachedLead(condition_text) => {
                    let predicate = if renders_unblockable_restriction {
                        "it can't be blocked".to_string()
                    } else {
                        format!("it has {rendered_ability}")
                    };
                    return format!("{condition_text}, {predicate}");
                }
                GrantConditionReading::FirstSpellDuringYourTurns => {
                    let (head, tail) = text.split_once(" each turn ").unwrap_or_default();
                    return format!("{head} during each of your turns {tail}");
                }
                GrantConditionReading::DuringYourTurn => {
                    return format!("During your turn, {text}");
                }
                GrantConditionReading::Lead(lead) => {
                    return format!("{lead}, {text}");
                }
                GrantConditionReading::Trailing(condition_text) => {
                    text.push(' ');
                    text.push_str(&condition_text);
                }
            }
        }
        text
    }

    /// The granted abilities as the audit reading words them after the
    /// verb, and how the last one ends.
    fn audit_granted_fragments(
        &self,
    ) -> (Vec<String>, ironsmith_core::sentence_punctuation::SentenceEnding) {
        // A trailing gate continues the sentence past the last quote
        // (an escape entry rider does not: it replaces the gate).
        let gate_follows = self.condition.as_ref().is_some_and(|condition| {
            !(matches!(condition, crate::ConditionExpr::ThisSpellEscaped)
                && self.filter.source
                && self.additional_abilities.is_empty())
        });
        let last = self.additional_abilities.len();
        let granted = std::iter::once(&self.ability)
            .chain(&self.additional_abilities)
            .enumerate()
            .map(|(index, ability)| self.audit_granted_fragment(ability, index == last && !gate_follows))
            .collect::<Vec<_>>();
        let last_ending = granted.last().map(|(_, ending)| *ending).unwrap_or_default();
        (granted.into_iter().map(|(text, _)| text).collect(), last_ending)
    }

    /// One granted ability as the audit reading words it after the verb;
    /// `terminal` when it ends the sentence.
    fn audit_granted_fragment(
        &self,
        ability: &Ability,
        terminal: bool,
    ) -> (String, ironsmith_core::sentence_punctuation::SentenceEnding) {
        match &ability.kind {
            AbilityKind::Static(granted) => super::quote_granted_static_sentence_r5f(
                granted,
                granted.display(),
                self.filter.card_types.contains(&crate::types::CardType::Creature),
            ),
            _ => {
                // A granted ability that is a whole keyword ("exploit",
                // "ripple 4") reads as that keyword, unquoted.
                if let Some(keyword) = ironsmith_core::semantic_audit::described_value(
                    &GrantedAbilityKeyword(ability.clone()),
                ) {
                    return (keyword, ironsmith_core::sentence_punctuation::SentenceEnding::Open);
                }
                super::quote_granted_ability_reading_ending(
                    ironsmith_core::semantic_audit::described_value(&(ability.clone(), self.filter.clone()))
                        .unwrap_or_else(|| {
                            ironsmith_core::semantic_audit::audited_value("GrantedAbility", ability, ability)
                        }),
                    terminal,
                    super::ability_reading_ends_with_quotation(ability),
                )
            }
        }
    }

    /// The subject and verb of the audit reading "<subject> has <granted>".
    fn audit_subject_and_verb(&self) -> (String, &'static str) {
        // A spell subject reads from its typed filter ("instant and
        // sorcery spells you cast from your hand").
        if let Some(spells) = super::spell_grant_subject_text(&self.filter) {
            return (spells, "have");
        }
        // "Henry Wu and other Human creatures you control have exploit":
        // the source+other union is one plural subject.
        if let Some(subject) = source_and_other_grant_subject(&self.filter) {
            return (subject, "have");
        }
        // The authored set quantifier ("All Cleric creatures") and a union
        // subject read from the typed subject helper; a bare
        // subtype-qualified set ("Cleric creatures") stays bare.
        if self.set_quantifier_surface == Some(ironsmith_core::SetQuantifierSurface::All)
            || (self.set_quantifier_surface.is_none()
                && (self.filter.any_of.len() >= 2
                    // "Goblins you control and Elementals you control": an
                    // authored conjunctive member list is one plural set.
                    || self.filter.has_conjunctive_set_surface()))
        {
            let (subject, _) =
                grant_subject_with_set_quantifier(&self.filter, self.set_quantifier_surface);
            let verb = if grant_subject_is_plural(&subject) { "have" } else { "has" };
            return (subject, verb);
        }
        // "Each creature that's attacking one of your opponents has trample"
        // (Oviya, Automech Artisan): an authored "each" keeps its
        // distributive singular subject.
        if self.set_quantifier_surface == Some(ironsmith_core::SetQuantifierSurface::Each)
            // Cards in a hand or graveyard keep their plural keyword grant
            // readings (scavenge, ninjutsu).
            && self.filter.zone.is_none_or(|zone| zone == crate::zone::Zone::Battlefield)
            && !self.filter.description().to_ascii_lowercase().starts_with("each ")
        {
            let (subject, _) =
                grant_subject_with_set_quantifier(&self.filter, self.set_quantifier_surface);
            return (subject, "has");
        }
        // "As long as you control exactly one creature, that creature has
        // deathtouch" (Deadly Wanderings): the gate's single counted object
        // is the recipient.
        if let Some(subject) =
            exact_one_condition_antecedent_subject(&self.filter, self.condition.as_ref())
        {
            return (subject, "has");
        }
        // A grant to every object of a kind names the kind in the plural
        // ("Slivers you control have ...", "All lands have ..."), or each of
        // its members where the kind is told apart by a state of its own
        // ("Each creature you control with a +1/+1 counter on it has ...").
        // The installed audit reader words either from the typed filter.
        if !self.filter.source {
            if let Some(subject) = ironsmith_core::semantic_audit::described_value(
                &GrantRecipientSet(self.filter.clone()),
            ) {
                return (subject, "have");
            }
            if let Some(subject) = ironsmith_core::semantic_audit::described_value(
                &GrantRecipientEach(self.filter.clone()),
            ) {
                return (subject, "has");
            }
        }
        (self.filter.description(), "has")
    }

    /// The audit display as the typed parts of "<subject> has <granted>
    /// [<condition>]". `None` for the audit readings that are not that
    /// sentence (a combat permission, a per-controller count, an escape
    /// entry) and for a grant of several abilities.
    fn audit_clause_reading(&self) -> Option<StaticClauseReading> {
        use ironsmith_core::sentence_punctuation::SentenceEnding;
        if !self.additional_abilities.is_empty()
            || (self.has_per_controller_count() && self.condition.is_some())
            || (self.filter.source && matches!(self.condition, Some(crate::ConditionExpr::ThisSpellEscaped)))
        {
            return None;
        }
        let keyword = match &self.ability.kind {
            AbilityKind::Static(granted) => {
                if matches!(
                    granted.id(),
                    StaticAbilityId::CanAttackAsThoughNoDefender
                        | StaticAbilityId::CanBlockAsThoughUntapped
                ) {
                    return None;
                }
                granted.is_keyword()
            }
            _ => false,
        };
        let (granted, ending) = self.audit_granted_fragment(&self.ability, false);
        // The same ability closing the sentence: a quotation closes inside
        // its marks.
        let granted_closing = if ending == SentenceEnding::ClosedQuote {
            Some(granted.clone())
        } else {
            Some(self.audit_granted_fragment(&self.ability, true))
                .filter(|(_, ending)| *ending == SentenceEnding::ClosedQuote)
                .map(|(text, _)| text)
        };
        // A granted rule sentence that is neither is not a "has" fragment.
        if !keyword && granted_closing.is_none() {
            return None;
        }
        let (subject, verb) = self.audit_subject_and_verb();
        Some(StaticClauseReading {
            subject,
            singular: verb == "has",
            predicate: StaticClausePredicate::Has { granted, keyword },
            condition: self
                .condition
                .as_ref()
                .map(|condition| StaticConditionReading::Trailing(describe_static_condition(condition))),
            pronoun_after_lead: false,
            granted_closing: if keyword { None } else { granted_closing },
        })
    }

    /// The granted ability as this grant's sentence words it after its verb
    /// ("flying", "\"{T}: Add {G}.\""), and whether it reads as a keyword.
    pub fn display_granted_fragment(&self) -> (String, bool) {
        let mut ability_text = normalize_symbol_case(&self.display);
        if let AbilityKind::Activated(activated) = &self.ability.kind
            && activated.is_loyalty_ability
            && let Some(rendered) = loyalty_activated_ability_display(activated, &ability_text)
        {
            ability_text = rendered;
        }
        if let Some((head, tail)) = ability_text.split_once(": ")
            && let Some(first) = tail.chars().next()
            && first.is_ascii_lowercase()
        {
            ability_text = format!("{head}: {}", capitalize_first(tail));
        }

        let keyword_label = object_ability_keyword_label(&self.ability)
            .or_else(|| explicit_granted_keyword_label(&ability_text));
        // "Legendary creature spells you cast have convoke." (We Ride at
        // Dawn): a granted cost-payment keyword is a common noun in running
        // text, like an evasion keyword.
        let granted_cost_keyword = matches!(
            &self.ability.kind,
            AbilityKind::Static(ability) if matches!(
                ability.id(),
                StaticAbilityId::Convoke
                    | StaticAbilityId::Improvise
                    | StaticAbilityId::Delve
                    | StaticAbilityId::Assist
            )
        );
        if object_ability_is_static_keyword(&self.ability) || granted_cost_keyword {
            ability_text = lowercase_first_ascii(&ability_text);
        } else if let Some(label) = keyword_label.as_deref() {
            ability_text = lowercase_first_ascii(label.trim());
        }
        let rendered_ability = match (&self.ability.kind, keyword_label.as_deref()) {
            (_, Some(_)) => ability_text,
            (AbilityKind::Activated(_) | AbilityKind::Triggered(_), _) => {
                if !ability_text.ends_with('.') {
                    ability_text.push('.');
                }
                // A quoted ability is a whole ability, so it opens with a
                // capital even when the authored surface was lowercased.
                format!("\"{}\"", capitalize_first(&ability_text))
            }
            _ => ability_text,
        };
        let keyword = keyword_label.is_some()
            || object_ability_is_static_keyword(&self.ability)
            || granted_cost_keyword;
        (rendered_ability, keyword)
    }

    /// The subject and verb of this grant's sentence, and whether the
    /// granted ability reads as the restriction "can't be blocked".
    fn display_subject_and_verb(&self) -> (String, &'static str, bool) {
        let source_and_others = source_and_other_grant_subject(&self.filter);
        let (mut subject, explicitly_singular_subject) = if let Some(subject) =
            source_and_others.clone()
        {
            (subject, false)
        } else if let Some(subject) =
            exact_one_condition_antecedent_subject(&self.filter, self.condition.as_ref())
        {
            (subject, true)
        } else if self.filter.description() == "Sliver" {
            ("All Slivers".to_string(), false)
        } else {
            grant_subject_with_set_quantifier(&self.filter, self.set_quantifier_surface)
        };
        let verb = if source_and_others.is_some() {
            "have"
        } else if explicitly_singular_subject {
            "has"
        } else if self.filter.has_conjunctive_set_surface() && self.filter.any_of.len() >= 2 {
            // "this creature and those creatures have lifelink": a
            // conjunctive set of several arms is plural even when its first
            // arm is a singular "this ...".
            "have"
        } else if grant_subject_is_plural(&subject) {
            "have"
        } else {
            "has"
        };
        let renders_unblockable_restriction = matches!(
            &self.ability.kind,
            AbilityKind::Static(ability) if ability.id() == StaticAbilityId::Unblockable
        );
        // A source-only unblockable grant necessarily applies to a creature.
        // Keep the generic filter's internal `source` noun out of Oracle text
        // when the parser did not preserve a more specific source surface.
        if renders_unblockable_restriction && self.filter.source && subject == "this source" {
            subject = "this creature".to_string();
        }
        (subject, verb, renders_unblockable_restriction)
    }

    /// Where this grant's condition reads around the sentence `text` it
    /// gates.
    fn display_condition(
        &self,
        condition: &crate::ConditionExpr,
        subject: &str,
        renders_unblockable_restriction: bool,
        text: &str,
    ) -> GrantConditionReading {
        if self.filter.source
            && !renders_unblockable_restriction
            && matches!(condition, crate::ConditionExpr::ThisSpellEscaped)
        {
            return GrantConditionReading::EscapesWith;
        }
        if self.filter.controller.is_none()
            && grant_subject_is_plural(subject)
            && let crate::ConditionExpr::CountComparison {
                count: AnthemCountExpression::MatchingFilter(counted_filter),
                display: Some(display),
                ..
            } = condition
            && counted_filter.controller == Some(PlayerFilter::IteratedPlayer)
            && display.starts_with("that player ")
            && text.strip_prefix(subject).is_some()
        {
            return GrantConditionReading::EachPlayerControls(display.clone());
        }
        if (subject.starts_with("equipped ") || subject.starts_with("enchanted "))
            && let Some(condition_text) =
                describe_attached_subject_static_condition(condition, subject)
        {
            return GrantConditionReading::AttachedLead(condition_text);
        }
        if renders_unblockable_restriction
            && self.filter.source
            && (matches!(
                condition,
                crate::ConditionExpr::SourceIsEquipped
                    | crate::ConditionExpr::SourceIsEnchanted
                    | crate::ConditionExpr::SourceIsMonstrous
                    | crate::ConditionExpr::SourceIsAttacking
                    | crate::ConditionExpr::SourceIsUntapped
            ) || source_is_attacking_alone_condition(condition))
        {
            return GrantConditionReading::Trailing(describe_same_source_static_condition(condition));
        }
        let condition_text = describe_static_condition(condition);
        if static_condition_is_during_your_turn(condition) {
            // "The first spell you cast during each of your turns has
            // assist" (Yume): a first-spell-each-turn subject gated to
            // your turn names its turns directly.
            if self.filter.first_spell_cast_each_turn && text.split_once(" each turn ").is_some() {
                return GrantConditionReading::FirstSpellDuringYourTurns;
            }
            return GrantConditionReading::DuringYourTurn;
        }
        if let Some(rest) = condition_text.strip_prefix("as long as ") {
            return GrantConditionReading::Lead(format!("as long as {rest}"));
        }
        GrantConditionReading::Trailing(condition_text)
    }

    /// This grant as the typed parts of "<subject> has <granted>
    /// [<condition>]", exactly as [`StaticAbilityKind::display`] words them
    /// on the path that is rendering (ordinary text or the semantic audit).
    /// `None` for the readings that are not that sentence.
    pub fn clause_reading(&self) -> Option<StaticClauseReading> {
        if ironsmith_core::semantic_audit::semantic_audit_active() {
            return self.audit_clause_reading();
        }
        if !self.additional_abilities.is_empty()
            || (self.derived_ability_display && self.granted_static_ability().is_some())
            || (self.condition.is_none() && self.filter.has_mana_source_spent_trailing_if_surface())
        {
            return None;
        }
        let (granted, keyword) = self.display_granted_fragment();
        let (subject, verb, renders_unblockable_restriction) = self.display_subject_and_verb();
        let text = if renders_unblockable_restriction {
            format!("{subject} can't be blocked")
        } else {
            format!("{subject} {verb} {granted}")
        };
        let mut pronoun_after_lead = false;
        let condition = match &self.condition {
            None => None,
            Some(condition) => Some(
                match self.display_condition(condition, &subject, renders_unblockable_restriction, &text) {
                    GrantConditionReading::EscapesWith
                    | GrantConditionReading::EachPlayerControls(_)
                    | GrantConditionReading::FirstSpellDuringYourTurns => return None,
                    GrantConditionReading::AttachedLead(lead) => {
                        pronoun_after_lead = true;
                        StaticConditionReading::Leading(lead)
                    }
                    GrantConditionReading::DuringYourTurn => StaticConditionReading::DuringYourTurn,
                    GrantConditionReading::Lead(lead) => StaticConditionReading::Leading(lead),
                    GrantConditionReading::Trailing(text) => StaticConditionReading::Trailing(text),
                },
            ),
        };
        Some(StaticClauseReading {
            subject,
            singular: verb == "has",
            predicate: if renders_unblockable_restriction {
                StaticClausePredicate::CantBeBlocked
            } else {
                StaticClausePredicate::Has { granted, keyword }
            },
            condition,
            pronoun_after_lead,
            granted_closing: None,
        })
    }
}

enum GrantConditionReading {
    EscapesWith,
    EachPlayerControls(String),
    AttachedLead(String),
    FirstSpellDuringYourTurns,
    DuringYourTurn,
    Lead(String),
    Trailing(String),
}
