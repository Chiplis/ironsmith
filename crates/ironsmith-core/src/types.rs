use crate::tag::TagKeyWalk;

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum Supertype {
    Basic,
    Legendary,
    Ongoing,
    Snow,
    World,
    /// Append-only. A custom card's own supertype word ("Totemic
    /// Enchantment — Aura"), declared by its type line (CR 205.4).
    Custom(CustomSupertype),
}

/// An authored supertype name, stored inline so the type stays `Copy`.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TagKeyWalk)]
pub struct CustomSupertype {
    name: [u8; 32],
}

impl CustomSupertype {
    /// A lowercase alphabetic (or hyphenated) word of at most 32 bytes.
    pub fn new(name: &str) -> Option<Self> {
        let name = name.trim().to_ascii_lowercase();
        if name.is_empty() || name.len() > 32
            || !name.chars().all(|ch| ch.is_ascii_alphabetic() || ch == '-') {
            return None;
        }
        let mut bytes = [0; 32];
        bytes[..name.len()].copy_from_slice(name.as_bytes());
        Some(Self { name: bytes })
    }

    /// The interned spelling: custom names are few and live for the program.
    pub fn name(&self) -> &'static str {
        use std::collections::HashMap;
        use std::sync::{Mutex, OnceLock};
        static NAMES: OnceLock<Mutex<HashMap<[u8; 32], &'static str>>> = OnceLock::new();
        let mut names = NAMES.get_or_init(|| Mutex::new(HashMap::new())).lock().unwrap_or_else(|poison| poison.into_inner());
        *names.entry(self.name).or_insert_with(|| {
            let end = self.name.iter().position(|byte| *byte == 0).unwrap_or(self.name.len());
            Box::leak(String::from_utf8_lossy(&self.name[..end]).into_owned().into_boxed_str())
        })
    }
}

impl Supertype {
    pub fn name(self) -> &'static str {
        match self {
            Supertype::Basic => "basic",
            Supertype::Legendary => "legendary",
            Supertype::Ongoing => "ongoing",
            Supertype::Snow => "snow",
            Supertype::World => "world",
            Supertype::Custom(custom) => custom.name(),
        }
    }
}

impl std::fmt::Display for Supertype {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum CardType {
    Land,
    Creature,
    Artifact,
    Enchantment,
    Planeswalker,
    Instant,
    Sorcery,
    Battle,
    Plane,
    Phenomenon,
    Vanguard,
    Scheme,
    Conspiracy,
    Kindred, // Formerly Tribal
    /// CR 309.1: a nontraditional card type; dungeons begin outside the game.
    Dungeon,
}

impl CardType {
    /// Every card type in alphabetical order, including the nontraditional types (CR 205.2a).
    pub const ALL: &'static [Self] = &[
        Self::Artifact,
        Self::Battle,
        Self::Conspiracy,
        Self::Creature,
        Self::Dungeon,
        Self::Enchantment,
        Self::Instant,
        Self::Kindred,
        Self::Land,
        Self::Phenomenon,
        Self::Plane,
        Self::Planeswalker,
        Self::Scheme,
        Self::Sorcery,
        Self::Vanguard,
    ];

    /// CR 110.4: the permanent types are artifact, battle, creature,
    /// enchantment, land, and planeswalker.
    pub const fn is_permanent_type(self) -> bool {
        matches!(
            self,
            Self::Artifact
                | Self::Battle
                | Self::Creature
                | Self::Enchantment
                | Self::Land
                | Self::Planeswalker
        )
    }

    pub fn name(self) -> &'static str {
        match self {
            CardType::Land => "land",
            CardType::Creature => "creature",
            CardType::Artifact => "artifact",
            CardType::Enchantment => "enchantment",
            CardType::Planeswalker => "planeswalker",
            CardType::Instant => "instant",
            CardType::Sorcery => "sorcery",
            CardType::Battle => "battle",
            CardType::Plane => "plane",
            CardType::Phenomenon => "phenomenon",
            CardType::Vanguard => "vanguard",
            CardType::Scheme => "scheme",
            CardType::Conspiracy => "conspiracy",
            CardType::Kindred => "kindred",
            CardType::Dungeon => "dungeon",
        }
    }

    pub fn card_phrase(self) -> &'static str {
        match self {
            CardType::Land => "land card",
            CardType::Creature => "creature card",
            CardType::Artifact => "artifact card",
            CardType::Enchantment => "enchantment card",
            CardType::Planeswalker => "planeswalker card",
            CardType::Instant => "instant card",
            CardType::Sorcery => "sorcery card",
            CardType::Battle => "battle card",
            CardType::Plane => "plane card",
            CardType::Phenomenon => "phenomenon card",
            CardType::Vanguard => "vanguard card",
            CardType::Scheme => "scheme card",
            CardType::Conspiracy => "conspiracy card",
            CardType::Kindred => "kindred card",
            CardType::Dungeon => "dungeon card",
        }
    }

    pub fn plural_name(self) -> &'static str {
        match self {
            CardType::Land => "lands",
            CardType::Creature => "creatures",
            CardType::Artifact => "artifacts",
            CardType::Enchantment => "enchantments",
            CardType::Planeswalker => "planeswalkers",
            CardType::Instant => "instants",
            CardType::Sorcery => "sorceries",
            CardType::Battle => "battles",
            CardType::Plane => "planes",
            CardType::Phenomenon => "phenomena",
            CardType::Vanguard => "vanguards",
            CardType::Scheme => "schemes",
            CardType::Conspiracy => "conspiracies",
            CardType::Kindred => "kindred cards",
            CardType::Dungeon => "dungeons",
        }
    }

    pub fn selection_name(self) -> &'static str {
        match self {
            CardType::Battle | CardType::Kindred => "permanent",
            _ => self.name(),
        }
    }

    pub fn self_subject(self, fallback: &'static str) -> &'static str {
        match self {
            CardType::Instant | CardType::Sorcery => fallback,
            CardType::Creature => "creature",
            _ => self.name(),
        }
    }
}

impl std::fmt::Display for CardType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum SubtypeFamily {
    Land,
    Creature,
    Artifact,
    Enchantment,
    Spell,
    Planeswalker,
    Battle,
    Planar,
}

