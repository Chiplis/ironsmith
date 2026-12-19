const api = window.__ironsmithE2E; const log = [];
for (let i = 0; i < 40; i++) {
  const st = await api.runtimeState(); const d = st?.decision; if (i === 0) log.push(typeof st + ":" + Object.keys(st || {}).slice(0,8).join(","));
  if (!d) { await new Promise(r => setTimeout(r, 300)); continue; }
  log.push(`${d.kind}:${d.player}`);
  if (d.kind === "blockers" || d.kind === "declare_blockers") break;
  if (d.kind === "attackers" || d.kind === "declare_attackers") {
    const decls = (d.attacker_options || []).map(o => ({ creature: Number(o.creature), target: { kind: "player", player: 0 } }));
    await api.dispatch({ type: "declare_attackers", declarations: decls }, "probe");
  } else {
    const pass = (d.actions || []).find(a => a.kind === "pass_priority");
    if (!pass) { log.push("nopass"); break; }
    await api.dispatch({ type: "priority_action", action_index: Number(pass.index), ...(pass.action_ref ? { action_ref: pass.action_ref } : {}) }, "probe");
  }
  await new Promise(r => setTimeout(r, 400));
}
return log.join(" ");
