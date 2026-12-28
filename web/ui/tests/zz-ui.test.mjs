import { test, withFullUiMatch } from './zz-log.js';
test('repro', {timeout:1500000}, async () => { const d='30 Swamp\n30 Island';
 await withFullUiMatch({hostDeckText:d,guestDeckText:d,hands:[{least:4},{least:2}]}, async m => {}); });