# Transcendent Master's level 12 indestructible

In wave 5b, r69438 placed twelve level counters on Transcendent Master.
The live ability query returned indestructible and toughness was positive,
yet a normal destroy effect removed it from the battlefield. The other
seven indestructible cases passed. The fixture now explicitly refreshes
continuous state after leveling to separate stale replacement state from
a defect in the destruction path. Verify against the next run before
classifying this as a gameplay issue.
