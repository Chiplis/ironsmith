# Licid family triage

Wave 9a reported 48 failures among 50 rows. The failures fall into three groups.

## Illusionary Mask

Eleven rulings (32377–32380 and 32382–32388) stopped at the same step. The activation spent the two mana supplied, but resolution left no creature spell on the stack. Examples include Grizzly Bears paid for with two green mana and a creature costing two blue mana paid for with two blue mana. The decision maker selects a legal card and accepts the optional cast when offered. The expected result is a face-down spell on the stack. The downstream assertions for privacy, morph, ETB, countering and replacement effects were never reached. Treat this as one candidate casting issue, with those downstream behaviors still unverified.

The fixture now checks the announced X, the recorded mana and the candidate's eligibility before resolving. The eligibility control in 32380 also includes a green cost and a three-mana cost against two blue mana. Wave 9c passed the activation amount and eligibility checks in all eleven failures. The first legal case in 32380 stopped before the later negative controls ran.

Independent review found a zone mismatch. The compiler grammar in `crates/ironsmith-compiler-grammar/src/effect_sentences/dispatch_entry.rs` constructs `CastFaceDownUsingActivationMana` with `ObjectFilter::creature()`. The shipped `web/ui/public/cards/illusionary-mask.json` confirms this filter requires Battlefield. In `src/effects/player/cast_face_down_using_activation_mana.rs`, the engine adds the mana constraint but keeps that zone while filtering the hand. The zone check in `src/filter/subject.rs` excludes ordinary hand cards. The choice therefore cannot include the eligible creature. Correct the hand filter and regenerate the catalog before checking downstream behavior.

## Historical Mirage cleanup wording

The ten rulings 3524, 28427, 38898, 44231, 44736, 47995, 53020, 60530, 61542 and 74240 distinguish which effect supplied permission to cast the enchantment. The current Oracle text for all ten in the local card snapshot instead checks whether the spell was cast at a time a sorcery could not have been cast. Leyline of Anticipation grants permission to cast spells as though they had flash and does not change that timing test. All ten passed the normal main-phase and late-cast controls. All ten were sacrificed at cleanup after the end-step cast with Leyline present, consistent with current Oracle. The corrected tests now require sacrifice after both late casts, with and without Leyline. Exclude these rows from current engine defect counts.

## Licid detachment

Twenty-seven observations, including 9510, 9511 and 69467, checked that the Licid was unattached immediately after paying to end the effect. Its original types had already returned. The low-level special action does not itself perform the next state-based action check. The fixture now runs that check before asserting detachment and survival, as required by rule 704.5p. The relevant branch in `src/rules/state_based.rs` queues `AttachmentBecomesUnattached` for an attached creature. The Clear cases still check that the spell destroys the attached Aura in the control and fails against the restored creature. Re-run before inferring any remaining defect.
