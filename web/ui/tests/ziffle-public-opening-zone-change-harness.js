import React from 'react';
import { createRoot } from 'react-dom/client';
import { flushSync } from 'react-dom';
import { createSealedOpeningStore } from '../src/lib/sealed-openings.js';
import { registerReactHooks } from '../src/lib/verified-session/hook-runtime.js';
import { usePeerLobbyConnections } from '../src/hooks/peer-lobby/connections.js';
import { usePeerLobbyAuditMaterial } from '../src/hooks/peer-lobby/audit-material.js';

registerReactHooks(React);

export function mountOpeningServices(base, services) {
  if (!Object.hasOwn(base, 'sealedOpeningsRef')) {
    base.sealedOpeningsRef = { current: createSealedOpeningStore() };
  }
  function Harness() {
    Object.assign(services.current, usePeerLobbyConnections(base, services), usePeerLobbyAuditMaterial(base, services));
    return null;
  }
  const root = createRoot(document.getElementById('root'));
  flushSync(() => root.render(React.createElement(Harness)));
  return root;
}