impl SubtypeFamily {
    pub const fn type_phrase(self) -> &'static str {
        match self {
            SubtypeFamily::Land => "land type",
            SubtypeFamily::Creature => "creature type",
            SubtypeFamily::Artifact => "artifact type",
            SubtypeFamily::Enchantment => "enchantment type",
            SubtypeFamily::Spell => "spell type",
            SubtypeFamily::Planeswalker => "planeswalker type",
            SubtypeFamily::Battle => "battle type",
            SubtypeFamily::Planar => "planar type",
        }
    }

    /// Whether `subtype` is one of this family's types.
    pub fn contains(self, subtype: Subtype) -> bool {
        subtype.belongs_to_family(self)
    }

    pub const fn all_subtypes(self) -> &'static [Subtype] {
        match self {
            SubtypeFamily::Land => Subtype::all_land_types(),
            SubtypeFamily::Creature => Subtype::all_creature_types(),
            SubtypeFamily::Artifact => Subtype::all_artifact_types(),
            SubtypeFamily::Enchantment => Subtype::all_enchantment_types(),
            SubtypeFamily::Spell => Subtype::all_spell_types(),
            SubtypeFamily::Planeswalker => Subtype::all_planeswalker_types(),
            SubtypeFamily::Battle => Subtype::all_battle_types(),
            SubtypeFamily::Planar => Subtype::all_planar_types(),
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TagKeyWalk)]
#[tag_walk(subtype)]
pub enum Subtype {
    // Basic land types
    Plains,
    Island,
    Swamp,
    Mountain,
    Forest,

    // Non-basic land types
    Desert,
    Urzas,
    Cave,
    Gate,
    Locus,
    Town,
    Lair,
    Mine,
    Planet,
    PowerPlant,
    Sphere,
    Tower,

    // Artifact/enchantment/spell types (generated from card pool sweep)
    Blood,
    Infinity,
    Powerstone,
    Stone,
    Vibranium,
    Plan,
    Quest,
    Chorus,
    Omen,
    // Creature types (alphabetical, common ones)
    Aetherborn,
    Advisor,
    Ally,
    Alien,
    Angel,
    Antelope,
    Ape,
    Aurochs,
    Army,
    Archer,
    Archon,
    Artificer,
    Assassin,
    Astartes,
    Atog,
    Avatar,
    Barbarian,
    Bard,
    Bat,
    Bear,
    Beast,
    Berserker,
    Bird,
    Blinkmoth,
    Boar,
    Cat,
    Centaur,
    Camarid,
    Citizen,
    Clown,
    Coward,
    Changeling,
    Cleric,
    Construct,
    Crab,
    Crocodile,
    Cyclops,
    Cyberman,
    Dalek,
    Dauthi,
    Deserter,
    Detective,
    Doctor,
    Demon,
    Devil,
    Dinosaur,
    Djinn,
    Efreet,
    Dog,
    Drone,
    Dragon,
    Drake,
    Druid,
    Dwarf,
    Elder,
    Egg,
    Eldrazi,
    Hamster,
    Spawn,
    Scion,
    Elemental,
    Elephant,
    Elk,
    Elf,
    Employee,
    Eye,
    Faerie,
    Fish,
    Fox,
    Fractal,
    Frog,
    Fungus,
    Gamer,
    Gargoyle,
    Giant,
    Gnome,
    Glimmer,
    Goat,
    Goblin,
    God,
    Golem,
    Gorgon,
    Gremlin,
    Germ,
    Griffin,
    Guest,
    Hag,
    Halfling,
    Harpy,
    Hellion,
    Hero,
    Hippo,
    Horror,
    Homunculus,
    Horse,
    Hound,
    Human,
    Hydra,
    Illusion,
    Imp,
    Insect,
    Inkling,
    Jackal,
    Jellyfish,
    Kavu,
    Kirin,
    Kithkin,
    Knight,
    Kobold,
    Kor,
    Kraken,
    Leech,
    Leviathan,
    Lhurgoyf,
    Lizard,
    Manticore,
    Mercenary,
    Merfolk,
    Minion,
    Mite,
    Minotaur,
    Mole,
    Monk,
    Monkey,
    Moonfolk,
    Mount,
    Mouse,
    Mutant,
    Myr,
    Naga,
    Necron,
    Nightmare,
    Ninja,
    Noble,
    Octopus,
    Ogre,
    Ooze,
    Orc,
    Otter,
    Ouphe,
    Ox,
    Oyster,
    Peasant,
    Performer,
    Pest,
    Pegasus,
    Phyrexian,
    Phoenix,
    Pincher,
    Pilot,
    Pirate,
    Plant,
    Praetor,
    Prism,
    Raccoon,
    Rabbit,
    Rat,
    Ranger,
    Reflection,
    Rebel,
    Rhino,
    Rigger,
    Rogue,
    Robot,
    Salamander,
    Saproling,
    Samurai,
    Satyr,
    Scarecrow,
    Scientist,
    Scout,
    Servo,
    Serpent,
    Shade,
    Shaman,
    Shapeshifter,
    Shark,
    Sheep,
    Skeleton,
    Slith,
    Sliver,
    Slug,
    Snake,
    Soldier,
    Sorcerer,
    Spacecraft,
    Spellshaper,
    Sphinx,
    Specter,
    Spider,
    Spike,
    Splinter,
    Spirit,
    Sponge,
    Squid,
    Squirrel,
    Starfish,
    Surrakar,
    Survivor,
    Thopter,
    Thrull,
    Tiefling,
    Tentacle,
    Toy,
    Treefolk,
    Triskelavite,
    Trilobite,
    Troll,
    Turtle,
    Tyranid,
    Unicorn,
    Utrom,
    Vampire,
    Vedalken,
    Viashino,
    Villain,
    Wall,
    Warlock,
    Warrior,
    Weird,
    Werewolf,
    Whale,
    Wizard,
    Wolf,
    Wolverine,
    Wombat,
    Worm,
    Wraith,
    Wurm,
    Yeti,
    Zombie,
    Zubera,

    // Artifact subtypes
    Attraction,
    Bobblehead,
    Book,
    Clue,
    Contraption,
    Equipment,
    Food,
    Fortification,
    Gold,
    Incubator,
    Junk,
    Lander,
    Map,
    Mutagen,
    Treasure,
    Vehicle,

    // Enchantment subtypes
    Aura,
    Background,
    Cartouche,
    Case,
    Class,
    Curse,
    Room,
    Role,
    Rune,
    Saga,
    Shard,
    Shrine,

    // Spell subtypes
    Adventure,
    Arcane,
    Lesson,
    Trap,

