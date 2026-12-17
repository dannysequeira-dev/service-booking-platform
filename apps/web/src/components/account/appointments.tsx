"use client";
import { Badge, Button, Card } from "@neshel-ui/components";
import { Stack } from "@neshel-ui/layout";
import Link from "next/link";
import { useState } from "react";
import { t } from "@/i18n/es-CR";
import { api, errorMessage } from "@/lib/api";
import { formatDateTime } from "@/lib/format";
import type { Appointment, Page } from "@/lib/types";
import { useResource } from "@/lib/use-resource";
import { useApp } from "../app-context";
import { RequireSession } from "../require-session";
import { Alert, Loading, LoadError, PageTitle } from "../ui";
import { ReacceptNotice } from "./reaccept";

export function StatusBadge({ status }: { status: string }) {
  return <Badge variant="outline">{t.appointments.status[status] ?? status}</Badge>;
}

function List({ period }: { period: "upcoming" | "past" }) {
  const { slug } = useApp();
  const [now] = useState(() => new Date().toISOString());
  const load = (cursor?: string) =>
    api.get<Page<Appointment>>(`/b/${slug}/me/appointments`, {
      query: { ...(period === "upcoming" ? { from: now } : { to: now }), cursor, limit: 25 },
    });
  const first = useResource(`appointments:${period}`, () => load());
  const [more, setMore] = useState<{ items: Appointment[]; cursor?: string | null; loaded: boolean; error?: string; pending?: boolean }>({ items: [], loaded: false });

  if (first.status === "loading") return <Loading />;
  if (first.status === "error") return <LoadError error={first.error} onRetry={first.reload} />;
  const items = [...first.data.items, ...more.items];
  const cursor = more.loaded ? more.cursor : first.data.nextCursor;

  async function loadMore() {
    setMore((m) => ({ ...m, pending: true, error: undefined }));
    try {
      const page = await load(cursor ?? undefined);
      setMore((m) => ({ items: [...m.items, ...page.items], cursor: page.nextCursor, loaded: true }));
    } catch (error) {
      setMore((m) => ({ ...m, pending: false, error: errorMessage(error) }));
    }
  }

  if (items.length === 0) {
    return (
      <Alert>
        <p>{period === "upcoming" ? t.appointments.emptyUpcoming : t.appointments.emptyPast}</p>
        <Button asChild><Link href="/reservar">{t.nav.book}</Link></Button>
      </Alert>
    );
  }
  return (
    <>
      <ul className="app-list">
        {items.map((a) => (
          <Card as="li" key={a.id} padding="sm">
            <div className="app-row app-row-between">
              <Link href={`/cuenta/citas/${a.id}`}>
                <time dateTime={a.startAt}>{formatDateTime(a.startAt, a.timezone)}</time>
              </Link>
              <StatusBadge status={a.status} />
            </div>
            <p className="app-secondary">{a.items.map((i) => i.serviceName).join(", ")} · {a.professional.displayName}</p>
          </Card>
        ))}
      </ul>
      {more.error && <Alert tone="danger">{more.error}</Alert>}
      {cursor && <Button variant="outline" loading={more.pending} onClick={loadMore}>{t.common.loadMore}</Button>}
    </>
  );
}

export function AppointmentsPage() {
  const [period, setPeriod] = useState<"upcoming" | "past">("upcoming");
  return (
    <Stack space="4" className="app-medium">
      <PageTitle>{t.appointments.title}</PageTitle>
      <RequireSession>
        {() => (
          <>
            <div className="app-row" role="group" aria-label={t.appointments.title}>
              {(["upcoming", "past"] as const).map((p) => (
                <Button key={p} variant={period === p ? "secondary" : "outline"} aria-pressed={period === p} onClick={() => setPeriod(p)}>
                  {t.appointments[p]}
                </Button>
              ))}
            </div>
            <ReacceptNotice />
            <List key={period} period={period} />
          </>
        )}
      </RequireSession>
    </Stack>
  );
}
