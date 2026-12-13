// Score by event, even when the catalog shares a take across multiple actions.
// The payment and cast accents are close together, so leave room for the card.
export function manaSound(mix, key) {
  const { room, hit, swell, body, random, pick } = mix;
  const speed = random(.93, 1.07);
  switch (key) {
    case 'mana_payout': {
      // A short inward rush collapses into a low impact, then recedes.
      const at = random(137, 159);
      room(1390 / speed, .235, .265, 810);
      swell('air', at - 33, random(.43, .61), -1.95 * speed, 1.3, -.13);
      hit('fabric3', at - 8, .45, -.91 * speed, -.16, { high: 2850 });
      hit(pick('thud0', 'thud1'), at, 1.03, .72 * speed, .06, { high: 1450 });
      hit(pick('punch0', 'punch1'), at + 7, .77, .87 * speed, .13, { high: 2700 });
      hit('snap', at + 1, .26, .71 * speed, -.09);
      swell('silk', at + 19, random(.09, .19), 1.26 * speed, .98);
      body(at - 9, random(52, 73), .62, 91, 1.39);
      swell('rumble', at + 39, .77, random(.73, .97), 1.05);
      swell('air', at + 141, .15, .69, 1.48, .13);
      break;
    }
    case 'mana_hit':
      room(650 / speed, .181, .17, 400);
      hit('book0', 46, .57, 1.34 * speed, -.12, { high: 3500 });
      hit('fold', 57, .39, 1.3 * speed, .16);
      body(44, 162 * speed, .56, 44, -.31);
      swell('silk', 51, .125, 2.35 * speed);
      break;
    case 'mana_swish':
      room(890 / speed, .195, .23, 520);
      swell('air', 162, .54, 1.34 * speed, 1.72);
      swell('rumble', 189, .65, 1.29 * speed, 1.45);
      hit('slide6', 179, .43, .76 * speed, .31);
      break;
    case 'combat_manawheel_open':
      room(154, .106, .08, 110);
      hit('page0', 37, .7, 1.5, -.1, { low: 2400 });
      hit('snap', 41, .45, 1.8, .15, { low: 1800 });
      break;
    case 'combat_manawheel_close':
      room(394, .092, .13, 215);
      swell('silk', 103, .39, 2.15, .92);
      hit('slide3', 106, .67, .91, .1, { low: 1100 });
      break;
    case 'combat_manawheel_click':
      room(375 / speed, .125, .16, 187);
      hit('chip2', 37, .54, speed * 1.35, .04, { high: 4600 });
      hit('page2', 58, .36, 1.38 * speed, -.14);
      swell('silk', 101, .12, 1.75 * speed);
      break;
    case 'combat_manawheel_rollover':
      room(278 / speed, .076, .1, 134);
      hit('step0', 34, .48, 1.24 * speed, -.09);
      hit('pack', 52, .32, 1.38 * speed, .1);
      break;
    default:
      return false;
  }
  return true;
}
