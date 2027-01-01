"use client"

import * as React from "react"
import { Popover as PopoverPrimitive } from "radix-ui"

import { cn } from "@/lib/utils"

// A surface that fades away (a card preview) closes the tooltips it opened,
// whose portaled content would otherwise outlive it on screen.
const ComicTooltipHostVisible = React.createContext(true);

function ComicTooltipBody({ title, description }) {
  return (
    <div className="pointer-events-none relative grid gap-1">
      {title ? (
        <strong className="text-[14px] font-bold text-[var(--flat-ink-bright)]">
          {title}
        </strong>
      ) : null}
      {description ? (
        <div className="text-[14px] font-medium leading-snug">
          {description}
        </div>
      ) : null}
    </div>
  );
}

function ComicTooltip({
  children,
  title,
  description,
  side = "top",
  align = "center",
  sideOffset = 8,
  className,
  contentClassName,
  persistOnOutsideInteraction = false,
  disabled = false,
  ...props
}) {
  const [open, setOpen] = React.useState(false);
  const hostVisible = React.useContext(ComicTooltipHostVisible);
  const closed = disabled || !hostVisible;

  React.useEffect(() => {
    if (closed && open) setOpen(false);
  }, [closed, open]);

  // `disabled` keeps the wrapper mounted (so the trigger child never remounts
  // when the tooltip toggles availability) while preventing it from opening.
  if (!title && !description && !disabled) {
    return children;
  }

  return (
    <PopoverPrimitive.Root
      open={open && !closed}
      onOpenChange={(next) => setOpen(closed ? false : next)}
      {...props}
    >
      <PopoverPrimitive.Trigger asChild className={className}>
        {children}
      </PopoverPrimitive.Trigger>
      <PopoverPrimitive.Portal>
        <PopoverPrimitive.Content
          data-ui-layer="tooltip"
          side={side}
          align={align}
          sideOffset={sideOffset}
          collisionPadding={16}
          onPointerDown={() => setOpen(false)}
          onInteractOutside={persistOnOutsideInteraction
            ? (event) => {
              const shouldPersist = typeof persistOnOutsideInteraction === "function"
                ? persistOnOutsideInteraction(event)
                : persistOnOutsideInteraction;
              if (shouldPersist) event.preventDefault();
            }
            : undefined}
          className={cn(
            "max-w-[260px] origin-(--radix-popover-content-transform-origin) rounded-lg border px-3 py-2 outline-none data-[state=closed]:animate-out data-[state=closed]:fade-out-0 data-[state=closed]:zoom-out-95 data-[state=open]:animate-in data-[state=open]:fade-in-0 data-[state=open]:zoom-in-95 data-[side=bottom]:slide-in-from-top-1 data-[side=left]:slide-in-from-right-1 data-[side=right]:slide-in-from-left-1 data-[side=top]:slide-in-from-bottom-1",
            contentClassName
          )}
        >
          <ComicTooltipBody title={title} description={description} />
        </PopoverPrimitive.Content>
      </PopoverPrimitive.Portal>
    </PopoverPrimitive.Root>
  );
}

export { ComicTooltip, ComicTooltipBody, ComicTooltipHostVisible }
