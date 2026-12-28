# Wonderscape Sage 75816 and 75817

Wave 11b used the real activation and returned a Forest with a continuous
effect adding Cave or Gate to pay its cost. The unmodified nonbasic Forest
control drew and discarded as expected. With an added nonbasic land
subtype, resolution still discarded one card instead of zero. The ability
must use the subtype immediately before the return. The revised fixture
also checks that the added subtype is live before activation.

Inspect the return-to-hand cost snapshot and the subsequent condition's
lookup of that land. The land's printed characteristics in hand contain
only Forest. The cases share a single potential last-known-information bug.
