### Odric, Blood-Cursed 46392
Two creatures with lifelink and different variants of hexproof produced one Blood. Expect two for lifelink and hexproof, each counted once. In `effects/helpers/value_eval.rs`, `StaticAbilitiesAmong` tests exact ability IDs, so check normalization of HexproofFrom to Hexproof. Added explicit continuous state refresh for confirmation.

### Olórin's Searing Light 46669
With two instants in the caster's graveyard, the lone opponent's 2-power creature left the battlefield but their life stayed at 20. Expected 18. The compiled spell uses a PriorEffectMetric for the exiled card. Inspect per-opponent tracking of the exile and last-known power. The control now explicitly checks power and exile before comparing life. The +3 counter scenario needs a rerun after that first case passes.
