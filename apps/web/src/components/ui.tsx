import { Button, Skeleton, VisuallyHidden } from "@neshel-ui/components";
import { Heading } from "@neshel-ui/typography";
import type { ReactNode, Ref } from "react";
import { t } from "@/i18n/es-CR";
import { errorMessage } from "@/lib/api";

export function Alert({ tone = "info", children, ref }: { tone?: "info" | "success" | "warning" | "danger"; children: ReactNode; ref?: Ref<HTMLDivElement> }) {
  return (
    <div ref={ref} tabIndex={ref ? -1 : undefined} role={tone === "danger" || tone === "warning" ? "alert" : "status"} className={`app-alert app-alert-${tone}`}>
      {typeof children === "string" ? <p>{children}</p> : children}
    </div>
  );
}

export function Loading() {
  return (
    <div aria-busy="true" className="app-list">
      <VisuallyHidden role="status">{t.common.loading}</VisuallyHidden>
      <Skeleton height={56} />
      <Skeleton height={56} />
      <Skeleton height={56} />
    </div>
  );
}

export function LoadError({ error, onRetry }: { error: unknown; onRetry: () => void }) {
  return (
    <Alert tone="danger">
      <p>{errorMessage(error)}</p>
      <Button variant="outline" onClick={onRetry}>{t.common.retry}</Button>
    </Alert>
  );
}

export function PageTitle({ children }: { children: ReactNode }) {
  return <Heading as="h1" size="3xl">{children}</Heading>;
}

export function Avatar({ name, photoUrl }: { name: string; photoUrl?: string | null }) {
  // Same-origin media only; anything else falls back to initials.
  if (photoUrl && photoUrl.startsWith("/") && !photoUrl.startsWith("//")) {
    // eslint-disable-next-line @next/next/no-img-element -- authorized media is served by the API as-is
    return <img className="app-avatar" src={photoUrl} alt="" width={64} height={64} />;
  }
  const initials = name.split(/\s+/).filter(Boolean).slice(0, 2).map((w) => w[0]?.toUpperCase()).join("");
  return <span className="app-avatar" aria-hidden="true">{initials}</span>;
}

export function specialtyNames(list: (string | { name: string })[] | undefined): string[] {
  return (list ?? []).map((s) => (typeof s === "string" ? s : s.name));
}
