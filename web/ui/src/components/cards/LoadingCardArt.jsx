import { useState } from "react";
import CardArtLoader from "./CardArtLoader";

function ArtImage({ src, pending, variant, colors, svg = false, onLoad, ...imageProps }) {
  const [status, setStatus] = useState("loading");
  const loaded = Boolean(src) && status === "loaded";
  const failed = status === "failed" || (!pending && !src);
  const events = {
    onLoad: event => {
      setStatus("loaded");
      onLoad?.(event);
    },
    onError: () => setStatus("failed"),
  };
  const placeholder = !loaded && <CardArtLoader variant={variant} failed={failed} colors={colors} />;
  if (svg) return <>
    {src && <image {...imageProps} href={src} {...events} data-card-art-state={status} opacity={loaded ? 1 : 0} />}
    {placeholder && <foreignObject x={imageProps.x} y={imageProps.y} width={imageProps.width} height={imageProps.height} clipPath={imageProps.clipPath}>{placeholder}</foreignObject>}
  </>;
  return <>
    {src && <img {...imageProps} src={src} {...events} data-card-art-state={status} style={{ ...imageProps.style, opacity: loaded ? 1 : 0 }} />}
    {placeholder}
  </>;
}

// Source changes reset the state. Derived hand-corner repairs retain loaded state.
export default function LoadingCardArt({ sourceKey, ...props }) {
  // A URL can be known before its image metadata has settled. If that first
  // request fails, remount once when the lookup settles so a transient error
  // does not become a session-long blank card. A settled missing URL keeps a
  // stable fallback and never retries or polls.
  const sourceIdentity = `${sourceKey || props.src || "pending"}|${props.pending ? "pending" : "settled"}`;
  return <ArtImage key={sourceIdentity} {...props} />;
}
