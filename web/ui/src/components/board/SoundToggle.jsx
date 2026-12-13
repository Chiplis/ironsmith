import { useSyncExternalStore } from "react";
import { Volume2, VolumeX } from "lucide-react";
import useUiText from "@/i18n/useUiText";
import { DEFAULT_VOLUME, getVolume, subscribeVolume, toggleMute } from "@/lib/audio/player";

export default function SoundToggle() {
  const ui = useUiText();
  const volume = useSyncExternalStore(subscribeVolume, getVolume, () => DEFAULT_VOLUME);
  const Icon = volume ? Volume2 : VolumeX;
  return (
    <button
      type="button"
      className="sound-toggle"
      aria-label={ui("Mute sound effects")}
      aria-pressed={!volume}
      title={volume ? ui("Mute sound effects") : ui("Unmute sound effects")}
      onClick={event => {
        event.stopPropagation();
        toggleMute();
      }}
    >
      <Icon size={18} aria-hidden="true" />
    </button>
  );
}
