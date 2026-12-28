## Independent review of wave26e

* **38049 Lat-Nam’s Legacy**. With no card in hand to shuffle, the spell still leaves an upkeep trigger on the stack. The delayed draw should be conditional on the shuffle. The compiled spell contains ShuffleObjectsIntoLibraryEffect and IfEffect. Inspect how the empty shuffle is reported. The failed assertion precedes the actual draw.
* **38342 Legacy’s Allure**. Even the unpumped control fails target validation after the sacrifice. The 2/2 was legal when two treasure counters were present. Revalidation needs to use the sacrificed enchantment's last known counter count while checking the creature's current power.

Lagrella was changed to leave through an actual resolving effect so pending duration returns can complete. Lazav and Lazotep Quarry now expose X to the target requirement extractor on the source as well as the stack entry. These require reruns.
