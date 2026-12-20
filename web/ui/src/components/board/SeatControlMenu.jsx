import { Bot, Fish } from "lucide-react";
import { useState } from "react";
import useUiText from "@/i18n/useUiText";
import { useGame } from "@/context/GameContext";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { seatControlMode } from "@/lib/hotseat-follow.js";

export default function SeatControlMenu({ state, player }) {
  const ui = useUiText();
  const { automatedSeats, setSeatControl } = useGame();
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const mode = seatControlMode(state, automatedSeats, player?.id);
  const aiAvailable = (state?.players || []).length === 2;
  const choose = async (next) => {
    if (busy) return;
    setBusy(true);
    try {
      if (await setSeatControl(player.id, next) !== false) setOpen(false);
    } finally {
      setBusy(false);
    }
  };
  const Icon = mode === "ai" ? Bot : Fish;
  const options = [
    { mode: "off", icon: Fish, label: ui("Goldfish off"), detail: ui("Never plays anything and passes priority and decisions automatically.") },
    { mode: "on", icon: Fish, label: ui("Goldfish on"), detail: ui("You control this player too; stops and priority decide when control switches.") },
    { mode: "ai", icon: Bot, label: ui("IronSmith"), detail: ui("Chooses plays, attacks, and blocks for this player."), disabled: !aiAvailable },
  ];
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <button type="button" className="player-goldfish-toggle" data-seat-control={mode}
          aria-label={ui("Player control")}
          title={ui(mode === "ai" ? "IronSmith controls this player" : mode === "off" ? "Goldfish off: this player passes and answers its own choices" : "Goldfish on: you control this player")}
          onPointerDown={event => event.stopPropagation()}
          onClick={event => event.stopPropagation()}>
          <Icon size={16} aria-hidden="true" />
        </button>
      </PopoverTrigger>
      <PopoverContent side="bottom" align="start" className="seat-control-menu w-64 p-1"
        onPointerDown={event => event.stopPropagation()} onClick={event => event.stopPropagation()}>
        <div role="menu" aria-label={ui("Player control")} className="grid gap-1">
          {options.map(option => (
            <button key={option.mode} type="button" role="menuitemradio" aria-checked={mode === option.mode}
              className="seat-control-option" data-seat-control={option.mode} disabled={busy || option.disabled}
              title={option.disabled ? ui("AI control needs a two-player game") : undefined}
              onClick={() => choose(option.mode)}>
              <span className="seat-control-icon"><option.icon size={16} aria-hidden="true" /></span>
              <span className="grid gap-0.5 text-left">
                <span className="seat-control-label">{option.label}</span>
                <span className="seat-control-detail">{option.detail}</span>
              </span>
            </button>
          ))}
        </div>
      </PopoverContent>
    </Popover>
  );
}
