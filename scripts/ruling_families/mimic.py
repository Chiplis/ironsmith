"""Frozen ordinals are scoped to the printed card, including unique interactions."""
_CASES = {
    "Gigantoplasm": "26812:boost 26814:base 26817:x 26818:nested 26819:ability 26820:overwrite 26821:none",
    "Vesuvan Doppelganger": "72768:same 72769:damage 72771:type 72772:switch 72774:shroud 72775:ability 72776:face 72777:color 72778:self 72779:decline",
    "Renegade Doppelganger": "53115:cleanup 53117:nested 53119:token 53121:etb 53122:lki 53125:boost 53126:shroud 53127:decline 53128:legend",
    "Infinite Reflection": "33029:etb 33030:printed 33032:switch 33033:token 33034:remove 33037:opponent 33038:counters",
    "Volrath, the Shapestealer": "73801:cda 73802:face 73803:legend 73804:nested 73805:sick 73807:cancel 73808:boost 73809:ability 73810:token 73811:printed",
    "Cytoshape": "15033:self 15034:cleanup 15035:boost 15036:face 15037:nested 15038:shroud 15039:printed",
    "Crystalline Resonance": "14449:printed 14451:legend 14452:walker 14453:aura 14455:sick 14456:nested 14457:repeat 14458:boost 14459:ability",
    "Mirage Mirror": "42445:legend 42446:aura 42447:sick 42448:nested 42449:boost 42450:repeat 42451:printed 42452:loss",
    "Protean Thaumaturge": "50515:nested 50516:boost 50518:ability 50519:printed 50520:lasting",
    "Artisan of Forms": "3693:printed 3697:token 3698:ability 3699:illegal 3700:lasting 3701:etb 3702:decline",
    "Saheeli, Sublime Artificer": "55671:boost 55672:sick 55673:nested 55677:printed 55678:artifact",
    "Shapesharer": "58197:boost 58198:loss 58199:face 58200:nested 58202:printed 58203:self 58204:illegal",
    "True Polymorph": "69963:boost 69964:illegal 69965:sick 69966:nested 69968:printed 69969:lasting",
    "Metamorphic Alteration": "41905:token 41906:nested 41908:self 41909:printed 41910:locked 41911:locked",
}
_INDEX = {(name, int(k)): scenario for name, values in _CASES.items()
          for k, scenario in (item.split(":") for item in values.split())}

def select(row, card):
    return _INDEX.get((row["card"], int(row["id"])))
