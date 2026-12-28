## Sliver Legion counts the remaining Sliver as its own bonus

Wave 5a ruling 60161 failed at the other Sliver's power check in `gods.rs`. With Sliver Legion and one 2/3 Sliver, each initially received +1/+1. Changing Legion's only subtype to Human passed the subtype assertion and removed its own boost. The other Sliver retained power 3. Its expected power is 2 because there are now zero **other** Slivers. No other Sliver or boost was present.

The ability still applies to Slivers after its source changes type. The count must exclude each recipient individually. The compiled Legion has a Sliver count filter with `other: true`. Inspect `AnthemValue::uses_affected_object` in `ironsmith-core/src/anthem_model.rs` and `anthem_value_as_layer_value` in `ironsmith-engine/src/static_abilities/continuous.rs`. This filter appears to become a source-relative count, which would exclude Legion instead of the recipient. Other anthems with similar wording need separate verification.
