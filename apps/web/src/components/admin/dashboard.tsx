"use client";
import { Card, Input, Label } from "@neshel-ui/components";
import { useRouter } from "next/navigation";
import { useEffect, useState } from "react";
import { a } from "@/i18n/admin-es-CR";
import { ADMIN_NAV, today } from "@/lib/admin";
import { api } from "@/lib/api";
import { addDays } from "@/lib/format";
import type { Dashboard } from "@/lib/types";
import { useResource } from "@/lib/use-resource";
import { Alert, Loading, LoadError } from "../ui";
import { AdminPage, useAdmin } from "./shell";

const PERMISSIONS = ADMIN_NAV[0].any;

function Summary() {
  const { base, business } = useAdmin();
  const [from, setFrom] = useState(() => today(business.timezone));
  const [to, setTo] = useState(() => addDays(today(business.timezone), 6));
  const valid = Boolean(from && to && from <= to);
  const data = useResource(valid ? `dashboard:${from}:${to}` : null, () => api.get<Dashboard>(`${base}/dashboard`, { query: { from, to } }));

  // The server omits whatever the role may not see.
  const d = data.data;
  const totals = d?.appointments;
  const figures = [
    ...(totals ? (["confirmed", "upcoming", "completed", "cancelled", "noShow", "bookedMinutes"] as const).map((k) => [a.dashboard[k], totals[k]] as const) : []),
    ...(["activeClients", "newClients", "failedNotifications"] as const).flatMap((k) => {
      const value = d?.[k];
      return typeof value === "number" ? [[a.dashboard[k], value] as const] : [];
    }),
  ];

  return (
    <>
      <div className="app-filters">
        {([["from", from, setFrom], ["to", to, setTo]] as const).map(([name, value, set]) => (
          <div key={name} className="app-field">
            <Label htmlFor={`dashboard-${name}`}>{a.dashboard[name]}</Label>
            <Input id={`dashboard-${name}`} type="date" value={value} onChange={(e) => set(e.target.value)} />
          </div>
        ))}
      </div>
      <p className="app-caption">{a.dashboard.range(business.timezone)}</p>
      {!valid && <Alert tone="warning">{a.dashboard.invalidRange}</Alert>}
      {valid && data.status === "loading" && <Loading />}
      {valid && data.status === "error" && <LoadError error={data.error} onRetry={data.reload} />}
      {valid && data.status === "ready" && (
        <ul className="app-filters app-plain">
          {figures.map(([label, value]) => (
            <Card as="li" key={label} padding="sm">
              <p className="app-secondary">{label}</p>
              <p className="app-figure">{value}</p>
            </Card>
          ))}
        </ul>
      )}
    </>
  );
}

/** Roles without summary figures go to the first section they can open. */
export function DashboardPage() {
  const { can } = useAdmin();
  const router = useRouter();
  const target = can(...PERMISSIONS) ? undefined : ADMIN_NAV.find((item) => can(...item.any))?.href;
  useEffect(() => {
    if (target) router.replace(target);
  }, [router, target]);
  if (target) return <Loading />;
  return (
    <AdminPage title={a.dashboard.title} any={PERMISSIONS}>
      <Summary />
    </AdminPage>
  );
}
