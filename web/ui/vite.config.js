import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'
import tailwindcss from '@tailwindcss/vite'
import path from 'path'
import { createHash } from 'node:crypto'
import { readFileSync, readdirSync, rmSync } from 'node:fs'
import process from 'node:process'
import { lanLobbyPlugin } from './scripts/lan/service.mjs'


export default defineConfig(({ mode }) => {
  const cardGlint = JSON.parse(readFileSync(path.resolve(__dirname, 'node_modules/.cache/card-glint/current.json'), 'utf8'));
  const runtimeHash = createHash('sha256');
  for (const file of ['engine.js', 'engine_bg.wasm', 'compiler.js', 'compiler_bg.wasm', 'verifier.js', 'verifier_bg.wasm', 'ironsmith.js']) {
    runtimeHash.update(file).update(readFileSync(path.resolve(__dirname, '../wasm_demo/pkg', file)));
  }
  // Peers must agree on proof rules and worker behavior as well as engine code.
  const protocolFiles = [
    'src/workers/wasmGameWorker.js', 'src/hooks/usePeerLobby.js',
    ...readdirSync(path.resolve(__dirname, 'src/hooks/peer-lobby')).filter(file => file.endsWith('.js'))
      .sort().map(file => `src/hooks/peer-lobby/${file}`),
    ...['game-methods', 'preview-crypto-material', 'multiplayer-audit', 'audit-replay', 'sync-commands',
      'shared-priority', 'sync-command-resolve', 'sync-object-identity', 'ziffle-runtime-manifest', 'ziffle-reveal-token-collection',
      'ziffle-disclosure-origin', 'ziffle-private-epochs'].map(file => `src/lib/${file}.js`),
  ];
  for (const file of protocolFiles) {
    runtimeHash.update(file).update(readFileSync(path.resolve(__dirname, file)));
  }
  runtimeHash.update(readFileSync(path.resolve(__dirname, 'public/cards/.ironsmith_frontend_cards_checksum')));
  const runtimeVersion = runtimeHash.digest('hex');
  let https;
  if (mode === 'lan' && (process.env.LAN_TLS_CERT || process.env.LAN_TLS_KEY)) {
    if (!process.env.LAN_TLS_CERT || !process.env.LAN_TLS_KEY) throw new Error('Set both LAN_TLS_CERT and LAN_TLS_KEY');
    https = { cert: readFileSync(process.env.LAN_TLS_CERT), key: readFileSync(process.env.LAN_TLS_KEY) };
  }
  // Concurrent LAN, development, and browser-test servers must not replace
  // each other's optimized React chunks underneath an active module graph.
  const cacheDir = path.resolve(__dirname, 'node_modules', process.env.NODE_TEST_CONTEXT
    ? `.vite-test-${process.pid}` : `.vite-${mode}-${process.pid}`);
  // No later process reuses a test's cache, so it goes when the test does.
  if (process.env.NODE_TEST_CONTEXT && !process.env.IRONSMITH_TEST_CACHE_CLEANUP) {
    process.env.IRONSMITH_TEST_CACHE_CLEANUP = String(process.pid);
    process.once('exit', () => rmSync(cacheDir, { recursive: true, force: true }));
  }
  return {
    base: './',
    cacheDir,
    plugins: [react(), tailwindcss(), ...(mode === 'lan' ? [lanLobbyPlugin()] : [])],
    define: {
      __CARD_GLINT_REVISION__: JSON.stringify(cardGlint.revision),
      __CARD_GLINT_ASSETS__: JSON.stringify(cardGlint.assets || null),
      __CARD_PRINTINGS__: JSON.stringify(cardGlint.printings || null),
      __IRONSMITH_RUNTIME_VERSION__: JSON.stringify(runtimeVersion),
      'import.meta.env.VITE_LAN_LOBBY': JSON.stringify(mode === 'lan' ? 'true' : 'false'),
    },
    resolve: {
      dedupe: ['react', 'react-dom'],
      alias: {
        '@': path.resolve(__dirname, './src'),
      },
    },
    server: {
      https,
      watch: { ignored: ['**/public/cards/**', '**/public/card-glint/**', '**/public/hand-frames/**'] },
      fs: {
        allow: ['..', '../..'],
      },
    },
    preview: { https },
  };
})
