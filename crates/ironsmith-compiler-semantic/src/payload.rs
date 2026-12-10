use ironsmith_core::tag::TagKeyWalk;

use crate::PowerToughness;
use crate::ability::ActivationTiming;
use crate::color::ColorSet;
use crate::effect::Value;
use crate::filter::ObjectFilter;
use crate::mana::ManaCost;
use crate::static_abilities::LandwalkKind;
use crate::types::{CardType, Subtype};

#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub enum KeywordAction {
    Flying,
    Menace,
    Banding,
    Hexproof,
    Haste,
    Improvise,
    Convoke,
    AffinityForArtifacts,
    CantBeCountered,
    Delve,
    Dredge(u32),
    FirstStrike,
    DoubleStrike,
    Deathtouch,
    Lifelink,
    Vigilance,
    Trample,
    Reach,
    Defender,
    Decayed,
    Flash,
    Phasing,
    Indestructible,
    Shroud,
    Ward(u32),
    Wither,
    Afflict(u32),
    Afterlife(u32),
    Fabricate(u32),
    Infect,
    Undying,
    Persist,
    Prowess,
    Exalted,
    Cascade,
    Storm,
    Gravestorm,
    Toxic(u32),
    Poisonous(u32),
    BattleCry,
    Dethrone,
    Evolve,
    Ingest,
    Mentor,
    Skulk,
    Training,
    Myriad,
    Riot,
    Unleash,
    Renown(u32),
    Modular(u32),
    ModularSunburst,
    Graft(u32),
    Ripple(u32),
    Soulbond,
    Soulshift(u32),
    SoulshiftValue(Value),
    Recover(ManaCost),
    /// "Recover—<non-mana cost>" (Garza's Assassin, CR 702.59a).
    RecoverTotalCost(ironsmith_core::TotalCost<crate::model::CompilerCost>),
    Outlast(ManaCost),
    Scavenge(ManaCost),
    Unearth(ManaCost),
    /// "Unearth—<non-mana cost>" (Salvation Colossus).
    UnearthTotalCost(ironsmith_core::TotalCost<crate::model::CompilerCost>),
    Embalm(ManaCost),
    Encore(ManaCost),
    /// Encore whose cost is derived from the card that has it (a granted
    /// encore, CR 702.141): its mana cost, or {X} where X is its mana value.
    EncoreFromSourceCost { mana_value_generic: bool },
    /// Embalm whose cost is the mana cost of the card that has it ("gains
    /// embalm until end of turn. The embalm cost is equal to its mana cost.",
    /// Cursecloth Wrappings; CR 702.128).
    EmbalmFromSourceCost,
    Eternalize(ironsmith_core::TotalCost<crate::model::CompilerCost>),
    Emerge(ManaCost),
    Ninjutsu(ManaCost),
    /// CR 702.49d: ninjutsu that also functions from the command zone.
    CommanderNinjutsu(ManaCost),
    Backup(u32),
    Cipher,
    Dash(ManaCost),
    Blitz(ManaCost),
    BlitzFromGraveyard,
    Warp(ManaCost),
    Plot(ManaCost),
    Melee,
    Mobilize(u32),
    Impending {
        time: u32,
        cost: ManaCost,
    },
    Suspend {
        time: ironsmith_core::SuspendTime,
        cost: ManaCost,
    },
    Disturb(ManaCost),
    Overload(ManaCost),
    Cleave(ManaCost),
    Awaken {
        amount: u32,
        cost: ManaCost,
    },
    Spectacle(ManaCost),
    Miracle(ManaCost),
    Foretell(ManaCost),
    Echo {
        total_cost: ironsmith_core::TotalCost<crate::model::CompilerCost>,
        text: String,
        /// "echo {X}, where X is your life total" (Volcano Hellion): the exact
        /// X computed when the echo payment is made, not chosen by the payer.
        x_value: Option<Value>,
    },
    CumulativeUpkeep {
        total_cost: ironsmith_core::TotalCost<crate::model::CompilerCost>,
        text: String,
    },
    Casualty(u32),
    VariableCasualtyPlaneswalkerCopy,
    Demonstrate,
    Conspire,
    Amplify(u32),
    AuraSwap(ManaCost),
    Devour(u32),
    /// "Devour [quality] N" (CR 702.82c) and "Devour X, where X is the
    /// number of creatures devoured this way" (Thromok the Insatiable).
    DevourVariant {
        multiplier: u32,
        quality: Option<ObjectFilter>,
        multiplier_is_devoured_count: bool,
        presentation_multiplier: u32,
    },
    Ravenous,
    Ascend,
    Storied,
    Daybound,
    Nightbound,
    Haunt,
    Provoke,
    Undaunted,
    Enlist,
    Extort,
    Partner,
    StartYourEngines,
    Assist,
    SplitSecond,
    Rebound,
    Sunburst,
    ReadAhead,
    Firebending(u32),
    FirebendingValue {
        amount: Value,
        surface: String,
    },
    Fading(u32),
    Vanishing(u32),
    Fear,
    Intimidate,
    Shadow,
    Horsemanship,
    Flanking,
    UmbraArmor,
    Landwalk(LandwalkKind),
    Bloodthirst(u32),
    /// "Bloodthirst X" (CR 702.54c): enters with X +1/+1 counters, where X is
    /// the total damage your opponents have been dealt this turn.
    BloodthirstX,
    Tribute(u32),
    Rampage(u32),
    Bushido(u32),
    /// "Bushido X, where X is ..." (Fumiko the Lowblood): the bonus is the
    /// defined value as the trigger resolves (CR 702.45a).
    BushidoValue(Value),
    Frenzy(u32),
    Changeling,
    HexproofFrom(ObjectFilter),
    ProtectionFrom(ColorSet),
    ProtectionFromAllColors,
    ProtectionFromColorless,
    ProtectionFromEverything,
    ProtectionFromChosenPlayer,
    ProtectionFromChosenColor,
    /// "protection from the last chosen color" (Sanctuary Blade): the same
    /// chosen-color protection, authored for a color chosen anew each time
    /// the source becomes attached.
    ProtectionFromLastChosenColor,
    ProtectionFromColorsOutsideCommanderIdentity,
    /// "protection from each mana value other than the chosen number"
    /// (Haktos the Unscarred).
    ProtectionFromManaValuesOtherThanChosenNumber,
    ProtectionFromFilter(ObjectFilter),
    ProtectionFromEachManaValueAmong(ObjectFilter),
    ProtectionFromCardType(CardType),
    ProtectionFromSubtype(Subtype),
    Unblockable,
    CantBeBlockedByMoreThan(u32),
    Devoid,
    Annihilator(u32),
    /// "<source> has annihilator X, where X is ..." (Ulamog, the Defiler).
    AnnihilatorValue(Value),
    ForMirrodin,
    LivingWeapon,
    Fuse,
    Prototype {
        cost: ManaCost,
        power_toughness: PowerToughness,
    },
    Bolster(u32),
    Crew {
        amount: u32,
        timing: ActivationTiming,
        once_per_turn: bool,
    },
    Saddle {
        amount: u32,
        timing: ActivationTiming,
        once_per_turn: bool,
    },
    StaticMarker(&'static str),
    StaticMarkerText(String),
    Marker(&'static str),
    MarkerText(String),
    /// Trample over planeswalkers (CR 702.19c).
    TrampleOverPlaneswalkers,
    /// ETB token creation and Equipment attachment (CR 702.182).
    JobSelect,
    /// Cast-triggered growth based on actual mana paid versus current P/T.
    Increment,
    BolsterValue { amount: Value, display: String },
    MobilizeValue { amount: Value, display: String },
    ProtectionFromOwnColors,
    ProtectionFromColorsAmong(ObjectFilter),
}

pub fn describe_soulshift_value(value: &Value) -> String {
    if let Value::Count(filter) = value
        && filter.zone == Some(crate::zone::Zone::Battlefield)
        && filter.controller == Some(crate::target::PlayerFilter::You)
        && filter.subtypes.contains(&Subtype::Spirit)
    {
        return "the number of Spirits you control".to_string();
    }
    "that value".to_string()
}

/// The defined X of a valued keyword ("bushido X, where X is the number of
/// attacking creatures").
pub fn describe_defined_x_value(value: &Value) -> String {
    match value {
        Value::Count(filter) => format!("the number of {}", filter.description()),
        _ => "that value".to_string(),
    }
}

impl KeywordAction {
    /// Whether static grant syntax can carry this keyword. Some entries name
    /// triggered abilities; lowering expands those through the printed keyword
    /// builder instead of manufacturing a marker-only static ability.
    pub fn lowers_to_static_ability(&self) -> bool {
        matches!(
            self,
            Self::Flying
                | Self::Menace
                | Self::Banding
                | Self::Hexproof
                | Self::Haste
                | Self::Improvise
                | Self::Convoke
                | Self::AffinityForArtifacts
                | Self::CantBeCountered
                | Self::Delve
                | Self::Dredge(_)
                | Self::FirstStrike
                | Self::DoubleStrike
                | Self::Deathtouch
                | Self::Lifelink
                | Self::Vigilance
                | Self::Trample
                | Self::TrampleOverPlaneswalkers
                | Self::Reach
                | Self::Defender
                | Self::Decayed
                | Self::Flash
                | Self::Phasing
                | Self::Indestructible
                | Self::Shroud
                | Self::Daybound
                | Self::Nightbound
                | Self::Ward(_)
                | Self::Wither
                | Self::Afterlife(_)
                | Self::Fabricate(_)
                | Self::Infect
                | Self::Undying
                | Self::Persist
                | Self::Prowess
                | Self::Exalted
                // Provoke is an attack trigger (CR 702.39); a grant ("All
                // Sliver creatures have provoke") expands it like exalted.
                | Self::Provoke
                | Self::Cascade
                | Self::Storm
                | Self::Gravestorm
                | Self::Toxic(_)
                | Self::Poisonous(_)
                | Self::BattleCry
                | Self::Melee
                | Self::Myriad
                | Self::Mobilize(_)
                | Self::MobilizeValue { .. }
                | Self::Afflict(_)
                | Self::Dethrone
                | Self::Evolve
                | Self::Increment
                | Self::Ingest
                | Self::Mentor
                | Self::Skulk
                | Self::Training
                | Self::Riot
                | Self::Unleash
                | Self::Renown(_)
                | Self::Modular(_)
                | Self::Graft(_)
                | Self::Ripple(_)
                | Self::Soulbond
                | Self::Soulshift(_)
                | Self::SoulshiftValue(_)
                | Self::Outlast(_)
                | Self::Unearth(_)
                | Self::UnearthTotalCost(_)
                | Self::Eternalize(_)
                | Self::Ninjutsu(_)
                | Self::Extort
                | Self::Partner
                | Self::StartYourEngines
                | Self::Assist
                | Self::SplitSecond
                | Self::Rebound
                | Self::Sunburst
                | Self::ReadAhead
                | Self::Firebending(_)
                | Self::FirebendingValue { .. }
                | Self::Fading(_)
                | Self::Vanishing(_)
                | Self::Fear
                | Self::Intimidate
                | Self::Shadow
                | Self::Horsemanship
                | Self::Flanking
                | Self::UmbraArmor
                | Self::Landwalk(_)
                | Self::Bloodthirst(_)
                | Self::BloodthirstX
                | Self::Tribute(_)
                | Self::Rampage(_)
                | Self::Bushido(_)
                | Self::BushidoValue(_)
                | Self::Frenzy(_)
                | Self::Changeling
                | Self::HexproofFrom(_)
                | Self::ProtectionFrom(_)
                | Self::ProtectionFromAllColors
                | Self::ProtectionFromColorless
                | Self::ProtectionFromEverything
                | Self::ProtectionFromChosenPlayer
                | Self::ProtectionFromChosenColor
                | Self::ProtectionFromLastChosenColor
                | Self::ProtectionFromColorsOutsideCommanderIdentity
                | Self::ProtectionFromManaValuesOtherThanChosenNumber
                | Self::ProtectionFromFilter(_)
                | Self::ProtectionFromEachManaValueAmong(_)
                | Self::ProtectionFromCardType(_)
                | Self::ProtectionFromSubtype(_)
                | Self::ProtectionFromOwnColors
                | Self::ProtectionFromColorsAmong(_)
                | Self::Unblockable
                | Self::CantBeBlockedByMoreThan(_)
                | Self::Devoid
                | Self::Annihilator(_)
                | Self::AnnihilatorValue(_)
                // Living weapon (CR 702.92) is an ETB trigger and saddle
                // (CR 702.171) an activated ability: "Each Equipment you
                // control has living weapon", "... and has saddle 2" expand
                // through the printed keyword builder.
                | Self::LivingWeapon
                | Self::Saddle { .. }
                | Self::StaticMarker(_)
                | Self::StaticMarkerText(_)
                | Self::Marker(_)
                | Self::MarkerText(_)
        )
    }

    pub fn display_text(&self) -> String {
        fn single_color_name(colors: ColorSet) -> Option<&'static str> {
            if colors == ColorSet::WHITE {
                return Some("white");
            }
            if colors == ColorSet::BLUE {
                return Some("blue");
            }
            if colors == ColorSet::BLACK {
                return Some("black");
            }
            if colors == ColorSet::RED {
                return Some("red");
            }
            if colors == ColorSet::GREEN {
                return Some("green");
            }
            None
        }

        match self {
            Self::Flying => "Flying".to_string(),
            Self::Menace => "Menace".to_string(),
            Self::Banding => "Banding".to_string(),
            Self::Hexproof => "Hexproof".to_string(),
            Self::Haste => "Haste".to_string(),
            Self::Improvise => "Improvise".to_string(),
            Self::Convoke => "Convoke".to_string(),
            Self::AffinityForArtifacts => "Affinity for artifacts".to_string(),
            Self::CantBeCountered => "This spell can't be countered".to_string(),
            Self::Delve => "Delve".to_string(),
            Self::Dredge(amount) => format!("Dredge {amount}"),
            Self::FirstStrike => "First strike".to_string(),
            Self::DoubleStrike => "Double strike".to_string(),
            Self::Deathtouch => "Deathtouch".to_string(),
            Self::Lifelink => "Lifelink".to_string(),
            Self::Vigilance => "Vigilance".to_string(),
            Self::Trample => "Trample".to_string(),
            Self::TrampleOverPlaneswalkers => "Trample over planeswalkers".to_string(),
            Self::Reach => "Reach".to_string(),
            Self::Defender => "Defender".to_string(),
            Self::Decayed => "Decayed".to_string(),
            Self::Flash => "Flash".to_string(),
            Self::Phasing => "Phasing".to_string(),
            Self::Indestructible => "Indestructible".to_string(),
            Self::Shroud => "Shroud".to_string(),
            Self::Ward(amount) => format!("Ward {{{amount}}}"),
            Self::Wither => "Wither".to_string(),
            Self::Afflict(amount) => format!("Afflict {amount}"),
            Self::Afterlife(amount) => format!("Afterlife {amount}"),
            Self::Fabricate(amount) => format!("Fabricate {amount}"),
            Self::Infect => "Infect".to_string(),
            Self::Undying => "Undying".to_string(),
            Self::Persist => "Persist".to_string(),
            Self::Prowess => "Prowess".to_string(),
            Self::Exalted => "Exalted".to_string(),
            Self::Cascade => "Cascade".to_string(),
            Self::Storm => "Storm".to_string(),
            Self::Gravestorm => "Gravestorm".to_string(),
            Self::Toxic(amount) => format!("Toxic {amount}"),
            Self::Poisonous(amount) => format!("Poisonous {amount}"),
            Self::BattleCry => "Battle cry".to_string(),
            Self::Dethrone => "Dethrone".to_string(),
            Self::Evolve => "Evolve".to_string(),
            Self::Increment => "Increment".to_string(),
            Self::Ingest => "Ingest".to_string(),
            Self::Mentor => "Mentor".to_string(),
            Self::Skulk => "Skulk".to_string(),
            Self::Training => "Training".to_string(),
            Self::Myriad => "Myriad".to_string(),
            Self::Riot => "Riot".to_string(),
            Self::Unleash => "Unleash".to_string(),
            Self::Renown(amount) => format!("Renown {amount}"),
            Self::Modular(amount) => format!("Modular {amount}"),
            Self::ModularSunburst => "Modular-Sunburst".to_string(),
            Self::Graft(amount) => format!("Graft {amount}"),
            Self::Ripple(amount) => format!("Ripple {amount}"),
            Self::Soulbond => "Soulbond".to_string(),
            Self::Soulshift(amount) => format!("Soulshift {amount}"),
            Self::SoulshiftValue(value) => format!(
                "Soulshift X, where X is {}",
                describe_soulshift_value(value)
            ),
            Self::Recover(cost) => format!("Recover {}", cost.to_oracle()),
            Self::RecoverTotalCost(cost) => format!("Recover—{}", cost.display()),
            Self::Outlast(cost) => format!("Outlast {}", cost.to_oracle()),
            Self::Scavenge(cost) => format!("Scavenge {}", cost.to_oracle()),
            Self::Unearth(cost) => format!("Unearth {}", cost.to_oracle()),
            Self::UnearthTotalCost(cost) => format!("Unearth—{}", cost.display()),
            Self::Encore(cost) => format!("Encore {}", cost.to_oracle()),
            Self::Embalm(cost) => format!("Embalm {}", cost.to_oracle()),
            Self::Eternalize(cost) => format!("Eternalize {}", cost.display()),
            Self::Emerge(cost) => format!("Emerge {}", cost.to_oracle()),
            Self::EncoreFromSourceCost { mana_value_generic: false } => {
                "Encore. Its encore cost is equal to its mana cost".to_string()
            }
            Self::EncoreFromSourceCost { mana_value_generic: true } => {
                "Encore {X}, where X is its mana value".to_string()
            }
            Self::EmbalmFromSourceCost => {
                "Embalm. Its embalm cost is equal to its mana cost".to_string()
            }
            Self::Ninjutsu(cost) => format!("Ninjutsu {}", cost.to_oracle()),
            Self::CommanderNinjutsu(cost) => format!("Commander ninjutsu {}", cost.to_oracle()),
            Self::Backup(amount) => format!("Backup {amount}"),
            Self::Cipher => "Cipher".to_string(),
            Self::Dash(cost) => format!("Dash {}", cost.to_oracle()),
            Self::Blitz(cost) => format!("Blitz {}", cost.to_oracle()),
            Self::BlitzFromGraveyard => {
                "You may cast this card from your graveyard using its blitz ability.".to_string()
            }
            Self::Warp(cost) => format!("Warp {}", cost.to_oracle()),
            Self::Plot(cost) => format!("Plot {}", cost.to_oracle()),
            Self::Melee => "Melee".to_string(),
            Self::Mobilize(amount) => format!("Mobilize {amount}"),
            Self::MobilizeValue { display, .. } | Self::BolsterValue { display, .. } => display.clone(),
            Self::Suspend { time, cost } => time.display_keyword(cost),
            Self::Disturb(cost) => format!("Disturb {}", cost.to_oracle()),
            Self::Overload(cost) => format!("Overload {}", cost.to_oracle()),
            Self::Cleave(cost) => format!("Cleave {}", cost.to_oracle()),
            Self::Awaken { amount, cost } => format!("Awaken {amount}—{}", cost.to_oracle()),
            Self::Spectacle(cost) => format!("Spectacle {}", cost.to_oracle()),
            Self::Miracle(cost) => format!("Miracle {}", cost.to_oracle()),
            Self::Foretell(cost) => format!("Foretell {}", cost.to_oracle()),
            Self::Impending { time, cost } => format!("Impending {time}—{}", cost.to_oracle()),
            Self::Echo { text, .. } => text.clone(),
            Self::CumulativeUpkeep { text, .. } => text.clone(),
            Self::Casualty(amount) => format!("Casualty {amount}"),
            Self::VariableCasualtyPlaneswalkerCopy => {
                "Casualty X. The copy isn't legendary and has starting loyalty X.".to_string()
            }
            Self::Demonstrate => "Demonstrate".to_string(),
            Self::Conspire => "Conspire".to_string(),
            Self::Amplify(amount) => format!("Amplify {amount}"),
            Self::AuraSwap(cost) => format!("Aura swap {}", cost.to_oracle()),
            Self::Devour(amount) => format!("Devour {amount}"),
            Self::DevourVariant {
                multiplier,
                quality,
                multiplier_is_devoured_count,
                ..
            } => crate::effects::DevourEffect {
                multiplier: *multiplier,
                quality: quality.clone(),
                multiplier_is_devoured_count: *multiplier_is_devoured_count,
            }
            .keyword_text(),
            Self::Ravenous => "Ravenous".to_string(),
            Self::Ascend => "Ascend".to_string(),
            Self::Storied => "Storied".to_string(),
            Self::Daybound => "Daybound".to_string(),
            Self::Nightbound => "Nightbound".to_string(),
            Self::Haunt => "Haunt".to_string(),
            Self::Provoke => "Provoke".to_string(),
            Self::Undaunted => "Undaunted".to_string(),
            Self::Enlist => "Enlist".to_string(),
            Self::Extort => "Extort".to_string(),
            Self::Partner => "Partner".to_string(),
            Self::StartYourEngines => "Start your engines!".to_string(),
            Self::Assist => "Assist".to_string(),
            Self::SplitSecond => "Split second".to_string(),
            Self::Rebound => "Rebound".to_string(),
            Self::Sunburst => "Sunburst".to_string(),
            Self::ReadAhead => "Read ahead".to_string(),
            Self::Firebending(amount) => format!("Firebending {amount}"),
            Self::FirebendingValue { surface, .. } => format!("Firebending {surface}"),
            Self::Fading(amount) => format!("Fading {amount}"),
            Self::Vanishing(amount) => format!("Vanishing {amount}"),
            Self::Fear => "Fear".to_string(),
            Self::Intimidate => "Intimidate".to_string(),
            Self::Shadow => "Shadow".to_string(),
            Self::Horsemanship => "Horsemanship".to_string(),
            Self::Flanking => "Flanking".to_string(),
            Self::UmbraArmor => "Umbra armor".to_string(),
            Self::Landwalk(kind) => kind.display(),
            Self::Bloodthirst(amount) => format!("Bloodthirst {amount}"),
            Self::BloodthirstX => "Bloodthirst X".to_string(),
            Self::Tribute(amount) => format!("Tribute {amount}"),
            Self::Rampage(amount) => format!("Rampage {amount}"),
            Self::Bushido(amount) => format!("Bushido {amount}"),
            Self::BushidoValue(value) => format!(
                "Bushido X, where X is {}",
                describe_defined_x_value(value)
            ),
            Self::Frenzy(amount) => format!("Frenzy {amount}"),
            Self::Changeling => "Changeling".to_string(),
            Self::HexproofFrom(filter) => {
                // "hexproof from each of its colors" (Tam, Mindful
                // First-Year): the protected object's own colors.
                if let [constraint] = filter.tagged_constraints.as_slice()
                    && constraint.tag.as_str() == ironsmith_core::tag::HEXPROOF_PROTECTED_OBJECT_TAG
                    && constraint.relation
                        == ironsmith_core::TaggedOpbjectRelation::SharesColorWithTagged
                {
                    return "Hexproof from each of its colors".to_string();
                }
                let description = filter.description();
                let fragment = description
                    .strip_suffix(" permanent")
                    .or_else(|| description.strip_suffix(" spell"))
                    .or_else(|| description.strip_suffix(" source"))
                    .unwrap_or(description.as_str());
                // A bare type noun reads as a class: "hexproof from
                // planeswalkers".
                if filter.card_types.len() == 1
                    && filter.card_types[0]
                        .to_string()
                        .eq_ignore_ascii_case(fragment)
                {
                    return format!("Hexproof from {fragment}s");
                }
                format!("Hexproof from {fragment}")
            }
            Self::ProtectionFrom(colors) => single_color_name(*colors)
                .map(|name| format!("Protection from {name}"))
                .unwrap_or_else(|| "Protection from colors".to_string()),
            Self::ProtectionFromOwnColors => "Protection from each of its colors".to_string(),
            Self::ProtectionFromColorsAmong(filter) => format!(
                "Protection from each color among {}", describe_protection_mana_value_scope(filter)),
            Self::ProtectionFromAllColors => "Protection from all colors".to_string(),
            Self::ProtectionFromColorless => "Protection from colorless".to_string(),
            Self::ProtectionFromEverything => "Protection from everything".to_string(),
            Self::ProtectionFromChosenPlayer => "Protection from the chosen player".to_string(),
            Self::ProtectionFromChosenColor => "Protection from the chosen color".to_string(),
            Self::ProtectionFromLastChosenColor => {
                "Protection from the last chosen color".to_string()
            }
            Self::ProtectionFromColorsOutsideCommanderIdentity => {
                "Protection from each color that's not in your commander's color identity"
                    .to_string()
            }
            Self::ProtectionFromManaValuesOtherThanChosenNumber => {
                "Protection from each mana value other than the chosen number".to_string()
            }
            Self::ProtectionFromFilter(filter) => {
                if let Some(quality) = filter.protection_mana_value_parity_quality() {
                    format!("Protection from {quality}")
                } else if *filter == ObjectFilter::default().monocolored() {
                    "Protection from monocolored".to_string()
                } else if *filter == ObjectFilter::default().with_supertype(crate::types::Supertype::Snow) {
                    "Protection from snow".to_string()
                } else if *filter == ObjectFilter::default().multicolored() {
                    "Protection from multicolored".to_string()
                } else if let Some(chosen) = filter.protection_chosen_card_type_quality() {
                    format!("Protection from {chosen}")
                } else {
                    format!("Protection from {}", filter.description())
                }
            }
            Self::ProtectionFromEachManaValueAmong(filter) => {
                format!(
                    "Protection from each mana value among {}",
                    describe_protection_mana_value_scope(filter)
                )
            }
            Self::ProtectionFromCardType(card_type) => {
                format!(
                    "Protection from {}",
                    card_type.to_string().to_ascii_lowercase()
                )
            }
            Self::ProtectionFromSubtype(subtype) => {
                format!(
                    "Protection from {}",
                    subtype.to_string().to_ascii_lowercase()
                )
            }
            Self::Unblockable => "This can't be blocked".to_string(),
            Self::CantBeBlockedByMoreThan(count) => {
                if *count == 1 {
                    "can't be blocked by more than one creature".to_string()
                } else {
                    format!("can't be blocked by more than {count} creatures")
                }
            }
            Self::Devoid => "Devoid".to_string(),
            Self::Annihilator(amount) => format!("Annihilator {amount}"),
            Self::AnnihilatorValue(value) => format!(
                "Annihilator X, where X is {}",
                describe_defined_x_value(value)
            ),
            Self::ForMirrodin => "For Mirrodin!".to_string(),
            Self::LivingWeapon => "Living weapon".to_string(),
            Self::JobSelect => "Job select".to_string(),
            Self::Fuse => "Fuse".to_string(),
            Self::Prototype {
                cost,
                power_toughness,
            } => format!(
                "Prototype {} {}/{}",
                cost.to_oracle(),
                power_toughness.power,
                power_toughness.toughness
            ),
            Self::Bolster(amount) => format!("Bolster {amount}"),
            Self::Crew { amount, .. } => format!("Crew {amount}"),
            Self::Saddle { amount, .. } => format!("Saddle {amount}"),
            Self::StaticMarker(name) => (*name).to_string(),
            Self::StaticMarkerText(text) => text.clone(),
            Self::Marker(name) => (*name).to_string(),
            Self::MarkerText(text) => text.clone(),
        }
    }
}

