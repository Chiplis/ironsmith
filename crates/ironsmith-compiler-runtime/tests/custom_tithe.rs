//! Exact-count optional mixed permanent payments retain custom receipts.
#[test]
fn named_additional_receipt_does_not_match_unrelated_payments_or_official_keywords() {
 use ironsmith_core::{OptionalCostRef,OptionalCostKind,OptionalCostsPaid};
 let mut paid=OptionalCostsPaid::default();let mut chosen=OptionalCostRef::with_discriminator(OptionalCostKind::Additional,"first independent payment");chosen.custom_keyword=Some("tithe".into());paid.mark_label_paid(chosen);
 assert!(paid.was_paid_label("Tithe"));assert!(!paid.was_paid_label("Harness"));assert!(!paid.was_paid_label("Kicker"));
 let mut unrelated=OptionalCostsPaid::default();unrelated.mark_label_paid(OptionalCostRef::with_discriminator(OptionalCostKind::Additional,"tithe"));assert!(!unrelated.was_paid_label("Tithe"),"opaque discriminators are not inferred as custom identities");
 let mut official=OptionalCostsPaid::default();official.mark_label_paid("Kicker");assert!(!official.was_paid_label("Tithe"));
}
