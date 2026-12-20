import { useContext } from "react";
import { CombatArrowContext, CombatArrowControlsContext } from "@/context/CombatArrowContext.shared";

export function useCombatArrows() {
  const ctx = useContext(CombatArrowContext);
  if (!ctx) throw new Error("useCombatArrows must be inside CombatArrowProvider");
  return ctx;
}

export function useCombatArrowControls() {
  const ctx = useContext(CombatArrowControlsContext);
  if (!ctx) throw new Error("useCombatArrowControls must be inside CombatArrowProvider");
  return ctx;
}
