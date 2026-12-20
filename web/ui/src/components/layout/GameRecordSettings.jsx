import { useState, useSyncExternalStore } from "react";
import useUiText from "@/i18n/useUiText";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import {
  exportGameRecords, readGameRecordConsent, storeGameRecordConsent, subscribeGameRecordConsent,
} from "@/lib/game-records";

// Opt-in for lib/game-records.js. Off unless the person turns it on.
export default function GameRecordSettings() {
  const ui = useUiText();
  const consent = useSyncExternalStore(subscribeGameRecordConsent, () => readGameRecordConsent(), () => false);
  const [busy, setBusy] = useState(false);
  async function download() {
    setBusy(true);
    try {
      const text = await exportGameRecords();
      const url = URL.createObjectURL(new Blob([text], { type: "application/x-ndjson" }));
      const link = document.createElement("a");
      link.href = url;
      link.download = "ironsmith-games.jsonl";
      link.click();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
    } finally {
      setBusy(false);
    }
  }
  return (
    <>
      <label className="settings-check">
        <Checkbox
          checked={consent}
          title={ui("Keep a record of your finished local games (decks, shuffle and every choice) to help train and test the AI. Multiplayer games are never recorded.")}
          onCheckedChange={(value) => storeGameRecordConsent(Boolean(value))}
        />
        {ui("Save my games to improve the AI")}
      </label>
      {consent ? (
        <Button variant="secondary" disabled={busy} onClick={download}>
          {ui("Export saved games")}
        </Button>
      ) : null}
    </>
  );
}
