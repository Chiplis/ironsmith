//! Lethal damage in a single SBA pass. Check the queue before choosing
//! targets, making optional payments, or resolving any of the triggers.
use super::*;
use Scope::*;
use Witness::*;
use ironsmith::{Subtype, TriggerQueue};

#[derive(Copy, Clone)]
enum Scope {
    Mine,
    OtherMine,
    Opponent,
    Everyone,
    Others,
    OneBatch,
}

#[derive(Copy, Clone)]
enum Witness {
    Plain,
    Counter,
    Artifact,
    Tribe(Subtype),
}

#[derive(Copy, Clone, Debug, PartialEq)]
enum Variant {
    Matching,
    Unqualified,
    Token,
}

fn simultaneous(id: usize, scope: Scope, witness: Witness, nontoken: bool) {
    let card_def = card(id);
    // Counts for the source alone, with an ally, with an enemy, and
    // with two allies and one enemy, respectively. The source always dies.
    let counts = match scope {
        Mine => [1, 2, 1, 3],
        OtherMine => [0, 1, 0, 2],
        Opponent => [0, 0, 1, 1],
        Everyone => [1, 2, 2, 4],
        Others => [0, 1, 1, 3],
        OneBatch => [0, 1, 1, 1],
    };
    use Variant::*;
    let trial = |owners: &[PlayerId], variant: Variant, expected| {
        let mut g = game();
        let source = g.create_object_from_definition(&card_def, A, Zone::Battlefield);
        if matches!(witness, Counter) {
            g.add_counters(source, CounterType::PlusOnePlusOne, 1);
        }
        let mut victims = vec![source];
        for owner in owners {
            let mut builder = CardDefinitionBuilder::new(CardId::new(), "Bystander")
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(2, 2));
            if variant != Unqualified {
                builder = match witness {
                    Tribe(t) => builder.subtypes(vec![t]),
                    Artifact => builder.card_types(vec![CardType::Artifact, CardType::Creature]),
                    _ => builder,
                };
            }
            let mut def = builder.build();
            def.card.is_token = variant == Token;
            let other = g.create_object_from_definition(&def, *owner, Zone::Battlefield);
            if matches!(witness, Counter) && variant != Unqualified {
                g.add_counters(other, CounterType::PlusOnePlusOne, 1);
            }
            victims.push(other);
        }
        for &victim in &victims {
            g.mark_damage(victim, 100);
        }
        let mut queue = TriggerQueue::new();
        ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut queue).unwrap();
        assert!(victims.iter().all(|v| !g.battlefield.contains(v)));
        assert_eq!(
            queue
                .entries
                .iter()
                .filter(|e| e.source == source && e.controller == A)
                .count(),
            expected,
            "r{id}: simultaneous deaths with {owners:?}, variant={variant:?}"
        );
    };
    trial(&[], Matching, counts[0]);
    trial(&[A], Matching, counts[1]);
    trial(&[B], Matching, counts[2]);
    trial(&[A, A, B], Matching, counts[3]);
    if nontoken {
        trial(&[A], Token, counts[0]);
    }
    if !matches!(witness, Plain) {
        trial(&[A], Unqualified, counts[0]);
    }
}

// Agent Venom
#[test]
fn r1109() {
    simultaneous(1109, OtherMine, Plain, true);
}

// Alharu, Solemn Ritualist
#[test]
fn r1583() {
    simultaneous(1583, Mine, Counter, true);
}

// Anafenza, Unyielding Lineage
#[test]
fn r2092() {
    simultaneous(2092, OtherMine, Plain, true);
}

// Anax, Hardened in the Forge
#[test]
fn r2125() {
    simultaneous(2125, Mine, Plain, true);
}

// Archghoul of Thraben
#[test]
fn r3168() {
    simultaneous(3168, Mine, Tribe(Subtype::Zombie), false);
}

// Atla Palani, Nest Tender
#[test]
fn r4141() {
    simultaneous(4141, OtherMine, Tribe(Subtype::Egg), false);
}

// Basri's Lieutenant
#[test]
fn r5467() {
    simultaneous(5467, Mine, Counter, false);
}

// Bishop of Wings
#[test]
fn r6451() {
    simultaneous(6451, OtherMine, Tribe(Subtype::Angel), false);
}

// Boggart Cursecrafter
#[test]
fn r7561() {
    simultaneous(7561, OtherMine, Tribe(Subtype::Goblin), false);
}

// Butcher of Malakir
#[test]
fn r9159() {
    simultaneous(9159, Mine, Plain, false);
}

// Colfenor, the Last Yew
#[test]
fn r12248() {
    simultaneous(12248, Mine, Plain, false);
}

// Cordial Vampire
#[test]
fn r13292() {
    simultaneous(13292, Everyone, Plain, false);
}