    // Creature types (generated from card pool sweep)
    Armadillo,
    AssemblyWorker,
    Azra,
    Badger,
    Balloon,
    Basilisk,
    Beaver,
    Beeble,
    Beholder,
    Bison,
    Bringer,
    Brushwagg,
    Ctan,
    Camel,
    Caribou,
    Capybara,
    Carrier,
    Child,
    Chimera,
    Cockatrice,
    Coyote,
    Custodes,
    Demigod,
    Dreadnought,
    Drix,
    Dryad,
    Echidna,
    Eternal,
    Ferret,
    Flagbearer,
    Gamma,
    Giraffe,
    Gith,
    Gnoll,
    Graveborn,
    Hedgehog,
    Hippogriff,
    Homarid,
    Hyena,
    Incarnation,
    Inhuman,
    Inquisitor,
    Juggernaut,
    Kangaroo,
    Kree,
    Lamia,
    Lammasu,
    Lemur,
    Licid,
    Lobster,
    Lord,
    Masticore,
    Metathran,
    Monger,
    Mongoose,
    Moogle,
    Mystic,
    Nautilus,
    Nephilim,
    Nightstalker,
    Noggle,
    Nomad,
    Nymph,
    Orgg,
    Pangolin,
    Pentavite,
    Phelddagrif,
    Platypus,
    Porcupine,
    Possum,
    Primarch,
    Processor,
    Qu,
    Rukh,
    Sable,
    Sand,
    Scorpion,
    Sculpture,
    Seal,
    Serf,
    Shiar,
    Siren,
    Skrull,
    Skunk,
    Sloth,
    Snail,
    Soltari,
    Spy,
    Symbiote,
    Synth,
    Thalakos,
    Time,
    TimeLord,
    Varmint,
    Volver,
    Walrus,
    Weasel,
    // Planeswalker types
    Ajani,
    Ashiok,
    Bolas,
    Chandra,
    Elspeth,
    Garruk,
    Gideon,
    Jace,
    Karn,
    Kaya,
    Liliana,
    Nissa,
    Sorin,
    Teferi,
    Tyvar,
    Ugin,
    Vraska,

    // Planeswalker types (generated from card pool sweep)
    Aminatou,
    Angrath,
    Arlinn,
    Bahamut,
    Basri,
    Calix,
    Comet,
    Dack,
    Dakkon,
    Daretti,
    Davriel,
    Dellian,
    Dihada,
    Domri,
    Dovin,
    Ellywick,
    Elminster,
    Estrid,
    Freyalise,
    Grist,
    Guff,
    Huatli,
    Jared,
    Jaya,
    Jeska,
    Kaito,
    Kasmina,
    Kiora,
    Koth,
    Lolth,
    Lukka,
    Minsc,
    Mordenkainen,
    Nahiri,
    Narset,
    Niko,
    Nixilis,
    Oko,
    Quintorius,
    Ral,
    Rowan,
    Saheeli,
    Samut,
    Sarkhan,
    Serra,
    Sivitri,
    Szat,
    Tamiyo,
    Tasha,
    Teyo,
    Tezzeret,
    Tibalt,
    Urza,
    Venser,
    Vivien,
    Vronos,
    Will,
    Windgrace,
    Wrenn,
    Xenagos,
    Yanggu,
    Yanling,
    Zariel,
    // Battle subtypes
    Siege,
    // Appended for CR 111.10x / 205.3g ordinal compatibility.
    Heartwood,
    // Appended creature type (CR 205.3m), ordinal-compatible.
    Llama,
    // CR 205.3m; append to preserve serialized variant ordinals.
    Orb,
    // CR 205.3m (Tetravus's Tetravite tokens); appended for ordinal stability.
    Tetravite,
    // Append new vocabulary to preserve serialized variant ordinals.
    Officer,
    Klingon,
    Tribble,
    Borg,
    Vulcan,
    ElAurian,
    Q,
    Ferengi,
    // CR 205.3n planar types and CR 205.3p dungeon type; appended to preserve
    // serialized variant ordinals.
    TheAbyss,
    Alara,
    AlfavaMetraxis,
    Amonkhet,
    AndrozaniMinor,
    Antausia,
    Apalapucia,
    Arcavios,
    Arkhos,
    Avishkar,
    Azgol,
    Belenon,
    BolassMeditationRealm,
    Capenna,
    Cridhe,
    TheDalekAsylum,
    Darillium,
    Dominaria,
    Earth,
    Echoir,
    Eldraine,
    Equilor,
    Ergamon,
    Fabacin,
    Fiora,
    Gallifrey,
    Gargantikar,
    Gobakhan,
    HorseheadNebula,
    Ikoria,
    Innistrad,
    Iquatana,
    Ir,
    Ixalan,
    Kaldheim,
    Kamigawa,
    Kandoka,
    Karsus,
    Kephalai,
    Kinshala,
    Kolbahan,
    Kylem,
    Kyneth,
    TheLibrary,
    Lorwyn,
    Luvion,
    Mars,
    Mercadia,
    Mirrodin,
    Moag,
    Mongseng,
    Moon,
    Muraganda,
    Necros,
    NewEarth,
    NewPhyrexia,
    OutsideMuttersSpiral,
    Phyrexia,
    Pyrulea,
    Rabiah,
    Rath,
    Ravnica,
    Regatha,
    Segovia,
    SerrasRealm,
    Shadowmoor,
    Shandalar,
    Shenmeng,
    Skaro,
    Tarkir,
    Theros,
    Trenzalore,
    Ulgrotha,
    UnknownPlanet,
    Valla,
    Vryn,
    Wildfire,
    Xerex,
    Zendikar,
    Zhalfir,
    Undercity,
    // Artifact subtype (Starfleet Communicator); appended to preserve
    // serialized variant ordinals.
    Communicator,
    /// Scoped custom vocabulary; append to preserve serialized ordinals.
    ArtifactOmen,
    Idol,
    Mantra,
    /// MSEM 205.3m land-type vocabulary; no inherent abilities.
    Satrapy,
    /// MSEM 205.3h artifact-type vocabulary; no inherent abilities.
    Monument,
    /// MSEM205.3r spell vocabulary and source-backed artifact spelling.
    Inscription,
    ArtifactInscription,
    /// Explicit custom vocabulary, serialized by value rather than process-local IDs.
    Custom(crate::custom_subtypes::CustomSubtype),
    // Creature type (Cloak and Phaser's Romulan tokens); appended to
    // preserve serialized variant ordinals.
    Romulan,
    // Creature type (Rise from the Nether's Mindless-One tokens); appended
    // to preserve serialized variant ordinals.
    MindlessOne,
    /// Referenced by permanent filters. No subtype family is implied.
    Dimension,
}

impl Subtype {
    const fn listed(name: &str, family: SubtypeFamily) -> Self {
        Self::Custom(crate::custom_subtypes::CustomSubtype::listed(name, family))
    }

