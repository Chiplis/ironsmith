import { useMemo } from "react";
import { useGame } from "@/context/GameContext";
import useHorizontalWheelScroll from "@/hooks/useHorizontalWheelScroll";
import { buildObjectNameById } from "@/lib/decision-object-meta";
import { StripCardNames } from "./strip-card-names";

export default function DecisionStripBody({ children }) {
  const { state } = useGame();
  const names = useMemo(() => buildObjectNameById(state), [state]);
  const scrollRef = useHorizontalWheelScroll(true);
  return (
    <div id="battlefield-decision-options" ref={scrollRef}
      className="desktop-decision-window__body action-strip-decision-content">
      <StripCardNames.Provider value={names}>{children}</StripCardNames.Provider>
    </div>
  );
}
