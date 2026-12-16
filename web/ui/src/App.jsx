import { lazy, Suspense, useState } from "react";
import MobilePreviewNotice from "@/components/layout/MobilePreviewNotice";
import useViewportLayout from "@/hooks/useViewportLayout";
import { I18nProvider } from "@/i18n/I18nContext";

const GameTable = lazy(() => import("./GameTable"));
const mobilePreview = typeof window !== "undefined"
  && new URLSearchParams(window.location.search).get("mobile") === "true";

export default function App() {
  const { nonDesktopViewport } = useViewportLayout();
  const showNotice = nonDesktopViewport && !mobilePreview;
  // Defer the engine on phones, but keep a running match alive across resizes.
  const [started, setStarted] = useState(!showNotice);
  if (!started && !showNotice) setStarted(true);

  return (
    <I18nProvider>
      {showNotice && <MobilePreviewNotice />}
      {started && (
        <Suspense fallback={null}>
          <GameTable hidden={showNotice} />
        </Suspense>
      )}
    </I18nProvider>
  );
}