    pub fn is_custom_vocabulary(self) -> bool {
        if let Self::Custom(value) = self {
            return !value.family.all_subtypes().contains(&self);
        }
        matches!(self, Self::ArtifactOmen | Self::Idol | Self::Mantra | Self::Satrapy | Self::Monument | Self::Inscription | Self::ArtifactInscription)
    }
    pub const fn all_land_types() -> &'static [Subtype] {
        &[
            Subtype::Plains,
            Subtype::Island,
            Subtype::Swamp,
            Subtype::Mountain,
            Subtype::Forest,
            Subtype::Desert,
            Subtype::Urzas,
            Subtype::Cave,
            Subtype::Gate,
            Subtype::Locus,
            Subtype::Town,
            Subtype::Lair,
            Subtype::Mine,
            Subtype::Planet,
            Subtype::PowerPlant,
            Subtype::Sphere,
            Subtype::Tower,
            Subtype::Satrapy,
        ]
    }

    pub const fn all_creature_types() -> &'static [Subtype] {
        const TYPES: &[Subtype] = &[
            Subtype::Aetherborn,
            Subtype::Dauthi,
            Subtype::Advisor,
            Subtype::Ally,
            Subtype::Alien,
            Subtype::Angel,
            Subtype::Antelope,
            Subtype::Ape,
            Subtype::Aurochs,
            Subtype::Army,
            Subtype::Archer,
            Subtype::Archon,
            Subtype::Artificer,
            Subtype::Assassin,
            Subtype::Astartes,
            Subtype::Atog,
            Subtype::Avatar,
            Subtype::Barbarian,
            Subtype::Bard,
            Subtype::Bat,
            Subtype::Bear,
            Subtype::Beast,
            Subtype::Berserker,
            Subtype::Bird,
            Subtype::Blinkmoth,
            Subtype::Boar,
            Subtype::Cat,
            Subtype::Centaur,
            Subtype::Camarid,
            Subtype::Citizen,
            Subtype::Clown,
            Subtype::Coward,
            Subtype::Cleric,
            Subtype::Construct,
            Subtype::Crab,
            Subtype::Crocodile,
            Subtype::Cyclops,
            Subtype::Cyberman,
            Subtype::Dalek,
            Subtype::Deserter,
            Subtype::Detective,
            Subtype::Doctor,
            Subtype::Demon,
            Subtype::Devil,
            Subtype::Dinosaur,
            Subtype::Djinn,
            Subtype::Efreet,
            Subtype::Dog,
            Subtype::Drone,
            Subtype::Dragon,
            Subtype::Drake,
            Subtype::Druid,
            Subtype::Dwarf,
            Subtype::Elder,
            Subtype::Egg,
            Subtype::Eldrazi,
            Subtype::Hamster,
            Subtype::Spawn,
            Subtype::Scion,
            Subtype::Elemental,
            Subtype::Elephant,
            Subtype::Elk,
            Subtype::Elf,
            Subtype::Employee,
            Subtype::Eye,
            Subtype::Faerie,
            Subtype::Fish,
            Subtype::Fox,
            Subtype::Fractal,
            Subtype::Frog,
            Subtype::Fungus,
            Subtype::Gamer,
            Subtype::Gargoyle,
            Subtype::Giant,
            Subtype::Gnome,
            Subtype::Glimmer,
            Subtype::Goat,
            Subtype::Goblin,
            Subtype::God,
            Subtype::Golem,
            Subtype::Gorgon,
            Subtype::Gremlin,
            Subtype::Germ,
            Subtype::Griffin,
            Subtype::Guest,
            Subtype::Hag,
            Subtype::Halfling,
            Subtype::Harpy,
            Subtype::Hellion,
            Subtype::Hero,
            Subtype::Hippo,
            Subtype::Horror,
            Subtype::Homunculus,
            Subtype::Horse,
            Subtype::Human,
            Subtype::Hydra,
            Subtype::Illusion,
            Subtype::Imp,
            Subtype::Insect,
            Subtype::Inkling,
            Subtype::Jackal,
            Subtype::Jellyfish,
            Subtype::Kavu,
            Subtype::Kirin,
            Subtype::Kithkin,
            Subtype::Knight,
            Subtype::Kobold,
            Subtype::Kor,
            Subtype::Kraken,
            Subtype::Leech,
            Subtype::Leviathan,
            Subtype::Lhurgoyf,
            Subtype::Lizard,
            Subtype::Manticore,
            Subtype::Mercenary,
            Subtype::Merfolk,
            Subtype::Minion,
            Subtype::Mite,
            Subtype::Minotaur,
            Subtype::Mole,
            Subtype::Monk,
            Subtype::Monkey,
            Subtype::Moonfolk,
            Subtype::Mount,
            Subtype::Mouse,
            Subtype::Mutant,
            Subtype::Myr,
            Subtype::Necron,
            Subtype::Nightmare,
            Subtype::Ninja,
            Subtype::Noble,
            Subtype::Octopus,
            Subtype::Ogre,
            Subtype::Ooze,
            Subtype::Orb,
            Subtype::Orc,
            Subtype::Otter,
            Subtype::Ouphe,
            Subtype::Ox,
            Subtype::Oyster,
            Subtype::Peasant,
            Subtype::Performer,
            Subtype::Pest,
            Subtype::Pegasus,
            Subtype::Phyrexian,
            Subtype::Phoenix,
            Subtype::Pincher,
            Subtype::Pilot,
            Subtype::Pirate,
            Subtype::Plant,
            Subtype::Praetor,
            Subtype::Prism,
            Subtype::Raccoon,
            Subtype::Rabbit,
            Subtype::Rat,
            Subtype::Ranger,
            Subtype::Reflection,
            Subtype::Rebel,
            Subtype::Rhino,
            Subtype::Rigger,
            Subtype::Rogue,
            Subtype::Robot,
            Subtype::Salamander,
            Subtype::Saproling,
            Subtype::Samurai,
            Subtype::Satyr,
            Subtype::Scarecrow,
            Subtype::Scientist,
            Subtype::Scout,
            Subtype::Servo,
            Subtype::Serpent,
            Subtype::Shade,
            Subtype::Shaman,
            Subtype::Shapeshifter,
            Subtype::Shark,
            Subtype::Sheep,
            Subtype::Skeleton,
            Subtype::Slith,
            Subtype::Sliver,
            Subtype::Slug,
            Subtype::Snake,
            Subtype::Soldier,
            Subtype::Sorcerer,
            Subtype::Spellshaper,
            Subtype::Sphinx,
            Subtype::Specter,
            Subtype::Spider,
            Subtype::Spike,
            Subtype::Splinter,
            Subtype::Spirit,
            Subtype::Sponge,
            Subtype::Squid,
            Subtype::Squirrel,
            Subtype::Starfish,
            Subtype::Surrakar,
            Subtype::Survivor,
            Subtype::Tetravite,
            Subtype::Thopter,
            Subtype::Thrull,
            Subtype::Tiefling,
            Subtype::Tentacle,
            Subtype::Toy,
            Subtype::Treefolk,
            Subtype::Triskelavite,
            Subtype::Trilobite,
            Subtype::Troll,
            Subtype::Turtle,
            Subtype::Tyranid,
            Subtype::Unicorn,
            Subtype::Utrom,
            Subtype::Vampire,
            Subtype::Vedalken,
            Subtype::Villain,
            Subtype::Wall,
            Subtype::Warlock,
            Subtype::Warrior,
            Subtype::Weird,
            Subtype::Werewolf,
            Subtype::Whale,
            Subtype::Wizard,
            Subtype::Wolf,
            Subtype::Wolverine,
            Subtype::Wombat,
            Subtype::Worm,
            Subtype::Wraith,
            Subtype::Wurm,
            Subtype::Yeti,
            Subtype::Zombie,
            Subtype::Zubera,
            Subtype::Armadillo,
            Subtype::AssemblyWorker,
            Subtype::Azra,
            Subtype::Badger,
            Subtype::Balloon,
            Subtype::Basilisk,
            Subtype::Beaver,
            Subtype::Beeble,
            Subtype::Beholder,
            Subtype::Bison,
            Subtype::Bringer,
            Subtype::Brushwagg,
            Subtype::Ctan,
            Subtype::Camel,
            Subtype::Caribou,
            Subtype::Capybara,
            Subtype::Carrier,
            Subtype::Child,
            Subtype::Chimera,
            Subtype::Cockatrice,
            Subtype::Coyote,
            Subtype::Custodes,
            Subtype::Demigod,
            Subtype::Dreadnought,
            Subtype::Drix,
            Subtype::Dryad,
            Subtype::Echidna,
            Subtype::Eternal,
            Subtype::Ferret,
            Subtype::Flagbearer,
            Subtype::Gamma,
            Subtype::Giraffe,
            Subtype::Gith,
            Subtype::Gnoll,
            Subtype::Graveborn,
            Subtype::Hedgehog,
            Subtype::Hippogriff,
            Subtype::Homarid,
            Subtype::Hyena,
            Subtype::Incarnation,
            Subtype::Inhuman,
            Subtype::Inquisitor,
            Subtype::Juggernaut,
            Subtype::Kangaroo,
            Subtype::Kree,
            Subtype::Lamia,
            Subtype::Lammasu,
            Subtype::Lemur,
            Subtype::Licid,
            Subtype::Lobster,
            Subtype::Masticore,
            Subtype::Metathran,
            Subtype::Monger,
            Subtype::Mongoose,
            Subtype::Moogle,
            Subtype::Mystic,
            Subtype::Nautilus,
            Subtype::Nephilim,
            Subtype::Nightstalker,
            Subtype::Noggle,
            Subtype::Nomad,
            Subtype::Nymph,
            Subtype::Orgg,
            Subtype::Pangolin,
            Subtype::Pentavite,
            Subtype::Phelddagrif,
            Subtype::Platypus,
            Subtype::Porcupine,
            Subtype::Possum,
            Subtype::Primarch,
            Subtype::Processor,
            Subtype::Qu,
            Subtype::Sable,
            Subtype::Sand,
            Subtype::Scorpion,
            Subtype::Sculpture,
            Subtype::Seal,
            Subtype::Serf,
            Subtype::Shiar,
            Subtype::Siren,
            Subtype::Skrull,
            Subtype::Skunk,
            Subtype::Sloth,
            Subtype::Snail,
            Subtype::Soltari,
            Subtype::Spy,
            Subtype::Symbiote,
            Subtype::Synth,
            Subtype::Thalakos,
            Subtype::TimeLord,
            Subtype::Varmint,
            Subtype::Volver,
            Subtype::Walrus,
            Subtype::Weasel,
            Subtype::Llama,
            Subtype::Officer,
            Subtype::Klingon,
            Subtype::Tribble,
            Subtype::Borg,
            Subtype::Vulcan,
            Subtype::ElAurian,
            Subtype::Q,
            Subtype::Ferengi,
            Subtype::Romulan,
            Subtype::MindlessOne,
            Subtype::listed("Aenar", SubtypeFamily::Creature),
            Subtype::listed("Andorian", SubtypeFamily::Creature),
            Subtype::listed("Android", SubtypeFamily::Creature),
            Subtype::listed("Bajoran", SubtypeFamily::Creature),
            Subtype::listed("Betazoid", SubtypeFamily::Creature),
            Subtype::listed("Bolian", SubtypeFamily::Creature),
            Subtype::listed("Brikar", SubtypeFamily::Creature),
            Subtype::listed("Caitian", SubtypeFamily::Creature),
            Subtype::listed("Cardassian", SubtypeFamily::Creature),
            Subtype::listed("Denobulan", SubtypeFamily::Creature),
            Subtype::listed("Edosian", SubtypeFamily::Creature),
            Subtype::listed("Excalbian", SubtypeFamily::Creature),
            Subtype::listed("Gorn", SubtypeFamily::Creature),
            Subtype::listed("Hirogen", SubtypeFamily::Creature),
            Subtype::listed("Illyrian", SubtypeFamily::Creature),
            Subtype::listed("Jem'Hadar", SubtypeFamily::Creature),
            Subtype::listed("Kelpien", SubtypeFamily::Creature),
            Subtype::listed("Kwejian", SubtypeFamily::Creature),
            Subtype::listed("Lanthanite", SubtypeFamily::Creature),
            Subtype::listed("Medusan", SubtypeFamily::Creature),
            Subtype::listed("Melkotian", SubtypeFamily::Creature),
            Subtype::listed("Na'kuhl", SubtypeFamily::Creature),
            Subtype::listed("Ocampa", SubtypeFamily::Creature),
            Subtype::listed("Orion", SubtypeFamily::Creature),
            Subtype::listed("Talaxian", SubtypeFamily::Creature),
            Subtype::listed("Talosian", SubtypeFamily::Creature),
            Subtype::listed("Tamarian", SubtypeFamily::Creature),
            Subtype::listed("Tellarite", SubtypeFamily::Creature),
            Subtype::listed("Tholian", SubtypeFamily::Creature),
            Subtype::listed("Tosk", SubtypeFamily::Creature),
            Subtype::listed("Trill", SubtypeFamily::Creature),
            Subtype::listed("Vau-N'Akat", SubtypeFamily::Creature),
            Subtype::listed("Vorta", SubtypeFamily::Creature),
            Subtype::listed("Xindi", SubtypeFamily::Creature),
        ];
        TYPES
    }

    pub const fn all_artifact_types() -> &'static [Subtype] {
        &[
            Subtype::Attraction,
            Subtype::Bobblehead,
            Subtype::Book,
            Subtype::Clue,
            Subtype::Contraption,
            Subtype::Equipment,
            Subtype::Food,
            Subtype::Fortification,
            Subtype::Gold,
            Subtype::Incubator,
            Subtype::Junk,
            Subtype::Lander,
            Subtype::Map,
            Subtype::Mutagen,
            Subtype::Treasure,
            Subtype::Vehicle,
            Subtype::Blood,
            Subtype::Infinity,
            Subtype::Powerstone,
            Subtype::Spacecraft,
            Subtype::Stone,
            Subtype::Vibranium,
            Subtype::Heartwood,
            Subtype::Communicator,
            Subtype::ArtifactOmen,
            Subtype::Idol,
            Subtype::Monument,
            Subtype::ArtifactInscription,
        ]
    }

    pub const fn all_enchantment_types() -> &'static [Subtype] {
        &[
            Subtype::Aura,
            Subtype::Background,
            Subtype::Cartouche,
            Subtype::Case,
            Subtype::Class,
            Subtype::Curse,
            Subtype::Room,
            Subtype::Role,
            Subtype::Rune,
            Subtype::Saga,
            Subtype::Shard,
            Subtype::Shrine,
            Subtype::Plan,
        ]
    }

    pub const fn all_spell_types() -> &'static [Subtype] {
        &[
            Subtype::Adventure,
            Subtype::Arcane,
            Subtype::Lesson,
            Subtype::Trap,
            Subtype::Omen,
            Subtype::Mantra,
            Subtype::Inscription,
        ]
    }

    pub const fn all_planeswalker_types() -> &'static [Subtype] {
        const TYPES: &[Subtype] = &[
            Subtype::listed("Arzakon", SubtypeFamily::Planeswalker),
            Subtype::listed("Dyfed", SubtypeFamily::Planeswalker),
            Subtype::listed("Feroz", SubtypeFamily::Planeswalker),
            Subtype::listed("Greensleeves", SubtypeFamily::Planeswalker),
            Subtype::listed("Sifa", SubtypeFamily::Planeswalker),
            Subtype::listed("Thomil", SubtypeFamily::Planeswalker),
            Subtype::listed("Worzel", SubtypeFamily::Planeswalker),
            Subtype::Ajani,
            Subtype::Ashiok,
            Subtype::Bolas,
            Subtype::Chandra,
            Subtype::Elspeth,
            Subtype::Garruk,
            Subtype::Gideon,
            Subtype::Jace,
            Subtype::Karn,
            Subtype::Kaya,
            Subtype::Liliana,
            Subtype::Nissa,
            Subtype::Sorin,
            Subtype::Teferi,
            Subtype::Tyvar,
            Subtype::Ugin,
            Subtype::Vraska,
            Subtype::Aminatou,
            Subtype::Angrath,
            Subtype::Arlinn,
            Subtype::Bahamut,
            Subtype::Basri,
            Subtype::Calix,
            Subtype::Comet,
            Subtype::Dack,
            Subtype::Dakkon,
            Subtype::Daretti,
            Subtype::Davriel,
            Subtype::Dellian,
            Subtype::Dihada,
            Subtype::Domri,
            Subtype::Dovin,
            Subtype::Ellywick,
            Subtype::Elminster,
            Subtype::Estrid,
            Subtype::Freyalise,
            Subtype::Grist,
            Subtype::Guff,
            Subtype::Huatli,
            Subtype::Jared,
            Subtype::Jaya,
            Subtype::Jeska,
            Subtype::Kaito,
            Subtype::Kasmina,
            Subtype::Kiora,
            Subtype::Koth,
            Subtype::Lolth,
            Subtype::Lukka,
            Subtype::Minsc,
            Subtype::Mordenkainen,
            Subtype::Nahiri,
            Subtype::Narset,
            Subtype::Niko,
            Subtype::Nixilis,
            Subtype::Oko,
            Subtype::Quintorius,
            Subtype::Ral,
            Subtype::Rowan,
            Subtype::Saheeli,
            Subtype::Samut,
            Subtype::Sarkhan,
            Subtype::Serra,
            Subtype::Sivitri,
            Subtype::Szat,
            Subtype::Tamiyo,
            Subtype::Tasha,
            Subtype::Teyo,
            Subtype::Tezzeret,
            Subtype::Tibalt,
            Subtype::Urza,
            Subtype::Venser,
            Subtype::Vivien,
            Subtype::Vronos,
            Subtype::Will,
            Subtype::Windgrace,
            Subtype::Wrenn,
            Subtype::Xenagos,
            Subtype::Yanggu,
            Subtype::Yanling,
            Subtype::Zariel,
        ];
        TYPES
    }

    /// CR 205.3n: the planar types. Each is one subtype even when its name
    /// is several words long (CR 311.3).
    pub const fn all_planar_types() -> &'static [Subtype] {
        &[
            Subtype::TheAbyss,
            Subtype::Alara,
            Subtype::AlfavaMetraxis,
            Subtype::Amonkhet,
            Subtype::AndrozaniMinor,
            Subtype::Antausia,
            Subtype::Apalapucia,
            Subtype::Arcavios,
            Subtype::Arkhos,
            Subtype::Avishkar,
            Subtype::Azgol,
            Subtype::Belenon,
            Subtype::BolassMeditationRealm,
            Subtype::Capenna,
            Subtype::Cridhe,
            Subtype::TheDalekAsylum,
            Subtype::Darillium,
            Subtype::Dominaria,
            Subtype::Earth,
            Subtype::Echoir,
            Subtype::Eldraine,
            Subtype::Equilor,
            Subtype::Ergamon,
            Subtype::Fabacin,
            Subtype::Fiora,
            Subtype::Gallifrey,
            Subtype::Gargantikar,
            Subtype::Gobakhan,
            Subtype::HorseheadNebula,
            Subtype::Ikoria,
            Subtype::Innistrad,
            Subtype::Iquatana,
            Subtype::Ir,
            Subtype::Ixalan,
            Subtype::Kaldheim,
            Subtype::Kamigawa,
            Subtype::Kandoka,
            Subtype::Karsus,
            Subtype::Kephalai,
            Subtype::Kinshala,
            Subtype::Kolbahan,
            Subtype::Kylem,
            Subtype::Kyneth,
            Subtype::TheLibrary,
            Subtype::Lorwyn,
            Subtype::Luvion,
            Subtype::Mars,
            Subtype::Mercadia,
            Subtype::Mirrodin,
            Subtype::Moag,
            Subtype::Mongseng,
            Subtype::Moon,
            Subtype::Muraganda,
            Subtype::Necros,
            Subtype::NewEarth,
            Subtype::NewPhyrexia,
            Subtype::OutsideMuttersSpiral,
            Subtype::Phyrexia,
            Subtype::Pyrulea,
            Subtype::Rabiah,
            Subtype::Rath,
            Subtype::Ravnica,
            Subtype::Regatha,
            Subtype::Segovia,
            Subtype::SerrasRealm,
            Subtype::Shadowmoor,
            Subtype::Shandalar,
            Subtype::Shenmeng,
            Subtype::Skaro,
            Subtype::Spacecraft,
            Subtype::Tarkir,
            Subtype::Theros,
            Subtype::Time,
            Subtype::Trenzalore,
            Subtype::Ulgrotha,
            Subtype::UnknownPlanet,
            Subtype::Valla,
            Subtype::Vryn,
            Subtype::Wildfire,
            Subtype::Xerex,
            Subtype::Zendikar,
            Subtype::Zhalfir,
        ]
    }

    /// CR 205.3n / 311.3: the planar type whose full name is `name`.
    pub fn planar_type_from_name(name: &str) -> Option<Subtype> {
        if let Some(subtype) = crate::custom_subtypes::lookup(name)
            && subtype.belongs_to_family(SubtypeFamily::Planar) { return Some(subtype); }
        const NAMES: &[(&str, Subtype)] = &[
            ("The Abyss", Subtype::TheAbyss),
            ("Alara", Subtype::Alara),
            ("Alfava Metraxis", Subtype::AlfavaMetraxis),
            ("Amonkhet", Subtype::Amonkhet),
            ("Androzani Minor", Subtype::AndrozaniMinor),
            ("Antausia", Subtype::Antausia),
            ("Apalapucia", Subtype::Apalapucia),
            ("Arcavios", Subtype::Arcavios),
            ("Arkhos", Subtype::Arkhos),
            ("Avishkar", Subtype::Avishkar),
            ("Azgol", Subtype::Azgol),
            ("Belenon", Subtype::Belenon),
            ("Bolas's Meditation Realm", Subtype::BolassMeditationRealm),
            ("Capenna", Subtype::Capenna),
            ("Cridhe", Subtype::Cridhe),
            ("The Dalek Asylum", Subtype::TheDalekAsylum),
            ("Darillium", Subtype::Darillium),
            ("Dominaria", Subtype::Dominaria),
            ("Earth", Subtype::Earth),
            ("Echoir", Subtype::Echoir),
            ("Eldraine", Subtype::Eldraine),
            ("Equilor", Subtype::Equilor),
            ("Ergamon", Subtype::Ergamon),
            ("Fabacin", Subtype::Fabacin),
            ("Fiora", Subtype::Fiora),
            ("Gallifrey", Subtype::Gallifrey),
            ("Gargantikar", Subtype::Gargantikar),
            ("Gobakhan", Subtype::Gobakhan),
            ("Horsehead Nebula", Subtype::HorseheadNebula),
            ("Ikoria", Subtype::Ikoria),
            ("Innistrad", Subtype::Innistrad),
            ("Iquatana", Subtype::Iquatana),
            ("Ir", Subtype::Ir),
            ("Ixalan", Subtype::Ixalan),
            ("Kaldheim", Subtype::Kaldheim),
            ("Kamigawa", Subtype::Kamigawa),
            ("Kandoka", Subtype::Kandoka),
            ("Karsus", Subtype::Karsus),
            ("Kephalai", Subtype::Kephalai),
            ("Kinshala", Subtype::Kinshala),
            ("Kolbahan", Subtype::Kolbahan),
            ("Kylem", Subtype::Kylem),
            ("Kyneth", Subtype::Kyneth),
            ("The Library", Subtype::TheLibrary),
            ("Lorwyn", Subtype::Lorwyn),
            ("Luvion", Subtype::Luvion),
            ("Mars", Subtype::Mars),
            ("Mercadia", Subtype::Mercadia),
            ("Mirrodin", Subtype::Mirrodin),
            ("Moag", Subtype::Moag),
            ("Mongseng", Subtype::Mongseng),
            ("Moon", Subtype::Moon),
            ("Muraganda", Subtype::Muraganda),
            ("Necros", Subtype::Necros),
            ("New Earth", Subtype::NewEarth),
            ("New Phyrexia", Subtype::NewPhyrexia),
            ("Outside Mutter's Spiral", Subtype::OutsideMuttersSpiral),
            ("Phyrexia", Subtype::Phyrexia),
            ("Pyrulea", Subtype::Pyrulea),
            ("Rabiah", Subtype::Rabiah),
            ("Rath", Subtype::Rath),
            ("Ravnica", Subtype::Ravnica),
            ("Regatha", Subtype::Regatha),
            ("Segovia", Subtype::Segovia),
            ("Serra's Realm", Subtype::SerrasRealm),
            ("Shadowmoor", Subtype::Shadowmoor),
            ("Shandalar", Subtype::Shandalar),
            ("Shenmeng", Subtype::Shenmeng),
            ("Skaro", Subtype::Skaro),
            ("Spacecraft", Subtype::Spacecraft),
            ("Tarkir", Subtype::Tarkir),
            ("Theros", Subtype::Theros),
            ("Time", Subtype::Time),
            ("Trenzalore", Subtype::Trenzalore),
            ("Ulgrotha", Subtype::Ulgrotha),
            ("Unknown Planet", Subtype::UnknownPlanet),
            ("Valla", Subtype::Valla),
            ("Vryn", Subtype::Vryn),
            ("Wildfire", Subtype::Wildfire),
            ("Xerex", Subtype::Xerex),
            ("Zendikar", Subtype::Zendikar),
            ("Zhalfir", Subtype::Zhalfir),
        ];
        let name = name.trim().replace(['’', '‘'], "'");
        NAMES
            .iter()
            .find(|(candidate, _)| candidate.eq_ignore_ascii_case(&name))
            .map(|(_, subtype)| *subtype)
    }

    pub fn is_planar_subtype(&self) -> bool {
        matches!(self, Subtype::Custom(value) if value.belongs_to_family(SubtypeFamily::Planar)) || Self::all_planar_types().contains(self)
    }

    /// CR 205.3p: the dungeon types.
    pub fn is_dungeon_subtype(&self) -> bool {
        matches!(self, Subtype::Undercity)
    }

    pub const fn all_battle_types() -> &'static [Subtype] {
        &[Subtype::Siege]
    }

    pub fn display_name(self) -> String {
        match self {
            Subtype::Custom(value) => value.display_name(),
            Subtype::ArtifactOmen => "Omen".to_string(),
            Subtype::ArtifactInscription => "Inscription".to_string(),
            Subtype::Urzas => "Urza's".to_string(),
            Subtype::AssemblyWorker => "Assembly-Worker".to_string(),
            Subtype::Ctan => "C'tan".to_string(),
            Subtype::PowerPlant => "Power-Plant".to_string(),
            Subtype::Shiar => "Shi'ar".to_string(),
            Subtype::ElAurian => "El-Aurian".to_string(),
            Subtype::MindlessOne => "Mindless-One".to_string(),
            Subtype::BolassMeditationRealm => "Bolas's Meditation Realm".to_string(),
            Subtype::OutsideMuttersSpiral => "Outside Mutter's Spiral".to_string(),
            Subtype::SerrasRealm => "Serra's Realm".to_string(),
            _ => split_pascal_case_identifier(&format!("{self:?}")),
        }
    }

    /// Returns true if this is a basic land type.
    pub fn is_basic_land_type(&self) -> bool {
        matches!(
            self,
            Subtype::Plains
                | Subtype::Island
                | Subtype::Swamp
                | Subtype::Mountain
                | Subtype::Forest
        )
    }

    /// The nonbasic land types (CR 205.3i) this engine models.
    pub const fn nonbasic_land_types() -> &'static [Subtype] {
        &[
            Subtype::Cave,
            Subtype::Desert,
            Subtype::Gate,
            Subtype::Lair,
            Subtype::Locus,
            Subtype::Mine,
            Subtype::Planet,
            Subtype::PowerPlant,
            Subtype::Sphere,
            Subtype::Tower,
            Subtype::Town,
            Subtype::Urzas,
            Subtype::Satrapy,
        ]
    }

    /// Returns true if this is a land subtype (basic or non-basic).
    ///
    /// Used by Blood Moon and similar effects to determine which subtypes
    /// to replace. Non-land subtypes (Saga, Aura, creature types, etc.)
    /// are preserved.
    pub fn is_land_subtype(&self) -> bool {
        matches!(self, Subtype::Custom(value) if value.belongs_to_family(SubtypeFamily::Land)) || self.is_basic_land_type() || Self::nonbasic_land_types().contains(self)
    }

    /// Returns true if this is a creature type.
    pub fn is_creature_type(&self) -> bool {
        matches!(self, Subtype::Custom(value) if value.belongs_to_family(SubtypeFamily::Creature)) || Self::all_creature_types().contains(self)
    }

    pub fn is_artifact_subtype(&self) -> bool {
        matches!(self, Subtype::Custom(value) if value.belongs_to_family(SubtypeFamily::Artifact)) || Self::all_artifact_types().contains(self)
    }

    pub fn is_enchantment_subtype(&self) -> bool {
        matches!(self, Subtype::Custom(value) if value.belongs_to_family(SubtypeFamily::Enchantment)) || Self::all_enchantment_types().contains(self)
    }

    pub fn is_spell_subtype(&self) -> bool {
        matches!(self, Subtype::Custom(value) if value.belongs_to_family(SubtypeFamily::Spell)) || Self::all_spell_types().contains(self)
    }

    pub fn is_planeswalker_subtype(&self) -> bool {
        matches!(self, Subtype::Custom(value) if value.belongs_to_family(SubtypeFamily::Planeswalker)) || Self::all_planeswalker_types().contains(self)
    }

    pub fn belongs_to_family(&self, family: SubtypeFamily) -> bool {
        match family {
            SubtypeFamily::Land => self.is_land_subtype(),
            SubtypeFamily::Creature => self.is_creature_type(),
            SubtypeFamily::Artifact => self.is_artifact_subtype(),
            SubtypeFamily::Enchantment => self.is_enchantment_subtype(),
            SubtypeFamily::Spell => self.is_spell_subtype(),
            SubtypeFamily::Planeswalker => self.is_planeswalker_subtype(),
            SubtypeFamily::Battle => self.is_battle_subtype(),
            SubtypeFamily::Planar => self.is_planar_subtype(),
        }
    }

    pub fn is_battle_subtype(&self) -> bool {
        matches!(self, Subtype::Custom(value) if value.belongs_to_family(SubtypeFamily::Battle)) || matches!(self, Subtype::Siege)
    }
}

