import { ArrowRight } from "lucide-react";
import useUiText from "@/i18n/useUiText";

export default function MobilePreviewNotice() {
  const ui = useUiText();
  const preview = new URL(window.location.href);
  preview.searchParams.set("mobile", "true");

  return (
    <main className="mobile-preview-notice">
      <div className="max-w-sm text-center landscape:max-w-lg">
        <img
          className="mx-auto mb-4 w-28 max-w-[24dvh] [@media(max-height:360px)]:hidden"
          src={`${import.meta.env.BASE_URL}theme/ironsmith-logo.svg`}
          alt="Ironsmith"
        />
        <h1 className="text-balance text-[clamp(1.5rem,7vw,1.875rem)] font-bold leading-tight">
          {ui("We’re still working on the mobile version")}
        </h1>
        <p className="mt-3 text-pretty text-lg font-medium leading-snug text-muted-foreground">
          {ui("For the best experience, open Ironsmith on a desktop or laptop.")}
        </p>
        <a
          className="mt-5 inline-flex min-h-11 items-center gap-2 px-2 text-lg font-semibold text-primary underline underline-offset-4"
          href={preview.href}
        >
          {ui("Try the mobile preview")}
          <ArrowRight size={18} aria-hidden="true" />
        </a>
      </div>
    </main>
  );
}
