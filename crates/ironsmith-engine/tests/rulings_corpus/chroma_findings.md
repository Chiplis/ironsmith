# Granted sunburst produced no entry counters

Wave 8b rows 40042, 60569 and 60571. Lux Artillery and Solar Array both
generated the expected cast triggers. The zero-color control passed.
After one trigger resolved, a creature paid for with two colors entered
with zero +1/+1 counters instead of two.

The initial test used a staged spell with a recorded payment. The updated
test actually pays the cost through priority and compares a printed
sunburst control before testing one and two granted instances. Confirm
the discrepancy with that rerun. Both grants use ApplyContinuousEffect
on the spell. Check whether the subsequent prospective entry still sees
the granted counter replacement and the payment colors.