fn describe_protection_mana_value_scope(filter: &ObjectFilter) -> String {
    let description = filter.description();
    let without_article = description
        .strip_prefix("an ")
        .or_else(|| description.strip_prefix("a "))
        .unwrap_or(&description);
    for (singular, plural) in [
        ("artifact", "artifacts"),
        ("creature", "creatures"),
        ("enchantment", "enchantments"),
        ("land", "lands"),
        ("permanent", "permanents"),
        ("spell", "spells"),
    ] {
        if without_article == singular {
            return plural.to_string();
        }
        if let Some(rest) = without_article.strip_prefix(&format!("{singular} ")) {
            return format!("{plural} {rest}");
        }
    }
    description
}

#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub enum IfResultPredicate {
    Did,
    /// Compiler-owned repeat gate. Lowering captures the preceding live
    /// condition before branch execution, rather than its child outcome.
    ConditionMatched,
    /// The preceding clash was won by the controller of the resolving spell
    /// or ability. Clash effects return `1` for a win and `0` otherwise, but
    /// this distinct AST surface keeps "if you win" from being flattened into
    /// the generic "if you do" result predicate before lowering.
    WonClash,
    /// The optional antecedent was accepted, regardless of whether its
    /// resulting action changed the game state. This is the semantic used by
    /// explicit "for each player who does" clauses.
    AcceptedChoice,
    DidNot,
    /// An authored `If you don't` action fallback. Runtime polarity is the
    /// same as [`DidNot`](Self::DidNot), but it refers to the immediately
    /// preceding result gate when that gate contains the optional action.
    ExplicitDidNot,
    /// An authored `Otherwise` fallback. Runtime polarity is the same as
    /// [`DidNot`](Self::DidNot), but retaining this provenance prevents an
    /// ordinary negative result branch (such as "you lose the flip") from
    /// being mistaken for a fallback to the immediately preceding gate.
    Otherwise,
    SearchedLibrary,
    DiesThisWay,
    ExcessDamageDealt,
    /// "If excess damage was dealt to a creature this way".
    ExcessDamageDealtToCreature,
    DealtDamageToPlayer,
    ExcessDamageRedirected,
    AffectedObjectMatchesCardType {
        card_type: crate::types::CardType,
        negated: bool,
    },
    /// A typed predicate over objects produced by the immediately preceding
    /// action. This keeps both runtime filtering and the authored
    /// `... this way` surface through lowering.
    PriorEffectResult(ironsmith_core::PriorEffectResultSurface),
    WasDeclined,
    Value(ironsmith_core::Comparison),
    /// A printed numeric die-result row. Retain its producer family until
    /// reference resolution; a generic numeric outcome is not a die roll.
    /// Lowering uses the existing runtime numeric-result predicate.
    DieValue(ironsmith_core::Comparison),
    AffectedObjectsShare {
        required_count: u32,
        characteristic: ironsmith_core::ObjectCharacteristic,
    },
    /// "When its power becomes 20 this way" (Inferno of the Star Mounts):
    /// the preceding pump left the source's power exactly at this value.
    /// Appended.
    SourcePowerBecomes(u32),
    /// Exact original produced objects, distinct from accepted optional costs.
    ResultObjectsMatch { filter: crate::filter::ObjectFilter, negated: bool },
    NamedActionCompleted { label:String },
    /// "When excess damage is dealt to the creature an opponent controls this
    /// way": excess damage dealt to a recipient object matching the filter.
    /// Appended.
    ExcessDamageDealtToObjectMatching(crate::filter::ObjectFilter),
}
