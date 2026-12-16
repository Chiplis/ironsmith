import { GameProvider } from "@/context/GameContext";
import { HoverProvider } from "@/context/HoverContext";
import { DragProvider } from "@/context/DragContext";
import { ObjectSelectionProvider } from "@/context/ObjectSelectionContext";
import { CombatArrowProvider } from "@/context/CombatArrowContext";
import { TooltipProvider } from "@/components/ui/tooltip";
import Shell from "@/components/layout/Shell";
import VisualIndicatorsPreview from "@/components/layout/VisualIndicatorsPreview";

import CardGlintZonePreparation from "@/components/cards/CardGlintZonePreparation";

const visualIndicatorsPreview = typeof window !== "undefined"
  && new URLSearchParams(window.location.search).get("test") === "visual-indicators";

export default function GameTable({ hidden }) {
  return (
    <GameProvider>
      <CardGlintZonePreparation />
      <ObjectSelectionProvider>
        <HoverProvider>
          <DragProvider>
            <CombatArrowProvider>
              <TooltipProvider>
                {visualIndicatorsPreview ? !hidden && <VisualIndicatorsPreview /> : <Shell hidden={hidden} />}
              </TooltipProvider>
            </CombatArrowProvider>
          </DragProvider>
        </HoverProvider>
      </ObjectSelectionProvider>
    </GameProvider>
  );
}
