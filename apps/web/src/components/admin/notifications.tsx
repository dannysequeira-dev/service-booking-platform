"use client";
import { Badge, Button, Card } from "@neshel-ui/components";
import Link from "next/link";
import { useState } from "react";
import { a } from "@/i18n/admin-es-CR";
import { t } from "@/i18n/es-CR";
import { api } from "@/lib/api";
import { formatDateTime } from "@/lib/format";
import type { NotificationJob } from "@/lib/types";
import { useAction } from "@/lib/use-action";
import { useWhatsappMode } from "../legal-consents";
import { ActionResult, PagedList, SelectField } from "./common";
import { AdminPage, useAdmin } from "./shell";

function Notifications() {
  const { base, can, business } = useAdmin();
  const action = useAction();
  const simulated = useWhatsappMode() === "simulated";
  const [status, setStatus] = useState("");
  const [revision, setRevision] = useState(0);

  async function retry(id: string) {
    if (await action.run(() => api.post(`${base}/notifications/${id}/retry`), a.notifications.retried)) setRevision((n) => n + 1);
  }

  return (
    <>
      <SelectField id="job-status" label={a.notifications.filter} value={status} onChange={(e) => setStatus(e.target.value)}
        options={[{ value: "", label: a.any }, ...Object.entries(a.notifications.status).map(([value, label]) => ({ value, label }))]} />
      <ActionResult state={action} />
      <PagedList<NotificationJob> key={revision} id={`jobs:${revision}`} path={`${base}/notifications`} query={{ status }} empty={a.notifications.empty}>
        {(items) => (
          <ul className="app-list">
            {items.map((job) => (
              <Card as="li" key={job.id} padding="sm">
                <div className="app-row app-row-between">
                  <strong>{a.notifications.events[job.eventType] ?? job.eventType} · {t.appointments.channel[job.channel] ?? job.channel}{simulated && job.channel === "whatsapp" ? ` (${t.legal.simulated})` : ""}</strong>
                  <Badge variant="outline">{a.notifications.status[job.status] ?? job.status}</Badge>
                </div>
                <p className="app-caption">
                  <time dateTime={job.scheduledAt}>{formatDateTime(job.scheduledAt, business.timezone)}</time> · {a.notifications.attempts(job.attempts, job.maxAttempts)}
                  {job.errorCode ? ` · ${job.errorCode}` : ""}
                </p>
                <div className="app-row">
                  {job.appointmentId && can("appointments.read.all", "appointments.read.own") && (
                    <Link href={`/admin/agenda?cita=${job.appointmentId}`}>{a.notifications.viewAppointment}</Link>
                  )}
                  {job.retryable && can("notifications.retry") && (
                    <Button variant="outline" loading={action.pending} onClick={() => retry(job.id)}>{a.notifications.retry}</Button>
                  )}
                </div>
              </Card>
            ))}
          </ul>
        )}
      </PagedList>
    </>
  );
}

export function NotificationsPage() {
  return (
    <AdminPage title={a.notifications.title} any={["notifications.read"]}>
      <Notifications />
    </AdminPage>
  );
}