// Demon of Dark Schemes
#[test]
fn r16438() {
    simultaneous(16438, Others, Plain, false);
}

// Disciple of the Vault
#[test]
fn r17295() {
    simultaneous(17295, Others, Artifact, false);
}

// Elas il-Kor, Sadistic Pilgrim
#[test]
fn r19665() {
    simultaneous(19665, OtherMine, Plain, false);
}

// Gimli, Counter of Kills
#[test]
fn r26883() {
    simultaneous(26883, Opponent, Plain, false);
}

// Great Fierce Bee
#[test]
fn r28557() {
    simultaneous(28557, OneBatch, Plain, false);
}

// Harvester of Souls
#[test]
fn r29993() {
    simultaneous(29993, Others, Plain, true);
}

// Heirloom Auntie
#[test]
fn r30401() {
    simultaneous(30401, OtherMine, Plain, false);
}

// High-Society Hunter
#[test]
fn r31061() {
    simultaneous(31061, Others, Plain, true);
}

// Hissing Iguanar
#[test]
fn r31142() {
    simultaneous(31142, Others, Plain, false);
}

// Judith, the Scourge Diva
#[test]
fn r35541() {
    simultaneous(35541, Mine, Plain, true);
}

// Krenko, Baron of Tin Street
#[test]
fn r37589() {
    simultaneous(37589, Others, Artifact, false);
}

// Locthwain Lancer
#[test]
fn r39411() {
    simultaneous(39411, Mine, Tribe(Subtype::Knight), true);
}

// Luminous Broodmoth
#[test]
fn r39928() {
    simultaneous(39928, OtherMine, Plain, false);
}

// Marionette Master
#[test]
fn r40935() {
    simultaneous(40935, OtherMine, Artifact, false);
}

// Massacre Wurm
#[test]
fn r41182() {
    simultaneous(41182, Opponent, Plain, false);
}

// Meltstrider Eulogist
#[test]
fn r41567() {
    simultaneous(41567, Mine, Counter, false);
}

// Merchant of Truth
#[test]
fn r41685() {
    simultaneous(41685, Mine, Plain, true);
}

// Miara, Thorn of the Glade
#[test]
fn r41982() {
    simultaneous(41982, Mine, Tribe(Subtype::Elf), false);
}

// Midnight Entourage
#[test]
fn r42059() {
    simultaneous(42059, Mine, Tribe(Subtype::Aetherborn), false);
}

// Midnight Reaper
#[test]
fn r42079() {
    simultaneous(42079, Mine, Plain, true);
}

// Moonstone Eulogist
#[test]
fn r43562() {
    simultaneous(43562, Opponent, Plain, false);
}

// Morbid Opportunist
#[test]
fn r43596() {
    simultaneous(43596, OneBatch, Plain, false);
}

// Murder of Crows
#[test]
fn r43936() {
    simultaneous(43936, Others, Plain, false);
}

// Omnath, Locus of Rage
#[test]
fn r46722() {
    simultaneous(46722, Mine, Tribe(Subtype::Elemental), false);
}

// Pashalik Mons
#[test]
fn r48093() {
    simultaneous(48093, Mine, Tribe(Subtype::Goblin), false);
}

// Pawn of Ulamog
#[test]
fn r48253() {
    simultaneous(48253, Mine, Plain, true);
}

// Pitiless Plunderer
#[test]
fn r49241() {
    simultaneous(49241, OtherMine, Plain, false);
}

// Plague Belcher
#[test]
fn r49271() {
    simultaneous(49271, OtherMine, Tribe(Subtype::Zombie), false);
}

// Rage Thrower
#[test]
fn r51531() {
    simultaneous(51531, Others, Plain, false);
}

// Reaper of the Wilds
#[test]
fn r52510() {
    simultaneous(52510, Others, Plain, false);
}

// Rundvelt Hordemaster
#[test]
fn r55183() {
    simultaneous(55183, Mine, Tribe(Subtype::Goblin), false);
}

// Siege Veteran
#[test]
fn r58983() {
    simultaneous(58983, OtherMine, Tribe(Subtype::Soldier), true);
}

// Sly Requisitioner
#[test]
fn r60217() {
    simultaneous(60217, OtherMine, Artifact, true);
}

// Spinner of Souls
#[test]
fn r61688() {
    simultaneous(61688, OtherMine, Plain, true);
}

// Spiteful Prankster
#[test]
fn r61836() {
    simultaneous(61836, Others, Plain, false);
}

// Undead Augur
#[test]
fn r71086() {
    simultaneous(71086, Mine, Tribe(Subtype::Zombie), false);
}

// Warteye Witch
#[test]
fn r74372() {
    simultaneous(74372, Mine, Plain, false);
}

// Xathrid Necromancer
#[test]
fn r76222() {
    simultaneous(76222, Mine, Tribe(Subtype::Human), false);
}
