import { readFileSync } from 'node:fs';
import { readBank } from '../src/lib/audio/foley.js';
import { renderSound } from '../src/lib/audio/instruments.js';

const bytes = readFileSync(new URL('../src/lib/audio/foley.bin', import.meta.url));
const bank = readBank(bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength));
export const render = (sound, event) => renderSound(bank, sound, event);
