import { useEffect, useState } from "react";
import { Popover } from "radix-ui";

// Matches the single-column card editor, which has no room beside the card.
const SINGLE_COLUMN = "(max-width: 920px)";

// A popover inside the Build sheet, so it shares the workspace's control styles.
export default function BuildPopover({ label, trigger, children, open, onOpenChange, side = "right", align = "start" }) {
  const [container, setContainer] = useState(null);
  const [narrow, setNarrow] = useState(() => window.matchMedia(SINGLE_COLUMN).matches);
  useEffect(() => {
    const query = window.matchMedia(SINGLE_COLUMN);
    const update = () => setNarrow(query.matches);
    query.addEventListener("change", update);
    return () => query.removeEventListener("change", update);
  }, []);
  return (
    <Popover.Root open={open} onOpenChange={onOpenChange}>
      <Popover.Trigger asChild ref={node => { if (node) setContainer(node.closest(".build-workspace")); }}>{trigger}</Popover.Trigger>
      <Popover.Portal container={container ?? undefined}>
        <Popover.Content data-slot="popover-content" className="build-popover" aria-label={label}
          onCloseAutoFocus={event => {
            // Returning focus here would dismiss a part of the card opened meanwhile.
            if (document.querySelector(".build-popover") || document.activeElement !== document.body) event.preventDefault();
          }}
          side={narrow ? "bottom" : side} align={align} sideOffset={10} collisionPadding={12}>
          {children}
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}