impl std::fmt::Display for Subtype {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.display_name())
    }
}

fn split_pascal_case_identifier(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 4);
    for (idx, ch) in raw.chars().enumerate() {
        if idx > 0 && ch.is_ascii_uppercase() {
            out.push(' ');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_basic_land_types() {
        assert!(Subtype::Plains.is_basic_land_type());
        assert!(Subtype::Island.is_basic_land_type());
        assert!(Subtype::Swamp.is_basic_land_type());
        assert!(Subtype::Mountain.is_basic_land_type());
        assert!(Subtype::Forest.is_basic_land_type());
        assert!(!Subtype::Human.is_basic_land_type());
    }

    #[test]
    fn test_creature_types() {
        assert!(Subtype::Human.is_creature_type());
        assert!(Subtype::Elf.is_creature_type());
        assert!(Subtype::Goblin.is_creature_type());
        assert!(Subtype::Bat.is_creature_type());
        assert!(Subtype::Pest.is_creature_type());
        assert!(Subtype::Fractal.is_creature_type());
        assert!(Subtype::TimeLord.is_creature_type());
        assert_eq!(Subtype::TimeLord.to_string(), "Time Lord");
        assert!(!Subtype::Plains.is_creature_type());
        assert!(!Subtype::Equipment.is_creature_type());
    }

    #[test]
    fn test_subtype_family_membership() {
        assert!(Subtype::Equipment.belongs_to_family(SubtypeFamily::Artifact));
        assert!(Subtype::Aura.belongs_to_family(SubtypeFamily::Enchantment));
        assert!(Subtype::Arcane.belongs_to_family(SubtypeFamily::Spell));
        for subtype in Subtype::all_planeswalker_types() {
            assert!(subtype.belongs_to_family(SubtypeFamily::Planeswalker), "{subtype}");
            assert!(!subtype.is_creature_type(), "{subtype} is a planeswalker subtype");
        }
        assert!(!Subtype::Elf.belongs_to_family(SubtypeFamily::Artifact));
    }
}

#[cfg(test)]
mod artifact_family_consistency_tests {
    use super::*;
    #[test]
    fn every_canonical_artifact_subtype_survives_family_classification() {
        for subtype in Subtype::all_artifact_types() {
            assert!(subtype.is_artifact_subtype(), "{subtype}");
            assert!(subtype.belongs_to_family(SubtypeFamily::Artifact));
        }
        assert!(Subtype::Heartwood.is_artifact_subtype());
        assert!(Subtype::Vibranium.is_artifact_subtype());
        assert!(!Subtype::Heartwood.is_creature_type());
        assert!(!Subtype::Vibranium.is_creature_type());
    }
}
